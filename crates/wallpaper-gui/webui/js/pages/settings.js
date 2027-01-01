// Settings page: eleven categories, calm grouped forms, live theme preview,
// model / LoRA libraries and a sticky unsaved-changes bar.

import { register, t } from '../i18n.js';
import { getState, subscribe, persistSession, readSession } from '../store.js';
import * as api from '../api.js';
import * as actions from '../actions.js';
import * as ui from '../ui.js';
import { createSelect, switchHtml, toggleSwitch } from '../components.js';
import { esc, fmtBytes, fmtDateTime, parseNum, parseIntStrict, basename, effectiveSeason } from '../format.js';
import { icon, brandTile } from '../icons.js';
import { navigate } from '../router.js';

/* ==========================================================================
   Strings (en + ru)
   ========================================================================== */
register('settings', {
  en: {
    title: 'Settings',
    subtitle: 'Tune Wallpaper AI to fit your machine and the way you work.',
    navAria: 'Settings sections',
    searchPlaceholder: 'Search…',
    noOptions: 'Nothing found',
    catGeneral: 'General',
    catAppearance: 'Appearance',
    catModels: 'Models',
    catLoras: 'LoRA adapters',
    catGeneration: 'Generation',
    catWallpaper: 'Wallpaper',
    catPerformance: 'Performance',
    catBackground: 'Background',
    catStorage: 'Storage',
    catAdvanced: 'Advanced',
    catAbout: 'About',
    subGeneral: 'Language, notifications and the setup wizard.',
    subAppearance: 'Theme and visual style.',
    subModels: 'Default model and the local model library.',
    subLoras: 'Manage LoRA adapters and attach them to generations.',
    subGeneration: 'Default prompt, sampling, compute engine and image size.',
    subWallpaper: 'How images are applied, fitted and rotated on your desktop.',
    subPerformance: 'CPU usage, priority and quiet mode limits.',
    subBackground: 'Idle and lock triggers, power rules and background preemption.',
    subStorage: 'Folders, history size and import behaviour.',
    subAdvanced: 'VAE weights, seasons and automation.',
    subAbout: 'Version, logs and data folders.',
    unsaved: 'Unsaved changes',
    unsavedSub: 'Not applied yet',

    // General
    generalPrefs: 'Preferences',
    langLabel: 'Interface language',
    langHint: 'Applied right after saving.',
    langAuto: 'System language',
    langAutoHint: 'Follow the Windows display language',
    notifications: 'Desktop notifications',
    notificationsHint: 'Show a notification when a wallpaper is generated or a scheduled run finishes.',
    closeToTray: 'Close to system tray',
    closeToTrayHint: 'Closing the window keeps Wallpaper AI running in the background. Turn off to quit the app instead.',
    generalSetup: 'Setup wizard',
    setupRowLabel: 'Run setup again',
    setupRowHint: 'Repeats the wizard: model choice, device check and defaults. Saved settings stay as they are until you change them.',
    setupBtn: 'Run setup again',
    setupFailed: 'Could not restart setup',

    // Appearance
    groupTheme: 'Theme',
    groupThemeSub: 'Choose how Wallpaper AI looks. The preview applies instantly.',
    themeAria: 'Color theme',
    system: 'System',
    systemDesc: 'Follows the Windows theme',
    light: 'Light',
    lightDesc: 'Warm paper and soft ink',
    dark: 'Dark',
    darkDesc: 'Deep ink, easy on the eyes',
    sepia: 'Sepia',
    sepiaDesc: 'Warm parchment and espresso ink',
    rose: 'Rose',
    roseDesc: 'Blush paper and berry accents',
    slate: 'Slate',
    slateDesc: 'Crisp cool neutrals and clean blue',
    forest: 'Forest',
    forestDesc: 'Deep pine with mint light',
    ocean: 'Ocean',
    oceanDesc: 'Midnight blue and clear cyan',
    aurora: 'Aurora',
    auroraDesc: 'Polar night with violet-green glow',
    previewNote: 'Theme changes preview instantly. Leave the page without saving and the saved theme is restored.',

    // Models
    groupDefault: 'Default model',
    groupDefaultSub: 'Used for Studio generations and schedules that do not pick their own model.',
    defaultLabel: 'Default model',
    defaultHint: 'Automatic uses the first ready model in the library.',
    defaultTip: 'Studio and schedules use this model unless a schedule overrides it.',
    autoOption: 'Automatic',
    autoOptionHint: 'Pick the first ready model',
    groupReady: 'Ready models',
    groupOther: 'Other',
    unknownModel: 'Saved model (not in library)',
    noReadyHint: 'No ready models yet. Import a model below to get started.',
    groupLibrary: 'Model library',
    groupLibrarySub: 'Models available for generation, with their validation state.',
    import: 'Import model',
    importing: 'Importing…',
    importBusy: 'Importing and validating… this can take a while',
    importBusyHint: 'Large models take several minutes to copy and inspect. Keep the app open.',
    pickTitle: 'Choose an image model',
    openFolder: 'Open folder',
    copyImports: 'Copy imports into the library',
    copyImportsHint: 'On: imported files are copied into the library folder. Off: the original file is registered in place.',
    emptyTitle: 'No models yet',
    emptyText: 'Import a GGUF, SafeTensors or checkpoint model to start generating wallpapers.',
    validate: 'Validate',
    validating: 'Validating…',
    makeDefault: 'Make default',
    defaultBadge: 'Default',
    removeTitle: 'Remove model?',
    removeConfirm: '“{name}” will be removed from the library. If the file is inside the models folder, it is deleted from disk; files linked from other folders stay where they are.',
    removed: 'Model removed',
    removeFailed: 'Could not remove the model',
    removeIrreversible: 'This cannot be undone.',
    removeDeleteLoras: 'Also delete LoRAs bound to this model ({count})',
    removeDeleteLorasHint: 'If unchecked, LoRAs and their files stay in the library.',
    removeDeleteLorasList: 'These LoRAs will be deleted ({count}):',
    removedWithLoras: 'Also deleted LoRA adapters: {count}',
    probeOk: '“{name}” is ready to use',
    probeFailed: '“{name}” could not be validated',
    probeError: 'Validation failed',
    importedReady: '“{name}” imported and ready',
    importedStatus: '“{name}” imported — {status}',
    importedGeneric: 'Model imported',
    importFailed: 'Model import failed',
    inheritLoras: 'Inherit LoRA',
    modelLorasTitle: 'Inherit LoRA for model',
    modelLorasSub: 'LoRA adapters selected here are inherited by this model and automatically offered and enabled in Studio whenever this model is chosen.',
    modelLorasHint: 'Choose up to {max} adapters. Weight ranges from −4 to 4; leave it empty for 1.0.',
    modelLorasListAria: 'LoRA adapters available for this model',
    modelLorasEmptyTitle: 'No LoRA adapters in the library yet',
    modelLorasEmptyText: 'Import a LoRA file first — then you can inherit it for this model.',
    modelLorasGoLoras: 'Go to LoRA adapters',
    modelLorasWeight: 'Weight',
    modelLorasNotInLibrary: 'Not in the library — kept from saved bindings',
    modelLorasMaxReached: 'A model can inherit at most {max} LoRA adapters',
    modelLorasWeightInvalid: '“{name}”: weight must be a number between −4 and 4, or empty for 1.0.',
    modelLorasBrokenHint: 'Unavailable — cannot be selected',
    modelLorasSaving: 'Saving…',
    modelLorasSaved: 'LoRA adapters for “{name}” saved',
    modelLorasSaveFailed: 'Could not save the LoRA adapters',
    modelLorasSummary: 'LoRA',
    modelLorasSummaryAria: 'LoRA adapters inherited by this model: {list}',

    // LoRA adapters
    loraDefaultTitle: 'Default LoRA adapters',
    loraDefaultSub: 'Attach up to 16 adapters to every generation. Weight ranges from −4 to 4; leave it empty for 1.0.',
    loraDefaultEmpty: 'No adapters yet. Import a LoRA file below to attach it to generations.',
    loraCounter: '{count} of {max}',
    loraWeight: 'Weight',
    loraWeightAria: 'Weight for {name}',
    loraAttachAria: 'Use {name} in generations',
    loraUnknownItem: 'Adapter {id}',
    loraNotInLibrary: 'Not in the library — kept from saved settings',
    loraMaxReached: 'At most {max} LoRA adapters can be attached',
    loraGroupLibrary: 'LoRA library',
    loraGroupLibrarySub: 'Adapters available to attach. LoRA files are not validated automatically.',
    loraImport: 'Import LoRA',
    loraImporting: 'Importing…',
    loraImportBusy: 'Importing LoRA adapter…',
    loraImportBusyHint: 'Large adapter files can take a moment to copy.',
    loraPickTitle: 'Choose a LoRA adapter',
    loraOpenFolder: 'Open folder',
    loraEmptyTitle: 'No LoRA adapters yet',
    loraEmptyText: 'Import a LoRA file to fine-tune the style of your generations.',
    loraRemoveTitle: 'Remove LoRA adapter?',
    loraRemoveConfirm: '“{name}” will be removed from the library and detached from your default adapters. If the file is inside the LoRA folder, it is deleted from disk; files linked from other folders stay where they are.',
    loraRemoved: 'LoRA adapter removed',
    loraRemoveFailed: 'Could not remove the LoRA adapter',
    loraImportedReady: '“{name}” imported',
    loraImportedStatus: '“{name}” imported — {status}',
    loraImportFailed: 'LoRA import failed',
  },
  ru: {
    title: 'Настройки',
    subtitle: 'Настройте Wallpaper AI под свой компьютер и привычки.',
    navAria: 'Разделы настроек',
    searchPlaceholder: 'Поиск…',
    noOptions: 'Ничего не найдено',
    catGeneral: 'Основные',
    catAppearance: 'Оформление',
    catModels: 'Модели',
    catLoras: 'LoRA-адаптеры',
    catGeneration: 'Генерация',
    catWallpaper: 'Обои',
    catPerformance: 'Производительность',
    catBackground: 'Фоновые задачи',
    catStorage: 'Хранилище',
    catAdvanced: 'Дополнительно',
    catAbout: 'О программе',
    subGeneral: 'Язык, уведомления и мастер настройки.',
    subAppearance: 'Тема и визуальный стиль.',
    subModels: 'Модель по умолчанию и локальная библиотека моделей.',
    subLoras: 'Управление LoRA-адаптерами и их подключение к генерациям.',
    subGeneration: 'Prompt по умолчанию, sampling, backend и размер изображения.',
    subWallpaper: 'Как изображения применяются, вписываются и сменяются на рабочем столе.',
    subPerformance: 'Нагрузка на процессор, приоритет и ограничения тихого режима.',
    subBackground: 'Запуск по простою и блокировке, правила питания и приостановка фоновых задач.',
    subStorage: 'Папки, размер истории и поведение при импорте.',
    subAdvanced: 'VAE, сезоны и автоматизация.',
    subAbout: 'Версия, журналы и папки с данными.',
    unsaved: 'Есть несохранённые изменения',
    unsavedSub: 'Ещё не применено',

    // General
    generalPrefs: 'Основные',
    langLabel: 'Язык интерфейса',
    langHint: 'Применяется сразу после сохранения.',
    langAuto: 'Как в системе',
    langAutoHint: 'Следовать языку Windows',
    notifications: 'Уведомления на рабочем столе',
    notificationsHint: 'Показывать уведомление, когда обои готовы или завершился запуск по расписанию.',
    closeToTray: 'Сворачивать в трей при закрытии',
    closeToTrayHint: 'При закрытии окно скрывается в трей, а приложение продолжает работать. Выключите, чтобы приложение завершало работу.',
    generalSetup: 'Мастер настройки',
    setupRowLabel: 'Пройти настройку заново',
    setupRowHint: 'Повторно откроет мастер: выбор модели, проверку устройства и значения по умолчанию. Сохранённые настройки останутся прежними, пока вы их не измените.',
    setupBtn: 'Пройти настройку заново',
    setupFailed: 'Не удалось запустить мастер настройки',

    // Appearance
    groupTheme: 'Тема',
    groupThemeSub: 'Выберите оформление Wallpaper AI. Предпросмотр применяется сразу.',
    themeAria: 'Цветовая тема',
    system: 'Системная',
    systemDesc: 'Как в Windows',
    light: 'Светлая',
    lightDesc: 'Тёплая бумага и мягкие тени',
    dark: 'Тёмная',
    darkDesc: 'Глубокий графит, бережёт глаза',
    sepia: 'Сепия',
    sepiaDesc: 'Тёплый пергамент и кофейные чернила',
    rose: 'Розовый закат',
    roseDesc: 'Румяная бумага и ягодные акценты',
    slate: 'Контраст',
    slateDesc: 'Чёткий нейтральный стиль и чистый синий',
    forest: 'Лес',
    forestDesc: 'Глубокий хвойный сумрак и мятный свет',
    ocean: 'Океан',
    oceanDesc: 'Полночная синева и ясный циан',
    aurora: 'Сияние',
    auroraDesc: 'Полярная ночь и сиренево-мятное сияние',
    previewNote: 'Тема применяется сразу для предпросмотра. Если уйти со страницы без сохранения, вернётся сохранённая тема.',

    // Models
    groupDefault: 'Модель по умолчанию',
    groupDefaultSub: 'Используется в Студии и в расписаниях, где не выбрана своя модель.',
    defaultLabel: 'Модель по умолчанию',
    defaultHint: '«Автоматически» — первая готовая модель из библиотеки.',
    defaultTip: 'Студия и расписания используют эту модель, если в расписании не указана другая.',
    autoOption: 'Автоматически',
    autoOptionHint: 'Первая готовая модель',
    groupReady: 'Готовые модели',
    groupOther: 'Прочие',
    unknownModel: 'Сохранённая модель (нет в библиотеке)',
    noReadyHint: 'Пока нет готовых моделей. Импортируйте модель ниже, чтобы начать.',
    groupLibrary: 'Библиотека моделей',
    groupLibrarySub: 'Модели, доступные для генерации, и результаты их проверки.',
    import: 'Импортировать модель',
    importing: 'Импорт…',
    importBusy: 'Импорт и проверка… это может занять некоторое время',
    importBusyHint: 'Большие модели копируются и проверяются несколько минут. Не закрывайте приложение.',
    pickTitle: 'Выберите модель изображений',
    openFolder: 'Открыть папку',
    copyImports: 'Копировать импорт в библиотеку',
    copyImportsHint: 'Вкл.: импортированные файлы копируются в папку библиотеки. Выкл.: исходный файл подключается по текущему пути.',
    emptyTitle: 'Моделей пока нет',
    emptyText: 'Импортируйте модель GGUF, SafeTensors или checkpoint, чтобы начать создавать обои.',
    validate: 'Проверить',
    validating: 'Проверка…',
    makeDefault: 'По умолчанию',
    defaultBadge: 'По умолчанию',
    removeTitle: 'Удалить модель?',
    removeConfirm: '«{name}» будет удалена из библиотеки. Если файл находится в папке моделей, он будет удалён с диска; файлы, подключённые из других папок, останутся на месте.',
    removed: 'Модель удалена',
    removeFailed: 'Не удалось удалить модель',
    removeIrreversible: 'Это действие нельзя отменить.',
    removeDeleteLoras: 'Также удалить привязанные к модели LoRA ({count})',
    removeDeleteLorasHint: 'Если не отмечено, LoRA-адаптеры и их файлы останутся в библиотеке.',
    removeDeleteLorasList: 'Эти LoRA-адаптеры будут удалены ({count}):',
    removedWithLoras: 'Также удалено LoRA-адаптеров: {count}',
    probeOk: 'Модель «{name}» готова к работе',
    probeFailed: 'Не удалось проверить модель «{name}»',
    probeError: 'Ошибка проверки',
    importedReady: 'Модель «{name}» импортирована и готова',
    importedStatus: 'Модель «{name}» импортирована — {status}',
    importedGeneric: 'Модель импортирована',
    importFailed: 'Не удалось импортировать модель',
    inheritLoras: 'Привязанные LoRA',
    modelLorasTitle: 'LoRA для модели',
    modelLorasSub: 'Выбранные здесь LoRA привязаны к этой модели и автоматически подставляются и включаются в Студии при её выборе.',
    modelLorasHint: 'Выберите до {max} адаптеров. Вес — от −4 до 4; пустое поле означает 1.0.',
    modelLorasListAria: 'LoRA-адаптеры, доступные для этой модели',
    modelLorasEmptyTitle: 'В библиотеке пока нет LoRA-адаптеров',
    modelLorasEmptyText: 'Сначала импортируйте LoRA-файл — затем его можно будет привязать к этой модели.',
    modelLorasGoLoras: 'Перейти к LoRA-адаптерам',
    modelLorasWeight: 'Вес',
    modelLorasNotInLibrary: 'Нет в библиотеке — сохранено из прежних привязок',
    modelLorasMaxReached: 'К модели можно привязать не больше {max} LoRA-адаптеров',
    modelLorasWeightInvalid: '«{name}»: вес должен быть числом от −4 до 4 или пустым для 1.0.',
    modelLorasBrokenHint: 'Недоступен — нельзя выбрать',
    modelLorasSaving: 'Сохранение…',
    modelLorasSaved: 'LoRA-адаптеры для модели «{name}» сохранены',
    modelLorasSaveFailed: 'Не удалось сохранить LoRA-адаптеры',
    modelLorasSummary: 'LoRA',
    modelLorasSummaryAria: 'LoRA, привязанные к модели: {list}',

    // LoRA adapters
    loraDefaultTitle: 'LoRA-адаптеры по умолчанию',
    loraDefaultSub: 'К каждой генерации можно прикрепить до 16 адаптеров. Вес — от −4 до 4; пустое поле означает 1.0.',
    loraDefaultEmpty: 'Адаптеров пока нет. Импортируйте LoRA-файл ниже, чтобы подключать его к генерациям.',
    loraCounter: '{count} из {max}',
    loraWeight: 'Вес',
    loraWeightAria: 'Вес для {name}',
    loraAttachAria: 'Использовать {name} в генерациях',
    loraUnknownItem: 'Адаптер {id}',
    loraNotInLibrary: 'Нет в библиотеке — сохранён из прежних настроек',
    loraMaxReached: 'К генерации можно прикрепить не больше {max} LoRA-адаптеров',
    loraGroupLibrary: 'Библиотека LoRA',
    loraGroupLibrarySub: 'Адаптеры для подключения. LoRA-файлы не проверяются автоматически.',
    loraImport: 'Импортировать LoRA',
    loraImporting: 'Импорт…',
    loraImportBusy: 'Импорт LoRA-адаптера…',
    loraImportBusyHint: 'Большие файлы адаптеров могут копироваться некоторое время.',
    loraPickTitle: 'Выберите LoRA-адаптер',
    loraOpenFolder: 'Открыть папку',
    loraEmptyTitle: 'LoRA-адаптеров пока нет',
    loraEmptyText: 'Импортируйте LoRA-файл, чтобы точнее управлять стилем генераций.',
    loraRemoveTitle: 'Удалить LoRA-адаптер?',
    loraRemoveConfirm: '«{name}» будет удалён из библиотеки и отключён от адаптеров по умолчанию. Если файл находится в папке LoRA, он будет удалён с диска; файлы, подключённые из других папок, останутся на месте.',
    loraRemoved: 'LoRA-адаптер удалён',
    loraRemoveFailed: 'Не удалось удалить LoRA-адаптер',
    loraImportedReady: 'Адаптер «{name}» импортирован',
    loraImportedStatus: 'Адаптер «{name}» импортирован — {status}',
    loraImportFailed: 'Не удалось импортировать LoRA',
  },
});

