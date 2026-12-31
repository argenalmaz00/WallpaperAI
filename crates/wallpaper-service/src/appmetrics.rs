//! Monitoring of the Wallpaper AI backend's own resource usage.
//!
//! The GUI bottom strip shows what *the application* is using, not whole-PC
//! load: CPU time, working-set/private memory and disk I/O of the service
//! process plus its inference worker, the on-disk size of the application's
//! data/program folders, and GPU engine utilization of those same processes
//! (Windows "GPU Engine" performance counter).
//!
//! Everything is sampled with documented Win32 APIs and degrades gracefully:
//! if a process exits or a counter is unavailable the corresponding field is
//! zero / `None` and a note is returned instead of failing the request.

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use wallpaper_core::AppMetrics;

type Handle = isize;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn value(&self) -> u64 {
        ((self.high as u64) << 32) | self.low as u64
    }
}

#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCountersEx {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_usage: usize,
}

#[repr(C)]
#[derive(Default)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> Handle;
    fn CloseHandle(object: Handle) -> i32;
    fn GetProcessTimes(
        process: Handle,
        creation: *mut FileTime,
        exit: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
    fn GetProcessIoCounters(process: Handle, counters: *mut IoCounters) -> i32;
    fn K32GetProcessMemoryInfo(
        process: Handle,
        counters: *mut ProcessMemoryCountersEx,
        cb: u32,
    ) -> i32;
}

// --------------------------- PDH (GPU Engine counter) ----------------------

