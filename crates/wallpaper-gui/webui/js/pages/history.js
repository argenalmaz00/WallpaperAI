// History — generated wallpaper gallery with filters, a masonry grid and a
// full-window lightbox. All strings live in the page-scoped "history" bundle.

import { register, t } from '../i18n.js';
import { icon } from '../icons.js';
import {
  esc, imageUrl, basename, fmtDate, fmtTime, fmtDateTime, fmtDurationLong,
  clamp, debounce,
} from '../format.js';
import { getState, setState, subscribe, prefs, savePrefs, persistSession } from '../store.js';
import { rangeHtml, setRangeFill } from '../components.js';
import * as actions from '../actions.js';
import * as ui from '../ui.js';
import * as api from '../api.js';
import { navigate } from '../router.js';

register('history', {
  en: {
    eyebrow: 'Collection',
    title: 'History',
    'count.one': '{n} image',
    'count.few': '{n} images',
    'count.many': '{n} images',
    'count.ofTotal': 'of {total}',

    'search.placeholder': 'Search by prompt…',
    'search.label': 'Search history',
    'search.clear': 'Clear search',
    'search.busy': 'Searching…',

    'action.refresh': 'Refresh',
    'action.openFolder': 'Open images folder',
    'action.clearFilters': 'Clear filters',
    'action.copyPrompt': 'Copy prompt',
    'action.copy': 'Copy',
    'action.save': 'Save image',
    'action.copyImage': 'Copy image',
    'action.apply': 'Apply wallpaper',
    'action.applyLock': 'Set as lock screen wallpaper',
    'action.showInFolder': 'Show in folder',
    'action.studio': 'Use parameters in Studio',
    'action.delete': 'Delete',

    'filters.label': 'Filters',
    'filters.period': 'Period',
    'filters.backend': 'Backend',
    'filters.all': 'All',
    'filters.active.one': '{n} filter',
    'filters.active.few': '{n} filters',
    'filters.active.many': '{n} filters',

    'period.today': 'Today',
    'period.7d': '7 days',
    'period.30d': '30 days',

    'size.label': 'Card size',
    'size.value': '{n} px',

    'empty.title': 'Your collection starts here',
    'empty.text': 'Generated wallpapers land here automatically, together with their prompt and generation settings.',
    'empty.cta': 'Open Studio',

    'noResults.title': 'Nothing matches',
    'noResults.text': 'Try another query or clear the filters.',

    'card.open': 'Open preview',
    'card.missing': 'File missing',
    'card.noPrompt': 'No prompt',
    'card.apply': 'Apply as wallpaper',
    'card.save': 'Save image',
    'card.copyImage': 'Copy image',
    'card.more': 'More actions',

    'menu.details': 'Details',
    'menu.copyPrompt': 'Copy prompt',
    'menu.showInFolder': 'Show in folder',
    'menu.useInStudio': 'Use parameters in Studio',
    'menu.delete': 'Delete',

    'toast.promptCopied': 'Prompt copied',
    'toast.deleted': 'Image deleted',
    'toast.deleteFailed': 'Could not delete the image: {error}',
    restored: 'Parameters loaded into Studio',

    'delete.title': 'Delete image?',
    'delete.withPrompt': '“{prompt}” and its image file will be deleted permanently.',
    'delete.noPrompt': 'This image will be deleted from the gallery along with its file. This cannot be undone.',

    'lightbox.position': '{index} of {total}',
    'lightbox.panelLabel': 'Image details',
    'lightbox.prev': 'Previous image',
    'lightbox.next': 'Next image',
    'lightbox.missingHint': 'The file was moved or deleted from disk.',

    'details.prompt': 'Prompt',
    'details.negative': 'Negative prompt',
    'details.title': 'Generation',
    'details.model': 'Model',
    'details.sampler': 'Sampler',
    'details.steps': 'Steps',
    'details.cfg': 'CFG scale',
    'details.seed': 'Seed',
    'details.duration': 'Duration',
    'details.created': 'Created',
    'details.device': 'Device',
    'details.file': 'File',
    'details.noPrompt': 'No prompt recorded',
  },
  ru: {
    eyebrow: 'Коллекция',
    title: 'История',
    'count.one': '{n} изображение',
    'count.few': '{n} изображения',
    'count.many': '{n} изображений',
    'count.ofTotal': 'из {total}',

    'search.placeholder': 'Поиск по prompt…',
    'search.label': 'Поиск по истории',
    'search.clear': 'Очистить поиск',
    'search.busy': 'Идёт поиск…',

    'action.refresh': 'Обновить',
    'action.openFolder': 'Открыть папку с изображениями',
    'action.clearFilters': 'Сбросить фильтры',
    'action.copyPrompt': 'Копировать prompt',
    'action.copy': 'Копировать',
    'action.save': 'Сохранить',
    'action.copyImage': 'Копировать',
    'action.apply': 'Сделать обоями',
    'action.applyLock': 'Установить на экран блокировки',
    'action.showInFolder': 'Показать в папке',
    'action.studio': 'Перенести в Студию',
    'action.delete': 'Удалить',

    'filters.label': 'Фильтры',
    'filters.period': 'Период',
    'filters.backend': 'Backend',
    'filters.all': 'Все',
    'filters.active.one': '{n} фильтр',
    'filters.active.few': '{n} фильтра',
    'filters.active.many': '{n} фильтров',

    'period.today': 'Сегодня',
    'period.7d': '7 дней',
    'period.30d': '30 дней',

    'size.label': 'Размер карточек',
    'size.value': '{n} px',

    'empty.title': 'Здесь начнётся ваша коллекция',
    'empty.text': 'Сгенерированные обои будут появляться здесь автоматически — вместе с prompt и параметрами генерации.',
    'empty.cta': 'Открыть Студию',

    'noResults.title': 'Ничего не найдено',
    'noResults.text': 'Измените запрос или сбросьте фильтры.',

    'card.open': 'Открыть изображение',
    'card.missing': 'Файл не найден',
    'card.noPrompt': 'Без prompt',
    'card.apply': 'Сделать обоями',
    'card.save': 'Сохранить',
    'card.copyImage': 'Копировать изображение',
    'card.more': 'Ещё действия',

    'menu.details': 'Подробнее',
    'menu.copyPrompt': 'Копировать prompt',
    'menu.showInFolder': 'Показать в папке',
    'menu.useInStudio': 'Перенести в Студию',
    'menu.delete': 'Удалить',

    'toast.promptCopied': 'Prompt скопирован',
    'toast.deleted': 'Изображение удалено',
    'toast.deleteFailed': 'Не удалось удалить изображение: {error}',
    restored: 'Параметры перенесены в Студию',

    'delete.title': 'Удалить изображение?',
    'delete.withPrompt': '«{prompt}» и файл изображения будут удалены безвозвратно.',
    'delete.noPrompt': 'Изображение будет удалено из галереи вместе с файлом. Отменить это нельзя.',

    'lightbox.position': '{index} из {total}',
    'lightbox.panelLabel': 'Сведения об изображении',
    'lightbox.prev': 'Предыдущее изображение',
    'lightbox.next': 'Следующее изображение',
    'lightbox.missingHint': 'Файл перемещён или удалён с диска.',

    'details.prompt': 'Prompt',
    'details.negative': 'Negative prompt',
    'details.title': 'Генерация',
    'details.model': 'Модель',
    'details.sampler': 'Sampler',
    'details.steps': 'Steps',
    'details.cfg': 'CFG scale',
    'details.seed': 'Seed',
    'details.duration': 'Время',
    'details.created': 'Создано',
    'details.device': 'Устройство',
    'details.file': 'Файл',
    'details.noPrompt': 'Prompt не сохранён',
  },
});

