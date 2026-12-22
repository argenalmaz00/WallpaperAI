// Controller: loading, polling, settings side effects and shared service calls.
// Pages call these helpers and subscribe to the store for updates.

import * as api from './api.js';
import { setState, getState, emit } from './store.js';
import { t, setLang } from './i18n.js';
import { toast } from './ui.js';
import { isTerminal } from './format.js';

const FAST_MS = 1200;
const SLOW_EVERY = 5;      // ticks: schedules, logs, app metrics, service state
const CATALOG_EVERY = 15;  // ticks: models + LoRAs
const HISTORY_EVERY = 15;  // ticks: background history refresh

let pollTimer = null;
let ticking = false;
let tickCount = 0;
let lastServiceStart = 0;
let lastAgentTry = 0;
let prevJobStates = new Map();
let lastCompletedSeen = null;
let historySeq = 0;
let loadingAll = null;

const media = window.matchMedia('(prefers-color-scheme: dark)');

/* ==========================================================================
   Theme + language
   ========================================================================== */
export function resolveDark(theme) {
  if (theme === 'dark') return true;
  if (theme === 'light') return false;
  return media.matches;
}

export function applyThemeSetting(theme) {
  const dark = resolveDark(theme || 'system');
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  setState({ dark });
}

// Re-resolve the system theme live when the setting is "system".
media.addEventListener('change', () => {
  const s = getState().settings;
  if (!s || !s.theme || s.theme === 'system') applyThemeSetting('system');
});

export function resolveLang(setting) {
  const v = String(setting || 'auto').trim().toLowerCase();
  if (v === 'ru' || v === 'en') return v;
  return api.systemLanguage();
}

function applyLanguageSetting(setting) {
  const lang = resolveLang(setting);
  setLang(lang);
  document.documentElement.lang = lang;
  setState({ lang });
}

/** Applies a Settings object from the service and pushes native side effects. */
export function applySettings(settings) {
  if (!settings) return;
  setState({ settings });
  api.setCloseToTray(Boolean(settings.close_to_tray));
  applyLanguageSetting(settings.language);
  applyThemeSetting(settings.theme);
}

/* ==========================================================================
   Fetchers
   ========================================================================== */
function sortJobs(jobs) {
  const rank = { running: 0, queued: 1 };
  return [...(jobs || [])].sort((a, b) => {
    const ra = rank[a.status] ?? 2;
    const rb = rank[b.status] ?? 2;
    if (ra !== rb) return ra - rb;
    return String(b.created_at || '').localeCompare(String(a.created_at || ''));
  });
}

export async function refreshStatus() {
  const res = await api.request({ cmd: 'GET_STATUS' });
  setState({ status: res.status || null });
  return res.status;
}

export async function refreshJobs() {
  const res = await api.request({ cmd: 'GET_JOBS', limit: 40 });
  const jobs = sortJobs(res.jobs);
  setState({ jobs });
  return jobs;
}

export async function refreshSettings() {
  const res = await api.request({ cmd: 'GET_SETTINGS' });
  applySettings(res.settings);
  return res.settings;
}

export async function refreshModels() {
  const res = await api.request({ cmd: 'GET_MODELS' });
  setState({ models: res.models || [], modelsDir: res.models_dir || '' });
  return res.models || [];
}

export async function refreshLoras() {
  const res = await api.request({ cmd: 'GET_LORAS' });
  setState({ loras: res.loras || [], lorasDir: res.loras_dir || '' });
  return res.loras || [];
}

export async function refreshDevices() {
  const res = await api.request({ cmd: 'GET_DEVICES' }, 60_000);
  setState({ devices: res.devices || [] });
  return res.devices || [];
}

export async function refreshMonitors() {
  const res = await api.request({ cmd: 'GET_MONITORS' });
  setState({ monitors: res.monitors || [] });
  return res.monitors || [];
}

export async function refreshSchedules() {
  const res = await api.request({ cmd: 'GET_SCHEDULES' });
  setState({ schedules: res.schedules || [] });
  return res.schedules || [];
}

export async function refreshLogs(lines = 400) {
  const res = await api.request({ cmd: 'GET_LOGS', lines });
  setState({ logs: res.lines || [] });
  return res.lines || [];
}

export async function refreshMetrics() {
  const res = await api.request({ cmd: 'GET_SYSTEM_METRICS' });
  setState({ metrics: res.metrics || null });
  return res.metrics;
}

export async function refreshAppMetrics() {
  const res = await api.request({ cmd: 'GET_APP_METRICS' });
  setState({ appMetrics: res.metrics || null });
  return res.metrics;
}

