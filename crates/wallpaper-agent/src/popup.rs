//! Non-activating desktop notification popup for quiet/background generation.
//!
//! The agent runs the only interactive-session UI, so it owns this small
//! topmost card in the bottom-right corner of the work area. It shows the
//! prompt, live stage/step progress with a determinate or indeterminate GDI
//! progress bar, and a real Cancel button that requests cancellation of the
//! active/queued quiet job through the service. Ordinary foreground generation
//! in the open GUI window never creates this popup (the service only returns a
//! `notification_job` for quiet/background work when notifications are on).

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use wallpaper_core::{Job, JobStatus};
use windows::core::w;
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    GetDC,
    GetDeviceCaps, InvalidateRect, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    FF_DONTCARE, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT, HGDIOBJ, LOGPIXELSX,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, KillTimer,
    LoadCursorW, RegisterClassW, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
    ShowWindow, SystemParametersInfoW, CREATESTRUCTW, GWLP_USERDATA, HMENU, HWND_TOPMOST,
    IDC_ARROW, MA_NOACTIVATE, SPI_GETWORKAREA, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    WM_COMMAND, WM_DESTROY, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCCREATE, WM_NCDESTROY, WM_PAINT,
    WM_TIMER, WNDCLASSW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_TABSTOP, WS_VISIBLE, BN_CLICKED, WINDOW_EX_STYLE,
};

const IDC_CANCEL: usize = 1;
const TIMER_ANIM: usize = 1;

#[derive(Clone, Debug, PartialEq)]
struct PopupView {
    title: String,
    prompt: String,
    status: String,
    stage: String,
    progress: Option<f32>,
}

impl PopupView {
    fn from_job(job: &Job) -> Self {
        Self {
            title: if job.params.quiet {
                "Wallpaper AI - Quiet generation".into()
            } else {
                "Wallpaper AI - Background generation".into()
            },
            prompt: job.params.prompt.clone(),
            status: format_status(job),
            stage: job.stage.clone(),
            progress: progress_fraction(job),
        }
    }
}

/// Human-readable status line for the popup.
fn format_status(job: &Job) -> String {
    let elapsed = fmt_elapsed(job.elapsed_ms);
    if job.stage == "cancelling" {
        return "Cancelling...".into();
    }
    match job.status {
        JobStatus::Queued => "Waiting in queue".into(),
        JobStatus::Running => match job.stage.as_str() {
            "starting" => format!("Starting inference worker - {elapsed}"),
            "loading" => format!("Loading model - {elapsed}"),
            "sampling" | "" => {
                if job.progress_total > 0 {
                    let pct = (progress_fraction(job).unwrap_or(0.0) * 100.0).round() as u32;
                    format!(
                        "Generating image - step {}/{} ({}%) - {}",
                        job.progress_step, job.progress_total, pct, elapsed
                    )
                } else {
                    format!("Generating image - {elapsed}")
                }
            }
            other => format!("{} - {}", stage_label(other), elapsed),
        },
        JobStatus::Completed => "Completed".into(),
        JobStatus::Failed => job
            .error
            .clone()
            .unwrap_or_else(|| "Generation failed".into()),
        JobStatus::Cancelled => "Cancelled".into(),
        JobStatus::Interrupted => job
            .error
            .clone()
            .unwrap_or_else(|| "Interrupted".into()),
    }
}

fn stage_label(stage: &str) -> String {
    let mut chars = stage.replace('_', " ").chars().collect::<Vec<_>>();
    if let Some(first) = chars.first_mut() {
        *first = first.to_ascii_uppercase();
    }
    chars.into_iter().collect()
}

fn fmt_elapsed(ms: u64) -> String {
    if ms < 60_000 {
        format!("{:.1} s", ms as f64 / 1000.0)
    } else {
        let secs = ms / 1000;
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

/// Determinate progress (0..=1) once the sampler reports steps; `None` means
/// an indeterminate phase (queued, loading, cancelling).
fn progress_fraction(job: &Job) -> Option<f32> {
    if job.status != JobStatus::Running || job.stage == "cancelling" {
        return None;
    }
    if job.progress_total > 0 {
        Some((job.progress_step as f32 / job.progress_total as f32).clamp(0.0, 1.0))
    } else {
        None
    }
}

struct Fonts {
    title: HFONT,
    body: HFONT,
}

struct Shared {
    model: Mutex<Model>,
    fonts: Fonts,
    button: AtomicIsize,
    scale: f32,
    width: i32,
    height: i32,
    margin: i32,
}

#[derive(Default)]
struct Model {
    visible: bool,
    job_id: Option<String>,
    title: String,
    prompt: String,
    status: String,
    progress: Option<f32>,
    stage: String,
    cancelling: bool,
    cancel_requested: bool,
    phase: u64,
}

impl Drop for Shared {
    fn drop(&mut self) {
        unsafe {
            for f in [self.fonts.title, self.fonts.body] {
                if !f.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(f.0));
                }
            }
        }
    }
}

