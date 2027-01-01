// Application shell: boot, titlebar, sidebar, page router, polling, palette.

import { icon, setIcon } from './icons.js';
import { t, tc, setLang, getLang } from './i18n.js';
import * as api from './api.js';
import { getState, setState, subscribe, on, prefs, savePrefs, persistSession, readSession } from './store.js';
import { navigate, setRouter } from './router.js';
import * as actions from './actions.js';
import * as ui from './ui.js';
import { esc, fmtDuration, statusTone } from './format.js';

import pageStudio from './pages/studio.js';
import pageHistory from './pages/history.js';
import pageSchedules from './pages/schedules.js';
import pageActivity, { liveJobCount } from './pages/activity.js';
import pageSettings from './pages/settings.js';
import pageWeather from './pages/weather.js';
import pageSetup from './pages/setup.js';

const PAGES = {
  studio: pageStudio,
  history: pageHistory,
  schedules: pageSchedules,
  activity: pageActivity,
  settings: pageSettings,
  weather: pageWeather,
  setup: pageSetup,
};

const NAV = [
  { group: 'create', items: ['studio', 'history', 'schedules'] },
  { group: 'system', items: ['activity', 'settings', 'weather'] },
];

let current = { page: null, instance: null, params: {} };
let paletteOpen = false;

/* ==========================================================================
   Helpers
   ========================================================================== */
function pageDef(id) {
  return PAGES[id] || PAGES.studio;
}

function pageTitle(id) {
  const def = pageDef(id);
  return t(def.titleKey || `common.nav.${id}`);
}

// Canonical active+queued count: deduplicates status.active_job / queued_jobs
// against the jobs list by id (see liveJobs in pages/activity.js).
function countActiveJobs(s) {
  return liveJobCount(s);
}

function activeJobOf(s) {
  return s.status?.active_job || (s.jobs || []).find((j) => j.status === 'running') || null;
}

// True while a generation started from Studio (source: 'manual') is running
// or queued. Scheduled, retry, tray, CLI, idle and lock jobs do not count.
function studioJobActive(s) {
  const list = [];
  if (s.status?.active_job) list.push(s.status.active_job);
  if (Array.isArray(s.status?.queued_jobs)) list.push(...s.status.queued_jobs);
  if (Array.isArray(s.jobs)) list.push(...s.jobs);
  return list.some((j) => j && (j.status === 'running' || j.status === 'queued') && j.params && j.params.source === 'manual');
}

/* ==========================================================================
   Shell rendering
   ========================================================================== */
let navRenderKey = '';

function renderNav() {
  const nav = document.getElementById('nav');
  if (!nav) return;
  const s = getState();
  if (s.onboarding) {
    if (navRenderKey !== 'onboarding') {
      nav.innerHTML = '';
      navRenderKey = 'onboarding';
    }
    return;
  }
  const studioBusy = studioJobActive(s);
  const activeCount = countActiveJobs(s);
  const enabledSchedules = (s.schedules || []).filter((x) => x.enabled).length;
  // Memoize: polling updates call renderNav constantly, and rebuilding the nav
  // would restart the Studio spinner animation.
  const key = JSON.stringify([
    s.page || '',
    activeCount,
    enabledSchedules,
    getLang(),
    studioBusy,
  ]);
  if (key === navRenderKey) return;
  const html = [];
  for (const group of NAV) {
    html.push(`<div class="nav-group"><div class="nav-group-label">${esc(t(`common.nav.group${group.group === 'create' ? 'Create' : 'System'}`))}</div>`);
    for (const id of group.items) {
      const def = pageDef(id);
      const label = pageTitle(id);
      let badge = '';
      if (id === 'activity' && activeCount > 0) badge = `<span class="nav-badge">${activeCount}</span>`;
      if (id === 'schedules' && enabledSchedules > 0) badge = `<span class="nav-badge neutral">${enabledSchedules}</span>`;
      const active = s.page === id ? ' active' : '';
      const busy = id === 'studio' && studioBusy;
      const tip = busy ? `${label} — ${t('common.nav.studioBusy')}` : label;
      const navIcon = busy
        ? `<span class="nav-spinner" aria-hidden="true">${ui.spinner(18)}</span>`
        : icon(def.icon || 'circle', 18);
      html.push(`
        <button class="nav-item${active}${busy ? ' is-busy' : ''}" type="button" data-page="${id}"${busy ? ' data-studio-busy="1"' : ''} data-tip="${esc(tip)}" data-tip-side="right" aria-label="${esc(tip)}" aria-current="${active ? 'page' : 'false'}">
          ${navIcon}
          <span class="nav-label">${esc(label)}</span>
          ${badge}
        </button>`);
    }
    html.push('</div>');
  }
  nav.innerHTML = html.join('');
  navRenderKey = key;
}

const SIDEBAR_FORCED_QUERY = '(max-width: 1120px)';

/** True when the window is narrow enough that CSS forces the collapsed rail. */
function sidebarForcedCollapsed() {
  return typeof window.matchMedia === 'function' && window.matchMedia(SIDEBAR_FORCED_QUERY).matches;
}

/**
 * Keeps the titlebar brand control in sync with sidebar state. The brand acts
 * as collapse/expand toggle only when it can actually change the layout; on
 * onboarding and on narrow windows (forced 72px rail) it stays a plain brand.
 */
function syncSidebarToggle() {
  const btn = document.getElementById('tb-brand');
  if (!btn) return;
  const s = getState();
  const onboarding = Boolean(s.onboarding);
  const forced = !onboarding && sidebarForcedCollapsed();
  const collapsed = Boolean(prefs.sidebarCollapsed) || forced;
  const interactive = !onboarding && !forced;
  const label = collapsed ? t('common.nav.expandSidebar') : t('common.nav.collapseSidebar');

  const use = btn.querySelector('.tb-brand-toggle use');
  if (use) use.setAttribute('href', `icons.svg#i-${collapsed ? 'panel-left-open' : 'panel-left-close'}`);
  btn.classList.toggle('is-static', !interactive);
  btn.disabled = !interactive;
  if (interactive) {
    btn.dataset.action = 'toggle-sidebar';
    btn.setAttribute('data-tip', label);
    btn.setAttribute('aria-label', label);
    btn.setAttribute('aria-controls', 'sidebar');
    btn.setAttribute('aria-expanded', String(!collapsed));
  } else {
    delete btn.dataset.action;
    btn.removeAttribute('data-tip');
    btn.removeAttribute('aria-controls');
    btn.removeAttribute('aria-expanded');
    btn.setAttribute('aria-label', 'Wallpaper AI');
  }
}

function watchSidebarBreakpoint() {
  if (typeof window.matchMedia !== 'function') return;
  const mq = window.matchMedia(SIDEBAR_FORCED_QUERY);
  const onChange = () => syncSidebarToggle();
  if (typeof mq.addEventListener === 'function') mq.addEventListener('change', onChange);
  else if (typeof mq.addListener === 'function') mq.addListener(onChange);
}