#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(data_source: *const u16, user_data: usize, query: *mut isize) -> u32;
    fn PdhAddEnglishCounterW(
        query: isize,
        path: *const u16,
        user_data: usize,
        counter: *mut isize,
    ) -> u32;
    fn PdhCollectQueryData(query: isize) -> u32;
    fn PdhGetFormattedCounterArrayW(
        counter: isize,
        format: u32,
        buffer_size: *mut u32,
        item_count: *mut u32,
        item_buffer: *mut c_void,
    ) -> u32;
    fn PdhCloseQuery(query: isize) -> u32;
}

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_MORE_DATA: u32 = 0x8000_07D2;
const PDH_NO_DATA: u32 = 0x8000_07D5;
const PDH_CSTATUS_VALID_DATA: u32 = 0x0000_0000;
const PDH_CSTATUS_NEW_DATA: u32 = 0x0000_0001;

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValue {
    status: u32,
    _pad: u32,
    value: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValueItem {
    name: *const u16,
    value: PdhFmtCounterValue,
}

struct GpuCounter {
    query: isize,
    counter: isize,
    valid: bool,
    note: String,
}

// The PDH handles are only used while holding the sampler mutex.
unsafe impl Send for GpuCounter {}

impl GpuCounter {
    fn new() -> Self {
        let path: Vec<u16> = "\\GPU Engine(*)\\Utilization Percentage"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut query: isize = 0;
        let mut counter: isize = 0;
        let rc = unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) };
        if rc != 0 {
            return Self {
                query: 0,
                counter: 0,
                valid: false,
                note: format!("GPU perf counter unavailable (PdhOpenQuery 0x{rc:08X})"),
            };
        }
        let rc = unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) };
        if rc != 0 {
            unsafe {
                PdhCloseQuery(query);
            }
            return Self {
                query: 0,
                counter: 0,
                valid: false,
                note: format!("GPU Engine counter unavailable (0x{rc:08X})"),
            };
        }
        // Prime the counter so the next collect yields values.
        let _ = unsafe { PdhCollectQueryData(query) };
        Self {
            query,
            counter,
            valid: true,
            note: "GPU Engine counter".to_string(),
        }
    }

    /// Run exactly one PDH collection and return every valid
    /// `(instance_name, utilization)` pair. `Some(vec![])` means the counter
    /// currently has no data (idle / no engines); `None` means unavailable.
    fn collect_instances(&mut self) -> Option<Vec<(String, f64)>> {
        if !self.valid {
            return None;
        }
        let rc = unsafe { PdhCollectQueryData(self.query) };
        if rc != 0 && rc != PDH_NO_DATA {
            self.note = format!("GPU collect error 0x{rc:08X}");
            return None;
        }
        loop {
            let mut size = 0u32;
            let mut count = 0u32;
            let rc = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    std::ptr::null_mut(),
                )
            };
            if rc == PDH_NO_DATA {
                return Some(Vec::new());
            }
            if rc != PDH_MORE_DATA {
                self.note = format!("GPU counter read failed 0x{rc:08X}");
                return None;
            }
            if size == 0 || count == 0 {
                return Some(Vec::new());
            }
            // Items require 8-byte alignment; Vec<u64> guarantees it.
            let mut buf = vec![0u64; (size as usize + 7) / 8];
            let rc = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    buf.as_mut_ptr() as *mut c_void,
                )
            };
            if rc == PDH_NO_DATA {
                return Some(Vec::new());
            }
            if rc != 0 {
                if rc == PDH_MORE_DATA {
                    // Array grew between calls; retry.
                    continue;
                }
                self.note = format!("GPU counter read failed 0x{rc:08X}");
                return None;
            }
            let bytes = (size as usize).min(buf.len() * 8);
            let item_size = std::mem::size_of::<PdhFmtCounterValueItem>();
            let max_items = (bytes / item_size).min(count as usize);
            let base = buf.as_ptr() as *const u8;
            let mut out = Vec::with_capacity(max_items);
            for i in 0..max_items {
                // SAFETY: PDH wrote `count` PDH_FMT_COUNTERVALUE_ITEM_W entries
                // into the correctly aligned buffer; we stay within `bytes`.
                let item = unsafe {
                    std::ptr::read_unaligned(base.add(i * item_size) as *const PdhFmtCounterValueItem)
                };
                if item.name.is_null() {
                    continue;
                }
                if item.value.status != PDH_CSTATUS_VALID_DATA
                    && item.value.status != PDH_CSTATUS_NEW_DATA
                {
                    continue;
                }
                // SAFETY: szName points to a NUL-terminated string owned by PDH
                // until the next call on this query.
                let name = unsafe {
                    let mut len = 0usize;
                    while len < 512 && *item.name.add(len) != 0 {
                        len += 1;
                    }
                    String::from_utf16_lossy(std::slice::from_raw_parts(item.name, len))
                };
                if item.value.value.is_finite() {
                    out.push((name, item.value.value));
                }
            }
            return Some(out);
        }
    }

    /// Sum GPU engine utilization (%) for `pids`. `None` when unavailable.
    /// Keeps the original per-process behavior used by `AppMetricsSampler::sample`.
    fn sample(&mut self, pids: &[u32]) -> Option<f32> {
        let instances = self.collect_instances()?;
        Some(sum_gpu_instances_for_pids(&instances, pids))
    }

}

/// Raw (unclamped) sum of all GPU Engine utilization values, ignoring
/// non-finite entries and negative noise.
fn sum_gpu_instances_raw(instances: &[(String, f64)]) -> f64 {
    instances
        .iter()
        .filter(|(_, v)| v.is_finite())
        .map(|(_, v)| v.max(0.0))
        .sum()
}

/// Raw (unclamped) sum of GPU Engine utilization values belonging to `pids`,
/// ignoring non-finite entries and negative noise.
fn sum_gpu_instances_for_pids_raw(instances: &[(String, f64)], pids: &[u32]) -> f64 {
    instances
        .iter()
        .filter(|(name, v)| v.is_finite() && instance_matches_pid(name, pids))
        .map(|(_, v)| v.max(0.0))
        .sum()
}

/// Sum all GPU Engine utilization values, ignoring non-finite entries and
/// clamping the aggregate to 0..=100 (%).
#[cfg(test)]
fn sum_gpu_instances_total(instances: &[(String, f64)]) -> f32 {
    sum_gpu_instances_raw(instances).clamp(0.0, 100.0) as f32
}

