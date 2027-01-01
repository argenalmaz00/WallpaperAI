// Schedules page: list of automatic generation schedules + slide-over editor.

import { register, t } from '../i18n.js';
import { getState, setState, subscribe } from '../store.js';
import { request, humanError } from '../api.js';
import {
  refreshSchedules, refreshStatus, refreshJobs, refreshModels, refreshLoras, forceTick,
} from '../actions.js';
import { icon } from '../icons.js';
import {
  esc, fmtCountdown, fmtRelative, fmtDateTime, isoDate, parseIntStrict, pad2, basename, parseLocale, effectiveSeason,
} from '../format.js';
import * as ui from '../ui.js';
import { qs, qsa } from '../ui.js';
import { createSelect, switchHtml, setSwitch, toggleSwitch } from '../components.js';
import { navigate } from '../router.js';

/* ==========================================================================
   Localization
   ========================================================================== */
register('schedules', {
  en: {
    eyebrow: 'Automation',
    new: 'New schedule',
    pause: 'Pause',
    resume: 'Resume',
    pauseTip: 'Stop scheduled runs for now',
    resumeTip: 'Allow scheduled runs again',
    toastPaused: 'Scheduler paused',
    toastResumed: 'Scheduler resumed',
    pausedTitle: 'Scheduler is paused — due jobs will not start',
    pausedText: 'Enabled schedules keep their next run time, but nothing starts until you resume.',
    summaryActiveOne: '1 active',
    summaryActiveFew: '{count} active',
    summaryActiveMany: '{count} active',
    summaryNext: 'next run {when}',
    summaryNextDue: 'next run due now',
    summaryPaused: 'scheduler paused',
    summaryNoNext: 'no upcoming runs',
    summaryNone: 'No schedules yet',
    runNow: 'Run now',
    jobRunning: 'Running',
    jobQueued: 'Queued',
    jobRunningTip: 'A wallpaper from this schedule is being generated right now',
    jobQueuedTip: 'A wallpaper from this schedule is waiting in the generation queue',
    moreActions: 'More schedule actions',
    toggleAria: 'Enable or disable “{name}”',
    nextRun: 'Next run',
    lastRun: 'Last run',
    notScheduled: 'Not scheduled',
    never: 'Never',
    nextPausedTip: 'The scheduler is paused, so this run will not start on time.',
    atTime: 'at {time}',
    everyMinOne: 'every minute',
    everyMinFew: 'every {n} minutes',
    everyMinMany: 'every {n} minutes',
    everyHourOne: 'every hour',
    everyHourFew: 'every {n} hours',
    everyHourMany: 'every {n} hours',
    everyDayOne: 'every day',
    everyDayFew: 'every {n} days',
    everyDayMany: 'every {n} days',
    everyN: 'every {n} min',
    promptSeasonalAuto: 'Built-in seasonal prompt',
    promptNone: 'No prompt',
    promptRandomList: 'Random prompt · {count}',
    flagApply: 'Apply',
    tipApply: 'The generated image is set as desktop wallpaper',
    tipApplyLock: 'The generated image is set as the lock screen',
    tipApplyBoth: 'The generated image is set as desktop wallpaper and lock screen',
    flagQuiet: 'Quiet',
    tipQuiet: 'Runs with fewer threads and low priority',
    condLocked: 'Only when locked',
    condLockedTip: 'Runs only while the desktop is locked.',
    condIdle: 'Only when idle',
    condIdleMin: 'Only when idle ≥ {min} min',
    condIdleTip: 'Runs only when there is no keyboard or mouse input.',
    condIdleMinTip: 'Runs only after at least {min} min without keyboard or mouse input.',
    condCpu: 'CPU ≤ {value}%',
    condCpuTip: 'Runs only while CPU load is at or below {value}%.',
    condGpu: 'GPU ≤ {value}%',
    condGpuTip: 'Runs only while GPU load is at or below {value}%.',
    condRam: 'RAM ≥ {value} MB',
    condRamTip: 'Runs only while at least {value} MB of RAM is free.',
    waitingConditions: 'Waiting for conditions',
    waitingConditionsTip: 'The scheduled time has arrived, but the run is waiting for its run conditions to be met.',
    generatingNow: 'Generating now',
    generatingNowTip: 'A wallpaper from this schedule is being generated right now',
    waitingPrefix: 'Waiting: {reason}',
    waitShortLocked: 'desktop lock',
    waitShortIdle: 'PC idle',
    waitShortCpu: 'CPU load',
    waitShortGpu: 'GPU load',
    waitShortGpuUnavailable: 'GPU load unavailable',
    waitShortRam: 'free RAM',
    waitShortBusy: 'another job',
    waitShortBattery: 'AC power',
    waitShortMemory: 'memory',
    waitShortNoUser: 'user sign-in',
    waitShortPaused: 'scheduler paused',
    waitShortGeneric: 'conditions',
    waitLockedTip: 'The scheduled time has arrived. The run will start once the desktop is locked.',
    waitIdleTip: 'The scheduled time has arrived. Waiting for at least {min} min without keyboard or mouse input.',
    waitCpuTip: 'Waiting for CPU load to drop to {value}% or lower.',
    waitGpuTip: 'Waiting for GPU load to drop to {value}% or lower.',
    waitGpuUnavailableTip: 'GPU load could not be measured; the run will start when it becomes available.',
    waitRamTip: 'Waiting for at least {value} MB of free RAM.',
    waitBusyTip: 'Another generation job is running or queued; the run will start when it finishes.',
    waitBatteryTip: 'The PC is running on battery power; the run will start when AC power is connected.',
    waitMemoryTip: 'Not enough free memory to start the run; waiting for memory to free up.',
    waitNoUserTip: 'No interactive user is signed in; the run will start once someone signs in.',
    waitPausedTip: 'The scheduler is paused; resume it to allow the run to start.',
    summaryNextWaiting: 'next run waiting for conditions',
    summaryNextWaitingReason: 'next run waiting: {reason}',
    emptyTitle: 'No schedules yet',
    emptyText: 'Create a schedule and Wallpaper AI will generate fresh wallpapers at the right time — daily, weekly, or whenever your PC is idle.',
    emptyCta: 'Create schedule',
    toastEnabled: '“{name}” enabled',
    toastDisabled: '“{name}” disabled',
    toastRunQueued: '“{name}” queued for an immediate run',
    toastDeleted: '“{name}” deleted',
    toastCreated: 'Schedule created',
    toastUpdated: 'Schedule updated',
    deleteTitle: 'Delete schedule?',
    deleteMessage: '“{name}” will be permanently deleted. Wallpapers it generated stay in your history.',
    deleteAction: 'Delete schedule',
    newTitle: 'New schedule',
    editTitle: 'Edit schedule',
    newSub: 'Wallpapers will be generated automatically on this schedule',
    editSub: 'Changes take effect from the next run',
    createBtn: 'Create schedule',
    saveBtn: 'Save changes',
    secBasics: 'Basics',
    secWhen: 'When',
    secPrompt: 'Prompt',
    secGeneration: 'Generation overrides',
    secLoras: 'LoRA adapters',
    secConditions: 'Run conditions',
    conditionsAndNote: 'All enabled conditions are checked together: the run starts only when every one of them is met.',
    secOutput: 'Output',
    fName: 'Name',
    fNamePh: 'e.g. Morning mountains',
    fEnabled: 'Enabled',
    fEnabledHint: 'Run this schedule automatically',
    modeGroupAria: 'Schedule mode',
    fDate: 'Date',
    fTime: 'Time',
    fWeekdays: 'Days of the week',
    fSeason: 'Season',
    hOnce: 'Runs once at the chosen date and time.',
    hDaily: 'Runs every day at this time.',
    hWeekly: 'Runs on the selected days at this time.',
    hSeasonal: 'Runs on the first day of the season at this time. Auto uses the current season.',
    hInterval: 'Counts from the previous run; the first run happens after one interval.',
    hIdle: 'Runs while the PC is idle and all conditions below are met. After a run, the next one waits at least 30 minutes.',
    idleWhenNote: 'Fires while the PC is idle: no keyboard or mouse input, or the screen is locked. All conditions below are checked together.',
    idleSummary: 'While the PC is idle',
    fInterval: 'Interval',
    unitMin: 'min',
    intervalBad: 'Enter a whole number of minutes, 1 or more',
    fPrompt: 'Prompt',
    promptPh: 'Describe the wallpaper to generate…',
    promptPhSeasonal: 'Leave empty for the built-in seasonal prompt',
    promptHintDefault: 'Used for every run of this schedule.',
    promptHintSeasonal: 'Empty — a built-in prompt for the selected season is used.',
    promptModeAria: 'Prompt mode',
    promptModeFixed: 'Single prompt',
    promptModeRandom: 'Random prompts',
    promptRandomHint: 'One prompt is picked at random for each run; each prompt can have its own negative prompt.',
    promptListEmptyTitle: 'Prompt list is empty',
    promptListEmptyText: 'Add one or more prompts — one will be picked at random on each run.',
    promptAdd: 'Add prompt',
    promptCount: 'Prompts: {count} · one is picked at random on each run',
    promptEdit: 'Edit prompt',
    promptDelete: 'Delete prompt',
    promptNegativePreview: 'Negative: {text}',
    promptDialogAddTitle: 'Add prompt',
    promptDialogEditTitle: 'Edit prompt',
    promptRequired: 'Enter a prompt.',
    fNegative: 'Negative prompt',
    negativePh: 'What to avoid, e.g. blurry, text, watermark',
    negativeHint: 'Empty — the negative prompt from Settings is used.',
    genDefaultSub: 'Using Settings defaults',
    genOverrideOne: '1 override',
    genOverrideFew: '{count} overrides',
    genOverrideMany: '{count} overrides',
    optDefault: 'Default from settings',
    defaultModelNone: 'No default model selected',
    nowValue: 'Now: {value}',
    fModel: 'Model',
    fBackend: 'Backend',
    fWidth: 'Width',
    fHeight: 'Height',
    fSteps: 'Steps',
    fSeed: 'Seed',
    fCfg: 'CFG scale',
    fSampler: 'Sampler',
    phRandom: 'Random',
    phDefault: 'Default',
    hSize: 'Blank — Settings default ({w}×{h}). Multiples of 8, 64–8192.',
    hGenNumeric: 'Blank fields use Settings defaults. Steps 1–150, CFG 0–30, seed −1 or a whole number.',
    backendAuto: 'Auto (fastest available)',
    backendAutoHint: 'Picks the best installed engine',
    backendCpu: 'CPU',
    backendCpuHint: 'Runs on the processor',
    backendCuda: 'CUDA',
    backendCudaHint: 'NVIDIA GPU via CUDA',
    backendVulkan: 'Vulkan',
    backendVulkanHint: 'GPU via Vulkan',
    optModelMissing: 'Not in the model library',
    searchPh: 'Search…',
    noResults: 'Nothing found',
    fLoraDefault: 'Use default LoRAs',
    loraDefaultHintList: 'From Settings: {list}',
    loraDefaultHintNone: 'No default LoRAs in Settings — this schedule runs without them.',
    loraSummaryDefault: 'Defaults from Settings',
    loraSummaryNone: 'Off — no adapters',
    loraSelected: '{n} selected',
    loraEmpty: 'No LoRA adapters in your library yet. Add them in Settings to use them in schedules.',
    openSettings: 'Open Settings',
    loraWeightAria: 'Weight for {name}',
    loraLimitReached: '16 selected — limit reached.',
    loraUnknown: 'Not in library',
    loraNoId: 'Adapter without an ID',
    fRequireIdle: 'Only when the PC is idle',
    fRequireIdleHint: 'Wait until there is no keyboard or mouse input.',
    fMinIdle: 'Minimum idle time',
    fRequireLocked: 'Only when the desktop is locked',
    fRequireLockedHint: 'Start only while the Windows session is locked.',
    fMaxCpu: 'Max CPU load',
    fMaxCpuHint: 'Skip the run while CPU usage is higher. 0 — no limit.',
    fMaxGpu: 'Max GPU load',
    fMaxGpuHint: 'Skip the run while GPU usage is higher. 0 — no limit.',
    fMaxGpuCpuHint: 'GPU condition is unavailable with the CPU backend.',
    fMinRam: 'Minimum free RAM',
    fMinRamHint: 'Skip the run when less memory is available. 0 — no limit.',
    unitMb: 'MB',
    fQuiet: 'Quiet mode',
    fQuietHint: 'Fewer threads and lower priority so the PC stays responsive.',
    fApply: 'Apply after generation',
    fApplyHint: 'Set the generated image as wallpaper after the run.',
    fApplyTarget: 'Destination',
    fApplyTargetHint: 'Where the finished image is applied.',
    targetDesktop: 'Desktop',
    targetDesktopHint: 'Set as desktop wallpaper',
    targetLock: 'Lock screen',
    targetLockHint: 'Set as lock-screen image',
    targetBoth: 'Desktop + lock screen',
    targetBothHint: 'Set both desktop wallpaper and lock-screen image',
    notFound: 'This schedule no longer exists',
    optUnknown: 'Current value (not in the list)',
    errPromptRequired: 'Enter a prompt for this schedule',
    errPromptListEmpty: 'Add at least one prompt to the random prompt list',
    errSampler: 'Unknown sampler: {sampler}',
    errMode: 'Choose a schedule mode',
    errName: 'Schedule name must not be empty',
    errTime: 'Time must be in HH:MM format',
    errDate: 'Date must be in YYYY-MM-DD format',
    errPast: 'The selected date and time are in the past',
    errWeekdays: 'Select at least one weekday',
    errInterval: 'Interval must be at least 1 minute',
    errBackend: 'Unknown backend for schedule: {backend}',
    errWidth: 'Width must be a whole number from 64 to 8192',
    errHeight: 'Height must be a whole number from 64 to 8192',
    errMult8: 'Width and height must be multiples of 8',
    errResolution: 'Resolution is too large — memory requirements would be excessive',
    errSteps: 'Steps must be between 1 and 150',
    errSeed: 'Seed must be −1 or a whole number',
    errCfg: 'CFG scale must be between 0 and 30',
    errLoraCount: 'At most 16 LoRA adapters can be attached to a schedule',
    errLoraWeight: 'LoRA weight must be between −4 and 4',
    errLoraWeightNum: 'LoRA weight must be a number',
    errLoraRef: 'LoRA reference has neither an id nor a path',
    errMaxCpu: 'CPU condition must be between 0 and 100 percent',
    errMaxGpu: 'GPU condition must be between 0 and 100 percent',
    errMinRam: 'Free RAM must be a whole number of megabytes, 0 or more',
    errMinIdle: 'Minimum idle minutes must be a whole number, 1 or more',
    errPromptLong: 'Prompt is too long (max 8000 bytes)',
  },
  ru: {
    eyebrow: 'Автоматизация',
    new: 'Новое расписание',
    pause: 'Пауза',
    resume: 'Возобновить',
    pauseTip: 'Временно остановить запуски по расписанию',
    resumeTip: 'Снова разрешить запуски по расписанию',
    toastPaused: 'Расписание поставлено на паузу',
    toastResumed: 'Расписание возобновлено',
    pausedTitle: 'Расписание на паузе — задачи не запускаются',
    pausedText: 'Включённые расписания сохраняют время следующего запуска, но ничего не запустится до возобновления.',
    summaryActiveOne: '1 активное',
    summaryActiveFew: '{count} активных',
    summaryActiveMany: '{count} активных',
    summaryNext: 'ближайший запуск {when}',
    summaryNextDue: 'ближайший запуск уже сейчас',
    summaryPaused: 'расписание на паузе',
    summaryNoNext: 'запусков не запланировано',
    summaryNone: 'Расписаний пока нет',
    runNow: 'Запустить сейчас',
    jobRunning: 'Выполняется',
    jobQueued: 'В очереди',
    jobRunningTip: 'Обои по этому расписанию сейчас генерируются',
    jobQueuedTip: 'Обои по этому расписанию ожидают в очереди на генерацию',
    moreActions: 'Другие действия',
    toggleAria: 'Включить или отключить «{name}»',
    nextRun: 'Следующий запуск',
    lastRun: 'Последний запуск',
    notScheduled: 'Не запланирован',
    never: 'Никогда',
    nextPausedTip: 'Расписание на паузе, поэтому запуск не начнётся вовремя.',
    atTime: 'в {time}',
    everyMinOne: 'каждую минуту',
    everyMinFew: 'каждые {n} минуты',
    everyMinMany: 'каждые {n} минут',
    everyHourOne: 'каждый час',
    everyHourFew: 'каждые {n} часа',
    everyHourMany: 'каждые {n} часов',
    everyDayOne: 'каждый день',
    everyDayFew: 'каждые {n} дня',
    everyDayMany: 'каждые {n} дней',
    everyN: 'каждые {n} мин',
    promptSeasonalAuto: 'Встроенный сезонный prompt',
    promptNone: 'Без prompt',
    promptRandomList: 'Случайный prompt · {count}',
    flagApply: 'Обои',
    tipApply: 'Готовое изображение устанавливается на рабочий стол',
    tipApplyLock: 'Готовое изображение устанавливается на экран блокировки',
    tipApplyBoth: 'Готовое изображение устанавливается на рабочий стол и экран блокировки',
    flagQuiet: 'Тихий',
    tipQuiet: 'Запуск с меньшим числом потоков и низким приоритетом',
    condLocked: 'Только при блокировке',
    condLockedTip: 'Запуск начнётся только при заблокированном экране.',
    condIdle: 'Только при простое',
    condIdleMin: 'Только при простое ≥ {min} мин',
    condIdleTip: 'Запуск начнётся только при отсутствии ввода с клавиатуры и мыши.',
    condIdleMinTip: 'Запуск начнётся только после ≥ {min} мин без ввода с клавиатуры и мыши.',
    condCpu: 'CPU ≤ {value}%',
    condCpuTip: 'Запуск начнётся, только когда загрузка CPU не выше {value}%.',
    condGpu: 'GPU ≤ {value}%',
    condGpuTip: 'Запуск начнётся, только когда загрузка GPU не выше {value}%.',
    condRam: 'RAM ≥ {value} МБ',
    condRamTip: 'Запуск начнётся, только когда свободно не менее {value} МБ RAM.',
    waitingConditions: 'Ожидает условий',
    waitingConditionsTip: 'Запланированное время наступило, но запуск ждёт выполнения условий запуска.',
    generatingNow: 'Идёт генерация',
    generatingNowTip: 'Обои по этому расписанию сейчас генерируются',
    waitingPrefix: 'Ожидание: {reason}',
    waitShortLocked: 'блокировка экрана',
    waitShortIdle: 'простой ПК',
    waitShortCpu: 'загрузка CPU',
    waitShortGpu: 'загрузка GPU',
    waitShortGpuUnavailable: 'нет данных GPU',
    waitShortRam: 'свободная RAM',
    waitShortBusy: 'другая задача',
    waitShortBattery: 'питание от сети',
    waitShortMemory: 'память',
    waitShortNoUser: 'вход пользователя',
    waitShortPaused: 'пауза расписания',
    waitShortGeneric: 'условия',
    waitLockedTip: 'Время запуска наступило. Запуск начнётся, когда экран будет заблокирован.',
    waitIdleTip: 'Время запуска наступило. Ожидание не менее {min} мин без ввода с клавиатуры и мыши.',
    waitCpuTip: 'Ожидание снижения загрузки CPU до {value}% или ниже.',
    waitGpuTip: 'Ожидание снижения загрузки GPU до {value}% или ниже.',
    waitGpuUnavailableTip: 'Не удалось измерить загрузку GPU; запуск начнётся, когда данные станут доступны.',
    waitRamTip: 'Ожидание не менее {value} МБ свободной RAM.',
    waitBusyTip: 'Другая задача генерации выполняется или находится в очереди; запуск начнётся после её завершения.',
    waitBatteryTip: 'Компьютер работает от батареи; запуск начнётся после подключения к сети.',
    waitMemoryTip: 'Недостаточно свободной памяти для запуска; ожидание освобождения памяти.',
    waitNoUserTip: 'Интерактивный пользователь не вошёл в систему; запуск начнётся после входа.',
    waitPausedTip: 'Расписание на паузе; возобновите его, чтобы разрешить запуск.',
    summaryNextWaiting: 'ближайший запуск ожидает условий',
    summaryNextWaitingReason: 'ближайший запуск ожидает: {reason}',
    emptyTitle: 'Расписаний пока нет',
    emptyText: 'Создайте расписание — Wallpaper AI будет сама создавать новые обои в нужное время: ежедневно, по дням недели или когда компьютер простаивает.',
    emptyCta: 'Создать расписание',
    toastEnabled: '«{name}» включено',
    toastDisabled: '«{name}» выключено',
    toastRunQueued: '«{name}» поставлено в очередь на запуск',
    toastDeleted: '«{name}» удалено',
    toastCreated: 'Расписание создано',
    toastUpdated: 'Расписание сохранено',
    deleteTitle: 'Удалить расписание?',
    deleteMessage: '«{name}» будет удалено безвозвратно. Созданные им обои останутся в истории.',
    deleteAction: 'Удалить расписание',
    newTitle: 'Новое расписание',
    editTitle: 'Изменить расписание',
    newSub: 'Обои будут создаваться автоматически по этому расписанию',
    editSub: 'Изменения вступят в силу со следующего запуска',
    createBtn: 'Создать расписание',
    saveBtn: 'Сохранить изменения',
    secBasics: 'Основное',
    secWhen: 'Когда',
    secPrompt: 'Prompt',
    secGeneration: 'Параметры генерации',
    secLoras: 'LoRA-адаптеры',
    secConditions: 'Условия запуска',
    conditionsAndNote: 'Все включённые условия проверяются одновременно: запуск начнётся, только когда выполнены все они.',
    secOutput: 'Результат',
    fName: 'Название',
    fNamePh: 'Например, «Утренние горы»',
    fEnabled: 'Включено',
    fEnabledHint: 'Запускать расписание автоматически',
    modeGroupAria: 'Режим расписания',
    fDate: 'Дата',
    fTime: 'Время',
    fWeekdays: 'Дни недели',
    fSeason: 'Сезон',
    hOnce: 'Один запуск в выбранные дату и время.',
    hDaily: 'Каждый день в указанное время.',
    hWeekly: 'В выбранные дни в указанное время.',
    hSeasonal: 'Запуск в первый день сезона в указанное время. «Авто» — текущий сезон.',
    hInterval: 'Отсчёт от предыдущего запуска; первый — через один интервал.',
    hIdle: 'Запуск, пока компьютер простаивает и выполнены все условия ниже. После запуска следующий — не раньше чем через 30 минут.',
    idleWhenNote: 'Триггер срабатывает, пока компьютер простаивает: нет ввода с клавиатуры и мыши или экран заблокирован. Все условия ниже проверяются одновременно.',
    idleSummary: 'Пока ПК простаивает',
    fInterval: 'Интервал',
    unitMin: 'мин',
    intervalBad: 'Укажите целое число минут, не меньше 1',
    fPrompt: 'Prompt',
    promptPh: 'Опишите обои, которые нужно создать…',
    promptPhSeasonal: 'Оставьте пустым для встроенного сезонного prompt',
    promptHintDefault: 'Используется при каждом запуске расписания.',
    promptHintSeasonal: 'Пусто — используется встроенный prompt для выбранного сезона.',
    promptModeAria: 'Режим prompt',
    promptModeFixed: 'Один prompt',
    promptModeRandom: 'Случайные prompt',
    promptRandomHint: 'При каждом запуске случайно выбирается один prompt; у каждого может быть свой negative prompt.',
    promptListEmptyTitle: 'Список prompt пуст',
    promptListEmptyText: 'Добавьте один или несколько prompt — при каждом запуске будет выбираться один случайно.',
    promptAdd: 'Добавить prompt',
    promptCount: 'Prompt: {count} · при каждом запуске выбирается один случайно',
    promptEdit: 'Изменить prompt',
    promptDelete: 'Удалить prompt',
    promptNegativePreview: 'Negative: {text}',
    promptDialogAddTitle: 'Добавить prompt',
    promptDialogEditTitle: 'Изменить prompt',
    promptRequired: 'Введите prompt.',
    fNegative: 'Negative prompt',
    negativePh: 'Что избегать: например, размытие, текст, водяные знаки',
    negativeHint: 'Пусто — используется negative prompt из настроек.',
    genDefaultSub: 'Значения из настроек',
    genOverrideOne: '1 изменение',
    genOverrideFew: '{count} изменения',
    genOverrideMany: '{count} изменений',
    optDefault: 'По умолчанию из настроек',
    defaultModelNone: 'Модель по умолчанию не выбрана',
    nowValue: 'Сейчас: {value}',
    fModel: 'Модель',
    fBackend: 'Backend',
    fWidth: 'Ширина',
    fHeight: 'Высота',
    fSteps: 'Steps',
    fSeed: 'Seed',
    fCfg: 'CFG scale',
    fSampler: 'Sampler',
    phRandom: 'Случайный',
    phDefault: 'По умолчанию',
    hSize: 'Пусто — значение из настроек ({w}×{h}). Кратно 8, от 64 до 8192.',
    hGenNumeric: 'Пустые поля берутся из настроек. Steps 1–150, CFG scale 0–30, seed −1 или целое число.',
    backendAuto: 'Авто (самый быстрый доступный)',
    backendAutoHint: 'Выбирает лучший установленный backend',
    backendCpu: 'CPU',
    backendCpuHint: 'Работает на процессоре',
    backendCuda: 'CUDA',
    backendCudaHint: 'Видеокарта NVIDIA через CUDA',
    backendVulkan: 'Vulkan',
    backendVulkanHint: 'Видеокарта через Vulkan',
    optModelMissing: 'Нет в библиотеке моделей',
    searchPh: 'Поиск…',
    noResults: 'Ничего не найдено',
    fLoraDefault: 'Использовать LoRA по умолчанию',
    loraDefaultHintList: 'Из настроек: {list}',
    loraDefaultHintNone: 'В настройках нет LoRA по умолчанию — расписание будет работать без них.',
    loraSummaryDefault: 'По умолчанию из настроек',
    loraSummaryNone: 'Выключено — без адаптеров',
    loraSelected: 'Выбрано: {n}',
    loraEmpty: 'В библиотеке пока нет LoRA-адаптеров. Добавьте их в настройках, чтобы использовать в расписаниях.',
    openSettings: 'Открыть настройки',
    loraWeightAria: 'Вес для {name}',
    loraLimitReached: 'Выбрано 16 — достигнут предел.',
    loraUnknown: 'Нет в библиотеке',
    loraNoId: 'LoRA без ID',
    fRequireIdle: 'Только когда компьютер простаивает',
    fRequireIdleHint: 'Ждать, пока не будет ввода с клавиатуры и мыши.',
    fMinIdle: 'Минимальное время простоя',
    fRequireLocked: 'Только когда экран заблокирован',
    fRequireLockedHint: 'Запускать только при заблокированном сеансе Windows.',
    fMaxCpu: 'Максимальная загрузка CPU',
    fMaxCpuHint: 'Пропускать запуск, если загрузка CPU выше. 0 — без ограничения.',
    fMaxGpu: 'Максимальная загрузка GPU',
    fMaxGpuHint: 'Пропускать запуск, если загрузка GPU выше. 0 — без ограничения.',
    fMaxGpuCpuHint: 'Условие GPU недоступно при backend CPU.',
    fMinRam: 'Минимум свободной RAM',
    fMinRamHint: 'Пропускать запуск, если свободной памяти меньше. 0 — без ограничения.',
    unitMb: 'МБ',
    fQuiet: 'Тихий режим',
    fQuietHint: 'Меньше потоков и низкий приоритет, чтобы компьютер оставался отзывчивым.',
    fApply: 'Применять после генерации',
    fApplyHint: 'Устанавливать готовое изображение как обои после запуска.',
    fApplyTarget: 'Назначение',
    fApplyTargetHint: 'Куда устанавливать готовое изображение.',
    targetDesktop: 'Рабочий стол',
    targetDesktopHint: 'Установить как обои рабочего стола',
    targetLock: 'Экран блокировки',
    targetLockHint: 'Установить как изображение экрана блокировки',
    targetBoth: 'Рабочий стол + экран блокировки',
    targetBothHint: 'Установить и на рабочий стол, и на экран блокировки',
    notFound: 'Это расписание больше не существует',
    optUnknown: 'Текущее значение (нет в списке)',
    errPromptRequired: 'Укажите prompt для расписания',
    errPromptListEmpty: 'Добавьте хотя бы один prompt в список',
    errSampler: 'Неизвестный sampler: {sampler}',
    errMode: 'Выберите режим расписания',
    errName: 'Укажите название расписания',
    errTime: 'Укажите время в формате ЧЧ:ММ',
    errDate: 'Укажите дату в формате ГГГГ-ММ-ДД',
    errPast: 'Выбранные дата и время уже прошли',
    errWeekdays: 'Выберите хотя бы один день недели',
    errInterval: 'Интервал — не меньше 1 минуты',
    errBackend: 'Неизвестный backend расписания: {backend}',
    errWidth: 'Ширина — целое число от 64 до 8192',
    errHeight: 'Высота — целое число от 64 до 8192',
    errMult8: 'Ширина и высота должны быть кратны 8',
    errResolution: 'Слишком большое разрешение — не хватит памяти',
    errSteps: 'Steps — от 1 до 150',
    errSeed: 'Seed — −1 или целое неотрицательное число',
    errCfg: 'CFG scale — от 0 до 30',
    errLoraCount: 'К одному расписанию можно прикрепить не больше 16 LoRA',
    errLoraWeight: 'Вес LoRA должен быть от −4 до 4',
    errLoraWeightNum: 'Вес LoRA должен быть числом',
    errLoraRef: 'У LoRA не указан ID или путь',
    errMaxCpu: 'Загрузка CPU должна быть от 0 до 100%',
    errMaxGpu: 'Загрузка GPU должна быть от 0 до 100%',
    errMinRam: 'Свободная память — целое число мегабайт, не меньше 0',
    errMinIdle: 'Минимальное время простоя — целое число минут, не меньше 1',
    errPromptLong: 'Слишком длинный prompt (максимум 8000 байт)',
  },
});