/// Owns the notification popup window. Must be created, updated and dropped on
/// the agent's UI thread (the thread owning the message queue).
pub struct NotificationPopup {
    hwnd: HWND,
    shared: Arc<Shared>,
}

impl NotificationPopup {
    pub fn new() -> Self {
        // SAFETY: all Win32 calls below run on the agent's UI thread and pass
        // valid, correctly sized structures. GDI handles are freed in `Drop`.
        unsafe {
            let scale = screen_scale();
            let px = |v: f32| -> i32 { (v * scale).round() as i32 };
            let margin = px(18.0);
            let width = px(420.0);
            let height = px(160.0);
            let button_w = px(104.0);
            let button_h = px(30.0);
            let button_x = width - margin - button_w;
            let button_y = px(116.0);

            let fonts = Fonts {
                title: make_font(px(16.0), FW_SEMIBOLD.0 as i32),
                body: make_font(px(13.0), FW_NORMAL.0 as i32),
            };
            let shared = Arc::new(Shared {
                model: Mutex::new(Model::default()),
                fonts,
                button: AtomicIsize::new(0),
                scale,
                width,
                height,
                margin,
            });

            let Ok(module) = GetModuleHandleW(None) else {
                return Self::detached();
            };
            let hinstance = HINSTANCE(module.0);
            let wc = WNDCLASSW {
                lpfnWndProc: Some(notify_wnd_proc),
                hInstance: hinstance,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: w!("WallpaperAINotifyWindow"),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            // The window takes ownership of one Arc clone through WM_NCCREATE
            // and releases it in WM_NCDESTROY.
            let ctx = Box::into_raw(Box::new(Arc::clone(&shared)));
            let hwnd = match CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("WallpaperAINotifyWindow"),
                w!("Wallpaper AI"),
                WS_POPUP,
                0,
                0,
                width,
                height,
                None,
                None,
                Some(hinstance),
                Some(ctx as *const c_void),
            ) {
                Ok(h) => h,
                Err(e) => {
                    tracing::warn!("Could not create notification popup: {e}");
                    // WM_NCDESTROY normally frees `ctx`; creation failed before
                    // the window existed, so reclaim it here.
                    let _ = Box::from_raw(ctx);
                    return Self::detached();
                }
            };

            let button = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BUTTON"),
                w!("Cancel"),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                button_x,
                button_y,
                button_w,
                button_h,
                Some(hwnd),
                Some(HMENU(IDC_CANCEL as *mut c_void)),
                Some(hinstance),
                None,
            )
            .unwrap_or_default();
            shared.button.store(button.0 as isize, Ordering::SeqCst);
            if !button.0.is_null() {
                use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_SETFONT};
                SendMessageW(
                    button,
                    WM_SETFONT,
                    Some(WPARAM(shared.fonts.body.0 as usize)),
                    Some(LPARAM(1)),
                );
            }