function renderSideBottom() {
  const host = document.getElementById('side-bottom');
  if (!host) return;
  const s = getState();
  const boot = s.boot;
  const collapsed = Boolean(prefs.sidebarCollapsed);
  const online = s.connected;
  const starting = !online && Boolean(s.starting);
  const dotCls = online ? 'dot-ok' : (starting || !s.everConnected ? 'dot-warn dot-pulse' : 'dot-danger');
  const title = online
    ? t('common.side.serviceOnline')
    : starting
      ? t('common.service.starting')
      : (s.everConnected ? t('common.side.serviceOffline') : t('common.service.connecting'));
  const version = boot?.version ? `v${boot.version}` : '';
  const sub = online
    ? version
    : starting
      ? (version || t('common.loading'))
      : (s.service?.installed === false ? t('common.status.missing') : version);
  host.innerHTML = `
    <button class="side-service${starting ? ' is-starting' : ''}" type="button" data-nav="activity" data-tip="${esc(title)}" data-tip-side="right">
      <span class="dot ${dotCls}"></span>
      <span class="side-service-text">
        <span class="side-service-title">${esc(title)}</span>
        <span class="side-service-sub">${esc(sub || ' ')}</span>
      </span>
    </button>`;
  const app = document.getElementById('app');
  app.classList.toggle('side-collapsed', collapsed);
  syncSidebarToggle();
}

/* ==========================================================================
   Titlebar status pill
   ========================================================================== */
let lastPillKey = '';

function queuedJobsOf(s) {
  const fromStatus = Array.isArray(s.status?.queued_jobs) ? s.status.queued_jobs.filter(Boolean) : [];
  const fromJobs = (s.jobs || []).filter((j) => j && j.status === 'queued');
  return fromStatus.length >= fromJobs.length ? fromStatus : fromJobs;
}

function isSamplingLabel(info) {
  return Boolean(info && (info.stage === 'sampling' || (!info.stage && info.determinate)));
}

function jobProgressOf(job) {
  const params = job?.params || {};
  const total = Number(job?.progress_total) || Number(params.steps) || 0;
  const rawStep = Math.max(0, Number(job?.progress_step) || 0);
  const step = total > 0 ? Math.min(rawStep, total) : rawStep;
  const stage = String(job?.stage || '');
  const paused = stage === 'paused';
  const determinate = total > 0 && (stage === 'sampling' || rawStep > 0);
  const pct = determinate ? Math.max(0, Math.min(100, (step / total) * 100)) : 0;
  const elapsedMs = Math.max(0, Number(job?.elapsed_ms) || 0);
  let etaMs = null;
  if (!paused && determinate && total > step) {
    const declared = Number(job?.eta_ms);
    if (job?.eta_ms !== null && job?.eta_ms !== undefined && Number.isFinite(declared) && declared >= 0) {
      etaMs = declared;
    } else if (step > 0) {
      etaMs = Math.round((elapsedMs / step) * (total - step));
    }
  }
  return { params, total, rawStep, step, stage, paused, determinate, pct, elapsedMs, etaMs };
}

function activeJobLabel(info) {
  if (info.paused || info.stage === 'paused') return t('common.status.pausedJob');
  if (isSamplingLabel(info)) {
    return info.total > 0
      ? t('common.status.generatingStep', { step: info.step, total: info.total })
      : t('common.status.generating');
  }
  if (info.stage === 'loading') return t('common.status.loadingModel');
  if (info.stage === 'starting' || !info.stage) return t('common.status.startingWorker');
  return t('common.status.generating');
}

function activeJobStageText(stage) {
  if (stage === 'paused') return t('common.status.paused');
  if (stage === 'loading') return t('common.status.loading');
  if (stage === 'sampling') return t('common.status.sampling');
  if (stage === 'starting' || !stage) return t('common.status.starting');
  return t('common.status.running');
}

function workerStageText(stage) {
  const st = String(stage || '').trim();
  if (!st || st === 'idle' || st === 'stopped') return t('common.service.workerIdle');
  if (st === 'loading') return t('common.status.loading');
  if (st === 'sampling') return t('common.status.sampling');
  if (st === 'restarting') return t('common.status.restartingWorker');
  return st;
}

function activeJobSub(info, queued) {
  const parts = [];
  if (info.determinate) parts.push(`${Math.round(info.pct)}%`);
  parts.push(fmtDuration(info.elapsedMs));
  if (info.etaMs != null) parts.push(t('common.status.etaLeft', { time: fmtDuration(info.etaMs) }));
  if (queued > 0) parts.push(t('common.status.plusQueued', { count: queued }));
  return parts.join(' · ');
}

function tooltipText(lines) {
  return lines.filter((line) => line !== null && line !== undefined && String(line).trim() !== '').join('\n');
}

function deviceLines(s) {
  const lines = [];
  if (s.status?.device_summary) lines.push(t('common.status.tipDevice', { device: s.status.device_summary }));
  if (s.status?.model_summary) lines.push(t('common.status.tipModel', { model: s.status.model_summary }));
  return lines;
}

function activeJobTooltip(s, worker, info, queued, primary) {
  const lines = [primary];
  const prompt = String(info.params?.prompt || '').trim();
  if (prompt) lines.push(t('common.status.tipPrompt', { prompt }));
  if (info.paused || info.stage === 'paused') {
    lines.push(t('common.status.tipPausedJob'));
    if (info.total > 0) {
      lines.push(t('common.status.tipStep', { step: info.step, total: info.total, percent: Math.round(info.pct) }));
    }
  } else if (isSamplingLabel(info) && info.total > 0) {
    lines.push(t('common.status.tipStep', { step: info.step, total: info.total, percent: Math.round(info.pct) }));
  } else {
    lines.push(t('common.status.tipStage', { stage: activeJobStageText(info.stage) }));
  }
  if (info.params?.width && info.params?.height) {
    lines.push(t('common.status.tipSize', { width: info.params.width, height: info.params.height }));
  }
  lines.push(t('common.status.tipElapsed', { time: fmtDuration(info.elapsedMs) }));
  if (info.etaMs != null) lines.push(t('common.status.tipEta', { time: fmtDuration(info.etaMs) }));
  if (queued > 0) lines.push(t('common.status.tipQueue', { count: queued }));
  if (worker?.alive && worker.pid) lines.push(t('common.status.tipWorkerPid', { pid: worker.pid }));
  lines.push(...deviceLines(s));
  lines.push(t('common.status.tipOpenActivity'));
  return tooltipText(lines);
}

function idleTooltip(s, worker, { paused = false, loadedModel = '', workerError = '' } = {}) {
  const lines = [t('common.status.tipIdle')];
  if (paused) lines.push(t('common.status.tipPaused'));
  if (workerError) lines.push(t('common.status.tipWorkerError', { error: workerError }));
  if (loadedModel) lines.push(t('common.status.tipModelInMemory', { model: loadedModel }));
  else if (worker) lines.push(t('common.status.tipNoModel'));
  if (worker) {
    if (worker.alive) {
      if (worker.pid) lines.push(t('common.status.tipWorkerPid', { pid: worker.pid }));
      if (worker.stage) lines.push(t('common.status.tipWorkerStage', { stage: workerStageText(worker.stage) }));
    } else {
      const stage = String(worker.stage || '').trim();
      if (stage && stage !== 'idle' && stage !== 'stopped') {
        lines.push(t('common.status.tipWorkerStage', { stage: workerStageText(stage) }));
      } else {
        lines.push(t('common.status.tipWorkerStopped'));
      }
    }
  }
  lines.push(...deviceLines(s));
  lines.push(t('common.status.tipOpenActivity'));
  return tooltipText(lines);
}

