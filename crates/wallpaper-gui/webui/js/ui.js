// Shared UI primitives: toasts, modals, drawers, context menus, tooltips,
// and a few "native action + toast" helpers used by several pages.

import { icon } from './icons.js';
import { t } from './i18n.js';
import { esc, basename } from './format.js';
import * as api from './api.js';

export const qs = (sel, root = document) => root.querySelector(sel);
export const qsa = (sel, root = document) => Array.from(root.querySelectorAll(sel));

/** Replace the children of an element with an HTML string or a Node. */
export function fill(el, content) {
  if (!el) return;
  if (content instanceof Node) {
    el.replaceChildren(content);
  } else if (Array.isArray(content)) {
    el.replaceChildren(...content.filter(Boolean));
  } else {
    el.innerHTML = content == null ? '' : String(content);
  }
}

export function htmlToNode(html) {
  const tpl = document.createElement('template');
  tpl.innerHTML = String(html).trim();
  return tpl.content.firstElementChild;
}

/* ==========================================================================
   Toasts
   ========================================================================== */
const TOAST_ICONS = {
  info: 'info',
  success: 'circle-check',
  error: 'circle-alert',
  warning: 'triangle-alert',
};

export function toast(message, opts = {}) {
  const root = document.getElementById('toast-root');
  if (!root) return { dismiss() {} };
  const type = opts.type || 'info';
  const duration = opts.duration ?? (type === 'error' ? 7200 : 4800);
  const text = String(message ?? '');

  // Deduplicate identical messages that are still on screen.
  for (const existing of qsa('.toast', root)) {
    if (existing.dataset.message === text && !existing.classList.contains('leaving')) {
      return existing.__handle;
    }
  }

  const el = document.createElement('div');
  el.className = `toast ${type}`;
  el.dataset.message = text;
  el.setAttribute('role', type === 'error' ? 'alert' : 'status');
  el.innerHTML = `
    <span class="toast-icon">${icon(opts.icon || TOAST_ICONS[type] || 'info', 15)}</span>
    <div class="toast-body">
      <div class="toast-title"></div>
      ${opts.detail ? '<div class="toast-msg"></div>' : ''}
    </div>
    <button class="toast-close" type="button" aria-label="${esc(t('common.toast.dismiss'))}">${icon('x', 13)}</button>
    ${duration > 0 ? '<span class="toast-progress"></span>' : ''}
  `;
  el.querySelector('.toast-title').textContent = text;
  if (opts.detail) el.querySelector('.toast-msg').textContent = String(opts.detail);

  let timer = null;
  let remaining = duration;
  let startedAt = 0;
  let closed = false;

  const handle = {
    el,
    dismiss() {
      if (closed) return;
      closed = true;
      clearTimeout(timer);
      el.classList.add('leaving');
      setTimeout(() => el.remove(), 220);
    },
  };
  el.__handle = handle;

  const start = () => {
    if (duration <= 0) return;
    startedAt = Date.now();
    timer = setTimeout(() => handle.dismiss(), remaining);
  };
  el.addEventListener('mouseenter', () => {
    if (duration <= 0 || closed) return;
    clearTimeout(timer);
    remaining = Math.max(800, remaining - (Date.now() - startedAt));
    const bar = el.querySelector('.toast-progress');
    if (bar) bar.style.animationPlayState = 'paused';
  });
  el.addEventListener('mouseleave', () => {
    if (duration <= 0 || closed) return;
    const bar = el.querySelector('.toast-progress');
    if (bar) bar.style.animationPlayState = 'running';
    start();
  });
  el.querySelector('.toast-close').addEventListener('click', () => handle.dismiss());
  const bar = el.querySelector('.toast-progress');
  if (bar && duration > 0) bar.style.animationDuration = `${duration}ms`;

  root.appendChild(el);
  // Cap the number of live toasts. dismiss() only schedules removal after
  // the leave transition, so evict synchronously: an untouched loop would
  // keep seeing the same leaving node as firstElementChild and spin forever.
  const live = qsa('.toast', root).filter((node) => !node.classList.contains('leaving'));
  while (live.length > 5) {
    const oldest = live.shift();
    if (oldest.__handle) oldest.__handle.dismiss();
    oldest.remove();
  }
  start();
  return handle;
}