/* ==========================================================================
   Constants + small pure helpers
   ========================================================================== */
const MODES = ['once', 'daily', 'weekly', 'seasonal', 'interval', 'idle'];
const MODE_ICONS = {
  once: 'circle-play', daily: 'sun', weekly: 'calendar', seasonal: 'leaf', interval: 'repeat', idle: 'moon',
};
const MODE_TONES = {
  once: 'accent', daily: 'warn', weekly: 'iris', seasonal: 'ok', interval: 'info', idle: 'ok',
};
const WEEKDAYS = [
  { n: 1, key: 'mon' }, { n: 2, key: 'tue' }, { n: 3, key: 'wed' }, { n: 4, key: 'thu' },
  { n: 5, key: 'fri' }, { n: 6, key: 'sat' }, { n: 7, key: 'sun' },
];
const SEASONS = ['auto', 'spring', 'summer', 'autumn', 'winter'];
const SEASON_ICONS = { auto: 'leaf', spring: 'flower-2', summer: 'sun', autumn: 'leaf', winter: 'snowflake' };
const SAMPLERS = [
  'auto', 'euler', 'euler_a', 'heun', 'dpm2', 'dpm++2s_a', 'dpm++2m', 'dpm++2mv2',
  'ipndm', 'ipndm_v', 'lcm', 'ddim_trailing', 'er_sde',
];
const BACKENDS = ['auto', 'cpu', 'cuda', 'vulkan'];
const MAX_LORAS = 16;
const MAX_PROMPT = 8000;
const MAX_SIDE = 8192;
const MAX_PIXELS = 4096 * 4096;
const MAX_SEED = 9007199254740991;
const WALLPAPER_TARGETS = ['desktop', 'lock', 'both'];

// Global destination from Settings, used as the starting point for new schedules.
function defaultWallpaperTarget() {
  const v = (getState().settings || {}).wallpaper_target;
  return WALLPAPER_TARGETS.includes(v) ? v : 'desktop';
}

function langNow() {
  return getState().lang === 'ru' ? 'ru' : 'en';
}

function pluralForm(n, one, few, many) {
  const abs = Math.abs(Number(n) || 0);
  if (langNow() === 'ru') {
    const m10 = abs % 10;
    const m100 = abs % 100;
    if (m10 === 1 && m100 !== 11) return one;
    if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return few;
    return many;
  }
  return abs === 1 ? one : many;
}

/** "every 15 minutes" / "every 2 hours" / "every day" from a real minute count. */
function everyLabel(minutes) {
  const n = Math.max(1, Math.round(Number(minutes) || 1));
  const pick = (base, count) => t(
    `schedules.${base}${({ one: 'One', few: 'Few', many: 'Many' })[pluralForm(count, 'one', 'few', 'many')]}`,
    { n: count },
  );
  if (n % 1440 === 0) return pick('everyDay', n / 1440);
  if (n % 60 === 0) return pick('everyHour', n / 60);
  return pick('everyMin', n);
}

/** Compact "every N min" for list rows; the editor hint uses the fuller everyLabel(). */
function intervalMinLabel(minutes) {
  const n = Math.max(1, Math.round(Number(minutes) || 1));
  return n === 1 ? t('schedules.everyMinOne') : t('schedules.everyN', { n });
}

/** Locale-aware number for condition badges ("25,5" in Russian, "25.5" in English). */
function fmtCondNumber(value, lang, maxFractionDigits = 2) {
  const n = Number(value);
  if (!Number.isFinite(n)) return String(value ?? '');
  try {
    return new Intl.NumberFormat(parseLocale(lang), { maximumFractionDigits: maxFractionDigits }).format(n);
  } catch {
    return String(n);
  }
}

/**
 * True when the schedule's effective backend is CPU: an explicit CPU override,
 * or no override (inherit) while the global Settings backend is CPU.
 */
function isEffectiveCpuBackend(scheduleBackend, globalBackend) {
  const own = scheduleBackend === null || scheduleBackend === undefined ? '' : String(scheduleBackend).trim().toLowerCase();
  if (own) return own === 'cpu';
  return String(globalBackend || '').trim().toLowerCase() === 'cpu';
}

/** Active pre-run conditions configured on a schedule, in display order. */
function preRunConditionKeys(p) {
  const out = [];
  if (!p) return out;
  if (p.require_locked) out.push('locked');
  if (p.require_idle) out.push('idle');
  if (Number(p.max_cpu_percent) > 0) out.push('cpu');
  if (Number(p.max_gpu_percent) > 0) out.push('gpu');
  if (Number(p.min_free_ram_mb) > 0) out.push('ram');
  return out;
}

function hasPreRunCondition(p) {
  return preRunConditionKeys(p).length > 0;
}

/** Badge markup for the schedule's active pre-run conditions, each with an explanatory tooltip. */
function conditionFlagsHtml(p, lang) {
  const flags = [];
  for (const key of preRunConditionKeys(p)) {
    if (key === 'locked') {
      flags.push(`<span class="sched-flag is-cond" data-tip="${esc(t('schedules.condLockedTip'))}">${icon('lock', 12)}<span>${esc(t('schedules.condLocked'))}</span></span>`);
    } else if (key === 'idle') {
      const min = Number(p.min_idle_minutes);
      const hasMin = Number.isFinite(min) && min >= 1;
      const value = hasMin ? fmtCondNumber(min, lang, 0) : '';
      const label = hasMin ? t('schedules.condIdleMin', { min: value }) : t('schedules.condIdle');
      const tip = hasMin ? t('schedules.condIdleMinTip', { min: value }) : t('schedules.condIdleTip');
      flags.push(`<span class="sched-flag is-cond" data-tip="${esc(tip)}">${icon('clock', 12)}<span>${esc(label)}</span></span>`);
    } else if (key === 'cpu') {
      const value = fmtCondNumber(p.max_cpu_percent, lang);
      flags.push(`<span class="sched-flag is-cond" data-tip="${esc(t('schedules.condCpuTip', { value }))}">${icon('cpu', 12)}<span>${esc(t('schedules.condCpu', { value }))}</span></span>`);
    } else if (key === 'gpu') {
      const value = fmtCondNumber(p.max_gpu_percent, lang);
      flags.push(`<span class="sched-flag is-cond" data-tip="${esc(t('schedules.condGpuTip', { value }))}">${icon('gauge', 12)}<span>${esc(t('schedules.condGpu', { value }))}</span></span>`);
    } else if (key === 'ram') {
      const value = fmtCondNumber(p.min_free_ram_mb, lang, 0);
      flags.push(`<span class="sched-flag is-cond" data-tip="${esc(t('schedules.condRamTip', { value }))}">${icon('memory-stick', 12)}<span>${esc(t('schedules.condRam', { value }))}</span></span>`);
    }
  }
  return flags;
}