/* ==========================================================================
   Page state and small helpers
   ========================================================================== */
const PERIODS = ['all', 'today', '7d', '30d'];
const THUMB_MIN = 170;
const THUMB_MAX = 420;
const THUMB_STEP = 10;

let els = null;              // cached page elements (rebuilt on language switch)
let view = null;             // filters + UI state for the current mount
let lb = null;               // open lightbox session
let destroyed = false;
let unsubscribe = null;
let rootEl = null;
let refreshBusy = 0;
let searchBusy = false;
let searchSeq = 0;
let mountSeq = 0;
let debouncedSearch = null;
let cardMenu = null;
let lastPeriodHtml = '';
let lastBackendHtml = '';
let lastActiveHtml = '';
let lastGallerySig = '';
let seenIds = new Set();
const deletingIds = new Set();

function pluralKey(n) {
  if (getState().lang === 'ru') {
    const n10 = n % 10;
    const n100 = n % 100;
    if (n10 === 1 && n100 !== 11) return 'one';
    if (n10 >= 2 && n10 <= 4 && (n100 < 12 || n100 > 14)) return 'few';
    return 'many';
  }
  return n === 1 ? 'one' : 'many';
}

function countImages(n) {
  return t(`history.count.${pluralKey(n)}`, { n });
}

function countFilters(n) {
  return t(`history.filters.active.${pluralKey(n)}`, { n });
}

function backendLabel(value) {
  const raw = String(value || '').trim();
  if (!raw) return '—';
  const known = { cpu: 'CPU', cuda: 'CUDA', vulkan: 'Vulkan', metal: 'Metal', directml: 'DirectML', rocm: 'ROCm' };
  const key = raw.toLowerCase();
  if (known[key]) return known[key];
  return raw.charAt(0).toUpperCase() + raw.slice(1);
}

function parseTime(iso) {
  if (!iso) return null;
  const ts = new Date(iso).getTime();
  return Number.isNaN(ts) ? null : ts;
}

function startOfToday() {
  const now = new Date();
  return new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
}

function matchesPeriod(rec, period) {
  if (!period || period === 'all') return true;
  const ts = parseTime(rec.created_at);
  if (ts === null) return false;
  if (period === 'today') return ts >= startOfToday();
  const days = period === '7d' ? 7 : 30;
  return ts >= Date.now() - days * 86_400_000;
}

function matchesBackend(rec, backend) {
  return !backend || backend === 'all' || String(rec.backend || '').trim() === backend;
}

function historyRecords() {
  const list = getState().history;
  return Array.isArray(list) ? list : [];
}

function filteredRecords() {
  if (!view) return [];
  return historyRecords().filter((rec) => matchesPeriod(rec, view.period) && matchesBackend(rec, view.backend));
}

function backendValues() {
  const counts = new Map();
  for (const rec of historyRecords()) {
    const value = String(rec.backend || '').trim();
    if (!value) continue;
    counts.set(value, (counts.get(value) || 0) + 1);
  }
  return [...counts.entries()]
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .map(([value]) => value);
}

function hasActiveFilters() {
  return Boolean(view.query.trim()) || view.period !== 'all' || view.backend !== 'all';
}

function activeFilterCount() {
  let n = 0;
  if (view.query.trim()) n += 1;
  if (view.period !== 'all') n += 1;
  if (view.backend !== 'all') n += 1;
  return n;
}

function snippet(text, max = 160) {
  const flat = String(text || '').replace(/\s+/g, ' ').trim();
  if (!flat) return '';
  return flat.length > max ? `${flat.slice(0, Math.max(0, max - 1)).trimEnd()}…` : flat;
}

function promptFor(rec) {
  return snippet(rec.prompt, 240) || t('history.card.noPrompt');
}

function cardSig(rec) {
  return JSON.stringify([
    getState().lang,
    rec.image_path || '', rec.width || 0, rec.height || 0,
    rec.prompt || '', rec.backend || '', rec.model_name || '',
  ]);
}

function panelSig(rec) {
  return JSON.stringify([
    rec.image_path || '', rec.prompt || '', rec.negative_prompt || '',
    rec.model_id || '', rec.model_name || '', rec.backend || '', rec.device || '',
    rec.seed, rec.width, rec.height, rec.steps, rec.cfg_scale, rec.sampler || '',
    rec.created_at || '', rec.duration_ms || 0,
  ]);
}

function cfgText(value) {
  const n = Number(value);
  if (!Number.isFinite(n)) return '—';
  return String(Math.round(n * 100) / 100);
}

function recordById(id) {
  return historyRecords().find((rec) => rec.id === id) || null;
}

function lightboxRecord() {
  if (!lb) return null;
  return recordById(lb.currentId) || lb.rec || null;
}

/* ==========================================================================
   Mount / page shell
   ========================================================================== */
function mount(root, params = {}) {
  rootEl = root;
  destroyed = false;
  mountSeq += 1;
  searchSeq += 1;
  seenIds = new Set();
  view = {
    query: String(getState().historyText || ''),
    period: 'all',
    backend: 'all',
    thumb: clamp(Number(prefs.historyThumb) || 250, THUMB_MIN, THUMB_MAX),
  };
  debouncedSearch = debounce((value) => runSearch(value), 250);
  root.addEventListener('click', onRootClick);
  buildShell();
  unsubscribe = subscribe(onStoreChange);
  doRefresh({ silent: true });
  return { destroy, onNavigate };
}

