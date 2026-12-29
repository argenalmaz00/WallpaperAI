// First-run onboarding wizard (full-window while state.onboarding === true).
// Three real steps: welcome + language, model import / selection, defaults.

import { icon } from '../icons.js';
import { register, t } from '../i18n.js';
import { getState, subscribe } from '../store.js';
import * as api from '../api.js';
import * as actions from '../actions.js';
import { toast, spinner, qs, qsa } from '../ui.js';
import { createSelect, createSegmented, switchHtml, toggleSwitch } from '../components.js';
import { esc, basename, fmtBytes } from '../format.js';
import { navigate } from '../router.js';

/* ==========================================================================
   Strings
   ========================================================================== */
register('setup', {
  en: {
    brand: 'Wallpaper AI',
    tagline: 'Wallpapers that never existed before',
    artEyebrow: 'Local generation studio',
    feat1Title: '100% local',
    feat1Sub: 'Your own models, no cloud',
    feat2Title: 'Schedules',
    feat2Sub: 'New wallpapers at the right time',
    feat3Title: 'Made for your desktop',
    feat3Sub: 'Sharp fit to your screen',
    versionShort: 'v{version}',

    stepOf: 'Step {current} of {total}',
    progressAria: 'Setup progress',

    step1Eyebrow: 'Quick setup',
    welcomeTitle: 'Welcome to Wallpaper AI',
    welcomeLead: 'Wallpaper AI generates wallpapers right on your computer — with your own model and no cloud.',
    welcomeLead2: 'Three short steps and you’re ready to create.',
    langLabel: 'Interface language',
    langHint: 'You can change it later in Settings.',
    langRu: 'Русский',
    langEn: 'English',

    step2Eyebrow: 'Model',
    step2Title: 'Choose a model to get started',
    step2Lead: 'Wallpaper AI doesn’t bundle models. Add your own .gguf, .safetensors or .ckpt file — it stays on this PC.',
    importTitle: 'Add a model file',
    importHintCopy: 'The file will be copied to the model library.',
    importHintInPlace: 'The file will be used in place, without copying.',
    importFormats: 'GGUF · SafeTensors · CKPT',
    importButton: 'Choose model file…',
    importButtonAgain: 'Choose another file…',
    importingTitle: 'Importing and validating…',
    importingText: 'Validation runs through the inference engine, so this can take a while. Keep the app open.',
    pickTitle: 'Choose a model file',
    importErrorTitle: 'Import failed',
    importResultReadyTitle: '{name} is ready',
    importResultReadyText: 'Validated by the inference engine and selected as the default model.',
    importResultNotReadyTitle: '{name} was imported, but is not ready',
    importResultNotReadyText: 'The inference engine could not load this file: {message}',
    importUnknownTitle: '{name} was imported, but no model record appeared',
    importUnknownText: 'Check the Activity log for details, then try importing the file again.',
    toastImportedReady: '{name} is ready to use',
    toastImportedNotReady: '{name} was imported, but is not ready',
    modelsLabel: 'Ready models',
    modelDefaultBadge: 'Current default',
    modelsEmptyTitle: 'No ready models yet',
    modelsEmptyText: 'Import a model file above — once it passes validation, it will appear here.',
    skip: 'Skip for now',
    toastSkipped: 'You can run setup again from Settings',

    step3Eyebrow: 'Defaults',
    step3Title: 'You’re all set',
    step3Lead: 'These defaults can be changed any time in Settings.',
    optModelLabel: 'Default model',
    optModelHint: 'Used for new generations.',
    optBackendLabel: 'Compute',
    backendCpu: 'CPU only',
    backendCuda: 'CUDA',
    backendVulkan: 'Vulkan',
    backendHintAuto: 'Installed GPU engine first: CUDA, then Vulkan, then CPU.',
    backendHintCpu: 'Runs on the processor only.',
    backendHintCuda: 'NVIDIA GPU; falls back to Vulkan or CPU if CUDA is unavailable.',
    backendHintVulkan: 'GPU through Vulkan; requires the Vulkan engine.',
    devicesLabel: 'Detected devices',
    deviceMem: '{free} free of {total}',
    optFitLabel: 'Wallpaper fit',
    fitFill: 'Fill screen',
    fitFit: 'Fit',
    fitStretch: 'Stretch',
    fitCenter: 'Center',
    fitTile: 'Tile',
    fitSpan: 'Span across monitors',
    fitHintFill: 'Scales to cover the screen and crops the edges.',
    fitHintFit: 'Shows the whole image, adding borders if needed.',
    fitHintStretch: 'Stretches the image to the screen size.',
    fitHintCenter: 'Centers the image at its original size.',
    fitHintTile: 'Repeats the image across the desktop.',
    fitHintSpan: 'Stretches one image across all monitors.',
    optApplyLabel: 'Apply wallpaper after manual generation',
    optApplyHint: 'Each image you generate in Studio becomes your desktop background.',
    start: 'Start creating',
    saveErrorTitle: 'Could not save settings',
    noReadyError: 'Select a ready model to continue.',
    noSettings: 'Settings aren’t loaded yet. Wait a moment and try again.',
    toastDone: 'Welcome to Wallpaper AI',
    toastDoneDetail: 'Setup is complete — Studio is ready.',
  },
  ru: {
    brand: 'Wallpaper AI',
    tagline: 'Обои, которых ещё не было',
    artEyebrow: 'Локальная студия',
    feat1Title: '100% локально',
    feat1Sub: 'Свои модели, без облака',
    feat2Title: 'Расписания',
    feat2Sub: 'Новые обои в нужное время',
    feat3Title: 'Под ваш рабочий стол',
    feat3Sub: 'Точная подгонка под экран',
    versionShort: 'v{version}',

    stepOf: 'Шаг {current} из {total}',
    progressAria: 'Ход настройки',

    step1Eyebrow: 'Быстрая настройка',
    welcomeTitle: 'Добро пожаловать в Wallpaper AI',
    welcomeLead: 'Wallpaper AI создаёт обои прямо на вашем компьютере — с вашей моделью и без облака.',
    welcomeLead2: 'Три коротких шага — и всё готово.',
    langLabel: 'Язык интерфейса',
    langHint: 'Язык можно сменить позже в настройках.',
    langRu: 'Русский',
    langEn: 'English',

    step2Eyebrow: 'Модель',
    step2Title: 'Выберите модель для начала',
    step2Lead: 'Wallpaper AI не включает модели — добавьте свой файл .gguf, .safetensors или .ckpt. Он останется на этом компьютере.',
    importTitle: 'Добавить файл модели',
    importHintCopy: 'Файл будет скопирован в библиотеку моделей.',
    importHintInPlace: 'Файл будет использован на месте, без копирования.',
    importFormats: 'GGUF · SafeTensors · CKPT',
    importButton: 'Выбрать файл модели…',
    importButtonAgain: 'Выбрать другой файл…',
    importingTitle: 'Импортируем и проверяем…',
    importingText: 'Проверка идёт через inference engine, поэтому это может занять время. Не закрывайте приложение.',
    pickTitle: 'Выберите файл модели',
    importErrorTitle: 'Не удалось импортировать модель',
    importResultReadyTitle: 'Модель {name} готова к работе',
    importResultReadyText: 'Проверена через inference engine и выбрана моделью по умолчанию.',
    importResultNotReadyTitle: 'Модель {name} импортирована, но не готова',
    importResultNotReadyText: 'Inference engine не смог загрузить файл: {message}',
    importUnknownTitle: 'Файл {name} импортирован, но запись о модели не появилась',
    importUnknownText: 'Загляните в журнал на странице «Активность», затем попробуйте импортировать файл снова.',
    toastImportedReady: 'Модель {name} готова к работе',
    toastImportedNotReady: 'Модель {name} импортирована, но не готова',
    modelsLabel: 'Готовые модели',
    modelDefaultBadge: 'Текущая по умолчанию',
    modelsEmptyTitle: 'Пока нет готовых моделей',
    modelsEmptyText: 'Импортируйте файл модели выше — после проверки он появится здесь.',
    skip: 'Пропустить пока',
    toastSkipped: 'Первый запуск можно повторить в настройках',

    step3Eyebrow: 'Параметры',
    step3Title: 'Всё готово',
    step3Lead: 'Эти параметры можно изменить в настройках в любой момент.',
    optModelLabel: 'Модель по умолчанию',
    optModelHint: 'Используется для новых генераций.',
    optBackendLabel: 'Backend',
    backendCpu: 'Только CPU',
    backendCuda: 'CUDA',
    backendVulkan: 'Vulkan',
    backendHintAuto: 'Сначала установленный GPU backend: CUDA, затем Vulkan, затем CPU.',
    backendHintCpu: 'Только на процессоре.',
    backendHintCuda: 'Видеокарта NVIDIA; если CUDA недоступна — Vulkan или CPU.',
    backendHintVulkan: 'Видеокарта через Vulkan; нужен установленный Vulkan backend.',
    devicesLabel: 'Найденные устройства',
    deviceMem: 'свободно {free} из {total}',
    optFitLabel: 'Режим обоев',
    fitFill: 'Заполнить экран',
    fitFit: 'Вписать',
    fitStretch: 'Растянуть',
    fitCenter: 'По центру',
    fitTile: 'Замостить',
    fitSpan: 'На все экраны',
    fitHintFill: 'Масштабирует на весь экран с обрезкой краёв.',
    fitHintFit: 'Показывает изображение целиком, при необходимости с полями.',
    fitHintStretch: 'Растягивает изображение на весь экран.',
    fitHintCenter: 'Размещает изображение по центру в исходном размере.',
    fitHintTile: 'Повторяет изображение по всему рабочему столу.',
    fitHintSpan: 'Растягивает одно изображение на все мониторы.',
    optApplyLabel: 'Применять обои после ручной генерации',
    optApplyHint: 'Каждое изображение из студии сразу становится фоном рабочего стола.',
    start: 'Начать создавать',
    saveErrorTitle: 'Не удалось сохранить настройки',
    noReadyError: 'Выберите готовую модель, чтобы продолжить.',
    noSettings: 'Настройки ещё не загружены. Подождите секунду и попробуйте снова.',
    toastDone: 'Добро пожаловать в Wallpaper AI',
    toastDoneDetail: 'Настройка завершена — студия готова к работе.',
  },
});

