// Global application state, a tiny subscription store and persistent UI prefs.

const state = {
  // Boot / connection
  booted: false,
  boot: null,               // bootstrap() result: paths, version, startHidden, closeToTray
  connected: false,
  everConnected: false,
  starting: false,           // service answered Ping but is still loading its state
  service: { installed: null, running: null },
  bootError: null,

  // Service data (mirrors wallpaper-core types)
  status: null,             // ServiceStatus
  jobs: [],                 // Job[]
  settings: null,           // Settings
  models: [],               // ModelRecord[]
  modelsDir: '',
  loras: [],                // LoraRecord[]
  lorasDir: '',
  imagesDir: '',            // effective output folder for generated images
  devices: [],              // DeviceInfo[]
  monitors: [],             // MonitorInfo[]
  schedules: [],            // Schedule[]
  history: [],              // HistoryRecord[]
  logs: [],                 // string[]
  metrics: null,            // SystemMetrics
  appMetrics: null,         // AppMetrics

  // UI state
  page: 'studio',
  lang: 'en',
  dark: true,
  onboarding: false,
  navBadges: { activity: 0, schedules: 0 },
  lastCompletedJobId: null,
};

const subscribers = new Set();
const events = new Map();

/** Subscribe to state changes: fn(state, changedKeys:Set<string>). Returns unsubscribe. */
export function subscribe(fn) {
  subscribers.add(fn);
  return () => subscribers.delete(fn);
}

export function getState() {
  return state;
}

/** Shallow-merge a patch. Emits only when something actually changed. */
export function setState(patch, meta = {}) {
  const changed = new Set();
  for (const key of Object.keys(patch)) {
    const next = patch[key];
    const prev = state[key];
    if (!Object.is(prev, next)) {
      state[key] = next;
      changed.add(key);
    }
  }
  if (changed.size > 0) {
    for (const fn of [...subscribers]) {
      try { fn(state, changed, meta); } catch (e) { console.error('[store] subscriber failed', e); }
    }
    emit('state', { changed, meta });
  }
  return changed;
}

/** Lightweight event bus for one-off events (job:done, toast, navigate, etc.). */
export function emit(event, detail) {
  const set = events.get(event);
  if (!set) return;
  for (const fn of [...set]) {
    try { fn(detail); } catch (e) { console.error(`[store] event "${event}" failed`, e); }
  }
}

export function on(event, fn) {
  let set = events.get(event);
  if (!set) {
    set = new Set();
    events.set(event, set);
  }
  set.add(fn);
  return () => set.delete(fn);
}

/* ------------------------------ UI preferences ----------------------------- */
const PREFS_KEY = 'wallpaperai.ui.v2';

const defaultPrefs = {
  sidebarCollapsed: false,
  historyThumb: 250,      // target thumbnail width in CSS px
  historyView: 'grid',    // grid | compact
  studioInspector: true,  // right hand generation panel
  logsFollow: true,
};

function readPrefs() {
  try {
    const raw = localStorage.getItem(PREFS_KEY);
    if (!raw) return { ...defaultPrefs };
    const parsed = JSON.parse(raw);
    return { ...defaultPrefs, ...(parsed && typeof parsed === 'object' ? parsed : {}) };
  } catch {
    return { ...defaultPrefs };
  }
}

export const prefs = readPrefs();

export function savePrefs(patch) {
  if (patch) Object.assign(prefs, patch);
  try { localStorage.setItem(PREFS_KEY, JSON.stringify(prefs)); } catch { /* storage may be disabled */ }
}

export function persistSession(key, value) {
  try {
    if (value === null || value === undefined) sessionStorage.removeItem(`wallpaperai.${key}`);
    else sessionStorage.setItem(`wallpaperai.${key}`, JSON.stringify(value));
  } catch { /* ignore */ }
}

export function readSession(key, fallback = null) {
  try {
    const raw = sessionStorage.getItem(`wallpaperai.${key}`);
    if (raw === null) return fallback;
    return JSON.parse(raw);
  } catch {
    return fallback;
  }
}