function onNavigate() {
  // The page has no sub-views; navigation only refreshes freshness.
  doRefresh({ silent: true });
}

function buildShell() {
  const thumb = clamp(Number(view.thumb) || 250, THUMB_MIN, THUMB_MAX);
  view.thumb = thumb;
  rootEl.innerHTML = `
    <div class="page-root history-page">
      <div class="history-inner">
        <header class="page-head history-head">
          <div class="page-head-titles history-head-main">
            <div class="eyebrow">${esc(t('history.eyebrow'))}</div>
            <h1 class="page-title history-title">${esc(t('history.title'))}</h1>
            <p class="page-sub history-sub"><span data-el="sub" aria-live="polite"></span></p>
          </div>
          <div class="page-actions history-head-actions">
            <button class="btn btn-secondary history-refresh" type="button" data-act="refresh" aria-label="${esc(t('history.action.refresh'))}">
              <span class="history-refresh-icon">${icon('refresh-cw', 16)}</span>
              <span>${esc(t('history.action.refresh'))}</span>
            </button>
            <button class="btn btn-primary history-folder" type="button" data-act="folder" aria-label="${esc(t('history.action.openFolder'))}">
              ${icon('folder-open', 16)}<span>${esc(t('history.action.openFolder'))}</span>
            </button>
          </div>
        </header>

        <section class="history-toolbar" aria-label="${esc(t('history.filters.label'))}">
          <div class="history-toolbar-top">
            <div class="history-search" data-el="search">
              ${icon('search', 16)}
              <input class="input history-search-input" id="history-search-input" data-el="searchInput" type="search" autocomplete="off" spellcheck="false" placeholder="${esc(t('history.search.placeholder'))}" aria-label="${esc(t('history.search.label'))}">
              <span class="history-search-spinner" data-el="searchSpinner" role="status" aria-label="${esc(t('history.search.busy'))}" hidden>${ui.spinner(14)}</span>
              <button class="history-search-clear" type="button" data-el="searchClear" aria-label="${esc(t('history.search.clear'))}" data-tip="${esc(t('history.search.clear'))}" hidden>${icon('x', 14)}</button>
            </div>
            <div class="history-active" data-el="active" hidden></div>
            <div class="history-size">
              ${icon('gallery-thumbnails', 15)}
              <label class="history-size-label" for="history-thumb">${esc(t('history.size.label'))}</label>
              ${rangeHtml({ name: 'thumb', min: THUMB_MIN, max: THUMB_MAX, step: THUMB_STEP, value: thumb, attrs: 'id="history-thumb" data-el="thumb"' })}
              <output class="history-size-value" data-el="rangeValue" for="history-thumb">${esc(t('history.size.value', { n: thumb }))}</output>
            </div>
          </div>
          <div class="history-filters">
            <div class="history-filter-group">
              <span class="history-filter-label">${icon('calendar', 13)} ${esc(t('history.filters.period'))}</span>
              <div class="history-chips" data-el="periodChips"></div>
            </div>
            <div class="history-filter-group">
              <span class="history-filter-label">${icon('cpu', 13)} ${esc(t('history.filters.backend'))}</span>
              <div class="history-chips" data-el="backendChips"></div>
            </div>
          </div>
        </section>

        <section class="history-content">
          <div class="history-empty" data-el="empty" hidden></div>
          <div class="history-gallery" data-el="gallery" style="--thumb:${thumb}px" aria-label="${esc(t('history.title'))}"></div>
        </section>
      </div>
    </div>`;

  const page = rootEl.querySelector('.history-page');
  els = {
    page,
    sub: page.querySelector('[data-el="sub"]'),
    refreshBtn: page.querySelector('[data-act="refresh"]'),
    folderBtn: page.querySelector('[data-act="folder"]'),
    searchInput: page.querySelector('[data-el="searchInput"]'),
    searchClear: page.querySelector('[data-el="searchClear"]'),
    searchSpinner: page.querySelector('[data-el="searchSpinner"]'),
    active: page.querySelector('[data-el="active"]'),
    periodChips: page.querySelector('[data-el="periodChips"]'),
    backendChips: page.querySelector('[data-el="backendChips"]'),
    range: page.querySelector('[data-el="thumb"]'),
    rangeValue: page.querySelector('[data-el="rangeValue"]'),
    empty: page.querySelector('[data-el="empty"]'),
    gallery: page.querySelector('[data-el="gallery"]'),
  };
  lastPeriodHtml = '';
  lastBackendHtml = '';
  lastActiveHtml = '';
  lastGallerySig = '';
  els.searchInput.value = view.query;
  setRangeFill(els.range);
  updateSearchClear();
  setSearchBusy(searchBusy);
  setRefreshBusy(refreshBusy);
  bindChrome();
  updateFolderButton();
  renderChrome();
  renderBody();
}

function bindChrome() {
  const { searchInput, searchClear, range } = els;
  searchInput.addEventListener('input', () => {
    view.query = searchInput.value;
    updateSearchClear();
    renderActive();
    debouncedSearch(searchInput.value);
  });
  searchInput.addEventListener('keydown', (event) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      debouncedSearch.cancel();
      runSearch(searchInput.value);
    } else if (event.key === 'Escape' && searchInput.value) {
      event.preventDefault();
      event.stopPropagation();
      setQuery('', { immediate: true });
      searchInput.focus({ preventScroll: true });
    }
  });
  searchClear.addEventListener('click', () => {
    setQuery('', { immediate: true });
    searchInput.focus({ preventScroll: true });
  });
  range.addEventListener('input', () => {
    const next = clamp(Number(range.value) || 250, THUMB_MIN, THUMB_MAX);
    view.thumb = next;
    els.rangeValue.textContent = t('history.size.value', { n: next });
    setRangeFill(range);
    if (els.gallery) els.gallery.style.setProperty('--thumb', `${next}px`);
    savePrefs({ historyThumb: next });
  });
}

function setQuery(value, { immediate = false } = {}) {
  view.query = String(value || '');
  if (els.searchInput && els.searchInput.value !== view.query) els.searchInput.value = view.query;
  updateSearchClear();
  renderActive();
  debouncedSearch.cancel();
  if (immediate) runSearch(view.query);
  else debouncedSearch(view.query);
}