/* ==========================================================================
   Static option definitions (values come from wallpaper-core Settings)
   ========================================================================== */
const TOTAL_STEPS = 3;
const BACKENDS = [
  { value: 'auto', icon: 'orbit', labelKey: 'common.auto', hintKey: 'setup.backendHintAuto' },
  { value: 'cpu', icon: 'cpu', labelKey: 'setup.backendCpu', hintKey: 'setup.backendHintCpu' },
  { value: 'cuda', icon: 'zap', labelKey: 'setup.backendCuda', hintKey: 'setup.backendHintCuda' },
  { value: 'vulkan', icon: 'layers', labelKey: 'setup.backendVulkan', hintKey: 'setup.backendHintVulkan' },
];
const FITS = [
  { value: 'fill', icon: 'expand', labelKey: 'setup.fitFill', hintKey: 'setup.fitHintFill' },
  { value: 'fit', icon: 'shrink', labelKey: 'setup.fitFit', hintKey: 'setup.fitHintFit' },
  { value: 'stretch', icon: 'arrow-left-right', labelKey: 'setup.fitStretch', hintKey: 'setup.fitHintStretch' },
  { value: 'center', icon: 'focus', labelKey: 'setup.fitCenter', hintKey: 'setup.fitHintCenter' },
  { value: 'tile', icon: 'grid-2x2', labelKey: 'setup.fitTile', hintKey: 'setup.fitHintTile' },
  { value: 'span', icon: 'monitor', labelKey: 'setup.fitSpan', hintKey: 'setup.fitHintSpan' },
];
const BACKEND_VALUES = BACKENDS.map((b) => b.value);
const FIT_VALUES = FITS.map((f) => f.value);