/// Sum GPU Engine utilization values belonging to `pids`, ignoring non-finite
/// entries and clamping the aggregate to 0..=100 (%).
fn sum_gpu_instances_for_pids(instances: &[(String, f64)], pids: &[u32]) -> f32 {
    sum_gpu_instances_for_pids_raw(instances, pids).clamp(0.0, 100.0) as f32
}

/// Utilization attributable to processes other than the worker, computed from
/// UNCLAMPED raw total and worker-owned sums so that a busy worker cannot mask
/// other processes' load (for example raw total 150 with worker 80 leaves 70,
/// not 100 - 80 = 20). Only the final difference is clamped to 0..=100.
fn external_gpu_from_raw_totals(raw_total: f64, raw_own: f64) -> f32 {
    let total = if raw_total.is_finite() {
        raw_total.max(0.0)
    } else {
        0.0
    };
    let own = if raw_own.is_finite() {
        raw_own.max(0.0)
    } else {
        0.0
    };
    (total - own).clamp(0.0, 100.0) as f32
}

/// Convenience wrapper for already-numeric parts (treated as unclamped raw
/// values; only the result is clamped to 0..=100).
#[cfg(test)]
fn external_gpu_from_parts(total: f32, own: f32) -> f32 {
    external_gpu_from_raw_totals(total as f64, own as f64)
}