export async function refreshHistory(text) {
  const q = text !== undefined ? String(text) : String(getState().historyText || '');
  if (text !== undefined) setState({ historyText: q });
  const seq = ++historySeq;
  const res = await api.request({ cmd: 'GET_HISTORY', query: { text: q, limit: 80, offset: 0 } });
  if (seq !== historySeq) return null; // a newer search superseded this response
  const items = res.items || [];
  setState({ history: items });
  return items;
}

export async function refreshServiceState() {
  try {
    const state = await api.serviceState();
    setState({ service: state });
    return state;
  } catch {
    return getState().service;
  }
}

/* ==========================================================================
   Full load
   ========================================================================== */
export async function loadAll() {
  if (loadingAll) return loadingAll;
  loadingAll = (async () => {
    // Settings are mandatory; everything else is best-effort.
    let settings;
    try {
      const res = await api.request({ cmd: 'GET_SETTINGS' });
      settings = res.settings;
    } catch (err) {
      setState({ bootError: err, connected: false });
      throw err;
    }
    applySettings(settings);

    const results = await Promise.allSettled([
      refreshStatus(),
      refreshJobs(),
      refreshModels(),
      refreshLoras(),
      refreshDevices(),
      refreshMonitors(),
      refreshSchedules(),
      refreshHistory(),
      refreshLogs(),
      refreshMetrics(),
      refreshAppMetrics(),
      refreshServiceState(),
    ]);

    const status = getState().status;
    lastCompletedSeen = status?.last_completed_job?.id ?? null;
    prevJobStates = new Map(getState().jobs.map((j) => [j.id, j.status]));
    const everConnected = getState().everConnected;
    const patch = {
      connected: true,
      everConnected: true,
      bootError: null,
      lastCompletedJobId: lastCompletedSeen,
    };
    if (!everConnected) patch.onboarding = !settings.first_run_done;
    setState(patch);

    if (!everConnected) {
      // Existing installations that already have models skip onboarding.
      const models = getState().models;
      if (!settings.first_run_done && models.some((m) => m.status === 'ready')) {
        try { await finishFirstRun(); } catch { /* non-fatal */ }
      }
    }

    setLastErrors(results);
    emit('loaded', { initial: !everConnected, settings: getState().settings });
    return settings;
  })();
  try {
    return await loadingAll;
  } finally {
    loadingAll = null;
  }
}

function setLastErrors(results) {
  for (const r of results) {
    if (r.status === 'rejected') {
      const kind = r.reason?.kind;
      if (kind !== 'unavailable' && kind !== 'timeout') {
        console.warn('[actions] refresh failed:', r.reason);
      }
    }
  }
}

/** Re-fetch everything while already connected (Refresh command, manual retry). */
export async function refreshAll({ notify = false } = {}) {
  try {
    await loadAll();
    if (notify) toast.success(t('common.cmd.refresh'));
  } catch (err) {
    if (notify) toast.error(api.humanError(err));
  }
}

/* ==========================================================================
   Onboarding
   ========================================================================== */
export async function finishFirstRun() {
  const s = getState().settings;
  if (!s) return null;
  if (s.first_run_done) {
    setState({ onboarding: false });
    return s;
  }
  const next = { ...s, first_run_done: true };
  const res = await api.request({ cmd: 'UPDATE_SETTINGS', settings: next });
  applySettings(res.settings);
  setState({ onboarding: false });
  return res.settings;
}

export async function restartOnboarding() {
  const s = getState().settings;
  if (!s) return;
  const next = { ...s, first_run_done: false };
  const res = await api.request({ cmd: 'UPDATE_SETTINGS', settings: next });
  applySettings(res.settings);
  setState({ onboarding: true });
}

/* ==========================================================================
   Settings update
   ========================================================================== */
export async function updateSettings(next, { notify = false } = {}) {
  const res = await api.request({ cmd: 'UPDATE_SETTINGS', settings: next });
  applySettings(res.settings);
  await Promise.allSettled([
    refreshDevices(),
    refreshSchedules(),
    refreshHistory(),
    refreshMetrics(),
    refreshAppMetrics(),
  ]);
  if (notify) toast.success(t('common.toast.settingsSaved'));
  emit('settings:saved', res.settings);
  return res.settings;
}

/* ==========================================================================
   Polling
   ========================================================================== */
function handleOffline(reason) {
  const wasConnected = getState().connected;
  if (reason?.kind && reason.kind !== 'unavailable' && reason.kind !== 'timeout') {
    // A protocol/invalid error is not an offline condition; surface it once.
    if (wasConnected) console.warn('[actions] status error:', reason);
  }
  if (wasConnected) {
    toast.warning(t('common.toast.connectionLost'), { detail: t('common.toast.connectionLostBody') });
  }
  if (wasConnected || getState().status) setState({ connected: false });
  else setState({ connected: false });

  const now = Date.now();
  if (now - lastServiceStart > 15_000) {
    lastServiceStart = now;
    api.startService().catch(() => {});
  }
  if (tickCount % 4 === 0) refreshServiceState();
}