/** Concrete pre-run wait reasons reported by the service, keyed by schedule id. */
function scheduleWaitsMap(state) {
  const map = new Map();
  const list = state && state.status && Array.isArray(state.status.schedule_waits)
    ? state.status.schedule_waits
    : [];
  for (const w of list) {
    if (w && w.schedule_id) map.set(String(w.schedule_id), w);
  }
  return map;
}

/** Fingerprint that changes only when a schedule's wait reason changes. */
function scheduleWaitsKey(state) {
  return [...scheduleWaitsMap(state).values()]
    .map((w) => `${String(w.schedule_id)}:${String(w.key || '')}`)
    .sort()
    .join('|');
}

/**
 * Resolve why an enabled schedule's due run is waiting, preferring the
 * concrete service-reported reason (with its stable category). Falls back to
 * the condition flags for older services that do not report wait reasons.
 */
function waitInfoFor(s, paused = false, now = Date.now(), waitEntry = null) {
  if (!s || !s.enabled || paused) return null;
  if (waitEntry && waitEntry.key) return waitEntry;
  if (!s.next_run_at || !hasPreRunCondition(s.params)) return null;
  const due = Date.parse(s.next_run_at);
  if (Number.isNaN(due) || due > now) return null;
  return { schedule_id: s.id, key: 'generic', detail: '' };
}

/**
 * True when an enabled schedule's next run is due but cannot start yet because
 * it is waiting on one or more pre-run conditions (lock, idle, CPU, GPU, RAM).
 */
function isWaitingForConditions(s, paused = false, now = Date.now(), waitEntry = null) {
  return Boolean(waitInfoFor(s, paused, now, waitEntry));
}

function waitShortText(key) {
  switch (String(key || '')) {
    case 'locked': return t('schedules.waitShortLocked');
    case 'idle': return t('schedules.waitShortIdle');
    case 'cpu': return t('schedules.waitShortCpu');
    case 'gpu': return t('schedules.waitShortGpu');
    case 'gpu-unavailable': return t('schedules.waitShortGpuUnavailable');
    case 'ram': return t('schedules.waitShortRam');
    case 'busy': return t('schedules.waitShortBusy');
    case 'battery': return t('schedules.waitShortBattery');
    case 'memory': return t('schedules.waitShortMemory');
    case 'no-user': return t('schedules.waitShortNoUser');
    case 'paused': return t('schedules.waitShortPaused');
    default: return t('schedules.waitShortGeneric');
  }
}

function waitingLabel(wait) {
  return t('schedules.waitingPrefix', { reason: waitShortText(wait && wait.key) });
}

function waitingTip(wait, s, lang) {
  const p = s && s.params ? s.params : {};
  const key = String((wait && wait.key) || '');
  if (key === 'locked') return t('schedules.waitLockedTip');
  if (key === 'idle') {
    const own = Number(p.min_idle_minutes);
    const globalMin = Number((getState().settings || {}).idle_minutes);
    const min = Number.isFinite(own) && own >= 1
      ? own
      : (Number.isFinite(globalMin) && globalMin >= 1 ? globalMin : 1);
    return t('schedules.waitIdleTip', { min: fmtCondNumber(min, lang, 0) });
  }
  if (key === 'cpu') {
    const value = fmtCondNumber(p.max_cpu_percent, lang);
    return t('schedules.waitCpuTip', { value });
  }
  if (key === 'gpu') {
    const value = fmtCondNumber(p.max_gpu_percent, lang);
    return t('schedules.waitGpuTip', { value });
  }
  if (key === 'gpu-unavailable') return t('schedules.waitGpuUnavailableTip');
  if (key === 'ram') {
    const value = fmtCondNumber(p.min_free_ram_mb, lang, 0);
    return t('schedules.waitRamTip', { value });
  }
  if (key === 'busy') return t('schedules.waitBusyTip');
  if (key === 'battery') return t('schedules.waitBatteryTip');
  if (key === 'memory') return t('schedules.waitMemoryTip');
  if (key === 'no-user') return t('schedules.waitNoUserTip');
  if (key === 'paused') return t('schedules.waitPausedTip');
  return t('schedules.waitingConditionsTip');
}

/** Countdown text for the next run; a due waiting row names the blocking condition. */
function nextCountdownText(s, paused, lang, now = Date.now(), waitEntry = null) {
  const wait = waitInfoFor(s, paused, now, waitEntry);
  if (wait) return waitingLabel(wait);
  return fmtCountdown(s && s.next_run_at, lang, now);
}

function modeIcon(mode, p = {}) {
  if (mode === 'seasonal') return SEASON_ICONS[p.season] || 'leaf';
  return MODE_ICONS[mode] || 'clock';
}

function modeLabel(mode) {
  return MODES.includes(mode) ? t(`common.mode.${mode}`) : mode;
}

function seasonLabel(season) {
  const s = SEASONS.includes(season) ? season : 'auto';
  if (s !== 'auto') return t(`common.season.${s}`);
  const settings = getState().settings || {};
  const hemisphere = settings.hemisphere === 'south' ? 'south' : 'north';
  const seasonName = String(t(`common.season.${effectiveSeason(hemisphere)}`)).toLowerCase();
  return t('common.season.autoWith', { season: seasonName });
}

/** Normalizes `params.prompt_list` into editable `{ prompt, negative_prompt }` entries. */
function promptListOf(p) {
  const raw = Array.isArray(p && p.prompt_list) ? p.prompt_list : [];
  return raw
    .filter((e) => e && typeof e === 'object')
    .map((e) => ({
      prompt: String(e.prompt ?? ''),
      negative_prompt: String(e.negative_prompt ?? ''),
    }));
}

function promptListCount(p) {
  return promptListOf(p).filter((e) => e.prompt.trim()).length;
}

function isValidHhmm(value) {
  const m = /^(\d{2}):(\d{2})$/.exec(String(value || ''));
  if (!m) return false;
  const h = Number(m[1]);
  const mi = Number(m[2]);
  return h < 24 && mi < 60;
}

function isValidYmd(value) {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(value || ''));
  if (!m) return false;
  const y = Number(m[1]), mo = Number(m[2]), d = Number(m[3]);
  const dt = new Date(y, mo - 1, d);
  return dt.getFullYear() === y && dt.getMonth() === mo - 1 && dt.getDate() === d;
}

/** Localized short date from a YYYY-MM-DD string (falls back to the raw value). */
function fmtYmd(value, lang) {
  if (!isValidYmd(value)) return String(value || '—');
  const [y, m, d] = value.split('-').map(Number);
  try {
    return new Intl.DateTimeFormat(lang === 'ru' ? 'ru-RU' : 'en-US', {
      day: 'numeric', month: 'short', year: 'numeric',
    }).format(new Date(y, m - 1, d));
  } catch {
    return value;
  }
}

/** HH:MM from a native time input; tolerant of seconds (HH:MM:SS). */
function normalizeTime(value) {
  const text = String(value || '').trim();
  const m = /^(\d{1,2}):(\d{2})(?::\d{2})?$/.exec(text);
  if (m) return `${pad2(m[1])}:${m[2]}`;
  return text;
}

function summaryFor(s) {
  const p = s.params || {};
  const time = normalizeTime(p.time);
  const hasTime = isValidHhmm(time);
  const at = hasTime ? t('schedules.atTime', { time }) : '';
  switch (s.mode === 'random' ? 'interval' : s.mode) {
    case 'once':
      return hasTime ? `${fmtYmd(p.date, langNow())} · ${time}` : fmtYmd(p.date, langNow());
    case 'daily':
      return at || '—';
    case 'weekly': {
      const days = [...new Set((p.weekdays || []).filter((d) => d >= 1 && d <= 7))].sort((a, b) => a - b);
      const names = days.map((d) => t(`common.day.${WEEKDAYS[d - 1].key}`)).join(', ');
      return [at, names].filter(Boolean).join(' · ') || '—';
    }
    case 'seasonal': {
      const seasonText = seasonLabel(p.season);
      return at ? `${seasonText} · ${at}` : seasonText;
    }
    case 'interval':
      return intervalMinLabel(p.interval_minutes);
    case 'idle':
      return t('schedules.idleSummary');
    default:
      return '';
  }
}

function promptFor(s) {
  const p = s.params || {};
  const listCount = promptListCount(p);
  if (listCount > 0) return t('schedules.promptRandomList', { count: listCount });
  const prompt = String(s.prompt || '').trim();
  if (prompt) return prompt;
  if (s.mode === 'seasonal') return t('schedules.promptSeasonalAuto');
  return t('schedules.promptNone');
}

function hasGenOverride(p) {
  if (!p) return false;
  return ['width', 'height', 'steps', 'seed', 'cfg_scale', 'sampler', 'backend', 'model_id']
    .some((k) => p[k] !== null && p[k] !== undefined && p[k] !== '');
}

function sortSchedules(list) {
  const lang = langNow();
  return [...(list || [])].sort((a, b) => {
    const ea = a.enabled ? 0 : 1;
    const eb = b.enabled ? 0 : 1;
    if (ea !== eb) return ea - eb;
    const ta = a.next_run_at ? Date.parse(a.next_run_at) : NaN;
    const tb = b.next_run_at ? Date.parse(b.next_run_at) : NaN;
    const va = Number.isNaN(ta) ? Infinity : ta;
    const vb = Number.isNaN(tb) ? Infinity : tb;
    if (va !== vb) return va - vb;
    return String(a.name || '').localeCompare(String(b.name || ''), lang === 'ru' ? 'ru' : 'en', { sensitivity: 'base' });
  });
}

function earliestNextSchedule(list) {
  let best = null;
  let bestMs = Infinity;
  for (const s of list || []) {
    if (!s.enabled || !s.next_run_at) continue;
    const ms = Date.parse(s.next_run_at);
    if (!Number.isNaN(ms) && ms < bestMs) { bestMs = ms; best = s; }
  }
  return best;
}

/** Stable key used to skip redundant re-renders when polling returns identical data. */
function schedulesKey(list) {
  try {
    return JSON.stringify((list || []).map((s) => [
      s.id, s.name, s.mode, s.enabled, s.prompt, s.negative_prompt, s.params,
      s.next_run_at, s.last_run_at, s.created_at,
    ]));
  } catch {
    return String(Date.now());
  }
}

/**
 * Active generation jobs per schedule: Map<scheduleId, 'running' | 'queued'>.
 * A job belongs to a schedule via `params.schedule_id`; when several jobs match
 * (or the polling snapshots disagree), `running` wins over `queued`.
 */
function scheduleJobStates(state) {
  const bySchedule = new Map();
  const inspect = (job) => {
    if (!job) return;
    const sid = String(job.params?.schedule_id ?? '');
    if (!sid) return;
    const status = String(job.status || '');
    if (status !== 'running' && status !== 'queued') return;
    const id = job.id != null
      ? String(job.id)
      : `${job.created_at || ''}:${job.params?.prompt || ''}`;
    let jobs = bySchedule.get(sid);
    if (!jobs) { jobs = new Map(); bySchedule.set(sid, jobs); }
    const prev = jobs.get(id);
    if (status === 'running' || !prev) jobs.set(id, status);
  };
  for (const job of state.jobs || []) inspect(job);
  inspect(state.status?.active_job);
  for (const job of state.status?.queued_jobs || []) inspect(job);
  const result = new Map();
  for (const [sid, jobs] of bySchedule) {
    let active = 'queued';
    for (const status of jobs.values()) {
      if (status === 'running') { active = 'running'; break; }
    }
    result.set(sid, active);
  }
  return result;
}

function scheduleJobStateIn(state, scheduleId) {
  return scheduleJobStates(state).get(String(scheduleId ?? '')) || '';
}

/** Fingerprint that changes only when a schedule row's job state changes. */
function activeScheduleJobsKey(state) {
  return [...scheduleJobStates(state).entries()]
    .map(([sid, status]) => `${sid}:${status}`)
    .sort()
    .join('|');
}

/* ==========================================================================
   Page module
   ========================================================================== */