impl Drop for GpuCounter {
    fn drop(&mut self) {
        if self.valid {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}

// ------------------------- NVML fallback (device-wide) ----------------------
// Windows `GPU Engine` PDH instances are created for D3D/DXGI processes. In a
// Hyper-V GPU-PV guest the NVIDIA Vulkan (and CUDA) processes do not get such
// instances, so PDH reports 0.0% while nvidia-smi shows real utilization. When
// the selected backend is a GPU engine and PDH has no reading for our PIDs,
// fall back to NVML (shipped with the NVIDIA driver) which reports device-wide
// GPU utilization. This is clearly labelled in `gpu_note`.

#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

type NvmlInit = unsafe extern "C" fn() -> i32;
type NvmlShutdown = unsafe extern "C" fn() -> i32;
type NvmlDeviceGetCount = unsafe extern "C" fn(*mut u32) -> i32;
type NvmlDeviceGetHandleByIndex = unsafe extern "C" fn(u32, *mut *mut std::ffi::c_void) -> i32;
type NvmlDeviceGetUtilizationRates =
    unsafe extern "C" fn(*mut std::ffi::c_void, *mut NvmlUtilization) -> i32;

struct NvmlCounter {
    _lib: libloading::Library,
    shutdown: NvmlShutdown,
    device_count: NvmlDeviceGetCount,
    handle_by_index: NvmlDeviceGetHandleByIndex,
    utilization: NvmlDeviceGetUtilizationRates,
    initialized: bool,
}

impl NvmlCounter {
    fn load() -> Option<Self> {
        // SAFETY: nvml.dll is the NVIDIA driver's management library; symbols
        // are looked up by their documented C names and only called with
        // valid pointers below.
        unsafe {
            let lib = libloading::Library::new("nvml.dll").ok()?;
            let init: NvmlInit = *lib.get(b"nvmlInit_v2\0").ok()?;
            let shutdown: NvmlShutdown = *lib.get(b"nvmlShutdown\0").ok()?;
            let device_count: NvmlDeviceGetCount = *lib.get(b"nvmlDeviceGetCount_v2\0").ok()?;
            let handle_by_index: NvmlDeviceGetHandleByIndex =
                *lib.get(b"nvmlDeviceGetHandleByIndex_v2\0").ok()?;
            let utilization: NvmlDeviceGetUtilizationRates =
                *lib.get(b"nvmlDeviceGetUtilizationRates\0").ok()?;
            if init() != 0 {
                return None;
            }
            Some(Self {
                _lib: lib,
                shutdown,
                device_count,
                handle_by_index,
                utilization,
                initialized: true,
            })
        }
    }

    /// Highest GPU utilization (%) across NVML devices, or `None` on error.
    fn sample(&self) -> Option<f32> {
        if !self.initialized {
            return None;
        }
        let mut count: u32 = 0;
        // SAFETY: valid out-pointer; NVML handles are only used transiently.
        unsafe {
            if (self.device_count)(&mut count) != 0 || count == 0 {
                return None;
            }
            let mut best = 0u32;
            let mut any = false;
            for i in 0..count.min(16) {
                let mut dev: *mut std::ffi::c_void = std::ptr::null_mut();
                if (self.handle_by_index)(i, &mut dev) != 0 || dev.is_null() {
                    continue;
                }
                let mut util = NvmlUtilization { gpu: 0, memory: 0 };
                if (self.utilization)(dev, &mut util) == 0 {
                    any = true;
                    best = best.max(util.gpu);
                }
            }
            any.then_some((best.min(100)) as f32)
        }
    }
}

impl Drop for NvmlCounter {
    fn drop(&mut self) {
        if self.initialized {
            unsafe {
                (self.shutdown)();
            }
        }
    }
}

/// GPU Engine instance names look like
/// `pid_1234_luid_0x00000000_0x0000ABCD_phys_0_eng_0_engtype_3D`.
fn instance_matches_pid(name: &str, pids: &[u32]) -> bool {
    let parts: Vec<&str> = name.split('_').collect();
    for w in parts.windows(2) {
        if w[0] == "pid" {
            if let Ok(pid) = w[1].parse::<u32>() {
                if pids.contains(&pid) {
                    return true;
                }
            }
        }
    }
    false
}

// ------------------------------ process helpers ----------------------------

const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
const PROCESS_VM_READ: u32 = 0x0010;

fn process_stats(pid: u32) -> Option<(u64, u64, u64, u64, u64, u64)> {
    // -> (cpu_100ns, working_set, private_bytes, read_bytes, write_bytes, ...)
    let handle = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
    if handle == 0 {
        return None;
    }
    let mut creation = FileTime::default();
    let mut exit = FileTime::default();
    let mut kernel = FileTime::default();
    let mut user = FileTime::default();
    let times_ok = unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) } != 0;
    let cpu_100ns = if times_ok {
        kernel.value().saturating_add(user.value())
    } else {
        0
    };
    let mut mem = ProcessMemoryCountersEx {
        cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
        ..Default::default()
    };
    let mem_ok = unsafe { K32GetProcessMemoryInfo(handle, &mut mem, mem.cb) } != 0;
    let mut io = IoCounters::default();
    let io_ok = unsafe { GetProcessIoCounters(handle, &mut io) } != 0;
    unsafe {
        CloseHandle(handle);
    }
    if !times_ok && !mem_ok && !io_ok {
        return None;
    }
    Some((
        cpu_100ns,
        if mem_ok { mem.working_set_size as u64 } else { 0 },
        if mem_ok { mem.private_usage as u64 } else { 0 },
        if io_ok { io.read_transfer_count } else { 0 },
        if io_ok { io.write_transfer_count } else { 0 },
        0,
    ))
}

fn dir_size(path: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            total = total.saturating_add(dir_size(&p));
        } else if meta.is_file() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

/// One GPU snapshot collected per background tick.
///
/// `system_gpu_percent` is total GPU load (clamped 0..=100, with the lazy NVML
/// device-wide fallback when PDH is unavailable or reports zero).
/// `external_gpu_percent` is PDH-only load from processes other than the given
/// worker PID (raw total minus raw worker share, then clamped 0..=100); it is
/// `None` whenever PDH is unavailable and never uses NVML.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuTickSample {
    pub system_gpu_percent: Option<f32>,
    pub external_gpu_percent: Option<f32>,
    pub pdh_available: bool,
}

/// Stateful per-process sampler stored in `AppState`.
pub struct AppMetricsSampler {
    paths: Vec<PathBuf>,
    prev_time: Option<Instant>,
    prev_cpu: HashMap<u32, u64>,
    prev_io: HashMap<u32, (u64, u64)>,
    /// (last scan time, bytes on disk)
    disk: Option<(Instant, u64)>,
    gpu: Mutex<GpuCounter>,
    nvml: Option<NvmlCounter>,
    /// Last raw CPU-time sample of the inference worker for the lightweight
    /// `worker_cpu_percent` helper: (timestamp, pid, cpu_100ns).
    prev_worker_cpu: Option<(Instant, u32, u64)>,
}