function workerBusyTooltip(s, worker, primary, stageText) {
  const lines = [primary, t('common.status.tipStage', { stage: stageText })];
  if (worker?.alive && worker.pid) lines.push(t('common.status.tipWorkerPid', { pid: worker.pid }));
  lines.push(...deviceLines(s));
  lines.push(t('common.status.tipOpenActivity'));
  return tooltipText(lines);
}

function statusPillView(s) {
  if (!s.connected) {
    if (s.starting) {
      return {
        text: t('common.service.starting'),
        sub: '',
        tip: tooltipText([t('common.service.starting'), t('common.offline.loadingText'), t('common.status.tipOpenActivity')]),
        pillClass: 'is-warn',
        dotClass: 'dot-warn dot-pulse',
        bar: 'indeterminate',
        pct: 0,
      };
    }
    if (s.everConnected) {
      return {
        text: t('common.service.offline'),
        sub: '',
        tip: tooltipText([t('common.service.offline'), t('common.offline.hint'), t('common.status.tipOpenActivity')]),
        pillClass: 'is-offline',
        dotClass: 'dot-warn',
        bar: 'none',
        pct: 0,
      };
    }
    return {
      text: t('common.service.connecting'),
      sub: '',
      tip: t('common.service.connecting'),
      pillClass: '',
      dotClass: 'dot-warn dot-pulse',
      bar: 'none',
      pct: 0,
    };
  }

  const rawWorker = s.status?.worker;
  const worker = rawWorker && typeof rawWorker === 'object' ? rawWorker : null;
  const queuedJobs = queuedJobsOf(s);
  const queued = queuedJobs.length;
  const job = activeJobOf(s);

  if (job) {
    const info = jobProgressOf(job);
    const text = activeJobLabel(info);
    if (info.paused) {
      return {
        text,
        sub: activeJobSub(info, queued),
        tip: activeJobTooltip(s, worker, info, queued, text),
        pillClass: 'is-warn',
        dotClass: 'dot-warn',
        bar: 'none',
        pct: 0,
        icon: 'pause',
        paused: true,
      };
    }
    return {
      text,
      sub: activeJobSub(info, queued),
      tip: activeJobTooltip(s, worker, info, queued, text),
      pillClass: 'is-busy',
      dotClass: 'dot-accent dot-pulse',
      bar: info.determinate ? 'determinate' : 'indeterminate',
      pct: info.pct,
    };
  }

  if (queued > 0) {
    const nextPrompt = String(queuedJobs[0]?.params?.prompt || '').trim();
    const text = t('common.status.queuedCount', { count: queued });
    const lines = [text];
    if (nextPrompt) lines.push(t('common.status.tipNext', { prompt: nextPrompt }));
    if (s.status?.scheduler_paused) lines.push(t('common.status.tipPaused'));
    lines.push(...deviceLines(s));
    lines.push(t('common.status.tipOpenActivity'));
    return {
      text,
      sub: nextPrompt,
      tip: tooltipText(lines),
      pillClass: 'is-warn',
      dotClass: 'dot-warn dot-pulse',
      bar: 'indeterminate',
      pct: 0,
    };
  }

  const paused = Boolean(s.status?.scheduler_paused);
  const workerError = String(worker?.last_error || '').trim();
  const loadedModel = String(worker?.loaded_model || '').trim();
  const stage = String(worker?.stage || '').trim();

  if (paused) {
    const sub = worker ? (loadedModel || t('common.status.noModelLoaded')) : '';
    return {
      text: t('common.service.paused'),
      sub,
      tip: idleTooltip(s, worker, { paused: true, loadedModel, workerError }),
      pillClass: 'is-warn',
      dotClass: 'dot-warn',
      bar: 'none',
      pct: 0,
    };
  }

  if (workerError) {
    return {
      text: t('common.status.workerError'),
      sub: workerError,
      tip: idleTooltip(s, worker, { loadedModel, workerError }),
      pillClass: 'is-error',
      dotClass: 'dot-danger',
      bar: 'none',
      pct: 0,
    };
  }

  if (stage === 'loading' || stage === 'sampling' || stage === 'paused') {
    const pausedStage = stage === 'paused';
    const text = pausedStage
      ? t('common.status.pausedJob')
      : (stage === 'loading' ? t('common.status.loadingModel') : t('common.status.generating'));
    let tip;
    if (pausedStage) {
      const lines = [text, t('common.status.tipStage', { stage: activeJobStageText(stage) }), t('common.status.tipPausedJob')];
      if (worker?.alive && worker.pid) lines.push(t('common.status.tipWorkerPid', { pid: worker.pid }));
      lines.push(...deviceLines(s));
      lines.push(t('common.status.tipOpenActivity'));
      tip = tooltipText(lines);
    } else {
      tip = workerBusyTooltip(s, worker, text, stage === 'loading' ? t('common.status.loading') : t('common.status.sampling'));
    }
    return {
      text,
      sub: '',
      tip,
      pillClass: pausedStage ? 'is-warn' : 'is-busy',
      dotClass: pausedStage ? 'dot-warn' : 'dot-accent dot-pulse',
      bar: pausedStage ? 'none' : 'indeterminate',
      pct: 0,
      icon: pausedStage ? 'pause' : '',
      paused: pausedStage,
    };
  }

  if (stage === 'restarting') {
    const text = t('common.status.restartingWorker');
    return {
      text,
      sub: '',
      tip: workerBusyTooltip(s, worker, text, text),
      pillClass: 'is-warn',
      dotClass: 'dot-warn dot-pulse',
      bar: 'indeterminate',
      pct: 0,
    };
  }

  if (loadedModel) {
    return {
      text: t('common.status.modelLoaded'),
      sub: loadedModel,
      tip: idleTooltip(s, worker, { loadedModel, workerError }),
      pillClass: '',
      dotClass: 'dot-ok',
      bar: 'none',
      pct: 0,
    };
  }

  if (worker?.alive) {
    return {
      text: t('common.status.workerReady'),
      sub: t('common.status.noModelLoaded'),
      tip: idleTooltip(s, worker, {}),
      pillClass: '',
      dotClass: 'dot-ok',
      bar: 'none',
      pct: 0,
    };
  }

  return {
    text: t('common.status.serviceReady'),
    sub: '',
    tip: idleTooltip(s, worker, {}),
    pillClass: '',
    dotClass: 'dot-ok',
    bar: 'none',
    pct: 0,
  };
}