toast.info = (msg, opts = {}) => toast(msg, { ...opts, type: 'info' });
toast.success = (msg, opts = {}) => toast(msg, { ...opts, type: 'success' });
toast.error = (msg, opts = {}) => toast(msg, { ...opts, type: 'error' });
toast.warning = (msg, opts = {}) => toast(msg, { ...opts, type: 'warning' });
toast.dismissAll = () => {
  const root = document.getElementById('toast-root');
  if (!root) return;
  qsa('.toast', root).forEach((el) => el.__handle?.dismiss());
};

/* ==========================================================================
   Overlay stack (Esc closes the top-most overlay)
   ========================================================================== */
const overlayStack = [];

function pushOverlay(handle) {
  overlayStack.push(handle);
}
function popOverlay(handle) {
  const idx = overlayStack.indexOf(handle);
  if (idx >= 0) overlayStack.splice(idx, 1);
}
document.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape' || overlayStack.length === 0) return;
  const top = overlayStack[overlayStack.length - 1];
  if (top.dismissible()) {
    event.preventDefault();
    event.stopPropagation();
    top.close();
  }
}, true);

function makeOverlay(options, kind) {
  const {
    title = '',
    subtitle = '',
    body = '',
    footer = null,
    size = 'md',
    className = '',
    dismissible = true,
    onClose = null,
    onMount = null,
  } = options || {};

  const layer = document.createElement('div');
  layer.className = `${kind}-layer ${className}`.trim();
  if (kind === 'modal') {
    layer.innerHTML = `
      <div class="modal modal-${size}" role="dialog" aria-modal="true">
        <div class="modal-head">
          <div class="modal-head-main">
            <div class="modal-title"></div>
            <div class="modal-sub"></div>
          </div>
          <button class="btn-icon modal-close" type="button" aria-label="${esc(t('common.action.close'))}">${icon('x', 17)}</button>
        </div>
        <div class="modal-body"></div>
        <div class="modal-foot"></div>
      </div>`;
  } else {
    layer.innerHTML = `
      <div class="drawer-panel drawer-${size}" role="dialog" aria-modal="true">
        <div class="drawer-head">
          <div class="drawer-head-main">
            <div class="drawer-title"></div>
            <div class="drawer-sub"></div>
          </div>
          <button class="btn-icon drawer-close" type="button" aria-label="${esc(t('common.action.close'))}">${icon('x', 18)}</button>
        </div>
        <div class="drawer-body"></div>
        <div class="drawer-foot"></div>
      </div>`;
  }

  const root = layer.querySelector(kind === 'modal' ? '.modal' : '.drawer-panel');
  const titleEl = layer.querySelector(kind === 'modal' ? '.modal-title' : '.drawer-title');
  const subEl = layer.querySelector(kind === 'modal' ? '.modal-sub' : '.drawer-sub');
  const bodyEl = layer.querySelector(kind === 'modal' ? '.modal-body' : '.drawer-body');
  const footEl = layer.querySelector(kind === 'modal' ? '.modal-foot' : '.drawer-foot');
  const closeBtn = layer.querySelector(kind === 'modal' ? '.modal-close' : '.drawer-close');
  const host = document.getElementById(kind === 'modal' ? 'modal-root' : 'modal-root');

  titleEl.textContent = title;
  subEl.textContent = subtitle;
  if (!subtitle) subEl.style.display = 'none';
  fill(bodyEl, body);
  if (footer === null || footer === undefined || footer === '') footEl.style.display = 'none';
  else fill(footEl, footer);

  let closed = false;
  let isDismissible = dismissible;
  let resolveClose;
  const closedPromise = new Promise((resolve) => { resolveClose = resolve; });
  const previousFocus = document.activeElement;

  const handle = {
    layer,
    root,
    body: bodyEl,
    foot: footEl,
    closed: closedPromise,
    get isOpen() { return !closed; },
    setTitle(text) { titleEl.textContent = text; },
    setSubtitle(text) {
      subEl.textContent = text || '';
      subEl.style.display = text ? '' : 'none';
    },
    setBody(content) { fill(bodyEl, content); },
    setFooter(content) {
      if (content === null || content === undefined || content === '') {
        footEl.style.display = 'none';
        fill(footEl, '');
      } else {
        footEl.style.display = '';
        fill(footEl, content);
      }
    },
    setDismissible(value) { isDismissible = Boolean(value); closeBtn.style.display = isDismissible ? '' : 'none'; },
    close(result) {
      if (closed) return;
      closed = true;
      popOverlay(handle);
      layer.classList.add('closing');
      const finalize = () => {
        layer.remove();
        if (previousFocus && typeof previousFocus.focus === 'function') {
          try { previousFocus.focus({ preventScroll: true }); } catch { /* ignore */ }
        }
        try { onClose?.(result); } finally { resolveClose(result); }
      };
      setTimeout(finalize, 170);
    },
    dismissible: () => isDismissible,
  };

  // If not dismissible, hide the X button from the start.
  if (!dismissible) closeBtn.style.display = 'none';
  closeBtn.addEventListener('click', () => handle.close());
  // Clicking the scrim never dismisses the overlay: use the X button or Esc.
  // Mandatory overlays keep a subtle shake as feedback; preventDefault stops
  // a stray scrim click from blurring the focused field inside the dialog.
  layer.addEventListener('pointerdown', (event) => {
    if (event.target !== layer) return;
    event.preventDefault();
    if (isDismissible) return;
    root.animate?.(
      [{ transform: 'translateX(0)' }, { transform: 'translateX(-4px)' }, { transform: 'translateX(4px)' }, { transform: 'translateX(0)' }],
      { duration: 200, easing: 'ease-out' },
    );
  });

  host.appendChild(layer);
  pushOverlay(handle);
  // Focus first focusable element inside the body, else the dialog itself.
  requestAnimationFrame(() => {
    const target = bodyEl.querySelector('[data-autofocus], input:not([type=hidden]):not([disabled]), textarea:not([disabled]), select:not([disabled])')
      || root.querySelector('.modal-foot .btn-primary, .drawer-foot .btn-primary');
    if (target) {
      try { target.focus({ preventScroll: true }); } catch { /* ignore */ }
    } else {
      root.setAttribute('tabindex', '-1');
      root.focus({ preventScroll: true });
    }
  });
  if (typeof onMount === 'function') onMount(handle);
  return handle;
}

