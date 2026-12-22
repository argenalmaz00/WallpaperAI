// Reusable interactive components built as plain DOM: custom select,
// segmented control, tabs, and HTML factories for switches / ranges / checks.

import { icon } from './icons.js';
import { esc } from './format.js';
import { t } from './i18n.js';

/* ==========================================================================
   Custom select (accessible listbox with search, keyboard, fixed popover)
   ========================================================================== */
export function createSelect(options = {}) {
  let items = (options.options || []).map((o) => ({ ...o }));
  let value = options.value ?? null;
  let disabled = Boolean(options.disabled);
  let isOpen = false;
  let menu = null;
  let searchInput = null;
  let activeIndex = -1;
  let query = '';

  const el = document.createElement('div');
  el.className = `select${options.size === 'sm' ? ' select-sm' : ''}${options.className ? ` ${options.className}` : ''}`;

  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'select-trigger';
  btn.setAttribute('aria-haspopup', 'listbox');
  btn.setAttribute('aria-expanded', 'false');
  if (options.ariaLabel) btn.setAttribute('aria-label', options.ariaLabel);
  const valueEl = document.createElement('span');
  valueEl.className = 'select-value';
  const chevron = document.createElement('span');
  chevron.innerHTML = icon('chevron-down', 14);
  btn.append(valueEl, chevron.firstElementChild);
  el.appendChild(btn);

  function currentOption() {
    return items.find((o) => o.value === value) || null;
  }

  function sync() {
    const opt = currentOption();
    if (opt) {
      valueEl.classList.remove('placeholder');
      valueEl.innerHTML = `${opt.icon ? `<span class="select-icon">${icon(opt.icon, 15)}</span>` : ''}<span>${esc(opt.label)}</span>`;
    } else {
      valueEl.classList.add('placeholder');
      valueEl.textContent = options.placeholder || '—';
    }
    btn.disabled = disabled;
    btn.title = opt ? String(opt.label) : '';
  }

  function filtered() {
    const q = query.trim().toLowerCase();
    if (!q) return items;
    return items.filter((o) => (String(o.label) + ' ' + String(o.hint || '')).toLowerCase().includes(q));
  }

  function setActive(idx) {
    const buttons = menu ? Array.from(menu.querySelectorAll('.select-option')) : [];
    if (!buttons.length) { activeIndex = -1; return; }
    activeIndex = (idx + buttons.length) % buttons.length;
    buttons.forEach((b, i) => b.classList.toggle('is-active', i === activeIndex));
    buttons[activeIndex].scrollIntoView({ block: 'nearest' });
  }

  function choose(opt) {
    if (!opt || opt.disabled) return;
    const changed = opt.value !== value;
    value = opt.value;
    sync();
    close();
    if (changed) {
      try { options.onChange?.(value, opt); } catch (e) { console.error(e); }
      el.dispatchEvent(new CustomEvent('change', { detail: value, bubbles: true }));
    }
  }

  function renderList() {
    if (!menu) return;
    const list = menu.querySelector('.select-list');
    const opts = filtered();
    if (!opts.length) {
      list.innerHTML = `<div class="select-empty">${esc(options.emptyText || '—')}</div>`;
      activeIndex = -1;
      return;
    }
    let lastGroup = null;
    const html = [];
    for (const opt of opts) {
      if (opt.group && opt.group !== lastGroup) {
        lastGroup = opt.group;
        html.push(`<div class="select-group-label">${esc(opt.group)}</div>`);
      }
      const selected = opt.value === value;
      html.push(`
        <button type="button" class="select-option${selected ? ' is-selected' : ''}" role="option" aria-selected="${selected}" ${opt.disabled ? 'disabled' : ''} data-idx="${items.indexOf(opt)}">
          ${opt.icon ? `<span class="opt-icon">${icon(opt.icon, 16)}</span>` : ''}
          <span class="select-option-text">
            <span class="select-option-label">${esc(opt.label)}</span>
            ${opt.hint ? `<span class="select-option-hint">${esc(opt.hint)}</span>` : ''}
          </span>
          ${opt.badge ? `<span class="badge opt-badge">${esc(opt.badge)}</span>` : ''}
          ${selected ? `<span class="check-icon">${icon('check', 15)}</span>` : ''}
        </button>`);
    }
    list.innerHTML = html.join('');
    activeIndex = -1;
    list.querySelectorAll('.select-option').forEach((b) => {
      b.addEventListener('click', (event) => {
        event.stopPropagation();
        choose(items[Number(b.dataset.idx)]);
      });
    });
    const sel = list.querySelector('.select-option.is-selected');
    if (sel) sel.scrollIntoView({ block: 'nearest' });
  }

  function positionMenu() {
    if (!menu) return;
    const rect = btn.getBoundingClientRect();
    const width = Math.min(Math.max(rect.width, options.menuMinWidth || 200), window.innerWidth - 16);
    menu.style.width = `${width}px`;
    const mh = menu.getBoundingClientRect().height;
    const below = window.innerHeight - rect.bottom - 10;
    const above = rect.top - 10;
    let top;
    if (below >= Math.min(mh, 220) || below >= above) top = rect.bottom + 6;
    else top = rect.top - mh - 6;
    top = Math.max(8, Math.min(top, window.innerHeight - mh - 8));
    const left = Math.max(8, Math.min(rect.left, window.innerWidth - width - 8));
    menu.style.left = `${left}px`;
    menu.style.top = `${top}px`;
  }

  function open() {
    if (disabled || isOpen) return;
    closeAllSelects(el);
    isOpen = true;
    query = '';
    el.classList.add('open');
    btn.setAttribute('aria-expanded', 'true');

    menu = document.createElement('div');
    menu.className = 'select-menu';
    menu.setAttribute('role', 'listbox');
    menu.tabIndex = -1;
    const searchable = options.searchable !== false && items.length >= 8;
    menu.innerHTML = `
      ${searchable ? `<div class="select-search"><input class="input" type="text" placeholder="${esc(options.searchPlaceholder || t('common.action.search'))}" autocomplete="off" spellcheck="false"></div>` : ''}
      <div class="select-list"></div>`;
    document.getElementById('popover-root').appendChild(menu);
    searchInput = menu.querySelector('.select-search input');
    if (searchInput) {
      searchInput.value = '';
      searchInput.addEventListener('input', () => {
        query = searchInput.value;
        renderList();
      });
    }
    renderList();
    positionMenu();

    menu.addEventListener('keydown', (event) => {
      if (event.key === 'ArrowDown') { event.preventDefault(); setActive(activeIndex + 1); }
      else if (event.key === 'ArrowUp') { event.preventDefault(); setActive(activeIndex - 1); }
      else if (event.key === 'Enter') {
        event.preventDefault();
        const list = filtered();
        if (activeIndex >= 0 && list[activeIndex]) choose(list[activeIndex]);
        else if (list.length === 1) choose(list[0]);
      } else if (event.key === 'Tab') {
        close();
      }
    });
    if (searchInput) setTimeout(() => { if (searchInput.isConnected) { try { searchInput.focus({ preventScroll: true }); } catch { /* closed meanwhile */ } } }, 10);
    else menu.focus({ preventScroll: true });

    // Defer listener registration so the opening click doesn't immediately close it.
    setTimeout(() => {
      document.addEventListener('pointerdown', onDocPointer, true);
      window.addEventListener('resize', close, { passive: true });
      window.addEventListener('scroll', onScroll, true);
    }, 0);
  }

  function onDocPointer(event) {
    if (!isOpen) return;
    if (menu && (menu.contains(event.target) || btn.contains(event.target))) return;
    close(false);
  }
  function onScroll(event) {
    if (menu && event.target instanceof Node && menu.contains(event.target)) return;
    close(false);
  }

  function close(restoreFocus = true) {
    if (!isOpen) return;
    isOpen = false;
    el.classList.remove('open');
    btn.setAttribute('aria-expanded', 'false');
    document.removeEventListener('pointerdown', onDocPointer, true);
    window.removeEventListener('resize', close);
    window.removeEventListener('scroll', onScroll, true);
    if (menu) menu.remove();
    menu = null;
    searchInput = null;
    if (restoreFocus) btn.focus({ preventScroll: true });
  }

  btn.addEventListener('click', () => (isOpen ? close() : open()));
  btn.addEventListener('keydown', (event) => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Enter' || event.key === ' ') {
      if (!isOpen) {
        event.preventDefault();
        open();
      }
    }
  });

  sync();

  const api = {
    el,
    getValue: () => value,
    getOption: () => currentOption(),
    setValue(next, opts = {}) {
      if (next === value) return;
      value = next;
      sync();
      if (!opts.silent) {
        const opt = currentOption();
        try { options.onChange?.(value, opt); } catch (e) { console.error(e); }
      }
    },
    setOptions(nextOptions, nextValue) {
      items = (nextOptions || []).map((o) => ({ ...o }));
      if (nextValue !== undefined) value = nextValue;
      if (isOpen) { renderList(); positionMenu(); }
      sync();
    },
    setDisabled(next) {
      disabled = Boolean(next);
      sync();
    },
    open,
    close,
    focus: () => btn.focus(),
    destroy() { close(false); el.remove(); },
    button: btn,
  };
  el.__select = api;
  return api;
}