function applyStatusPill(view) {
  const pill = document.getElementById('tb-status');
  const dot = document.getElementById('tb-status-dot');
  const text = document.getElementById('tb-status-text');
  if (!pill || !dot || !text) return;
  const pct = Math.max(0, Math.min(100, Number(view.pct) || 0));
  const key = [
    view.text,
    view.sub || '',
    view.tip || '',
    view.pillClass || '',
    view.dotClass || '',
    view.bar || 'none',
    view.bar === 'determinate' ? pct.toFixed(1) : '',
    view.icon || '',
    view.paused ? 'paused' : '',
  ].join('\u0001');
  if (key === lastPillKey) return;
  lastPillKey = key;

  pill.classList.toggle('is-busy', view.pillClass === 'is-busy');
  pill.classList.toggle('is-warn', view.pillClass === 'is-warn');
  pill.classList.toggle('is-error', view.pillClass === 'is-error');
  pill.classList.toggle('is-offline', view.pillClass === 'is-offline');
  pill.classList.toggle('is-paused', Boolean(view.paused));
  dot.className = `dot ${view.dotClass || ''}`.trim();
  if (view.icon) {
    text.innerHTML = `${icon(view.icon, 13)} <span>${esc(view.text)}</span>`;
  } else {
    text.textContent = view.text;
  }

  const sub = document.getElementById('tb-status-sub');
  if (sub) {
    sub.textContent = view.sub || '';
    sub.hidden = !view.sub;
  }

  const bar = document.getElementById('tb-status-bar');
  const fill = document.getElementById('tb-status-fill');
  if (bar && fill) {
    const showBar = view.bar === 'determinate' || view.bar === 'indeterminate';
    bar.hidden = !showBar;
    bar.classList.toggle('is-indeterminate', view.bar === 'indeterminate');
    fill.style.width = view.bar === 'determinate' ? `${pct.toFixed(1)}%` : '';
    // Presentational hook: full-height fill is visible, keep text colours readable over it.
    pill.classList.toggle('has-bar', showBar);
  }

  pill.setAttribute('aria-label', view.sub ? `${view.text} — ${view.sub}` : view.text);
  pill.setAttribute('data-tip', view.tip || view.text);
}

function updateTitlebar() {
  const s = getState();
  const nameEl = document.getElementById('tb-page-name');
  if (nameEl) nameEl.textContent = pageTitle(s.page);
  document.title = `${pageTitle(s.page)} — Wallpaper AI`;

  const min = document.getElementById('win-min');
  const max = document.getElementById('win-max');
  const close = document.getElementById('win-close');
  min?.setAttribute('aria-label', t('common.titlebar.minimize'));
  min?.setAttribute('data-tip', t('common.titlebar.minimize'));
  max?.setAttribute('aria-label', t('common.titlebar.maximize'));
  max?.setAttribute('data-tip', t('common.titlebar.maximize'));
  close?.setAttribute('aria-label', t('common.titlebar.close'));
  close?.setAttribute('data-tip', t('common.titlebar.close'));
  const cmd = document.getElementById('tb-cmd');
  cmd?.setAttribute('data-tip', t('common.titlebar.command'));
  const kbd = document.getElementById('tb-cmd-kbd');
  if (kbd) kbd.textContent = 'Ctrl K';

  // Status pill: live service / job summary.
  applyStatusPill(statusPillView(s));
}

function updateOfflineBar() {
  const bar = document.getElementById('offline-bar');
  if (!bar) return;
  const s = getState();
  const show = s.booted && !s.connected && s.everConnected;
  bar.classList.toggle('hidden', !show);
  if (!show) {
    bar.dataset.key = '';
    return;
  }
  const starting = Boolean(s.starting);
  bar.classList.toggle('is-starting', starting);
  // Rebuild only when the rendered content would actually change, so a busy
  // button state (spinner) is not wiped by unrelated shell updates.
  const key = `${starting ? 'starting' : 'offline'}|${getLang()}`;
  if (bar.dataset.key === key) return;
  bar.dataset.key = key;
  bar.innerHTML = `
    ${icon('settings-2', 16)}
    <div class="offline-bar-text"><b>${esc(starting ? t('common.service.starting') : t('common.offline.barTitle'))}</b> ${esc(t('common.offline.barText'))}</div>
    ${starting ? '' : `<button class="btn btn-ghost btn-sm" type="button" data-offline="start">${esc(t('common.offline.barStart'))}</button>`}
    <button class="btn btn-secondary btn-sm" type="button" data-offline="retry">${icon('refresh-cw', 14)} ${esc(t('common.offline.barRetry'))}</button>`;
}

/* Controls inside #page get an explicit disabled/aria-disabled on top of the
   container-level `inert`, with their original state remembered so unlocking
   restores exactly what the page had before. */
function lockControlsIn(page) {
  const nodes = page.querySelectorAll('button, input, select, textarea, [role="button"], [tabindex]');
  for (const el of nodes) {
    if (el.closest('#offline-bar, [data-offline]')) continue;
    if ('disabled' in el && !el.disabled && !el.hasAttribute('data-svc-forced-disabled')) {
      el.disabled = true;
      el.setAttribute('data-svc-forced-disabled', '1');
    }
    const aria = el.getAttribute('aria-disabled');
    if (aria !== 'true' && !el.hasAttribute('data-svc-forced-aria')) {
      el.setAttribute('data-svc-forced-aria', aria || '');
      el.setAttribute('aria-disabled', 'true');
    }
  }
}

function unlockControlsIn(page) {
  for (const el of page.querySelectorAll('[data-svc-forced-disabled], [data-svc-forced-aria]')) {
    if (el.hasAttribute('data-svc-forced-disabled')) {
      if ('disabled' in el) el.disabled = false;
      el.removeAttribute('data-svc-forced-disabled');
    }
    if (el.hasAttribute('data-svc-forced-aria')) {
      const prev = el.getAttribute('data-svc-forced-aria');
      if (prev) el.setAttribute('aria-disabled', prev);
      else el.removeAttribute('aria-disabled');
      el.removeAttribute('data-svc-forced-aria');
    }
  }
}

let pageLockObserver = null;

function ensurePageLockObserver(page) {
  if (pageLockObserver || typeof MutationObserver === 'undefined') return;
  pageLockObserver = new MutationObserver(() => {
    // Pages re-render their own controls after mount; keep them locked while
    // the service is disconnected.
    if (page.classList.contains('is-service-locked')) lockControlsIn(page);
  });
  pageLockObserver.observe(page, { childList: true, subtree: true });
}

/**
 * Service/DB-backed controls on a mounted page are useless while the service
 * is not connected (starting, offline or never connected). `inert` blocks
 * clicks, focus and assistive-tech interaction for the whole subtree, the
 * controls are also explicitly disabled, and the class adds a visual dim;
 * the offline / lock bars live outside #page.
 */