register('settings', {
  en: {
    // Generation
    prompt: 'Default prompt',
    promptTip: 'Starting prompt for Studio and for schedules that use the default prompt.',
    promptHint: 'Describe the scene, lighting and style. Schedules can override it.',
    promptPh: 'A quiet lake at sunrise, cinematic light…',
    negative: 'Negative prompt',
    negativeTip: 'Things the model should avoid.',
    negativeHint: 'Comma-separated words or phrases to steer away from.',
    negativePh: 'blurry, low quality, watermark…',
    samplingTitle: 'Sampling',
    samplingSub: 'Steps, guidance, seed, sampler and scheduler.',
    metaSampling: '{steps} steps · CFG {cfg}',
    steps: 'Steps',
    stepsTip: 'More steps add detail but take longer. 20–30 is a good starting point.',
    stepsHint: '1–150',
    cfg: 'CFG scale',
    cfgTip: 'How closely the image follows the prompt. Lower is freer, higher is stricter.',
    cfgHint: '0–30',
    seed: 'Seed',
    seedTip: '−1 picks a new random seed for every generation. Set a value to reproduce an image.',
    seedHint: '−1 for random',
    sampler: 'Sampler',
    samplerTip: 'The algorithm that turns noise into an image.',
    samplerHint: 'Auto lets the engine choose for the model.',
    scheduler: 'Scheduler',
    schedulerTip: 'Controls how noise is reduced across steps.',
    schedulerHint: 'Auto lets the engine choose for the model.',
    sizeTitle: 'Image size',
    sizeSub: 'Output resolution in pixels. Larger images need more memory.',
    width: 'Width',
    height: 'Height',
    presets: 'Presets',
    sizeHint: '64–8192 px, multiples of 8. The service caps each side at 4096 px.',
    computeTitle: 'Compute engine',
    computeSub: 'Backend and device used to run the model.',
    backend: 'Backend',
    backendTip: 'Execution backend for the worker. Auto picks the best available.',
    backendHint: 'CPU works everywhere; CUDA needs an NVIDIA GPU; Vulkan covers many others.',
    backendAuto: 'Automatic',
    backendAutoHint: 'Pick the best available backend',
    backendCpuHint: 'Runs on the processor — slowest, works everywhere',
    backendCudaHint: 'NVIDIA graphics cards',
    backendVulkanHint: 'AMD, Intel and other GPUs',
    device: 'Device',
    deviceTip: 'Pin a specific compute device, or leave it on Automatic.',
    deviceHint: 'Unavailable devices are disabled.',
    deviceAuto: 'Automatic',
    deviceAutoHint: 'Let the engine pick a device',
    deviceFree: '{mem} free',
    deviceMissing: 'Saved device is not connected',
    metaCompute: '{backend} · {device}',
    metaQuiet: '{threads} thr · {mem} MB',

    // Wallpaper
    applyGroup: 'Applying wallpapers',
    applyGroupSub: 'When a new image becomes your desktop background.',
    applyManual: 'Apply manual generations',
    applyManualHint: 'Set the wallpaper automatically when you generate an image in Studio, using the destination above.',
    applyScheduled: 'Apply scheduled and background results',
    applyScheduledHint: 'Apply wallpapers produced by schedules, idle triggers and lock triggers, using the destination above.',
    targetLabel: 'Wallpaper destination',
    targetHint: 'Studio manual generations and schedules without their own destination apply wallpapers here.',
    targetDesktop: 'Desktop',
    targetDesktopHint: 'Set as the desktop background only',
    targetLock: 'Lock screen',
    targetLockHint: 'Set as the Windows lock screen image only',
    targetBoth: 'Desktop + lock screen',
    targetBothHint: 'Use the image for both the desktop and the lock screen',
    fitLabel: 'Fit mode',
    fitHint: 'How the image is placed on the desktop when applied.',
    fitFill: 'Fill',
    fitFillHint: 'Crop to fill the screen',
    fitFit: 'Fit',
    fitFitHint: 'Show the whole image, with margins',
    fitStretch: 'Stretch',
    fitStretchHint: 'Fill the screen, ignoring proportions',
    fitCenter: 'Center',
    fitCenterHint: 'Original size, centred',
    fitTile: 'Tile',
    fitTileHint: 'Repeat across the screen',
    fitSpan: 'Span',
    fitSpanHint: 'One image stretched across all monitors',
    monitorLabel: 'Target monitor',
    monitorHint: 'Automatic applies to all monitors; pick one to target only it.',
    monitorAuto: 'Automatic (all monitors)',
    monitorAutoHint: 'Apply to every connected monitor',
    monitorPrimary: 'Primary',
    monitorMissing: 'Saved monitor is not connected',
    fitGroup: 'Desktop fitting',
    fitGroupSub: 'Prepare the image for your primary desktop before applying.',
    autoFit: 'Fit image to desktop',
    autoFitHint: 'Centre-crop and resize the result to match your primary desktop. Images are never stretched.',
    autoFitTip: 'Uses a cover crop: the image fills the screen and the excess is trimmed evenly.',
    upscale: 'Allow upscaling to desktop size',
    upscaleHint: 'Allow Lanczos upscaling when the generated image is smaller than the desktop. Off: only crop or downscale.',
    upscaleTip: 'Only applies while “Fit image to desktop” is on. Without it a smaller image is not enlarged by the fitter.',
    rotationGroup: 'Rotation',
    rotationGroupSub: 'Cycle through images from History on a timer.',
    rotationEnabled: 'Rotate wallpapers',
    rotationEnabledHint: 'Periodically switch the desktop to the next image from History.',
    rotationInterval: 'Interval',
    rotationIntervalHint: '1–43200 minutes.',
    rotationIntervalTip: 'Time between wallpaper changes. Rotation picks the next history image in turn.',
    rotationEvery: 'Every {span}',
    unitMinShort: 'min',
    unitHourShort: 'h',
    unitDayShort: 'd',

    // Performance
    processorGroup: 'Processor',
    processorGroupSub: 'How much CPU the generator may use.',
    cpuThreads: 'Worker threads',
    cpuThreadsHint: 'Leave empty or 0 to use every logical CPU.',
    cpuThreadsTip: 'Number of threads used for generation. Fewer threads leave more CPU for other apps.',
    cpuThreadsPh: 'Auto',
    unitThreads: 'threads',
    cpuCores: 'CPU cores',
    cpuCoresHint: 'Core numbers or ranges, e.g. 0-3, 6. Empty uses all cores.',
    cpuCoresTip: 'Restricts the worker to these logical CPUs (0–63). Quiet jobs take the lowest cores from this set.',
    cpuCoresPh: '0-3, 6',
    lowPriority: 'Lower process priority',
    lowPriorityHint: 'Run generation with below-normal CPU priority so other apps stay responsive.',
    quietTitle: 'Quiet mode',
    quietSub: 'Gentle resource limits for background jobs while you are at the PC.',
    quietMode: 'Enable quiet mode',
    quietModeHint: 'Scheduled and background jobs use the quiet limits below. When you are away or the desktop is locked, they run at full power instead.',
    quietLowPriority: 'Lower priority in quiet mode',
    quietLowPriorityHint: 'Run quiet jobs with below-normal CPU priority.',
    quietLimitsTitle: 'Quiet mode limits',
    quietLimitsSub: 'Threads and memory caps for quiet jobs.',
    quietThreads: 'Threads',
    quietThreadsHint: '1–64 threads.',
    quietThreadsTip: 'Quiet jobs take the lowest-numbered threads from your selected cores (or cores 0…N−1 when no cores are selected).',
    quietMemory: 'Memory limit',
    quietMemoryHint: '512–65536 MB.',
    quietMemoryTip: 'Minimum free RAM the service wants before starting a quiet or scheduled job. If less is available, the job is postponed.',
    quietGpu: 'GPU memory limit',
    quietGpuHint: '0 = no limit.',
    quietGpuTip: 'Upper limit for GPU memory during quiet jobs. 0 lets the engine pick a safe size automatically.',
  },
  ru: {
    // Generation
    prompt: 'Prompt по умолчанию',
    promptTip: 'Начальный prompt для Студии и расписаний, использующих prompt по умолчанию.',
    promptHint: 'Опишите сцену, освещение и стиль. В расписаниях его можно переопределить.',
    promptPh: 'Тихое озеро на рассвете, кинематографичный свет…',
    negative: 'Negative prompt',
    negativeTip: 'То, чего модель должна избегать.',
    negativeHint: 'Слова или фразы через запятую, которых стоит избегать.',
    negativePh: 'размыто, низкое качество, водяной знак…',
    samplingTitle: 'Sampling',
    samplingSub: 'Steps, guidance, seed, sampler и scheduler.',
    metaSampling: 'Steps {steps} · CFG {cfg}',
    steps: 'Steps',
    stepsTip: 'Чем больше steps, тем выше детализация, но дольше генерация. 20–30 — хорошее начало.',
    stepsHint: '1–150',
    cfg: 'CFG scale',
    cfgTip: 'Насколько строго изображение следует prompt. Меньше — свободнее, больше — точнее.',
    cfgHint: '0–30',
    seed: 'Seed',
    seedTip: '−1 выбирает новый случайный seed для каждой генерации. Укажите число, чтобы воспроизвести изображение.',
    seedHint: '−1 — случайно',
    sampler: 'Sampler',
    samplerTip: 'Алгоритм, превращающий шум в изображение.',
    samplerHint: '«Авто» — движок выберет сам под модель.',
    scheduler: 'Scheduler',
    schedulerTip: 'Определяет, как шум уменьшается по шагам.',
    schedulerHint: '«Авто» — движок выберет сам под модель.',
    sizeTitle: 'Размер изображения',
    sizeSub: 'Разрешение в пикселях. Большие изображения требуют больше памяти.',
    width: 'Ширина',
    height: 'Высота',
    presets: 'Пресеты',
    sizeHint: '64–8192 px, кратно 8. Служба ограничивает сторону 4096 px.',
    computeTitle: 'Backend и устройство',
    computeSub: 'Backend и устройство для запуска модели.',
    backend: 'Backend',
    backendTip: 'Backend выполнения для worker. «Авто» выбирает лучший доступный.',
    backendHint: 'CPU работает везде; CUDA нужна видеокарта NVIDIA; Vulkan подходит многим другим.',
    backendAuto: 'Автоматически',
    backendAutoHint: 'Лучший доступный backend',
    backendCpuHint: 'На процессоре — медленнее всего, но работает везде',
    backendCudaHint: 'Видеокарты NVIDIA',
    backendVulkanHint: 'Видеокарты AMD, Intel и другие',
    device: 'Устройство',
    deviceTip: 'Закрепите конкретное устройство или оставьте «Автоматически».',
    deviceHint: 'Недоступные устройства отключены.',
    deviceAuto: 'Автоматически',
    deviceAutoHint: 'Движок выберет устройство сам',
    deviceFree: 'свободно {mem}',
    deviceMissing: 'Сохранённое устройство не подключено',
    metaCompute: '{backend} · {device}',
    metaQuiet: '{threads} пот. · {mem} МБ',

    // Wallpaper
    applyGroup: 'Применение обоев',
    applyGroupSub: 'Когда новое изображение становится фоном рабочего стола.',
    applyManual: 'Применять ручные генерации',
    applyManualHint: 'Автоматически ставить обои после генерации в Студии, используя назначение выше.',
    applyScheduled: 'Применять результаты расписаний и фоновых задач',
    applyScheduledHint: 'Применять обои, созданные по расписанию, при простое и блокировке, используя назначение выше.',
    targetLabel: 'Назначение обоев',
    targetHint: 'Ручные генерации в Студии и расписания без собственного назначения применяют обои сюда.',
    targetDesktop: 'Рабочий стол',
    targetDesktopHint: 'Только фон рабочего стола',
    targetLock: 'Экран блокировки',
    targetLockHint: 'Только изображение экрана блокировки Windows',
    targetBoth: 'Рабочий стол + экран блокировки',
    targetBothHint: 'Использовать изображение и для рабочего стола, и для экрана блокировки',
    fitLabel: 'Режим вписывания',
    fitHint: 'Как изображение размещается на рабочем столе.',
    fitFill: 'Заполнить',
    fitFillHint: 'Обрезать по размеру экрана',
    fitFit: 'Вписать',
    fitFitHint: 'Показать изображение целиком, с полями',
    fitStretch: 'Растянуть',
    fitStretchHint: 'На весь экран без сохранения пропорций',
    fitCenter: 'По центру',
    fitCenterHint: 'Исходный размер по центру',
    fitTile: 'Замостить',
    fitTileHint: 'Повторять по экрану',
    fitSpan: 'На все экраны',
    fitSpanHint: 'Одно изображение на все мониторы',
    monitorLabel: 'Монитор',
    monitorHint: '«Автоматически» — все мониторы; выберите монитор, чтобы менять обои только на нём.',
    monitorAuto: 'Автоматически (все мониторы)',
    monitorAutoHint: 'Применять ко всем подключённым мониторам',
    monitorPrimary: 'Основной',
    monitorMissing: 'Сохранённый монитор не подключён',
    fitGroup: 'Подгонка под рабочий стол',
    fitGroupSub: 'Подготовить изображение под основной рабочий стол перед применением.',
    autoFit: 'Подгонять изображение под рабочий стол',
    autoFitHint: 'Центрировать, обрезать и изменить размер под основной рабочий стол. Изображение не растягивается.',
    autoFitTip: 'Обрезка cover: изображение заполняет экран, лишнее обрезается равномерно.',
    upscale: 'Разрешить увеличение до размера рабочего стола',
    upscaleHint: 'Разрешено увеличивать изображение (Lanczos), если оно меньше рабочего стола. Выкл.: только обрезка или уменьшение.',
    upscaleTip: 'Работает только при включённой подгонке под рабочий стол. Без неё подгонка не увеличивает маленькое изображение.',
    rotationGroup: 'Смена обоев',
    rotationGroupSub: 'По очереди менять обои из Истории по таймеру.',
    rotationEnabled: 'Менять обои по таймеру',
    rotationEnabledHint: 'Периодически ставить следующее изображение из Истории.',
    rotationInterval: 'Интервал',
    rotationIntervalHint: '1–43200 минут.',
    rotationIntervalTip: 'Время между сменами обоев. Смена берёт следующее изображение из Истории по порядку.',
    rotationEvery: 'Раз в {span}',
    unitMinShort: 'мин',
    unitHourShort: 'ч',
    unitDayShort: 'д',

    // Performance
    processorGroup: 'Процессор',
    processorGroupSub: 'Сколько ресурсов процессора может использовать генератор.',
    cpuThreads: 'Потоки worker',
    cpuThreadsHint: 'Пустое поле или 0 — использовать все логические ядра.',
    cpuThreadsTip: 'Число потоков для генерации. Меньше потоков — больше процессора остаётся другим приложениям.',
    cpuThreadsPh: 'Авто',
    unitThreads: 'потоков',
    cpuCores: 'Ядра процессора',
    cpuCoresHint: 'Номера ядер или диапазоны, например 0-3, 6. Пустое поле — все ядра.',
    cpuCoresTip: 'Ограничивает worker этими логическими ядрами (0–63). Тихие задачи берут наименьшие ядра из выбранных.',
    cpuCoresPh: '0-3, 6',
    lowPriority: 'Пониженный приоритет процесса',
    lowPriorityHint: 'Запускать генерацию с пониженным приоритетом, чтобы другие приложения оставались отзывчивыми.',
    quietTitle: 'Тихий режим',
    quietSub: 'Мягкие ограничения ресурсов для фоновых задач, пока вы за компьютером.',
    quietMode: 'Включить тихий режим',
    quietModeHint: 'Задачи по расписанию и фоновые задачи используют ограничения ниже. Когда вы отошли или рабочий стол заблокирован, они получают полную мощность.',
    quietLowPriority: 'Понижать приоритет в тихом режиме',
    quietLowPriorityHint: 'Запускать тихие задачи с пониженным приоритетом процессора.',
    quietLimitsTitle: 'Ограничения тихого режима',
    quietLimitsSub: 'Потоки и лимиты памяти для тихих задач.',
    quietThreads: 'Потоки',
    quietThreadsHint: '1–64 потока.',
    quietThreadsTip: 'Тихие задачи берут потоки с наименьшими номерами из выбранных ядер (или ядра 0…N−1, если ядра не выбраны).',
    quietMemory: 'Лимит памяти',
    quietMemoryHint: '512–65536 МБ.',
    quietMemoryTip: 'Минимум свободной оперативной памяти, необходимый службе для запуска тихой или плановой задачи. Если памяти меньше, задача откладывается.',
    quietGpu: 'Лимит видеопамяти',
    quietGpuHint: '0 = без ограничения.',
    quietGpuTip: 'Верхний предел видеопамяти для тихих задач. 0 — движок сам подберёт безопасный размер.',
  },
});

register('settings', {
  en: {
    // Background
    idleGroup: 'Idle & lock triggers',
    idleGroupSub: 'Generate wallpapers automatically while the PC rests or is locked.',
    idleEnabled: 'Generate while idle',
    idleEnabledHint: 'Create a new wallpaper after the desktop has been idle long enough and the PC is within the CPU and memory limits below. At least 30 minutes pass between idle runs.',
    idleCpu: 'CPU load at most',
    idleCpuHint: 'Run only while total CPU usage is at or below this value.',
    idleCpuTip: 'Checked continuously; the conditions must hold for 30 seconds before an idle job starts. The same limit applies to lock-triggered runs.',
    idleGpu: 'GPU load at most',
    idleGpuHint: 'Run only while total GPU usage is at or below this value. 0 disables the GPU check. Ignored on the CPU backend.',
    idleGpuTip: 'Checked continuously together with the CPU limit; GPU load is unavailable and ignored when the CPU backend is selected.',
    idleGpuCpuHint: 'Unavailable with the CPU backend — the GPU check is ignored.',
    idleMinutes: 'Idle for at least',
    idleMinutesHint: 'Minutes without keyboard or mouse input.',
    idleMinutesTip: 'Uses the Windows idle timer of the signed-in user. 1–240 minutes.',
    idleRam: 'Free RAM at least',
    idleRamHint: '0 disables the memory check.',
    idleRamTip: 'Minimum available physical memory before an idle or lock job may start.',
    lockEnabled: 'Generate when the desktop locks',
    lockEnabledHint: 'Start a new wallpaper right after you lock Windows — at most once every 5 minutes, using the CPU and memory limits above.',
    lockEnabledTip: 'Runs only while a user is signed in, no job is active, the scheduler is not paused, and the battery rule below allows it.',
    powerGroup: 'Power & presence',
    powerGroupSub: 'Battery rules and how the service detects that you are away.',
    pauseBattery: 'Pause background jobs on battery',
    pauseBatteryHint: 'Skip schedules, idle runs and lock runs while the PC runs on battery power.',
    awayMinutes: 'Away after',
    awayMinutesHint: 'Minutes without input before you count as away.',
    awayMinutesTip: 'When you are away or the desktop is locked, background jobs temporarily ignore quiet mode and run at full power after the usual checks. 1–240 minutes.',

    // Background preemption
    preemptGroup: 'Pausing background generation under load',
    preemptGroupSub: 'Applies to background, scheduled and quiet generation only. Manual Studio generation is never paused.',
    preemptEnabled: 'Pause background generation while the PC is in use',
    preemptEnabledHint: 'When the PC is busy, a background job is suspended with its progress preserved and resumes automatically once the PC is free again. Critical low RAM cancels the job instead. Manual Studio generation is unaffected.',
    preemptUserActivity: 'Pause while the user is at the PC',
    preemptUserActivityHint: 'Suspend a background job while there is keyboard or mouse input. It resumes automatically after the configured away time.',
    preemptCpu: 'Pause when CPU load exceeds',
    preemptCpuHint: 'Total CPU load threshold in percent. 0 disables this check. The job’s own load is excluded.',
    preemptGpu: 'Pause when GPU load exceeds',
    preemptGpuHint: 'Total GPU load threshold in percent. 0 disables this check. The job’s own load is excluded. Ignored on the CPU backend.',
    preemptGpuCpuHint: 'Unavailable with the CPU backend — the GPU check is ignored.',
    preemptRam: 'Pause when free RAM is below',
    preemptRamHint: 'Free memory threshold in MB. 0 disables this check. The job is suspended and its progress is preserved.',
    preemptCriticalRam: 'Cancel when free RAM is below',
    preemptCriticalRamHint: 'Critical free-memory threshold in MB. Below it the background job is cancelled instead of paused. 0 disables this check.',

    // Storage
    foldersGroup: 'Folders',
    foldersGroupSub: 'Settings, library and schedules are shared in ProgramData. Output folders for models, LoRAs and generated images can be changed below.',
    dataDir: 'Data folder',
    modelsDir: 'Models',
    lorasDir: 'LoRA adapters',
    imagesDir: 'Generated images',
    logsDir: 'Logs',
    programDataDir: 'Shared program data',
    folderPick: 'Choose folder',
    folderReset: 'Default',
    folderCustom: 'Custom folder',
    folderDefault: 'Default folder',
    folderCustomHint: 'The service creates this folder if needed and rescans it after you save.',
    folderDefaultHint: 'Using the default folder. Choose another folder to change it.',
    folderPickFailed: 'Could not open the folder picker',
    modelsDirPickTitle: 'Choose the models folder',
    lorasDirPickTitle: 'Choose the LoRA adapters folder',
    imagesDirPickTitle: 'Choose the generated images folder',
    imagesDirCustomHint: 'The service creates this folder if needed and saves new images here after you save.',
    imagesDirDefaultHint: 'Using the default images folder. Choose another folder to change it.',
    noPath: 'Path is not available',
    copyPath: 'Copy path',
    copied: 'Path copied',
    historyGroup: 'History',
    historyGroupSub: 'How many generations are kept in History.',
    historyLimit: 'History limit',
    historyHint: '0 keeps every entry. Older entries are pruned when you lower the limit.',
    historyTip: 'The service applies the limit right after settings are saved.',
    importsGroup: 'Imports',
    importsGroupSub: 'Applies to model and LoRA imports.',

    // Advanced
    vaeTitle: 'VAE weights',
    vaeSub: 'Optional external VAE used to decode images.',
    vaePath: 'VAE file',
    vaePh: 'Use the model’s built-in VAE',
    vaeHint: 'Leave empty to use the VAE bundled with the model.',
    vaeTip: 'Path to a .safetensors, .ckpt, .pt, .pth, .gguf or .bin VAE file. It overrides the model’s built-in VAE.',
    browse: 'Browse…',
    vaePickTitle: 'Choose a VAE file',
    seasonTitle: 'Seasons',
    seasonSub: 'Seasonal scenes for schedules without an explicit prompt.',
    hemisphere: 'Hemisphere',
    hemisphereTip: 'Southern hemisphere swaps the seasonal scenes: spring uses autumn imagery, summer uses winter, and vice versa.',
    hemisphereHint: 'Affects seasonal prompts and the calendar used for them.',
    north: 'Northern hemisphere',
    northHint: 'Spring Mar–May, summer Jun–Aug, autumn Sep–Nov, winter Dec–Feb',
    south: 'Southern hemisphere',
    southHint: 'Same months, seasonal scenes flipped',
    hemiShortNorth: 'North',
    hemiShortSouth: 'South',
    seasonOverride: 'Season override',
    seasonTip: 'Force a season for seasonal schedules regardless of today’s date.',
    seasonHint: 'Auto follows the calendar and hemisphere.',
    seasonHintNow: 'Currently: {season}.',
    seasonForcedHint: 'Seasonal schedules always use this season.',
    httpTitle: 'Local HTTP API',
    httpSub: 'Optional automation interface.',
    httpLabel: 'Enable local HTTP API',
    httpHint: 'Disabled by default and not available in this build.',
    httpTip: 'Reserved for local automation. The HTTP API is not implemented in this build, so the setting is always off.',
    httpNote: 'Reserved for a future release. Local automation over HTTP is not available in this build.',

    // About
    appName: 'Wallpaper AI',
    version: 'Version {version}',
    description: 'A local AI wallpaper studio for Windows: generate images with your own models, schedule them, and keep your desktop fresh without sending anything to the cloud.',
    runSetup: 'Run setup wizard again',
    openLogs: 'Open logs folder',
    openData: 'Open data folder',
    copyright: '© {year} Wallpaper AI. All rights reserved.',
    tagline: 'Made for Windows',
    serviceName: 'Service: {name}',

    // Updates (About)
    updatesTitle: 'Application updates',
    updatesSub: 'Downloads and installs new versions from GitHub releases.',
    updatesNever: 'Click “Check for updates” to look for a new version on GitHub.',
    updatesCheck: 'Check for updates',
    updatesChecking: 'Checking for updates…',
    updatesUpToDate: 'You have the latest version.',
    updatesAvailable: 'Update {version} is available',
    updatesNoRelease: 'No published updates yet.',
    updatesErrorNetwork: 'Could not check for updates: no connection to GitHub.',
    updatesErrorRateLimited: 'GitHub temporarily limited requests. Please try again later.',
    updatesErrorNotFound: 'Releases were not found (the repository is unavailable or private).',
    updatesErrorHttp: 'GitHub returned an error. Please try again later.',
    updatesErrorBadResponse: 'Could not read the GitHub response.',
    updatesErrorGeneric: 'Could not check for updates.',
    updatesPublished: 'Published: {date}',
    updatesSize: 'Installer size: {size}',
    updatesNotes: 'What’s new',
    updatesNoAsset: 'This release has no Windows installer (.exe) file.',
    updatesDownload: 'Download update',
    updatesDownloading: 'Downloading… {percent}% ({done} of {total})',
    updatesCancelDownload: 'Cancel download',
    updatesCancelling: 'Cancelling…',
    updatesDownloaded: 'Update {version} is downloaded and verified.',
    updatesInstall: 'Install update',
    updatesInstalling: 'Launching installer…',
    updatesInstallStarted: 'The installer window is open with installation progress. Wallpaper AI will close during the update and start again when installation finishes.',
    updatesInstallWizardStarted: 'No existing Wallpaper AI installation was found, so the installer welcome wizard is open. Follow its steps to install the app.',
    updatesDelete: 'Delete update',
    updatesDeleteTitle: 'Delete the downloaded update?',
    updatesDeleteMessage: 'The installer file will be removed. You can download it again later.',
    updatesInstallTitle: 'Install update {version}?',
    updatesInstallMessage: 'Wallpaper AI will close and launch the installer. An existing installation is updated automatically in a visible progress window; if no installation is found, the installer opens its welcome wizard. Installation is not allowed while an image is being generated or within 10 minutes of a scheduled run.',
    updatesDownloadErrorNetwork: 'Could not download the update: network error.',
    updatesDownloadErrorChecksum: 'The downloaded file failed the checksum check. Download it again.',
    updatesDownloadErrorSize: 'The downloaded file size does not match the expected size.',
    updatesDownloadErrorNotInstaller: 'The downloaded file is not a Windows installer.',
    updatesDownloadErrorTooLarge: 'The update file is too large.',
    updatesDownloadErrorNoAsset: 'This release has no Windows installer (.exe) file.',
    updatesDownloadErrorNoUpdate: 'No newer version is available to download.',
    updatesDownloadErrorBusy: 'The update cannot be deleted while downloading or installing.',
    updatesDownloadErrorGeneric: 'Could not download the update.',
    updatesBlockedGeneration: 'Installation is unavailable: an image is being generated. Wait for it to finish or stop the job.',
    updatesBlockedQueue: 'Installation is unavailable: generation jobs are queued ({count}). Wait for them to finish.',
    updatesBlockedSchedule: 'Installation is unavailable: the next scheduled run “{name}” starts in {minutes} min (less than 10 minutes).',
    updatesBlockedScheduleDue: 'Installation is unavailable: the scheduled run “{name}” is due now. Wait for it to finish.',
    updatesBlockedScheduleIdle: 'Installation is unavailable: the idle schedule “{name}” is enabled.',
    updatesBlockedGeneric: 'Installation is not available right now.',
    updatesErrNotDownloaded: 'The update has not been downloaded yet.',
    updatesErrServiceUnavailable: 'The Wallpaper AI service is unavailable, so installation cannot be checked. Please try again later.',
    updatesErrFileMissing: 'The downloaded installer file is missing. Download the update again.',
    updatesErrCorrupt: 'The downloaded file is damaged. Delete it and download the update again.',
    updatesErrChecksum: 'The downloaded file checksum does not match. Download the update again.',
    updatesErrNotInstaller: 'The downloaded file is not a Windows installer.',
    updatesErrSizeMismatch: 'The downloaded file size does not match.',
    updatesErrElevationCancelled: 'The installer launch was cancelled (administrator confirmation is required).',
    updatesErrLaunchFailed: 'Could not launch the installer.',
    updatesErrBusy: 'An update operation is already in progress.',
    updatesErrDownloading: 'Wait for the download to finish.',
    updatesErrGeneric: 'Could not install the update.',

    // Validation
    errTitle: 'Check the highlighted fields',
    errSaveFailed: 'Could not save settings',
    errSizeRange: 'Enter a whole number from 64 to 8192.',
    errSizeMul8: 'Width and height must be multiples of 8.',
    errSteps: 'Enter a whole number from 1 to 150.',
    errCfg: 'Enter a number from 0 to 30.',
    errSeed: 'Use −1 for a random seed, or a whole number 0 or greater.',
    errCpuThreads: 'Enter a whole number from 0 to 256, or leave it empty for automatic.',
    errCpuCores: 'Use core numbers or ranges from 0 to 63 separated by commas, e.g. 0-3, 6.',
    errQuietThreads: 'Enter a whole number from 1 to 64.',
    errQuietMemory: 'Enter a whole number from 512 to 65536 MB.',
    errQuietGpu: 'Enter a whole number from 0 to 65536 MB (0 disables the limit).',
    errAway: 'Enter a whole number from 1 to 240 minutes.',
    errIdleCpu: 'Enter a number from 0 to 100.',
    errIdleGpu: 'Enter a number from 0 to 100.',
    errIdleMinutes: 'Enter a whole number from 1 to 240 minutes.',
    errIdleRam: 'Enter a whole number from 0 to 1000000 MB.',
    errPreemptCpu: 'Enter a number from 0 to 100 (0 disables the check).',
    errPreemptGpu: 'Enter a number from 0 to 100 (0 disables the check).',
    errPreemptRam: 'Enter a whole number from 0 to 1000000 MB (0 disables the check).',
    errPreemptCriticalRam: 'Enter a whole number from 0 to 1000000 MB (0 disables the check).',
    errRotation: 'Enter a whole number from 1 to 43200 minutes.',
    errHistory: 'Enter a whole number from 0 to 100000 (0 keeps everything).',
    errLoraWeightNamed: '{name}: weight must be between −4 and 4, or empty for 1.0.',
    errLoraCount: 'You can attach at most 16 LoRA adapters.',
  },
  ru: {
    // Background
    idleGroup: 'Запуск при простое и блокировке',
    idleGroupSub: 'Автоматически создавать обои, когда компьютер простаивает или заблокирован.',
    idleEnabled: 'Генерировать при простое',
    idleEnabledHint: 'Создавать новые обои, когда рабочий стол достаточно долго простаивает, а процессор и память укладываются в лимиты ниже. Между запусками по простою проходит не менее 30 минут.',
    idleCpu: 'Загрузка CPU не выше',
    idleCpuHint: 'Запускать, только пока общая загрузка процессора не выше этого значения.',
    idleCpuTip: 'Проверяется постоянно; условия должны выполняться 30 секунд, прежде чем запустится задача по простою. Тот же лимит действует при запуске после блокировки.',
    idleGpu: 'Загрузка GPU не выше',
    idleGpuHint: 'Запускать, только пока общая загрузка GPU не выше этого значения. 0 отключает проверку GPU. Игнорируется при backend CPU.',
    idleGpuTip: 'Проверяется постоянно вместе с лимитом CPU; при выбранном backend CPU загрузка GPU недоступна и не учитывается.',
    idleGpuCpuHint: 'Недоступно при backend CPU — проверка GPU игнорируется.',
    idleMinutes: 'Простой не менее',
    idleMinutesHint: 'Минут без ввода с клавиатуры и мыши.',
    idleMinutesTip: 'Используется таймер простоя Windows вошедшего пользователя. 1–240 минут.',
    idleRam: 'Свободная память не менее',
    idleRamHint: '0 отключает проверку памяти.',
    idleRamTip: 'Минимум доступной физической памяти для запуска задачи по простою или блокировке.',
    lockEnabled: 'Генерировать при блокировке',
    lockEnabledHint: 'Запускать создание новых обоев сразу после блокировки Windows — не чаще раза в 5 минут и с учётом лимитов CPU и памяти выше.',
    lockEnabledTip: 'Запускается, только если пользователь вошёл в систему, нет активных задач, расписание не на паузе и правило питания ниже разрешает запуск.',
    powerGroup: 'Питание и присутствие',
    powerGroupSub: 'Правила для батареи и определение вашего отсутствия.',
    pauseBattery: 'Приостанавливать фоновые задачи от батареи',
    pauseBatteryHint: 'Пропускать расписания, запуски по простою и блокировке, пока компьютер работает от батареи.',
    awayMinutes: 'Нет активности через',
    awayMinutesHint: 'Минут без ввода, после которых компьютер считается неактивным.',
    awayMinutesTip: 'Когда вы не за ПК или экран заблокирован, фоновые задачи временно игнорируют тихий режим и после обычных проверок работают на полную мощность. 1–240 минут.',

    // Background preemption
    preemptGroup: 'Приостановка фоновой генерации под нагрузкой',
    preemptGroupSub: 'Действует только для фоновых, плановых и тихих генераций. Ручная генерация в Студии никогда не приостанавливается.',
    preemptEnabled: 'Приостанавливать фоновую генерацию при активности ПК',
    preemptEnabledHint: 'Когда ПК занят, фоновая задача приостанавливается с сохранением прогресса и автоматически продолжается, когда ПК снова свободен. При критически низкой свободной RAM задача отменяется. Ручная генерация в Студии не затрагивается.',
    preemptUserActivity: 'Пауза, когда пользователь за компьютером',
    preemptUserActivityHint: 'Приостанавливать фоновую задачу при вводе с клавиатуры или мыши. Она продолжится автоматически после настроенного времени отсутствия.',
    preemptCpu: 'Пауза при загрузке CPU выше',
    preemptCpuHint: 'Порог общей загрузки CPU в процентах. 0 отключает проверку. Нагрузка самой задачи не учитывается.',
    preemptGpu: 'Пауза при загрузке GPU выше',
    preemptGpuHint: 'Порог общей загрузки GPU в процентах. 0 отключает проверку. Нагрузка самой задачи не учитывается. Игнорируется при backend CPU.',
    preemptGpuCpuHint: 'Недоступно при backend CPU — проверка GPU игнорируется.',
    preemptRam: 'Пауза, если свободно RAM меньше',
    preemptRamHint: 'Порог свободной памяти в МБ. 0 отключает проверку. Задача приостанавливается с сохранением прогресса.',
    preemptCriticalRam: 'Отмена, если свободно RAM меньше',
    preemptCriticalRamHint: 'Критический порог свободной памяти в МБ. Ниже него фоновая задача отменяется вместо приостановки. 0 отключает проверку.',

    // Storage
    foldersGroup: 'Папки',
    foldersGroupSub: 'Настройки, библиотека и планировщик общие и хранятся в ProgramData. Папки для моделей, LoRA и готовых изображений можно изменить ниже.',
    dataDir: 'Папка данных',
    modelsDir: 'Модели',
    lorasDir: 'LoRA-адаптеры',
    imagesDir: 'Созданные изображения',
    logsDir: 'Журналы',
    programDataDir: 'Общие данные программы',
    folderPick: 'Выбрать папку',
    folderReset: 'По умолчанию',
    folderCustom: 'Своя папка',
    folderDefault: 'Папка по умолчанию',
    folderCustomHint: 'Служба создаст папку при необходимости и пересканирует её после сохранения.',
    folderDefaultHint: 'Используется папка по умолчанию. Выберите другую папку, чтобы изменить её.',
    folderPickFailed: 'Не удалось открыть выбор папки',
    modelsDirPickTitle: 'Выберите папку моделей',
    lorasDirPickTitle: 'Выберите папку LoRA-адаптеров',
    imagesDirPickTitle: 'Выберите папку для готовых изображений',
    imagesDirCustomHint: 'Служба создаст папку при необходимости и будет сохранять новые изображения сюда после сохранения.',
    imagesDirDefaultHint: 'Используется папка изображений по умолчанию. Выберите другую папку, чтобы изменить её.',
    noPath: 'Путь недоступен',
    copyPath: 'Копировать путь',
    copied: 'Путь скопирован',
    historyGroup: 'История',
    historyGroupSub: 'Сколько генераций хранится в Истории.',
    historyLimit: 'Лимит истории',
    historyHint: '0 — хранить все записи. При уменьшении лимита старые записи удаляются.',
    historyTip: 'Служба применяет лимит сразу после сохранения настроек.',
    importsGroup: 'Импорт',
    importsGroupSub: 'Действует для импорта моделей и LoRA.',

    // Advanced
    vaeTitle: 'Веса VAE',
    vaeSub: 'Необязательный внешний VAE для декодирования изображений.',
    vaePath: 'Файл VAE',
    vaePh: 'Использовать встроенный VAE модели',
    vaeHint: 'Оставьте пустым, чтобы использовать VAE из модели.',
    vaeTip: 'Путь к файлу VAE (.safetensors, .ckpt, .pt, .pth, .gguf или .bin). Заменяет встроенный VAE модели.',
    browse: 'Обзор…',
    vaePickTitle: 'Выберите файл VAE',
    seasonTitle: 'Сезоны',
    seasonSub: 'Сезонные сюжеты для расписаний без явного prompt.',
    hemisphere: 'Полушарие',
    hemisphereTip: 'Южное полушарие меняет сезонные сюжеты местами: весной используется осенний сюжет, летом — зимний, и наоборот.',
    hemisphereHint: 'Влияет на сезонные prompt и календарь сезонов.',
    north: 'Северное полушарие',
    northHint: 'Весна мар–май, лето июн–авг, осень сен–ноя, зима дек–фев',
    south: 'Южное полушарие',
    southHint: 'Те же месяцы, сезонные сюжеты зеркальны',
    hemiShortNorth: 'Север',
    hemiShortSouth: 'Юг',
    seasonOverride: 'Переопределение сезона',
    seasonTip: 'Принудительно выбрать сезон для сезонных расписаний независимо от текущей даты.',
    seasonHint: '«Авто» следует календарю и полушарию.',
    seasonHintNow: 'Сейчас: {season}.',
    seasonForcedHint: 'Сезонные расписания всегда используют этот сезон.',
    httpTitle: 'Локальный HTTP API',
    httpSub: 'Необязательный интерфейс автоматизации.',
    httpLabel: 'Включить локальный HTTP API',
    httpHint: 'Отключён по умолчанию и недоступен в этой сборке.',
    httpTip: 'Зарезервировано для локальной автоматизации. HTTP API в этой сборке не реализован, поэтому параметр всегда выключен.',
    httpNote: 'Зарезервировано для будущих версий. Локальная автоматизация по HTTP в этой сборке недоступна.',

    // About
    appName: 'Wallpaper AI',
    version: 'Версия {version}',
    description: 'Локальная ИИ-студия обоев для Windows: создавайте изображения своими моделями, ставьте их по расписанию и обновляйте рабочий стол, не отправляя ничего в облако.',
    runSetup: 'Пройти мастер настройки заново',
    openLogs: 'Открыть папку журналов',
    openData: 'Открыть папку данных',
    copyright: '© {year} Wallpaper AI. Все права защищены.',
    tagline: 'Сделано для Windows',
    serviceName: 'Служба: {name}',

    // Updates (About)
    updatesTitle: 'Обновления приложения',
    updatesSub: 'Загрузка и установка новых версий из релизов GitHub.',
    updatesNever: 'Нажмите «Проверить обновления», чтобы узнать о новой версии на GitHub.',
    updatesCheck: 'Проверить обновления',
    updatesChecking: 'Проверка обновлений…',
    updatesUpToDate: 'У вас установлена последняя версия.',
    updatesAvailable: 'Доступно обновление {version}',
    updatesNoRelease: 'Опубликованных обновлений пока нет.',
    updatesErrorNetwork: 'Не удалось проверить обновления: нет соединения с GitHub.',
    updatesErrorRateLimited: 'GitHub временно ограничил запросы. Попробуйте позже.',
    updatesErrorNotFound: 'Релизы не найдены (репозиторий недоступен или закрыт).',
    updatesErrorHttp: 'GitHub вернул ошибку. Попробуйте позже.',
    updatesErrorBadResponse: 'Не удалось разобрать ответ GitHub.',
    updatesErrorGeneric: 'Не удалось проверить обновления.',
    updatesPublished: 'Опубликовано: {date}',
    updatesSize: 'Размер установщика: {size}',
    updatesNotes: 'Что нового',
    updatesNoAsset: 'В этом релизе нет установочного файла Windows (.exe).',
    updatesDownload: 'Скачать обновление',
    updatesDownloading: 'Загрузка… {percent}% ({done} из {total})',
    updatesCancelDownload: 'Отменить загрузку',
    updatesCancelling: 'Отмена…',
    updatesDownloaded: 'Обновление {version} загружено и проверено.',
    updatesInstall: 'Установить обновление',
    updatesInstalling: 'Запуск установщика…',
    updatesInstallStarted: 'Открыто окно установщика с ходом установки. Wallpaper AI закроется на время обновления и снова запустится после его завершения.',
    updatesInstallWizardStarted: 'Установленная копия Wallpaper AI не найдена, поэтому открыт мастер приветствия установщика. Следуйте его шагам, чтобы установить приложение.',
    updatesDelete: 'Удалить обновление',
    updatesDeleteTitle: 'Удалить скачанное обновление?',
    updatesDeleteMessage: 'Установочный файл будет удалён. Его можно будет скачать снова.',
    updatesInstallTitle: 'Установить обновление {version}?',
    updatesInstallMessage: 'Wallpaper AI закроется и запустит установщик. Существующая установка обновляется автоматически в видимом окне с прогрессом; если установка не найдена, откроется мастер приветствия установщика. Установка недоступна во время генерации изображения и менее чем за 10 минут до запуска расписания.',
    updatesDownloadErrorNetwork: 'Не удалось скачать обновление: ошибка сети.',
    updatesDownloadErrorChecksum: 'Скачанный файл не прошёл проверку контрольной суммы. Скачайте обновление заново.',
    updatesDownloadErrorSize: 'Размер скачанного файла не совпадает с ожидаемым.',
    updatesDownloadErrorNotInstaller: 'Скачанный файл не является установщиком Windows.',
    updatesDownloadErrorTooLarge: 'Файл обновления слишком большой.',
    updatesDownloadErrorNoAsset: 'В этом релизе нет установочного файла Windows (.exe).',
    updatesDownloadErrorNoUpdate: 'Нет новой версии для загрузки.',
    updatesDownloadErrorBusy: 'Обновление нельзя удалить во время загрузки или установки.',
    updatesDownloadErrorGeneric: 'Не удалось скачать обновление.',
    updatesBlockedGeneration: 'Установка недоступна: идёт генерация изображения. Дождитесь завершения или остановите задачу.',
    updatesBlockedQueue: 'Установка недоступна: в очереди есть задания ({count}). Дождитесь их завершения.',
    updatesBlockedSchedule: 'Установка недоступна: следующее расписание «{name}» запустится через {minutes} мин (менее 10 минут).',
    updatesBlockedScheduleDue: 'Установка недоступна: расписание «{name}» должно запуститься сейчас. Дождитесь его выполнения.',
    updatesBlockedScheduleIdle: 'Установка недоступна: включено расписание ожидания простоя «{name}».',
    updatesBlockedGeneric: 'Установка сейчас недоступна.',
    updatesErrNotDownloaded: 'Обновление ещё не скачано.',
    updatesErrServiceUnavailable: 'Служба Wallpaper AI недоступна, поэтому не удалось проверить возможность установки. Попробуйте позже.',
    updatesErrFileMissing: 'Скачанный установочный файл не найден. Скачайте обновление заново.',
    updatesErrCorrupt: 'Скачанный файл повреждён. Удалите его и скачайте обновление заново.',
    updatesErrChecksum: 'Контрольная сумма скачанного файла не совпала. Скачайте обновление заново.',
    updatesErrNotInstaller: 'Скачанный файл не является установщиком Windows.',
    updatesErrSizeMismatch: 'Размер скачанного файла не совпадает.',
    updatesErrElevationCancelled: 'Запуск установщика отменён (требуется подтверждение администратора).',
    updatesErrLaunchFailed: 'Не удалось запустить установщик.',
    updatesErrBusy: 'Операция с обновлением уже выполняется.',
    updatesErrDownloading: 'Дождитесь окончания загрузки.',
    updatesErrGeneric: 'Не удалось установить обновление.',

    // Validation
    errTitle: 'Проверьте выделенные поля',
    errSaveFailed: 'Не удалось сохранить настройки',
    errSizeRange: 'Введите целое число от 64 до 8192.',
    errSizeMul8: 'Ширина и высота должны быть кратны 8.',
    errSteps: 'Введите целое число от 1 до 150.',
    errCfg: 'Введите число от 0 до 30.',
    errSeed: 'Укажите −1 для случайного seed или целое число от 0 и больше.',
    errCpuThreads: 'Введите целое число от 0 до 256 или оставьте поле пустым для авторежима.',
    errCpuCores: 'Укажите номера ядер или диапазоны от 0 до 63 через запятую, например 0-3, 6.',
    errQuietThreads: 'Введите целое число от 1 до 64.',
    errQuietMemory: 'Введите целое число от 512 до 65536 МБ.',
    errQuietGpu: 'Введите целое число от 0 до 65536 МБ (0 снимает ограничение).',
    errAway: 'Введите целое число от 1 до 240 минут.',
    errIdleCpu: 'Введите число от 0 до 100.',
    errIdleGpu: 'Введите число от 0 до 100.',
    errIdleMinutes: 'Введите целое число от 1 до 240 минут.',
    errIdleRam: 'Введите целое число от 0 до 1000000 МБ.',
    errPreemptCpu: 'Введите число от 0 до 100 (0 отключает проверку).',
    errPreemptGpu: 'Введите число от 0 до 100 (0 отключает проверку).',
    errPreemptRam: 'Введите целое число от 0 до 1000000 МБ (0 отключает проверку).',
    errPreemptCriticalRam: 'Введите целое число от 0 до 1000000 МБ (0 отключает проверку).',
    errRotation: 'Введите целое число от 1 до 43200 минут.',
    errHistory: 'Введите целое число от 0 до 100000 (0 — хранить всё).',
    errLoraWeightNamed: '{name}: вес должен быть от −4 до 4 или пустым для 1.0.',
    errLoraCount: 'К генерации можно прикрепить не больше 16 LoRA-адаптеров.',
  },
});