function closeAllSelects(except) {
  document.querySelectorAll('.select.open').forEach((node) => {
    if (node !== except && node.__select) node.__select.close(false);
  });
}

/* ==========================================================================
   Segmented control
   ========================================================================== */
export function createSegmented({ options = [], value = null, onChange, className = '', ariaLabel = '' } = {}) {
  let items = options.map((o) => ({ ...o }));
  let current = value;
  const el = document.createElement('div');
  el.className = `seg${className ? ` ${className}` : ''}`;
  el.setAttribute('role', 'tablist');
  if (ariaLabel) el.setAttribute('aria-label', ariaLabel);

  function render() {
    el.innerHTML = items.map((opt) => `
      <button type="button" class="seg-btn${opt.value === current ? ' active' : ''}" role="tab" aria-selected="${opt.value === current}" data-value="${esc(opt.value)}" ${opt.disabled ? 'disabled' : ''}>
        ${opt.icon ? icon(opt.icon, 14) : ''}<span>${esc(opt.label)}</span>
      </button>`).join('');
  }
  el.addEventListener('click', (event) => {
    const btn = event.target.closest('.seg-btn');
    if (!btn || btn.disabled) return;
    const next = btn.dataset.value;
    if (next === current) return;
    current = next;
    render();
    try { onChange?.(current); } catch (e) { console.error(e); }
  });
  render();

  return {
    el,
    getValue: () => current,
    setValue(next) { current = next; render(); },
    setOptions(next) { items = next.map((o) => ({ ...o })); render(); },
  };
}