            Self { hwnd, shared }
        }
    }

    fn detached() -> Self {
        // No window could be created: methods become no-ops.
        let fonts = Fonts {
            title: HFONT(std::ptr::null_mut()),
            body: HFONT(std::ptr::null_mut()),
        };
        Self {
            hwnd: HWND(std::ptr::null_mut()),
            shared: Arc::new(Shared {
                model: Mutex::new(Model::default()),
                fonts,
                button: AtomicIsize::new(0),
                scale: 1.0,
                width: 0,
                height: 0,
                margin: 0,
            }),
        }
    }

    /// Show/update the popup for `job`, or hide it when `None` (job finished,
    /// failed, was cancelled, notifications turned off, or agent exiting).
    pub fn sync(&self, job: Option<&Job>) {
        if self.hwnd.0.is_null() {
            return;
        }
        match job {
            Some(job) => {
                let view = PopupView::from_job(job);
                let (changed, became_visible, new_job, button_changed, cancelling) = {
                    let mut m = self.shared.model.lock().unwrap();
                    let new_job = m.job_id.as_deref() != Some(job.id.as_str());
                    if new_job {
                        m.job_id = Some(job.id.clone());
                        m.cancelling = false;
                        m.cancel_requested = false;
                        m.phase = 0;
                    }
                    let was_cancelling = m.cancelling;
                    if view.stage == "cancelling" {
                        m.cancelling = true;
                    }
                    let status = if m.cancelling {
                        "Cancelling...".to_string()
                    } else {
                        view.status.clone()
                    };
                    let became_visible = !m.visible;
                    if became_visible {
                        m.visible = true;
                    }
                    let changed = new_job
                        || became_visible
                        || m.title != view.title
                        || m.prompt != view.prompt
                        || m.status != status
                        || m.progress != view.progress
                        || was_cancelling != m.cancelling;
                    m.title = view.title;
                    m.prompt = view.prompt;
                    m.status = status;
                    m.progress = view.progress;
                    m.stage = view.stage;
                    (
                        changed,
                        became_visible,
                        new_job,
                        was_cancelling != m.cancelling,
                        m.cancelling,
                    )
                };
                unsafe {
                    if became_visible {
                        position_bottom_right(
                            self.hwnd,
                            self.shared.width,
                            self.shared.height,
                            self.shared.margin,
                        );
                        SetTimer(Some(self.hwnd), TIMER_ANIM, 60, None);
                    }
                    if new_job || became_visible || button_changed {
                        self.update_button(cancelling);
                    }
                    if changed {
                        let _ = InvalidateRect(Some(self.hwnd), None, false);
                        let _ = UpdateWindow(self.hwnd);
                    }
                }
            }
            None => self.hide(),
        }
    }

    pub fn hide(&self) {
        if self.hwnd.0.is_null() {
            return;
        }
        let was_visible = {
            let mut m = self.shared.model.lock().unwrap();
            let was = m.visible;
            m.visible = false;
            m.job_id = None;
            m.cancelling = false;
            m.cancel_requested = false;
            m.status.clear();
            m.progress = None;
            m.phase = 0;
            was
        };
        if was_visible {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.update_button(false);
        }
    }

    /// Consume a pending Cancel click, returning the job id to cancel.
    pub fn take_cancel_request(&self) -> Option<String> {
        let mut m = self.shared.model.lock().unwrap();
        if m.cancel_requested {
            m.cancel_requested = false;
            m.job_id.clone()
        } else {
            None
        }
    }

    /// The service rejected/failed to deliver the cancellation request; let
    /// the user press Cancel again.
    #[allow(dead_code)]
    pub fn cancel_failed(&self) {
        let changed = {
            let mut m = self.shared.model.lock().unwrap();
            if m.cancelling && m.job_id.is_some() {
                m.cancelling = false;
                m.cancel_requested = false;
                true
            } else {
                false
            }
        };
        if changed {
            self.update_button(false);
            if !self.hwnd.0.is_null() {
                unsafe {
                    let _ = InvalidateRect(Some(self.hwnd), None, false);
                    let _ = UpdateWindow(self.hwnd);
                }
            }
        }
    }

    fn update_button(&self, cancelling: bool) {
        let b = self.shared.button.load(Ordering::SeqCst);
        if b == 0 {
            return;
        }
        unsafe {
            let hwnd = HWND(b as *mut c_void);
            let _ = EnableWindow(hwnd, !cancelling);
            let _ = SetWindowTextW(
                hwnd,
                if cancelling {
                    w!("Cancelling...")
                } else {
                    w!("Cancel")
                },
            );
        }
    }
}

impl Drop for NotificationPopup {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND(std::ptr::null_mut());
        }
    }
}

unsafe fn screen_scale() -> f32 {
    let hdc = GetDC(None);
    let dpi = if hdc.0.is_null() {
        96
    } else {
        let d = GetDeviceCaps(Some(hdc), LOGPIXELSX);
        let _ = ReleaseDC(None, hdc);
        if d > 48 { d } else { 96 }
    };
    (dpi as f32 / 96.0).clamp(0.75, 3.0)
}