function updateSearchClear() {
  if (!els?.searchClear || !els?.searchInput) return;
  els.searchClear.hidden = !els.searchInput.value;
}

/* ==========================================================================
   Toolbar, filters and header
   ========================================================================== */
function runSearch(value) {
  const seq = ++searchSeq;
  setSearchBusy(true);
  actions.refreshHistory(value)
    .catch((err) => {
      if (!destroyed && seq === searchSeq) ui.toast.error(api.humanError(err));
    })
    .finally(() => {
      if (!destroyed && seq === searchSeq) setSearchBusy(false);
    });
}

function setSearchBusy(busy) {
  searchBusy = Boolean(busy);
  if (!els?.searchSpinner || !els?.searchInput) return;
  els.searchSpinner.hidden = !searchBusy;
  els.searchInput.setAttribute('aria-busy', searchBusy ? 'true' : 'false');
  if (els.gallery) els.gallery.setAttribute('aria-busy', searchBusy ? 'true' : 'false');
}

async function doRefresh({ silent = false, text } = {}) {
  const token = mountSeq;
  setRefreshBusy(refreshBusy + 1);
  try {
    if (text === undefined) await actions.refreshHistory();
    else await actions.refreshHistory(text);
  } catch (err) {
    if (!silent && !destroyed && token === mountSeq) ui.toast.error(api.humanError(err));
  } finally {
    setRefreshBusy(refreshBusy - 1);
  }
}

function setRefreshBusy(n) {
  refreshBusy = Math.max(0, Number(n) || 0);
  if (!els?.refreshBtn) return;
  const busy = refreshBusy > 0;
  els.refreshBtn.classList.toggle('is-busy', busy);
  els.refreshBtn.setAttribute('aria-busy', busy ? 'true' : 'false');
  els.refreshBtn.disabled = busy;
}

function updateFolderButton() {
  if (!els?.folderBtn) return;
  const has = Boolean(getState().imagesDir || getState().boot?.imagesDir);
  els.folderBtn.disabled = !has;
  els.folderBtn.setAttribute('aria-disabled', has ? 'false' : 'true');
}

function syncBackendFilter() {
  if (view.backend !== 'all' && !backendValues().includes(view.backend)) {
    view.backend = 'all';
  }
}

function renderChrome() {
  if (!els || destroyed) return;
  syncBackendFilter();
  renderHeader();
  renderFilters();
  renderActive();
}

function renderHeader() {
  if (!els?.sub) return;
  const total = historyRecords().length;
  const shown = filteredRecords().length;
  let text = countImages(shown);
  if (total > 0 && shown !== total) text += ` ${t('history.count.ofTotal', { total })}`;
  els.sub.textContent = text;
}

function chipHtml(kind, value, label, count, active) {
  return `
    <button class="chip history-chip${active ? ' active' : ''}${count ? '' : ' is-zero'}" type="button" data-filter-kind="${esc(kind)}" data-filter-value="${esc(value)}" aria-pressed="${active ? 'true' : 'false'}">
      <span>${esc(label)}</span>
      <span class="history-chip-count">${count}</span>
    </button>`;
}

function renderFilters() {
  if (!els?.periodChips || !els?.backendChips) return;
  const records = historyRecords();
  const backendScoped = records.filter((rec) => matchesBackend(rec, view.backend));
  const periodScoped = records.filter((rec) => matchesPeriod(rec, view.period));

  const periodLabels = {
    all: t('history.filters.all'),
    today: t('history.period.today'),
    '7d': t('history.period.7d'),
    '30d': t('history.period.30d'),
  };
  const periodHtml = PERIODS.map((period) => {
    const count = period === 'all'
      ? backendScoped.length
      : backendScoped.filter((rec) => matchesPeriod(rec, period)).length;
    return chipHtml('period', period, periodLabels[period], count, view.period === period);
  }).join('');

  const backendHtml = [
    chipHtml('backend', 'all', t('history.filters.all'), periodScoped.length, view.backend === 'all'),
    ...backendValues().map((value) => {
      const count = periodScoped.filter((rec) => String(rec.backend || '').trim() === value).length;
      return chipHtml('backend', value, backendLabel(value), count, view.backend === value);
    }),
  ].join('');

  if (periodHtml !== lastPeriodHtml) {
    els.periodChips.innerHTML = periodHtml;
    lastPeriodHtml = periodHtml;
  }
  if (backendHtml !== lastBackendHtml) {
    els.backendChips.innerHTML = backendHtml;
    lastBackendHtml = backendHtml;
  }
}

function renderActive() {
  if (!els?.active) return;
  const n = activeFilterCount();
  if (!n) {
    els.active.hidden = true;
    els.active.innerHTML = '';
    lastActiveHtml = '';
    return;
  }
  const html = `
    <span class="history-active-count">${icon('filter', 13)}<span>${esc(countFilters(n))}</span></span>
    <button class="chip history-clear" type="button" data-act="clear-filters">
      ${icon('x', 12)}<span>${esc(t('history.action.clearFilters'))}</span>
    </button>`;
  if (html !== lastActiveHtml) {
    els.active.innerHTML = html;
    lastActiveHtml = html;
  }
  els.active.hidden = false;
}

function clearFilters() {
  view.period = 'all';
  view.backend = 'all';
  view.query = '';
  if (els.searchInput) els.searchInput.value = '';
  debouncedSearch.cancel();
  updateSearchClear();
  renderChrome();
  renderBody();
  runSearch('');
  els.searchInput?.focus({ preventScroll: true });
}

/* ==========================================================================
   Empty states + gallery
   ========================================================================== */
function heroHtml() {
  return `
    <div class="history-hero">
      <div class="history-hero-art" aria-hidden="true">
        <span class="history-hero-frame history-hero-frame-a"></span>
        <span class="history-hero-frame history-hero-frame-b"></span>
        <span class="history-hero-frame history-hero-frame-c">
          <span class="history-hero-sun"></span>
          <span class="history-hero-ridge history-hero-ridge-a"></span>
          <span class="history-hero-ridge history-hero-ridge-b"></span>
        </span>
        <span class="history-hero-spark history-hero-spark-a">${icon('sparkles', 16)}</span>
        <span class="history-hero-spark history-hero-spark-b">${icon('sparkle', 12)}</span>
      </div>
      <div class="history-hero-copy">
        <div class="eyebrow">${esc(t('history.eyebrow'))}</div>
        <h2 class="history-hero-title">${esc(t('history.empty.title'))}</h2>
        <p class="history-hero-text">${esc(t('history.empty.text'))}</p>
        <button class="btn btn-primary btn-lg" type="button" data-act="studio">
          ${icon('sparkles', 17)}<span>${esc(t('history.empty.cta'))}</span>
        </button>
      </div>
    </div>`;
}