function updateServiceLock() {
  const s = getState();
  const page = document.getElementById('page');
  if (!page) return;
  ensurePageLockObserver(page);
  const mounted = page.dataset.mounted === '1' && Boolean(current.page);
  const locked = Boolean(s.booted && mounted && !s.connected);
  page.classList.toggle('is-service-locked', locked);
  page.classList.toggle('service-locked', locked);
  if (locked) {
    page.setAttribute('inert', '');
    page.setAttribute('aria-disabled', 'true');
    lockControlsIn(page);
  } else {
    page.removeAttribute('inert');
    page.removeAttribute('aria-disabled');
    unlockControlsIn(page);
  }
  const hint = document.getElementById('service-lock-bar');
  if (!hint) return;
  hint.classList.toggle('hidden', !locked);
  hint.classList.toggle('is-starting', locked && Boolean(s.starting));
  if (!locked) {
    hint.dataset.key = '';
    return;
  }
  const text = s.starting ? t('common.offline.lockedStarting') : t('common.offline.lockedHint');
  if (hint.dataset.key === text) return;
  hint.dataset.key = text;
  hint.innerHTML = `${icon('settings-2', 15)}<span>${esc(text)}</span>`;
}

function updateShell() {
  const s = getState();
  const app = document.getElementById('app');
  app.classList.toggle('onboarding', Boolean(s.onboarding));
  renderNav();
  renderSideBottom();
  updateTitlebar();
  updateOfflineBar();
  updateServiceLock();
}

/* ==========================================================================
   Boot loading / offline screens and service lock
   ========================================================================== */
const BOOT_LOADING_TIMEOUT_MS = 22_000; // show loading this long before offering the offline card
const BOOT_WATCHDOG_MS = 700;           // reveal the waiting screen if the first IPC hangs
const BOOT_REVEAL_DELAY_MS = 160;

let bootState = 'splash';               // 'splash' | 'loading' | 'offline' | 'ready'
let bootRevealed = false;
let bootStartRequested = false;         // auto-startService() is attempted at most once
let bootLoadingTimer = null;
let bootWatchdogTimer = null;
let bootWaitError = null;

function clearBootWatchdog() {
  if (bootWatchdogTimer) clearTimeout(bootWatchdogTimer);
  bootWatchdogTimer = null;
}

function clearBootLoadingTimer() {
  if (bootLoadingTimer) clearTimeout(bootLoadingTimer);
  bootLoadingTimer = null;
}

/** Asks the native side to start the service at most once during boot. */
function requestBootServiceStart() {
  if (bootStartRequested) return;
  bootStartRequested = true;
  actions.noteServiceStartAttempt();
  api.startService().catch(() => {});
}

/** Logo tile with a small gear badge (never a cloud icon). */
function bootStatusArt() {
  return `
    <span class="boot-status-art" aria-hidden="true">
      <span class="brand-tile xl"><img class="brand-logo" src="assets/logo.png" alt=""></span>
      <span class="boot-status-badge">${icon('settings-2', 15)}</span>
    </span>`;
}

/** Tears down the mounted page without navigating to another one. */
function unmountPage() {
  if (current.instance?.destroy) {
    try { current.instance.destroy(); } catch (e) { console.error('[app] page destroy failed', e); }
  }
  current = { page: null, instance: null, params: {} };
  window.__wpPage = null;
  const root = document.getElementById('page');
  if (!root) return;
  root.classList.remove('is-service-locked', 'service-locked', 'page-enter');
  root.removeAttribute('inert');
  root.removeAttribute('aria-disabled');
  delete root.dataset.mounted;
  delete root.dataset.page;
}

function renderBootLoading() {
  const page = document.getElementById('page');
  if (!page) return;
  page.dataset.boot = 'loading';
  page.innerHTML = `
    <div class="boot-offline boot-loading" role="status" aria-live="polite" aria-busy="true">
      <div class="boot-offline-card boot-loading-card">
        ${bootStatusArt()}
        <h2>${esc(t('common.offline.loadingTitle'))}</h2>
        <p>${esc(t('common.offline.loadingText'))}</p>
        <div class="boot-loading-bar" aria-hidden="true"><i></i></div>
        <div class="boot-offline-meta">${esc(t('common.offline.loadingMeta'))}</div>
      </div>
    </div>`;
}

function showBootLoadingScreen() {
  unmountPage();
  bootState = 'loading';
  renderBootLoading();
  updateShell();
}

function renderBootOffline(err) {
  const page = document.getElementById('page');
  if (!page) return;
  page.dataset.boot = 'offline';
  const s = getState();
  const meta = s.service?.installed === false
    ? t('common.offline.metaMissing')
    : s.service?.installed
      ? t('common.offline.metaInstalled')
      : '';
  const kind = err?.kind;
  const detail = kind && kind !== 'unavailable' && kind !== 'timeout' && kind !== 'starting'
    ? api.humanError(err)
    : '';
  page.innerHTML = `
    <div class="boot-offline">
      <div class="boot-offline-card">
        ${bootStatusArt()}
        <h2>${esc(t('common.offline.title'))}</h2>
        <p>${esc(t('common.offline.text'))}</p>
        <div class="boot-offline-actions">
          <button class="btn btn-primary btn-lg" type="button" data-offline="start">${icon('play', 16)} ${esc(t('common.offline.start'))}</button>
          <button class="btn btn-secondary btn-lg" type="button" data-offline="retry">${icon('refresh-cw', 16)} ${esc(t('common.offline.retry'))}</button>
        </div>
        <div class="boot-offline-meta">${esc(meta || detail || t('common.offline.hint'))}</div>
      </div>
    </div>`;
  page.classList.add('page-enter');
}

function showBootOfflineScreen(err) {
  unmountPage();
  bootState = 'offline';
  renderBootOffline(err);
  updateShell();
}

/** If the service is still not ready after a while, offer the offline card. */
function scheduleBootOfflineFallback() {
  clearBootLoadingTimer();
  bootLoadingTimer = setTimeout(() => {
    bootLoadingTimer = null;
    if (bootState !== 'loading') return;
    if (getState().connected) return;
    setState({ starting: false });
    showBootOfflineScreen(bootWaitError);
  }, BOOT_LOADING_TIMEOUT_MS);
}

/**
 * If the very first IPC round-trip hangs (service still spinning up) do not
 * keep the splash on top: reveal the waiting screen and try to start once.
 */
function armBootWatchdog() {
  clearBootWatchdog();
  bootWatchdogTimer = setTimeout(() => {
    bootWatchdogTimer = null;
    if (bootState !== 'splash') return;
    if (getState().connected) return;
    requestBootServiceStart();
    setState({ booted: true, starting: true, connected: false });
    showBootLoadingScreen();
    scheduleBootOfflineFallback();
    finishReveal();
  }, BOOT_WATCHDOG_MS);
}

/**
 * Initial loadAll() failed. Starting/unavailable/timeout mean the service is
 * not ready yet: wait on the loading screen (and lazily try to start it once)
 * instead of flashing the offline error card. Anything else is a real error.
 */
function enterBootWaiting(err) {
  clearBootWatchdog();
  if (err) bootWaitError = err;
  const kind = err?.kind;
  const waitable = kind === 'starting' || kind === 'unavailable' || kind === 'timeout';
  setState({ booted: true });
  actions.refreshServiceState();
  if (waitable) {
    requestBootServiceStart();
    if (bootState === 'offline' && !current.page) {
      // The waiting window already elapsed while the request was hanging.
      updateShell();
      finishReveal();
      actions.startPolling();
      return;
    }
    setState({ starting: true, connected: false });
    if (bootState !== 'loading') showBootLoadingScreen();
    else updateShell();
    scheduleBootOfflineFallback();
  } else {
    clearBootLoadingTimer();
    setState({ starting: false, connected: false });
    showBootOfflineScreen(err);
  }
  finishReveal();
  actions.startPolling();
}