export default {
  icon: 'calendar-clock',
  titleKey: 'common.nav.schedules',

  mount(root, params = {}) {
    root.innerHTML = `
      <div class="page-root sched-page">
        <div class="page-inner sched-inner">
          <div data-sched-head></div>
          <div class="sched-body" data-sched-body></div>
        </div>
      </div>`;

    const page = qs('.sched-page', root);
    const headEl = qs('[data-sched-head]', page);
    const bodyEl = qs('[data-sched-body]', page);

    let destroyed = false;
    let lastKey = null;
    let lastPaused = null;
    let lastActiveKey = null;
    let lastWaitsKey = null;
    let pendingPause = false;
    let openMenu = null;
    let drawer = null;             // { handle, scheduleId, cleanup }
    let refreshTimer = null;
    const pendingToggle = new Set();
    const pendingRun = new Set();

    /* ---------------------------- Lookup helpers --------------------------- */
    function findSchedule(id) {
      return (getState().schedules || []).find((s) => s.id === id) || null;
    }

    function closeMenu() {
      if (!openMenu) return;
      const m = openMenu;
      openMenu = null;
      try { m.close(); } catch { /* already closed */ }
    }

    /* ------------------------------ Header --------------------------------- */
    function summaryHtml() {
      const st = getState();
      const list = st.schedules || [];
      const paused = Boolean(st.status?.scheduler_paused);
      if (!list.length) return esc(t('schedules.summaryNone'));
      const active = list.filter((s) => s.enabled).length;
      const form = ({ one: 'One', few: 'Few', many: 'Many' })[pluralForm(active, 'one', 'few', 'many')];
      let text = t(`schedules.summaryActive${form}`, { count: active });
      if (paused) {
        text += ` · ${t('schedules.summaryPaused')}`;
      } else {
        const next = earliestNextSchedule(list);
        const diff = next ? Date.parse(next.next_run_at) - Date.now() : NaN;
        const nextWait = next
          ? waitInfoFor(next, paused, Date.now(), scheduleWaitsMap(st).get(String(next.id)) || null)
          : null;
        if (next && diff > 0) text += ` · ${t('schedules.summaryNext', { when: fmtRelative(next.next_run_at, langNow()) })}`;
        else if (nextWait) text += ` · ${t('schedules.summaryNextWaitingReason', { reason: waitShortText(nextWait.key) })}`;
        else if (next && isWaitingForConditions(next, paused)) text += ` · ${t('schedules.summaryNextWaiting')}`;
        else if (next) text += ` · ${t('schedules.summaryNextDue')}`;
        else text += ` · ${t('schedules.summaryNoNext')}`;
      }
      return esc(text);
    }

    function renderHead() {
      const st = getState();
      const paused = Boolean(st.status?.scheduler_paused);
      headEl.innerHTML = `
        <header class="page-head sched-head">
          <div class="page-head-titles">
            <div class="eyebrow">${esc(t('schedules.eyebrow'))}</div>
            <h1 class="page-title">${esc(t('common.nav.schedules'))}</h1>
            <p class="page-sub sched-summary" data-sched-summary>${summaryHtml()}</p>
          </div>
          <div class="page-actions sched-head-actions">
            <button class="btn ${paused ? 'btn-accent-soft' : 'btn-secondary'} sched-pause-btn" type="button" data-act="toggle-pause"
              data-tip="${esc(paused ? t('schedules.resumeTip') : t('schedules.pauseTip'))}" data-tip-side="bottom"
              ${pendingPause ? 'disabled aria-busy="true"' : ''}>
              ${pendingPause ? ui.spinner(15) : icon(paused ? 'play' : 'pause', 15)}
              <span>${esc(paused ? t('schedules.resume') : t('schedules.pause'))}</span>
            </button>
            <button class="btn btn-primary" type="button" data-act="new">
              ${icon('plus', 16)}<span>${esc(t('schedules.new'))}</span>
            </button>
          </div>
        </header>`;
    }

    /* ------------------------------- List ---------------------------------- */
    function pausedBarHtml() {
      return `
        <div class="callout callout-warn sched-paused-bar" role="status">
          <span class="sched-paused-icon">${icon('pause', 15)}</span>
          <div class="sched-paused-text">
            <strong>${esc(t('schedules.pausedTitle'))}</strong>
            <span class="sched-paused-sub">${esc(t('schedules.pausedText'))}</span>
          </div>
          <button class="btn btn-sm btn-accent-soft sched-paused-btn" type="button" data-act="toggle-pause" ${pendingPause ? 'disabled aria-busy="true"' : ''}>
            ${pendingPause ? ui.spinner(14) : icon('play', 14)}<span>${esc(t('schedules.resume'))}</span>
          </button>
        </div>`;
    }

    function emptyHtml() {
      const action = `<button class="btn btn-primary btn-lg" type="button" data-act="new">
        ${icon('plus', 18)}<span>${esc(t('schedules.emptyCta'))}</span>
      </button>`;
      return `<div class="card sched-empty">${ui.emptyState({
        icon: 'calendar-clock',
        title: t('schedules.emptyTitle'),
        text: t('schedules.emptyText'),
        action,
      })}</div>`;
    }

    function rowHtml(s, paused, jobState = '', waitEntry = null) {
      const lang = langNow();
      const p = s.params || {};
      const enabled = Boolean(s.enabled);
      const busy = pendingToggle.has(s.id);
      const runPending = pendingRun.has(s.id);
      const jobActive = jobState === 'running' || jobState === 'queued';
      const runBusy = runPending || jobActive;
      const stateLabel = jobState === 'running'
        ? t('schedules.jobRunning')
        : jobActive ? t('schedules.jobQueued') : '';
      const stateTip = jobState === 'running'
        ? t('schedules.jobRunningTip')
        : jobActive ? t('schedules.jobQueuedTip') : '';
      const tone = MODE_TONES[s.mode] || 'info';
      const modeText = modeLabel(s.mode);
      const summary = summaryFor(s);
      const prompt = promptFor(s);

      const flags = [];
      if (p.apply_wallpaper) {
        const target = WALLPAPER_TARGETS.includes(p.wallpaper_target) ? p.wallpaper_target : defaultWallpaperTarget();
        const tipKey = target === 'lock' ? 'tipApplyLock' : target === 'both' ? 'tipApplyBoth' : 'tipApply';
        flags.push(`<span class="sched-flag" data-tip="${esc(t('schedules.' + tipKey))}">${icon(target === 'lock' ? 'lock' : 'monitor', 12)}<span>${esc(t('schedules.flagApply'))}</span></span>`);
      }
      if (p.quiet) {
        flags.push(`<span class="sched-flag" data-tip="${esc(t('schedules.tipQuiet'))}">${icon('moon', 12)}<span>${esc(t('schedules.flagQuiet'))}</span></span>`);
      }
      for (const flag of conditionFlagsHtml(p, lang)) flags.push(flag);

      const nextIso = enabled && s.next_run_at && !Number.isNaN(Date.parse(s.next_run_at)) ? s.next_run_at : '';
      const isRunningJob = jobState === 'running';
      const wait = isRunningJob ? null : waitInfoFor(s, paused, Date.now(), waitEntry);
      const nextWaiting = Boolean(nextIso) && Boolean(wait);
      const nextAccent = Boolean(nextIso) && !paused && !nextWaiting;
      const nextMuted = Boolean(nextIso) && paused;
      const nextTip = nextMuted
        ? t('schedules.nextPausedTip')
        : nextWaiting ? waitingTip(wait, s, lang) : '';
      const nextHtml = nextIso
        ? `<span class="sched-meta-val" data-next="${esc(nextIso)}">${esc(nextCountdownText(s, paused, lang, Date.now(), waitEntry))}</span>
           <span class="sched-meta-sub" data-next-abs="${esc(nextIso)}">${esc(fmtDateTime(nextIso, lang))}</span>`
        : `<span class="sched-meta-val is-empty">${esc(t('schedules.notScheduled'))}</span>`;
      const runningLabel = t('schedules.generatingNow');
      const runningTip = t('schedules.generatingNowTip');
      const nextMetaHtml = isRunningJob
        ? `<div class="sched-meta-item sched-meta-next is-running is-accent" data-tip="${esc(runningTip)}">
              <span class="sched-meta-label">${esc(t('schedules.nextRun'))}</span>
              <span class="sched-meta-val sched-meta-running" role="status" aria-label="${esc(runningLabel)}" title="${esc(runningTip)}">
                <span class="sched-spin-ring" aria-hidden="true"></span>
                <span class="sched-running-text">${esc(runningLabel)}</span>
              </span>
            </div>`
        : `<div class="sched-meta-item sched-meta-next${nextAccent ? ' is-accent' : ''}${nextMuted ? ' is-muted' : ''}${nextWaiting ? ' is-waiting' : ''}"
              ${nextTip ? `data-tip="${esc(nextTip)}"` : ''}>
              <span class="sched-meta-label">${esc(t('schedules.nextRun'))}</span>
              ${nextHtml}
            </div>`;
      const lastIso = s.last_run_at && !Number.isNaN(Date.parse(s.last_run_at)) ? s.last_run_at : '';
      const lastHtml = lastIso
        ? `<span class="sched-meta-val" data-last="${esc(lastIso)}" title="${esc(fmtDateTime(lastIso, lang))}">${esc(fmtRelative(lastIso, lang))}</span>`
        : `<span class="sched-meta-val is-empty">${esc(t('schedules.never'))}</span>`;

      const toggleLabel = t('schedules.toggleAria', { name: s.name || '' });
      const switchBtn = switchHtml('toggle', enabled, toggleLabel)
        .replace('<button ', `<button data-act="toggle" ${busy ? 'disabled aria-busy="true" ' : ''}`);

      return `
        <article class="sched-row tone-${tone}${enabled ? '' : ' is-off'}${busy || runPending ? ' is-busy' : ''}${jobState === 'running' ? ' is-running' : ''}${jobState === 'queued' ? ' is-queued' : ''}" role="listitem" data-id="${esc(s.id)}"${busy || runPending || jobActive ? ' aria-busy="true"' : ''}>
          <div class="sched-tile tone-${tone}" aria-hidden="true">
            ${icon(modeIcon(s.mode, p), 21)}
            ${jobActive ? `<span class="sched-tile-spin is-${jobState}">${ui.spinner(13)}</span>` : ''}
          </div>

          <div class="sched-main">
            <div class="sched-title-row">
              <h3 class="sched-name truncate" title="${esc(s.name || '')}">${esc(s.name || '—')}</h3>
            </div>
            <div class="sched-when-row">
              <span class="sched-mode-badge tone-${tone}">${esc(modeText)}</span>
              ${jobActive ? `<span class="sched-run-state is-${jobState}" role="status" data-tip="${esc(stateTip)}">${ui.spinner(13)}<span>${esc(stateLabel)}</span></span>` : ''}
              <span class="sched-when truncate" title="${esc(summary)}">${esc(summary)}</span>
              ${flags.length ? `<span class="sched-flags">${flags.join('')}</span>` : ''}
            </div>
            <div class="sched-prompt truncate" title="${esc(prompt)}">${esc(prompt)}</div>
          </div>

          <div class="sched-meta">
            ${nextMetaHtml}
            <div class="sched-meta-item sched-meta-last">
              <span class="sched-meta-label">${esc(t('schedules.lastRun'))}</span>
              ${lastHtml}
            </div>
          </div>

          <div class="sched-row-actions">
            ${switchBtn}
            <button type="button" class="btn-icon btn-sm sched-run-btn${runBusy ? ' is-active' : ''}${jobState === 'queued' ? ' is-queued' : ''}" data-act="run"
              aria-label="${esc(t('schedules.runNow'))}" data-tip="${esc(t('schedules.runNow'))}"
              ${runBusy ? 'disabled aria-busy="true"' : ''}>
              ${runBusy ? ui.spinner(15) : icon('play', 15)}
            </button>
            <button type="button" class="btn-icon btn-sm" data-act="edit"
              aria-label="${esc(t('common.action.edit'))}" data-tip="${esc(t('common.action.edit'))}">
              ${icon('pencil', 15)}
            </button>
            <button type="button" class="btn-icon btn-sm" data-act="more"
              aria-label="${esc(t('schedules.moreActions'))}" data-tip="${esc(t('schedules.moreActions'))}" aria-haspopup="menu">
              ${icon('ellipsis', 16)}
            </button>
          </div>
        </article>`;
    }

    function renderBody() {
      const st = getState();
      const paused = Boolean(st.status?.scheduler_paused);
      const list = sortSchedules(st.schedules || []);
      if (!list.length) {
        bodyEl.innerHTML = `${paused ? pausedBarHtml() : ''}${emptyHtml()}`;
        return;
      }
      const jobStates = scheduleJobStates(st);
      const waits = scheduleWaitsMap(st);
      bodyEl.innerHTML = `
        ${paused ? pausedBarHtml() : ''}
        <div class="card sched-list" role="list" aria-label="${esc(t('common.nav.schedules'))}">
          ${list.map((s) => rowHtml(s, paused, jobStates.get(String(s.id)) || '', waits.get(String(s.id)) || null)).join('')}
        </div>`;
    }

    function renderAll() {
      if (destroyed) return;
      const st = getState();
      lastKey = schedulesKey(st.schedules || []);
      lastPaused = Boolean(st.status?.scheduler_paused);
      lastActiveKey = activeScheduleJobsKey(st);
      lastWaitsKey = scheduleWaitsKey(st);
      const top = page.scrollTop;
      renderHead();
      renderBody();
      page.scrollTop = top;
    }

    function renderChrome() {
      if (destroyed) return;
      const st = getState();
      lastActiveKey = activeScheduleJobsKey(st);
      lastWaitsKey = scheduleWaitsKey(st);
      const top = page.scrollTop;
      renderHead();
      renderBody();
      page.scrollTop = top;
    }

    /** Keep relative times (and the header summary) fresh without a full re-render. */
    function refreshTimes() {
      if (destroyed) return;
      const st = getState();
      const lang = langNow();
      const paused = Boolean(st.status?.scheduler_paused);
      const waits = scheduleWaitsMap(st);
      const now = Date.now();
      qsa('[data-next]', bodyEl).forEach((el) => {
        const row = el.closest('.sched-row');
        const s = row ? findSchedule(row.dataset.id) : null;
        const waitEntry = s ? (waits.get(String(s.id)) || null) : null;
        const wait = s ? waitInfoFor(s, paused, now, waitEntry) : null;
        const waiting = Boolean(wait);
        el.textContent = s ? nextCountdownText(s, paused, lang, now, waitEntry) : fmtCountdown(el.dataset.next, lang, now);
        const item = el.closest('.sched-meta-next');
        if (!item) return;
        item.classList.toggle('is-waiting', waiting);
        item.classList.toggle('is-accent', !paused && !waiting);
        item.classList.toggle('is-muted', paused);
        if (paused) item.setAttribute('data-tip', t('schedules.nextPausedTip'));
        else if (waiting) item.setAttribute('data-tip', waitingTip(wait, s, lang));
        else item.removeAttribute('data-tip');
      });
      qsa('[data-last]', bodyEl).forEach((el) => {
        el.textContent = fmtRelative(el.dataset.last, lang);
        el.title = fmtDateTime(el.dataset.last, lang);
      });
      const sub = qs('[data-sched-summary]', headEl);
      if (sub) sub.innerHTML = summaryHtml();
    }

    /* ------------------------------ Actions -------------------------------- */
    async function togglePaused() {
      if (pendingPause) return;
      const next = !Boolean(getState().status?.scheduler_paused);
      pendingPause = true;
      renderChrome();
      try {
        await request({ cmd: 'PAUSE_SCHEDULING', paused: next });
        pendingPause = false;
        ui.toast(next ? t('schedules.toastPaused') : t('schedules.toastResumed'), {
          type: next ? 'info' : 'success',
          icon: next ? 'pause' : 'play',
        });
        // Optimistically reflect the change; the status refresh below is authoritative.
        const cur = getState().status;
        if (cur) setState({ status: { ...cur, scheduler_paused: next } });
        else renderChrome();
        try { await refreshStatus(); } catch { /* polling will catch up */ }
        if (!getState().status) renderChrome();
        forceTick();
      } catch (err) {
        pendingPause = false;
        ui.toast.error(humanError(err));
        renderChrome();
      }
    }

    async function toggleEnabled(s, sw) {
      if (pendingToggle.has(s.id)) return;
      const next = !Boolean(s.enabled);
      pendingToggle.add(s.id);
      setSwitch(sw, next);
      sw.disabled = true;
      sw.setAttribute('aria-busy', 'true');
      const rowEl = sw.closest('.sched-row');
      rowEl?.classList.toggle('is-off', !next);
      rowEl?.classList.add('is-busy');
      try {
        const payload = { ...s, enabled: next, params: { ...(s.params || {}) } };
        const res = await request({ cmd: 'UPDATE_SCHEDULE', schedule: payload });
        pendingToggle.delete(s.id);
        if (res && res.kind === 'SCHEDULES' && Array.isArray(res.schedules)) setState({ schedules: res.schedules });
        else await refreshSchedules();
        if (sw.isConnected) {
          sw.disabled = false;
          sw.removeAttribute('aria-busy');
          sw.closest('.sched-row')?.classList.remove('is-busy');
        }
        ui.toast.success(t(next ? 'schedules.toastEnabled' : 'schedules.toastDisabled', { name: s.name || '' }));
        forceTick();
      } catch (err) {
        pendingToggle.delete(s.id);
        if (!destroyed) {
          if (sw.isConnected) {
            setSwitch(sw, !next);
            sw.disabled = false;
            sw.removeAttribute('aria-busy');
            const rowEl = sw.closest('.sched-row');
            rowEl?.classList.toggle('is-off', next);
            rowEl?.classList.remove('is-busy');
          } else {
            // The list was re-rendered while the request was in flight; rebuild
            // the row from authoritative state so it does not stay busy.
            renderBody();
          }
        }
        ui.toast.error(humanError(err));
      }
    }

    /** Reflect the in-flight "Run now" state on whichever row button is mounted. */
    function setRunButtonState(id, pending) {
      const row = qsa('.sched-row', bodyEl).find((r) => r.dataset.id === id);
      const jobState = scheduleJobStateIn(getState(), id);
      const busy = Boolean(pending) || jobState !== '';
      if (row) {
        if (pending) row.classList.add('is-busy');
        else if (!pendingToggle.has(id)) row.classList.remove('is-busy');
        if (busy || pendingToggle.has(id)) row.setAttribute('aria-busy', 'true');
        else row.removeAttribute('aria-busy');
      }
      const btn = row?.querySelector('[data-act="run"]');
      if (!btn) return;
      btn.disabled = busy;
      btn.classList.toggle('is-active', busy);
      btn.classList.toggle('is-queued', jobState === 'queued');
      if (busy) {
        btn.setAttribute('aria-busy', 'true');
        btn.innerHTML = ui.spinner(15);
      } else {
        btn.removeAttribute('aria-busy');
        btn.innerHTML = icon('play', 15);
      }
    }

    async function runNow(s) {
      if (pendingRun.has(s.id)) return;
      if (scheduleJobStateIn(getState(), s.id)) return;
      pendingRun.add(s.id);
      setRunButtonState(s.id, true);
      try {
        await request({ cmd: 'RUN_SCHEDULE_NOW', id: s.id });
        ui.toast.success(t('schedules.toastRunQueued', { name: s.name || '' }));
        // Pull the freshly queued job immediately so the row shows its spinner
        // and status without waiting for the next poll tick.
        try { await refreshJobs(); } catch { /* polling will catch up */ }
        pendingRun.delete(s.id);
        if (!destroyed) setRunButtonState(s.id, false);
        forceTick();
      } catch (err) {
        pendingRun.delete(s.id);
        if (!destroyed) setRunButtonState(s.id, false);
        ui.toast.error(humanError(err));
      }
    }

    function runNowById(id) {
      const s = findSchedule(id);
      if (s) runNow(s);
    }

    function openRowMenu(s, anchor) {
      closeMenu();
      const jobActive = Boolean(scheduleJobStateIn(getState(), s.id));
      openMenu = ui.showMenu([
        { label: t('schedules.runNow'), icon: 'play', disabled: pendingRun.has(s.id) || jobActive, onClick: () => runNowById(s.id) },
        { label: t('common.action.edit'), icon: 'pencil', onClick: () => openEditor(s.id) },
        'sep',
        { label: t('common.action.delete'), icon: 'trash-2', danger: true, onClick: () => deleteSchedule(s.id) },
      ], { anchor, align: 'end' });
    }

    async function deleteSchedule(id) {
      const s = findSchedule(id);
      if (!s) return;
      const ok = await ui.confirmDelete({
        title: t('schedules.deleteTitle'),
        message: t('schedules.deleteMessage', { name: s.name || '' }),
      });
      if (!ok || destroyed) return;
      try {
        await request({ cmd: 'DELETE_SCHEDULE', id });
        if (drawer && drawer.scheduleId === id && drawer.handle?.isOpen) {
          const d = drawer;
          drawer = null;
          try { d.cleanup?.(); } catch { /* ignore */ }
          d.handle.close();
        }
        await refreshSchedules();
        ui.toast.success(t('schedules.toastDeleted', { name: s.name || '' }));
        forceTick();
      } catch (err) {
        ui.toast.error(humanError(err));
      }
    }

    /* ---------------------------- Event handlers --------------------------- */
    function onPageClick(event) {
      const target = event.target instanceof Element ? event.target : null;
      if (!target) return;
      const actBtn = target.closest('[data-act]');
      if (actBtn && page.contains(actBtn)) {
        const act = actBtn.dataset.act;
        if (act === 'new') {
          event.preventDefault();
          closeMenu();
          openEditor(null);
          return;
        }
        if (act === 'toggle-pause') {
          event.preventDefault();
          togglePaused();
          return;
        }
        const row = actBtn.closest('.sched-row');
        if (!row) return;
        const s = findSchedule(row.dataset.id);
        if (!s) return;
        if (act === 'toggle') { event.preventDefault(); toggleEnabled(s, actBtn); return; }
        if (act === 'run') { event.preventDefault(); runNow(s); return; }
        if (act === 'edit') { event.preventDefault(); openEditor(s.id); return; }
        if (act === 'more') { event.preventDefault(); event.stopPropagation(); openRowMenu(s, actBtn); return; }
        return;
      }
      const row = target.closest('.sched-row');
      if (row && page.contains(row) && !target.closest('button, a, input, label, summary')) {
        openEditor(row.dataset.id);
      }
    }

    page.addEventListener('click', onPageClick);

    const unsub = subscribe((st, changed) => {
      if (destroyed) return;
      if (changed.has('lang')) {
        closeMenu();
        renderAll();
        try { drawer?.syncData?.(); } catch { /* ignore */ }
        return;
      }
      let need = false;
      if (changed.has('schedules') && schedulesKey(st.schedules || []) !== lastKey) need = true;
      if (changed.has('status') && Boolean(st.status?.scheduler_paused) !== lastPaused) need = true;
      if (changed.has('status') && scheduleWaitsKey(st) !== lastWaitsKey) need = true;
      if (changed.has('jobs') || changed.has('status')) {
        if (activeScheduleJobsKey(st) !== lastActiveKey) need = true;
      }
      if (need) {
        closeMenu();
        renderAll();
      }
      if (drawer && (changed.has('models') || changed.has('loras') || changed.has('settings'))) {
        try { drawer.syncData?.(); } catch { /* ignore */ }
      }
    });

    renderAll();
    refreshTimer = setInterval(refreshTimes, 30000);

    /* ======================================================================
       Editor: form model + markup
       ====================================================================== */
    function defaultForm() {
      return {
        id: '', createdAt: '', nextRunAt: null, lastRunAt: null,
        name: '', enabled: true, mode: 'daily', prompt: '', negative: '',
        promptMode: 'fixed', promptList: [],
        date: isoDate(1), time: '09:00', weekdays: [1, 2, 3, 4, 5, 6, 7],
        season: 'auto', interval: '1440', origInterval: 1440, intervalTouched: false,
        quiet: true, apply: true, applyTarget: defaultWallpaperTarget(),
        width: '', height: '', steps: '', seed: '', cfg: '',
        sampler: null, backend: null, modelId: null,
        useDefaultLoras: true, loras: [],
        requireIdle: false, minIdle: '5', requireLocked: false, maxCpu: '', maxGpu: '', minRam: '',
      };
    }

    function formFromSchedule(s) {
      const p = s.params || {};
      const normalizedMode = s.mode === 'random' ? 'interval' : s.mode;
      const mode = MODES.includes(normalizedMode) ? normalizedMode : 'daily';
      const str = (v) => (v === null || v === undefined ? '' : String(v));
      const promptList = promptListOf(p);
      const weekdays = Array.isArray(p.weekdays)
        ? [...new Set(p.weekdays.map(Number).filter((d) => Number.isInteger(d) && d >= 1 && d <= 7))]
        : [];
      const rawInterval = Number(p.interval_minutes);
      const hasRawInterval = Number.isFinite(rawInterval) && rawInterval >= 0;
      const rawInt = hasRawInterval ? Math.trunc(rawInterval) : null;
      const usesInterval = mode === 'interval';
      const origInterval = rawInt !== null && (rawInt > 0 || usesInterval) ? rawInt : 1440;
      const loras = Array.isArray(p.loras)
        ? p.loras.map((r) => ({
            lora_id: String(r?.lora_id || ''),
            path: String(r?.path || ''),
            weight: r?.weight === null || r?.weight === undefined || !Number.isFinite(Number(r.weight)) ? '' : String(r.weight),
          }))
        : [];
      return {
        id: s.id || '',
        createdAt: s.created_at || '',
        nextRunAt: s.next_run_at ?? null,
        lastRunAt: s.last_run_at ?? null,
        name: s.name || '',
        enabled: Boolean(s.enabled),
        mode,
        prompt: str(s.prompt),
        negative: str(s.negative_prompt),
        promptMode: promptList.length ? 'random' : 'fixed',
        promptList,
        date: p.date || '',
        // Seasonal schedules fall back to 06:00 in the scheduler when time is empty,
        // so show that default instead of an unrelated 09:00.
        time: isValidHhmm(normalizeTime(p.time)) ? normalizeTime(p.time) : (mode === 'seasonal' ? '06:00' : '09:00'),
        weekdays,
        season: SEASONS.includes(p.season) ? p.season : 'auto',
        interval: String(origInterval),
        origInterval,
        intervalTouched: false,
        quiet: Boolean(p.quiet),
        apply: Boolean(p.apply_wallpaper),
        applyTarget: WALLPAPER_TARGETS.includes(p.wallpaper_target) ? p.wallpaper_target : defaultWallpaperTarget(),
        width: str(p.width),
        height: str(p.height),
        steps: str(p.steps),
        seed: str(p.seed),
        cfg: str(p.cfg_scale),
        sampler: p.sampler === null || p.sampler === undefined || p.sampler === '' ? null : String(p.sampler),
        backend: p.backend === null || p.backend === undefined || p.backend === '' ? null : String(p.backend),
        modelId: p.model_id === null || p.model_id === undefined || p.model_id === '' ? null : String(p.model_id),
        useDefaultLoras: p.loras === null || p.loras === undefined,
        loras: loras.filter((r) => r.lora_id || r.path),
        requireIdle: Boolean(p.require_idle),
        minIdle: p.min_idle_minutes !== null && p.min_idle_minutes !== undefined ? String(p.min_idle_minutes) : '5',
        requireLocked: Boolean(p.require_locked),
        maxCpu: Number(p.max_cpu_percent) > 0 ? String(Number(p.max_cpu_percent)) : '',
        maxGpu: Number(p.max_gpu_percent) > 0 ? String(Number(p.max_gpu_percent)) : '',
        minRam: Number(p.min_free_ram_mb) > 0 ? String(p.min_free_ram_mb) : '',
      };
    }

    function promptUi(mode) {
      if (mode === 'seasonal') {
        return { label: t('schedules.fPrompt'), optional: true, ph: t('schedules.promptPhSeasonal'), hint: t('schedules.promptHintSeasonal') };
      }
      return { label: t('schedules.fPrompt'), optional: false, ph: t('schedules.promptPh'), hint: t('schedules.promptHintDefault') };
    }

    function genOverrideCount(form) {
      let n = 0;
      for (const k of ['width', 'height', 'steps', 'seed', 'cfg', 'sampler', 'backend', 'modelId']) {
        const v = form[k];
        if (v !== null && v !== undefined && String(v).trim() !== '') n += 1;
      }
      return n;
    }

    function genSummaryText(form) {
      const n = genOverrideCount(form);
      if (n === 0) return t('schedules.genDefaultSub');
      const suffix = ({ one: 'One', few: 'Few', many: 'Many' })[pluralForm(n, 'one', 'few', 'many')];
      return t(`schedules.genOverride${suffix}`, { count: n });
    }

    function loraNameOf(ref) {
      const found = (getState().loras || []).find((l) => l.id === ref.lora_id);
      if (found) return found.name || found.file_name || found.id;
      if (ref.path) return basename(ref.path);
      return ref.lora_id || '—';
    }

    function loraDefaultHintText() {
      const defs = (getState().settings || {}).default_loras || [];
      if (!defs.length) return t('schedules.loraDefaultHintNone');
      return t('schedules.loraDefaultHintList', { list: defs.map(loraNameOf).join(', ') });
    }

    function loraSummaryText(form) {
      if (form.useDefaultLoras) return t('schedules.loraSummaryDefault');
      if (!form.loras.length) return t('schedules.loraSummaryNone');
      return t('schedules.loraSelected', { n: form.loras.length });
    }

    function timeFieldHtml(form) {
      return `
        <div class="field">
          <label class="field-label" for="sched-f-time">${esc(t('schedules.fTime'))}</label>
          <input class="input" type="time" id="sched-f-time" data-when="time" value="${esc(form.time)}" step="60">
        </div>`;
    }

    function intervalFieldHtml(form) {
      return `
        <div class="field">
          <label class="field-label" for="sched-f-interval">${esc(t('schedules.fInterval'))}</label>
          <div class="input-affix has-suffix">
            <input class="input" id="sched-f-interval" data-when="interval" type="text" inputmode="numeric" autocomplete="off"
              value="${esc(form.interval)}" placeholder="1440" aria-describedby="sched-interval-hint">
            <span class="suffix">${esc(t('schedules.unitMin'))}</span>
          </div>
        </div>`;
    }

    function intervalHintHtml(form) {
      const n = parseIntStrict(form.interval);
      const ok = Number.isInteger(n) && n >= 1;
      return `<div class="sched-every-hint${ok ? '' : ' is-bad'}" id="sched-interval-hint" data-interval-hint>
        ${icon(ok ? 'timer' : 'circle-alert', 13)}<span>${esc(ok ? everyLabel(n) : t('schedules.intervalBad'))}</span>
      </div>`;
    }

    /** Run-condition fields; also rendered inside "When" for the idle trigger. */
    function conditionsFieldsHtml(form, idleMode) {
      const gpuCpu = isEffectiveCpuBackend(form.backend, (getState().settings || {}).backend);
      const idleBlock = idleMode
        ? `
          <div class="sched-cond">
            <div class="sched-cond-row">
              <div class="sched-opt-text">
                <label class="sched-opt-title" for="sched-f-min-idle">${esc(t('schedules.fMinIdle'))}</label>
                <div class="field-hint">${esc(t('schedules.fRequireIdleHint'))}</div>
              </div>
              <div class="input-affix has-suffix sched-short-input">
                <input class="input" id="sched-f-min-idle" data-f="minIdle" type="text" inputmode="numeric" autocomplete="off" value="${esc(form.minIdle)}" placeholder="10" aria-label="${esc(t('schedules.fMinIdle'))}">
                <span class="suffix">${esc(t('schedules.unitMin'))}</span>
              </div>
            </div>
          </div>`
        : `
          <div class="sched-cond">
            <div class="sched-cond-row">
              <div class="sched-opt-text">
                <div class="sched-opt-title">${esc(t('schedules.fRequireIdle'))}</div>
                <div class="field-hint">${esc(t('schedules.fRequireIdleHint'))}</div>
              </div>
              ${switchHtml('require-idle', form.requireIdle, t('schedules.fRequireIdle'))}
            </div>
            <div class="sched-cond-extra" data-idle-extra ${form.requireIdle ? '' : 'hidden'}>
              <label class="field-label" for="sched-f-min-idle">${esc(t('schedules.fMinIdle'))}</label>
              <div class="input-affix has-suffix sched-short-input">
                <input class="input" id="sched-f-min-idle" data-f="minIdle" type="text" inputmode="numeric" autocomplete="off" value="${esc(form.minIdle)}" placeholder="5">
                <span class="suffix">${esc(t('schedules.unitMin'))}</span>
              </div>
            </div>
          </div>`;
      return `
        <div class="sched-conds">
          ${idleBlock}
          <div class="sched-cond sched-cond-row">
            <div class="sched-opt-text">
              <div class="sched-opt-title">${esc(t('schedules.fRequireLocked'))}</div>
              <div class="field-hint">${esc(t('schedules.fRequireLockedHint'))}</div>
            </div>
            ${switchHtml('require-locked', form.requireLocked, t('schedules.fRequireLocked'))}
          </div>
          <div class="sched-cond sched-cond-row">
            <div class="sched-opt-text">
              <label class="sched-opt-title" for="sched-f-max-cpu">${esc(t('schedules.fMaxCpu'))}</label>
              <div class="field-hint">${esc(t('schedules.fMaxCpuHint'))}</div>
            </div>
            <div class="input-affix has-suffix sched-num-input">
              <input class="input" id="sched-f-max-cpu" data-f="maxCpu" type="text" inputmode="decimal" autocomplete="off" value="${esc(form.maxCpu)}" placeholder="0" aria-label="${esc(t('schedules.fMaxCpu'))}">
              <span class="suffix">%</span>
            </div>
          </div>
          <div class="sched-cond sched-cond-row" data-gpu-cond>
            <div class="sched-opt-text">
              <label class="sched-opt-title" for="sched-f-max-gpu">${esc(t('schedules.fMaxGpu'))}</label>
              <div class="field-hint" data-gpu-hint>${esc(t(gpuCpu ? 'schedules.fMaxGpuCpuHint' : 'schedules.fMaxGpuHint'))}</div>
            </div>
            <div class="input-affix has-suffix sched-num-input">
              <input class="input" id="sched-f-max-gpu" data-f="maxGpu" type="text" inputmode="decimal" autocomplete="off" value="${esc(form.maxGpu)}" placeholder="0" aria-label="${esc(t('schedules.fMaxGpu'))}" ${gpuCpu ? 'disabled' : ''}>
              <span class="suffix">%</span>
            </div>
          </div>
          <div class="sched-cond sched-cond-row">
            <div class="sched-opt-text">
              <label class="sched-opt-title" for="sched-f-min-ram">${esc(t('schedules.fMinRam'))}</label>
              <div class="field-hint">${esc(t('schedules.fMinRamHint'))}</div>
            </div>
            <div class="input-affix has-suffix sched-num-input">
              <input class="input" id="sched-f-min-ram" data-f="minRam" type="text" inputmode="numeric" autocomplete="off" value="${esc(form.minRam)}" placeholder="0" aria-label="${esc(t('schedules.fMinRam'))}">
              <span class="suffix">${esc(t('schedules.unitMb'))}</span>
            </div>
          </div>
        </div>`;
    }

    function whenHtml(form) {
      switch (form.mode) {
        case 'once':
          return `
            <div class="sched-when-grid">
              <div class="field">
                <label class="field-label" for="sched-f-date">${esc(t('schedules.fDate'))}</label>
                <input class="input" type="date" id="sched-f-date" data-when="date" value="${esc(form.date)}" min="${isoDate(0)}">
              </div>
              ${timeFieldHtml(form)}
            </div>
            <div class="field-hint">${esc(t('schedules.hOnce'))}</div>`;
        case 'daily':
          return `
            <div class="sched-when-grid">${timeFieldHtml(form)}</div>
            <div class="field-hint">${esc(t('schedules.hDaily'))}</div>`;
        case 'weekly':
          return `
            <div class="sched-when-grid">${timeFieldHtml(form)}</div>
            <div class="field">
              <span class="field-label">${esc(t('schedules.fWeekdays'))}</span>
              <div class="sched-days" role="group" aria-label="${esc(t('schedules.fWeekdays'))}">
                ${WEEKDAYS.map((d) => {
                  const on = form.weekdays.includes(d.n);
                  return `<button type="button" class="sched-day${on ? ' active' : ''}" data-day="${d.n}" aria-pressed="${on}" aria-label="${esc(t(`common.day.${d.key}Full`))}">${esc(t(`common.day.${d.key}`))}</button>`;
                }).join('')}
              </div>
            </div>
            <div class="field-hint">${esc(t('schedules.hWeekly'))}</div>`;
        case 'seasonal':
          return `
            <div class="sched-when-grid">
              ${timeFieldHtml(form)}
              <div class="field">
                <span class="field-label">${esc(t('schedules.fSeason'))}</span>
                <div data-sel="season"></div>
              </div>
            </div>
            <div class="field-hint">${esc(t('schedules.hSeasonal'))}</div>`;
        case 'interval':
          return `
            <div class="sched-when-grid">${intervalFieldHtml(form)}</div>
            ${intervalHintHtml(form)}
            <div class="field-hint">${esc(t('schedules.hInterval'))}</div>`;
        case 'idle':
          return `
            <div class="sched-prompt-note sched-conds-note">${icon('info', 13)}<span>${esc(t('schedules.idleWhenNote'))}</span></div>
            ${conditionsFieldsHtml(form, true)}
            <div class="field-hint">${esc(t('schedules.hIdle'))}</div>`;
        default:
          return '';
      }
    }

    function promptModeToggleHtml(form) {
      const fixed = form.promptMode !== 'random';
      return `
        <div class="sched-seg" role="group" aria-label="${esc(t('schedules.promptModeAria'))}">
          <button type="button" class="sched-seg-btn${fixed ? ' is-on' : ''}" data-prompt-mode="fixed" aria-pressed="${fixed}">
            ${icon('file-text', 14)}<span>${esc(t('schedules.promptModeFixed'))}</span>
          </button>
          <button type="button" class="sched-seg-btn${fixed ? '' : ' is-on'}" data-prompt-mode="random" aria-pressed="${!fixed}">
            ${icon('wand-sparkles', 14)}<span>${esc(t('schedules.promptModeRandom'))}</span>
          </button>
        </div>`;
    }

    function promptPaneHtml(form) {
      if (form.promptMode === 'random') {
        const list = Array.isArray(form.promptList) ? form.promptList : [];
        const cards = list.map((entry, idx) => {
          const prompt = String(entry && entry.prompt != null ? entry.prompt : '');
          const negative = String(entry && entry.negative_prompt != null ? entry.negative_prompt : '').trim();
          return `
            <div class="sched-plist-card" data-prompt-idx="${idx}">
              <span class="sched-plist-num" aria-hidden="true">${idx + 1}</span>
              <div class="sched-plist-text">
                <div class="sched-plist-prompt">${esc(prompt)}</div>
                ${negative ? `<div class="sched-plist-neg">${esc(t('schedules.promptNegativePreview', { text: negative }))}</div>` : ''}
              </div>
              <div class="sched-plist-actions">
                <button type="button" class="btn-icon btn-sm" data-act="prompt-edit" data-idx="${idx}" aria-label="${esc(t('schedules.promptEdit'))}" data-tip="${esc(t('schedules.promptEdit'))}">${icon('pencil', 14)}</button>
                <button type="button" class="btn-icon btn-sm sched-plist-del" data-act="prompt-delete" data-idx="${idx}" aria-label="${esc(t('schedules.promptDelete'))}" data-tip="${esc(t('schedules.promptDelete'))}">${icon('trash-2', 14)}</button>
              </div>
            </div>`;
        }).join('');
        const body = list.length
          ? `<div class="sched-plist">
              <div class="sched-plist-count">${esc(t('schedules.promptCount', { count: list.length }))}</div>
              <div class="sched-plist-items">${cards}</div>
              <button type="button" class="btn btn-secondary btn-sm sched-plist-add" data-act="prompt-add">
                ${icon('plus', 14)}<span>${esc(t('schedules.promptAdd'))}</span>
              </button>
            </div>`
          : `<div class="sched-plist-empty">
              <span class="sched-plist-empty-icon" aria-hidden="true">${icon('sparkles', 21)}</span>
              <div class="sched-plist-empty-title">${esc(t('schedules.promptListEmptyTitle'))}</div>
              <div class="sched-plist-empty-text">${esc(t('schedules.promptListEmptyText'))}</div>
              <button type="button" class="btn btn-secondary btn-sm" data-act="prompt-add">
                ${icon('plus', 15)}<span>${esc(t('schedules.promptAdd'))}</span>
              </button>
            </div>`;
        return `
          <div class="sched-prompt-pane" data-prompt-pane="random">
            <div class="sched-prompt-note">${icon('info', 13)}<span>${esc(t('schedules.promptRandomHint'))}</span></div>
            ${body}
          </div>`;
      }
      const pUi = promptUi(form.mode);
      const optional = pUi.optional ? ` <span class="optional">${esc(t('common.optional'))}</span>` : '';
      return `
        <div class="sched-prompt-pane" data-prompt-pane="fixed">
          <div class="field">
            <label class="field-label" for="sched-f-prompt">${esc(pUi.label)}${optional}</label>
            <textarea class="textarea" id="sched-f-prompt" data-f="prompt" rows="3" placeholder="${esc(pUi.ph)}">${esc(form.prompt)}</textarea>
            <div class="field-hint">${esc(pUi.hint)}</div>
          </div>
          <div class="field">
            <label class="field-label" for="sched-f-neg">${esc(t('schedules.fNegative'))} <span class="optional">${esc(t('common.optional'))}</span></label>
            <textarea class="textarea sched-neg" id="sched-f-neg" data-f="negative" rows="2" placeholder="${esc(t('schedules.negativePh'))}">${esc(form.negative)}</textarea>
            <div class="field-hint">${esc(t('schedules.negativeHint'))}</div>
          </div>
        </div>`;
    }

    function promptDialogBodyHtml(entry) {
      const prompt = String(entry && entry.prompt != null ? entry.prompt : '');
      const negative = String(entry && entry.negative_prompt != null ? entry.negative_prompt : '');
      return `
        <div class="sched-pd">
          <div class="field">
            <label class="field-label" for="sched-pd-prompt">${esc(t('schedules.fPrompt'))}</label>
            <textarea class="textarea sched-pd-prompt" id="sched-pd-prompt" data-pd="prompt" rows="4" placeholder="${esc(t('schedules.promptPh'))}" data-autofocus>${esc(prompt)}</textarea>
          </div>
          <div class="field">
            <label class="field-label" for="sched-pd-negative">${esc(t('schedules.fNegative'))} <span class="optional">${esc(t('common.optional'))}</span></label>
            <textarea class="textarea sched-pd-neg" id="sched-pd-negative" data-pd="negative" rows="2" placeholder="${esc(t('schedules.negativePh'))}">${esc(negative)}</textarea>
          </div>
          <div class="field-error sched-pd-error" data-pd-error role="alert"></div>
        </div>`;
    }

    function editorBodyHtml(form, settings, genOpen, loraOpen) {
      return `
        <div class="sched-form" novalidate>
          <div class="sched-form-error callout callout-danger hidden" role="alert" tabindex="-1">
            ${icon('circle-alert', 16)}
            <div class="sched-form-error-text"></div>
          </div>

          <section class="sched-sec">
            <div class="section-label">${esc(t('schedules.secBasics'))}</div>
            <div class="field">
              <label class="field-label" for="sched-f-name">${esc(t('schedules.fName'))}</label>
              <input class="input" id="sched-f-name" data-f="name" type="text" maxlength="120" autocomplete="off" spellcheck="false"
                placeholder="${esc(t('schedules.fNamePh'))}" value="${esc(form.name)}" data-autofocus>
            </div>
            <div class="sched-opt-row">
              <div class="sched-opt-text">
                <div class="sched-opt-title">${esc(t('schedules.fEnabled'))}</div>
                <div class="field-hint">${esc(t('schedules.fEnabledHint'))}</div>
              </div>
              ${switchHtml('enabled', form.enabled, t('schedules.fEnabled'))}
            </div>
          </section>

          <section class="sched-sec">
            <div class="section-label">${esc(t('schedules.secWhen'))}</div>
            <div class="sched-modes" role="group" aria-label="${esc(t('schedules.modeGroupAria'))}">
              ${MODES.map((m) => {
                const on = m === form.mode;
                return `<button type="button" class="sched-mode-tile tone-${MODE_TONES[m]}${on ? ' active' : ''}" data-mode="${m}" aria-pressed="${on}">
                  <span class="sched-mode-ico">${icon(MODE_ICONS[m], 17)}</span>
                  <span class="sched-mode-name">${esc(modeLabel(m))}</span>
                </button>`;
              }).join('')}
            </div>
            <div class="sched-when-body" data-when></div>
          </section>

          <section class="sched-sec" data-prompt-section>
            <div class="section-label">${esc(t('schedules.secPrompt'))}</div>
            ${promptModeToggleHtml(form)}
            <div class="sched-prompt-host" data-prompt-host>${promptPaneHtml(form)}</div>
          </section>

          <details class="sched-group sched-sec" data-group="gen" ${genOpen ? 'open' : ''}>
            <summary class="sched-group-sum">
              <span class="sched-group-ico">${icon('sliders-horizontal', 16)}</span>
              <span class="sched-group-text">
                <span class="sched-group-title">${esc(t('schedules.secGeneration'))}</span>
                <span class="sched-group-sub" data-gen-sub>${esc(genSummaryText(form))}</span>
              </span>
              <span class="sched-group-chev">${icon('chevron-down', 16)}</span>
            </summary>
            <div class="sched-group-body">
              <div class="field-row">
                <div class="field">
                  <span class="field-label">${esc(t('schedules.fModel'))}</span>
                  <div data-sel="model"></div>
                </div>
                <div class="field">
                  <span class="field-label">${esc(t('schedules.fBackend'))}</span>
                  <div data-sel="backend"></div>
                </div>
              </div>
              <div class="field-row">
                <div class="field">
                  <label class="field-label" for="sched-f-width">${esc(t('schedules.fWidth'))}</label>
                  <input class="input" id="sched-f-width" data-f="width" type="text" inputmode="numeric" autocomplete="off"
                    value="${esc(form.width)}" placeholder="${esc(String(settings.width || 512))}">
                </div>
                <div class="field">
                  <label class="field-label" for="sched-f-height">${esc(t('schedules.fHeight'))}</label>
                  <input class="input" id="sched-f-height" data-f="height" type="text" inputmode="numeric" autocomplete="off"
                    value="${esc(form.height)}" placeholder="${esc(String(settings.height || 512))}">
                </div>
              </div>
              <div class="field-hint">${esc(t('schedules.hSize', { w: settings.width || 512, h: settings.height || 512 }))}</div>
              <div class="field-row-3">
                <div class="field">
                  <label class="field-label" for="sched-f-steps">${esc(t('schedules.fSteps'))}</label>
                  <input class="input" id="sched-f-steps" data-f="steps" type="text" inputmode="numeric" autocomplete="off"
                    value="${esc(form.steps)}" placeholder="${esc(String(settings.steps || 20))}">
                </div>
                <div class="field">
                  <label class="field-label" for="sched-f-seed">${esc(t('schedules.fSeed'))}</label>
                  <input class="input" id="sched-f-seed" data-f="seed" type="text" inputmode="numeric" autocomplete="off"
                    value="${esc(form.seed)}" placeholder="${esc(t('schedules.phRandom'))}">
                </div>
                <div class="field">
                  <label class="field-label" for="sched-f-cfg">${esc(t('schedules.fCfg'))}</label>
                  <input class="input" id="sched-f-cfg" data-f="cfg" type="text" inputmode="decimal" autocomplete="off"
                    value="${esc(form.cfg)}" placeholder="${esc(String(settings.cfg_scale ?? 7))}">
                </div>
              </div>
              <div class="field">
                <span class="field-label">${esc(t('schedules.fSampler'))}</span>
                <div data-sel="sampler"></div>
              </div>
              <div class="field-hint">${esc(t('schedules.hGenNumeric'))}</div>
            </div>
          </details>

          <details class="sched-group sched-sec" data-group="lora" ${loraOpen ? 'open' : ''}>
            <summary class="sched-group-sum">
              <span class="sched-group-ico">${icon('layers', 16)}</span>
              <span class="sched-group-text">
                <span class="sched-group-title">${esc(t('schedules.secLoras'))}</span>
                <span class="sched-group-sub" data-lora-summary>${esc(loraSummaryText(form))}</span>
              </span>
              <span class="sched-group-chev">${icon('chevron-down', 16)}</span>
            </summary>
            <div class="sched-group-body">
              <div class="sched-opt-row">
                <div class="sched-opt-text">
                  <div class="sched-opt-title">${esc(t('schedules.fLoraDefault'))}</div>
                  <div class="field-hint" data-lora-default-hint>${esc(loraDefaultHintText())}</div>
                </div>
                ${switchHtml('lora-default', form.useDefaultLoras, t('schedules.fLoraDefault'))}
              </div>
              <div data-lora-panel></div>
            </div>
          </details>

          <section class="sched-sec" data-conditions-section ${form.mode === 'idle' ? 'hidden' : ''}>
            <div class="section-label">${esc(t('schedules.secConditions'))}</div>
            <div class="sched-prompt-note sched-conds-note">${icon('info', 13)}<span>${esc(t('schedules.conditionsAndNote'))}</span></div>
            <div data-conditions-host>${form.mode === 'idle' ? '' : conditionsFieldsHtml(form, false)}</div>
          </section>

          <section class="sched-sec">
            <div class="section-label">${esc(t('schedules.secOutput'))}</div>
            <div class="sched-conds">
              <div class="sched-cond sched-cond-row">
                <div class="sched-opt-text">
                  <div class="sched-opt-title">${esc(t('schedules.fApply'))}</div>
                  <div class="field-hint">${esc(t('schedules.fApplyHint'))}</div>
                </div>
                ${switchHtml('apply', form.apply, t('schedules.fApply'))}
              </div>
              <div class="sched-cond sched-cond-row sched-apply-target-row" data-apply-target-row ${form.apply ? '' : 'hidden'}>
                <div class="sched-opt-text">
                  <div class="sched-opt-title">${esc(t('schedules.fApplyTarget'))}</div>
                  <div class="field-hint">${esc(t('schedules.fApplyTargetHint'))}</div>
                </div>
                <div class="sched-apply-target-sel" data-sel="applyTarget"></div>
              </div>
              <div class="sched-cond sched-cond-row">
                <div class="sched-opt-text">
                  <div class="sched-opt-title">${esc(t('schedules.fQuiet'))}</div>
                  <div class="field-hint">${esc(t('schedules.fQuietHint'))}</div>
                </div>
                ${switchHtml('quiet', form.quiet, t('schedules.fQuiet'))}
              </div>
            </div>
          </section>
        </div>`;
    }

    function editorFooterHtml(editing) {
      return `
        ${editing ? `<button type="button" class="btn btn-danger-soft sched-del-btn" data-act="delete" aria-label="${esc(t('schedules.deleteAction'))}">${icon('trash-2', 15)}<span>${esc(t('schedules.deleteAction'))}</span></button>` : ''}
        <span class="sched-foot-spacer"></span>
        <button type="button" class="btn btn-ghost" data-act="cancel">${esc(t('common.action.cancel'))}</button>
        <button type="button" class="btn btn-primary" data-act="save">
          ${icon('check', 15)}<span>${esc(editing ? t('schedules.saveBtn') : t('schedules.createBtn'))}</span>
        </button>`;
    }

    /* ======================================================================
       Editor: selects, LoRA panel, lifecycle
       ====================================================================== */
    let editorToken = 0;

    function teardownEditor() {
      if (!drawer) return;
      const d = drawer;
      drawer = null;
      editorToken += 1;
      try { d.cleanup?.(); } catch { /* ignore */ }
      try { d.handle?.close(); } catch { /* ignore */ }
    }

    function backendLabel(key) {
      const map = { auto: 'backendAuto', cpu: 'backendCpu', cuda: 'backendCuda', vulkan: 'backendVulkan' };
      const k = map[String(key || '').toLowerCase()];
      return k ? t(`schedules.${k}`) : String(key || t('common.auto'));
    }

    function samplerLabel(value) {
      if (value === 'auto') return t('common.auto');
      const names = {
        euler: 'Euler', euler_a: 'Euler a', heun: 'Heun', dpm2: 'DPM2',
        'dpm++2s_a': 'DPM++ 2S a', 'dpm++2m': 'DPM++ 2M', 'dpm++2mv2': 'DPM++ 2M v2',
        ipndm: 'iPNDM', ipndm_v: 'iPNDM v1', lcm: 'LCM', ddim_trailing: 'DDIM trailing', er_sde: 'ER-SDE',
      };
      return names[value] || String(value);
    }

    function modelOptions(form) {
      const all = getState().models || [];
      const settings = getState().settings || {};
      const ready = all.filter((m) => m && m.id && m.status === 'ready');
      const defId = settings.default_model_id || '';
      let defHint = t('schedules.defaultModelNone');
      if (defId) {
        const dm = all.find((m) => m && m.id === defId);
        defHint = t('schedules.nowValue', { value: dm ? (dm.file_name || dm.name || dm.id) : defId });
      }
      const opts = [{ value: '', label: t('schedules.optDefault'), hint: defHint, icon: 'settings-2' }];
      for (const m of ready) {
        opts.push({ value: m.id, label: m.file_name || m.name || m.id, hint: m.family || '' });
      }
      if (form.modelId && !opts.some((o) => o.value === form.modelId)) {
        opts.push({ value: form.modelId, label: form.modelId, hint: t('schedules.optModelMissing') });
      }
      return opts;
    }

    function backendOptions(form) {
      const settings = getState().settings || {};
      const current = String(settings.backend || 'auto').toLowerCase();
      const opts = [{
        value: '',
        label: t('schedules.optDefault'),
        hint: t('schedules.nowValue', { value: backendLabel(BACKENDS.includes(current) ? current : 'auto') }),
        icon: 'settings-2',
      }];
      const rows = [
        { value: 'auto', label: t('schedules.backendAuto'), hint: t('schedules.backendAutoHint'), icon: 'zap' },
        { value: 'cpu', label: t('schedules.backendCpu'), hint: t('schedules.backendCpuHint'), icon: 'cpu' },
        { value: 'cuda', label: t('schedules.backendCuda'), hint: t('schedules.backendCudaHint'), icon: 'gauge' },
        { value: 'vulkan', label: t('schedules.backendVulkan'), hint: t('schedules.backendVulkanHint'), icon: 'layers' },
      ];
      opts.push(...rows);
      if (form.backend && !BACKENDS.includes(form.backend)) {
        opts.push({ value: form.backend, label: form.backend, hint: t('schedules.optUnknown') });
      }
      return opts;
    }

    function samplerOptions(form) {
      const settings = getState().settings || {};
      const curSampler = settings.sampler || 'auto';
      const opts = [{
        value: '',
        label: t('schedules.optDefault'),
        hint: t('schedules.nowValue', { value: samplerLabel(curSampler) }),
        icon: 'settings-2',
      }];
      for (const s of SAMPLERS) opts.push({ value: s, label: samplerLabel(s) });
      if (form.sampler && !SAMPLERS.includes(form.sampler)) {
        opts.push({ value: form.sampler, label: form.sampler, hint: t('schedules.optUnknown') });
      }
      return opts;
    }

    function seasonOptions() {
      return SEASONS.map((s) => ({ value: s, label: seasonLabel(s), icon: SEASON_ICONS[s] }));
    }

    function loraKey(ref) {
      if (ref.lora_id) return ref.lora_id;
      if (ref.path) return `path:${ref.path}`;
      return '';
    }

    function loraRowDefs(form) {
      const rows = [];
      const known = new Set();
      for (const l of getState().loras || []) {
        if (!l || !l.id || known.has(l.id)) continue;
        known.add(l.id);
        rows.push({
          key: l.id,
          id: l.id,
          path: '',
          name: l.name || l.file_name || l.id,
          sub: l.status && l.status !== 'ready' ? t(`common.status.${l.status}`) : '',
        });
      }
      for (const ref of form.loras) {
        const key = loraKey(ref);
        if (!key || known.has(key)) continue;
        known.add(key);
        rows.push({
          key,
          id: ref.lora_id || '',
          path: ref.path || '',
          name: ref.lora_id ? ref.lora_id : (basename(ref.path) || '—'),
          sub: t('schedules.loraUnknown'),
        });
      }
      return rows;
    }

    function loraPanelHtml(form) {
      if (form.useDefaultLoras) return '';
      const lib = (getState().loras || []).filter((l) => l && l.id);
      const rows = loraRowDefs(form);
      let html = '';
      if (!lib.length) {
        html += `
          <div class="sched-lora-empty">
            <p>${esc(t('schedules.loraEmpty'))}</p>
            <button type="button" class="btn btn-sm btn-secondary" data-act="open-settings">
              ${icon('settings-2', 14)}<span>${esc(t('schedules.openSettings'))}</span>
            </button>
          </div>`;
      }
      if (rows.length) {
        html += `<div class="sched-lora-list">${rows.map((r) => {
          const ref = form.loras.find((x) => loraKey(x) === r.key);
          const on = Boolean(ref);
          const weight = ref ? ref.weight : '';
          return `
            <div class="sched-lora-row${on ? ' is-on' : ''}" data-lora-key="${esc(r.key)}" data-lora-id="${esc(r.id)}" data-lora-path="${esc(r.path)}">
              <label class="sched-lora-pick">
                <input type="checkbox" class="sched-lora-cb" data-lora-check="${esc(r.key)}" ${on ? 'checked' : ''}>
                <span class="sched-lora-box" aria-hidden="true">${icon('check', 12)}</span>
                <span class="sched-lora-text">
                  <span class="sched-lora-name truncate">${esc(r.name)}</span>
                  ${r.sub ? `<span class="sched-lora-sub">${esc(r.sub)}</span>` : ''}
                </span>
              </label>
              <div class="input-affix has-suffix sched-lora-weight">
                <input class="input input-sm" type="text" inputmode="decimal" autocomplete="off"
                  data-lora-weight="${esc(r.key)}" value="${esc(weight)}" placeholder="1.0"
                  aria-label="${esc(t('schedules.loraWeightAria', { name: r.name }))}" ${on ? '' : 'disabled'}>
                <span class="suffix">×</span>
              </div>
            </div>`;
        }).join('')}</div>
        <div class="sched-lora-foot" ${form.loras.length >= MAX_LORAS ? '' : 'hidden'}>
          <span class="field-hint" data-lora-limit ${form.loras.length >= MAX_LORAS ? '' : 'hidden'}>${esc(t('schedules.loraLimitReached'))}</span>
        </div>`;
      }
      return html;
    }

    function openEditor(scheduleId) {
      if (destroyed) return;
      closeMenu();
      const existing = scheduleId ? findSchedule(scheduleId) : null;
      if (scheduleId && !existing) {
        ui.toast.error(t('schedules.notFound'));
        refreshSchedules().catch(() => {});
        return;
      }
      if (drawer) teardownEditor();

      const settings = getState().settings || {};
      const form = existing ? formFromSchedule(existing) : defaultForm();
      const editing = Boolean(existing);
      const genOpen = existing ? hasGenOverride(existing.params || {}) : false;
      const loraOpen = existing ? !form.useDefaultLoras : false;
      const selects = {};
      let saving = false;
      let promptModal = null;
      const token = ++editorToken;

      const d = {
        handle: null,
        scheduleId: form.id || '',
        cleanup: null,
        syncData: null,
      };

      const handle = ui.showDrawer({
        size: 'wide',
        className: 'sched-drawer-layer',
        title: editing ? t('schedules.editTitle') : t('schedules.newTitle'),
        subtitle: editing ? t('schedules.editSub') : t('schedules.newSub'),
        body: editorBodyHtml(form, settings, genOpen, loraOpen),
        footer: editorFooterHtml(editing),
        dismissible: true,
        onClose: () => {
          cleanup();
          if (drawer && drawer.handle === handle) drawer = null;
        },
      });
      d.handle = handle;
      drawer = d;

      const body = handle.body;
      const foot = handle.foot;
      const isCurrent = () => !destroyed && token === editorToken && handle.isOpen && drawer === d;

      function closePromptModal() {
        const m = promptModal;
        promptModal = null;
        if (m) {
          try { m.close(); } catch { /* ignore */ }
        }
      }

      function cleanup() {
        closePromptModal();
        for (const key of Object.keys(selects)) {
          try { selects[key]?.destroy?.(); } catch { /* ignore */ }
          delete selects[key];
        }
        body.removeEventListener('click', onBodyClick);
        body.removeEventListener('input', onBodyInput);
        body.removeEventListener('change', onBodyChange);
        foot.removeEventListener('click', onFootClick);
      }
      d.cleanup = cleanup;

      /* ------------------------------ Selects ------------------------------ */
      const modelHost = qs('[data-sel="model"]', body);
      if (modelHost) {
        selects.model = createSelect({
          options: modelOptions(form),
          value: form.modelId ?? '',
          ariaLabel: t('schedules.fModel'),
          emptyText: t('schedules.noResults'),
          onChange: (v) => { form.modelId = v === '' ? null : v; updateGenSummary(); clearSelectInvalid('model'); },
        });
        modelHost.appendChild(selects.model.el);
      }
      const backendHost = qs('[data-sel="backend"]', body);
      if (backendHost) {
        selects.backend = createSelect({
          options: backendOptions(form),
          value: form.backend ?? '',
          ariaLabel: t('schedules.fBackend'),
          emptyText: t('schedules.noResults'),
          onChange: (v) => { form.backend = v === '' ? null : v; updateGenSummary(); clearSelectInvalid('backend'); syncGpuCondition(); },
        });
        backendHost.appendChild(selects.backend.el);
      }
      const samplerHost = qs('[data-sel="sampler"]', body);
      if (samplerHost) {
        selects.sampler = createSelect({
          options: samplerOptions(form),
          value: form.sampler ?? '',
          ariaLabel: t('schedules.fSampler'),
          emptyText: t('schedules.noResults'),
          onChange: (v) => { form.sampler = v === '' ? null : v; updateGenSummary(); clearSelectInvalid('sampler'); },
        });
        samplerHost.appendChild(selects.sampler.el);
      }
      const applyTargetHost = qs('[data-sel="applyTarget"]', body);
      if (applyTargetHost) {
        selects.applyTarget = createSelect({
          options: [
            { value: 'desktop', label: t('schedules.targetDesktop'), hint: t('schedules.targetDesktopHint'), icon: 'monitor' },
            { value: 'lock', label: t('schedules.targetLock'), hint: t('schedules.targetLockHint'), icon: 'lock' },
            { value: 'both', label: t('schedules.targetBoth'), hint: t('schedules.targetBothHint'), icon: 'layers' },
          ],
          value: WALLPAPER_TARGETS.includes(form.applyTarget) ? form.applyTarget : 'desktop',
          ariaLabel: t('schedules.fApplyTarget'),
          emptyText: t('schedules.noResults'),
          onChange: (v) => { form.applyTarget = WALLPAPER_TARGETS.includes(v) ? v : 'desktop'; },
        });
        applyTargetHost.appendChild(selects.applyTarget.el);
      }

      function clearSelectInvalid(key) {
        const sel = selects[key];
        sel?.button?.classList.remove('is-invalid');
        sel?.el?.classList.remove('is-invalid');
      }

      function updateGenSummary() {
        const el = qs('[data-gen-sub]', body);
        if (el) el.textContent = genSummaryText(form);
      }

      function updateLoraSummary() {
        const el = qs('[data-lora-summary]', body);
        if (el) el.textContent = loraSummaryText(form);
      }

      function setLoraLimit(show) {
        const el = qs('[data-lora-limit]', body);
        if (!el) return;
        el.hidden = !show;
        const foot = el.closest('.sched-lora-foot');
        if (foot) foot.hidden = !show;
      }

      function updateIntervalHint() {
        const el = qs('[data-interval-hint]', body);
        if (!el) return;
        const n = parseIntStrict(form.interval);
        const ok = Number.isInteger(n) && n >= 1;
        el.classList.toggle('is-bad', !ok);
        el.innerHTML = `${icon(ok ? 'timer' : 'circle-alert', 13)}<span>${esc(ok ? everyLabel(n) : t('schedules.intervalBad'))}</span>`;
      }

      /** GPU condition is unavailable (and forced off) when the effective backend is CPU. */
      function syncGpuCondition() {
        const input = qs('#sched-f-max-gpu', body);
        const hint = qs('[data-gpu-hint]', body);
        const row = qs('[data-gpu-cond]', body);
        if (!input || !hint) return;
        const globalBackend = (getState().settings || {}).backend;
        const cpu = isEffectiveCpuBackend(form.backend, globalBackend);
        if (row) row.classList.toggle('is-disabled', cpu);
        input.disabled = cpu;
        if (cpu) {
          form.maxGpu = '';
          input.value = '';
          clearInvalid(input);
        }
        hint.textContent = t(cpu ? 'schedules.fMaxGpuCpuHint' : 'schedules.fMaxGpuHint');
      }

      let loraLibSig = '';
      function currentLoraLibSig() {
        return JSON.stringify((getState().loras || [])
          .filter((l) => l && l.id)
          .map((l) => [l.id, l.name || '', l.file_name || '', l.status || '']));
      }

      function renderLoraPanel() {
        const host = qs('[data-lora-panel]', body);
        if (host) host.innerHTML = loraPanelHtml(form);
        loraLibSig = currentLoraLibSig();
        updateLoraSummary();
      }

      function renderWhen() {
        if (selects.season) {
          try { selects.season.destroy(); } catch { /* ignore */ }
          delete selects.season;
        }
        const host = qs('[data-when]', body);
        if (!host) return;
        host.innerHTML = whenHtml(form);
        if (form.mode === 'seasonal') {
          const seasonHost = qs('[data-sel="season"]', host);
          if (seasonHost) {
            selects.season = createSelect({
              options: seasonOptions(),
              value: form.season,
              ariaLabel: t('schedules.fSeason'),
              emptyText: t('schedules.noResults'),
              onChange: (v) => { form.season = v; },
            });
            seasonHost.appendChild(selects.season.el);
          }
        }
      }

      function renderConditionsSection() {
        const section = qs('[data-conditions-section]', body);
        const host = qs('[data-conditions-host]', body);
        const idle = form.mode === 'idle';
        if (section) section.hidden = idle;
        if (host) host.innerHTML = idle ? '' : conditionsFieldsHtml(form, false);
      }

      function renderPromptSection() {
        const host = qs('[data-prompt-host]', body);
        if (!host) return;
        host.innerHTML = promptPaneHtml(form);
        host.classList.remove('is-invalid');
        const active = form.promptMode === 'random' ? 'random' : 'fixed';
        qsa('[data-prompt-mode]', body).forEach((b) => {
          const on = b.dataset.promptMode === active;
          b.classList.toggle('is-on', on);
          b.setAttribute('aria-pressed', String(on));
        });
      }

      function setPromptMode(next) {
        const mode = next === 'random' ? 'random' : 'fixed';
        if (form.promptMode === mode) return;
        form.promptMode = mode;
        renderPromptSection();
      }

      function removePromptAt(idx) {
        if (!Array.isArray(form.promptList)) form.promptList = [];
        if (!Number.isInteger(idx) || idx < 0 || idx >= form.promptList.length) return;
        form.promptList.splice(idx, 1);
        renderPromptSection();
      }

      function openPromptDialog(editIndex) {
        if (promptModal) return;
        const idx = Number.isInteger(editIndex) && editIndex >= 0 && editIndex < form.promptList.length ? editIndex : -1;
        const editingEntry = idx >= 0;
        const draft = editingEntry ? { ...form.promptList[idx] } : { prompt: '', negative_prompt: '' };
        let handle = null;
        handle = ui.showModal({
          size: 'md',
          className: 'sched-prompt-modal',
          title: t(editingEntry ? 'schedules.promptDialogEditTitle' : 'schedules.promptDialogAddTitle'),
          body: promptDialogBodyHtml(draft),
          footer: `
            <button type="button" class="btn btn-ghost" data-pd-act="cancel">${esc(t('common.action.cancel'))}</button>
            <button type="button" class="btn btn-primary" data-pd-act="confirm">
              ${icon(editingEntry ? 'check' : 'plus', 15)}<span>${esc(editingEntry ? t('common.action.save') : t('common.action.add'))}</span>
            </button>`,
          onClose: () => {
            if (promptModal === handle) promptModal = null;
          },
          onMount: (h) => {
            const promptEl = qs('[data-pd="prompt"]', h.body);
            const negEl = qs('[data-pd="negative"]', h.body);
            const errEl = qs('[data-pd-error]', h.body);
            function clearPdError() {
              promptEl?.classList.remove('is-invalid');
              negEl?.classList.remove('is-invalid');
              if (errEl) errEl.textContent = '';
            }
            function showPdError(message, field) {
              clearPdError();
              field?.classList.add('is-invalid');
              if (errEl) errEl.textContent = message;
              else ui.toast.error(message);
              try { field?.focus({ preventScroll: true }); } catch { /* ignore */ }
            }
            function confirm() {
              if (!handle.isOpen) return;
              const prompt = String(promptEl?.value ?? '').trim();
              const negative = String(negEl?.value ?? '').trim();
              if (!prompt) {
                showPdError(t('schedules.promptRequired'), promptEl);
                return;
              }
              if (utf8Length(prompt) > MAX_PROMPT) {
                showPdError(t('schedules.errPromptLong'), promptEl);
                return;
              }
              if (utf8Length(negative) > MAX_PROMPT) {
                showPdError(t('schedules.errPromptLong'), negEl);
                return;
              }
              if (!Array.isArray(form.promptList)) form.promptList = [];
              const entry = { prompt, negative_prompt: negative };
              if (editingEntry) form.promptList[idx] = entry;
              else form.promptList.push(entry);
              promptModal = null;
              handle.close(true);
              renderPromptSection();
            }
            promptEl?.addEventListener('input', clearPdError);
            negEl?.addEventListener('input', clearPdError);
            h.foot.addEventListener('click', (event) => {
              const btn = event.target instanceof Element ? event.target.closest('[data-pd-act]') : null;
              if (!btn) return;
              event.preventDefault();
              if (btn.dataset.pdAct === 'cancel') handle.close(false);
              else if (btn.dataset.pdAct === 'confirm') confirm();
            });
            promptEl?.addEventListener('keydown', (event) => {
              if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
                event.preventDefault();
                confirm();
              }
            });
          },
        });
        promptModal = handle;
      }

      d.syncData = () => {
        if (!handle.isOpen) return;
        if (selects.model) selects.model.setOptions(modelOptions(form), form.modelId ?? '');
        if (selects.backend) selects.backend.setOptions(backendOptions(form), form.backend ?? '');
        syncGpuCondition();
        if (selects.sampler) selects.sampler.setOptions(samplerOptions(form), form.sampler ?? '');
        if (selects.season) selects.season.setOptions(seasonOptions(), form.season);
        const hint = qs('[data-lora-default-hint]', body);
        if (hint) hint.textContent = loraDefaultHintText();
        // Only rebuild LoRA rows when the library actually changed — polling must
        // not wipe focus while the user is editing a weight.
        if (!form.useDefaultLoras && loraLibSig !== currentLoraLibSig()) renderLoraPanel();
      };

      renderWhen();
      renderLoraPanel();
      syncGpuCondition();

      /* --------------------------- Body handlers --------------------------- */
      function clearInvalid(el) {
        if (!el) return;
        el.classList?.remove('is-invalid');
        const wrap = el.closest?.('.sched-days, .sched-prompt-host, .sched-lora-list, .select');
        wrap?.classList?.remove('is-invalid');
        if (wrap && wrap.classList.contains('select')) wrap.querySelector('.select-trigger')?.classList.remove('is-invalid');
      }

      function handleSwitch(sw) {
        const name = sw.dataset.switch;
        const next = toggleSwitch(sw);
        switch (name) {
          case 'enabled':
            form.enabled = next;
            break;
          case 'require-idle': {
            form.requireIdle = next;
            const extra = qs('[data-idle-extra]', body);
            if (extra) extra.hidden = !next;
            if (next && !String(form.minIdle || '').trim()) {
              form.minIdle = '5';
              const inp = qs('#sched-f-min-idle', body);
              if (inp) inp.value = '5';
            }
            const idleInp = qs('#sched-f-min-idle', body);
            if (idleInp) clearInvalid(idleInp);
            break;
          }
          case 'require-locked':
            form.requireLocked = next;
            break;
          case 'apply':
            form.apply = next;
            {
              const row = qs('[data-apply-target-row]', body);
              if (row) row.hidden = !next;
            }
            break;
          case 'quiet':
            form.quiet = next;
            break;
          case 'lora-default':
            form.useDefaultLoras = next;
            renderLoraPanel();
            break;
          default:
            break;
        }
      }

      function setMode(nextMode) {
        if (!MODES.includes(nextMode) || nextMode === form.mode) return;
        form.mode = nextMode;
        qsa('[data-mode]', body).forEach((b) => {
          const on = b.dataset.mode === nextMode;
          b.classList.toggle('active', on);
          b.setAttribute('aria-pressed', String(on));
        });
        if (nextMode === 'once' && !isValidYmd(form.date)) form.date = isoDate(1);
        renderWhen();
        renderConditionsSection();
        syncGpuCondition();
        renderPromptSection();
        clearInvalid(qs('.sched-days', body));
      }

      function toggleDay(n) {
        if (!Number.isInteger(n) || n < 1 || n > 7) return;
        const set = new Set(form.weekdays);
        if (set.has(n)) set.delete(n); else set.add(n);
        form.weekdays = [...set].sort((a, b) => a - b);
        const btn = qs(`[data-day="${n}"]`, body);
        const on = set.has(n);
        if (btn) {
          btn.classList.toggle('active', on);
          btn.setAttribute('aria-pressed', String(on));
        }
        clearInvalid(qs('.sched-days', body));
      }

      function onBodyClick(event) {
        const target = event.target instanceof Element ? event.target : null;
        if (!target) return;
        const sw = target.closest('[data-switch]');
        if (sw && body.contains(sw)) {
          event.preventDefault();
          handleSwitch(sw);
          return;
        }
        const modeBtn = target.closest('[data-mode]');
        if (modeBtn && body.contains(modeBtn)) {
          event.preventDefault();
          setMode(modeBtn.dataset.mode);
          return;
        }
        const dayBtn = target.closest('[data-day]');
        if (dayBtn && body.contains(dayBtn)) {
          event.preventDefault();
          toggleDay(Number(dayBtn.dataset.day));
          return;
        }
        const pModeBtn = target.closest('[data-prompt-mode]');
        if (pModeBtn && body.contains(pModeBtn)) {
          event.preventDefault();
          setPromptMode(pModeBtn.dataset.promptMode);
          return;
        }
        const actBtn = target.closest('[data-act]');
        if (!actBtn || !body.contains(actBtn)) return;
        const act = actBtn.dataset.act;
        if (act === 'open-settings') {
          event.preventDefault();
          teardownEditor();
          navigate('settings');
        } else if (act === 'prompt-add') {
          event.preventDefault();
          openPromptDialog(null);
        } else if (act === 'prompt-edit') {
          event.preventDefault();
          openPromptDialog(Number(actBtn.dataset.idx));
        } else if (act === 'prompt-delete') {
          event.preventDefault();
          removePromptAt(Number(actBtn.dataset.idx));
        }
      }

      function onBodyInput(event) {
        const tgt = event.target;
        if (!(tgt instanceof HTMLElement)) return;
        if (tgt.matches('[data-f]')) {
          const key = tgt.dataset.f;
          const allowed = ['name', 'prompt', 'negative', 'width', 'height', 'steps', 'seed', 'cfg', 'minIdle', 'maxCpu', 'maxGpu', 'minRam'];
          if (allowed.includes(key)) form[key] = tgt.value;
          clearInvalid(tgt);
          return;
        }
        if (tgt.matches('[data-when="time"]')) {
          form.time = tgt.value;
          clearInvalid(tgt);
          return;
        }
        if (tgt.matches('[data-when="date"]')) {
          form.date = tgt.value;
          clearInvalid(tgt);
          return;
        }
        if (tgt.matches('[data-when="interval"]')) {
          form.interval = tgt.value;
          form.intervalTouched = true;
          clearInvalid(tgt);
          updateIntervalHint();
          return;
        }
        if (tgt.matches('[data-lora-weight]')) {
          const key = tgt.dataset.loraWeight || '';
          const ref = form.loras.find((r) => loraKey(r) === key);
          if (ref) ref.weight = tgt.value;
          clearInvalid(tgt);
        }
      }

      function onBodyChange(event) {
        const tgt = event.target;
        if (!(tgt instanceof HTMLInputElement)) return;
        if (!tgt.matches('[data-lora-check]')) return;
        const row = tgt.closest('.sched-lora-row');
        if (!row) return;
        const key = row.dataset.loraKey || '';
        const idx = form.loras.findIndex((r) => loraKey(r) === key);
        const weightInput = qs('[data-lora-weight]', row);
        if (tgt.checked) {
          if (idx >= 0) return;
          if (form.loras.length >= MAX_LORAS) {
            tgt.checked = false;
            setLoraLimit(true);
            return;
          }
          const pathKey = key.startsWith('path:') ? key.slice(5) : '';
          form.loras.push({
            lora_id: row.dataset.loraId || (pathKey ? '' : key),
            path: row.dataset.loraPath || pathKey,
            weight: weightInput ? weightInput.value : '',
          });
          row.classList.add('is-on');
          if (weightInput) {
            weightInput.disabled = false;
            weightInput.classList.remove('is-invalid');
          }
        } else {
          if (idx >= 0) form.loras.splice(idx, 1);
          row.classList.remove('is-on');
          if (weightInput) weightInput.disabled = true;
        }
        setLoraLimit(form.loras.length >= MAX_LORAS);
        updateLoraSummary();
      }

      /* --------------------------- Validation ------------------------------ */
      function parseDecimalStrict(raw) {
        const text = String(raw ?? '').trim().replace(',', '.');
        if (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)$/.test(text)) return NaN;
        const n = Number(text);
        return Number.isFinite(n) ? n : NaN;
      }

      function parseUintStrict(raw) {
        const text = String(raw ?? '').trim();
        if (!/^\d+$/.test(text)) return NaN;
        const n = Number(text);
        return Number.isSafeInteger(n) ? n : NaN;
      }

      function utf8Length(text) {
        try { return new TextEncoder().encode(String(text)).length; } catch { return String(text).length; }
      }

      function findLoraRow(ref) {
        const key = loraKey(ref);
        return qsa('.sched-lora-row', body).find((r) => r.dataset.loraKey === key) || null;
      }

      function validateAndBuild() {
        const invalid = (message, field = null) => ({ ok: false, message, field });
        const nameEl = qs('#sched-f-name', body);
        const promptEl = qs('#sched-f-prompt', body);
        const negEl = qs('#sched-f-neg', body);
        const timeEl = qs('[data-when="time"]', body);
        const dateEl = qs('[data-when="date"]', body);
        const intervalEl = qs('[data-when="interval"]', body);
        const widthEl = qs('#sched-f-width', body);
        const heightEl = qs('#sched-f-height', body);
        const stepsEl = qs('#sched-f-steps', body);
        const seedEl = qs('#sched-f-seed', body);
        const cfgEl = qs('#sched-f-cfg', body);
        const minIdleEl = qs('#sched-f-min-idle', body);
        const maxCpuEl = qs('#sched-f-max-cpu', body);
        const maxGpuEl = qs('#sched-f-max-gpu', body);
        const minRamEl = qs('#sched-f-min-ram', body);

        const mode = String(form.mode || '');
        if (!MODES.includes(mode)) return invalid(t('schedules.errMode'), null);
        const name = String(form.name || '').trim();
        if (!name) return invalid(t('schedules.errName'), nameEl);

        const usesTime = mode === 'once' || mode === 'daily' || mode === 'weekly' || mode === 'seasonal';
        const timeNorm = normalizeTime(form.time);
        if (usesTime && !isValidHhmm(timeNorm)) return invalid(t('schedules.errTime'), timeEl);

        let dateOut = String(form.date || '').trim();
        if (mode === 'once' && !isValidYmd(dateOut)) return invalid(t('schedules.errDate'), dateEl);

        let weekdaysOut = [...new Set((form.weekdays || []).map(Number)
          .filter((d) => Number.isInteger(d) && d >= 1 && d <= 7))].sort((a, b) => a - b);
        if (mode === 'weekly' && !weekdaysOut.length) {
          return invalid(t('schedules.errWeekdays'), qs('.sched-days', body));
        }

        let intervalValue;
        if (mode === 'interval') {
          const n = parseUintStrict(form.interval);
          if (!Number.isInteger(n) || n < 1) {
            return invalid(t('schedules.errInterval'), intervalEl);
          }
          intervalValue = n;
        } else {
          const preserved = Number(form.origInterval);
          intervalValue = Number.isInteger(preserved) && preserved >= 1 ? preserved : 1440;
        }

        const backendRaw = form.backend === null || form.backend === undefined ? '' : String(form.backend).trim().toLowerCase();
        if (backendRaw && !BACKENDS.includes(backendRaw)) {
          return invalid(t('schedules.errBackend', { backend: backendRaw }), selects.backend?.button || null);
        }
        const backend = backendRaw || null;

        let loras = null;
        if (!form.useDefaultLoras) {
          const loraListEl = qs('.sched-lora-list', body);
          if (form.loras.length > MAX_LORAS) return invalid(t('schedules.errLoraCount'), loraListEl);
          loras = [];
          for (const ref of form.loras) {
            const id = String(ref.lora_id || '').trim();
            const pathVal = String(ref.path || '').trim();
            const weightEl = findLoraRow(ref)?.querySelector('[data-lora-weight]') || null;
            if (!id && !pathVal) return invalid(t('schedules.errLoraRef'), weightEl || loraListEl);
            const wRaw = String(ref.weight ?? '').trim();
            let weight = 1.0;
            if (wRaw !== '') {
              weight = parseDecimalStrict(wRaw);
              if (Number.isNaN(weight)) return invalid(t('schedules.errLoraWeightNum'), weightEl);
              if (weight < -4 || weight > 4) return invalid(t('schedules.errLoraWeight'), weightEl);
            }
            loras.push({ lora_id: id, path: id ? '' : pathVal, weight });
          }
        }

        const maxCpuRaw = String(form.maxCpu ?? '').trim();
        let maxCpu = 0;
        if (maxCpuRaw !== '') {
          maxCpu = parseDecimalStrict(maxCpuRaw);
          if (Number.isNaN(maxCpu) || maxCpu < 0 || maxCpu > 100) {
            return invalid(t('schedules.errMaxCpu'), maxCpuEl);
          }
        }

        // GPU load condition: forced off when the effective backend is CPU.
        const globalBackend = (getState().settings || {}).backend;
        const cpuBackend = isEffectiveCpuBackend(backend, globalBackend);
        let maxGpu = 0;
        if (!cpuBackend) {
          const maxGpuRaw = String(form.maxGpu ?? '').trim();
          if (maxGpuRaw !== '') {
            maxGpu = parseDecimalStrict(maxGpuRaw);
            if (Number.isNaN(maxGpu) || maxGpu < 0 || maxGpu > 100) {
              return invalid(t('schedules.errMaxGpu'), maxGpuEl);
            }
          }
        }

        let minIdle = null;
        if (mode === 'idle' || form.requireIdle) {
          const idleRaw = String(form.minIdle ?? '').trim();
          if (idleRaw === '') {
            minIdle = 5;
          } else {
            const n = parseUintStrict(idleRaw);
            if (!Number.isInteger(n) || n < 1) return invalid(t('schedules.errMinIdle'), minIdleEl);
            minIdle = n;
          }
        }

        const minRamRaw = String(form.minRam ?? '').trim();
        let minRam = 0;
        if (minRamRaw !== '') {
          minRam = parseUintStrict(minRamRaw);
          if (!Number.isSafeInteger(minRam) || minRam < 0) return invalid(t('schedules.errMinRam'), minRamEl);
        }

        // One-time schedules must not be in the past (with the same 5 s grace as the core).
        if (mode === 'once') {
          const [y, mo, d] = dateOut.split('-').map(Number);
          const [hh, mm] = timeNorm.split(':').map(Number);
          const dt = new Date(y, mo - 1, d, hh, mm, 0, 0);
          if (Number.isNaN(dt.getTime()) || dt.getTime() < Date.now() - 5000) {
            return invalid(t('schedules.errPast'), dateEl);
          }
        }

        // Generation overrides.
        const widthRaw = String(form.width ?? '').trim();
        let width = null;
        if (widthRaw !== '') {
          const n = parseUintStrict(widthRaw);
          if (!Number.isInteger(n) || n < 64 || n > MAX_SIDE) return invalid(t('schedules.errWidth'), widthEl);
          width = n;
        }
        const heightRaw = String(form.height ?? '').trim();
        let height = null;
        if (heightRaw !== '') {
          const n = parseUintStrict(heightRaw);
          if (!Number.isInteger(n) || n < 64 || n > MAX_SIDE) return invalid(t('schedules.errHeight'), heightEl);
          height = n;
        }
        if (width !== null && width % 8 !== 0) return invalid(t('schedules.errMult8'), widthEl);
        if (height !== null && height % 8 !== 0) return invalid(t('schedules.errMult8'), heightEl);

        const stepsRaw = String(form.steps ?? '').trim();
        let steps = null;
        if (stepsRaw !== '') {
          const n = parseUintStrict(stepsRaw);
          if (!Number.isInteger(n) || n < 1 || n > 150) return invalid(t('schedules.errSteps'), stepsEl);
          steps = n;
        }

        const cfgRaw = String(form.cfg ?? '').trim();
        let cfg = null;
        if (cfgRaw !== '') {
          const n = parseDecimalStrict(cfgRaw);
          if (Number.isNaN(n) || n < 0 || n > 30) return invalid(t('schedules.errCfg'), cfgEl);
          cfg = n;
        }

        const seedRaw = String(form.seed ?? '').trim();
        let seed = null;
        if (seedRaw !== '') {
          const n = parseIntStrict(seedRaw);
          if (!Number.isInteger(n) || !Number.isSafeInteger(n) || n < -1) return invalid(t('schedules.errSeed'), seedEl);
          seed = n;
        }

        const samplerRaw = form.sampler === null || form.sampler === undefined ? '' : String(form.sampler).trim();
        if (samplerRaw && !SAMPLERS.includes(samplerRaw)) {
          return invalid(t('schedules.errSampler', { sampler: samplerRaw }), selects.sampler?.button || null);
        }
        const sampler = samplerRaw || null;

        const effW = width ?? (Number(settings.width) || 512);
        const effH = height ?? (Number(settings.height) || 512);
        if (effW * effH > MAX_PIXELS) {
          return invalid(t('schedules.errResolution'), height !== null ? heightEl : widthEl);
        }

        const promptMode = form.promptMode === 'random' ? 'random' : 'fixed';
        const prompt = String(form.prompt ?? '').trim();
        const negative = String(form.negative ?? '').trim();
        let promptOut = '';
        let negativeOut = '';
        const promptListOut = [];
        if (promptMode === 'random') {
          const hostEl = qs('[data-prompt-host]', body);
          const list = Array.isArray(form.promptList) ? form.promptList : [];
          if (!list.length) return invalid(t('schedules.errPromptListEmpty'), hostEl);
          for (const entry of list) {
            const entryPrompt = String(entry && entry.prompt != null ? entry.prompt : '').trim();
            const entryNeg = String(entry && entry.negative_prompt != null ? entry.negative_prompt : '').trim();
            if (!entryPrompt) return invalid(t('schedules.errPromptListEmpty'), hostEl);
            if (utf8Length(entryPrompt) > MAX_PROMPT || utf8Length(entryNeg) > MAX_PROMPT) {
              return invalid(t('schedules.errPromptLong'), hostEl);
            }
            promptListOut.push({ prompt: entryPrompt, negative_prompt: entryNeg });
          }
        } else {
          if (mode !== 'seasonal' && !prompt) {
            return invalid(t('schedules.errPromptRequired'), promptEl);
          }
          if (utf8Length(prompt) > MAX_PROMPT || utf8Length(negative) > MAX_PROMPT) {
            return invalid(t('schedules.errPromptLong'), utf8Length(prompt) > MAX_PROMPT ? promptEl : negEl);
          }
          promptOut = prompt;
          negativeOut = negative;
        }

        const timeOut = mode === 'interval'
          ? (isValidHhmm(normalizeTime(form.time)) ? normalizeTime(form.time) : '09:00')
          : timeNorm;
        const seasonOut = SEASONS.includes(form.season) ? form.season : 'auto';
        const modelId = form.modelId ? String(form.modelId) : null;
        const applyTarget = WALLPAPER_TARGETS.includes(form.applyTarget) ? form.applyTarget : 'desktop';

        const params = {
          date: dateOut,
          time: timeOut,
          weekdays: weekdaysOut,
          season: seasonOut,
          interval_minutes: intervalValue,
          prompt_list: promptListOut,
          quiet: Boolean(form.quiet),
          apply_wallpaper: Boolean(form.apply),
          wallpaper_target: applyTarget,
          width,
          height,
          steps,
          seed,
          cfg_scale: cfg,
          sampler,
          backend,
          model_id: modelId,
          loras,
          require_idle: mode === 'idle' ? true : Boolean(form.requireIdle),
          min_idle_minutes: minIdle,
          require_locked: Boolean(form.requireLocked),
          max_cpu_percent: maxCpu,
          max_gpu_percent: maxGpu,
          min_free_ram_mb: minRam,
        };

        const payload = {
          id: existing ? existing.id : '',
          name,
          mode,
          enabled: Boolean(form.enabled),
          prompt: promptOut,
          negative_prompt: negativeOut,
          params,
          next_run_at: existing ? (existing.next_run_at ?? null) : null,
          last_run_at: existing ? (existing.last_run_at ?? null) : null,
          created_at: existing ? (existing.created_at || '') : '',
        };
        return { ok: true, payload };
      }

      /* --------------------------- Save / errors --------------------------- */
      function clearFormError() {
        const errEl = qs('.sched-form-error', body);
        if (errEl) errEl.classList.add('hidden');
        qsa('.is-invalid', body).forEach((el) => el.classList.remove('is-invalid'));
      }

      function showFormError(message, field) {
        const errEl = qs('.sched-form-error', body);
        qsa('.is-invalid', body).forEach((el) => el.classList.remove('is-invalid'));
        if (field) {
          const det = field.closest?.('details');
          if (det && !det.open) det.open = true;
          field.classList?.add('is-invalid');
          if (field.classList?.contains('select')) {
            field.querySelector('.select-trigger')?.classList.add('is-invalid');
          }
        }
        if (!errEl) {
          ui.toast.error(message);
          return;
        }
        const txt = qs('.sched-form-error-text', errEl);
        if (txt) txt.textContent = message;
        errEl.classList.remove('hidden');
        try { errEl.scrollIntoView?.({ block: 'start', behavior: 'smooth' }); } catch { /* ignore */ }
        try { errEl.focus({ preventScroll: true }); } catch { /* ignore */ }
      }

      function setSavingUI(on) {
        const saveBtn = qs('[data-act="save"]', foot);
        const cancelBtn = qs('[data-act="cancel"]', foot);
        const delBtn = qs('[data-act="delete"]', foot);
        if (saveBtn) {
          saveBtn.disabled = on;
          saveBtn.setAttribute('aria-busy', on ? 'true' : 'false');
          saveBtn.innerHTML = on
            ? `${ui.spinner(15)}<span>${esc(t('common.action.saving'))}</span>`
            : `${icon('check', 15)}<span>${esc(editing ? t('schedules.saveBtn') : t('schedules.createBtn'))}</span>`;
        }
        if (cancelBtn) cancelBtn.disabled = on;
        if (delBtn) delBtn.disabled = on;
      }

      async function saveEditor() {
        if (saving || !isCurrent()) return;
        const result = validateAndBuild();
        if (!result.ok) {
          showFormError(result.message, result.field);
          return;
        }
        clearFormError();
        saving = true;
        setSavingUI(true);
        try {
          const res = await request({
            cmd: editing ? 'UPDATE_SCHEDULE' : 'CREATE_SCHEDULE',
            schedule: result.payload,
          });
          saving = false;
          if (res && res.kind === 'SCHEDULES' && Array.isArray(res.schedules)) {
            setState({ schedules: res.schedules });
          } else {
            await refreshSchedules();
          }
          if (isCurrent()) {
            teardownEditor();
          } else if (drawer === d) {
            drawer = null;
          }
          ui.toast.success(t(editing ? 'schedules.toastUpdated' : 'schedules.toastCreated'));
          forceTick();
        } catch (err) {
          saving = false;
          if (!isCurrent()) return;
          setSavingUI(false);
          showFormError(humanError(err), null);
        }
      }

      function onFootClick(event) {
        const btn = event.target instanceof Element ? event.target.closest('[data-act]') : null;
        if (!btn || !foot.contains(btn) || btn.disabled) return;
        const act = btn.dataset.act;
        if (act === 'cancel') {
          if (saving) return;
          event.preventDefault();
          teardownEditor();
        } else if (act === 'save') {
          event.preventDefault();
          saveEditor();
        } else if (act === 'delete') {
          if (saving) return;
          event.preventDefault();
          if (form.id) deleteSchedule(form.id);
        }
      }

      body.addEventListener('click', onBodyClick);
      body.addEventListener('input', onBodyInput);
      body.addEventListener('change', onBodyChange);
      foot.addEventListener('click', onFootClick);

      // Keep option lists fresh if the library was not loaded yet.
      if (!(getState().models || []).length) refreshModels().catch(() => {});
      if (!(getState().loras || []).length) refreshLoras().catch(() => {});
    }

    if (params && params.create === true) openEditor(null);

    return {
      destroy() {
        destroyed = true;
        unsub();
        clearInterval(refreshTimer);
        page.removeEventListener('click', onPageClick);
        closeMenu();
        if (drawer) {
          const d = drawer;
          drawer = null;
          try { d.cleanup?.(); } catch { /* ignore */ }
          try { d.handle?.close(); } catch { /* ignore */ }
        }
      },
      onNavigate(nextParams) {
        if (nextParams && nextParams.create === true) openEditor(null);
      },
    };
  },
};