/* ==========================================================================
   Tabs
   ========================================================================== */
export function createTabs({ tabs = [], value = null, onChange, className = '' } = {}) {
  let current = value ?? tabs[0]?.id ?? null;
  const el = document.createElement('div');
  el.className = `tabs${className ? ` ${className}` : ''}`;
  el.setAttribute('role', 'tablist');

  function render() {
    el.innerHTML = tabs.map((tab) => `
      <button type="button" class="tab${tab.id === current ? ' active' : ''}" role="tab" aria-selected="${tab.id === current}" data-tab="${esc(tab.id)}">
        ${tab.icon ? icon(tab.icon, 15) : ''}<span>${esc(tab.label)}</span>
        ${tab.badge ? `<span class="tab-badge">${esc(tab.badge)}</span>` : ''}
      </button>`).join('');
  }
  el.addEventListener('click', (event) => {
    const btn = event.target.closest('.tab');
    if (!btn) return;
    const next = btn.dataset.tab;
    if (next === current) return;
    current = next;
    render();
    try { onChange?.(current); } catch (e) { console.error(e); }
  });
  render();
  return {
    el,
    getValue: () => current,
    setValue(next) { current = next; render(); },
    setTabs(next, nextValue) {
      tabs = next;
      if (nextValue !== undefined) current = nextValue;
      render();
    },
    setBadge(id, badge) {
      const tab = tabs.find((x) => x.id === id);
      if (tab) { tab.badge = badge; render(); }
    },
  };
}

/* ==========================================================================
   HTML factories for delegated widgets
   ========================================================================== */
export function switchHtml(name, checked, attrs = '', extraAttrs = '') {
  return `<button type="button" class="switch" role="switch" aria-checked="${checked ? 'true' : 'false'}" data-switch="${esc(name)}" aria-label="${esc(attrs || name)}" ${extraAttrs}></button>`;
}

export function readSwitch(el) {
  return el.getAttribute('aria-checked') === 'true';
}

export function setSwitch(el, checked) {
  el.setAttribute('aria-checked', checked ? 'true' : 'false');
}

export function toggleSwitch(el) {
  const next = el.getAttribute('aria-checked') !== 'true';
  el.setAttribute('aria-checked', next ? 'true' : 'false');
  return next;
}

export function checkHtml({ name = '', checked = false, label = '', attrs = '' }) {
  return `<label class="check"><input type="checkbox" data-check="${esc(name)}" ${checked ? 'checked' : ''} ${attrs}><span class="check-box" aria-hidden="true"></span>${label ? `<span>${esc(label)}</span>` : ''}</label>`;
}

export function isCheckChecked(el) {
  return Boolean(el && el.checked);
}

/** Updates the gradient fill on a range input. Call on creation and on input. */
export function setRangeFill(input) {
  if (!input) return;
  const min = Number(input.min || 0);
  const max = Number(input.max || 100);
  const val = Number(input.value || 0);
  const pct = max > min ? ((val - min) / (max - min)) * 100 : 0;
  input.style.setProperty('--fill', `${Math.max(0, Math.min(100, pct))}%`);
}

export function rangeHtml({ name = '', min = 0, max = 100, step = 1, value = 0, attrs = '' }) {
  const minN = Number(min), maxN = Number(max), val = Number(value);
  const pct = maxN > minN ? ((val - minN) / (maxN - minN)) * 100 : 0;
  return `<input type="range" class="range" data-range="${esc(name)}" min="${minN}" max="${maxN}" step="${step}" value="${val}" style="--fill:${Math.max(0, Math.min(100, pct))}%" ${attrs}>`;
}