/** Called when the first loadAll() resolves: reveal and stop boot timers. */
async function settleBootReady() {
  clearBootWatchdog();
  clearBootLoadingTimer();
  bootWaitError = null;
  setState({ booted: true });
  handleLoaded();
  // Small delay keeps the splash from flashing on fast machines.
  await new Promise((r) => setTimeout(r, BOOT_REVEAL_DELAY_MS));
  finishReveal();
  actions.startPolling();
}

/* ==========================================================================
   Offline card / bar actions (delegated, bound once in setupGlobalEvents)
   ========================================================================== */
async function handleOfflineStart(btn) {
  if (btn.dataset.busy === '1') return;
  btn.dataset.busy = '1';
  btn.disabled = true;
  const original = btn.innerHTML;
  btn.innerHTML = `${ui.spinner(15)} ${esc(t('common.offline.starting'))}`;
  actions.noteServiceStartAttempt();
  try {
    await api.startService();
    bootStartRequested = true;
    ui.toast.info(t('common.toast.serviceStarting'));
    if (bootState === 'offline' || !current.page) {
      // Boot offline card: hand over to the waiting screen right away.
      bootWaitError = null;
      setState({ booted: true, starting: true, connected: false });
      showBootLoadingScreen();
      scheduleBootOfflineFallback();
      setTimeout(() => actions.forceTick(), 600);
      setTimeout(() => actions.forceTick(), 1600);
      return;
    }
    // A real page is mounted (offline bar): keep it locked, polling reconnects.
    setState({ starting: true });
    updateShell();
    setTimeout(() => actions.forceTick(), 700);
  } catch (e) {
    ui.toast.error(t('common.toast.serviceStartFailed', { error: api.humanError(e) }));
    if (document.body.contains(btn)) {
      btn.disabled = false;
      btn.innerHTML = original;
      delete btn.dataset.busy;
    }
  }
}

async function handleOfflineRetry(btn) {
  if (btn.dataset.busy === '1') return;
  btn.dataset.busy = '1';
  btn.disabled = true;
  const original = btn.innerHTML;
  btn.innerHTML = `${ui.spinner(15)} ${esc(t('common.offline.retry'))}`;
  try {
    await actions.loadAll();
    // loadAll emits "loaded"; when we were offline, the shell navigates to the app.
    if (!getState().connected) ui.toast.error(t('common.errors.unavailable'));
  } catch (e) {
    if (e?.kind === 'starting') {
      // "Service is starting" is not an error toast: show the waiting screen
      // (or keep the already mounted page locked).
      if (bootState === 'ready' && current.page) {
        updateShell();
      } else {
        bootWaitError = e;
        setState({ booted: true, starting: true, connected: false });
        showBootLoadingScreen();
        scheduleBootOfflineFallback();
      }
    } else {
      ui.toast.error(api.humanError(e));
    }
  } finally {
    if (document.body.contains(btn)) {
      btn.disabled = false;
      btn.innerHTML = original;
      delete btn.dataset.busy;
    }
  }
}

function dispatchOfflineAction(btn) {
  const action = btn.dataset.offline;
  if (action === 'start') handleOfflineStart(btn);
  else if (action === 'retry') handleOfflineRetry(btn);
}

/* ==========================================================================
   Page management
   ========================================================================== */
function mountPage(page, params) {
  const root = document.getElementById('page');
  if (!root) return;
  if (current.instance?.destroy) {
    try { current.instance.destroy(); } catch (e) { console.error('[app] page destroy failed', e); }
  }
  current = { page, instance: null, params };
  window.__wpPage = page;
  setState({ page });
  persistSession('page', page);

  const host = document.createElement('div');
  host.className = 'page-host';
  host.style.height = '100%';
  root.replaceChildren(host);
  root.dataset.mounted = '1';
  root.dataset.page = page;
  delete root.dataset.boot;

  const def = pageDef(page);
  try {
    const instance = def.mount(host, params || {});
    current.instance = instance || null;
  } catch (e) {
    console.error(`[app] failed to mount page "${page}"`, e);
    host.innerHTML = ui.emptyState({
      icon: 'triangle-alert',
      title: pageTitle(page),
      text: api.humanError(e),
    });
  }
  host.classList.add('page-enter');
  host.addEventListener('animationend', () => host.classList.remove('page-enter'), { once: true });
  updateShell();
  document.getElementById('page')?.scrollTo?.(0, 0);
}

function handleNavigate(page, params = {}) {
  const s = getState();
  let target = PAGES[page] ? page : 'studio';

  if (target !== 'setup' && s.onboarding) {
    if (s.settings?.first_run_done) {
      setState({ onboarding: false });
    } else {
      target = 'setup';
    }
  }
  if (target === 'setup' && !getState().onboarding) {
    target = 'studio';
  }
  if (current.page === target && !params?.force && !params?.create) {
    // Same page: forward params so pages can open a specific view (e.g. Activity tab).
    if (typeof current.instance?.onNavigate === 'function') {
      current.instance.onNavigate(params);
    }
    return;
  }
  window.__wpPage = target;
  mountPage(target, params);
  // If the same page is re-requested with params right after mount, let it react.
  if (current.instance && typeof current.instance.onNavigate === 'function' && Object.keys(params).length > 0) {
    // mount already received params; nothing else to do
  }
}

function renderCurrentPage() {
  // Re-render the current page in place when language changes.
  const s = getState();
  const root = document.getElementById('page');
  if (!root) return;
  if (!current.page) return;
  if (current.page === 'setup' && !s.onboarding) return;
  if (s.onboarding && current.page !== 'setup') return;
  // Remember page scroll position across a language switch.
  const scroller = root.querySelector('.page-root');
  const scrollTop = scroller ? scroller.scrollTop : 0;
  mountPage(current.page || 'studio', current.params || {});
  const nextScroller = document.getElementById('page')?.querySelector('.page-root');
  if (nextScroller) nextScroller.scrollTop = scrollTop;
}

/* ==========================================================================
   Window controls
   ========================================================================== */
function setMaximized(maximized) {
  const use = document.querySelector('#win-max-icon use');
  if (use) use.setAttribute('href', `icons.svg#i-${maximized ? 'copy' : 'square'}`);
  const btn = document.getElementById('win-max');
  if (btn) {
    btn.setAttribute('aria-label', t(maximized ? 'common.titlebar.restore' : 'common.titlebar.maximize'));
    btn.setAttribute('data-tip', t(maximized ? 'common.titlebar.restore' : 'common.titlebar.maximize'));
  }
}

// Editable text fields keep WebView2's native Cut/Copy/Paste/Select all menu.
const TEXT_INPUT_TYPES = new Set([
  'text', 'search', 'email', 'url', 'tel', 'password', 'number',
  'date', 'month', 'week', 'time', 'datetime-local',
]);
function isEditableTextTarget(target) {
  const el = target instanceof Element ? target : target?.parentElement;
  if (!el) return false;
  if (el.isContentEditable) return true;
  if (el.tagName === 'TEXTAREA') return true;
  if (el.tagName === 'INPUT') {
    const type = (el.getAttribute('type') || 'text').trim().toLowerCase();
    return TEXT_INPUT_TYPES.has(type);
  }
  return false;
}