impl AppMetricsSampler {
    pub fn new(mut paths: Vec<PathBuf>) -> Self {
        // Keep a single copy of each path; if one path is nested inside the
        // other, only count the outer directory.
        paths.sort();
        paths.dedup();
        let mut filtered: Vec<PathBuf> = Vec::new();
        for p in paths {
            if filtered.iter().any(|outer| p.starts_with(outer)) {
                continue;
            }
            filtered.push(p);
        }
        Self {
            paths: filtered,
            prev_time: None,
            prev_cpu: HashMap::new(),
            prev_io: HashMap::new(),
            disk: None,
            gpu: Mutex::new(GpuCounter::new()),
            nvml: None,
            prev_worker_cpu: None,
        }
    }

    pub fn sample(&mut self, worker_pid: Option<u32>, backend: &str) -> AppMetrics {
        let now = Instant::now();
        let dt = self
            .prev_time
            .map(|t| now.duration_since(t).as_secs_f64())
            .unwrap_or(0.0);
        let main_pid = std::process::id();
        let mut pids = vec![main_pid];
        if let Some(wp) = worker_pid {
            if wp != 0 && wp != main_pid {
                pids.push(wp);
            }
        }

        let mut cpu_now: HashMap<u32, u64> = HashMap::new();
        let mut io_now: HashMap<u32, (u64, u64)> = HashMap::new();
        let mut working_set = 0u64;
        let mut private_bytes = 0u64;
        for pid in &pids {
            if let Some((cpu, ws, priv_bytes, read, write, _)) = process_stats(*pid) {
                cpu_now.insert(*pid, cpu);
                io_now.insert(*pid, (read, write));
                working_set = working_set.saturating_add(ws);
                private_bytes = private_bytes.saturating_add(priv_bytes);
            }
        }

        let mut cpu_percent = 0.0f32;
        let mut disk_read_kbps = 0.0f64;
        let mut disk_write_kbps = 0.0f64;
        if let Some(prev) = self.prev_time {
            let elapsed = now.duration_since(prev).as_secs_f64();
            if elapsed > 0.01 {
                let logical = wallpaper_core::sysinfo::logical_cpu_count().max(1) as f64;
                let mut cpu_delta = 0u64;
                for (pid, cur) in &cpu_now {
                    if let Some(old) = self.prev_cpu.get(pid) {
                        cpu_delta = cpu_delta.saturating_add(cur.saturating_sub(*old));
                    }
                }
                // FILETIME is in 100 ns units.
                cpu_percent =
                    ((cpu_delta as f64) / (elapsed * logical * 10_000_000.0) * 100.0).clamp(0.0, 100.0) as f32;
                let mut read_delta = 0u64;
                let mut write_delta = 0u64;
                for (pid, (r, w)) in &io_now {
                    if let Some((old_r, old_w)) = self.prev_io.get(pid) {
                        read_delta = read_delta.saturating_add(r.saturating_sub(*old_r));
                        write_delta = write_delta.saturating_add(w.saturating_sub(*old_w));
                    }
                }
                disk_read_kbps = read_delta as f64 / elapsed / 1024.0;
                disk_write_kbps = write_delta as f64 / elapsed / 1024.0;
            }
        }
        let _ = dt; // kept for clarity; elapsed is computed from prev_time above

        self.prev_time = Some(now);
        self.prev_cpu = cpu_now;
        self.prev_io = io_now;

        let disk_bytes = match self.disk {
            Some((t, bytes)) if t.elapsed() < Duration::from_secs(10) => bytes,
            _ => {
                let bytes: u64 = self.paths.iter().map(|p| dir_size(p)).sum();
                self.disk = Some((now, bytes));
                bytes
            }
        };

        let (gpu_percent, gpu_note) = {
            let mut gpu = self.gpu.lock().unwrap();
            let pdh = gpu.sample(&pids);
            let pdh_note = gpu.note.clone();
            drop(gpu);
            let use_nvml = backend != "cpu"
                && worker_pid.is_some()
                && pdh.map(|v| v <= 0.0).unwrap_or(true);
            let mut nvml_value = None;
            if use_nvml {
                if self.nvml.is_none() {
                    self.nvml = NvmlCounter::load();
                }
                if let Some(n) = &self.nvml {
                    nvml_value = n.sample();
                }
            }
            match nvml_value {
                Some(v) => (
                    Some(v),
                    "NVML device-wide GPU utilization (Windows GPU Engine counters do not track this process)"
                        .to_string(),
                ),
                None => (pdh, pdh_note),
            }
        };

        AppMetrics {
            service_pid: main_pid,
            worker_pid: worker_pid.filter(|p| *p != 0),
            cpu_percent,
            ram_used_mb: working_set / (1024 * 1024),
            ram_private_mb: private_bytes / (1024 * 1024),
            disk_used_mb: disk_bytes / (1024 * 1024),
            disk_read_kbps,
            disk_write_kbps,
            gpu_percent,
            gpu_note,
            backend: backend.to_string(),
            sampled_at: chrono::Utc::now().to_rfc3339(),
        }
    }