function noResultsHtml() {
  return ui.emptyState({
    icon: 'search',
    title: t('history.noResults.title'),
    text: t('history.noResults.text'),
    class: 'history-noresults',
    action: `<button class="btn btn-secondary" type="button" data-act="clear-filters">${icon('x', 15)}<span>${esc(t('history.action.clearFilters'))}</span></button>`,
  });
}

function renderBody() {
  if (!els || destroyed) return;
  const total = historyRecords().length;
  const filtered = filteredRecords();
  if (!filtered.length) {
    if (els.gallery) {
      els.gallery.hidden = true;
      els.gallery.replaceChildren();
    }
    lastGallerySig = '';
    els.empty.hidden = false;
    els.empty.innerHTML = (!total && !hasActiveFilters()) ? heroHtml() : noResultsHtml();
    return;
  }
  els.empty.hidden = true;
  els.empty.innerHTML = '';
  els.gallery.hidden = false;
  renderGallery(filtered);
}

function gallerySignature(filtered) {
  return filtered.map((rec) => `${rec.id}:${cardSig(rec)}`).join('|');
}

function renderGallery(filtered) {
  if (!els?.gallery) return;
  const sig = gallerySignature(filtered);
  if (sig === lastGallerySig) return;
  lastGallerySig = sig;

  const existing = new Map();
  for (const node of Array.from(els.gallery.children)) {
    if (node.dataset?.id) existing.set(node.dataset.id, node);
  }

  const frag = document.createDocumentFragment();
  const fresh = [];
  let freshIndex = 0;

  for (const rec of filtered) {
    const current = existing.get(rec.id);
    const sigForCard = cardSig(rec);
    if (current && current.dataset.sig === sigForCard) {
      existing.delete(rec.id);
      current.classList.add('no-enter');
      frag.appendChild(current);
      continue;
    }
    existing.delete(rec.id);
    const delay = seenIds.has(rec.id) ? -1 : Math.min(freshIndex, 14) * 32;
    if (delay >= 0) freshIndex += 1;
    const card = createCard(rec, delay);
    fresh.push(card);
    frag.appendChild(card);
  }

  els.gallery.replaceChildren(frag);
  for (const card of fresh) wireCardImage(card);
  for (const rec of filtered) seenIds.add(rec.id);
}

function createCard(rec, delay) {
  const width = Math.max(1, Number(rec.width) || 1);
  const height = Math.max(1, Number(rec.height) || 1);
  const src = rec.image_path ? imageUrl(rec.image_path, { thumb: 640 }) : '';
  const prompt = promptFor(rec);
  const alt = snippet(rec.prompt, 160) || t('history.card.noPrompt');
  const model = String(rec.model_name || '').trim() || backendLabel(rec.backend);
  const meta = model && model !== '—' ? `${width}×${height} · ${model}` : `${width}×${height}`;
  const openLabel = `${t('history.card.open')}${rec.prompt ? `: ${snippet(rec.prompt, 90)}` : ''}`;
  const enter = delay >= 0;
  const html = `
    <article class="history-card${enter ? ' is-entering' : ' no-enter'}" data-id="${esc(rec.id)}" data-sig="${esc(cardSig(rec))}"${enter ? ` style="--stagger:${delay}ms"` : ''}>
      <button class="history-card-open" type="button" data-card-action="open" aria-label="${esc(openLabel)}">
        <span class="history-card-media">
          <span class="history-card-skel skeleton" aria-hidden="true"></span>
          <img class="history-card-img" ${src ? `src="${esc(src)}"` : ''} width="${width}" height="${height}" loading="lazy" decoding="async" alt="${esc(alt)}">
          <span class="history-card-missing" aria-hidden="true">
            <span class="history-card-missing-icon">${icon('file-image', 22)}</span>
            <span class="history-card-missing-name">${esc(basename(rec.image_path) || '—')}</span>
            <span class="history-card-missing-label">${esc(t('history.card.missing'))}</span>
          </span>
          <span class="history-card-shade" aria-hidden="true"></span>
          <span class="history-card-caption">
            <span class="history-card-prompt">${esc(prompt)}</span>
            <span class="history-card-meta">${esc(meta)}</span>
          </span>
        </span>
      </button>
      <div class="history-card-actions">
        <button class="history-card-btn" type="button" data-card-action="apply" data-tip="${esc(t('history.card.apply'))}" aria-label="${esc(t('history.card.apply'))}">${icon('monitor', 15)}</button>
        <button class="history-card-btn" type="button" data-card-action="save" data-tip="${esc(t('history.card.save'))}" aria-label="${esc(t('history.card.save'))}">${icon('download', 15)}</button>
        <button class="history-card-btn" type="button" data-card-action="copy" data-tip="${esc(t('history.card.copyImage'))}" aria-label="${esc(t('history.card.copyImage'))}">${icon('copy', 15)}</button>
        <button class="history-card-btn" type="button" data-card-action="more" data-tip="${esc(t('history.card.more'))}" aria-label="${esc(t('history.card.more'))}">${icon('more-horizontal', 15)}</button>
      </div>
    </article>`;
  return ui.htmlToNode(html);
}

function wireCardImage(card) {
  const img = card?.querySelector('.history-card-img');
  if (!img) return;
  const markLoaded = () => {
    card.classList.add('is-loaded');
    card.classList.remove('is-missing');
  };
  const markMissing = () => {
    card.classList.remove('is-loaded');
    card.classList.add('is-missing');
  };
  img.addEventListener('load', markLoaded, { once: true });
  img.addEventListener('error', markMissing, { once: true });
  if (!img.getAttribute('src')) {
    markMissing();
    return;
  }
  if (img.complete) {
    if (img.naturalWidth > 0) markLoaded();
    else markMissing();
  }
}

/* ==========================================================================
   Card actions
   ========================================================================== */