function setupWindow() {
  document.getElementById('win-min')?.addEventListener('click', () => {
    api.windowAction('minimize').catch(() => {});
  });
  document.getElementById('win-max')?.addEventListener('click', async () => {
    try {
      const res = await api.windowAction('maximize');
      setMaximized(Boolean(res?.maximized));
    } catch { /* ignore */ }
  });
  document.getElementById('win-close')?.addEventListener('click', () => {
    // Go through the native close handler so "close to tray" is respected.
    api.windowAction('close').catch((err) => ui.toast.error(api.humanError(err)));
  });
  const drag = document.getElementById('tb-drag');
  drag?.addEventListener('pointerdown', (event) => {
    if (event.button !== 0) return;
    if (event.target.closest('button, a, input')) return;
    api.windowAction('start_drag').catch(() => {});
  });
  drag?.addEventListener('dblclick', async (event) => {
    if (event.target.closest('button, a, input')) return;
    try {
      const res = await api.windowAction('maximize');
      setMaximized(Boolean(res?.maximized));
    } catch { /* ignore */ }
  });
  // Suppress WebView2's built-in browser menu on non-editable content (labels,
  // blank areas, checkboxes/ranges). Editable text fields keep the native
  // editing menu; selection and Ctrl+C/V/X/A still work elsewhere. The
  // titlebar shows the native Windows window menu instead.
  document.addEventListener('contextmenu', (event) => {
    if (isEditableTextTarget(event.target)) return;
    event.preventDefault();
    if (event.target?.closest?.('#titlebar')) {
      api.showSystemMenu().catch(() => {});
    }
  }, true);
  window.addEventListener('resize', () => {
    // Keep maximize icon in sync when the user snaps or resizes the window.
    let timer = null;
    clearTimeout(timer);
    timer = setTimeout(async () => {
      try {
        const res = await api.windowAction('state');
        setMaximized(Boolean(res?.maximized));
      } catch { /* ignore */ }
    }, 200);
  });
}

/* ==========================================================================
   Global events (nav clicks, titlebar, offline actions)
   ========================================================================== */
function setupGlobalEvents() {
  document.addEventListener('click', (event) => {
    const navBtn = event.target.closest('[data-page]');
    if (navBtn) {
      navigate(navBtn.dataset.page);
      return;
    }
    const navLink = event.target.closest('[data-nav]');
    if (navLink && navLink.dataset.nav) {
      navigate(navLink.dataset.nav);
      return;
    }
    if (event.target.closest('[data-action="toggle-sidebar"]')) {
      toggleSidebar();
      return;
    }
    if (event.target.closest('#tb-status')) {
      navigate('activity');
      return;
    }
    if (event.target.closest('#tb-cmd')) {
      openPalette();
      return;
    }
  });
  document.addEventListener('click', (event) => {
    const btn = event.target.closest('#offline-bar [data-offline], #page [data-offline]');
    if (!btn) return;
    dispatchOfflineAction(btn);
  });
}

function toggleSidebar() {
  // Onboarding hides the sidebar and narrow windows force the collapsed rail,
  // so toggling there would only persist a preference without visible effect.
  if (getState().onboarding || sidebarForcedCollapsed()) return;
  savePrefs({ sidebarCollapsed: !prefs.sidebarCollapsed });
  updateShell();
}

function bindShortcuts() {
  document.addEventListener('keydown', (event) => {
    const mod = event.ctrlKey || event.metaKey;
    if (mod && event.key.toLowerCase() === 'k') {
      event.preventDefault();
      openPalette();
      return;
    }
    if (event.key === 'F5') {
      event.preventDefault();
      actions.refreshAll({ notify: true });
      return;
    }
    if (mod && !event.shiftKey && !event.altKey && /^[1-6]$/.test(event.key)) {
      const s = getState();
      if (s.onboarding || !s.connected) return;
      const order = ['studio', 'history', 'schedules', 'activity', 'settings', 'weather'];
      const target = order[Number(event.key) - 1];
      if (target) {
        event.preventDefault();
        navigate(target);
      }
    }
  });
}

/* ==========================================================================
   Command palette
   ========================================================================== */