export function showModal(options) {
  return makeOverlay(options, 'modal');
}

export function showDrawer(options) {
  return makeOverlay(options, 'drawer');
}

/** Promise-based confirmation dialog. Resolves true when confirmed. */
export function confirmDialog({ title, message = '', confirmLabel, cancelLabel, danger = false, icon: iconName = null }) {
  return new Promise((resolve) => {
    let answered = false;
    const modal = showModal({
      title,
      size: 'sm',
      body: `
        <div class="row-top gap-12">
          ${iconName ? `<span class="confirm-icon ${danger ? 'danger' : ''}">${icon(iconName, 18)}</span>` : ''}
          <div class="grow muted confirm-text"></div>
        </div>`,
      footer: `
        <button class="btn btn-ghost" type="button" data-act="cancel">${esc(cancelLabel || t('common.action.cancel'))}</button>
        <button class="btn ${danger ? 'btn-danger' : 'btn-primary'}" type="button" data-act="ok">${esc(confirmLabel || t('common.action.confirm'))}</button>`,
      onClose: (result) => {
        if (!answered) resolve(false);
        else resolve(Boolean(result));
      },
      onMount(handle) {
        const textEl = handle.body.querySelector('.confirm-text');
        if (message instanceof Node) textEl.replaceChildren(message);
        else textEl.textContent = String(message);
        handle.foot.querySelector('[data-act="cancel"]').addEventListener('click', () => handle.close(false));
        handle.foot.querySelector('[data-act="ok"]').addEventListener('click', () => {
          answered = true;
          handle.close(true);
        });
        // Delay focus slightly so the modal's default focus logic doesn't override it.
        setTimeout(() => {
          const target = danger ? handle.foot.querySelector('[data-act="cancel"]') : handle.foot.querySelector('[data-act="ok"]');
          target?.focus();
        }, 30);
      },
    });
    if (!modal) resolve(false);
  });
}

/* ==========================================================================
   Context menus / dropdown menus
   ========================================================================== */