/* ==========================================================================
   Constants
   ========================================================================== */
const MAX_LORAS = 16;
const SAMPLERS = ['euler', 'euler_a', 'heun', 'dpm2', 'dpm++2s_a', 'dpm++2m', 'dpm++2mv2', 'ipndm', 'ipndm_v', 'lcm', 'ddim_trailing', 'er_sde'];
const SCHEDULERS = ['discrete', 'karras', 'exponential', 'ays', 'gits', 'sgm_uniform', 'simple', 'normal', 'ddim_uniform', 'beta', 'kl_optimal'];
const FITS = ['fill', 'fit', 'stretch', 'center', 'tile', 'span'];
const BACKENDS = ['auto', 'cpu', 'cuda', 'vulkan'];
const THEMES = ['system', 'light', 'dark', 'sepia', 'rose', 'slate', 'forest', 'ocean', 'aurora'];
const DARK_MOCKS = new Set(['dark', 'forest', 'ocean', 'aurora']);
const LANGUAGES = ['auto', 'en', 'ru'];
const SEASONS = ['auto', 'spring', 'summer', 'autumn', 'winter'];
const HEMISPHERES = ['north', 'south'];
const SIZE_PRESETS = [[512, 512], [768, 768], [1024, 576], [1280, 720], [1920, 1080]];
const CATEGORIES = [
  { id: 'general', icon: 'sliders-horizontal' },
  { id: 'appearance', icon: 'palette' },
  { id: 'models', icon: 'package' },
  { id: 'loras', icon: 'layers' },
  { id: 'generation', icon: 'wand-sparkles' },
  { id: 'wallpaper', icon: 'monitor' },
  { id: 'performance', icon: 'gauge' },
  { id: 'background', icon: 'moon-star' },
  { id: 'storage', icon: 'hard-drive' },
  { id: 'advanced', icon: 'wrench' },
  { id: 'about', icon: 'info' },
];
const COLLAPSE_DEFAULTS = {
  generation: { prompt: true, sampling: true, size: true, compute: false },
  performance: { quiet: true, quietLimits: false },
  advanced: { vae: true, season: true, http: false },
};
const FIELD_CATEGORY = {
  width: 'generation', height: 'generation', steps: 'generation', cfg_scale: 'generation', seed: 'generation',
  default_loras: 'loras',
  cpu_threads: 'performance', cpu_cores: 'performance', quiet_threads: 'performance',
  quiet_memory_limit_mb: 'performance', quiet_gpu_limit_mb: 'performance',
  rotation_interval_minutes: 'wallpaper',
  away_minutes: 'background', idle_cpu_below: 'background', idle_gpu_below: 'background', idle_minutes: 'background', idle_min_free_ram_mb: 'background',
  preempt_enabled: 'background', preempt_on_user_activity: 'background',
  preempt_max_cpu_percent: 'background', preempt_max_gpu_percent: 'background',
  preempt_min_free_ram_mb: 'background', preempt_critical_free_ram_mb: 'background',
  history_limit: 'storage',
};
const STATUS_KEYS = new Set(['ready', 'unsupported', 'missing', 'unverified', 'unavailable']);
const STORAGE_KEYS = ['dataDir', 'modelsDir', 'lorasDir', 'imagesDir', 'logsDir'];
const STORAGE_DIR_FIELDS = { modelsDir: 'models_dir', lorasDir: 'loras_dir', imagesDir: 'images_dir' };
const WALLPAPER_TARGETS = ['desktop', 'lock', 'both'];

/* ==========================================================================
   Pure helpers (form shape, serialization, validation, options)
   ========================================================================== */
function langRu() {
  return getState().lang === 'ru';
}

function statusLabel(status) {
  const key = String(status || '');
  return STATUS_KEYS.has(key) ? t(`common.status.${key}`) : t('common.status.unknown');
}

function statusTone(status) {
  if (status === 'ready') return 'badge-ok';
  if (status === 'missing' || status === 'unsupported') return 'badge-danger';
  if (status === 'unverified') return 'badge-warn';
  return 'badge-outline';
}

function loraKey(entry) {
  if (!entry) return 'path:';
  return entry.lora_id ? `id:${entry.lora_id}` : `path:${entry.path || ''}`;
}

function loraDisplayName(entryOrId) {
  const entry = typeof entryOrId === 'string' ? { lora_id: entryOrId, path: '' } : (entryOrId || {});
  const loras = getState().loras || [];
  const lib = entry.lora_id ? loras.find((l) => l.id === entry.lora_id) : null;
  if (lib) return lib.name || lib.file_name || lib.id;
  if (entry.lora_id) return t('settings.loraUnknownItem', { id: entry.lora_id });
  return basename(entry.path || '') || entry.path || t('common.unknown');
}

function loraWeightIssue(entry) {
  const raw = String(entry && entry.weight !== undefined ? entry.weight : '').trim();
  if (raw === '') return '';
  const n = parseNum(raw);
  if (!Number.isFinite(n) || n < -4 || n > 4) return 'invalid';
  return '';
}

function fmtWeightInput(w) {
  if (typeof w === 'number') {
    if (!Number.isFinite(w)) return '1.0';
    return Number.isInteger(w) ? w.toFixed(1) : String(w);
  }
  return String(w ?? '');
}

function formFromSettings(srcSettings) {
  const src = srcSettings || {};
  const backend = BACKENDS.includes(src.backend) ? src.backend : 'auto';
  const cpuBackend = isCpuBackendValue(backend);
  return {
    language: LANGUAGES.includes(src.language) ? src.language : 'auto',
    notifications_enabled: src.notifications_enabled !== false,
    close_to_tray: src.close_to_tray !== false,
    theme: THEMES.includes(src.theme) ? src.theme : 'system',
    default_model_id: src.default_model_id ? String(src.default_model_id) : '',
    copy_imports_to_library: src.copy_imports_to_library !== false,
    default_loras: (Array.isArray(src.default_loras) ? src.default_loras : []).map((l) => ({
      lora_id: l && l.lora_id ? String(l.lora_id) : '',
      path: l && l.path ? String(l.path) : '',
      weight: l && typeof l.weight === 'number' && Number.isFinite(l.weight) ? l.weight : 1.0,
    })),
    prompt: String(src.prompt ?? ''),
    negative_prompt: String(src.negative_prompt ?? ''),
    sampler: SAMPLERS.includes(src.sampler) ? src.sampler : 'auto',
    scheduler: SCHEDULERS.includes(src.scheduler) ? src.scheduler : 'auto',
    backend,
    device: String(src.device ?? ''),
    width: String(src.width ?? 512),
    height: String(src.height ?? 512),
    steps: String(src.steps ?? 20),
    cfg_scale: String(src.cfg_scale ?? 7),
    seed: String(src.seed ?? -1),
    apply_after_manual: Boolean(src.apply_after_manual),
    apply_after_scheduled: src.apply_after_scheduled !== false,
    wallpaper_target: WALLPAPER_TARGETS.includes(src.wallpaper_target) ? src.wallpaper_target : 'desktop',
    auto_fit_desktop: src.auto_fit_desktop !== false,
    upscale_to_desktop: Boolean(src.upscale_to_desktop),
    wallpaper_fit: FITS.includes(src.wallpaper_fit) ? src.wallpaper_fit : 'fill',
    wallpaper_monitor: String(src.wallpaper_monitor ?? ''),
    rotation_enabled: Boolean(src.rotation_enabled),
    rotation_interval_minutes: String(src.rotation_interval_minutes ?? 30),
    quiet_mode: Boolean(src.quiet_mode),
    cpu_threads: Number(src.cpu_threads) > 0 ? String(src.cpu_threads) : '',
    cpu_cores: String(src.cpu_cores ?? ''),
    low_priority: Boolean(src.low_priority),
    quiet_low_priority: src.quiet_low_priority !== false,
    quiet_threads: String(src.quiet_threads ?? 1),
    quiet_memory_limit_mb: String(src.quiet_memory_limit_mb ?? 2048),
    quiet_gpu_limit_mb: String(src.quiet_gpu_limit_mb ?? 0),
    idle_generation_enabled: Boolean(src.idle_generation_enabled),
    idle_cpu_below: String(src.idle_cpu_below ?? 20),
    idle_gpu_below: cpuBackend ? '0' : String(src.idle_gpu_below ?? 20),
    idle_minutes: String(src.idle_minutes ?? 10),
    idle_min_free_ram_mb: String(src.idle_min_free_ram_mb ?? 1024),
    pause_on_battery: src.pause_on_battery !== false,
    lock_generation_enabled: Boolean(src.lock_generation_enabled),
    away_minutes: String(src.away_minutes ?? 5),
    preempt_enabled: src.preempt_enabled !== false,
    preempt_on_user_activity: src.preempt_on_user_activity !== false,
    preempt_max_cpu_percent: String(src.preempt_max_cpu_percent ?? 35),
    preempt_max_gpu_percent: cpuBackend ? '0' : String(src.preempt_max_gpu_percent ?? 35),
    preempt_min_free_ram_mb: String(src.preempt_min_free_ram_mb ?? 1024),
    preempt_critical_free_ram_mb: String(src.preempt_critical_free_ram_mb ?? 512),
    history_limit: String(src.history_limit ?? 0),
    vae_path: String(src.vae_path ?? ''),
    models_dir: String(src.models_dir ?? '').trim(),
    loras_dir: String(src.loras_dir ?? '').trim(),
    images_dir: String(src.images_dir ?? '').trim(),
    hemisphere: HEMISPHERES.includes(src.hemisphere) ? src.hemisphere : 'north',
    season_override: SEASONS.includes(src.season_override) ? src.season_override : 'auto',
  };
}

function rawInt(raw, empty) {
  const text = String(raw ?? '').trim();
  if (text === '') return empty;
  return parseIntStrict(text);
}

function rawNum(raw, empty) {
  const text = String(raw ?? '').trim();
  if (text === '') return empty;
  return parseNum(text);
}

/** True when the backend selection is explicitly CPU (GPU checks are unavailable). */
function isCpuBackendValue(raw) {
  return String(raw || 'auto').trim().toLowerCase() === 'cpu';
}

/** Converts the raw editable form into the Settings subset edited on this page. */
function serializeSource(f) {
  const src = f || {};
  const cpuBackend = isCpuBackendValue(src.backend);
  return {
    language: src.language,
    notifications_enabled: Boolean(src.notifications_enabled),
    close_to_tray: Boolean(src.close_to_tray),
    theme: src.theme,
    default_model_id: String(src.default_model_id || ''),
    copy_imports_to_library: Boolean(src.copy_imports_to_library),
    default_loras: (src.default_loras || []).map((e) => {
      const raw = String(e && e.weight !== undefined ? e.weight : '').trim();
      return {
        lora_id: String((e && e.lora_id) || ''),
        path: String((e && e.path) || ''),
        weight: raw === '' ? 1.0 : parseNum(raw),
      };
    }),
    prompt: String(src.prompt ?? '').trim(),
    negative_prompt: String(src.negative_prompt ?? '').trim(),
    sampler: src.sampler,
    scheduler: src.scheduler,
    backend: src.backend,
    device: String(src.device ?? '').trim(),
    width: rawInt(src.width, NaN),
    height: rawInt(src.height, NaN),
    steps: rawInt(src.steps, NaN),
    cfg_scale: rawNum(src.cfg_scale, NaN),
    seed: rawInt(src.seed, -1),
    apply_after_manual: Boolean(src.apply_after_manual),
    apply_after_scheduled: Boolean(src.apply_after_scheduled),
    wallpaper_target: WALLPAPER_TARGETS.includes(src.wallpaper_target) ? src.wallpaper_target : 'desktop',
    auto_fit_desktop: Boolean(src.auto_fit_desktop),
    upscale_to_desktop: Boolean(src.upscale_to_desktop),
    wallpaper_fit: src.wallpaper_fit,
    wallpaper_monitor: String(src.wallpaper_monitor ?? ''),
    rotation_enabled: Boolean(src.rotation_enabled),
    rotation_interval_minutes: rawInt(src.rotation_interval_minutes, NaN),
    quiet_mode: Boolean(src.quiet_mode),
    cpu_threads: rawInt(src.cpu_threads, 0),
    cpu_cores: String(src.cpu_cores ?? '').trim(),
    low_priority: Boolean(src.low_priority),
    quiet_low_priority: Boolean(src.quiet_low_priority),
    quiet_threads: rawInt(src.quiet_threads, NaN),
    quiet_memory_limit_mb: rawInt(src.quiet_memory_limit_mb, NaN),
    quiet_gpu_limit_mb: rawInt(src.quiet_gpu_limit_mb, 0),
    idle_generation_enabled: Boolean(src.idle_generation_enabled),
    idle_cpu_below: rawNum(src.idle_cpu_below, NaN),
    idle_gpu_below: cpuBackend ? 0 : rawNum(src.idle_gpu_below, NaN),
    idle_minutes: rawInt(src.idle_minutes, NaN),
    idle_min_free_ram_mb: rawInt(src.idle_min_free_ram_mb, NaN),
    pause_on_battery: Boolean(src.pause_on_battery),
    lock_generation_enabled: Boolean(src.lock_generation_enabled),
    away_minutes: rawInt(src.away_minutes, NaN),
    preempt_enabled: Boolean(src.preempt_enabled),
    preempt_on_user_activity: Boolean(src.preempt_on_user_activity),
    preempt_max_cpu_percent: rawNum(src.preempt_max_cpu_percent, NaN),
    preempt_max_gpu_percent: cpuBackend ? 0 : rawNum(src.preempt_max_gpu_percent, NaN),
    preempt_min_free_ram_mb: rawInt(src.preempt_min_free_ram_mb, NaN),
    preempt_critical_free_ram_mb: rawInt(src.preempt_critical_free_ram_mb, NaN),
    history_limit: rawInt(src.history_limit, 0),
    vae_path: String(src.vae_path ?? '').trim(),
    models_dir: String(src.models_dir ?? '').trim(),
    loras_dir: String(src.loras_dir ?? '').trim(),
    images_dir: String(src.images_dir ?? '').trim(),
    hemisphere: src.hemisphere,
    season_override: src.season_override,
  };
}

/** Mirrors wallpaper-core `parse_core_mask`: comma separated `n` or `a-b`, 0..63. */
function validCoreMask(spec) {
  const text = String(spec ?? '').trim();
  if (text === '') return true;
  for (const raw of text.split(',')) {
    const part = raw.trim();
    if (part === '') return false;
    const m = /^(\d+)(?:\s*-\s*(\d+))?$/.exec(part);
    if (!m) return false;
    const a = Number(m[1]);
    const b = m[2] === undefined ? a : Number(m[2]);
    if (!Number.isInteger(a) || !Number.isInteger(b) || a > b || b > 63) return false;
  }
  return true;
}