unsafe fn make_font(height: i32, weight: i32) -> HFONT {
    CreateFontW(
        -height.max(8),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        (FF_DONTCARE.0 | DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
        w!("Segoe UI"),
    )
}

unsafe fn position_bottom_right(hwnd: HWND, width: i32, height: i32, margin: i32) {
    let mut work = RECT::default();
    let ok = SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        Some(&mut work as *mut RECT as *mut c_void),
        Default::default(),
    )
    .is_ok()
        && work.right > work.left
        && work.bottom > work.top;
    if !ok {
        work = RECT {
            left: 0,
            top: 0,
            right: windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                windows::Win32::UI::WindowsAndMessaging::SM_CXSCREEN,
            ),
            bottom: windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                windows::Win32::UI::WindowsAndMessaging::SM_CYSCREEN,
            ),
        };
    }
    let x = (work.right - width - margin).max(work.left + 4);
    let y = (work.bottom - height - margin).max(work.top + 4);
    let _ = SetWindowPos(
        hwnd,
        Some(HWND_TOPMOST),
        x,
        y,
        width,
        height,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
}

unsafe fn fill_rect(hdc: HDC, rc: &RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    if !brush.0.is_null() {
        FillRect(hdc, rc, brush);
        let _ = DeleteObject(HGDIOBJ(brush.0));
    }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | ((g as u32) << 8) | ((b as u32) << 16))
}

unsafe fn draw_text(
    hdc: HDC,
    text: &str,
    mut rc: RECT,
    color: COLORREF,
    flags: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT,
) {
    let mut buf: Vec<u16> = text.encode_utf16().collect();
    if buf.is_empty() {
        return;
    }
    SetTextColor(hdc, color);
    DrawTextW(hdc, &mut buf, &mut rc, flags);
}

unsafe fn paint(hwnd: HWND, shared: &Shared) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    if hdc.0.is_null() {
        return;
    }
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let w = client.right - client.left;
    let h = client.bottom - client.top;
    let (title, prompt, status, progress, phase) = {
        let m = shared.model.lock().unwrap();
        (
            m.title.clone(),
            m.prompt.clone(),
            m.status.clone(),
            m.progress,
            m.phase,
        )
    };
    let s = shared.scale;
    let px = |v: f32| -> i32 { (v * s).round() as i32 };

    // Card background with a subtle 1 px frame.
    let full = RECT { left: 0, top: 0, right: w, bottom: h };
    fill_rect(hdc, &full, rgb(78, 82, 96));
    let card = RECT { left: 1, top: 1, right: w - 1, bottom: h - 1 };
    fill_rect(hdc, &card, rgb(30, 30, 34));

    SetBkMode(hdc, TRANSPARENT);
    let margin = px(18.0);
    let base_flags = DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;

    let old_font = SelectObject(hdc, HGDIOBJ(shared.fonts.title.0));
    draw_text(
        hdc,
        &title,
        RECT { left: margin, top: px(14.0), right: w - margin, bottom: px(36.0) },
        rgb(245, 246, 250),
        base_flags | DT_END_ELLIPSIS,
    );
    let prev = SelectObject(hdc, HGDIOBJ(shared.fonts.body.0));
    draw_text(
        hdc,
        &prompt,
        RECT { left: margin, top: px(36.0), right: w - margin, bottom: px(57.0) },
        rgb(196, 200, 212),
        base_flags | DT_END_ELLIPSIS,
    );
    draw_text(
        hdc,
        &status,
        RECT { left: margin, top: px(62.0), right: w - margin, bottom: px(83.0) },
        rgb(222, 226, 238),
        base_flags | DT_END_ELLIPSIS,
    );

    // Progress track + fill (determinate) or sliding segment (indeterminate).
    let track = RECT {
        left: margin,
        top: px(92.0),
        right: w - margin,
        bottom: px(100.0),
    };
    fill_rect(hdc, &track, rgb(64, 68, 82));
    let tw = (track.right - track.left).max(1);
    let accent = rgb(96, 176, 255);
    if let Some(frac) = progress {
        let fw = ((tw as f32) * frac).round() as i32;
        if fw > 0 {
            let done = RECT {
                left: track.left,
                top: track.top,
                right: track.left + fw.min(tw),
                bottom: track.bottom,
            };
            fill_rect(hdc, &done, accent);
        }
    } else {
        let seg = (tw / 3).max(px(24.0));
        let cycle = (tw + seg) as i64;
        let speed = ((tw / 14).max(px(4.0))) as i64;
        let pos = ((phase as i64).wrapping_mul(speed) % cycle) as i32 - seg;
        let l = (track.left + pos).max(track.left);
        let r = (track.left + pos + seg).min(track.right);
        if r > l {
            let seg_rc = RECT { left: l, top: track.top, right: r, bottom: track.bottom };
            fill_rect(hdc, &seg_rc, accent);
        }
    }

    SelectObject(hdc, old_font);
    let _ = prev;
    let _ = EndPaint(hwnd, &ps);
}