function detectJobEvents(jobs, status) {
  // 1. Newly completed job announced by the service (most reliable signal).
  const lc = status?.last_completed_job;
  if (lc && lc.id && lc.id !== lastCompletedSeen) {
    lastCompletedSeen = lc.id;
    setState({ lastCompletedJobId: lc.id });
    emit('job:done', lc);
  }

  // 2. Terminal transitions for failure / cancellation / interruption.
  let sawTerminal = false;
  for (const job of jobs) {
    const prev = prevJobStates.get(job.id);
    if (prev && !isTerminal(prev) && isTerminal(job.status)) {
      sawTerminal = true;
      if (job.status !== 'completed') emit('job:failed', job);
    }
  }
  prevJobStates = new Map(jobs.map((j) => [j.id, j.status]));
  if (sawTerminal) {
    refreshHistory().catch(() => {});
    refreshLogs().catch(() => {});
  }
}

function maybeEnsureAgent(status) {
  if (!status || status.agent_online) return;
  const now = Date.now();
  if (now - lastAgentTry < 8000) return;
  lastAgentTry = now;
  api.ensureAgent().then((pid) => {
    if (pid) console.info('[WallpaperAI] started user agent, pid', pid);
  }).catch(() => {});
}

async function tick() {
  if (ticking) return;
  ticking = true;
  tickCount += 1;

  try {
    const [statusRes, jobsRes] = await Promise.allSettled([
      api.request({ cmd: 'GET_STATUS' }),
      api.request({ cmd: 'GET_JOBS', limit: 40 }),
    ]);

    if (statusRes.status === 'rejected') {
      handleOffline(statusRes.reason);
      return;
    }

    const status = statusRes.value.status || null;
    const jobs = jobsRes.status === 'fulfilled' ? sortJobs(jobsRes.value.jobs) : getState().jobs;
    const wasConnected = getState().connected;

    if (!wasConnected) {
      toast.success(t('common.toast.connected'));
      setState({ connected: true });
      try {
        await loadAll();
      } catch { /* next tick will retry */ }
      return;
    }

    setState({ status, jobs });
    detectJobEvents(jobs, status);
    maybeEnsureAgent(status);

    // Slow refresh
    if (tickCount % SLOW_EVERY === 0) {
      Promise.allSettled([
        refreshSchedules(),
        refreshMonitors(),
        refreshLogs(),
        refreshMetrics(),
        refreshAppMetrics(),
        refreshServiceState(),
      ]);
    }
    if (tickCount % CATALOG_EVERY === 0) {
      Promise.allSettled([refreshModels(), refreshLoras()]);
    }
    if (tickCount % HISTORY_EVERY === 0) {
      // Do not fight with an in-flight generation's transitions, just keep the gallery fresh.
      refreshHistory().catch(() => {});
    }
  } catch (err) {
    console.warn('[actions] tick failed', err);
  } finally {
    ticking = false;
  }
}

export function startPolling() {
  if (pollTimer) return;
  // Run one tick quickly after boot, then every 1.2 s.
  setTimeout(() => { tick(); }, 400);
  pollTimer = setInterval(tick, FAST_MS);
}

export function stopPolling() {
  if (pollTimer) clearInterval(pollTimer);
  pollTimer = null;
}

export function forceTick() {
  tick();
}

/* ==========================================================================
   Common service actions with toasts
   ========================================================================== */
export async function cancelActiveJob() {
  try {
    const id = getState().status?.active_job?.id || getState().jobs.find((j) => j.status === 'running')?.id || '';
    await api.request({ cmd: 'CANCEL_GENERATION', job_id: id });
    toast.info(t('common.toast.cancelled'));
    forceTick();
    return true;
  } catch (err) {
    toast.error(api.humanError(err));
    return false;
  }
}

export async function applyWallpaper(path) {
  if (!path) return false;
  try {
    await api.request({ cmd: 'APPLY_WALLPAPER', path, fit: null, monitor_id: null });
    toast.success(t('common.toast.applyRequested'));
    forceTick();
    return true;
  } catch (err) {
    toast.error(api.humanError(err));
    return false;
  }
}

export async function saveImageAs(path) {
  const { saveImageWithDialog, suggestedImageName } = await import('./ui.js');
  return saveImageWithDialog(path, suggestedImageName(path));
}