    /// Lazily load NVML and return the device-wide maximum utilization (%).
    fn nvml_fallback(&mut self) -> Option<f32> {
        if self.nvml.is_none() {
            self.nvml = NvmlCounter::load();
        }
        self.nvml.as_ref().and_then(|n| n.sample())
    }

    /// Collect ONE PDH snapshot and derive both the system-wide total and the
    /// external (other-process) utilization for `worker_pid`.
    ///
    /// This avoids back-to-back PDH collections in the background loop, which
    /// would make rate-counter deltas noisy. `external_gpu_percent` subtracts
    /// the UNCLAMPED raw worker sum from the UNCLAMPED raw total before
    /// clamping the result to 0..=100, and is `None` when PDH is unavailable.
    /// `worker_pid == None` means no worker exclusion (external = PDH total).
    pub fn gpu_tick_sample(&mut self, worker_pid: Option<u32>) -> GpuTickSample {
        let pdh_instances = {
            let mut gpu = self.gpu.lock().unwrap();
            gpu.collect_instances()
        };
        let pdh_available = pdh_instances.is_some();
        let (pdh_total, external) = match pdh_instances {
            Some(instances) => {
                let raw_total = sum_gpu_instances_raw(&instances);
                let raw_worker = match worker_pid {
                    Some(pid) if pid != 0 => {
                        sum_gpu_instances_for_pids_raw(&instances, &[pid])
                    }
                    _ => 0.0,
                };
                let total = raw_total.clamp(0.0, 100.0) as f32;
                let external = external_gpu_from_raw_totals(raw_total, raw_worker);
                (Some(total), Some(external))
            }
            None => (None, None),
        };
        let system = match pdh_total {
            Some(v) if v > 0.0 => Some(v),
            _ => self.nvml_fallback().or(pdh_total),
        };
        GpuTickSample {
            system_gpu_percent: system,
            external_gpu_percent: external,
            pdh_available,
        }
    }

    /// Total GPU utilization (%) across all GPU Engine instances, clamped
    /// 0..=100. Used for pre-run idle / schedule / lock conditions.
    ///
    /// When PDH is unavailable or reports zero (common for Vulkan/CUDA
    /// processes in a GPU-PV guest), falls back to the device-wide maximum
    /// reported by NVML, if available. Returns `None` only when neither source
    /// yields a reading.
    #[allow(dead_code)] // kept as a public single-purpose API; loops uses gpu_tick_sample
    pub fn system_gpu_percent(&mut self) -> Option<f32> {
        self.gpu_tick_sample(None).system_gpu_percent
    }