function validateSource(f) {
  const errors = [];
  const cpuBackend = isCpuBackendValue(f.backend);
  const add = (field, msg) => errors.push({ field, cat: FIELD_CATEGORY[field] || 'general', msg });
  const intIn = (field, raw, min, max, msg, empty) => {
    const text = String(raw ?? '').trim();
    const n = text === '' && empty !== undefined ? empty : parseIntStrict(text);
    if (!Number.isInteger(n) || n < min || n > max) {
      add(field, msg);
      return false;
    }
    return true;
  };

  for (const [field, raw] of [['width', f.width], ['height', f.height]]) {
    const n = parseIntStrict(raw);
    if (!Number.isInteger(n) || n < 64 || n > 8192) { add(field, t('settings.errSizeRange')); continue; }
    if (n % 8 !== 0) add(field, t('settings.errSizeMul8'));
  }
  intIn('steps', f.steps, 1, 150, t('settings.errSteps'));

  const cfg = parseNum(f.cfg_scale);
  if (!Number.isFinite(cfg) || cfg < 0 || cfg > 30) add('cfg_scale', t('settings.errCfg'));

  const seedRaw = String(f.seed ?? '').trim();
  if (seedRaw !== '') {
    const seed = parseIntStrict(seedRaw);
    if (!Number.isSafeInteger(seed) || seed < -1) add('seed', t('settings.errSeed'));
  }

  intIn('cpu_threads', f.cpu_threads, 0, 256, t('settings.errCpuThreads'), 0);
  if (!validCoreMask(f.cpu_cores)) add('cpu_cores', t('settings.errCpuCores'));
  intIn('quiet_threads', f.quiet_threads, 1, 64, t('settings.errQuietThreads'));
  intIn('quiet_memory_limit_mb', f.quiet_memory_limit_mb, 512, 65536, t('settings.errQuietMemory'));
  intIn('quiet_gpu_limit_mb', f.quiet_gpu_limit_mb, 0, 65536, t('settings.errQuietGpu'), 0);
  intIn('rotation_interval_minutes', f.rotation_interval_minutes, 1, 43200, t('settings.errRotation'));
  intIn('away_minutes', f.away_minutes, 1, 240, t('settings.errAway'));

  const idleCpu = parseNum(f.idle_cpu_below);
  if (!Number.isFinite(idleCpu) || idleCpu < 0 || idleCpu > 100) add('idle_cpu_below', t('settings.errIdleCpu'));
  if (!cpuBackend) {
    const idleGpu = parseNum(f.idle_gpu_below);
    if (!Number.isFinite(idleGpu) || idleGpu < 0 || idleGpu > 100) add('idle_gpu_below', t('settings.errIdleGpu'));
  }
  intIn('idle_minutes', f.idle_minutes, 1, 240, t('settings.errIdleMinutes'));
  intIn('idle_min_free_ram_mb', f.idle_min_free_ram_mb, 0, 1000000, t('settings.errIdleRam'));

  const preemptCpu = parseNum(f.preempt_max_cpu_percent);
  if (!Number.isFinite(preemptCpu) || preemptCpu < 0 || preemptCpu > 100) add('preempt_max_cpu_percent', t('settings.errPreemptCpu'));
  if (!cpuBackend) {
    const preemptGpu = parseNum(f.preempt_max_gpu_percent);
    if (!Number.isFinite(preemptGpu) || preemptGpu < 0 || preemptGpu > 100) add('preempt_max_gpu_percent', t('settings.errPreemptGpu'));
  }
  intIn('preempt_min_free_ram_mb', f.preempt_min_free_ram_mb, 0, 1000000, t('settings.errPreemptRam'));
  intIn('preempt_critical_free_ram_mb', f.preempt_critical_free_ram_mb, 0, 1000000, t('settings.errPreemptCriticalRam'));
  intIn('history_limit', f.history_limit, 0, 100000, t('settings.errHistory'), 0);

  for (const msg of loraIssues(f)) add('default_loras', msg);
  return { ok: errors.length === 0, errors };
}

/** Live validation messages for the default LoRA adapters (shared with the inline error box). */
function loraIssues(f) {
  const out = [];
  const list = (f && f.default_loras) || [];
  if (list.length > MAX_LORAS) out.push(t('settings.errLoraCount'));
  for (const e of list) {
    if (loraWeightIssue(e)) out.push(t('settings.errLoraWeightNamed', { name: loraDisplayName(e) }));
  }
  return out;
}

function spanMinutes(mins) {
  const m = Math.max(1, Math.round(Number(mins) || 0));
  const d = Math.floor(m / 1440);
  const h = Math.floor((m % 1440) / 60);
  const mm = m % 60;
  const parts = [];
  if (d > 0) parts.push(`${d} ${t('settings.unitDayShort')}`);
  if (h > 0) parts.push(`${h} ${t('settings.unitHourShort')}`);
  if (mm > 0 && d === 0) parts.push(`${mm} ${t('settings.unitMinShort')}`);
  return parts.join(' ');
}

/* ----------------------------- Select options ----------------------------- */
function languageOptions() {
  return [
    { value: 'auto', label: t('settings.langAuto'), hint: t('settings.langAutoHint'), icon: 'languages' },
    { value: 'en', label: 'English' },
    { value: 'ru', label: 'Русский' },
  ];
}

function modelOption(m, group) {
  const meta = [m.family, fmtBytes(m.size_bytes)].filter(Boolean).join(' · ');
  return {
    value: m.id,
    label: m.file_name || m.id,
    hint: meta || undefined,
    badge: m.status === 'ready' ? undefined : statusLabel(m.status),
    group,
  };
}

function modelOptions(curValue) {
  const models = getState().models || [];
  const cur = curValue || '';
  const opts = [{ value: '', label: t('settings.autoOption'), hint: t('settings.autoOptionHint'), icon: 'sparkles' }];
  for (const m of models) if (m.status === 'ready') opts.push(modelOption(m, t('settings.groupReady')));
  for (const m of models) if (m.status !== 'ready' && m.id === cur) opts.push(modelOption(m, t('settings.groupOther')));
  if (cur && !models.some((m) => m.id === cur)) {
    opts.push({ value: cur, label: t('settings.unknownModel'), hint: cur, badge: statusLabel('missing'), group: t('settings.groupOther') });
  }
  return opts;
}

function samplerOptions() {
  return [
    { value: 'auto', label: t('settings.backendAuto'), hint: t('settings.samplerHint'), icon: 'sparkles' },
    ...SAMPLERS.map((s) => ({ value: s, label: s })),
  ];
}

function schedulerOptions() {
  return [
    { value: 'auto', label: t('settings.backendAuto'), hint: t('settings.schedulerHint'), icon: 'sparkles' },
    ...SCHEDULERS.map((s) => ({ value: s, label: s })),
  ];
}

function backendOptions() {
  return [
    { value: 'auto', label: t('settings.backendAuto'), hint: t('settings.backendAutoHint'), icon: 'sparkles' },
    { value: 'cpu', label: 'CPU', hint: t('settings.backendCpuHint'), icon: 'cpu' },
    { value: 'cuda', label: 'CUDA', hint: t('settings.backendCudaHint'), icon: 'zap' },
    { value: 'vulkan', label: 'Vulkan', hint: t('settings.backendVulkanHint'), icon: 'gauge' },
  ];
}

function deviceOptions(curValue) {
  const devices = getState().devices || [];
  const cur = curValue || '';
  const opts = [{ value: '', label: t('settings.deviceAuto'), hint: t('settings.deviceAutoHint'), icon: 'cpu' }];
  for (const d of devices) {
    const avail = d.available !== false;
    const parts = [];
    if (d.backend) parts.push(String(d.backend).toUpperCase());
    if (d.free_bytes) parts.push(t('settings.deviceFree', { mem: fmtBytes(d.free_bytes) }));
    if (!avail) parts.push(d.unavailable_reason || statusLabel('unavailable'));
    opts.push({
      value: d.id,
      label: d.name || d.id,
      hint: parts.join(' · ') || undefined,
      icon: 'cpu',
      badge: avail ? undefined : statusLabel('unavailable'),
      disabled: !avail,
    });
  }
  if (cur && !devices.some((d) => d.id === cur)) {
    opts.push({ value: cur, label: cur, hint: t('settings.deviceMissing'), badge: statusLabel('missing') });
  }
  return opts;
}

function fitOptions() {
  return FITS.map((v) => {
    const cap = `${v[0].toUpperCase()}${v.slice(1)}`;
    return { value: v, label: t(`settings.fit${cap}`), hint: t(`settings.fit${cap}Hint`) };
  });
}

function wallpaperTargetOptions() {
  return [
    { value: 'desktop', label: t('settings.targetDesktop'), hint: t('settings.targetDesktopHint'), icon: 'monitor' },
    { value: 'lock', label: t('settings.targetLock'), hint: t('settings.targetLockHint'), icon: 'lock' },
    { value: 'both', label: t('settings.targetBoth'), hint: t('settings.targetBothHint'), icon: 'monitor' },
  ];
}

function monitorOptions(curValue) {
  const monitors = getState().monitors || [];
  const cur = curValue || '';
  const opts = [{ value: '', label: t('settings.monitorAuto'), hint: t('settings.monitorAutoHint'), icon: 'monitor' }];
  for (const m of monitors) {
    opts.push({
      value: m.id,
      label: m.name || m.id,
      hint: `${m.width || '?'}×${m.height || '?'}`,
      icon: 'monitor',
      badge: m.primary ? t('settings.monitorPrimary') : undefined,
    });
  }
  if (cur && !monitors.some((m) => m.id === cur)) {
    opts.push({ value: cur, label: cur, hint: t('settings.monitorMissing'), badge: statusLabel('missing') });
  }
  return opts;
}

function hemisphereOptions() {
  return [
    { value: 'north', label: t('settings.north'), hint: t('settings.northHint') },
    { value: 'south', label: t('settings.south'), hint: t('settings.southHint') },
  ];
}

/** Localized lowercase season name for parenthetical labels like «Авто (зима)». */
function seasonNameLower(season) {
  return String(t(`common.season.${season}`)).toLowerCase();
}

/** Label for the Auto option with the currently effective season, e.g. "Auto (winter)". */
function seasonAutoLabel(hemisphere = 'north', now = new Date()) {
  return t('common.season.autoWith', { season: seasonNameLower(effectiveSeason(hemisphere, now)) });
}

/** Hint naming the currently effective season for the selected hemisphere. */
function seasonHintText(hemisphere = 'north', now = new Date()) {
  const season = seasonNameLower(effectiveSeason(hemisphere, now));
  return `${t('settings.seasonHint')} ${t('settings.seasonHintNow', { season })}`;
}

function seasonOptions(hemisphere = 'north', now = new Date()) {
  return SEASONS.map((s) => ({
    value: s,
    label: s === 'auto' ? seasonAutoLabel(hemisphere, now) : t(`common.season.${s}`),
    hint: s === 'auto' ? seasonHintText(hemisphere, now) : t('settings.seasonForcedHint'),
  }));
}

function backendDisplay(value) {
  if (value === 'auto') return t('settings.backendAuto');
  if (value === 'cpu') return 'CPU';
  if (value === 'cuda') return 'CUDA';
  if (value === 'vulkan') return 'Vulkan';
  return String(value || '');
}

function deviceDisplay(curValue) {
  const id = curValue || '';
  if (!id) return t('settings.deviceAuto');
  const d = (getState().devices || []).find((x) => x.id === id);
  return d ? (d.name || d.id) : id;
}

function samplingMeta(f) {
  return t('settings.metaSampling', {
    steps: String(f?.steps ?? '').trim() || '—',
    cfg: String(f?.cfg_scale ?? '').trim() || '—',
  });
}

function sizeMeta(f) {
  return `${String(f?.width ?? '').trim() || '—'}×${String(f?.height ?? '').trim() || '—'}`;
}

function computeMeta(f) {
  return t('settings.metaCompute', { backend: backendDisplay(f?.backend), device: deviceDisplay(f?.device) });
}

/* ------------------------------ Change signatures ------------------------- */
function modelsSig() {
  return JSON.stringify((getState().models || []).map((m) => [
    m.id, m.file_name, m.path, m.size_bytes, m.family, m.status, m.message,
    (Array.isArray(m.loras) ? m.loras : []).map((l) => [l && l.lora_id, l && l.weight]),
  ]));
}
function lorasSig() {
  return JSON.stringify((getState().loras || []).map((l) => [l.id, l.name, l.file_name, l.path, l.size_bytes, l.status, l.message]));
}
function devicesSig() {
  return JSON.stringify(getState().devices || []);
}
function monitorsSig() {
  return JSON.stringify(getState().monitors || []);
}

/* ==========================================================================
   Page module
   ========================================================================== */
