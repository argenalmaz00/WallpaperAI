// Tiny dependency-free localization layer. Pages call register(ns, { en, ru })
// at module load and use t('ns.key', vars) at render time.

const bundles = new Map(); // ns -> { en: {...}, ru: {...} }
let current = 'en';
const langListeners = new Set();

export function register(ns, bundle) {
  const existing = bundles.get(ns) || { en: {}, ru: {} };
  existing.en = { ...(existing.en || {}), ...((bundle && bundle.en) || {}) };
  existing.ru = { ...(existing.ru || {}), ...((bundle && bundle.ru) || {}) };
  bundles.set(ns, existing);
}

export function setLang(lang) {
  const next = lang === 'ru' ? 'ru' : 'en';
  if (next === current) return;
  current = next;
  for (const fn of [...langListeners]) {
    try { fn(current); } catch (e) { console.error(e); }
  }
}

export function getLang() {
  return current;
}

export function localeTag() {
  return current === 'ru' ? 'ru-RU' : 'en-US';
}

export function onLangChange(fn) {
  langListeners.add(fn);
  return () => langListeners.delete(fn);
}

function interpolate(text, vars) {
  if (!vars) return text;
  return String(text).replace(/\{(\w+)\}/g, (match, name) => (
    vars[name] !== undefined && vars[name] !== null ? String(vars[name]) : match
  ));
}

export function hasKey(key, ns = 'common') {
  const parts = key.split('.');
  const bundle = bundles.get(parts.length > 1 ? parts[0] : ns);
  if (!bundle) return false;
  const k = parts.length > 1 ? parts.slice(1).join('.') : key;
  const table = bundle[current] || {};
  const fallback = bundle.en || {};
  return Object.prototype.hasOwnProperty.call(table, k) || Object.prototype.hasOwnProperty.call(fallback, k);
}

export function t(key, vars) {
  const parts = String(key).split('.');
  const ns = parts.length > 1 ? parts[0] : 'common';
  const k = parts.length > 1 ? parts.slice(1).join('.') : key;
  const bundle = bundles.get(ns);
  if (bundle) {
    const table = bundle[current] || {};
    const fallback = bundle.en || {};
    if (Object.prototype.hasOwnProperty.call(table, k)) return interpolate(table[k], vars);
    if (Object.prototype.hasOwnProperty.call(fallback, k)) return interpolate(fallback[k], vars);
  }
  return vars ? interpolate(key.replace(/^common\./, ''), vars) : key.replace(/^common\./, '');
}

// Shorthand used by common strings: tc('save') → t('common.save')
export function tc(key, vars) {
  return t(`common.${key}`, vars);
}

/* ==========================================================================
   Common strings
   ========================================================================== */