    /// PDH-only GPU utilization (%) attributable to *other* processes: raw
    /// total across all GPU Engine instances minus the raw instances owned by
    /// `worker_pid`, then clamped 0..=100. Returns `None` when the PDH report
    /// is unavailable. With `worker_pid == None` returns the clamped PDH total.
    ///
    /// NVML is deliberately never used here: it reports device-wide load that
    /// includes the worker itself and would cause a preempted job to pause
    /// itself.
    #[allow(dead_code)] // kept as a public single-purpose API; loops uses gpu_tick_sample
    pub fn external_gpu_percent(&mut self, worker_pid: Option<u32>) -> Option<f32> {
        let instances = {
            let mut gpu = self.gpu.lock().unwrap();
            gpu.collect_instances()
        }?;
        let raw_total = sum_gpu_instances_raw(&instances);
        let raw_worker = match worker_pid {
            Some(pid) if pid != 0 => sum_gpu_instances_for_pids_raw(&instances, &[pid]),
            _ => 0.0,
        };
        Some(external_gpu_from_raw_totals(raw_total, raw_worker))
    }

    /// Sample the worker's own CPU usage (`None` resets the baseline when there
    /// is no active preemptible worker). Called every background tick so the
    /// delta window stays fresh (about 5s) even while system CPU is below the
    /// preemption threshold.
    pub fn sample_worker_cpu(&mut self, worker_pid: Option<u32>) -> Option<f32> {
        match worker_pid.filter(|p| *p != 0) {
            Some(pid) => self.worker_cpu_percent(pid),
            None => {
                self.prev_worker_cpu = None;
                None
            }
        }
    }