export default {
  icon: 'settings-2',
  titleKey: 'common.nav.settings',

  mount(root, params = {}) {
    root.innerHTML = `<div class="page-root settings-page"><div class="set-shell" data-shell></div></div>`;
    const pageRoot = root.querySelector('.page-root');
    const shell = pageRoot.querySelector('[data-shell]');

    /* ------------------------------ State ---------------------------------- */
    let paneEl = null;
    let navEl = null;
    let catHeadEl = null;
    let savebarEl = null;
    let destroyed = false;
    let saving = false;
    let unsub = null;

    let form = formFromSettings(getState().settings || {});
    let activeTab = normalizeTab(readSession('settingsTab', 'general'));
    if (params && typeof params.tab === 'string') activeTab = normalizeTab(params.tab);

    let fieldErrors = {};
    let importModelBusy = false;
    let probeBusyId = null;
    let removeModelBusyId = null;
    let modelLorasHandle = null;
    let importLoraBusy = false;
    let removeLoraBusyId = null;
    let selectRefs = {};
    const openState = {};
    let lastDirty = false;
    let lastSaveUiKey = '';
    const lastSigs = { models: '', loras: '', devices: '', monitors: '', aboutVersion: '' };
    // Application update state lives in the GUI backend; this page only polls
    // it while a check or a download is running.
    let updateState = null;
    let updatePoll = null;
    let updateAction = '';
    let updateInstallResult = null;
    let updateInstallStarted = false;
    let updateInstallMode = '';
    let updateActionError = '';

    /* --------------------------- Small HTML helpers ------------------------- */
    function normalizeTab(id) {
      return CATEGORIES.some((c) => c.id === id) ? id : 'general';
    }

    function cap(id) {
      return `${id[0].toUpperCase()}${id.slice(1)}`;
    }

    function aboutVersion() {
      const s = getState();
      return String((s.boot && s.boot.version) || (s.status && s.status.version) || '');
    }

    function fieldErrorEl(field) {
      return `<div class="field-error set-field-error" data-err="${esc(field)}">${esc(fieldErrors[field] || '')}</div>`;
    }

    function switchRow(name, { label, hint = '', tip = '', checked = null }) {
      const on = checked === null ? Boolean(form[name]) : checked;
      return `
        <div class="set-row set-row-toggle" data-toggle-row="${esc(name)}">
          <div class="set-row-text">
            <div class="set-row-label"><span>${esc(label)}</span>${tip ? ui.infoTip(tip) : ''}</div>
            ${hint ? `<div class="set-row-hint">${esc(hint)}</div>` : ''}
          </div>
          <div class="set-row-control">${switchHtml(name, on, label)}</div>
        </div>`;
    }

    function numField({ field, label, value, hint = '', tip = '', unit = '', placeholder = '', inputmode = 'numeric', inputClass = '', disabled = false }) {
      const msg = fieldErrors[field] || '';
      const id = `set-f-${field}`;
      return `
        <div class="field">
          <label class="field-label" for="${esc(id)}"><span>${esc(label)}</span>${tip ? ui.infoTip(tip) : ''}</label>
          <div class="${unit ? 'set-unit-input' : ''}">
            <input id="${esc(id)}" class="input${inputClass ? ` ${esc(inputClass)}` : ''}${msg ? ' is-invalid' : ''}" type="text" inputmode="${esc(inputmode)}" autocomplete="off" spellcheck="false" data-field="${esc(field)}" value="${esc(value ?? '')}" placeholder="${esc(placeholder)}"${disabled ? ' disabled' : ''}${msg ? ' aria-invalid="true"' : ''}>
            ${unit ? `<span class="set-unit">${esc(unit)}</span>` : ''}
          </div>
          ${hint ? `<div class="field-hint" data-field-hint="${esc(field)}">${esc(hint)}</div>` : ''}
          ${fieldErrorEl(field)}
        </div>`;
    }

    function selectField(name, { label, hint = '', tip = '' }) {
      return `
        <div class="field">
          <div class="field-label"><span>${esc(label)}</span>${tip ? ui.infoTip(tip) : ''}</div>
          <div class="set-select-host" data-select-host="${esc(name)}"></div>
          ${hint ? `<div class="field-hint" data-field-hint="${esc(name)}">${esc(hint)}</div>` : ''}
        </div>`;
    }

    function selectRow(name, { label, hint = '', tip = '' }) {
      return `
        <div class="set-row set-row-static set-row-select-row">
          <div class="set-row-text">
            <div class="set-row-label"><span>${esc(label)}</span>${tip ? ui.infoTip(tip) : ''}</div>
            ${hint ? `<div class="set-row-hint">${esc(hint)}</div>` : ''}
          </div>
          <div class="set-row-control"><div class="set-row-select" data-select-host="${esc(name)}"></div></div>
        </div>`;
    }

    function isCollapseOpen(tab, key) {
      const k = `${tab}:${key}`;
      if (!(k in openState)) openState[k] = Boolean(COLLAPSE_DEFAULTS[tab] && COLLAPSE_DEFAULTS[tab][key]);
      return openState[k];
    }

    function collapseHtml({ tab, key, title, sub = '', meta = '', body }) {
      const open = isCollapseOpen(tab, key);
      return `
        <section class="set-collapse${open ? ' is-open' : ''}" data-collapse="${esc(tab)}:${esc(key)}">
          <button type="button" class="set-collapse-head" data-act="toggle-collapse" data-collapse-tab="${esc(tab)}" data-collapse-key="${esc(key)}" aria-expanded="${open}">
            <span class="set-collapse-chevron">${icon('chevron-down', 15)}</span>
            <span class="set-collapse-titles">
              <span class="set-collapse-title">${esc(title)}</span>
              ${sub ? `<span class="set-collapse-sub">${esc(sub)}</span>` : ''}
            </span>
            ${meta ? `<span class="set-collapse-meta">${esc(meta)}</span>` : ''}
          </button>
          <div class="set-collapse-body"><div class="set-collapse-clip"><div class="set-collapse-content">${body}</div></div></div>
        </section>`;
    }

    function mockInner() {
      return `
        <span class="set-mock-top"><span class="set-mock-dot"></span><span class="set-mock-bar short"></span><span class="set-mock-bar"></span></span>
        <span class="set-mock-body">
          <span class="set-mock-side"><span class="set-mock-line"></span><span class="set-mock-line"></span><span class="set-mock-line"></span></span>
          <span class="set-mock-card">
            <span class="set-mock-line strong w40"></span>
            <span class="set-mock-art"></span>
            <span class="set-mock-line w60"></span>
            <span class="set-mock-btn"></span>
          </span>
        </span>`;
    }

    function themeMock(value) {
      if (value === 'system') {
        return `<span class="set-mock is-split"><span class="set-mock-half light">${mockInner()}</span><span class="set-mock-half dark">${mockInner()}</span><span class="set-mock-split-line"></span></span>`;
      }
      const dark = DARK_MOCKS.has(value) ? ' is-dark' : '';
      const mockTheme = value === 'light' ? '' : ` data-mock-theme="${esc(value)}"`;
      return `<span class="set-mock${dark}"${mockTheme}>${mockInner()}</span>`;
    }

    function themeCard(value) {
      const on = form.theme === value;
      return `
        <button type="button" class="set-theme-card${on ? ' active' : ''}" role="radio" aria-checked="${on}" tabindex="${on ? '0' : '-1'}" data-act="theme" data-theme-opt="${esc(value)}">
          <span class="set-theme-preview">${themeMock(value)}</span>
          <span class="set-theme-foot">
            <span class="set-theme-radio">${icon('check', 11)}</span>
            <span class="set-theme-text">
              <span class="set-theme-name">${esc(t(`settings.${value}`))}</span>
              <span class="set-theme-desc">${esc(t(`settings.${value}Desc`))}</span>
            </span>
          </span>
        </button>`;
    }

    function importBusyHtml(text, hint) {
      return `
        <div class="set-import-busy" role="status" aria-live="polite">
          <div class="set-import-busy-text">${ui.spinner(15)}<span>${esc(text)}</span></div>
          <div class="bar bar-indeterminate"><i></i></div>
          ${hint ? `<div class="set-import-busy-hint">${esc(hint)}</div>` : ''}
        </div>`;
    }

    function storagePath(key) {
      const s = getState();
      const b = s.boot || {};
      if (key === 'dataDir') return b.dataDir || '';
      if (key === 'modelsDir') return s.modelsDir || b.modelsDir || '';
      if (key === 'lorasDir') return s.lorasDir || b.lorasDir || '';
      if (key === 'imagesDir') return b.imagesDir || s.imagesDir || '';
      if (key === 'logsDir') return b.logsDir || '';
      if (key === 'programDataDir') return b.programDataDir || '';
      return '';
    }

    function storageDirField(key) {
      return STORAGE_DIR_FIELDS[key] || '';
    }

    function storageDirCustom(key) {
      const field = storageDirField(key);
      return field ? String(form[field] ?? '').trim() : '';
    }

    function storageDisplayPath(key) {
      const custom = storageDirCustom(key);
      return custom || storagePath(key);
    }

    /* ------------------------------ Shell ---------------------------------- */
    function headerHtml() {
      return `
        <header class="set-head">
          <div class="set-head-titles">
            <h1 class="page-title">${esc(t('settings.title'))}</h1>
            <p class="page-sub">${esc(t('settings.subtitle'))}</p>
          </div>
          <div class="set-head-actions">
            <button type="button" class="btn btn-primary" data-act="save" data-head-save disabled>${icon('save', 15)}<span>${esc(t('common.action.save'))}</span></button>
          </div>
        </header>`;
    }

    function navHtml() {
      return `
        <nav class="set-nav" role="tablist" aria-orientation="vertical" aria-label="${esc(t('settings.navAria'))}" data-set-nav>
          ${CATEGORIES.map((c) => {
            const on = c.id === activeTab;
            return `<button type="button" class="set-nav-item${on ? ' active' : ''}" role="tab" id="set-tab-${c.id}" aria-selected="${on}" aria-controls="set-panel" tabindex="${on ? '0' : '-1'}" data-act="tab" data-tab="${c.id}">${icon(c.icon, 17)}<span class="set-nav-label">${esc(t(`settings.cat${cap(c.id)}`))}</span></button>`;
          }).join('')}
        </nav>`;
    }

    function savebarHtml() {
      return `
        <div class="set-savebar" data-savebar hidden>
          <div class="set-savebar-inner">
            <div class="set-savebar-status">
              <span class="set-savebar-dot" aria-hidden="true"></span>
              <span class="set-savebar-text">${esc(t('settings.unsaved'))}<span class="set-savebar-sub">${esc(t('settings.unsavedSub'))}</span></span>
            </div>
            <div class="set-savebar-actions">
              <button type="button" class="btn btn-ghost" data-act="reset">${icon('rotate-ccw', 15)}<span>${esc(t('common.action.reset'))}</span></button>
              <button type="button" class="btn btn-primary" data-act="save" data-bar-save>${icon('save', 15)}<span>${esc(t('common.action.save'))}</span></button>
            </div>
          </div>
        </div>`;
    }

    function renderShell() {
      closeSelects();
      shell.innerHTML = `
        ${headerHtml()}
        <div class="set-layout">
          ${navHtml()}
          <div class="set-content">
            <div class="set-cat-head" data-cat-head></div>
            <div class="set-pane" id="set-panel" role="tabpanel" aria-labelledby="set-tab-${activeTab}" data-pane></div>
            ${savebarHtml()}
          </div>
        </div>`;
      navEl = pageRoot.querySelector('[data-set-nav]');
      catHeadEl = pageRoot.querySelector('[data-cat-head]');
      paneEl = pageRoot.querySelector('[data-pane]');
      savebarEl = pageRoot.querySelector('[data-savebar]');
      lastSaveUiKey = '';
      renderCatHead();
      renderPane();
      updateSaveUi();
      navEl.addEventListener('wheel', onNavWheel, { passive: false });
      ensureActiveNavVisible(false);
    }

    function ensureActiveNavVisible(smooth = false) {
      if (!navEl) return;
      const btn = navEl.querySelector('.set-nav-item.active');
      if (!btn) return;
      const max = navEl.scrollWidth - navEl.clientWidth;
      if (max <= 1) return;
      const navRect = navEl.getBoundingClientRect();
      const btnRect = btn.getBoundingClientRect();
      const target = Math.max(0, Math.min(max, navEl.scrollLeft + (btnRect.left - navRect.left) - (navEl.clientWidth - btnRect.width) / 2));
      if (Math.abs(target - navEl.scrollLeft) < 2) return;
      const reduce = typeof window.matchMedia === 'function' && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
      if (smooth && !reduce && typeof navEl.scrollTo === 'function') {
        try { navEl.scrollTo({ left: target, behavior: 'smooth' }); return; } catch { /* fall back */ }
      }
      navEl.scrollLeft = target;
    }

    function onNavWheel(event) {
      if (!navEl) return;
      const max = navEl.scrollWidth - navEl.clientWidth;
      if (max <= 1 || event.ctrlKey) return;
      if (Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
      event.preventDefault();
      navEl.scrollLeft = Math.max(0, Math.min(max, navEl.scrollLeft + event.deltaY));
    }

    function onWindowResize() {
      ensureActiveNavVisible(false);
    }

    function renderCatHead() {
      if (!catHeadEl) return;
      const cat = CATEGORIES.find((c) => c.id === activeTab) || CATEGORIES[0];
      catHeadEl.innerHTML = `
        <div class="set-cat-icon">${icon(cat.icon, 20)}</div>
        <div class="set-cat-titles">
          <div class="set-cat-title">${esc(t(`settings.cat${cap(cat.id)}`))}</div>
          <div class="set-cat-sub">${esc(t(`settings.sub${cap(cat.id)}`))}</div>
        </div>`;
    }

    /* --------------------------- Tabs & pane -------------------------------- */
    function closeSelects() {
      for (const key of Object.keys(selectRefs)) {
        try { selectRefs[key]?.destroy?.(); } catch { /* ignore */ }
      }
      selectRefs = {};
    }

    function refreshTabData(tab) {
      if (!getState().connected) return;
      let task = null;
      if (tab === 'models') task = actions.refreshModels();
      else if (tab === 'loras') task = actions.refreshLoras();
      else if (tab === 'generation') task = actions.refreshDevices();
      else if (tab === 'wallpaper') task = actions.refreshMonitors();
      if (task && typeof task.catch === 'function') task.catch(() => {});
    }

    function switchTab(id, opts = {}) {
      const next = normalizeTab(id);
      if (next === activeTab && !opts.force) return;
      closeSelects();
      activeTab = next;
      persistSession('settingsTab', activeTab);
      if (!opts.keepErrors) fieldErrors = {};
      if (navEl) {
        navEl.querySelectorAll('.set-nav-item').forEach((btn) => {
          const on = btn.dataset.tab === activeTab;
          btn.classList.toggle('active', on);
          btn.setAttribute('aria-selected', on ? 'true' : 'false');
          btn.tabIndex = on ? 0 : -1;
        });
      }
      if (paneEl) paneEl.setAttribute('aria-labelledby', `set-tab-${activeTab}`);
      renderCatHead();
      renderPane();
      syncUpdatePoll();
      if (opts.scroll !== false) pageRoot.scrollTop = 0;
      ensureActiveNavVisible(true);
      refreshTabData(activeTab);
      if (opts.focus && navEl) {
        navEl.querySelector(`[data-tab="${activeTab}"]`)?.focus({ preventScroll: true });
      }
    }

    function renderCategoryHtml() {
      switch (activeTab) {
        case 'appearance': return renderAppearancePane();
        case 'models': return renderModelsPane();
        case 'loras': return renderLorasPane();
        case 'generation': return renderGenerationPane();
        case 'wallpaper': return renderWallpaperPane();
        case 'performance': return renderPerformancePane();
        case 'background': return renderBackgroundPane();
        case 'storage': return renderStoragePane();
        case 'advanced': return renderAdvancedPane();
        case 'about': return renderAboutPane();
        default: return renderGeneralPane();
      }
    }

    function renderPane() {
      if (!paneEl) return;
      closeSelects();
      paneEl.innerHTML = renderCategoryHtml();
      paneEl.classList.remove('set-pane');
      void paneEl.offsetWidth;
      paneEl.classList.add('set-pane');
      mountPaneSelects();
      afterPaneRender();
    }

    function mountSelect(name, config) {
      const host = paneEl?.querySelector(`[data-select-host="${name}"]`);
      if (!host) return null;
      const sel = createSelect({
        options: config.options,
        value: form[name] ?? '',
        onChange: (value) => {
          form[name] = value;
          clearFieldError(name);
          if (name === 'backend' || name === 'device') refreshGenerationMeta();
          if (name === 'backend') syncBackgroundGpuUi();
          if (name === 'hemisphere' || name === 'season_override') syncAdvancedMeta();
          if (name === 'default_model_id') renderModelsLib();
          afterChange();
        },
        searchPlaceholder: t('settings.searchPlaceholder'),
        emptyText: t('settings.noOptions'),
        ariaLabel: config.ariaLabel || '',
      });
      host.appendChild(sel.el);
      selectRefs[name] = sel;
      return sel;
    }

    function mountPaneSelects() {
      if (activeTab === 'general') {
        mountSelect('language', { options: languageOptions(), ariaLabel: t('settings.langLabel') });
      } else if (activeTab === 'models') {
        mountSelect('default_model_id', { options: modelOptions(form.default_model_id), ariaLabel: t('settings.defaultLabel') });
        lastSigs.models = modelsSig();
      } else if (activeTab === 'generation') {
        mountSelect('sampler', { options: samplerOptions(), ariaLabel: t('settings.sampler') });
        mountSelect('scheduler', { options: schedulerOptions(), ariaLabel: t('settings.scheduler') });
        mountSelect('backend', { options: backendOptions(), ariaLabel: t('settings.backend') });
        mountSelect('device', { options: deviceOptions(form.device), ariaLabel: t('settings.device') });
        lastSigs.devices = devicesSig();
      } else if (activeTab === 'wallpaper') {
        mountSelect('wallpaper_target', { options: wallpaperTargetOptions(), ariaLabel: t('settings.targetLabel') });
        mountSelect('wallpaper_fit', { options: fitOptions(), ariaLabel: t('settings.fitLabel') });
        mountSelect('wallpaper_monitor', { options: monitorOptions(form.wallpaper_monitor), ariaLabel: t('settings.monitorLabel') });
        lastSigs.monitors = monitorsSig();
      } else if (activeTab === 'advanced') {
        mountSelect('hemisphere', { options: hemisphereOptions(), ariaLabel: t('settings.hemisphere') });
        mountSelect('season_override', { options: seasonOptions(form.hemisphere), ariaLabel: t('settings.seasonOverride') });
      }
    }

    function afterPaneRender() {
      if (!paneEl) return;
      if (activeTab === 'models') {
        renderModelsLib();
      } else if (activeTab === 'loras') {
        lastSigs.loras = lorasSig();
        renderLorasLib();
        updateLoraErrorBox();
      } else if (activeTab === 'generation') {
        lastSigs.devices = devicesSig();
        refreshGenerationMeta();
      } else if (activeTab === 'wallpaper') {
        syncWallpaperDeps();
        updateRotationHint();
        lastSigs.monitors = monitorsSig();
      } else if (activeTab === 'performance') {
        refreshQuietMeta();
      } else if (activeTab === 'background') {
        syncBackgroundGpuUi();
      } else if (activeTab === 'advanced') {
        const http = paneEl.querySelector('[data-switch="http_api_enabled"]');
        if (http) http.disabled = true;
        syncVaeUi();
        syncAdvancedMeta();
      } else if (activeTab === 'about') {
        lastSigs.aboutVersion = aboutVersion();
        refreshUpdateState();
        syncUpdatePoll();
      }
    }

    /* --------------------------- Dirty & errors ----------------------------- */
    function isDirty() {
      const s = getState().settings;
      if (!form || !s) return false;
      return JSON.stringify(serializeSource(form)) !== JSON.stringify(serializeSource(formFromSettings(s)));
    }

    function buildNext() {
      const s = getState().settings || {};
      return { ...s, ...serializeSource(form) };
    }

    function afterChange() {
      updateSaveUi();
    }

    function updateSaveUi() {
      const dirty = isDirty();
      lastDirty = dirty;
      if (savebarEl) savebarEl.hidden = !dirty;
      const key = `${dirty}|${saving}`;
      if (key === lastSaveUiKey) return;
      lastSaveUiKey = key;
      const label = saving
        ? `${ui.spinner(14)}<span>${esc(t('common.action.saving'))}</span>`
        : `${icon('save', 15)}<span>${esc(t('common.action.save'))}</span>`;
      const headBtn = pageRoot.querySelector('[data-head-save]');
      if (headBtn) {
        headBtn.disabled = !dirty || saving;
        headBtn.setAttribute('aria-busy', saving ? 'true' : 'false');
        headBtn.innerHTML = label;
      }
      const barBtn = pageRoot.querySelector('[data-bar-save]');
      if (barBtn) {
        barBtn.disabled = saving;
        barBtn.setAttribute('aria-busy', saving ? 'true' : 'false');
        barBtn.innerHTML = label;
      }
      const resetBtn = pageRoot.querySelector('[data-act="reset"]');
      if (resetBtn) resetBtn.disabled = saving;
    }

    function clearFieldError(field) {
      if (!fieldErrors[field]) return;
      delete fieldErrors[field];
      const msgEl = paneEl?.querySelector(`[data-err="${field}"]`);
      if (msgEl) msgEl.textContent = '';
      const inp = paneEl?.querySelector(`[data-field="${field}"]`);
      if (inp) {
        inp.classList.remove('is-invalid');
        inp.removeAttribute('aria-invalid');
      }
    }

    function refreshGenerationMeta() {
      if (!paneEl) return;
      const set = (key, text) => {
        const el = paneEl.querySelector(`[data-collapse="generation:${key}"] .set-collapse-meta`);
        if (el) el.textContent = text;
      };
      set('sampling', samplingMeta(form));
      set('size', sizeMeta(form));
      set('compute', computeMeta(form));
    }

    /* --------------------------- Store subscription ------------------------- */
    function onStore(state, changed) {
      if (destroyed) return;
      if (changed.has('lang')) {
        renderShell();
        return;
      }
      if (changed.has('settings')) {
        const s = state.settings;
        if (!s) return;
        if (!lastDirty) {
          form = formFromSettings(s);
          fieldErrors = {};
          renderPane();
          updateSaveUi();
        } else {
          updateSaveUi();
        }
      }
      if (activeTab === 'storage' && (changed.has('models') || changed.has('modelsDir'))) refreshStorageRow('modelsDir');
      if (changed.has('models')) {
        const sig = modelsSig();
        if (sig !== lastSigs.models) {
          lastSigs.models = sig;
          if (activeTab === 'models') {
            if (selectRefs.default_model_id) selectRefs.default_model_id.setOptions(modelOptions(form.default_model_id), form.default_model_id);
            renderModelsLib();
          }
        }
      }
      if (activeTab === 'storage' && (changed.has('loras') || changed.has('lorasDir'))) refreshStorageRow('lorasDir');
      if (activeTab === 'storage' && changed.has('imagesDir')) refreshStorageRow('imagesDir');
      if (changed.has('loras')) {
        const sig = lorasSig();
        if (sig !== lastSigs.loras && activeTab === 'loras') renderPane();
      }
      if (changed.has('devices')) {
        const sig = devicesSig();
        if (sig !== lastSigs.devices && activeTab === 'generation' && selectRefs.device) {
          lastSigs.devices = sig;
          selectRefs.device.setOptions(deviceOptions(form.device), form.device);
          refreshGenerationMeta();
        }
      }
      if (changed.has('monitors')) {
        const sig = monitorsSig();
        if (sig !== lastSigs.monitors && activeTab === 'wallpaper' && selectRefs.wallpaper_monitor) {
          lastSigs.monitors = sig;
          selectRefs.wallpaper_monitor.setOptions(monitorOptions(form.wallpaper_monitor), form.wallpaper_monitor);
        }
      }
      if (changed.has('boot') && (activeTab === 'storage' || activeTab === 'about')) renderPane();
      if (changed.has('status') && activeTab === 'about') {
        const v = aboutVersion();
        if (v !== lastSigs.aboutVersion) renderPane();
      }
    }

    function destroy() {
      if (destroyed) return;
      destroyed = true;
      if (updatePoll) {
        clearInterval(updatePoll);
        updatePoll = null;
      }
      try { unsub?.(); } catch { /* ignore */ }
      if (modelLorasHandle && modelLorasHandle.isOpen) {
        try { modelLorasHandle.close(); } catch { /* ignore */ }
      }
      modelLorasHandle = null;
      window.removeEventListener('keydown', onGlobalKeydown, true);
      window.removeEventListener('resize', onWindowResize);
      if (navEl) {
        try { navEl.removeEventListener('wheel', onNavWheel); } catch { /* ignore */ }
      }
      closeSelects();
      const savedTheme = getState().settings?.theme || 'system';
      if (form && form.theme !== savedTheme) {
        try { actions.applyThemeSetting(savedTheme); } catch { /* ignore */ }
      }
    }

    function onNavigate(nextParams) {
      if (nextParams && typeof nextParams.tab === 'string') switchTab(nextParams.tab);
    }

    /* --------------------------- Category panes ----------------------------- */
    function renderGeneralPane() {
      return `
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.generalPrefs'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-rows">
              ${selectRow('language', { label: t('settings.langLabel'), hint: t('settings.langHint') })}
              ${switchRow('notifications_enabled', { label: t('settings.notifications'), hint: t('settings.notificationsHint') })}
              ${switchRow('close_to_tray', { label: t('settings.closeToTray'), hint: t('settings.closeToTrayHint') })}
            </div>
          </div>
        </section>
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.generalSetup'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-row set-row-static">
              <div class="set-row-text">
                <div class="set-row-label"><span>${esc(t('settings.setupRowLabel'))}</span></div>
                <div class="set-row-hint">${esc(t('settings.setupRowHint'))}</div>
              </div>
              <div class="set-row-control">
                <button type="button" class="btn btn-secondary" data-act="run-setup">${icon('rotate-ccw', 15)}<span>${esc(t('settings.setupBtn'))}</span></button>
              </div>
            </div>
          </div>
        </section>`;
    }

    function renderAppearancePane() {
      return `
        <section class="set-group">
          <div class="set-group-head">
            <div>
              <div class="set-group-title">${esc(t('settings.groupTheme'))}</div>
              <div class="set-group-sub">${esc(t('settings.groupThemeSub'))}</div>
            </div>
          </div>
          <div class="set-group-body">
            <div class="set-theme-grid" role="radiogroup" aria-label="${esc(t('settings.themeAria'))}" data-theme-group>
              ${THEMES.map(themeCard).join('')}
            </div>
            <div class="set-note">${icon('info', 14)}<div>${esc(t('settings.previewNote'))}</div></div>
          </div>
        </section>`;
    }

    function renderModelsPane() {
      return `
        <section class="set-group">
          <div class="set-group-head">
            <div>
              <div class="set-group-title">${esc(t('settings.groupDefault'))}</div>
              <div class="set-group-sub">${esc(t('settings.groupDefaultSub'))}</div>
            </div>
          </div>
          <div class="set-group-body">
            ${selectField('default_model_id', { label: t('settings.defaultLabel'), hint: t('settings.defaultHint'), tip: t('settings.defaultTip') })}
          </div>
        </section>
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.groupLibrary'))}</div>
              <div class="set-group-sub">${esc(t('settings.groupLibrarySub'))}</div>
            </div>
            <div class="set-group-tools">
              <button type="button" class="btn btn-ghost btn-sm" data-act="open-models-folder">${icon('folder-open', 14)}<span>${esc(t('settings.openFolder'))}</span></button>
              <button type="button" class="btn btn-secondary btn-sm" data-act="import-model">${icon('plus', 14)}<span>${esc(t('settings.import'))}</span></button>
            </div>
          </div>
          <div class="set-group-body flush">
            <div data-models-lib></div>
            <div class="set-rows set-lib-wrap">
              ${switchRow('copy_imports_to_library', { label: t('settings.copyImports'), hint: t('settings.copyImportsHint') })}
            </div>
          </div>
        </section>`;
    }

    function renderLorasPane() {
      const count = form.default_loras.length;
      return `
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title"><span>${esc(t('settings.loraDefaultTitle'))}</span><span class="set-lora-count${count >= MAX_LORAS ? ' is-full' : ''}" data-lora-count>${esc(t('settings.loraCounter', { count, max: MAX_LORAS }))}</span></div>
              <div class="set-group-sub">${esc(t('settings.loraDefaultSub'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-lora-errbox" data-lora-errbox></div>
            <div data-lora-default-list>${loraDefaultRowsHtml()}</div>
          </div>
        </section>
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.loraGroupLibrary'))}</div>
              <div class="set-group-sub">${esc(t('settings.loraGroupLibrarySub'))}</div>
            </div>
            <div class="set-group-tools">
              <button type="button" class="btn btn-ghost btn-sm" data-act="open-loras-folder">${icon('folder-open', 14)}<span>${esc(t('settings.loraOpenFolder'))}</span></button>
              <button type="button" class="btn btn-secondary btn-sm" data-act="import-lora">${icon('plus', 14)}<span>${esc(t('settings.loraImport'))}</span></button>
            </div>
          </div>
          <div class="set-group-body flush">
            <div data-loras-lib></div>
          </div>
        </section>`;
    }

    function renderGenerationPane() {
      const promptBody = `
        <div class="set-fields">
          <div class="field">
            <label class="field-label" for="set-f-prompt"><span>${esc(t('settings.prompt'))}</span>${ui.infoTip(t('settings.promptTip'))}</label>
            <textarea id="set-f-prompt" class="textarea" rows="4" data-field="prompt" placeholder="${esc(t('settings.promptPh'))}" spellcheck="false">${esc(form.prompt)}</textarea>
            <div class="field-hint">${esc(t('settings.promptHint'))}</div>
          </div>
          <div class="field">
            <label class="field-label" for="set-f-negative_prompt"><span>${esc(t('settings.negative'))}</span>${ui.infoTip(t('settings.negativeTip'))}</label>
            <textarea id="set-f-negative_prompt" class="textarea" rows="2" data-field="negative_prompt" placeholder="${esc(t('settings.negativePh'))}" spellcheck="false">${esc(form.negative_prompt)}</textarea>
            <div class="field-hint">${esc(t('settings.negativeHint'))}</div>
          </div>
        </div>`;
      const samplingBody = `
        <div class="set-fields">
          <div class="set-grid-3">
            ${numField({ field: 'steps', label: t('settings.steps'), value: form.steps, hint: t('settings.stepsHint'), tip: t('settings.stepsTip') })}
            ${numField({ field: 'cfg_scale', label: t('settings.cfg'), value: form.cfg_scale, hint: t('settings.cfgHint'), tip: t('settings.cfgTip'), inputmode: 'decimal' })}
            ${numField({ field: 'seed', label: t('settings.seed'), value: form.seed, hint: t('settings.seedHint'), tip: t('settings.seedTip') })}
          </div>
          <div class="set-grid-2">
            ${selectField('sampler', { label: t('settings.sampler'), hint: t('settings.samplerHint'), tip: t('settings.samplerTip') })}
            ${selectField('scheduler', { label: t('settings.scheduler'), hint: t('settings.schedulerHint'), tip: t('settings.schedulerTip') })}
          </div>
        </div>`;
      const sizeBody = `
        <div class="set-fields">
          <div class="set-quick-sizes">
            <span class="set-quick-label">${esc(t('settings.presets'))}</span>
            ${SIZE_PRESETS.map(([w, h]) => `<button type="button" class="set-quick-chip" data-act="size-preset" data-w="${w}" data-h="${h}">${w}×${h}</button>`).join('')}
          </div>
          <div class="set-grid-2">
            ${numField({ field: 'width', label: t('settings.width'), value: form.width })}
            ${numField({ field: 'height', label: t('settings.height'), value: form.height })}
          </div>
          <div class="set-inline-hint">${icon('info', 13)}<span>${esc(t('settings.sizeHint'))}</span></div>
        </div>`;
      const computeBody = `
        <div class="set-fields">
          ${selectField('backend', { label: t('settings.backend'), hint: t('settings.backendHint'), tip: t('settings.backendTip') })}
          ${selectField('device', { label: t('settings.device'), hint: t('settings.deviceHint'), tip: t('settings.deviceTip') })}
        </div>`;
      return `
        ${collapseHtml({ tab: 'generation', key: 'prompt', title: t('settings.prompt'), body: promptBody })}
        ${collapseHtml({ tab: 'generation', key: 'sampling', title: t('settings.samplingTitle'), sub: t('settings.samplingSub'), meta: samplingMeta(form), body: samplingBody })}
        ${collapseHtml({ tab: 'generation', key: 'size', title: t('settings.sizeTitle'), sub: t('settings.sizeSub'), meta: sizeMeta(form), body: sizeBody })}
        ${collapseHtml({ tab: 'generation', key: 'compute', title: t('settings.computeTitle'), sub: t('settings.computeSub'), meta: computeMeta(form), body: computeBody })}`;
    }

    function rotationHintText() {
      const n = parseIntStrict(form.rotation_interval_minutes);
      if (!Number.isInteger(n) || n < 1) return '';
      return t('settings.rotationEvery', { span: spanMinutes(n) });
    }

    function renderWallpaperPane() {
      const rotHint = rotationHintText();
      return `
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.applyGroup'))}</div>
              <div class="set-group-sub">${esc(t('settings.applyGroupSub'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-rows">
              ${selectRow('wallpaper_target', { label: t('settings.targetLabel'), hint: t('settings.targetHint') })}
              ${switchRow('apply_after_manual', { label: t('settings.applyManual'), hint: t('settings.applyManualHint') })}
              ${switchRow('apply_after_scheduled', { label: t('settings.applyScheduled'), hint: t('settings.applyScheduledHint') })}
              ${selectRow('wallpaper_fit', { label: t('settings.fitLabel'), hint: t('settings.fitHint') })}
              ${selectRow('wallpaper_monitor', { label: t('settings.monitorLabel'), hint: t('settings.monitorHint') })}
            </div>
          </div>
        </section>
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.fitGroup'))}</div>
              <div class="set-group-sub">${esc(t('settings.fitGroupSub'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-rows">
              ${switchRow('auto_fit_desktop', { label: t('settings.autoFit'), hint: t('settings.autoFitHint'), tip: t('settings.autoFitTip') })}
              ${switchRow('upscale_to_desktop', { label: t('settings.upscale'), hint: t('settings.upscaleHint'), tip: t('settings.upscaleTip') })}
            </div>
          </div>
        </section>
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.rotationGroup'))}</div>
              <div class="set-group-sub">${esc(t('settings.rotationGroupSub'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-rows">
              ${switchRow('rotation_enabled', { label: t('settings.rotationEnabled'), hint: t('settings.rotationEnabledHint') })}
            </div>
            <div class="set-pad">
              <div class="set-fields">
                ${numField({ field: 'rotation_interval_minutes', label: t('settings.rotationInterval'), value: form.rotation_interval_minutes, hint: t('settings.rotationIntervalHint'), tip: t('settings.rotationIntervalTip'), unit: t('settings.unitMinShort') })}
                <div class="set-inline-hint" data-rotation-hint${rotHint ? '' : ' hidden'}>${icon('clock', 13)}<span>${esc(rotHint)}</span></div>
              </div>
            </div>
          </div>
        </section>`;
    }

    function quietMetaText() {
      const th = String(form.quiet_threads ?? '').trim() || '—';
      const mem = String(form.quiet_memory_limit_mb ?? '').trim() || '—';
      return t('settings.metaQuiet', { threads: th, mem });
    }

    function renderPerformancePane() {
      const quietBody = `
        <div class="set-grid-3">
          ${numField({ field: 'quiet_threads', label: t('settings.quietThreads'), value: form.quiet_threads, hint: t('settings.quietThreadsHint'), tip: t('settings.quietThreadsTip'), unit: t('settings.unitThreads') })}
          ${numField({ field: 'quiet_memory_limit_mb', label: t('settings.quietMemory'), value: form.quiet_memory_limit_mb, hint: t('settings.quietMemoryHint'), tip: t('settings.quietMemoryTip'), unit: 'MB' })}
          ${numField({ field: 'quiet_gpu_limit_mb', label: t('settings.quietGpu'), value: form.quiet_gpu_limit_mb, hint: t('settings.quietGpuHint'), tip: t('settings.quietGpuTip'), unit: 'MB' })}
        </div>`;
      return `
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.processorGroup'))}</div>
              <div class="set-group-sub">${esc(t('settings.processorGroupSub'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-rows">
              ${switchRow('low_priority', { label: t('settings.lowPriority'), hint: t('settings.lowPriorityHint') })}
            </div>
            <div class="set-pad">
              <div class="set-fields">
                ${numField({ field: 'cpu_threads', label: t('settings.cpuThreads'), value: form.cpu_threads, hint: t('settings.cpuThreadsHint'), tip: t('settings.cpuThreadsTip'), unit: t('settings.unitThreads'), placeholder: t('settings.cpuThreadsPh') })}
                ${numField({ field: 'cpu_cores', label: t('settings.cpuCores'), value: form.cpu_cores, hint: t('settings.cpuCoresHint'), tip: t('settings.cpuCoresTip'), placeholder: t('settings.cpuCoresPh'), inputClass: 'set-mono' })}
              </div>
            </div>
          </div>
        </section>
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.quietTitle'))}</div>
              <div class="set-group-sub">${esc(t('settings.quietSub'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-rows">
              ${switchRow('quiet_mode', { label: t('settings.quietMode'), hint: t('settings.quietModeHint') })}
              ${switchRow('quiet_low_priority', { label: t('settings.quietLowPriority'), hint: t('settings.quietLowPriorityHint') })}
            </div>
          </div>
        </section>
        ${collapseHtml({ tab: 'performance', key: 'quietLimits', title: t('settings.quietLimitsTitle'), sub: t('settings.quietLimitsSub'), meta: quietMetaText(), body: quietBody })}`;
    }

    function isCpuBackendSelected() {
      return isCpuBackendValue(form.backend);
    }

    /** GPU checks are unavailable on the CPU backend: disable inputs, zero them and explain why. */
    function syncBackgroundGpuUi() {
      const cpu = isCpuBackendSelected();
      // Keep form state consistent with validateSource/serializeSource even when
      // the generation tab (where backend is chosen) is the visible tab.
      const zeroFields = ['idle_gpu_below', 'preempt_max_gpu_percent'];
      if (cpu) {
        for (const field of zeroFields) {
          form[field] = '0';
          clearFieldError(field);
        }
      }
      if (!paneEl || activeTab !== 'background') return;
      const sync = (field, normalKey, cpuKey) => {
        const inp = paneEl.querySelector(`[data-field="${field}"]`);
        if (inp) {
          inp.disabled = cpu;
          if (cpu) inp.value = '0';
        }
        const hint = paneEl.querySelector(`[data-field-hint="${field}"]`);
        if (hint) hint.textContent = t(cpu ? cpuKey : normalKey);
      };
      sync('idle_gpu_below', 'settings.idleGpuHint', 'settings.idleGpuCpuHint');
      sync('preempt_max_gpu_percent', 'settings.preemptGpuHint', 'settings.preemptGpuCpuHint');
    }

    function renderBackgroundPane() {
      const cpuBackend = isCpuBackendSelected();
      return `
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.idleGroup'))}</div>
              <div class="set-group-sub">${esc(t('settings.idleGroupSub'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-rows">
              ${switchRow('idle_generation_enabled', { label: t('settings.idleEnabled'), hint: t('settings.idleEnabledHint') })}
            </div>
            <div class="set-pad">
              <div class="set-grid-2">
                ${numField({ field: 'idle_cpu_below', label: t('settings.idleCpu'), value: form.idle_cpu_below, hint: t('settings.idleCpuHint'), tip: t('settings.idleCpuTip'), unit: '%', inputmode: 'decimal' })}
                ${numField({ field: 'idle_gpu_below', label: t('settings.idleGpu'), value: form.idle_gpu_below, hint: t(cpuBackend ? 'settings.idleGpuCpuHint' : 'settings.idleGpuHint'), tip: t('settings.idleGpuTip'), unit: '%', inputmode: 'decimal', disabled: cpuBackend })}
              </div>
              <div class="set-grid-2">
                ${numField({ field: 'idle_minutes', label: t('settings.idleMinutes'), value: form.idle_minutes, hint: t('settings.idleMinutesHint'), tip: t('settings.idleMinutesTip'), unit: t('settings.unitMinShort') })}
                ${numField({ field: 'idle_min_free_ram_mb', label: t('settings.idleRam'), value: form.idle_min_free_ram_mb, hint: t('settings.idleRamHint'), tip: t('settings.idleRamTip'), unit: 'MB' })}
              </div>
            </div>
            <div class="set-rows">
              ${switchRow('lock_generation_enabled', { label: t('settings.lockEnabled'), hint: t('settings.lockEnabledHint'), tip: t('settings.lockEnabledTip') })}
            </div>
          </div>
        </section>
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.powerGroup'))}</div>
              <div class="set-group-sub">${esc(t('settings.powerGroupSub'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-rows">
              ${switchRow('pause_on_battery', { label: t('settings.pauseBattery'), hint: t('settings.pauseBatteryHint') })}
            </div>
            <div class="set-pad">
              <div class="set-fields">
                ${numField({ field: 'away_minutes', label: t('settings.awayMinutes'), value: form.away_minutes, hint: t('settings.awayMinutesHint'), tip: t('settings.awayMinutesTip'), unit: t('settings.unitMinShort') })}
              </div>
            </div>
          </div>
        </section>
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.preemptGroup'))}</div>
              <div class="set-group-sub">${esc(t('settings.preemptGroupSub'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-rows">
              ${switchRow('preempt_enabled', { label: t('settings.preemptEnabled'), hint: t('settings.preemptEnabledHint') })}
              ${switchRow('preempt_on_user_activity', { label: t('settings.preemptUserActivity'), hint: t('settings.preemptUserActivityHint') })}
            </div>
            <div class="set-pad">
              <div class="set-grid-2">
                ${numField({ field: 'preempt_max_cpu_percent', label: t('settings.preemptCpu'), value: form.preempt_max_cpu_percent, hint: t('settings.preemptCpuHint'), unit: '%', inputmode: 'decimal' })}
                ${numField({ field: 'preempt_max_gpu_percent', label: t('settings.preemptGpu'), value: form.preempt_max_gpu_percent, hint: t(cpuBackend ? 'settings.preemptGpuCpuHint' : 'settings.preemptGpuHint'), unit: '%', inputmode: 'decimal', disabled: cpuBackend })}
              </div>
              <div class="set-grid-2">
                ${numField({ field: 'preempt_min_free_ram_mb', label: t('settings.preemptRam'), value: form.preempt_min_free_ram_mb, hint: t('settings.preemptRamHint'), unit: 'MB' })}
                ${numField({ field: 'preempt_critical_free_ram_mb', label: t('settings.preemptCriticalRam'), value: form.preempt_critical_free_ram_mb, hint: t('settings.preemptCriticalRamHint'), unit: 'MB' })}
              </div>
            </div>
          </div>
        </section>`;
    }

    function storageRowHtml(key) {
      const field = storageDirField(key);
      const custom = field ? storageDirCustom(key) : '';
      const showCustom = Boolean(field && custom);
      const path = storageDisplayPath(key);
      const label = t(`settings.${key}`);
      const badge = field
        ? `<span class="badge ${showCustom ? 'badge-accent' : 'badge-outline'} set-path-badge">${esc(t(showCustom ? 'settings.folderCustom' : 'settings.folderDefault'))}</span>`
        : '';
      const hintKey = key === 'imagesDir'
        ? (showCustom ? 'settings.imagesDirCustomHint' : 'settings.imagesDirDefaultHint')
        : (showCustom ? 'settings.folderCustomHint' : 'settings.folderDefaultHint');
      const hint = field
        ? `<span class="set-path-hint">${esc(t(hintKey))}</span>`
        : '';
      const dirActions = field
        ? `
            <button type="button" class="btn btn-secondary btn-sm" data-act="pick-dir" data-key="${esc(key)}" aria-label="${esc(`${t('settings.folderPick')} — ${label}`)}">${icon('folder-cog', 14)}<span>${esc(t('settings.folderPick'))}</span></button>
            ${showCustom ? `<button type="button" class="btn btn-ghost btn-sm" data-act="reset-dir" data-key="${esc(key)}" aria-label="${esc(`${t('settings.folderReset')} — ${label}`)}">${icon('rotate-ccw', 14)}<span>${esc(t('settings.folderReset'))}</span></button>` : ''}`
        : '';
      return `
        <div class="card-soft set-path-row${showCustom ? ' is-custom' : ''}" data-storage-row="${esc(key)}">
          <div class="set-path-text">
            <div class="set-path-label-row">
              <span class="set-path-label">${esc(label)}</span>
              ${badge}
            </div>
            <span class="set-path-value${path ? '' : ' is-empty'}" title="${esc(path || '')}">${esc(path || t('settings.noPath'))}</span>
            ${hint}
          </div>
          <div class="set-path-actions${field ? ' is-dynamic' : ''}">
            ${dirActions}
            <button type="button" class="btn-icon" data-act="copy-path" data-key="${esc(key)}" aria-label="${esc(t('settings.copyPath'))}" data-tip="${esc(t('settings.copyPath'))}"${path ? '' : ' disabled'}>${icon('copy', 15)}</button>
            <button type="button" class="btn btn-ghost btn-sm" data-act="open-path" data-key="${esc(key)}"${path ? '' : ' disabled'}>${icon('folder-open', 14)}<span>${esc(t('settings.openFolder'))}</span></button>
          </div>
        </div>`;
    }

    function renderStoragePane() {
      return `
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.foldersGroup'))}</div>
              <div class="set-group-sub">${esc(t('settings.foldersGroupSub'))}</div>
            </div>
          </div>
          <div class="set-group-body">
            <div class="set-storage-list">${STORAGE_KEYS.map(storageRowHtml).join('')}</div>
          </div>
        </section>
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.historyGroup'))}</div>
              <div class="set-group-sub">${esc(t('settings.historyGroupSub'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-pad">
              <div class="set-fields">
                ${numField({ field: 'history_limit', label: t('settings.historyLimit'), value: form.history_limit, hint: t('settings.historyHint'), tip: t('settings.historyTip') })}
              </div>
            </div>
          </div>
        </section>
        <section class="set-group">
          <div class="set-group-head has-border">
            <div>
              <div class="set-group-title">${esc(t('settings.importsGroup'))}</div>
              <div class="set-group-sub">${esc(t('settings.importsGroupSub'))}</div>
            </div>
          </div>
          <div class="set-group-body flush">
            <div class="set-rows">
              ${switchRow('copy_imports_to_library', { label: t('settings.copyImports'), hint: t('settings.copyImportsHint') })}
            </div>
          </div>
        </section>`;
    }

    function advancedSeasonMeta() {
      const hemi = form.hemisphere === 'south' ? t('settings.hemiShortSouth') : t('settings.hemiShortNorth');
      const season = SEASONS.includes(form.season_override) ? form.season_override : 'auto';
      if (season === 'auto') return `${hemi} · ${seasonAutoLabel(form.hemisphere)}`;
      return `${hemi} · ${t(`common.season.${season}`)}`;
    }

    function seasonFieldHint() {
      const season = SEASONS.includes(form.season_override) ? form.season_override : 'auto';
      return season === 'auto' ? seasonHintText(form.hemisphere) : t('settings.seasonForcedHint');
    }

    function renderAdvancedPane() {
      const vaeVal = String(form.vae_path || '');
      const vaeMeta = vaeVal.trim() ? basename(vaeVal.trim()) : t('common.none');
      const vaeBody = `
        <div class="field">
          <label class="field-label" for="set-f-vae_path"><span>${esc(t('settings.vaePath'))}</span>${ui.infoTip(t('settings.vaeTip'))}</label>
          <div class="set-path-input">
            <input id="set-f-vae_path" class="input" type="text" data-field="vae_path" value="${esc(vaeVal)}" placeholder="${esc(t('settings.vaePh'))}" autocomplete="off" spellcheck="false">
            <button type="button" class="btn btn-secondary" data-act="browse-vae">${icon('folder-search', 15)}<span>${esc(t('settings.browse'))}</span></button>
            <button type="button" class="btn btn-ghost" data-act="clear-vae"${vaeVal.trim() ? '' : ' disabled'}>${icon('x', 15)}<span>${esc(t('common.action.clear'))}</span></button>
          </div>
          <div class="field-hint">${esc(t('settings.vaeHint'))}</div>
          ${fieldErrorEl('vae_path')}
        </div>`;
      const seasonBody = `
        <div class="set-fields">
          ${selectField('hemisphere', { label: t('settings.hemisphere'), hint: t('settings.hemisphereHint'), tip: t('settings.hemisphereTip') })}
          ${selectField('season_override', { label: t('settings.seasonOverride'), hint: seasonFieldHint(), tip: t('settings.seasonTip') })}
        </div>`;
      const httpBody = `
        <div class="set-rows">
          <div class="set-row set-row-static">
            <div class="set-row-text">
              <div class="set-row-label"><span>${esc(t('settings.httpLabel'))}</span>${ui.infoTip(t('settings.httpTip'))}</div>
              <div class="set-row-hint">${esc(t('settings.httpHint'))}</div>
            </div>
            <div class="set-row-control">${switchHtml('http_api_enabled', false, t('settings.httpLabel'))}</div>
          </div>
        </div>
        <div class="set-note">${icon('info', 14)}<div>${esc(t('settings.httpNote'))}</div></div>`;
      return `
        ${collapseHtml({ tab: 'advanced', key: 'vae', title: t('settings.vaeTitle'), sub: t('settings.vaeSub'), meta: vaeMeta, body: vaeBody })}
        ${collapseHtml({ tab: 'advanced', key: 'season', title: t('settings.seasonTitle'), sub: t('settings.seasonSub'), meta: advancedSeasonMeta(), body: seasonBody })}
        ${collapseHtml({ tab: 'advanced', key: 'http', title: t('settings.httpTitle'), sub: t('settings.httpSub'), meta: t('common.off'), body: httpBody })}`;
    }

    /* --------------------------- Application updates ------------------------ */
    function updateCheckErrorText(code) {
      switch (String(code || '')) {
        case 'network': return t('settings.updatesErrorNetwork');
        case 'rate_limited': return t('settings.updatesErrorRateLimited');
        case 'not_found': return t('settings.updatesErrorNotFound');
        case 'http': return t('settings.updatesErrorHttp');
        case 'bad_response': return t('settings.updatesErrorBadResponse');
        default: return t('settings.updatesErrorGeneric');
      }
    }

    function updateDownloadErrorText(code) {
      switch (String(code || '')) {
        case 'network': return t('settings.updatesDownloadErrorNetwork');
        case 'checksum': return t('settings.updatesDownloadErrorChecksum');
        case 'size_mismatch': return t('settings.updatesDownloadErrorSize');
        case 'not_installer': return t('settings.updatesDownloadErrorNotInstaller');
        case 'too_large': return t('settings.updatesDownloadErrorTooLarge');
        case 'no_asset': return t('settings.updatesDownloadErrorNoAsset');
        case 'no_update': return t('settings.updatesDownloadErrorNoUpdate');
        case 'busy': return t('settings.updatesDownloadErrorBusy');
        default: return t('settings.updatesDownloadErrorGeneric');
      }
    }

    function updateInstallErrorText(result) {
      switch (String((result && result.error) || '')) {
        case 'not_downloaded': return t('settings.updatesErrNotDownloaded');
        case 'service_unavailable': return t('settings.updatesErrServiceUnavailable');
        case 'file_missing': return t('settings.updatesErrFileMissing');
        case 'corrupt': return t('settings.updatesErrCorrupt');
        case 'checksum': return t('settings.updatesErrChecksum');
        case 'not_installer': return t('settings.updatesErrNotInstaller');
        case 'size_mismatch': return t('settings.updatesErrSizeMismatch');
        case 'elevation_cancelled': return t('settings.updatesErrElevationCancelled');
        case 'launch_failed': return t('settings.updatesErrLaunchFailed');
        case 'busy': return t('settings.updatesErrBusy');
        case 'downloading': return t('settings.updatesErrDownloading');
        default: return t('settings.updatesErrGeneric');
      }
    }

    function updateBlockedText(result) {
      const reason = String((result && result.reason) || '');
      const detail = String((result && result.detail) || '').trim() || '—';
      if (reason === 'generation') return t('settings.updatesBlockedGeneration');
      if (reason === 'queue') return t('settings.updatesBlockedQueue', { count: detail === '—' ? '1' : detail });
      if (reason === 'schedule_idle') return t('settings.updatesBlockedScheduleIdle', { name: detail });
      if (reason === 'schedule') {
        const minutes = Number(result && result.minutesUntilRun);
        if (Number.isFinite(minutes) && minutes > 0) {
          return t('settings.updatesBlockedSchedule', { name: detail, minutes: String(Math.ceil(minutes)) });
        }
        return t('settings.updatesBlockedScheduleDue', { name: detail });
      }
      return t('settings.updatesBlockedGeneric');
    }

    function updatePanelHtml() {
      const u = updateState;
      const checking = Boolean(u && u.phase === 'checking') || updateAction === 'check';
      const downloading = Boolean(u && u.phase === 'downloading');
      const installing = updateInstallStarted || updateAction === 'install' || Boolean(u && u.phase === 'installing');
      const release = (u && u.release) || null;
      const downloaded = Boolean(u && u.downloaded);
      const busyAction = Boolean(updateAction);
      const parts = [];

      const checkDisabled = checking || downloading || installing || busyAction;
      parts.push(`
        <div class="set-update-head">
          <div class="set-update-info">
            <div class="set-update-title">${icon('refresh-cw', 16)}<span>${esc(t('settings.updatesTitle'))}</span></div>
            <div class="set-update-sub">${esc(t('settings.updatesSub'))}</div>
          </div>
          <button type="button" class="btn btn-secondary" data-act="update-check"${checkDisabled ? ' disabled' : ''}>
            ${checking ? ui.spinner(14) : icon('refresh-cw', 15)}<span>${esc(checking ? t('settings.updatesChecking') : t('settings.updatesCheck'))}</span>
          </button>
        </div>`);

      if (updateActionError) {
        const errText = updateActionError === 'check' ? t('settings.updatesErrorGeneric') : t('settings.updatesDownloadErrorGeneric');
        parts.push(`<div class="set-update-line is-error">${icon('circle-alert', 15)}<span>${esc(errText)}</span></div>`);
      }

      if (u && u.checkStatus === 'error' && u.checkError) {
        parts.push(`<div class="set-update-line is-error">${icon('circle-alert', 15)}<span>${esc(updateCheckErrorText(u.checkError))}</span></div>`);
      } else if (u && u.checkStatus === 'no_release') {
        parts.push(`<div class="set-update-line is-muted">${icon('info', 15)}<span>${esc(t('settings.updatesNoRelease'))}</span></div>`);
      } else if (u && u.checkStatus === 'up_to_date' && !downloaded) {
        parts.push(`<div class="set-update-line is-ok">${icon('circle-check', 15)}<span>${esc(t('settings.updatesUpToDate'))}</span></div>`);
      } else if (!u || u.checkStatus === 'never') {
        parts.push(`<div class="set-update-line is-muted">${icon('info', 15)}<span>${esc(t('settings.updatesNever'))}</span></div>`);
      }

      if (release && u && u.updateAvailable) {
        const meta = [];
        if (release.publishedAt) {
          meta.push(`<span>${esc(t('settings.updatesPublished', { date: fmtDateTime(release.publishedAt, langRu() ? 'ru' : 'en') }))}</span>`);
        }
        if (release.hasAsset && release.assetSize) {
          meta.push(`<span>${esc(t('settings.updatesSize', { size: fmtBytes(release.assetSize) }))}</span>`);
        }
        const notes = String(release.notes || '').trim();
        parts.push(`
          <div class="set-update-release">
            <div class="set-update-release-head">
              <span class="badge badge-accent">${esc(t('settings.updatesAvailable', { version: release.version || release.tag || '' }))}</span>
              ${release.title && release.title !== release.version ? `<span class="set-update-release-title">${esc(release.title)}</span>` : ''}
            </div>
            ${meta.length ? `<div class="set-update-meta">${meta.join('')}</div>` : ''}
            ${notes ? `<div class="set-update-notes"><div class="set-update-notes-title">${esc(t('settings.updatesNotes'))}</div><div class="set-update-notes-body">${esc(notes)}</div></div>` : ''}
            ${release.hasAsset === false ? `<div class="set-update-line is-error">${icon('triangle-alert', 15)}<span>${esc(t('settings.updatesNoAsset'))}</span></div>` : ''}
          </div>`);
      }

      if (downloading && u) {
        const total = Number(u.totalBytes) || 0;
        const done = Number(u.downloadedBytes) || 0;
        const percent = total > 0 ? Math.max(0, Math.min(100, Math.round((done / total) * 100))) : 0;
        const cancelling = Boolean(u.cancelling) || updateAction === 'cancel';
        parts.push(`
          <div class="set-update-progress">
            <div class="set-update-line">${icon('download', 15)}<span>${esc(t('settings.updatesDownloading', { percent: String(percent), done: fmtBytes(done), total: total > 0 ? fmtBytes(total) : '…' }))}</span></div>
            <div class="set-update-bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${percent}"><div class="set-update-bar-fill" style="width:${percent}%"></div></div>
            <div class="set-update-actions">
              <button type="button" class="btn btn-ghost" data-act="update-cancel"${cancelling || updateAction === 'install' ? ' disabled' : ''}>
                ${cancelling ? ui.spinner(14) : icon('x', 15)}<span>${esc(cancelling ? t('settings.updatesCancelling') : t('settings.updatesCancelDownload'))}</span>
              </button>
            </div>
          </div>`);
      }

      if (u && !downloading && u.downloadError) {
        parts.push(`<div class="set-update-line is-error">${icon('circle-alert', 15)}<span>${esc(updateDownloadErrorText(u.downloadError))}</span></div>`);
      }

      if (release && u && u.updateAvailable && release.hasAsset && !downloaded && !downloading && !installing) {
        parts.push(`
          <div class="set-update-actions">
            <button type="button" class="btn btn-primary" data-act="update-download"${busyAction ? ' disabled' : ''}>
              ${updateAction === 'download' ? ui.spinner(14) : icon('download', 15)}<span>${esc(t('settings.updatesDownload'))}</span>
            </button>
          </div>`);
      }

      if (downloaded && u && !downloading) {
        const version = u.downloadedVersion || (release && release.version) || '';
        const meta = [];
        if (u.downloadedFile) meta.push(`<span>${esc(u.downloadedFile)}</span>`);
        if (u.totalBytes) meta.push(`<span>${esc(fmtBytes(u.totalBytes))}</span>`);
        parts.push(`
          <div class="set-update-ready">
            <div class="set-update-line is-ok">${icon('circle-check', 15)}<span>${esc(t('settings.updatesDownloaded', { version }))}</span></div>
            ${meta.length ? `<div class="set-update-meta">${meta.join('')}</div>` : ''}
            <div class="set-update-actions">
              <button type="button" class="btn btn-primary" data-act="update-install"${installing || busyAction ? ' disabled' : ''}>
                ${installing ? ui.spinner(14) : icon('hard-drive-download', 15)}<span>${esc(installing ? t('settings.updatesInstalling') : t('settings.updatesInstall'))}</span>
              </button>
              <button type="button" class="btn btn-ghost" data-act="update-discard"${installing || busyAction ? ' disabled' : ''}>
                ${icon('trash-2', 15)}<span>${esc(t('settings.updatesDelete'))}</span>
              </button>
            </div>
          </div>`);
      }

      if (updateInstallStarted) {
        const startedText = t(updateInstallMode === 'welcome' ? 'settings.updatesInstallWizardStarted' : 'settings.updatesInstallStarted');
        parts.push(`<div class="set-update-line is-ok">${icon('circle-check', 15)}<span>${esc(startedText)}</span></div>`);
      } else if (updateInstallResult) {
        const blocked = updateInstallResult.error === 'blocked';
        const text = blocked ? updateBlockedText(updateInstallResult) : updateInstallErrorText(updateInstallResult);
        parts.push(`<div class="set-update-line ${blocked ? 'is-warn' : 'is-error'}">${icon(blocked ? 'circle-alert' : 'circle-x', 15)}<span>${esc(text)}</span></div>`);
      }

      return parts.join('');
    }

    function renderUpdatePanel() {
      if (!paneEl || activeTab !== 'about') return;
      const host = paneEl.querySelector('#set-update-panel');
      if (!host) return;
      const html = updatePanelHtml();
      // Avoid replacing the DOM on every poll tick when nothing changed
      // (keeps hover/focus stable on the action buttons).
      if (host.__updateHtml === html) return;
      host.__updateHtml = html;
      host.innerHTML = html;
    }

    function syncUpdatePoll() {
      const need = !destroyed && activeTab === 'about' && Boolean(updateState && (updateState.phase === 'checking' || updateState.phase === 'downloading'));
      if (need && !updatePoll) {
        updatePoll = setInterval(() => { refreshUpdateState(); }, 400);
      } else if (!need && updatePoll) {
        clearInterval(updatePoll);
        updatePoll = null;
      }
    }

    async function refreshUpdateState() {
      if (destroyed) return;
      try {
        if (typeof api.updateStatus !== 'function') return;
        const view = await api.updateStatus();
        if (destroyed) return;
        applyUpdateView(view);
      } catch {
        // Polling is best-effort; explicit actions surface errors.
      }
    }

    function applyUpdateView(view) {
      if (destroyed || !view || typeof view !== 'object') return;
      const prev = updateState;
      updateState = view;
      if (view.phase === 'downloaded' && prev && prev.phase === 'downloading') {
        updateInstallResult = null;
        ui.toast.success(t('settings.updatesDownloaded', { version: view.downloadedVersion || '' }));
      }
      renderUpdatePanel();
      syncUpdatePoll();
    }

    async function onUpdateCheck() {
      if (updateAction || updateInstallStarted) return;
      updateAction = 'check';
      updateInstallResult = null;
      updateActionError = '';
      renderUpdatePanel();
      try {
        const view = await api.updateCheck();
        if (destroyed) return;
        updateAction = '';
        applyUpdateView(view);
      } catch {
        if (destroyed) return;
        updateAction = '';
        updateActionError = 'check';
        renderUpdatePanel();
      }
    }

    async function onUpdateDownload() {
      if (updateAction || updateInstallStarted) return;
      updateAction = 'download';
      updateInstallResult = null;
      updateActionError = '';
      renderUpdatePanel();
      try {
        const view = await api.updateDownload();
        if (destroyed) return;
        updateAction = '';
        applyUpdateView(view);
      } catch {
        if (destroyed) return;
        updateAction = '';
        updateActionError = 'download';
        renderUpdatePanel();
      }
    }

    async function onUpdateCancelDownload() {
      if (updateAction || updateInstallStarted) return;
      updateAction = 'cancel';
      renderUpdatePanel();
      try {
        const view = await api.updateCancelDownload();
        if (destroyed) return;
        updateAction = '';
        applyUpdateView(view);
      } catch {
        if (destroyed) return;
        updateAction = '';
        renderUpdatePanel();
      }
    }

    async function onUpdateDiscard() {
      if (updateAction || updateInstallStarted) return;
      const ok = await ui.confirmDialog({
        title: t('settings.updatesDeleteTitle'),
        message: t('settings.updatesDeleteMessage'),
        confirmLabel: t('common.action.delete'),
        cancelLabel: t('common.action.cancel'),
        danger: true,
        icon: 'trash-2',
      });
      if (!ok || destroyed) return;
      updateAction = 'discard';
      updateInstallResult = null;
      updateActionError = '';
      renderUpdatePanel();
      try {
        const view = await api.updateDiscard();
        if (destroyed) return;
        updateAction = '';
        applyUpdateView(view);
      } catch {
        if (destroyed) return;
        updateAction = '';
        updateActionError = 'discard';
        renderUpdatePanel();
      }
    }

    async function onUpdateInstall() {
      if (updateAction || updateInstallStarted) return;
      const u = updateState;
      if (!u || !u.downloaded) return;
      const version = u.downloadedVersion || '';
      const ok = await ui.confirmDialog({
        title: t('settings.updatesInstallTitle', { version }),
        message: t('settings.updatesInstallMessage'),
        confirmLabel: t('settings.updatesInstall'),
        cancelLabel: t('common.action.cancel'),
        icon: 'hard-drive-download',
      });
      if (!ok || destroyed) return;
      updateAction = 'install';
      updateInstallResult = null;
      updateActionError = '';
      renderUpdatePanel();
      try {
        const result = await api.updateInstall();
        if (destroyed) return;
        updateAction = '';
        if (result && result.installed) {
          updateInstallStarted = true;
          updateInstallMode = (result.mode === 'welcome') ? 'welcome' : 'update';
        } else {
          updateInstallResult = (result && typeof result === 'object') ? result : { installed: false, error: 'launch_failed' };
        }
        renderUpdatePanel();
      } catch {
        if (destroyed) return;
        updateAction = '';
        updateInstallResult = { installed: false, error: 'launch_failed' };
        renderUpdatePanel();
      }
    }

    function renderAboutPane() {
      const s = getState();
      const version = aboutVersion();
      const serviceName = String((s.boot && s.boot.serviceName) || '');
      return `
        <section class="set-group">
          <div class="set-about-hero">
            <div class="set-about-brand">${brandTile('xl')}</div>
            <div class="set-about-info">
              <div class="set-about-name">${esc(t('settings.appName'))}</div>
              <div class="set-about-version">
                ${version ? `<span class="badge badge-accent">${esc(t('settings.version', { version }))}</span>` : ''}
                <span class="badge badge-outline">${esc(t('settings.tagline'))}</span>
              </div>
              <div class="set-about-desc">${esc(t('settings.description'))}</div>
            </div>
          </div>
          <div class="set-about-actions">
            <button type="button" class="btn btn-secondary" data-act="run-setup">${icon('wand-sparkles', 15)}<span>${esc(t('settings.runSetup'))}</span></button>
            <button type="button" class="btn btn-ghost" data-act="open-logs">${icon('file-text', 15)}<span>${esc(t('settings.openLogs'))}</span></button>
            <button type="button" class="btn btn-ghost" data-act="open-data">${icon('folder-open', 15)}<span>${esc(t('settings.openData'))}</span></button>
          </div>
          <div class="set-about-copy">
            <span>${esc(t('settings.copyright', { year: String(new Date().getFullYear()) }))}</span>
            ${serviceName ? `<span>${esc(t('settings.serviceName', { name: serviceName }))}</span>` : ''}
          </div>
        </section>
        <section class="set-group set-update" id="set-update-panel" aria-label="${esc(t('settings.updatesTitle'))}">${updatePanelHtml()}</section>`;
    }

    /* --------------------------- Model library ------------------------------ */
    function updateModelHeadButtons() {
      if (!paneEl) return;
      paneEl.querySelectorAll('[data-act="import-model"]').forEach((btn) => {
        btn.disabled = importModelBusy;
        btn.innerHTML = importModelBusy
          ? `${ui.spinner(14)}<span>${esc(t('settings.importing'))}</span>`
          : `${icon('plus', 15)}<span>${esc(t('settings.import'))}</span>`;
      });
    }

    function modelLorasSummaryHtml(m) {
      const bound = (Array.isArray(m && m.loras) ? m.loras : []).filter((b) => b && (b.lora_id || b.path));
      if (!bound.length) return '';
      const loras = getState().loras || [];
      const chips = [];
      const plain = [];
      for (const b of bound) {
        const inLib = Boolean(b.lora_id && loras.some((l) => l.id === b.lora_id));
        const name = loraDisplayName(b);
        const w = Number(b.weight);
        const wText = fmtWeightInput(Number.isFinite(w) ? w : 1.0);
        plain.push(`${name} (${wText})`);
        chips.push(`<span class="set-mloras-chip${inLib ? '' : ' is-missing'}"><span class="set-mloras-chip-name">${esc(name)}</span><span class="set-mloras-chip-w">${esc(wText)}</span></span>`);
      }
      const list = plain.join(', ');
      return `
        <div class="set-mloras-summary" role="group" aria-label="${esc(t('settings.modelLorasSummaryAria', { list }))}" title="${esc(`${t('settings.modelLorasSummary')}: ${list}`)}">
          <span class="set-mloras-summary-label">${icon('layers', 12)}<span>${esc(t('settings.modelLorasSummary'))}</span></span>
          <span class="set-mloras-chips">${chips.join('')}</span>
        </div>`;
    }

    function modelRowHtml(m, models, anyOpBusy) {
      const isReady = m.status === 'ready';
      const firstReady = models.find((x) => x.status === 'ready');
      const explicit = Boolean(form.default_model_id && form.default_model_id === m.id);
      const autoPick = !form.default_model_id && Boolean(firstReady && firstReady.id === m.id);
      const busyProbe = probeBusyId === m.id;
      const busyRemove = removeModelBusyId === m.id;
      const rowBusy = busyProbe || busyRemove;
      const disabledAttr = anyOpBusy ? ' disabled' : '';
      const name = m.file_name || m.id;
      const msgClass = m.status === 'unsupported' || m.status === 'missing' ? ' is-danger' : (m.status === 'ready' ? ' is-muted' : '');
      const iconName = isReady || m.status === 'unverified' ? 'package' : 'triangle-alert';
      const meta = [];
      if (m.family) meta.push(`<span>${esc(m.family)}</span>`);
      meta.push(`<span>${esc(fmtBytes(m.size_bytes))}</span>`);
      if (m.added_at) meta.push(`<span>${esc(fmtDateTime(m.added_at, langRu() ? 'ru' : 'en'))}</span>`);
      return `
        <div class="set-lib-row is-${esc(m.status || 'unknown')}${rowBusy ? ' is-busy' : ''}" data-model-row>
          <div class="set-lib-icon">${icon(iconName, 17)}</div>
          <div class="set-lib-main">
            <div class="set-lib-title-row">
              <span class="set-lib-name">${esc(name)}</span>
              <span class="badge ${statusTone(m.status)}">${esc(statusLabel(m.status))}</span>
              ${explicit ? `<span class="badge badge-accent">${icon('star', 11)}${esc(t('settings.defaultBadge'))}</span>` : ''}
              ${autoPick ? `<span class="badge badge-outline">${icon('sparkles', 11)}${esc(t('settings.autoOption'))}</span>` : ''}
            </div>
            <div class="set-lib-file" title="${esc(m.path || '')}">${esc(m.path || name)}</div>
            <div class="set-lib-meta">${meta.join('<span class="sep">·</span>')}</div>
            ${modelLorasSummaryHtml(m)}
            ${m.message ? `<div class="set-lib-msg${msgClass}">${esc(m.message)}</div>` : ''}
          </div>
          <div class="set-lib-row-actions">
            <button type="button" class="btn btn-ghost btn-sm" data-act="inherit-loras" data-id="${esc(m.id)}"${disabledAttr}>${icon('git-branch', 14)}<span>${esc(t('settings.inheritLoras'))}</span></button>
            <button type="button" class="btn btn-secondary btn-sm" data-act="validate-model" data-id="${esc(m.id)}"${disabledAttr}>${busyProbe ? `${ui.spinner(13)}<span>${esc(t('settings.validating'))}</span>` : `${icon('shield-check', 14)}<span>${esc(t('settings.validate'))}</span>`}</button>
            ${explicit ? '' : `<button type="button" class="btn btn-ghost btn-sm" data-act="make-default" data-id="${esc(m.id)}"${disabledAttr}>${icon('star', 14)}<span>${esc(t('settings.makeDefault'))}</span></button>`}
            <button type="button" class="btn btn-ghost btn-sm btn-danger-soft" data-act="remove-model" data-id="${esc(m.id)}"${disabledAttr}>${busyRemove ? ui.spinner(13) : icon('trash-2', 14)}<span>${esc(t('common.action.remove'))}</span></button>
          </div>
        </div>`;
    }

    function renderModelsLib() {
      if (!paneEl || activeTab !== 'models') return;
      const host = paneEl.querySelector('[data-models-lib]');
      if (!host) return;
      const models = getState().models || [];
      const anyOpBusy = importModelBusy || probeBusyId !== null || removeModelBusyId !== null;
      const parts = [];
      if (importModelBusy) parts.push(importBusyHtml(t('settings.importBusy'), t('settings.importBusyHint')));
      if (!models.length) {
        parts.push(`<div class="set-lib-empty">${ui.emptyState({
          icon: 'package',
          title: t('settings.emptyTitle'),
          text: t('settings.emptyText'),
          action: `<button type="button" class="btn btn-primary" data-act="import-model"${importModelBusy ? ' disabled' : ''}>${icon('plus', 15)}<span>${esc(t('settings.import'))}</span></button>`,
        })}</div>`);
      } else {
        parts.push(`<div class="set-lib-list">${models.map((m) => modelRowHtml(m, models, anyOpBusy)).join('')}</div>`);
      }
      host.innerHTML = parts.join('');
      updateModelHeadButtons();
    }

    async function validateModel(id) {
      if (probeBusyId || importModelBusy || removeModelBusyId) return;
      const m = (getState().models || []).find((x) => x.id === id);
      const name = m ? (m.file_name || m.id) : id;
      probeBusyId = id;
      renderModelsLib();
      try {
        const res = await api.request({ cmd: 'PROBE_MODEL', model_id: id }, 700000);
        if (destroyed) return;
        const detail = (res && res.message) || '';
        if (res && res.ok) ui.toast.success(t('settings.probeOk', { name }), detail ? { detail } : {});
        else ui.toast.error(t('settings.probeFailed', { name }), detail ? { detail } : {});
      } catch (err) {
        if (!destroyed) ui.toast.error(t('settings.probeError'), { detail: api.humanError(err) });
      } finally {
        probeBusyId = null;
        if (!destroyed) {
          renderModelsLib();
          actions.refreshModels().catch(() => {});
        }
      }
    }

    function makeDefault(id) {
      if (!id || saving) return;
      form.default_model_id = id;
      clearFieldError('default_model_id');
      if (selectRefs.default_model_id) selectRefs.default_model_id.setOptions(modelOptions(id), id);
      renderModelsLib();
      afterChange();
    }

    function boundModelLoras(m) {
      const lib = getState().loras || [];
      const out = [];
      const seen = new Set();
      for (const b of (Array.isArray(m && m.loras) ? m.loras : [])) {
        if (!b) continue;
        const id = b.lora_id ? String(b.lora_id) : '';
        const key = id ? `id:${id}` : (b.path ? `path:${b.path}` : '');
        if (!key || seen.has(key)) continue;
        seen.add(key);
        const record = id ? (lib.find((l) => l && l.id === id) || null) : null;
        const name = record ? (record.name || record.file_name || record.id) : loraDisplayName(b);
        const w = Number(b.weight);
        out.push({ key, name, weight: fmtWeightInput(Number.isFinite(w) ? w : 1.0) });
      }
      return out;
    }

    function openRemoveModelDialog(m) {
      const name = m.file_name || m.id;
      const bound = boundModelLoras(m);
      return new Promise((resolve) => {
        let answered = false;
        const body = `
          <div class="set-remove-model">
            <div class="set-remove-lead">
              <span class="confirm-icon danger">${icon('trash-2', 18)}</span>
              <div class="set-remove-message">
                <div>${esc(t('settings.removeConfirm', { name }))}</div>
                <div class="set-remove-warn">${icon('triangle-alert', 13)}<span>${esc(t('settings.removeIrreversible'))}</span></div>
              </div>
            </div>
            ${bound.length ? `
              <div class="set-remove-loras">
                <label class="check set-remove-check">
                  <input type="checkbox" data-rm-delete-loras aria-controls="set-remove-lora-panel" aria-expanded="false">
                  <span class="check-box" aria-hidden="true"></span>
                  <span class="set-remove-check-label">${esc(t('settings.removeDeleteLoras', { count: bound.length }))}</span>
                </label>
                <div class="set-remove-hint">${esc(t('settings.removeDeleteLorasHint'))}</div>
                <div class="set-remove-list-panel" id="set-remove-lora-panel" data-rm-lora-panel aria-labelledby="set-remove-lora-title" hidden>
                  <div class="set-remove-list-title" id="set-remove-lora-title">${esc(t('settings.removeDeleteLorasList', { count: bound.length }))}</div>
                  <ul class="set-remove-list">
                    ${bound.map((item) => `<li class="set-remove-list-item"><span class="set-remove-list-name">${esc(item.name)}</span><span class="set-remove-list-weight" title="${esc(t('settings.modelLorasWeight'))}">${esc(item.weight)}</span></li>`).join('')}
                  </ul>
                </div>
              </div>` : ''}
          </div>`;
        const modal = ui.showModal({
          title: t('settings.removeTitle'),
          subtitle: name,
          className: 'set-remove-model-modal',
          body,
          footer: `
            <button type="button" class="btn btn-ghost" data-rm="cancel">${esc(t('common.action.cancel'))}</button>
            <button type="button" class="btn btn-danger" data-rm="confirm">${icon('trash-2', 15)}<span>${esc(t('common.action.delete'))}</span></button>`,
          onClose(result) {
            resolve(answered && result ? result : null);
          },
          onMount(handle) {
            const cb = handle.body.querySelector('[data-rm-delete-loras]');
            const panel = handle.body.querySelector('[data-rm-lora-panel]');
            if (cb && panel) {
              cb.addEventListener('change', () => {
                panel.hidden = !cb.checked;
                cb.setAttribute('aria-expanded', cb.checked ? 'true' : 'false');
              });
            }
            const cancel = () => {
              if (handle.isOpen) handle.close(null);
            };
            const confirm = () => {
              if (!handle.isOpen) return;
              answered = true;
              handle.close({ deleteLoras: Boolean(cb && cb.checked), loraCount: bound.length });
            };
            handle.foot.addEventListener('click', (ev) => {
              const btn = ev.target instanceof Element ? ev.target.closest('[data-rm]') : null;
              if (!btn) return;
              if (btn.dataset.rm === 'cancel') cancel();
              else if (btn.dataset.rm === 'confirm') confirm();
            });
            setTimeout(() => {
              if (!handle.isOpen) return;
              try { handle.foot.querySelector('[data-rm="cancel"]')?.focus({ preventScroll: true }); } catch { /* ignore */ }
            }, 30);
          },
        });
        if (!modal) resolve(null);
      });
    }

    async function removeModel(id) {
      if (removeModelBusyId || importModelBusy || probeBusyId) return;
      const m = (getState().models || []).find((x) => x.id === id);
      if (!m) return;
      const name = m.file_name || m.id;
      const choice = await openRemoveModelDialog(m);
      if (!choice || destroyed) return;
      const deleteLoras = Boolean(choice.deleteLoras);
      removeModelBusyId = id;
      renderModelsLib();
      try {
        await api.request({ cmd: 'REMOVE_MODEL', model_id: id, delete_loras: deleteLoras });
        if (destroyed) return;
        await Promise.allSettled([actions.refreshModels(), actions.refreshLoras()]);
        if (destroyed) return;
        if (form.default_model_id === id) {
          form.default_model_id = '';
          clearFieldError('default_model_id');
          if (selectRefs.default_model_id) selectRefs.default_model_id.setOptions(modelOptions(''), '');
        }
        const loraNote = deleteLoras && choice.loraCount > 0 ? t('settings.removedWithLoras', { count: choice.loraCount }) : '';
        ui.toast.success(t('settings.removed'), { detail: loraNote ? `${name} · ${loraNote}` : name });
      } catch (err) {
        if (!destroyed) ui.toast.error(t('settings.removeFailed'), { detail: api.humanError(err) });
      } finally {
        removeModelBusyId = null;
        if (!destroyed) {
          renderModelsLib();
          afterChange();
        }
      }
    }

    async function importModel() {
      if (importModelBusy || probeBusyId || removeModelBusyId) return;
      let picked;
      try {
        picked = await api.pickFile('model', false, t('settings.pickTitle'));
      } catch (err) {
        ui.toast.error(t('settings.importFailed'), { detail: api.humanError(err) });
        return;
      }
      const path = Array.isArray(picked) ? picked[0] : (picked || '');
      if (!path || destroyed) return;
      const beforeIds = new Set((getState().models || []).map((m) => m.id));
      importModelBusy = true;
      renderModelsLib();
      try {
        await api.request({ cmd: 'IMPORT_MODEL', path, copy_to_library: Boolean(form.copy_imports_to_library) }, 900000);
        if (destroyed) return;
        try { await actions.refreshModels(); } catch { /* ignore */ }
        if (destroyed) return;
        const models = getState().models || [];
        const fresh = models.find((m) => !beforeIds.has(m.id)) || models.find((m) => m.file_name === basename(path)) || null;
        if (fresh) {
          const name = fresh.file_name || fresh.id;
          const detail = fresh.message || '';
          const extra = detail ? { detail } : {};
          if (fresh.status === 'ready') ui.toast.success(t('settings.importedReady', { name }), extra);
          else if (fresh.status === 'unverified') ui.toast.info(t('settings.importedStatus', { name, status: statusLabel(fresh.status) }), extra);
          else ui.toast.warning(t('settings.importedStatus', { name, status: statusLabel(fresh.status) }), extra);
        } else {
          ui.toast.success(t('settings.importedGeneric'));
        }
      } catch (err) {
        if (!destroyed) ui.toast.error(t('settings.importFailed'), { detail: api.humanError(err) });
      } finally {
        importModelBusy = false;
        if (!destroyed) {
          renderModelsLib();
          afterChange();
        }
      }
    }

    /* ---------------------- Model LoRA inheritance modal -------------------- */
    function openModelLorasModal(modelId) {
      if (destroyed || saving || importModelBusy || probeBusyId || removeModelBusyId) return;
      if (modelLorasHandle && modelLorasHandle.isOpen) return;
      const model = (getState().models || []).find((x) => x.id === modelId);
      if (!model) return;
      const modelName = model.file_name || model.id;
      const lib = getState().loras || [];
      const boundById = new Map();
      for (const b of (Array.isArray(model.loras) ? model.loras : [])) {
        if (b && b.lora_id && !boundById.has(b.lora_id)) boundById.set(b.lora_id, b);
      }

      // Draft rows: library adapters first, then bound adapters that left the library.
      const rows = [];
      const seen = new Set();
      const addRow = (id, record) => {
        const b = boundById.get(id) || null;
        const status = record ? String(record.status || '') : '';
        const broken = !record || status === 'missing' || status === 'unsupported' || status === 'unavailable';
        const w = Number(b && b.weight);
        rows.push({
          id,
          record,
          broken,
          name: record ? (record.name || record.file_name || record.id) : t('settings.loraUnknownItem', { id }),
          badge: record && broken ? statusLabel(status) : '',
          badgeTone: record ? statusTone(status) : 'badge-outline',
          checked: Boolean(b),
          weight: b ? fmtWeightInput(Number.isFinite(w) ? w : 1.0) : '1.0',
          el: null,
          cb: null,
          input: null,
          weightWrap: null,
        });
      };
      for (const l of lib) {
        if (!l || !l.id || seen.has(l.id)) continue;
        seen.add(l.id);
        addRow(l.id, l);
      }
      for (const id of boundById.keys()) {
        if (seen.has(id)) continue;
        seen.add(id);
        addRow(id, null);
      }
      // Bound adapters on top; the order inside each group stays as listed.
      rows.sort((a, b) => Number(b.checked) - Number(a.checked));

      let busy = false;
      let errorText = '';
      let listEl = null;
      let errEl = null;
      let saveBtn = null;
      let cancelBtn = null;

      // `selectable` tells whether an unchecked row may be ticked right now.
      const rowHtml = (row, selectable) => {
        const subParts = [];
        let titlePath = '';
        if (row.record) {
          titlePath = row.record.path || '';
          if (row.record.file_name) subParts.push(row.record.file_name);
          if (row.record.size_bytes) subParts.push(fmtBytes(row.record.size_bytes));
          if (row.broken && !row.checked) subParts.push(t('settings.modelLorasBrokenHint'));
        } else {
          subParts.push(t('settings.modelLorasNotInLibrary'));
        }
        const weightBad = row.checked && Boolean(loraWeightIssue({ weight: row.weight }));
        const enabled = row.checked || selectable;
        return `
          <div class="set-lora-item${row.checked ? ' is-selected' : ''}${enabled ? '' : ' is-disabled'}" data-ml-row>
            <label class="check">
              <input type="checkbox" data-ml-check${row.checked ? ' checked' : ''}${enabled ? '' : ' disabled'} aria-label="${esc(t('settings.loraAttachAria', { name: row.name }))}">
              <span class="check-box" aria-hidden="true"></span>
            </label>
            <div class="set-lora-info">
              <span class="set-lora-name">${esc(row.name)}${row.badge ? ` <span class="badge ${row.badgeTone}">${esc(row.badge)}</span>` : ''}</span>
              <span class="set-lora-sub" title="${esc(titlePath)}">${esc(subParts.filter(Boolean).join(' · '))}</span>
            </div>
            <label class="set-lora-weight${weightBad ? ' is-invalid' : ''}">
              <span>${esc(t('settings.modelLorasWeight'))}</span>
              <input class="input" type="text" inputmode="decimal" autocomplete="off" spellcheck="false" placeholder="1.0" data-ml-weight value="${esc(row.weight)}" aria-label="${esc(t('settings.loraWeightAria', { name: row.name }))}"${row.checked ? '' : ' disabled'}>
            </label>
          </div>`;
      };

      const bindRows = () => {
        if (!listEl) return;
        const els = listEl.querySelectorAll('[data-ml-row]');
        rows.forEach((row, i) => {
          const el = els[i] || null;
          row.el = el;
          row.cb = el ? el.querySelector('[data-ml-check]') : null;
          row.input = el ? el.querySelector('[data-ml-weight]') : null;
          row.weightWrap = el ? el.querySelector('.set-lora-weight') : null;
        });
      };

      const renderList = () => {
        if (!listEl) return;
        const parts = [];
        if (!lib.length) {
          parts.push(`
            <div class="set-mloras-empty">
              <div class="set-mloras-empty-icon">${icon('layers', 22)}</div>
              <div class="set-mloras-empty-text"><div class="set-mloras-empty-title">${esc(t('settings.modelLorasEmptyTitle'))}</div>${esc(t('settings.modelLorasEmptyText'))}</div>
              <button type="button" class="btn btn-secondary btn-sm" data-mloras="go-loras" data-autofocus>${icon('layers', 14)}<span>${esc(t('settings.modelLorasGoLoras'))}</span></button>
            </div>`);
        }
        if (rows.length) {
          const full = rows.filter((r) => r.checked).length >= MAX_LORAS;
          parts.push(`<div class="set-mloras-list" role="group" aria-label="${esc(t('settings.modelLorasListAria'))}">${rows.map((r) => rowHtml(r, !r.broken && !full)).join('')}</div>`);
        }
        listEl.innerHTML = parts.join('');
        bindRows();
      };

      const setError = (msg) => {
        errorText = String(msg || '');
        if (!errEl) return;
        errEl.innerHTML = errorText
          ? `<div class="set-note is-warn">${icon('triangle-alert', 14)}<div>${esc(errorText)}</div></div>`
          : '';
      };

      const syncRows = () => {
        const full = rows.filter((r) => r.checked).length >= MAX_LORAS;
        for (const row of rows) {
          if (!row.el) continue;
          const locked = !row.checked && (row.broken || full);
          row.el.classList.toggle('is-selected', row.checked);
          row.el.classList.toggle('is-disabled', locked);
          if (row.cb) {
            row.cb.checked = row.checked;
            row.cb.disabled = busy || locked;
          }
          if (row.input) {
            row.input.disabled = busy || !row.checked;
            if (!row.checked) row.input.value = '1.0';
            const bad = row.checked && Boolean(loraWeightIssue({ weight: row.weight }));
            if (row.weightWrap) row.weightWrap.classList.toggle('is-invalid', bad);
            if (bad) row.input.setAttribute('aria-invalid', 'true');
            else row.input.removeAttribute('aria-invalid');
          }
        }
      };

      const setChecked = (row, on) => {
        if (busy) { syncRows(); return; }
        const next = Boolean(on);
        if (next && !row.checked) {
          if (row.broken) { syncRows(); return; }
          if (rows.filter((r) => r.checked).length >= MAX_LORAS) {
            syncRows();
            ui.toast.warning(t('settings.modelLorasMaxReached', { max: MAX_LORAS }));
            return;
          }
        }
        row.checked = next;
        if (!next) row.weight = '1.0';
        if (errorText) setError('');
        syncRows();
      };

      const updateFooter = () => {
        if (saveBtn) {
          saveBtn.disabled = busy;
          saveBtn.innerHTML = busy
            ? `${ui.spinner(15)}<span>${esc(t('settings.modelLorasSaving'))}</span>`
            : `${icon('check', 15)}<span>${esc(t('common.action.save'))}</span>`;
        }
        if (cancelBtn) cancelBtn.disabled = busy;
        if (modal && typeof modal.setDismissible === 'function') modal.setDismissible(!busy);
        syncRows();
      };

      const save = async () => {
        if (busy || destroyed) return;
        const picked = rows.filter((r) => r.checked);
        if (picked.length > MAX_LORAS) {
          setError(t('settings.modelLorasMaxReached', { max: MAX_LORAS }));
          return;
        }
        const list = [];
        let firstBad = null;
        for (const row of picked) {
          const raw = String(row.weight ?? '').trim();
          let weight = 1.0;
          if (raw !== '') {
            const n = parseNum(raw);
            if (!Number.isFinite(n) || n < -4 || n > 4) {
              if (!firstBad) firstBad = row;
              continue;
            }
            weight = n;
          }
          list.push({ lora_id: row.id, weight });
        }
        if (firstBad) {
          busy = false;
          setError(t('settings.modelLorasWeightInvalid', { name: firstBad.name }));
          for (const row of picked) {
            const bad = Boolean(loraWeightIssue({ weight: row.weight }));
            if (row.weightWrap) row.weightWrap.classList.toggle('is-invalid', bad);
            if (row.input) {
              if (bad) row.input.setAttribute('aria-invalid', 'true');
              else row.input.removeAttribute('aria-invalid');
            }
          }
          updateFooter();
          try { (firstBad.input || firstBad.cb)?.focus({ preventScroll: false }); } catch { /* ignore */ }
          return;
        }
        busy = true;
        setError('');
        updateFooter();
        try {
          await actions.setModelLoras(model.id, list);
          if (destroyed) return;
          busy = false;
          ui.toast.success(t('settings.modelLorasSaved', { name: modelName }));
          modal.close(true);
          renderModelsLib();
        } catch (err) {
          if (destroyed) return;
          busy = false;
          updateFooter();
          setError(`${t('settings.modelLorasSaveFailed')}: ${api.humanError(err)}`);
        }
      };

      const modal = ui.showModal({
        title: t('settings.modelLorasTitle'),
        subtitle: modelName,
        size: 'lg',
        className: 'set-mloras-modal',
        body: `
          <div class="set-mloras">
            <div class="set-note">${icon('info', 14)}<div><div>${esc(t('settings.modelLorasSub'))}</div><div class="set-mloras-hint">${esc(t('settings.modelLorasHint', { max: MAX_LORAS }))}</div></div></div>
            <div class="set-mloras-err" data-mloras-err role="alert"></div>
            <div data-mloras-list></div>
          </div>`,
        footer: `
          <button type="button" class="btn btn-ghost" data-mloras="cancel">${esc(t('common.action.cancel'))}</button>
          <button type="button" class="btn btn-primary" data-mloras="save">${icon('check', 15)}<span>${esc(t('common.action.save'))}</span></button>`,
        onClose() {
          if (modelLorasHandle === modal) modelLorasHandle = null;
        },
        onMount(h) {
          listEl = h.body.querySelector('[data-mloras-list]');
          errEl = h.body.querySelector('[data-mloras-err]');
          saveBtn = h.foot.querySelector('[data-mloras="save"]');
          cancelBtn = h.foot.querySelector('[data-mloras="cancel"]');
          renderList();

          const onFootClick = (ev) => {
            const btn = ev.target instanceof Element ? ev.target.closest('[data-mloras]') : null;
            if (!btn || btn.disabled) return;
            if (btn.dataset.mloras === 'cancel') {
              if (!busy) h.close(false);
            } else if (btn.dataset.mloras === 'save') {
              save();
            }
          };
          const onBodyClick = (ev) => {
            const target = ev.target instanceof Element ? ev.target : null;
            if (!target) return;
            const go = target.closest('[data-mloras="go-loras"]');
            if (go) {
              if (busy) return;
              h.close(false);
              switchTab('loras');
              return;
            }
            const rowEl = target.closest('[data-ml-row]');
            if (!rowEl || target.closest('input, label, button')) return;
            const row = rows.find((r) => r.el === rowEl);
            if (row) setChecked(row, !row.checked);
          };
          const onBodyChange = (ev) => {
            const el = ev.target;
            if (!(el instanceof HTMLInputElement) || !el.matches('[data-ml-check]')) return;
            const row = rows.find((r) => r.cb === el);
            if (row) setChecked(row, el.checked);
          };
          const onBodyInput = (ev) => {
            const el = ev.target;
            if (!(el instanceof HTMLInputElement) || !el.matches('[data-ml-weight]')) return;
            const row = rows.find((r) => r.input === el);
            if (!row) return;
            row.weight = el.value;
            const bad = row.checked && Boolean(loraWeightIssue({ weight: el.value }));
            if (row.weightWrap) row.weightWrap.classList.toggle('is-invalid', bad);
            if (bad) el.setAttribute('aria-invalid', 'true');
            else el.removeAttribute('aria-invalid');
            if (errorText) setError('');
          };
          const onBodyKeydown = (ev) => {
            if (ev.key !== 'Enter' || ev.isComposing || busy) return;
            const el = ev.target;
            if (el instanceof HTMLInputElement && el.matches('[data-ml-weight], [data-ml-check]')) {
              ev.preventDefault();
              save();
            }
          };
          h.foot.addEventListener('click', onFootClick);
          h.body.addEventListener('click', onBodyClick);
          h.body.addEventListener('change', onBodyChange);
          h.body.addEventListener('input', onBodyInput);
          h.body.addEventListener('keydown', onBodyKeydown);
        },
      });
      modelLorasHandle = modal;
    }

    /* ---------------------------- LoRA library ------------------------------ */
    function loraEntries() {
      const lib = getState().loras || [];
      const list = [];
      const seen = new Set();
      for (const l of lib) {
        const key = `id:${l.id}`;
        if (seen.has(key)) continue;
        seen.add(key);
        list.push({ key, lora_id: l.id, path: '', record: l, name: l.name || l.file_name || l.id, inLib: true });
      }
      for (const e of form.default_loras || []) {
        const key = loraKey(e);
        if (seen.has(key)) continue;
        seen.add(key);
        const name = e.lora_id
          ? t('settings.loraUnknownItem', { id: e.lora_id })
          : (basename(e.path || '') || e.path || t('common.unknown'));
        list.push({ key, lora_id: e.lora_id || '', path: e.lora_id ? '' : (e.path || ''), record: null, name, inLib: false });
      }
      return list;
    }

    function loraDefaultRowsHtml() {
      const entries = loraEntries();
      if (!entries.length) {
        return `<div class="set-pad"><div class="set-custom-empty">${esc(t('settings.loraDefaultEmpty'))}</div></div>`;
      }
      const count = form.default_loras.length;
      const full = count >= MAX_LORAS;
      return `<div class="set-lora-list">${entries.map((en) => {
        const entry = form.default_loras.find((e) => loraKey(e) === en.key) || null;
        const selected = Boolean(entry);
        const weightStr = entry ? fmtWeightInput(entry.weight) : '1.0';
        const weightBad = Boolean(entry && loraWeightIssue(entry));
        const subParts = [];
        let titlePath = '';
        if (en.inLib) {
          const r = en.record;
          titlePath = r.path || '';
          if (r.file_name) subParts.push(r.file_name);
          if (r.size_bytes) subParts.push(fmtBytes(r.size_bytes));
        } else {
          titlePath = en.path || '';
          subParts.push(t('settings.loraNotInLibrary'));
          if (en.path) subParts.push(en.path);
        }
        return `
          <div class="set-lora-item${selected ? ' is-selected' : ''}${!selected && full ? ' is-disabled' : ''}" data-lora-row="${esc(en.key)}">
            <label class="check">
              <input type="checkbox" data-lora-check="${esc(en.key)}"${selected ? ' checked' : ''}${!selected && full ? ' disabled' : ''} aria-label="${esc(t('settings.loraAttachAria', { name: en.name }))}">
              <span class="check-box" aria-hidden="true"></span>
            </label>
            <div class="set-lora-info">
              <span class="set-lora-name">${esc(en.name)}</span>
              <span class="set-lora-sub" title="${esc(titlePath)}">${esc(subParts.filter(Boolean).join(' · '))}</span>
            </div>
            <label class="set-lora-weight${weightBad ? ' is-invalid' : ''}">
              <span>${esc(t('settings.loraWeight'))}</span>
              <input class="input" type="text" inputmode="decimal" autocomplete="off" spellcheck="false" placeholder="1.0" data-lora-weight="${esc(en.key)}" value="${esc(weightStr)}" aria-label="${esc(t('settings.loraWeightAria', { name: en.name }))}"${selected ? '' : ' disabled'}>
            </label>
          </div>`;
      }).join('')}</div>`;
    }

    function updateLoraErrorBox() {
      if (!paneEl || activeTab !== 'loras') return;
      const box = paneEl.querySelector('[data-lora-errbox]');
      if (!box) return;
      const msgs = loraIssues(form);
      box.innerHTML = msgs.length
        ? `<div class="set-note is-warn">${icon('triangle-alert', 14)}<div>${msgs.map((m) => `<div>${esc(m)}</div>`).join('')}</div></div>`
        : '';
      paneEl.querySelectorAll('[data-lora-row]').forEach((row) => {
        const key = row.dataset.loraRow;
        const entry = (form.default_loras || []).find((e) => loraKey(e) === key);
        const bad = Boolean(entry && loraWeightIssue(entry));
        const wrap = row.querySelector('.set-lora-weight');
        if (wrap) wrap.classList.toggle('is-invalid', bad);
        const input = row.querySelector('[data-lora-weight]');
        if (input) {
          if (bad) input.setAttribute('aria-invalid', 'true');
          else input.removeAttribute('aria-invalid');
        }
      });
    }

    function refreshLoraSelectionUi() {
      if (!paneEl || activeTab !== 'loras') return;
      const list = form.default_loras || [];
      const count = list.length;
      const full = count >= MAX_LORAS;
      paneEl.querySelectorAll('[data-lora-row]').forEach((row) => {
        const key = row.dataset.loraRow;
        const entry = list.find((e) => loraKey(e) === key);
        const selected = Boolean(entry);
        row.classList.toggle('is-selected', selected);
        row.classList.toggle('is-disabled', !selected && full);
        const cb = row.querySelector('[data-lora-check]');
        if (cb) {
          cb.checked = selected;
          cb.disabled = !selected && full;
        }
        const input = row.querySelector('[data-lora-weight]');
        if (input) {
          const wasDisabled = input.disabled;
          input.disabled = !selected;
          if (selected) {
            if (wasDisabled) input.value = fmtWeightInput(entry.weight);
          } else {
            input.value = '1.0';
          }
        }
      });
      const counter = paneEl.querySelector('[data-lora-count]');
      if (counter) {
        counter.textContent = t('settings.loraCounter', { count, max: MAX_LORAS });
        counter.classList.toggle('is-full', full);
      }
      updateLoraErrorBox();
    }

    function setLoraSelected(key, on) {
      const list = form.default_loras;
      const idx = list.findIndex((e) => loraKey(e) === key);
      if (on) {
        if (idx >= 0) return;
        if (list.length >= MAX_LORAS) {
          refreshLoraSelectionUi();
          ui.toast.warning(t('settings.loraMaxReached', { max: MAX_LORAS }));
          return;
        }
        const entry = loraEntries().find((x) => x.key === key);
        if (!entry) {
          refreshLoraSelectionUi();
          return;
        }
        list.push({ lora_id: entry.lora_id || '', path: entry.lora_id ? '' : (entry.path || ''), weight: 1.0 });
      } else {
        if (idx < 0) return;
        list.splice(idx, 1);
      }
      clearFieldError('default_loras');
      refreshLoraSelectionUi();
      afterChange();
    }

    function onLoraWeightInput(el) {
      const key = el.dataset.loraWeight;
      const entry = (form.default_loras || []).find((e) => loraKey(e) === key);
      if (!entry) return;
      entry.weight = el.value;
      clearFieldError('default_loras');
      updateLoraErrorBox();
      afterChange();
    }

    function updateLoraHeadButtons() {
      if (!paneEl) return;
      paneEl.querySelectorAll('[data-act="import-lora"]').forEach((btn) => {
        btn.disabled = importLoraBusy;
        btn.innerHTML = importLoraBusy
          ? `${ui.spinner(14)}<span>${esc(t('settings.loraImporting'))}</span>`
          : `${icon('plus', 15)}<span>${esc(t('settings.loraImport'))}</span>`;
      });
    }

    function loraRowHtml(l, anyOpBusy) {
      const busyRemove = removeLoraBusyId === l.id;
      const name = l.name || l.file_name || l.id;
      const disabledAttr = anyOpBusy ? ' disabled' : '';
      const status = l.status || 'unverified';
      const msgClass = status === 'unsupported' || status === 'missing' ? ' is-danger' : (status === 'ready' ? ' is-muted' : '');
      return `
        <div class="set-lib-row is-${esc(status)}${busyRemove ? ' is-busy' : ''}">
          <div class="set-lib-icon">${icon('layers', 17)}</div>
          <div class="set-lib-main">
            <div class="set-lib-title-row">
              <span class="set-lib-name">${esc(name)}</span>
              <span class="badge ${statusTone(status)}">${esc(statusLabel(status))}</span>
            </div>
            <div class="set-lib-file" title="${esc(l.path || '')}">${esc(l.path || l.file_name || '')}</div>
            <div class="set-lib-meta">
              <span>${esc(fmtBytes(l.size_bytes))}</span>
              ${l.added_at ? `<span class="sep">·</span><span>${esc(fmtDateTime(l.added_at, langRu() ? 'ru' : 'en'))}</span>` : ''}
            </div>
            ${l.message ? `<div class="set-lib-msg${msgClass}">${esc(l.message)}</div>` : ''}
          </div>
          <div class="set-lib-row-actions">
            <button type="button" class="btn btn-ghost btn-sm btn-danger-soft" data-act="remove-lora" data-id="${esc(l.id)}"${disabledAttr}>${busyRemove ? ui.spinner(13) : icon('trash-2', 14)}<span>${esc(t('common.action.remove'))}</span></button>
          </div>
        </div>`;
    }

    function renderLorasLib() {
      if (!paneEl || activeTab !== 'loras') return;
      const host = paneEl.querySelector('[data-loras-lib]');
      if (!host) return;
      const loras = getState().loras || [];
      const anyOpBusy = importLoraBusy || removeLoraBusyId !== null;
      const parts = [];
      if (importLoraBusy) parts.push(importBusyHtml(t('settings.loraImportBusy'), t('settings.loraImportBusyHint')));
      if (!loras.length) {
        parts.push(`<div class="set-lib-empty">${ui.emptyState({
          icon: 'layers',
          title: t('settings.loraEmptyTitle'),
          text: t('settings.loraEmptyText'),
          action: `<button type="button" class="btn btn-primary" data-act="import-lora"${importLoraBusy ? ' disabled' : ''}>${icon('plus', 15)}<span>${esc(t('settings.loraImport'))}</span></button>`,
        })}</div>`);
      } else {
        parts.push(`<div class="set-lib-list">${loras.map((l) => loraRowHtml(l, anyOpBusy)).join('')}</div>`);
      }
      host.innerHTML = parts.join('');
      updateLoraHeadButtons();
    }

    async function importLora() {
      if (importLoraBusy || removeLoraBusyId) return;
      let picked;
      try {
        picked = await api.pickFile('lora', false, t('settings.loraPickTitle'));
      } catch (err) {
        ui.toast.error(t('settings.loraImportFailed'), { detail: api.humanError(err) });
        return;
      }
      const path = Array.isArray(picked) ? picked[0] : (picked || '');
      if (!path || destroyed) return;
      const beforeIds = new Set((getState().loras || []).map((l) => l.id));
      importLoraBusy = true;
      renderLorasLib();
      try {
        await api.request({ cmd: 'IMPORT_LORA', path, copy_to_library: Boolean(form.copy_imports_to_library) }, 300000);
        if (destroyed) return;
        try { await actions.refreshLoras(); } catch { /* ignore */ }
        if (destroyed) return;
        const loras = getState().loras || [];
        const fresh = loras.find((l) => !beforeIds.has(l.id)) || loras.find((l) => l.path === path || l.file_name === basename(path)) || null;
        if (fresh) {
          const name = fresh.name || fresh.file_name || fresh.id;
          const detail = fresh.message || '';
          const extra = detail ? { detail } : {};
          if (fresh.status === 'ready') ui.toast.success(t('settings.loraImportedReady', { name }), extra);
          else ui.toast.info(t('settings.loraImportedStatus', { name, status: statusLabel(fresh.status) }), extra);
        } else {
          ui.toast.success(t('settings.loraImportedReady', { name: basename(path) }));
        }
      } catch (err) {
        if (!destroyed) ui.toast.error(t('settings.loraImportFailed'), { detail: api.humanError(err) });
      } finally {
        importLoraBusy = false;
        if (!destroyed) {
          renderLorasLib();
          updateLoraErrorBox();
        }
      }
    }

    async function removeLora(id) {
      if (removeLoraBusyId || importLoraBusy) return;
      const l = (getState().loras || []).find((x) => x.id === id);
      if (!l) return;
      const name = l.name || l.file_name || l.id;
      const ok = await ui.confirmDelete({ title: t('settings.loraRemoveTitle'), message: t('settings.loraRemoveConfirm', { name }) });
      if (!ok || destroyed) return;
      removeLoraBusyId = id;
      renderLorasLib();
      try {
        await api.request({ cmd: 'REMOVE_LORA', lora_id: id });
        if (destroyed) return;
        try { await actions.refreshLoras(); } catch { /* ignore */ }
        if (destroyed) return;
        const before = form.default_loras.length;
        form.default_loras = form.default_loras.filter((e) => e.lora_id !== id);
        if (form.default_loras.length !== before) clearFieldError('default_loras');
        ui.toast.success(t('settings.loraRemoved'), { detail: name });
      } catch (err) {
        if (!destroyed) ui.toast.error(t('settings.loraRemoveFailed'), { detail: api.humanError(err) });
      } finally {
        removeLoraBusyId = null;
        if (!destroyed) {
          renderPane();
          afterChange();
        }
      }
    }

    /* ------------------------- Theme, setup, saving ------------------------- */
    function setTheme(value, opts = {}) {
      if (!THEMES.includes(value)) return;
      form.theme = value;
      if (paneEl) {
        paneEl.querySelectorAll('[data-theme-opt]').forEach((card) => {
          const on = card.dataset.themeOpt === value;
          card.classList.toggle('active', on);
          card.setAttribute('aria-checked', on ? 'true' : 'false');
          card.tabIndex = on ? 0 : -1;
          if (on && opts.focus) {
            try { card.focus({ preventScroll: true }); } catch { /* ignore */ }
          }
        });
      }
      try { actions.applyThemeSetting(value); } catch { /* ignore */ }
      afterChange();
    }

    async function runSetup() {
      if (saving) return;
      try {
        await actions.restartOnboarding();
        navigate('setup');
      } catch (err) {
        if (!destroyed) ui.toast.error(t('settings.setupFailed'), { detail: api.humanError(err) });
      }
    }

    function resetForm() {
      if (saving) return;
      const s = getState().settings || {};
      form = formFromSettings(s);
      fieldErrors = {};
      try { actions.applyThemeSetting(s.theme || 'system'); } catch { /* ignore */ }
      renderPane();
      updateSaveUi();
    }

    function setCollapseOpen(tab, key, open) {
      openState[`${tab}:${key}`] = Boolean(open);
      const section = paneEl?.querySelector(`[data-collapse="${tab}:${key}"]`);
      if (!section) return;
      section.classList.toggle('is-open', Boolean(open));
      const head = section.querySelector('.set-collapse-head');
      if (head) head.setAttribute('aria-expanded', open ? 'true' : 'false');
    }

    function toggleCollapse(tab, key) {
      setCollapseOpen(tab, key, !isCollapseOpen(tab, key));
    }

    function focusFirstError(first) {
      if (!paneEl || !first) return;
      const collapseFor = {
        steps: ['generation', 'sampling'],
        cfg_scale: ['generation', 'sampling'],
        seed: ['generation', 'sampling'],
        width: ['generation', 'size'],
        height: ['generation', 'size'],
        quiet_threads: ['performance', 'quietLimits'],
        quiet_memory_limit_mb: ['performance', 'quietLimits'],
        quiet_gpu_limit_mb: ['performance', 'quietLimits'],
      };
      const target = collapseFor[first.field];
      if (target) setCollapseOpen(target[0], target[1], true);
      let el = paneEl.querySelector(`[data-field="${first.field}"]`);
      if (!el) el = paneEl.querySelector('.set-lora-weight.is-invalid input') || paneEl.querySelector('[data-lora-errbox] .set-note');
      if (!el) return;
      try {
        el.scrollIntoView({ block: 'center', behavior: 'smooth' });
        el.focus({ preventScroll: true });
      } catch { /* ignore */ }
    }

    async function saveForm() {
      if (saving || destroyed) return;
      const check = validateSource(form);
      if (!check.ok) {
        fieldErrors = {};
        for (const e of check.errors) if (!fieldErrors[e.field]) fieldErrors[e.field] = e.msg;
        const first = check.errors[0];
        if (first.cat !== activeTab) switchTab(first.cat, { keepErrors: true, scroll: true });
        else renderPane();
        focusFirstError(first);
        ui.toast.error(t('settings.errTitle'), { detail: first.msg });
        return;
      }
      fieldErrors = {};
      const next = buildNext();
      saving = true;
      updateSaveUi();
      try {
        const saved = await actions.updateSettings(next);
        // Folder paths may have changed; rescan both libraries in parallel.
        actions.refreshModels().catch(() => {});
        actions.refreshLoras().catch(() => {});
        ui.toast.success(t('common.toast.settingsSaved'));
        if (destroyed) return;
        form = formFromSettings(saved || getState().settings || {});
        saving = false;
        lastDirty = false;
        renderPane();
        updateSaveUi();
      } catch (err) {
        if (destroyed) return;
        saving = false;
        updateSaveUi();
        ui.toast.error(t('settings.errSaveFailed'), { detail: api.humanError(err) });
      }
    }

    function applySizePreset(w, h) {
      if (!Number.isFinite(w) || !Number.isFinite(h)) return;
      form.width = String(w);
      form.height = String(h);
      clearFieldError('width');
      clearFieldError('height');
      const wi = paneEl?.querySelector('[data-field="width"]');
      const hi = paneEl?.querySelector('[data-field="height"]');
      if (wi) wi.value = form.width;
      if (hi) hi.value = form.height;
      refreshGenerationMeta();
      afterChange();
    }

    function updateRotationHint() {
      const host = paneEl?.querySelector('[data-rotation-hint]');
      if (!host) return;
      const text = rotationHintText();
      host.hidden = !text;
      const span = host.querySelector('span');
      if (span) span.textContent = text;
    }

    function refreshQuietMeta() {
      const el = paneEl?.querySelector('[data-collapse="performance:quietLimits"] .set-collapse-meta');
      if (el) el.textContent = quietMetaText();
    }

    function syncWallpaperDeps() {
      if (!paneEl || activeTab !== 'wallpaper') return;
      const on = Boolean(form.auto_fit_desktop);
      const up = paneEl.querySelector('[data-switch="upscale_to_desktop"]');
      if (up) up.disabled = !on;
      const row = paneEl.querySelector('[data-toggle-row="upscale_to_desktop"]');
      if (row) row.classList.toggle('is-disabled', !on);
    }

    function syncVaeUi() {
      if (!paneEl || activeTab !== 'advanced') return;
      const val = String(form.vae_path || '');
      const trimmed = val.trim();
      const meta = paneEl.querySelector('[data-collapse="advanced:vae"] .set-collapse-meta');
      if (meta) meta.textContent = trimmed ? basename(trimmed) : t('common.none');
      const clearBtn = paneEl.querySelector('[data-act="clear-vae"]');
      if (clearBtn) clearBtn.disabled = !trimmed;
      const input = paneEl.querySelector('[data-field="vae_path"]');
      if (input && input.value !== val) input.value = val;
    }

    function syncAdvancedMeta() {
      if (!paneEl || activeTab !== 'advanced') return;
      const el = paneEl.querySelector('[data-collapse="advanced:season"] .set-collapse-meta');
      if (el) el.textContent = advancedSeasonMeta();
      const hint = paneEl.querySelector('[data-field-hint="season_override"]');
      if (hint) hint.textContent = seasonFieldHint();
      const seasonSel = selectRefs.season_override;
      if (seasonSel) seasonSel.setOptions(seasonOptions(form.hemisphere), form.season_override);
    }

    async function browseVae() {
      let picked;
      try {
        picked = await api.pickFile('vae', false, t('settings.vaePickTitle'));
      } catch (err) {
        ui.toast.error(api.humanError(err));
        return;
      }
      const path = Array.isArray(picked) ? picked[0] : (picked || '');
      if (!path || destroyed) return;
      form.vae_path = path;
      clearFieldError('vae_path');
      syncVaeUi();
      afterChange();
    }

    function clearVae() {
      form.vae_path = '';
      clearFieldError('vae_path');
      syncVaeUi();
      afterChange();
    }

    /* ------------------------------- Paths ---------------------------------- */
    function refreshStorageRow(key, focusAct = '') {
      if (!paneEl || activeTab !== 'storage') return;
      if (!STORAGE_KEYS.includes(key)) return;
      const current = paneEl.querySelector(`[data-storage-row="${key}"]`);
      if (!current) return;
      const active = document.activeElement;
      let focusAction = focusAct;
      if (!focusAction && active instanceof Element && current.contains(active)) {
        focusAction = active.closest('[data-act]')?.dataset.act || '';
      }
      const tpl = document.createElement('template');
      tpl.innerHTML = storageRowHtml(key).trim();
      const next = tpl.content.firstElementChild;
      if (!next) return;
      current.replaceWith(next);
      if (focusAction) {
        const btn = next.querySelector(`[data-act="${focusAction}"]`);
        if (btn && !btn.disabled) {
          try { btn.focus({ preventScroll: true }); } catch { /* ignore */ }
        }
      }
    }

    async function pickStorageDir(key) {
      const field = storageDirField(key);
      if (!field || saving) return;
      let picked;
      try {
        picked = await api.pickFolder(t(`settings.${key}PickTitle`));
      } catch (err) {
        if (!destroyed) ui.toast.error(t('settings.folderPickFailed'), { detail: api.humanError(err) });
        return;
      }
      const path = typeof picked === 'string' ? picked.trim() : '';
      if (!path || destroyed) return;
      form[field] = path;
      clearFieldError(field);
      refreshStorageRow(key, 'pick-dir');
      afterChange();
    }

    function resetStorageDir(key) {
      const field = storageDirField(key);
      if (!field || saving) return;
      if (!String(form[field] ?? '').trim()) return;
      form[field] = '';
      clearFieldError(field);
      refreshStorageRow(key, 'pick-dir');
      afterChange();
    }

    function onCopyPath(key) {
      const path = storageDisplayPath(key);
      if (path) ui.copyTextToClipboard(path, t('settings.copied'));
    }

    function onOpenPath(key) {
      const path = storageDisplayPath(key);
      if (path) ui.openFolderWithToast(path);
    }

    function openModelsFolder() {
      const s = getState();
      const path = s.modelsDir || (s.boot && s.boot.modelsDir) || '';
      if (path) ui.openFolderWithToast(path);
    }

    function openLorasFolder() {
      const s = getState();
      const path = s.lorasDir || (s.boot && s.boot.lorasDir) || '';
      if (path) ui.openFolderWithToast(path);
    }

    function onSwitchChanged(name) {
      if (name === 'auto_fit_desktop') syncWallpaperDeps();
      afterChange();
    }

    /* ------------------------------- Events --------------------------------- */
    function onClick(event) {
      if (destroyed) return;
      const target = event.target instanceof Element ? event.target : null;
      if (!target || !pageRoot.contains(target)) return;

      const sw = target.closest('[data-switch]');
      if (sw) {
        if (sw.disabled) return;
        const name = sw.dataset.switch;
        if (name === 'http_api_enabled' || !(name in form)) return;
        const next = toggleSwitch(sw);
        form[name] = next;
        onSwitchChanged(name);
        return;
      }

      const toggleRow = target.closest('[data-toggle-row]');
      if (toggleRow) {
        if (target.closest('button, a, input, textarea, select, label, .select')) return;
        const name = toggleRow.dataset.toggleRow;
        const swEl = toggleRow.querySelector(`[data-switch="${name}"]`);
        if (!swEl || swEl.disabled || !(name in form)) return;
        const next = toggleSwitch(swEl);
        form[name] = next;
        onSwitchChanged(name);
        return;
      }

      const loraRow = target.closest('[data-lora-row]');
      if (loraRow) {
        if (target.closest('input, label, button')) return;
        const key = loraRow.dataset.loraRow;
        const selected = (form.default_loras || []).some((e) => loraKey(e) === key);
        setLoraSelected(key, !selected);
        return;
      }

      const actEl = target.closest('[data-act]');
      if (!actEl || actEl.disabled) return;
      const act = actEl.dataset.act;
      if (act === 'tab') {
        switchTab(actEl.dataset.tab);
      } else if (act === 'theme') {
        setTheme(actEl.dataset.themeOpt);
      } else if (act === 'toggle-collapse') {
        toggleCollapse(actEl.dataset.collapseTab, actEl.dataset.collapseKey);
      } else if (act === 'run-setup') {
        runSetup();
      } else if (act === 'reset') {
        resetForm();
      } else if (act === 'save') {
        saveForm();
      } else if (act === 'size-preset') {
        applySizePreset(Number(actEl.dataset.w), Number(actEl.dataset.h));
      } else if (act === 'browse-vae') {
        browseVae();
      } else if (act === 'clear-vae') {
        clearVae();
      } else if (act === 'open-models-folder') {
        openModelsFolder();
      } else if (act === 'import-model') {
        importModel();
      } else if (act === 'validate-model') {
        validateModel(actEl.dataset.id);
      } else if (act === 'make-default') {
        makeDefault(actEl.dataset.id);
      } else if (act === 'remove-model') {
        removeModel(actEl.dataset.id);
      } else if (act === 'inherit-loras') {
        openModelLorasModal(actEl.dataset.id);
      } else if (act === 'open-loras-folder') {
        openLorasFolder();
      } else if (act === 'import-lora') {
        importLora();
      } else if (act === 'remove-lora') {
        removeLora(actEl.dataset.id);
      } else if (act === 'copy-path') {
        onCopyPath(actEl.dataset.key);
      } else if (act === 'open-path') {
        onOpenPath(actEl.dataset.key);
      } else if (act === 'pick-dir') {
        pickStorageDir(actEl.dataset.key);
      } else if (act === 'reset-dir') {
        resetStorageDir(actEl.dataset.key);
      } else if (act === 'open-logs') {
        onOpenPath('logsDir');
      } else if (act === 'open-data') {
        onOpenPath('dataDir');
      } else if (act === 'update-check') {
        onUpdateCheck();
      } else if (act === 'update-download') {
        onUpdateDownload();
      } else if (act === 'update-cancel') {
        onUpdateCancelDownload();
      } else if (act === 'update-discard') {
        onUpdateDiscard();
      } else if (act === 'update-install') {
        onUpdateInstall();
      }
    }

    function onInput(event) {
      const el = event.target;
      if (!(el instanceof HTMLElement)) return;
      if (el.matches('[data-lora-weight]')) {
        onLoraWeightInput(el);
        return;
      }
      const field = el.dataset.field;
      if (!field || !(field in form)) return;
      form[field] = el.value;
      clearFieldError(field);
      if (field === 'steps' || field === 'cfg_scale' || field === 'width' || field === 'height') refreshGenerationMeta();
      else if (field === 'rotation_interval_minutes') updateRotationHint();
      else if (field === 'quiet_threads' || field === 'quiet_memory_limit_mb') refreshQuietMeta();
      else if (field === 'vae_path') syncVaeUi();
      afterChange();
    }

    function onChange(event) {
      const el = event.target;
      if (el instanceof HTMLInputElement && el.matches('[data-lora-check]')) {
        setLoraSelected(el.dataset.loraCheck, el.checked);
      }
    }

    function onKeydown(event) {
      if (destroyed) return;
      const target = event.target instanceof Element ? event.target : null;
      if (!target) return;

      const navItem = target.closest('.set-nav-item');
      if (navItem && navEl && navEl.contains(navItem)) {
        const key = event.key;
        if (['ArrowDown', 'ArrowUp', 'ArrowRight', 'ArrowLeft', 'Home', 'End'].includes(key)) {
          event.preventDefault();
          const idx = CATEGORIES.findIndex((c) => c.id === activeTab);
          let nextIdx = idx;
          if (key === 'ArrowDown' || key === 'ArrowRight') nextIdx = (idx + 1) % CATEGORIES.length;
          else if (key === 'ArrowUp' || key === 'ArrowLeft') nextIdx = (idx - 1 + CATEGORIES.length) % CATEGORIES.length;
          else if (key === 'Home') nextIdx = 0;
          else if (key === 'End') nextIdx = CATEGORIES.length - 1;
          const nextId = CATEGORIES[nextIdx].id;
          if (nextId === activeTab) {
            navEl.querySelector(`[data-tab="${nextId}"]`)?.focus({ preventScroll: true });
          } else {
            switchTab(nextId, { focus: true });
          }
        }
        return;
      }

      const themeCard = target.closest('[data-theme-opt]');
      if (themeCard) {
        const key = event.key;
        if (['ArrowRight', 'ArrowDown', 'ArrowLeft', 'ArrowUp', 'Home', 'End'].includes(key)) {
          event.preventDefault();
          const idx = Math.max(0, THEMES.indexOf(form.theme));
          let nextIdx = idx;
          if (key === 'ArrowRight' || key === 'ArrowDown') nextIdx = (idx + 1) % THEMES.length;
          else if (key === 'ArrowLeft' || key === 'ArrowUp') nextIdx = (idx - 1 + THEMES.length) % THEMES.length;
          else if (key === 'Home') nextIdx = 0;
          else if (key === 'End') nextIdx = THEMES.length - 1;
          setTheme(THEMES[nextIdx], { focus: true });
        }
        return;
      }
    }

    function onGlobalKeydown(event) {
      if (destroyed) return;
      const mod = event.ctrlKey || event.metaKey;
      if (!mod || event.altKey || event.shiftKey) return;
      if (String(event.key).toLowerCase() !== 's') return;
      const modalRoot = document.getElementById('modal-root');
      const ctxRoot = document.getElementById('ctx-root');
      if ((modalRoot && modalRoot.childElementCount > 0) || (ctxRoot && ctxRoot.childElementCount > 0)) return;
      event.preventDefault();
      if (isDirty() && !saving) saveForm();
    }

    /* ------------------------------- Mount ---------------------------------- */
    renderShell();
    pageRoot.addEventListener('click', onClick);
    pageRoot.addEventListener('input', onInput);
    pageRoot.addEventListener('change', onChange);
    pageRoot.addEventListener('keydown', onKeydown);
    window.addEventListener('keydown', onGlobalKeydown, true);
    window.addEventListener('resize', onWindowResize);
    unsub = subscribe(onStore);
    refreshTabData(activeTab);

    return { destroy, onNavigate };
  },
};