export function showMenu(items, opts = {}) {
  const { x, y, anchor, align = 'start' } = opts;
  const root = document.getElementById('ctx-root');
  const layer = document.createElement('div');
  layer.className = 'ctx-layer';
  const menu = document.createElement('div');
  menu.className = 'ctx-menu';
  menu.setAttribute('role', 'menu');

  const entries = [];
  for (const item of items) {
    if (!item) continue;
    if (item === 'sep' || item.separator) {
      const sep = document.createElement('div');
      sep.className = 'ctx-sep';
      menu.appendChild(sep);
      continue;
    }
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = `ctx-item${item.danger ? ' danger' : ''}`;
    btn.setAttribute('role', 'menuitem');
    btn.disabled = Boolean(item.disabled);
    btn.innerHTML = `${item.icon ? icon(item.icon, 15) : '<span style="width:15px;flex:none"></span>'}<span class="grow">${esc(item.label)}</span>${item.hint ? `<span class="ctx-hint">${esc(item.hint)}</span>` : ''}`;
    if (item.title) btn.title = item.title;
    btn.addEventListener('click', (event) => {
      event.stopPropagation();
      close();
      try { item.onClick?.(); } catch (e) { console.error(e); }
    });
    menu.appendChild(btn);
    entries.push(btn);
  }

  layer.appendChild(menu);
  root.appendChild(layer);

  // Position inside the viewport.
  const place = () => {
    const rect = menu.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    let left = x ?? 0;
    let top = y ?? 0;
    if (anchor) {
      const a = anchor.getBoundingClientRect();
      left = align === 'end' ? a.right - rect.width : a.left;
      top = a.bottom + 6;
      if (top + rect.height > vh - 8 && a.top - rect.height - 6 > 8) top = a.top - rect.height - 6;
    }
    left = Math.min(Math.max(8, left), Math.max(8, vw - rect.width - 8));
    top = Math.min(Math.max(8, top), Math.max(8, vh - rect.height - 8));
    menu.style.left = `${left}px`;
    menu.style.top = `${top}px`;
  };
  place();

  const onPointer = (event) => {
    if (!menu.contains(event.target)) close();
  };
  const onKey = (event) => {
    if (event.key === 'Escape') {
      event.stopPropagation();
      close();
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const enabled = entries.filter((b) => !b.disabled);
      if (!enabled.length) return;
      const idx = enabled.indexOf(document.activeElement);
      const next = event.key === 'ArrowDown'
        ? enabled[(idx + 1 + enabled.length) % enabled.length]
        : enabled[(idx - 1 + enabled.length) % enabled.length];
      next.focus();
    }
  };
  const onReflow = () => close();
  let closedFlag = false;
  function close() {
    if (closedFlag) return;
    closedFlag = true;
    document.removeEventListener('pointerdown', onPointer, true);
    document.removeEventListener('keydown', onKey, true);
    window.removeEventListener('resize', onReflow);
    window.removeEventListener('blur', onReflow);
    layer.remove();
  }
  setTimeout(() => {
    document.addEventListener('pointerdown', onPointer, true);
    document.addEventListener('keydown', onKey, true);
    window.addEventListener('resize', onReflow);
    window.addEventListener('blur', onReflow);
  }, 0);
  layer.addEventListener('contextmenu', (event) => event.preventDefault());
  return { close, menu };
}

/* ==========================================================================
   Tooltips (global delegation for [data-tip])
   ========================================================================== */
let tooltipReady = false;
let tipTimer = null;
let tipTarget = null;

function positionTip(tip, target) {
  const rect = target.getBoundingClientRect();
  const tipRect = tip.getBoundingClientRect();
  const side = target.dataset.tipSide || 'top';
  const margin = 8;
  let top;
  let left;
  if (side === 'bottom') {
    top = rect.bottom + 8;
    left = rect.left + rect.width / 2 - tipRect.width / 2;
  } else if (side === 'right') {
    top = rect.top + rect.height / 2 - tipRect.height / 2;
    left = rect.right + 8;
  } else if (side === 'left') {
    top = rect.top + rect.height / 2 - tipRect.height / 2;
    left = rect.left - tipRect.width - 8;
  } else {
    top = rect.top - tipRect.height - 8;
    left = rect.left + rect.width / 2 - tipRect.width / 2;
  }
  left = Math.min(Math.max(margin, left), window.innerWidth - tipRect.width - margin);
  top = Math.min(Math.max(margin, top), window.innerHeight - tipRect.height - margin);
  tip.style.left = `${left}px`;
  tip.style.top = `${top}px`;
}

function hideTip() {
  clearTimeout(tipTimer);
  tipTarget = null;
  const root = document.getElementById('tooltip-root');
  if (root) root.innerHTML = '';
}