function onRootClick(event) {
  const actBtn = event.target.closest('[data-act]');
  if (actBtn) {
    const act = actBtn.dataset.act;
    if (act === 'refresh') {
      debouncedSearch.cancel();
      doRefresh({ text: view.query });
    } else if (act === 'folder') ui.openFolderWithToast(getState().imagesDir || getState().boot?.imagesDir || '');
    else if (act === 'clear-filters') clearFilters();
    else if (act === 'studio') navigate('studio');
    return;
  }

  const chip = event.target.closest('[data-filter-kind]');
  if (chip) {
    const kind = chip.dataset.filterKind;
    const value = chip.dataset.filterValue;
    if (kind === 'period') view.period = value;
    else if (kind === 'backend') view.backend = value;
    renderChrome();
    renderBody();
    const next = Array.from(rootEl.querySelectorAll(`[data-filter-kind="${kind}"]`))
      .find((node) => node.dataset.filterValue === value);
    next?.focus({ preventScroll: true });
    return;
  }

  const actionBtn = event.target.closest('[data-card-action]');
  if (!actionBtn) return;
  event.stopPropagation();
  const card = actionBtn.closest('.history-card');
  const rec = card ? recordById(card.dataset.id) : null;
  if (!rec) return;
  const action = actionBtn.dataset.cardAction;
  if (action === 'open') openLightbox(rec.id);
  else if (action === 'apply') actions.applyWallpaper(rec.image_path);
  else if (action === 'save') ui.saveImageWithDialog(rec.image_path, ui.suggestedImageName(rec.image_path));
  else if (action === 'copy') ui.copyImageWithToast(rec.image_path);
  else if (action === 'more') openCardMenu(rec, actionBtn);
}

function openCardMenu(rec, anchor) {
  try { cardMenu?.close?.(); } catch { /* ignore */ }
  cardMenu = ui.showMenu([
    { label: t('history.menu.details'), icon: 'eye', onClick: () => openLightbox(rec.id) },
    {
      label: t('history.menu.copyPrompt'),
      icon: 'clipboard',
      disabled: !String(rec.prompt || '').trim(),
      onClick: () => ui.copyTextToClipboard(rec.prompt, t('history.toast.promptCopied')),
    },
    { label: t('history.menu.showInFolder'), icon: 'folder-open', onClick: () => ui.openFolderWithToast(rec.image_path, true) },
    { label: t('history.menu.useInStudio'), icon: 'wand-sparkles', onClick: () => useInStudio(rec) },
    'sep',
    { label: t('history.menu.delete'), icon: 'trash-2', danger: true, onClick: () => deleteRecord(rec) },
  ], { anchor, align: 'end' });
}

function useInStudio(rec) {
  persistSession('studioDraft', {
    prompt: rec.prompt || '',
    negative_prompt: rec.negative_prompt || '',
    model_id: rec.model_id || '',
    model_name: rec.model_name || '',
    width: rec.width,
    height: rec.height,
    steps: rec.steps,
    cfg_scale: rec.cfg_scale,
    seed: rec.seed,
    sampler: String(rec.sampler || '').trim(),
    backend: String(rec.backend || '').trim(),
  });
  closeLightbox();
  // Studio shows its own confirmation (including the default-model fallback notice).
  navigate('studio');
}

async function deleteRecord(rec) {
  if (!rec || deletingIds.has(rec.id)) return;
  const prompt = snippet(rec.prompt, 90);
  const ok = await ui.confirmDelete({
    title: t('history.delete.title'),
    message: prompt ? t('history.delete.withPrompt', { prompt }) : t('history.delete.noPrompt'),
  });
  if (!ok) return;

  deletingIds.add(rec.id);
  const deleteBtn = lb && lb.currentId === rec.id ? lb.els?.deleteBtn : null;
  if (deleteBtn) {
    deleteBtn.disabled = true;
    deleteBtn.setAttribute('aria-busy', 'true');
  }
  try {
    await api.request({ cmd: 'DELETE_HISTORY', id: rec.id, delete_file: true });
    ui.toast.success(t('history.toast.deleted'));
    setState({ history: historyRecords().filter((item) => item.id !== rec.id) });
    actions.refreshHistory().catch(() => {});
    actions.refreshLogs().catch(() => {});
  } catch (err) {
    ui.toast.error(t('history.toast.deleteFailed', { error: api.humanError(err) }));
  } finally {
    deletingIds.delete(rec.id);
    if (deleteBtn && lb?.handle?.isOpen) {
      deleteBtn.disabled = false;
      deleteBtn.setAttribute('aria-busy', 'false');
    }
  }
}

/* ==========================================================================
   Lightbox
   ========================================================================== */
function lightboxShellHtml() {
  return `
    <div class="history-lb">
      <div class="history-lb-stage">
        <div class="history-lb-skel skeleton" aria-hidden="true"></div>
        <img class="history-lb-img" alt="" decoding="async">
        <div class="history-lb-missing">
          <span class="history-lb-missing-icon">${icon('file-image', 30)}</span>
          <span class="history-lb-missing-name"></span>
          <span class="history-lb-missing-hint">${esc(t('history.lightbox.missingHint'))}</span>
        </div>
        <button class="history-lb-nav history-lb-prev" type="button" data-lb-nav="-1" aria-label="${esc(t('history.lightbox.prev'))}" data-tip="${esc(t('history.lightbox.prev'))}" data-tip-side="right">${icon('chevron-left', 22)}</button>
        <button class="history-lb-nav history-lb-next" type="button" data-lb-nav="1" aria-label="${esc(t('history.lightbox.next'))}" data-tip="${esc(t('history.lightbox.next'))}" data-tip-side="left">${icon('chevron-right', 22)}</button>
      </div>
      <aside class="history-lb-panel" aria-label="${esc(t('history.lightbox.panelLabel'))}">
        <div class="history-lb-scroll" data-el="lbPanel" tabindex="-1"></div>
        <div class="history-lb-actions">
          <button class="history-lb-btn primary" type="button" data-lb-action="apply">${icon('monitor', 16)}<span>${esc(t('history.action.apply'))}</span></button>
          <button class="history-lb-btn" type="button" data-lb-action="apply-lock">${icon('lock', 15)}<span>${esc(t('history.action.applyLock'))}</span></button>
          <div class="history-lb-btn-row">
            <button class="history-lb-btn" type="button" data-lb-action="save">${icon('download', 15)}<span>${esc(t('history.action.save'))}</span></button>
            <button class="history-lb-btn" type="button" data-lb-action="copy-image">${icon('copy', 15)}<span>${esc(t('history.action.copyImage'))}</span></button>
          </div>
          <button class="history-lb-btn soft" type="button" data-lb-action="studio">${icon('wand-sparkles', 15)}<span>${esc(t('history.action.studio'))}</span></button>
          <button class="history-lb-btn danger" type="button" data-lb-action="delete">${icon('trash-2', 15)}<span>${esc(t('history.action.delete'))}</span></button>
        </div>
      </aside>
    </div>`;
}