register('common', {
  en: {
    // Navigation
    'nav.groupCreate': 'Create',
    'nav.groupSystem': 'System',
    'nav.studio': 'Studio',
    'nav.history': 'History',
    'nav.schedules': 'Schedules',
    'nav.activity': 'Activity',
    'nav.settings': 'Settings',
    'nav.weather': 'Weather',
    'nav.setup': 'Setup',
    'nav.expandSidebar': 'Expand sidebar',
    'nav.collapseSidebar': 'Collapse sidebar',

    // Actions
    'action.save': 'Save',
    'action.saving': 'Saving…',
    'action.cancel': 'Cancel',
    'action.delete': 'Delete',
    'action.remove': 'Remove',
    'action.close': 'Close',
    'action.confirm': 'Confirm',
    'action.retry': 'Retry',
    'action.refresh': 'Refresh',
    'action.copy': 'Copy',
    'action.copied': 'Copied',
    'action.edit': 'Edit',
    'action.run': 'Run now',
    'action.apply': 'Apply',
    'action.openFolder': 'Open folder',
    'action.openFile': 'Show in folder',
    'action.saveImage': 'Save image',
    'action.details': 'Details',
    'action.more': 'More',
    'action.back': 'Back',
    'action.next': 'Continue',
    'action.done': 'Done',
    'action.import': 'Import',
    'action.add': 'Add',
    'action.create': 'Create',
    'action.search': 'Search',
    'action.show': 'Show',
    'action.hide': 'Hide',
    'action.clear': 'Clear',
    'action.applyChanges': 'Apply changes',
    'action.reset': 'Reset',
    'action.skip': 'Skip',
    'action.learnMore': 'Learn more',
    'action.tryAgain': 'Try again',

    // Generic
    'loading': 'Loading…',
    'processing': 'Processing…',
    'empty': 'Nothing here yet',
    'none': 'None',
    'auto': 'Auto',
    'off': 'Off',
    'on': 'On',
    'all': 'All',
    'unknown': 'Unknown',
    'search': 'Search',
    'optional': 'optional',
    'more': 'more',
    'less': 'Less',
    'yes': 'Yes',
    'no': 'No',
    'today': 'Today',
    'tomorrow': 'Tomorrow',
    'minutes': 'min',
    'open': 'Open',
    'select': 'Select',

    // Titlebar / window
    'titlebar.minimize': 'Minimize',
    'titlebar.maximize': 'Maximize',
    'titlebar.restore': 'Restore',
    'titlebar.close': 'Close',
    'titlebar.command': 'Search and commands',
    'titlebar.connected': 'Service',
    'titlebar.connecting': 'Connecting…',

    // Service / sidebar status
    'service.online': 'Service online',
    'service.offline': 'Service offline',
    'service.connecting': 'Connecting…',
    'service.starting': 'Service is starting…',
    'service.workerIdle': 'Worker idle',
    'service.paused': 'Schedule paused',
    'service.copyPrompt': 'Copy prompt',
    'service.copy': 'Copy',

    // Titlebar status pill (live service / generation state)
    'status.generatingStep': 'Generating {step}/{total}',
    'status.generating': 'Generating…',
    'status.loadingModel': 'Loading model…',
    'status.startingWorker': 'Starting worker…',
    'status.restartingWorker': 'Restarting worker…',
    'status.queuedCount': '{count} queued',
    'status.modelLoaded': 'Model loaded',
    'status.noModelLoaded': 'No model loaded',
    'status.workerReady': 'Worker ready',
    'status.serviceReady': 'Ready',
    'status.workerError': 'Worker error',
    'status.etaLeft': '~{time} left',
    'status.plusQueued': '+{count} queued',
    'status.tipIdle': 'Service online · idle, queue empty',
    'status.tipNext': 'Next: {prompt}',
    'status.tipPrompt': 'Prompt: {prompt}',
    'status.tipStage': 'Stage: {stage}',
    'status.tipStep': 'Sampling: step {step} of {total} ({percent}%)',
    'status.tipSize': 'Size: {width}×{height}',
    'status.tipElapsed': 'Elapsed: {time}',
    'status.tipEta': 'ETA: {time}',
    'status.tipQueue': 'Queue: {count}',
    'status.tipDevice': 'Device: {device}',
    'status.tipModel': 'Model: {model}',
    'status.tipModelInMemory': 'Model in memory: {model}',
    'status.tipWorkerPid': 'Worker: pid {pid}',
    'status.tipWorkerStage': 'Worker stage: {stage}',
    'status.tipWorkerStopped': 'Worker process is not running (starts on demand).',
    'status.tipPaused': 'Scheduled runs are paused until resumed.',
    'status.tipWorkerError': 'Last worker error: {error}',
    'status.tipNoModel': 'No model is loaded in memory.',
    'status.tipOpenActivity': 'Click to open Activity',

    // Sidebar footer
    'side.nowGenerating': 'Generating',
    'side.queued': '{count} in queue',
    'side.serviceOnline': 'Service online',
    'side.serviceOffline': 'Service offline',
    'side.version': 'Version {version}',
    'side.collapse': 'Collapse sidebar',

    // Errors
    'errors.unavailable': 'The Wallpaper AI service is unavailable',
    'errors.starting': 'The service is still starting, please wait a moment',
    'errors.timeout': 'The service did not respond in time',
    'errors.bridge': 'The application bridge is unavailable',
    'errors.unknown': 'Unknown error',
    'errors.invalid': 'Invalid request: {message}',
    'errors.protocol': 'Communication error: {message}',
    'errors.missing': 'The file no longer exists',

    // Toasts
    'toast.connected': 'Connection restored',
    'toast.connectionLost': 'Connection to the service was lost',
    'toast.connectionLostBody': 'Trying to reconnect…',
    'toast.serviceStarting': 'Starting the background service…',
    'toast.unavailable': 'Service unavailable',
    'toast.clipboardCopied': 'Copied to clipboard',
    'toast.clipboardFailed': 'Could not access the clipboard: {error}',
    'toast.folderFailed': 'Could not open the folder: {error}',
    'toast.imageSaved': 'Image saved',
    'toast.imageSavedPath': 'Saved to {path}',
    'toast.imageSaveFailed': 'Could not save the image: {error}',
    'toast.imageCopied': 'Image copied to the clipboard',
    'toast.imageCopyFailed': 'Could not copy the image: {error}',
    'toast.imageReadFailed': 'Could not read the image: {error}',
    'toast.serviceStartFailed': 'Could not start the service: {error}',
    'toast.cancelled': 'Cancellation requested',
    'toast.applyRequested': 'Wallpaper applied — the desktop agent will update it in a moment',
    'toast.settingsSaved': 'Settings saved',
    'toast.dismiss': 'Dismiss',

    // Offline
    'offline.title': 'The background service is not responding',
    'offline.text': 'Wallpaper AI generates images through the WallpaperAIService Windows service. Start it or reinstall the app.',
    'offline.start': 'Start service',
    'offline.retry': 'Check again',
    'offline.starting': 'Starting…',
    'offline.metaInstalled': 'Service is installed but not running.',
    'offline.metaMissing': 'Service is not installed on this PC.',
    'offline.barTitle': 'No connection to the service.',
    'offline.barText': 'Showing the last known data.',
    'offline.barRetry': 'Reconnect',
    'offline.barStart': 'Start service',
    'offline.hint': 'Check WallpaperAIService in Windows Services (services.msc).',
    'offline.loadingTitle': 'Service is starting…',
    'offline.loadingText': 'Preparing models and data. The first launch may take a few seconds — the window will open automatically.',
    'offline.loadingMeta': 'Please wait, no action is needed.',
    'offline.lockedHint': 'The service is not running — settings and actions are locked until the connection is restored.',
    'offline.lockedStarting': 'The service is loading — settings and actions will unlock once it is ready.',

    // Command palette
    'cmd.placeholder': 'Jump to a page or run a command…',
    'cmd.noResults': 'Nothing found',
    'cmd.nav': 'Pages',
    'cmd.actions': 'Actions',
    'cmd.newSchedule': 'Create a new schedule',
    'cmd.openImages': 'Open the images folder',
    'cmd.toggleSidebar': 'Toggle sidebar',
    'cmd.refresh': 'Refresh data',
    'cmd.goStudio': 'Generate an image',
    'cmd.goSettings': 'Open settings',
    'cmd.goHistory': 'Browse history',
    'cmd.goActivity': 'Service status and logs',
    'cmd.pressEsc': 'Esc to close',

    // Jobs + statuses
    'status.queued': 'Queued',
    'status.running': 'Running',
    'status.completed': 'Completed',
    'status.failed': 'Failed',
    'status.cancelled': 'Cancelled',
    'status.interrupted': 'Interrupted',
    'status.ready': 'Ready',
    'status.unsupported': 'Unsupported',
    'status.missing': 'Missing',
    'status.unverified': 'Unverified',
    'status.loading': 'Loading model',
    'status.starting': 'Starting worker',
    'status.sampling': 'Sampling',
    'status.online': 'Online',
    'status.offline': 'Offline',
    'status.idle': 'Idle',
    'status.paused': 'Paused',
    'status.active': 'Active',
    'status.unavailable': 'Unavailable',
    'status.auto': 'Auto',
    'status.locked': 'Locked',
    'status.unknown': 'Unknown',

    // Modes
    'mode.once': 'Once',
    'mode.daily': 'Daily',
    'mode.weekly': 'Weekly',
    'mode.seasonal': 'Seasonal',
    'mode.random': 'Random',
    'mode.interval': 'Interval',

    // Days
    'day.mon': 'Mon', 'day.tue': 'Tue', 'day.wed': 'Wed', 'day.thu': 'Thu', 'day.fri': 'Fri', 'day.sat': 'Sat', 'day.sun': 'Sun',
    'day.monFull': 'Monday', 'day.tueFull': 'Tuesday', 'day.wedFull': 'Wednesday', 'day.thuFull': 'Thursday', 'day.friFull': 'Friday', 'day.satFull': 'Saturday', 'day.sunFull': 'Sunday',

    // Seasons + categories
    'season.auto': 'Auto',
    'season.spring': 'Spring',
    'season.summer': 'Summer',
    'season.autumn': 'Autumn',
    'season.winter': 'Winter',
    'category.Nature': 'Nature',
    'category.Mountains': 'Mountains',
    'category.Cities': 'Cities',
    'category.Cars': 'Cars',
    'category.Cyberpunk': 'Cyberpunk',
    'category.Space': 'Space',
    'category.Minimalism': 'Minimalism',
    'category.Anime': 'Anime',
    'category.Abstract': 'Abstract',
  },
  ru: {
    'nav.groupCreate': 'Творчество',
    'nav.groupSystem': 'Система',
    'nav.studio': 'Студия',
    'nav.history': 'История',
    'nav.schedules': 'Расписания',
    'nav.activity': 'Активность',
    'nav.settings': 'Настройки',
    'nav.weather': 'Погода',
    'nav.setup': 'Первый запуск',
    'nav.expandSidebar': 'Развернуть панель',
    'nav.collapseSidebar': 'Свернуть панель',

    'action.save': 'Сохранить',
    'action.saving': 'Сохранение…',
    'action.cancel': 'Отмена',
    'action.delete': 'Удалить',
    'action.remove': 'Убрать',
    'action.close': 'Закрыть',
    'action.confirm': 'Подтвердить',
    'action.retry': 'Повторить',
    'action.refresh': 'Обновить',
    'action.copy': 'Копировать',
    'action.copied': 'Скопировано',
    'action.edit': 'Изменить',
    'action.run': 'Запустить',
    'action.apply': 'Применить',
    'action.openFolder': 'Открыть папку',
    'action.openFile': 'Показать в папке',
    'action.saveImage': 'Сохранить изображение',
    'action.details': 'Подробнее',
    'action.more': 'Ещё',
    'action.back': 'Назад',
    'action.next': 'Далее',
    'action.done': 'Готово',
    'action.import': 'Импортировать',
    'action.add': 'Добавить',
    'action.create': 'Создать',
    'action.search': 'Поиск',
    'action.show': 'Показать',
    'action.hide': 'Скрыть',
    'action.clear': 'Очистить',
    'action.applyChanges': 'Применить',
    'action.reset': 'Сбросить',
    'action.skip': 'Пропустить',
    'action.learnMore': 'Подробнее',
    'action.tryAgain': 'Попробовать снова',

    'loading': 'Загрузка…',
    'processing': 'Обработка…',
    'empty': 'Здесь пока пусто',
    'none': 'Нет',
    'auto': 'Авто',
    'off': 'Выкл',
    'on': 'Вкл',
    'all': 'Все',
    'unknown': 'Неизвестно',
    'search': 'Поиск',
    'optional': 'необязательно',
    'more': 'ещё',
    'less': 'Свернуть',
    'yes': 'Да',
    'no': 'Нет',
    'today': 'Сегодня',
    'tomorrow': 'Завтра',
    'minutes': 'мин',
    'open': 'Открыть',
    'select': 'Выбрать',

    'titlebar.minimize': 'Свернуть',
    'titlebar.maximize': 'Развернуть',
    'titlebar.restore': 'Восстановить',
    'titlebar.close': 'Закрыть',
    'titlebar.command': 'Поиск и команды',
    'titlebar.connected': 'Служба',
    'titlebar.connecting': 'Подключение…',

    'service.online': 'Служба работает',
    'service.offline': 'Служба недоступна',
    'service.connecting': 'Подключение…',
    'service.starting': 'Служба загружается…',
    'service.workerIdle': 'Воркер свободен',
    'service.paused': 'Расписание на паузе',
    'service.copyPrompt': 'Копировать промпт',
    'service.copy': 'Копировать',

    'status.generatingStep': 'Генерация {step}/{total}',
    'status.generating': 'Генерация…',
    'status.loadingModel': 'Загрузка модели…',
    'status.startingWorker': 'Запуск воркера…',
    'status.restartingWorker': 'Перезапуск воркера…',
    'status.queuedCount': 'В очереди: {count}',
    'status.modelLoaded': 'Модель загружена',
    'status.noModelLoaded': 'Модель не загружена',
    'status.workerReady': 'Воркер готов',
    'status.serviceReady': 'Готово',
    'status.workerError': 'Ошибка воркера',
    'status.etaLeft': 'осталось ~{time}',
    'status.plusQueued': '+{count} в очереди',
    'status.tipIdle': 'Служба работает · простаивает, очередь пуста',
    'status.tipNext': 'Следующий: {prompt}',
    'status.tipPrompt': 'Промпт: {prompt}',
    'status.tipStage': 'Этап: {stage}',
    'status.tipStep': 'Сэмплирование: шаг {step} из {total} ({percent}%)',
    'status.tipSize': 'Размер: {width}×{height}',
    'status.tipElapsed': 'Прошло: {time}',
    'status.tipEta': 'Осталось: {time}',
    'status.tipQueue': 'В очереди: {count}',
    'status.tipDevice': 'Устройство: {device}',
    'status.tipModel': 'Модель: {model}',
    'status.tipModelInMemory': 'Модель в памяти: {model}',
    'status.tipWorkerPid': 'Воркер: PID {pid}',
    'status.tipWorkerStage': 'Этап воркера: {stage}',
    'status.tipWorkerStopped': 'Процесс воркера не запущен (запускается по требованию).',
    'status.tipPaused': 'Запланированные запуски приостановлены до снятия паузы.',
    'status.tipWorkerError': 'Последняя ошибка воркера: {error}',
    'status.tipNoModel': 'В памяти нет загруженной модели.',
    'status.tipOpenActivity': 'Нажмите, чтобы открыть «Активность»',

    'side.nowGenerating': 'Генерация',
    'side.queued': 'В очереди: {count}',
    'side.serviceOnline': 'Служба работает',
    'side.serviceOffline': 'Служба недоступна',
    'side.version': 'Версия {version}',
    'side.collapse': 'Свернуть панель',

    'errors.unavailable': 'Служба Wallpaper AI недоступна',
    'errors.starting': 'Служба ещё загружается, подождите немного',
    'errors.timeout': 'Служба не ответила вовремя',
    'errors.bridge': 'Мост приложения недоступен',
    'errors.unknown': 'Неизвестная ошибка',
    'errors.invalid': 'Некорректный запрос: {message}',
    'errors.protocol': 'Ошибка обмена: {message}',
    'errors.missing': 'Файл больше не существует',

    'toast.connected': 'Связь восстановлена',
    'toast.connectionLost': 'Связь со службой потеряна',
    'toast.connectionLostBody': 'Пробуем переподключиться…',
    'toast.serviceStarting': 'Запускаем фоновую службу…',
    'toast.unavailable': 'Служба недоступна',
    'toast.clipboardCopied': 'Скопировано в буфер обмена',
    'toast.clipboardFailed': 'Не удалось обратиться к буферу обмена: {error}',
    'toast.folderFailed': 'Не удалось открыть папку: {error}',
    'toast.imageSaved': 'Изображение сохранено',
    'toast.imageSavedPath': 'Сохранено в {path}',
    'toast.imageSaveFailed': 'Не удалось сохранить изображение: {error}',
    'toast.imageCopied': 'Изображение скопировано в буфер обмена',
    'toast.imageCopyFailed': 'Не удалось скопировать изображение: {error}',
    'toast.imageReadFailed': 'Не удалось прочитать изображение: {error}',
    'toast.serviceStartFailed': 'Не удалось запустить службу: {error}',
    'toast.cancelled': 'Отмена запрошена',
    'toast.applyRequested': 'Обои применены — агент обновит рабочий стол через пару секунд',
    'toast.settingsSaved': 'Настройки сохранены',
    'toast.dismiss': 'Закрыть',

    'offline.title': 'Фоновая служба не отвечает',
    'offline.text': 'Wallpaper AI создаёт изображения через службу Windows WallpaperAIService. Запустите её или переустановите приложение.',
    'offline.start': 'Запустить службу',
    'offline.retry': 'Проверить снова',
    'offline.starting': 'Запускаем…',
    'offline.metaInstalled': 'Служба установлена, но не запущена.',
    'offline.metaMissing': 'Служба не установлена на этом компьютере.',
    'offline.barTitle': 'Нет связи со службой.',
    'offline.barText': 'Показаны последние полученные данные.',
    'offline.barRetry': 'Переподключиться',
    'offline.barStart': 'Запустить службу',
    'offline.hint': 'Проверьте службу WallpaperAIService в окне «Службы» (services.msc).',
    'offline.loadingTitle': 'Служба загружается…',
    'offline.loadingText': 'Готовим модели и данные. Первый запуск может занять несколько секунд — окно откроется автоматически.',
    'offline.loadingMeta': 'Пожалуйста, подождите, никаких действий не требуется.',
    'offline.lockedHint': 'Служба не запущена — настройки и действия заблокированы до восстановления связи.',
    'offline.lockedStarting': 'Служба загружается — настройки и действия станут доступны после подключения.',

    'cmd.placeholder': 'Перейти к разделу или выполнить действие…',
    'cmd.noResults': 'Ничего не найдено',
    'cmd.nav': 'Разделы',
    'cmd.actions': 'Действия',
    'cmd.newSchedule': 'Создать расписание',
    'cmd.openImages': 'Открыть папку с изображениями',
    'cmd.toggleSidebar': 'Свернуть или развернуть панель',
    'cmd.refresh': 'Обновить данные',
    'cmd.goStudio': 'Сгенерировать изображение',
    'cmd.goSettings': 'Открыть настройки',
    'cmd.goHistory': 'Открыть историю',
    'cmd.goActivity': 'Статус службы и журналы',
    'cmd.pressEsc': 'Esc — закрыть',

    'status.queued': 'В очереди',
    'status.running': 'Выполняется',
    'status.completed': 'Готово',
    'status.failed': 'Ошибка',
    'status.cancelled': 'Отменено',
    'status.interrupted': 'Прервано',
    'status.ready': 'Готова',
    'status.unsupported': 'Не поддерживается',
    'status.missing': 'Файл не найден',
    'status.unverified': 'Не проверена',
    'status.loading': 'Загрузка модели',
    'status.starting': 'Запуск воркера',
    'status.sampling': 'Сэмплирование',
    'status.online': 'В сети',
    'status.offline': 'Не в сети',
    'status.idle': 'Свободна',
    'status.paused': 'На паузе',
    'status.active': 'Активно',
    'status.unavailable': 'Недоступна',
    'status.auto': 'Авто',
    'status.locked': 'Заблокирован',
    'status.unknown': 'Неизвестно',

    'mode.once': 'Один раз',
    'mode.daily': 'Ежедневно',
    'mode.weekly': 'По дням недели',
    'mode.seasonal': 'Сезонно',
    'mode.random': 'Случайно',
    'mode.interval': 'Интервал',

    'day.mon': 'Пн', 'day.tue': 'Вт', 'day.wed': 'Ср', 'day.thu': 'Чт', 'day.fri': 'Пт', 'day.sat': 'Сб', 'day.sun': 'Вс',
    'day.monFull': 'Понедельник', 'day.tueFull': 'Вторник', 'day.wedFull': 'Среда', 'day.thuFull': 'Четверг', 'day.friFull': 'Пятница', 'day.satFull': 'Суббота', 'day.sunFull': 'Воскресенье',

    'season.auto': 'Авто',
    'season.spring': 'Весна',
    'season.summer': 'Лето',
    'season.autumn': 'Осень',
    'season.winter': 'Зима',
    'category.Nature': 'Природа',
    'category.Mountains': 'Горы',
    'category.Cities': 'Города',
    'category.Cars': 'Автомобили',
    'category.Cyberpunk': 'Киберпанк',
    'category.Space': 'Космос',
    'category.Minimalism': 'Минимализм',
    'category.Anime': 'Аниме',
    'category.Abstract': 'Абстракция',
  },
});