export function attachTooltips() {
  if (tooltipReady) return;
  tooltipReady = true;

  const show = (target) => {
    const text = target.getAttribute('data-tip');
    if (!text) return;
    clearTimeout(tipTimer);
    tipTimer = setTimeout(() => {
      if (!document.body.contains(target)) return;
      tipTarget = target;
      const root = document.getElementById('tooltip-root');
      root.innerHTML = `<div class="tip"></div>`;
      const tip = root.firstElementChild;
      tip.textContent = text;
      positionTip(tip, target);
    }, 320);
  };

  document.addEventListener('pointerover', (event) => {
    const target = event.target.closest?.('[data-tip]');
    if (!target || target === tipTarget) return;
    hideTip();
    show(target);
  });
  document.addEventListener('pointerout', (event) => {
    const target = event.target.closest?.('[data-tip]');
    if (!target) return;
    if (event.relatedTarget && target.contains(event.relatedTarget)) return;
    hideTip();
  });
  document.addEventListener('focusin', (event) => {
    const target = event.target.closest?.('[data-tip]');
    if (target) show(target);
  });
  document.addEventListener('focusout', hideTip);
  document.addEventListener('pointerdown', hideTip, true);
  window.addEventListener('scroll', hideTip, true);
  window.addEventListener('resize', hideTip);
  window.addEventListener('blur', hideTip);
  document.addEventListener('keydown', (event) => { if (event.key === 'Escape') hideTip(); });
}

/* ==========================================================================
   Shared HTML fragments
   ========================================================================== */
export function infoTip(text) {
  return `<button type="button" class="info-tip" data-tip="${esc(text)}" aria-label="${esc(text)}">${icon('info', 13)}</button>`;
}

export function emptyState({ icon: iconName = 'sparkles', title = '', text = '', action = '', class: extra = '' } = {}) {
  return `
    <div class="empty ${extra}">
      <div class="empty-icon">${icon(iconName, 24)}</div>
      <div class="empty-title">${esc(title)}</div>
      ${text ? `<div class="empty-text">${esc(text)}</div>` : ''}
      ${action ? `<div class="empty-actions">${action}</div>` : ''}
    </div>`;
}

export function spinner(size = 16) {
  return `<span class="spinner">${icon('loader-circle', size)}</span>`;
}

/* ==========================================================================
   Native actions with consistent toasts
   ========================================================================== */
export async function copyTextToClipboard(text, okMessage) {
  try {
    await api.copyText(String(text ?? ''));
    toast.success(okMessage || t('common.toast.clipboardCopied'));
    return true;
  } catch (err) {
    toast.error(t('common.toast.clipboardFailed', { error: api.humanError(err) }));
    return false;
  }
}

export async function saveImageWithDialog(sourcePath, suggestedName) {
  if (!sourcePath) {
    toast.error(t('common.errors.missing'));
    return null;
  }
  try {
    const dest = await api.saveImage(sourcePath, suggestedName || basename(sourcePath), t('common.action.saveImage'));
    if (dest) {
      toast.success(t('common.toast.imageSaved'), { detail: t('common.toast.imageSavedPath', { path: dest }) });
      return dest;
    }
    return null;
  } catch (err) {
    toast.error(t('common.toast.imageSaveFailed', { error: api.humanError(err) }));
    return null;
  }
}

export async function copyImageWithToast(path) {
  if (!path) {
    toast.error(t('common.toast.imageReadFailed', { error: t('common.errors.missing') }));
    return false;
  }
  try {
    await api.copyImage(path);
    toast.success(t('common.toast.imageCopied'));
    return true;
  } catch (err) {
    const msg = api.humanError(err) === t('common.errors.missing')
      ? t('common.toast.imageReadFailed', { error: msgOrMissing(err) })
      : t('common.toast.imageCopyFailed', { error: api.humanError(err) });
    toast.error(msg);
    return false;
  }
}

function msgOrMissing(err) {
  return api.humanError(err);
}

export async function openFolderWithToast(path, reveal = false) {
  if (!path) return;
  try {
    await api.openPath(path, reveal);
  } catch (err) {
    toast.error(t('common.toast.folderFailed', { error: api.humanError(err) }));
  }
}

/** "wallpaperai-20261222-140512.png" style suggested file name. */
export function suggestedImageName(sourcePath, prefix = 'wallpaperai') {
  const now = new Date();
  const p = (n) => String(n).padStart(2, '0');
  const stamp = `${now.getFullYear()}${p(now.getMonth() + 1)}${p(now.getDate())}-${p(now.getHours())}${p(now.getMinutes())}${p(now.getSeconds())}`;
  const extMatch = /\.([a-z0-9]+)$/i.exec(sourcePath || '');
  const ext = extMatch ? extMatch[1].toLowerCase() : 'png';
  return `${prefix}-${stamp}.${ext}`;
}

/** Small confirm helper for destructive actions with consistent labels. */
export function confirmDelete({ title, message }) {
  return confirmDialog({
    title,
    message,
    confirmLabel: t('common.action.delete'),
    cancelLabel: t('common.action.cancel'),
    danger: true,
    icon: 'trash-2',
  });
}