function openLightbox(id) {
  if (lb) {
    showLightboxRecord(id);
    return;
  }
  const session = {
    handle: null,
    currentId: null,
    lastIndex: 0,
    rec: null,
    recSig: '',
    imagePath: '',
    imgToken: 0,
    els: null,
    closed: false,
  };
  const handle = ui.showModal({
    title: '',
    subtitle: '',
    size: 'xl',
    className: 'history-lightbox history-lightbox-layer',
    dismissible: true,
    body: lightboxShellHtml(),
    onClose: () => {
      session.closed = true;
      if (lb === session) lb = null;
      document.removeEventListener('keydown', onLightboxKey);
    },
    onMount: (h) => {
      session.handle = h;
      session.els = {
        stage: h.body.querySelector('.history-lb-stage'),
        img: h.body.querySelector('.history-lb-img'),
        missing: h.body.querySelector('.history-lb-missing'),
        missingName: h.body.querySelector('.history-lb-missing-name'),
        prev: h.body.querySelector('.history-lb-prev'),
        next: h.body.querySelector('.history-lb-next'),
        panel: h.body.querySelector('[data-el="lbPanel"]'),
        deleteBtn: h.body.querySelector('[data-lb-action="delete"]'),
      };
      h.body.addEventListener('click', (event) => {
        const nav = event.target.closest('[data-lb-nav]');
        if (nav) {
          if (!nav.disabled) stepLightbox(Number(nav.dataset.lbNav) || 0);
          return;
        }
        const btn = event.target.closest('[data-lb-action]');
        if (btn) handleLightboxAction(btn.dataset.lbAction);
      });
    },
  });
  session.handle = handle;
  lb = session;
  document.addEventListener('keydown', onLightboxKey);
  showLightboxRecord(id);
}

function closeLightbox() {
  const session = lb;
  if (!session) return;
  lb = null;
  document.removeEventListener('keydown', onLightboxKey);
  if (session.handle?.isOpen) session.handle.close();
}

function lightboxSubtitle(rec) {
  const parts = [fmtDateTime(rec.created_at, getState().lang), `${Number(rec.width) || 0}×${Number(rec.height) || 0}`];
  const backend = backendLabel(rec.backend);
  if (backend !== '—') parts.push(backend);
  return parts.join(' · ');
}

function showLightboxRecord(id, listArg = null, opts = {}) {
  if (!lb || lb.closed || !lb.els) return;
  const list = listArg || filteredRecords();
  if (!list.length) {
    closeLightbox();
    return;
  }
  let index = list.findIndex((rec) => rec.id === id);
  if (index < 0) index = clamp(lb.lastIndex, 0, list.length - 1);
  const rec = list[index];
  if (!rec) return;

  lb.currentId = rec.id;
  lb.lastIndex = index;
  lb.rec = rec;
  lb.recSig = panelSig(rec);
  lb.handle.setTitle(t('history.lightbox.position', { index: index + 1, total: list.length }));
  lb.handle.setSubtitle(lightboxSubtitle(rec));
  const focusWasInPanel = lb.els.panel.contains(document.activeElement);
  lb.els.panel.innerHTML = lightboxPanelHtml(rec);
  lb.els.panel.scrollTop = 0;
  if (focusWasInPanel) lb.els.panel.focus({ preventScroll: true });
  updateLightboxNav(list, index);
  if (!opts.keepImage || lb.imagePath !== (rec.image_path || '')) loadLightboxImage(rec);
  preloadNeighbors(list, index);
}

function updateLightboxNav(list, index) {
  if (!lb?.els) return;
  const multiple = list.length > 1;
  lb.els.prev.hidden = !multiple;
  lb.els.next.hidden = !multiple;
  lb.els.prev.disabled = index <= 0;
  lb.els.next.disabled = index >= list.length - 1;
}

function loadLightboxImage(rec) {
  if (!lb?.els) return;
  const { stage, img, missingName } = lb.els;
  const token = ++lb.imgToken;
  lb.imagePath = rec.image_path || '';
  stage.classList.remove('is-loaded', 'is-missing');
  img.alt = snippet(rec.prompt, 160) || t('history.card.noPrompt');
  img.onload = () => {
    if (!lb || lb.imgToken !== token) return;
    stage.classList.add('is-loaded');
  };
  img.onerror = () => {
    if (!lb || lb.imgToken !== token) return;
    stage.classList.add('is-missing');
    if (missingName) missingName.textContent = basename(rec.image_path) || '—';
  };
  if (!rec.image_path) {
    img.removeAttribute('src');
    stage.classList.add('is-missing');
    if (missingName) missingName.textContent = '—';
    return;
  }
  img.src = imageUrl(rec.image_path);
  if (img.complete && img.naturalWidth > 0) stage.classList.add('is-loaded');
}

function preloadNeighbors(list, index) {
  for (const offset of [-1, 1]) {
    const rec = list[index + offset];
    if (rec?.image_path) {
      const preload = new Image();
      preload.src = imageUrl(rec.image_path);
    }
  }
}

function stepLightbox(delta) {
  if (!lb) return;
  const list = filteredRecords();
  const index = list.findIndex((rec) => rec.id === lb.currentId);
  if (index < 0) return;
  const next = index + delta;
  if (next < 0 || next >= list.length) return;
  showLightboxRecord(list[next].id, list);
}

function onLightboxKey(event) {
  if (!lb || !lb.handle?.isOpen) return;
  if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
  if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
  const target = event.target;
  if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)) return;
  const layers = Array.from(document.querySelectorAll('#modal-root .modal-layer:not(.closing)'));
  const top = layers[layers.length - 1];
  if (!top || !top.classList.contains('history-lightbox-layer')) return;
  event.preventDefault();
  stepLightbox(event.key === 'ArrowLeft' ? -1 : 1);
}