/* ==========================================================================
   Data helpers
   ========================================================================== */
function readyModels() {
  return (getState().models || []).filter((m) => m && m.status === 'ready');
}

function pickDefaultModelId(models, settings) {
  const preferred = settings?.default_model_id || '';
  if (preferred && models.some((m) => m.id === preferred)) return preferred;
  const flagged = models.find((m) => m.is_default);
  if (flagged) return flagged.id;
  return models[0]?.id || '';
}

function modelMeta(m) {
  const parts = [];
  if (m.size_bytes) parts.push(fmtBytes(m.size_bytes));
  if (m.family) parts.push(m.family);
  return parts.join(' · ');
}

function modelSignature(models, settings) {
  return `${settings?.default_model_id || ''}::${models.map((m) => [m.id, m.file_name, m.size_bytes, m.family, m.is_default ? 1 : 0].join('|')).join('~')}`;
}

/* ==========================================================================
   Page definition
   ========================================================================== */
export default {
  icon: 'sparkles',
  titleKey: 'common.nav.setup',

  mount(root) {
    // Leaving onboarding is handled by the router/app shell.
    if (!getState().onboarding) {
      root.innerHTML = '';
      return { destroy() {} };
    }

    let destroyed = false;
    let step = 1;
    let importing = false;
    let importingName = '';
    let importError = '';
    let importNotice = null; // { kind: 'ok' | 'warn', title, text }
    let saving = false;
    let saveError = '';
    let langBusy = false;
    let leaving = false;
    let draftTouched = false;
    let modelSig = '';
    let el = null;
    let langSeg = null;
    let disposables = [];

    const draft = makeDraft();

    function makeDraft() {
      const st = getState().settings || {};
      const ready = readyModels();
      return {
        modelId: pickDefaultModelId(ready, st),
        backend: BACKEND_VALUES.includes(st.backend) ? st.backend : 'auto',
        fit: FIT_VALUES.includes(st.wallpaper_fit) ? st.wallpaper_fit : 'fill',
        applyAfterManual: Boolean(st.apply_after_manual),
      };
    }

    function syncSelection() {
      const ready = readyModels();
      if (!ready.some((m) => m.id === draft.modelId)) {
        draft.modelId = pickDefaultModelId(ready, getState().settings);
      }
    }

    function disposeControls() {
      for (const d of disposables) {
        try { d?.destroy?.(); } catch { /* ignore */ }
      }
      disposables = [];
      langSeg = null;
    }

    /* ------------------------------ Shell ------------------------------ */
    function shellHtml() {
      const version = getState().boot?.version || '';
      const features = [
        { icon: 'wifi-off', title: t('setup.feat1Title'), sub: t('setup.feat1Sub') },
        { icon: 'calendar-clock', title: t('setup.feat2Title'), sub: t('setup.feat2Sub') },
        { icon: 'monitor', title: t('setup.feat3Title'), sub: t('setup.feat3Sub') },
      ];
      return `
        <div class="page-root setup-page">
          <div class="setup-card">
            <aside class="setup-art" aria-hidden="true">
              <div class="setup-art-bg">
                <span class="setup-blob setup-blob-a"></span>
                <span class="setup-blob setup-blob-b"></span>
                <span class="setup-blob setup-blob-c"></span>
              </div>
              <div class="setup-art-grid"></div>
              <div class="setup-art-noise"></div>
              <div class="setup-art-inner">
                <div class="setup-brand">
                  <span class="setup-brand-tile"><img class="brand-logo" src="assets/logo.png" alt=""></span>
                  <span class="setup-brand-name">${esc(t('setup.brand'))}</span>
                </div>
                <div class="setup-art-copy">
                  <div class="setup-art-eyebrow">${esc(t('setup.artEyebrow'))}</div>
                  <div class="setup-tagline">${esc(t('setup.tagline'))}</div>
                </div>
                <ul class="setup-feats">
                  ${features.map((f) => `
                    <li class="setup-feat">
                      <span class="setup-feat-icon">${icon(f.icon, 15)}</span>
                      <span class="setup-feat-text">
                        <span class="setup-feat-title">${esc(f.title)}</span>
                        <span class="setup-feat-sub">${esc(f.sub)}</span>
                      </span>
                    </li>`).join('')}
                </ul>
                <div class="setup-art-foot">
                  ${version ? `<span class="setup-version">${esc(t('setup.versionShort', { version }))}</span>` : '<span></span>'}
                  <span class="setup-art-mark"><i></i><i></i><i></i></span>
                </div>
              </div>
            </aside>
            <section class="setup-pane">
              <header class="setup-top">
                <div class="setup-top-row">
                  <div class="setup-top-brand" aria-hidden="true">
                    <span class="setup-brand-tile sm"><img class="brand-logo" src="assets/logo.png" alt=""></span>
                    <span class="setup-brand-name">${esc(t('setup.brand'))}</span>
                  </div>
                  <span class="setup-step-label" data-setup="step-label"></span>
                </div>
                <div class="setup-progress" role="progressbar" aria-valuemin="1" aria-valuemax="${TOTAL_STEPS}" data-setup="progress">
                  ${Array.from({ length: TOTAL_STEPS }, () => '<span class="setup-progress-seg"></span>').join('')}
                </div>
              </header>
              <div class="setup-stage" data-setup="stage" tabindex="-1"></div>
              <footer class="setup-foot" data-setup="foot"></footer>
            </section>
          </div>
        </div>`;
    }

    function renderShell() {
      disposeControls();
      root.innerHTML = shellHtml();
      el = {
        page: qs('.setup-page', root),
        stage: qs('[data-setup="stage"]', root),
        foot: qs('[data-setup="foot"]', root),
        stepLabel: qs('[data-setup="step-label"]', root),
        progress: qs('[data-setup="progress"]', root),
      };
      renderRight({ anim: 'none' });
    }

    /* ------------------------------ Steps ------------------------------ */
    function step1Html() {
      return `
        <div class="setup-step setup-step-welcome">
          <div class="eyebrow">${esc(t('setup.step1Eyebrow'))}</div>
          <h1 class="setup-h1" tabindex="-1">${esc(t('setup.welcomeTitle'))}</h1>
          <p class="setup-lead">${esc(t('setup.welcomeLead'))}</p>
          <p class="setup-lead setup-lead-soft">${esc(t('setup.welcomeLead2'))}</p>
          <div class="setup-lang">
            <div class="setup-lang-copy">
              <div class="field-label">${icon('languages', 15)}<span>${esc(t('setup.langLabel'))}</span></div>
              <div class="field-hint">${esc(t('setup.langHint'))}</div>
            </div>
            <div class="setup-lang-ctl" data-setup="lang"></div>
          </div>
        </div>`;
    }

    function importZoneHtml(copyToLibrary) {
      if (importing) {
        return `
          <div class="setup-importing" role="status" aria-live="polite">
            <div class="setup-importing-head">
              <span class="setup-importing-spin">${spinner(19)}</span>
              <div class="setup-importing-copy">
                <div class="setup-importing-title">${esc(t('setup.importingTitle'))}</div>
                ${importingName ? `<div class="setup-importing-file"><span class="truncate">${esc(importingName)}</span></div>` : ''}
              </div>
            </div>
            <div class="bar bar-indeterminate setup-import-bar"><i></i></div>
            <div class="setup-importing-text">${esc(t('setup.importingText'))}</div>
          </div>`;
      }
      const tried = Boolean(importError || importNotice);
      return `
        <div class="setup-drop">
          <span class="setup-drop-icon">${icon('upload', 20)}</span>
          <div class="setup-drop-copy">
            <div class="setup-drop-title">${esc(t('setup.importTitle'))}</div>
            <div class="setup-drop-hint">${esc(copyToLibrary ? t('setup.importHintCopy') : t('setup.importHintInPlace'))}</div>
            <div class="setup-drop-formats">${esc(t('setup.importFormats'))}</div>
          </div>
          <button type="button" class="btn btn-primary setup-drop-btn" data-setup-act="import" ${saving ? 'disabled' : ''}>
            ${icon('folder-open', 16)}<span>${esc(t(tried ? 'setup.importButtonAgain' : 'setup.importButton'))}</span>
          </button>
        </div>`;
    }

    function modelListHtml(ready, st) {
      const defaultId = st.default_model_id || '';
      return `
        <div class="setup-models" role="radiogroup" aria-label="${esc(t('setup.modelsLabel'))}">
          ${ready.map((m) => {
            const selected = m.id === draft.modelId;
            const isDefault = Boolean(m.is_default) || (defaultId && m.id === defaultId);
            const meta = modelMeta(m);
            return `
              <button type="button" class="setup-model${selected ? ' is-selected' : ''}" role="radio" aria-checked="${selected ? 'true' : 'false'}" data-setup-model="${esc(m.id)}" tabindex="${selected ? '0' : '-1'}">
                <span class="setup-radio" aria-hidden="true"></span>
                <span class="setup-model-main">
                  <span class="setup-model-name">${esc(m.file_name || basename(m.path) || m.id)}</span>
                  <span class="setup-model-meta">
                    ${meta ? `<span class="setup-model-facts">${esc(meta)}</span>` : ''}
                    ${isDefault ? `<span class="badge badge-iris">${esc(t('setup.modelDefaultBadge'))}</span>` : ''}
                  </span>
                </span>
                <span class="badge badge-ok setup-model-ready">${icon('badge-check', 12)}${esc(t('common.status.ready'))}</span>
              </button>`;
          }).join('')}
        </div>`;
    }

    function step2Html() {
      const ready = readyModels();
      const st = getState().settings || {};
      const copyToLibrary = st.copy_imports_to_library !== false;
      return `
        <div class="setup-step setup-step-model">
          <div class="eyebrow">${esc(t('setup.step2Eyebrow'))}</div>
          <h1 class="setup-h1" tabindex="-1">${esc(t('setup.step2Title'))}</h1>
          <p class="setup-lead">${esc(t('setup.step2Lead'))}</p>
          <div class="setup-import${importing ? ' is-busy' : ''}" data-setup="import">
            ${importZoneHtml(copyToLibrary)}
          </div>
          ${importError ? `
            <div class="callout callout-danger setup-callout" role="alert">
              ${icon('circle-alert', 16)}
              <div><b>${esc(t('setup.importErrorTitle'))}</b><div class="setup-callout-text">${esc(importError)}</div></div>
            </div>` : ''}
          ${importNotice ? `
            <div class="callout ${importNotice.kind === 'ok' ? 'callout-ok' : 'callout-warn'} setup-callout" role="status">
              ${icon(importNotice.kind === 'ok' ? 'badge-check' : 'triangle-alert', 16)}
              <div><b>${esc(importNotice.title)}</b>${importNotice.text ? `<div class="setup-callout-text">${esc(importNotice.text)}</div>` : ''}</div>
            </div>` : ''}
          ${saveError && !importError ? `
            <div class="callout callout-danger setup-callout" role="alert">
              ${icon('circle-alert', 16)}
              <div><b>${esc(t('setup.saveErrorTitle'))}</b><div class="setup-callout-text">${esc(saveError)}</div></div>
            </div>` : ''}
          <div class="setup-models-head">
            <span class="section-label">${esc(t('setup.modelsLabel'))}</span>
            ${ready.length ? `<span class="setup-models-count">${ready.length}</span>` : ''}
          </div>
          ${ready.length
            ? modelListHtml(ready, st)
            : `<div class="setup-models-empty">
                <span class="setup-models-empty-icon">${icon('package', 20)}</span>
                <div>
                  <div class="setup-models-empty-title">${esc(t('setup.modelsEmptyTitle'))}</div>
                  <div class="setup-models-empty-text">${esc(t('setup.modelsEmptyText'))}</div>
                </div>
              </div>`}
        </div>`;
    }

    function devicesHtml() {
      const devices = (getState().devices || []).filter((d) => d && d.available !== false);
      if (!devices.length) return '';
      const shown = devices.slice(0, 4);
      const extra = devices.length - shown.length;
      return `
        <div class="setup-devices">
          <span class="setup-devices-label">${esc(t('setup.devicesLabel'))}</span>
          <span class="setup-devices-list">
            ${shown.map((d) => {
              const name = d.description || d.name || d.id;
              const tip = [
                d.name,
                d.backend,
                d.total_bytes ? t('setup.deviceMem', { free: fmtBytes(d.free_bytes || 0), total: fmtBytes(d.total_bytes) }) : '',
              ].filter(Boolean).join(' · ');
              return `<span class="setup-device" data-tip="${esc(tip)}" data-tip-side="top">${icon(d.backend === 'cpu' ? 'cpu' : 'memory-stick', 12)}<span class="setup-device-name">${esc(name)}</span></span>`;
            }).join('')}
            ${extra > 0 ? `<span class="setup-device setup-device-more">+${extra}</span>` : ''}
          </span>
        </div>`;
    }

    function step3Html() {
      const ready = readyModels();
      return `
        <div class="setup-step setup-step-ready">
          <div class="eyebrow">${esc(t('setup.step3Eyebrow'))}</div>
          <h1 class="setup-h1" tabindex="-1">${esc(t('setup.step3Title'))}</h1>
          <p class="setup-lead">${esc(t('setup.step3Lead'))}</p>
          <div class="setup-summary">
            <div class="setup-row">
              <div class="setup-row-info">
                <span class="setup-row-icon">${icon('package', 17)}</span>
                <div class="setup-row-text">
                  <div class="setup-row-label">${esc(t('setup.optModelLabel'))}</div>
                  <div class="field-hint">${esc(t('setup.optModelHint'))}</div>
                </div>
              </div>
              <div class="setup-row-ctl" data-setup="ctl-model"></div>
            </div>
            <div class="setup-row">
              <div class="setup-row-info">
                <span class="setup-row-icon">${icon('cpu', 17)}</span>
                <div class="setup-row-text">
                  <div class="setup-row-label">${esc(t('setup.optBackendLabel'))}</div>
                  <div class="field-hint" data-setup="backend-hint"></div>
                  ${devicesHtml()}
                </div>
              </div>
              <div class="setup-row-ctl" data-setup="ctl-backend"></div>
            </div>
            <div class="setup-row">
              <div class="setup-row-info">
                <span class="setup-row-icon">${icon('crop', 17)}</span>
                <div class="setup-row-text">
                  <div class="setup-row-label">${esc(t('setup.optFitLabel'))}</div>
                  <div class="field-hint" data-setup="fit-hint"></div>
                </div>
              </div>
              <div class="setup-row-ctl" data-setup="ctl-fit"></div>
            </div>
            <div class="setup-row setup-row-switch">
              <div class="setup-row-info">
                <span class="setup-row-icon">${icon('wand-sparkles', 17)}</span>
                <div class="setup-row-text">
                  <div class="setup-row-label">${esc(t('setup.optApplyLabel'))}</div>
                  <div class="field-hint">${esc(t('setup.optApplyHint'))}</div>
                </div>
              </div>
              <div class="setup-row-ctl setup-row-ctl-switch">
                ${switchHtml('apply_after_manual', draft.applyAfterManual, t('setup.optApplyLabel'))}
              </div>
            </div>
          </div>
          ${saveError ? `
            <div class="callout callout-danger setup-callout" role="alert">
              ${icon('circle-alert', 16)}
              <div><b>${esc(t('setup.saveErrorTitle'))}</b><div class="setup-callout-text">${esc(saveError)}</div></div>
            </div>` : ''}
          ${!ready.length ? `
            <div class="callout callout-warn setup-callout" role="alert">
              ${icon('triangle-alert', 16)}
              <div>${esc(t('setup.noReadyError'))}</div>
            </div>` : ''}
        </div>`;
    }

    /* ------------------------------ Footers ------------------------------ */
    function foot1Html() {
      return `
        <span class="setup-foot-spacer"></span>
        <button type="button" class="btn btn-primary btn-lg setup-next" data-setup-act="next">
          <span>${esc(t('common.action.next'))}</span>${icon('arrow-right', 17)}
        </button>`;
    }

    function foot2Html() {
      const canNext = readyModels().length > 0 && !importing && !saving;
      return `
        <div class="setup-foot-left">
          <button type="button" class="btn btn-ghost" data-setup-act="back" ${importing || saving ? 'disabled' : ''}>
            ${icon('arrow-left', 15)}<span>${esc(t('common.action.back'))}</span>
          </button>
          <button type="button" class="btn btn-ghost setup-skip" data-setup-act="skip" ${importing || saving ? 'disabled' : ''}>
            ${esc(t('setup.skip'))}
          </button>
        </div>
        <button type="button" class="btn btn-primary btn-lg setup-next" data-setup-act="next" ${canNext ? '' : 'disabled'}>
          <span>${esc(t('common.action.next'))}</span>${icon('arrow-right', 17)}
        </button>`;
    }

    function foot3Html() {
      const canFinish = readyModels().length > 0 && !saving;
      return `
        <div class="setup-foot-left">
          <button type="button" class="btn btn-ghost" data-setup-act="back" ${saving ? 'disabled' : ''}>
            ${icon('arrow-left', 15)}<span>${esc(t('common.action.back'))}</span>
          </button>
        </div>
        <button type="button" class="btn btn-primary btn-lg setup-next" data-setup-act="finish" ${canFinish ? '' : 'disabled'}>
          ${saving
            ? `${spinner(17)}<span>${esc(t('common.action.saving'))}</span>`
            : `${icon('sparkles', 17)}<span>${esc(t('setup.start'))}</span>`}
        </button>`;
    }

    /* ------------------------------ Render ------------------------------ */
    function renderRight({ anim = 'none', focus = false } = {}) {
      if (!el?.stage) return;
      disposeControls();

      const stepLabel = t('setup.stepOf', { current: step, total: TOTAL_STEPS });
      if (el.stepLabel) el.stepLabel.textContent = stepLabel;
      if (el.progress) {
        el.progress.setAttribute('aria-label', t('setup.progressAria'));
        el.progress.setAttribute('aria-valuenow', String(step));
        el.progress.setAttribute('aria-valuetext', stepLabel);
        Array.from(el.progress.children).forEach((seg, i) => {
          seg.classList.toggle('is-done', i < step - 1);
          seg.classList.toggle('is-active', i === step - 1);
        });
      }

      const body = step === 1 ? step1Html() : step === 2 ? step2Html() : step3Html();
      const foot = step === 1 ? foot1Html() : step === 2 ? foot2Html() : foot3Html();
      const animCls = anim === 'fwd' ? ' setup-anim-fwd' : anim === 'back' ? ' setup-anim-back' : '';
      el.stage.innerHTML = `<div class="setup-stepwrap${animCls}">${body}</div>`;
      el.foot.innerHTML = foot;
      el.stage.scrollTop = 0;

      if (step === 1) mountLang();
      else if (step === 3) mountStep3();

      if (focus) {
        const heading = qs('.setup-h1', el.stage);
        try { heading?.focus({ preventScroll: true }); } catch { /* ignore */ }
      }
    }

    function mountLang() {
      const host = qs('[data-setup="lang"]', el.stage);
      if (!host) return;
      const current = getState().lang === 'ru' ? 'ru' : 'en';
      langSeg = createSegmented({
        options: [
          { value: 'ru', label: t('setup.langRu') },
          { value: 'en', label: t('setup.langEn') },
        ],
        value: current,
        className: 'setup-lang-seg',
        ariaLabel: t('setup.langLabel'),
        onChange: (value) => { changeLanguage(value); },
      });
      host.appendChild(langSeg.el);
    }

    function mountStep3() {
      const ready = readyModels();
      const backendHint = qs('[data-setup="backend-hint"]', el.stage);
      const fitHint = qs('[data-setup="fit-hint"]', el.stage);

      const modelSel = createSelect({
        options: ready.map((m) => ({
          value: m.id,
          label: m.file_name || basename(m.path) || m.id,
          hint: modelMeta(m),
          icon: 'package',
        })),
        value: ready.some((m) => m.id === draft.modelId) ? draft.modelId : (ready[0]?.id ?? null),
        onChange: (value) => { draft.modelId = value; draftTouched = true; },
        ariaLabel: t('setup.optModelLabel'),
        menuMinWidth: 280,
        className: 'setup-select',
      });
      qs('[data-setup="ctl-model"]', el.stage)?.appendChild(modelSel.el);
      disposables.push(modelSel);

      const backendOptions = BACKENDS.map((b) => ({
        value: b.value,
        label: t(b.labelKey),
        hint: t(b.hintKey),
        icon: b.icon,
      }));
      const syncBackendHint = (value) => {
        const opt = BACKENDS.find((b) => b.value === value) || BACKENDS[0];
        if (backendHint) backendHint.textContent = t(opt.hintKey);
      };
      const backendSel = createSelect({
        options: backendOptions,
        value: draft.backend,
        onChange: (value) => { draft.backend = value; draftTouched = true; syncBackendHint(value); },
        ariaLabel: t('setup.optBackendLabel'),
        menuMinWidth: 280,
        className: 'setup-select',
      });
      qs('[data-setup="ctl-backend"]', el.stage)?.appendChild(backendSel.el);
      disposables.push(backendSel);
      syncBackendHint(draft.backend);

      const fitOptions = FITS.map((f) => ({
        value: f.value,
        label: t(f.labelKey),
        hint: t(f.hintKey),
        icon: f.icon,
      }));
      const syncFitHint = (value) => {
        const opt = FITS.find((f) => f.value === value) || FITS[0];
        if (fitHint) fitHint.textContent = t(opt.hintKey);
      };
      const fitSel = createSelect({
        options: fitOptions,
        value: draft.fit,
        onChange: (value) => { draft.fit = value; draftTouched = true; syncFitHint(value); },
        ariaLabel: t('setup.optFitLabel'),
        menuMinWidth: 260,
        className: 'setup-select',
      });
      qs('[data-setup="ctl-fit"]', el.stage)?.appendChild(fitSel.el);
      disposables.push(fitSel);
      syncFitHint(draft.fit);
    }

    /* ------------------------------ Navigation ------------------------------ */
    function goStep(next) {
      if (importing || saving) return;
      const target = Math.max(1, Math.min(TOTAL_STEPS, next));
      if (target === step) return;
      if (target === 3) {
        syncSelection();
        if (!readyModels().some((m) => m.id === draft.modelId)) {
          renderRight({ anim: 'none' });
          return;
        }
      }
      saveError = '';
      const dir = target > step ? 'fwd' : 'back';
      step = target;
      renderRight({ anim: dir, focus: true });
    }

    function chooseModel(id) {
      if (importing) return;
      const ready = readyModels();
      if (!ready.some((m) => m.id === id)) return;
      draft.modelId = id;
      draftTouched = true;
      qsa('[data-setup-model]', el.stage).forEach((btn) => {
        const on = btn.dataset.setupModel === id;
        btn.classList.toggle('is-selected', on);
        btn.setAttribute('aria-checked', on ? 'true' : 'false');
        btn.tabIndex = on ? 0 : -1;
      });
    }

    async function changeLanguage(value) {
      if (langBusy || destroyed) return;
      const nextLang = value === 'ru' ? 'ru' : 'en';
      const s = getState();
      if ((s.lang === 'ru' ? 'ru' : 'en') === nextLang) return;
      if (!s.settings) {
        langSeg?.setValue(s.lang === 'ru' ? 'ru' : 'en');
        toast.error(t('setup.noSettings'));
        return;
      }
      langBusy = true;
      const previous = s.lang === 'ru' ? 'ru' : 'en';
      try {
        // Applies language live; app.js re-mounts the page in the new language.
        await actions.updateSettings({ ...s.settings, language: nextLang }, { notify: false });
      } catch (err) {
        langBusy = false;
        if (destroyed) return;
        const now = getState().lang === 'ru' ? 'ru' : 'en';
        langSeg?.setValue(now || previous);
        toast.error(api.humanError(err));
      }
    }

    /* ------------------------------ Import ------------------------------ */
    async function startImport() {
      if (importing || saving || destroyed) return;
      let picked;
      try {
        picked = await api.pickFile('model', false, t('setup.pickTitle'));
      } catch (err) {
        if (destroyed) return;
        importError = api.humanError(err);
        importNotice = null;
        renderRight({ anim: 'none' });
        toast.error(importError);
        return;
      }
      if (destroyed) return;
      const path = Array.isArray(picked) ? picked[0] : '';
      if (!path) return; // cancelled

      const st = getState().settings || {};
      const copyToLibrary = st.copy_imports_to_library !== false;
      const prevModels = getState().models || [];
      const prevIds = new Set(prevModels.map((m) => m.id));
      const prevById = new Map(prevModels.map((m) => [m.id, m]));

      importing = true;
      importingName = basename(path);
      importError = '';
      importNotice = null;
      saveError = '';
      renderRight({ anim: 'none' });

      let rec = null;
      let failure = null;
      try {
        const res = await api.request(
          { cmd: 'IMPORT_MODEL', path, copy_to_library: copyToLibrary },
          900000,
        );
        let models = null;
        try {
          models = await actions.refreshModels();
        } catch {
          models = res?.models || getState().models || [];
        }
        if (!Array.isArray(models)) models = res?.models || getState().models || [];

        rec = models.find((m) => !prevIds.has(m.id)) || null;
        if (!rec) {
          const wantedName = importingName.toLowerCase();
          const wantedPath = String(path).toLowerCase();
          const candidates = models.filter((m) => (
            String(m.path || '').toLowerCase() === wantedPath
            || String(m.file_name || '').toLowerCase() === wantedName
          ));
          rec = candidates.find((m) => {
            const before = prevById.get(m.id);
            return !before || before.status !== m.status;
          }) || candidates.find((m) => m.status === 'ready') || candidates[0] || null;
        }
      } catch (err) {
        failure = api.humanError(err);
      }

      if (destroyed) return;

      const name = rec?.file_name || importingName;
      if (failure) {
        importError = failure;
        importNotice = null;
        toast.error(failure);
      } else if (rec && rec.status === 'ready') {
        draft.modelId = rec.id;
        draftTouched = true;
        importNotice = {
          kind: 'ok',
          title: t('setup.importResultReadyTitle', { name }),
          text: t('setup.importResultReadyText'),
        };
        toast.success(t('setup.toastImportedReady', { name }));
      } else if (rec) {
        const message = rec.message || rec.status || t('common.status.unavailable');
        importNotice = {
          kind: 'warn',
          title: t('setup.importResultNotReadyTitle', { name }),
          text: t('setup.importResultNotReadyText', { message }),
        };
        toast.warning(t('setup.toastImportedNotReady', { name }), { detail: message });
      } else {
        importNotice = {
          kind: 'warn',
          title: t('setup.importUnknownTitle', { name }),
          text: t('setup.importUnknownText'),
        };
        toast.warning(t('setup.toastImportedNotReady', { name }));
      }

      importing = false;
      importingName = '';
      syncSelection();
      modelSig = modelSignature(getState().models || [], getState().settings);
      renderRight({ anim: 'none' });
    }

    /* ------------------------------ Finish / skip ------------------------------ */
    async function finish({ skip = false } = {}) {
      if (saving || importing || leaving) return;
      const s = getState();
      if (!s.settings) {
        saveError = t('setup.noSettings');
        toast.error(saveError);
        if (step === 3) renderRight({ anim: 'none' });
        else goStep(3);
        return;
      }
      saving = true;
      saveError = '';
      leaving = true;
      renderRight({ anim: 'none' });

      try {
        if (skip) {
          await actions.finishFirstRun();
          toast.info(t('setup.toastSkipped'));
          navigate('studio');
          return;
        }
        syncSelection();
        const ready = readyModels();
        const chosen = ready.find((m) => m.id === draft.modelId) || ready[0];
        if (!chosen) {
          leaving = false;
          saving = false;
          saveError = t('setup.noReadyError');
          renderRight({ anim: 'none' });
          return;
        }
        const next = {
          ...s.settings,
          default_model_id: chosen.id,
          backend: draft.backend,
          wallpaper_fit: draft.fit,
          apply_after_manual: draft.applyAfterManual,
          first_run_done: true,
        };
        await actions.updateSettings(next, { notify: false });
        await actions.finishFirstRun();
        toast.success(t('setup.toastDone'), { detail: t('setup.toastDoneDetail') });
        navigate('studio');
      } catch (err) {
        leaving = false;
        saving = false;
        if (destroyed) return;
        saveError = api.humanError(err);
        toast.error(saveError);
        renderRight({ anim: 'none' });
      }
    }

    /* ------------------------------ Events ------------------------------ */
    function onClick(event) {
      if (destroyed) return;
      const actBtn = event.target.closest?.('[data-setup-act]');
      if (actBtn && root.contains(actBtn)) {
        const act = actBtn.dataset.setupAct;
        if (act === 'next') {
          if (step === 1) goStep(2);
          else if (step === 2) goStep(3);
        } else if (act === 'back') {
          if (step > 1) goStep(step - 1);
        } else if (act === 'import') {
          startImport();
        } else if (act === 'skip') {
          finish({ skip: true });
        } else if (act === 'finish') {
          finish();
        }
        return;
      }
      const sw = event.target.closest?.('[data-switch="apply_after_manual"]');
      if (sw && root.contains(sw)) {
        draft.applyAfterManual = toggleSwitch(sw);
        draftTouched = true;
        return;
      }
      const modelBtn = event.target.closest?.('[data-setup-model]');
      if (modelBtn && root.contains(modelBtn)) {
        chooseModel(modelBtn.dataset.setupModel);
      }
    }

    function onKeyDown(event) {
      if (destroyed) return;
      const card = event.target.closest?.('[data-setup-model]');
      if (!card || !root.contains(card)) return;
      const key = event.key;
      if (!['ArrowDown', 'ArrowRight', 'ArrowUp', 'ArrowLeft', 'Home', 'End'].includes(key)) return;
      const cards = qsa('[data-setup-model]', el.stage);
      const idx = cards.indexOf(card);
      if (idx < 0 || !cards.length) return;
      event.preventDefault();
      let next = idx;
      if (key === 'ArrowDown' || key === 'ArrowRight') next = (idx + 1) % cards.length;
      else if (key === 'ArrowUp' || key === 'ArrowLeft') next = (idx - 1 + cards.length) % cards.length;
      else if (key === 'Home') next = 0;
      else if (key === 'End') next = cards.length - 1;
      const target = cards[next];
      if (!target) return;
      chooseModel(target.dataset.setupModel);
      try { target.focus({ preventScroll: true }); } catch { /* ignore */ }
    }

    root.addEventListener('click', onClick);
    root.addEventListener('keydown', onKeyDown);

    /* ------------------------------ Store sync ------------------------------ */
    const unsub = subscribe((s, changed) => {
      if (destroyed) return;
      if (changed.has('lang')) {
        const top = el?.page ? el.page.scrollTop : 0;
        renderShell();
        if (el?.page) el.page.scrollTop = top;
        return;
      }
      if (changed.has('onboarding') && !s.onboarding) {
        if (!leaving) navigate('studio');
        return;
      }
      // While finishing / skipping, the shell handles the transition.
      if (leaving) return;
      if (step === 2 && !importing && (changed.has('models') || changed.has('settings'))) {
        const sig = modelSignature(s.models || [], s.settings);
        if (sig !== modelSig) {
          modelSig = sig;
          syncSelection();
          renderRight({ anim: 'none' });
        }
      } else if (step === 3 && changed.has('settings') && !draftTouched && !saving && s.settings) {
        // Settings arrived late (rare): refresh the draft defaults.
        const fresh = makeDraft();
        const changedDraft = fresh.backend !== draft.backend || fresh.fit !== draft.fit || fresh.applyAfterManual !== draft.applyAfterManual;
        Object.assign(draft, { backend: fresh.backend, fit: fresh.fit, applyAfterManual: fresh.applyAfterManual });
        if (changedDraft) renderRight({ anim: 'none' });
      }
    });

    modelSig = modelSignature(getState().models || [], getState().settings);
    renderShell();

    return {
      destroy() {
        if (destroyed) return;
        destroyed = true;
        disposeControls();
        unsub();
        root.removeEventListener('click', onClick);
        root.removeEventListener('keydown', onKeyDown);
      },
    };
  },
};