function openPalette() {
  if (paletteOpen) return;
  const s = getState();
  if (s.onboarding) return;
  paletteOpen = true;

  const pages = ['studio', 'history', 'schedules', 'activity', 'settings', 'weather'];
  const commands = [
    ...pages.map((id) => ({
      group: t('common.cmd.nav'),
      icon: pageDef(id).icon || 'circle',
      label: pageTitle(id),
      hint: `Ctrl ${pages.indexOf(id) + 1}`,
      run: () => navigate(id),
    })),
    {
      group: t('common.cmd.actions'),
      icon: 'calendar-clock',
      label: t('common.cmd.newSchedule'),
      run: () => navigate('schedules', { create: true }),
    },
    {
      group: t('common.cmd.actions'),
      icon: 'sparkles',
      label: t('common.cmd.goStudio'),
      run: () => navigate('studio', { focusPrompt: true }),
    },
    {
      group: t('common.cmd.actions'),
      icon: 'folder-open',
      label: t('common.cmd.openImages'),
      run: () => ui.openFolderWithToast(getState().imagesDir || s.boot?.imagesDir || getState().boot?.imagesDir || ''),
    },
    {
      group: t('common.cmd.actions'),
      icon: prefs.sidebarCollapsed ? 'panel-left-open' : 'panel-left-close',
      label: t('common.cmd.toggleSidebar'),
      run: () => toggleSidebar(),
    },
    {
      group: t('common.cmd.actions'),
      icon: 'refresh-cw',
      label: t('common.cmd.refresh'),
      hint: 'F5',
      run: () => actions.refreshAll({ notify: true }),
    },
  ];

  let filtered = commands;
  let activeIndex = 0;
  let modal = null;

  const modalApi = ui.showModal({
    title: '',
    size: 'lg',
    className: 'palette-modal',
    body: `
      <div class="cmd">
        <div class="input-affix cmd-search">
          ${icon('search', 16)}
          <input class="input" id="cmd-input" type="text" autocomplete="off" spellcheck="false" placeholder="${esc(t('common.cmd.placeholder'))}" aria-label="${esc(t('common.cmd.placeholder'))}">
        </div>
        <div class="cmd-list" id="cmd-list" role="listbox"></div>
        <div class="cmd-foot">
          <span><span class="kbd">↑</span><span class="kbd">↓</span> ${esc(t('common.cmd.nav'))}</span>
          <span><span class="kbd">Enter</span></span>
          <span class="grow"></span>
          <span><span class="kbd">Esc</span> ${esc(t('common.cmd.pressEsc').replace('Esc — ', '').replace('Esc to ', ''))}</span>
        </div>
      </div>`,
    onClose: () => {
      paletteOpen = false;
      modal = null;
    },
    onMount(handle) {
      modal = handle;
      const input = handle.body.querySelector('#cmd-input');
      const list = handle.body.querySelector('#cmd-list');
      const render = () => {
        const q = input.value.trim().toLowerCase();
        filtered = commands.filter((c) => c.label.toLowerCase().includes(q));
        if (activeIndex >= filtered.length) activeIndex = Math.max(0, filtered.length - 1);
        if (!filtered.length) {
          list.innerHTML = `<div class="cmd-empty">${esc(t('common.cmd.noResults'))}</div>`;
          return;
        }
        let lastGroup = null;
        const out = [];
        filtered.forEach((c, i) => {
          if (c.group !== lastGroup) {
            lastGroup = c.group;
            out.push(`<div class="cmd-group">${esc(c.group)}</div>`);
          }
          out.push(`
            <button type="button" class="cmd-item${i === activeIndex ? ' active' : ''}" role="option" data-idx="${i}" aria-selected="${i === activeIndex}">
              ${icon(c.icon, 17)}
              <span class="cmd-label">${esc(c.label)}</span>
              ${c.hint ? `<span class="cmd-hint">${esc(c.hint)}</span>` : ''}
            </button>`);
        });
        list.innerHTML = out.join('');
      };
      const run = (idx) => {
        const command = filtered[idx];
        if (!command) return;
        handle.close();
        setTimeout(() => { try { command.run(); } catch (e) { console.error(e); } }, 0);
      };
      input.addEventListener('input', () => { activeIndex = 0; render(); });
      input.addEventListener('keydown', (event) => {
        if (event.key === 'ArrowDown') {
          event.preventDefault();
          if (filtered.length) { activeIndex = (activeIndex + 1) % filtered.length; render(); }
        } else if (event.key === 'ArrowUp') {
          event.preventDefault();
          if (filtered.length) { activeIndex = (activeIndex - 1 + filtered.length) % filtered.length; render(); }
        } else if (event.key === 'Enter') {
          event.preventDefault();
          run(activeIndex);
        }
      });
      list.addEventListener('click', (event) => {
        const btn = event.target.closest('.cmd-item');
        if (btn) run(Number(btn.dataset.idx));
      });
      list.addEventListener('pointermove', (event) => {
        const btn = event.target.closest('.cmd-item');
        if (!btn) return;
        const idx = Number(btn.dataset.idx);
        if (idx !== activeIndex) {
          activeIndex = idx;
          list.querySelectorAll('.cmd-item').forEach((b, i) => {
            b.classList.toggle('active', i === activeIndex);
            b.setAttribute('aria-selected', i === activeIndex ? 'true' : 'false');
          });
        }
      });
      render();
      setTimeout(() => input.focus({ preventScroll: true }), 20);
    },
  });
  return modalApi;
}

/* ==========================================================================
   Boot
   ========================================================================== */
function revealWindow() {
  if (window.__WP_REVEALED) return;
  window.__WP_REVEALED = true;
  const splash = document.getElementById('splash');
  if (splash) {
    splash.classList.add('hide');
    setTimeout(() => splash.remove(), 520);
  }
  window.__WP_BOOTED = true;
  api.appReady();
}

function finishReveal() {
  if (bootRevealed) return;
  bootRevealed = true;
  revealWindow();
}

function showSplashError(message) {
  const sub = document.getElementById('splash-sub');
  const splash = document.getElementById('splash');
  if (!splash) return;
  if (sub) sub.outerHTML = `<div class="splash-error">${esc(message)}</div>`;
  splash.querySelector('.splash-dots')?.remove();
  window.__WP_BOOTED = true;
  api.appReady();
}

/** Mounts the real page once the service is reachable (initial load or reconnect). */
function handleLoaded() {
  const s = getState();
  if (!s.booted || !s.connected) return;
  clearBootWatchdog();
  clearBootLoadingTimer();
  bootWaitError = null;
  bootState = 'ready';
  if (s.onboarding) {
    if (current.page !== 'setup') mountPage('setup', {});
    updateShell();
    return;
  }
  if (current.page === 'setup' || !current.page) {
    const saved = readSession('page', 'studio');
    navigate(saved && PAGES[saved] && saved !== 'setup' ? saved : 'studio', { initial: true });
  }
  updateShell();
}

async function boot() {
  ui.attachTooltips();
  setupWindow();
  setupGlobalEvents();
  bindShortcuts();
  watchSidebarBreakpoint();
  actions.applyThemeSetting('system');

  setRouter(handleNavigate);

  let bootInfo;
  try {
    bootInfo = await api.bootstrap();
  } catch (err) {
    console.error('[app] bootstrap failed', err);
    showSplashError(t('common.errors.bridge'));
    return;
  }
  setState({ boot: bootInfo });
  actions.applyThemeSetting('system');

  // Shell reacts to the store
  subscribe((s, changed) => {
    if (changed.has('onboarding')) {
      const app = document.getElementById('app');
      app.classList.toggle('onboarding', Boolean(s.onboarding));
      syncSidebarToggle();
      if (s.onboarding) {
        if (current.page !== 'setup') mountPage('setup', {});
      }
      // Leaving onboarding is handled by navigation from the setup page.
    }
    if (changed.has('lang')) {
      // The page itself is re-rendered by the lang subscription below; shell first.
      updateShell();
    }
    if (changed.has('page') || changed.has('status') || changed.has('jobs') || changed.has('schedules') ||
        changed.has('connected') || changed.has('service') || changed.has('everConnected') || changed.has('dark') ||
        changed.has('starting')) {
      updateShell();
    }
  });

  // Language switch: rebuild shell + current page.
  let lastLang = getLang();
  subscribe((s, changed) => {
    if (changed.has('lang') && s.lang !== lastLang) {
      lastLang = s.lang;
      const scroller = document.querySelector('#page .page-root');
      const scrollTop = scroller ? scroller.scrollTop : 0;
      // Close transient overlays that contain language-specific text.
      if (current.page) renderCurrentPage();
      else if (bootState === 'loading') renderBootLoading();
      else if (bootState === 'offline') renderBootOffline(bootWaitError || getState().bootError);
      const next = document.querySelector('#page .page-root');
      if (next) next.scrollTop = scrollTop;
    }
  });

  // Reconnect / initial load events
  on('loaded', handleLoaded);

  // Polling noticed the service is loading while the offline card is shown:
  // replace it with the waiting screen and restart the fallback timer.
  on('service:starting', () => {
    if (bootState !== 'offline' || current.page) return;
    bootWaitError = null;
    setState({ booted: true, starting: true, connected: false });
    showBootLoadingScreen();
    scheduleBootOfflineFallback();
  });

  updateShell();
  setState({ booted: true });
  armBootWatchdog();

  // First load (settings + all data)
  try {
    await actions.loadAll();
    await settleBootReady();
  } catch (err) {
    enterBootWaiting(err);
  }
}

// Expose a couple of helpers for debugging inside the WebView2 devtools.
window.__wallpaperai = { navigate, actions, getState };

boot().catch((err) => {
  console.error('[app] fatal boot error', err);
  showSplashError(api.humanError(err));
});