function lightboxPanelHtml(rec) {
  const lang = getState().lang;
  const prompt = String(rec.prompt || '').trim();
  const negative = String(rec.negative_prompt || '').trim();
  const model = String(rec.model_name || '').trim() || String(rec.model_id || '').trim() || '—';
  const size = `${Number(rec.width) || 0}×${Number(rec.height) || 0}`;
  const duration = Number(rec.duration_ms) > 0 ? fmtDurationLong(rec.duration_ms, lang) : '—';
  const created = parseTime(rec.created_at) !== null
    ? `${fmtDate(rec.created_at, lang)}, ${fmtTime(rec.created_at, lang)}`
    : '—';
  const rows = [
    [t('history.details.model'), model],
    [t('history.details.sampler'), String(rec.sampler || '').trim() || '—'],
    [t('history.details.steps'), rec.steps ? String(rec.steps) : '—'],
    [t('history.details.cfg'), cfgText(rec.cfg_scale)],
    [t('history.details.seed'), rec.seed !== undefined && rec.seed !== null ? String(rec.seed) : '—'],
    [t('history.details.duration'), duration],
    [t('history.details.created'), created],
    [t('history.details.device'), String(rec.device || '').trim() || '—'],
  ];
  const metaHtml = rows.map(([label, value]) => `
    <div class="history-lb-row">
      <dt>${esc(label)}</dt>
      <dd>${esc(value)}</dd>
    </div>`).join('');

  return `
    <div class="history-lb-section">
      <div class="history-lb-section-head">
        <span class="eyebrow">${esc(t('history.details.prompt'))}</span>
        ${prompt ? `<button class="history-lb-mini" type="button" data-lb-action="copy-prompt" aria-label="${esc(t('history.action.copyPrompt'))}" data-tip="${esc(t('history.action.copyPrompt'))}">${icon('copy', 13)}<span>${esc(t('history.action.copy'))}</span></button>` : ''}
      </div>
      <p class="history-lb-prompt">${prompt ? esc(prompt) : `<span class="history-lb-faint">${esc(t('history.details.noPrompt'))}</span>`}</p>
    </div>
    ${negative ? `
      <div class="history-lb-section">
        <div class="history-lb-section-head"><span class="eyebrow">${esc(t('history.details.negative'))}</span></div>
        <p class="history-lb-negative">${esc(negative)}</p>
      </div>` : ''}
    <div class="history-lb-badges">
      <span class="history-lb-badge accent">${icon('cpu', 12)}<span>${esc(backendLabel(rec.backend))}</span></span>
      <span class="history-lb-badge">${icon('ratio', 12)}<span>${esc(size)}</span></span>
    </div>
    <div class="history-lb-section">
      <div class="history-lb-section-head"><span class="eyebrow">${esc(t('history.details.title'))}</span></div>
      <dl class="history-lb-meta">${metaHtml}</dl>
    </div>
    <div class="history-lb-section">
      <div class="history-lb-section-head">
        <span class="eyebrow">${esc(t('history.details.file'))}</span>
        <button class="history-lb-mini" type="button" data-lb-action="folder" aria-label="${esc(t('history.action.showInFolder'))}" data-tip="${esc(t('history.action.showInFolder'))}">${icon('folder-open', 13)}<span>${esc(t('history.action.showInFolder'))}</span></button>
      </div>
      <button class="history-lb-path" type="button" data-lb-action="folder" title="${esc(rec.image_path || '')}">${esc(rec.image_path || '—')}</button>
    </div>`;
}

function handleLightboxAction(action) {
  const rec = lightboxRecord();
  if (!rec) return;
  if (action === 'apply') actions.applyWallpaper(rec.image_path);
  else if (action === 'apply-lock') actions.applyWallpaper(rec.image_path, 'lock');
  else if (action === 'save') ui.saveImageWithDialog(rec.image_path, ui.suggestedImageName(rec.image_path));
  else if (action === 'copy-image') ui.copyImageWithToast(rec.image_path);
  else if (action === 'copy-prompt') ui.copyTextToClipboard(rec.prompt, t('history.toast.promptCopied'));
  else if (action === 'folder') ui.openFolderWithToast(rec.image_path, true);
  else if (action === 'studio') useInStudio(rec);
  else if (action === 'delete') deleteRecord(rec);
}

function syncLightbox() {
  if (!lb || lb.closed) return;
  const list = filteredRecords();
  if (!list.length) {
    closeLightbox();
    return;
  }
  const index = list.findIndex((rec) => rec.id === lb.currentId);
  if (index < 0) {
    const target = list[Math.min(lb.lastIndex, list.length - 1)] || list[0];
    if (target) showLightboxRecord(target.id, list);
    else closeLightbox();
    return;
  }
  const rec = list[index];
  if (panelSig(rec) !== lb.recSig) {
    showLightboxRecord(rec.id, list, { keepImage: lb.rec?.image_path === rec.image_path });
    return;
  }
  lb.lastIndex = index;
  lb.handle.setTitle(t('history.lightbox.position', { index: index + 1, total: list.length }));
  lb.handle.setSubtitle(lightboxSubtitle(rec));
  updateLightboxNav(list, index);
}

/* ==========================================================================
   Store subscription / lifecycle
   ========================================================================== */
function onStoreChange(state, changed) {
  if (destroyed) return;

  if (changed.has('lang')) {
    const top = els?.page?.scrollTop || 0;
    closeLightbox();
    buildShell();
    const page = rootEl?.querySelector('.history-page');
    if (page) page.scrollTop = top;
    return;
  }

  if (changed.has('historyText')) {
    const text = String(state.historyText || '');
    if (els?.searchInput && els.searchInput.value !== text) {
      view.query = text;
      els.searchInput.value = text;
      updateSearchClear();
      renderActive();
    }
  }

  if (changed.has('history')) {
    renderChrome();
    renderBody();
    syncLightbox();
  }

  if (changed.has('boot')) updateFolderButton();
}

function destroy() {
  destroyed = true;
  mountSeq += 1;
  searchSeq += 1;
  try { unsubscribe?.(); } catch { /* ignore */ }
  unsubscribe = null;
  debouncedSearch?.cancel();
  debouncedSearch = null;
  try { cardMenu?.close?.(); } catch { /* ignore */ }
  cardMenu = null;
  document.removeEventListener('keydown', onLightboxKey);
  const session = lb;
  lb = null;
  if (session?.handle?.isOpen) session.handle.close();
  if (rootEl) rootEl.removeEventListener('click', onRootClick);
  rootEl = null;
  els = null;
  view = null;
}

export default {
  icon: 'images',
  titleKey: 'common.nav.history',
  mount,
};