    /// Lightweight CPU usage of one process (the inference worker), expressed
    /// as percent of total machine CPU capacity (0..=100), the same
    /// normalization as `sample`'s `cpu_percent` and `SystemMetrics.cpu_percent`.
    ///
    /// Returns `None` when the process cannot be sampled or when there is no
    /// previous sample to diff against (first call / pid change); callers that
    /// use this to subtract the job's own CPU should treat `None` as "own CPU
    /// unknown" and avoid pausing purely on CPU load.
    pub fn worker_cpu_percent(&mut self, worker_pid: u32) -> Option<f32> {
        if worker_pid == 0 {
            return None;
        }
        let now = Instant::now();
        let Some((cpu_100ns, _, _, _, _, _)) = process_stats(worker_pid) else {
            self.prev_worker_cpu = None;
            return None;
        };
        let prev = self.prev_worker_cpu.replace((now, worker_pid, cpu_100ns));
        let (prev_time, prev_pid, prev_cpu) = prev?;
        if prev_pid != worker_pid {
            return None;
        }
        let elapsed = now.duration_since(prev_time).as_secs_f64();
        if elapsed <= 0.01 {
            return None;
        }
        let logical = wallpaper_core::sysinfo::logical_cpu_count().max(1) as f64;
        let delta = cpu_100ns.saturating_sub(prev_cpu);
        Some(
            ((delta as f64) / (elapsed * logical * 10_000_000.0) * 100.0).clamp(0.0, 100.0) as f32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_instance_pid_matching() {
        let n = "pid_1234_luid_0x00000000_0x0000ABCD_phys_0_eng_0_engtype_3D";
        assert!(instance_matches_pid(n, &[1234]));
        assert!(instance_matches_pid(n, &[1, 1234]));
        assert!(!instance_matches_pid(n, &[123]));
        assert!(!instance_matches_pid("pid_bad_luid_0", &[0]));
    }

    fn gpu_instance(pid: u32, value: f64) -> (String, f64) {
        (
            format!("pid_{pid}_luid_0x00000000_0x0000ABCD_phys_0_eng_0_engtype_3D"),
            value,
        )
    }

    #[test]
    fn gpu_instance_sums_are_clamped_and_pid_filtered() {
        let instances = vec![
            gpu_instance(100, 30.0),
            gpu_instance(200, 25.0),
            gpu_instance(100, 10.0),
            ("pid_bad_luid_0".to_string(), 5.0),
            ("pid_300_luid_0".to_string(), f64::NAN),
            ("pid_400_luid_0".to_string(), -7.0),
        ];
        // Total across all GPU Engine instances, clamping to 0..=100.
        assert!((sum_gpu_instances_total(&instances) - 70.0).abs() < 1e-4);
        // Per-pid sums only include matching instances.
        assert!((sum_gpu_instances_for_pids(&instances, &[100]) - 40.0).abs() < 1e-4);
        assert!((sum_gpu_instances_for_pids(&instances, &[200]) - 25.0).abs() < 1e-4);
        assert_eq!(sum_gpu_instances_for_pids(&instances, &[999]), 0.0);
        // Clamp when many instances/processes push the aggregate over 100.
        let heavy = vec![gpu_instance(1, 80.0), gpu_instance(2, 80.0)];
        assert_eq!(sum_gpu_instances_total(&heavy), 100.0);
        assert_eq!(sum_gpu_instances_for_pids(&heavy, &[1]), 80.0);
        // Non-finite values are ignored everywhere.
        let nan = vec![
            ("pid_1_luid_0".to_string(), f64::INFINITY),
            ("pid_1_luid_0".to_string(), f64::NEG_INFINITY),
        ];
        assert_eq!(sum_gpu_instances_total(&nan), 0.0);
        assert_eq!(sum_gpu_instances_for_pids(&nan, &[1]), 0.0);
    }

    #[test]
    fn external_gpu_subtracts_worker_share_and_clamps() {
        assert_eq!(external_gpu_from_parts(70.0, 25.0), 45.0);
        assert_eq!(external_gpu_from_parts(30.0, 60.0), 0.0);
        assert_eq!(external_gpu_from_parts(120.0, -5.0), 100.0);
        assert_eq!(external_gpu_from_parts(f32::NAN, 10.0), 0.0);
        // Worker-only load yields no external pressure (no self-pause).
        let instances = vec![gpu_instance(4242, 55.0)];
        let total = sum_gpu_instances_raw(&instances);
        let own = sum_gpu_instances_for_pids_raw(&instances, &[4242]);
        assert_eq!(external_gpu_from_raw_totals(total, own), 0.0);
    }

    #[test]
    fn external_gpu_subtracts_unclamped_raw_totals() {
        // Worker 80% + other processes 70%: raw total is 150 and raw worker
        // share is 80, so external load must be 70 (not 100 - 80 = 20).
        let instances = vec![
            gpu_instance(100, 80.0), // worker
            gpu_instance(200, 45.0), // other process
            gpu_instance(300, 25.0), // another process
        ];
        let raw_total = sum_gpu_instances_raw(&instances);
        let raw_worker = sum_gpu_instances_for_pids_raw(&instances, &[100]);
        assert_eq!(raw_total, 150.0);
        assert_eq!(raw_worker, 80.0);
        assert_eq!(external_gpu_from_raw_totals(raw_total, raw_worker), 70.0);
        // The clamped total is still 100 for display/idle purposes.
        assert_eq!(sum_gpu_instances_total(&instances), 100.0);
        // Clamp the final difference at 100 when others exceed it.
        let heavy = vec![gpu_instance(100, 10.0), gpu_instance(200, 140.0)];
        assert_eq!(
            external_gpu_from_raw_totals(
                sum_gpu_instances_raw(&heavy),
                sum_gpu_instances_for_pids_raw(&heavy, &[100]),
            ),
            100.0
        );
        // Non-finite entries never contribute to raw totals.
        let nan = vec![
            ("pid_1_luid_0".to_string(), f64::NAN),
            ("pid_2_luid_0".to_string(), f64::INFINITY),
        ];
        assert_eq!(sum_gpu_instances_raw(&nan), 0.0);
        assert_eq!(sum_gpu_instances_for_pids_raw(&nan, &[1]), 0.0);
    }

    #[test]
    fn dir_size_counts_files() {
        let dir = std::env::temp_dir().join(format!("wai-dirsize-{}", std::process::id()));
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.join("a.bin"), vec![0u8; 10]).unwrap();
        std::fs::write(sub.join("b.bin"), vec![0u8; 25]).unwrap();
        assert_eq!(dir_size(&dir), 35);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