unsafe fn shared_ptr(hwnd: HWND) -> *mut Arc<Shared> {
    GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Arc<Shared>
}

unsafe extern "system" fn notify_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            if !cs.lpCreateParams.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCDESTROY => {
            let p = shared_ptr(hwnd);
            if !p.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(p));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let p = shared_ptr(hwnd);
            if p.is_null() {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            paint(hwnd, &*p);
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as usize;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if id == IDC_CANCEL && code == BN_CLICKED {
                let p = shared_ptr(hwnd);
                if !p.is_null() {
                    let shared = &*p;
                    let mut m = shared.model.lock().unwrap();
                    if m.job_id.is_some() && !m.cancelling {
                        m.cancelling = true;
                        m.cancel_requested = true;
                        m.status = "Cancelling...".into();
                        let b = shared.button.load(Ordering::SeqCst);
                        drop(m);
                        if b != 0 {
                            let bh = HWND(b as *mut c_void);
                            let _ = EnableWindow(bh, false);
                            let _ = SetWindowTextW(bh, w!("Cancelling..."));
                        }
                        let _ = InvalidateRect(Some(hwnd), None, false);
                        let _ = UpdateWindow(hwnd);
                    }
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ANIM {
                let p = shared_ptr(hwnd);
                if !p.is_null() {
                    let shared = &*p;
                    let animate = {
                        let mut m = shared.model.lock().unwrap();
                        if m.visible && m.progress.is_none() {
                            m.phase = m.phase.wrapping_add(1);
                            true
                        } else {
                            false
                        }
                    };
                    if animate {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                        let _ = UpdateWindow(hwnd);
                    }
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wallpaper_core::GenerationParams;

    fn job(status: JobStatus, stage: &str, step: u32, total: u32, ms: u64) -> Job {
        Job {
            id: "job-1".into(),
            status,
            priority: 0,
            params: GenerationParams::default(),
            created_at: String::new(),
            started_at: None,
            finished_at: None,
            error: None,
            image_path: None,
            history_id: None,
            attempts: 1,
            stage: stage.into(),
            progress_step: step,
            progress_total: total,
            elapsed_ms: ms,
            worker_pid: None,
        }
    }

    #[test]
    fn status_and_progress_render_live_stage_and_steps() {
        let running = job(JobStatus::Running, "sampling", 5, 20, 1500);
        assert_eq!(progress_fraction(&running), Some(0.25));
        let s = format_status(&running);
        assert!(s.contains("step 5/20"), "{s}");
        assert!(s.contains("25%"), "{s}");
        assert!(s.contains("1.5 s"), "{s}");

        let queued = job(JobStatus::Queued, "queued", 0, 0, 0);
        assert_eq!(progress_fraction(&queued), None);
        assert_eq!(format_status(&queued), "Waiting in queue");

        let loading = job(JobStatus::Running, "loading", 0, 0, 200);
        assert_eq!(progress_fraction(&loading), None);
        assert!(format_status(&loading).starts_with("Loading model"));

        let cancelling = job(JobStatus::Running, "cancelling", 5, 20, 1600);
        assert_eq!(progress_fraction(&cancelling), None);
        assert_eq!(format_status(&cancelling), "Cancelling...");
    }

    #[test]
    fn quiet_and_background_jobs_get_distinct_titles() {
        let mut j = job(JobStatus::Running, "sampling", 1, 20, 100);
        j.params.quiet = true;
        assert!(PopupView::from_job(&j).title.contains("Quiet"));
        j.params.quiet = false;
        j.params.source = "tray".into();
        assert!(PopupView::from_job(&j).title.contains("Background"));
    }
}
