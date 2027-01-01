// Studio — the generation workspace: hero preview, prompt composer, parameters.

import { icon } from '../icons.js';
import { register, t, tc, getLang } from '../i18n.js';
import { getState, subscribe, on, prefs, savePrefs, persistSession, readSession } from '../store.js';
import * as actions from '../actions.js';
import * as api from '../api.js';
import * as ui from '../ui.js';
import { createSelect, setSwitch, toggleSwitch, setRangeFill } from '../components.js';
import {
  esc, imageUrl, roundTo8, basename, dirname, fmtBytes, fmtDuration, fmtDateTime,
  fmtNumber, fmtWeight, parseNum, parseIntStrict,
} from '../format.js';
import { navigate } from '../router.js';

/* ==========================================================================
   Localization
   ========================================================================== */

register('studio', {
  en: {
    eyebrow: 'Workspace',
    title: 'Studio',
    sub: 'Describe an idea and the model will paint a wallpaper for your desktop.',
    openImages: 'Images folder',
    parameters: 'Parameters',
    'toggleParams': 'Show or hide parameters',

    'model.label': 'Model',
    'model.default': 'Default model',
    'model.defaultHint': 'Uses the model chosen in Settings',
    'model.search': 'Search models…',
    'model.empty': 'No ready models yet',
    'model.emptyHint': 'Import a model file in Settings → Models to start generating.',
    'model.openSettings': 'Open Models',

    generate: 'Generate',
    generating: 'Sending…',
    kbdTip: 'Ctrl + Enter',
    cancel: 'Cancel',

    'stage.aria': 'Wallpaper preview',
    'stage.emptyTitle': 'Your canvas is empty',
    'stage.emptyText': 'Write a prompt below and press Generate. The result will appear here.',
    'stage.missing': 'Image file not found',
    'stage.missingHint': 'It may have been moved or deleted from the images folder.',
    'stage.rendering': 'Rendering',
    'stage.starting': 'Starting the worker…',
    'stage.loading': 'Loading the model…',
    'stage.sampling': 'Sampling step {step} of {total}',
    'stage.samplingPlain': 'Generating',
    'stage.executing': 'Running the model…',
    'stage.preparing': 'Preparing the model…',
    'stage.compiling': 'Compiling the engine…',
    'stage.tiling': 'Tiling the image…',
    'stage.vaeEncode': 'Encoding with VAE…',
    'stage.vaeDecode': 'Decoding the image…',
    'stage.audioDecode': 'Decoding audio…',
    'stage.videoUpscale': 'Upscaling video…',
    'stage.saving': 'Saving the image…',
    'stage.paused': 'Paused',
    'stage.pausedAt': 'Paused at: {stage}',
    'stage.waitingFor': 'Waiting for: {reasons}',
    'stage.continueAnyway': 'Continue anyway',
    'stage.continueHint': 'Bypasses background waiting conditions; memory safety checks still apply.',
    'wait.userActive': 'you are actively using the PC',
    'wait.schedulerPaused': 'scheduler is paused',
    'wait.battery': 'running on battery power',
    'wait.externalCpu': 'other apps are using the CPU',
    'wait.externalGpu': 'other apps are using the GPU',
    'wait.lowRam': 'low free memory',
    'wait.other': 'background conditions are not met',
    'wait.schedLocked': 'desktop is not locked',
    'wait.schedIdle': 'PC is not idle',
    'wait.schedCpu': 'CPU load is too high',
    'wait.schedGpu': 'GPU load is too high',
    'wait.schedGpuUnavailable': 'GPU load is unavailable',
    'wait.schedRam': 'low free memory',
    'wait.schedBusy': 'worker is busy',
    'wait.schedMemory': 'not enough free memory',
    'wait.schedPaused': 'scheduler is paused',
    'wait.schedNoUser': 'no signed-in user',
    'wait.schedOther': 'schedule conditions are not met',
    'stage.elapsed': 'Elapsed {time}',
    'stage.eta': 'left {time}',
    'stage.stepPill': 'Step {step} / {total}',
    'stage.activeBadge': 'Generating',
    'stage.queuedBadge': '{count} queued',
    'stage.cancelHint': 'Stops the current render; the result will not be saved.',

    'tool.fullscreen': 'Fullscreen',
    'tool.details': 'Details',
    'tool.folder': 'Show in folder',

    'caption.latest': 'Latest generation',
    'caption.selected': 'From history',
    'meta.model': 'Model',
    'meta.size': 'Size',
    'meta.steps': 'Steps',
    'meta.cfg': 'CFG',
    'meta.sampler': 'Sampler',
    'meta.seed': 'Seed',
    'meta.backend': 'Backend',
    'meta.created': 'Created',
    'meta.duration': 'Took',
    'meta.device': 'Device',

    'action.apply': 'Set as wallpaper',
    'action.applyLock': 'Set lock screen',
    'action.applyLockTitle': 'Set this image as the lock screen',
    'action.save': 'Save a copy',
    'action.copyImage': 'Copy image',
    'action.copyPrompt': 'Copy prompt',
    'action.details': 'Details',
    'action.folder': 'Show in folder',
    'action.regenerate': 'Generate again',

    'toast.queued': 'Generation queued',
    'toast.done': 'Wallpaper generated',
    'toast.doneBackend': 'Wallpaper generated ({backend})',
    'toast.failed': 'Generation failed',
    'toast.cancelled': 'Generation cancelled',
    'toast.interrupted': 'Generation interrupted',
    'toast.draft': 'Scenario parameters loaded into Studio',
    'toast.draftModel': 'Scenario parameters loaded — the model is unavailable, using the default one',
    'toast.loraLimit': 'At most {count} LoRAs can be enabled',
    'toast.nothingToCopy': 'Nothing to copy',
    'toast.reset': 'Settings defaults restored',
    'toast.continueRequested': 'Continuing the paused generation',
    'composer.label': 'Prompt',
    'composer.placeholder': 'Describe the wallpaper you want to create…',
    'composer.promptAria': 'Wallpaper description',
    'composer.negative': 'Negative prompt',
    'composer.negativePlaceholder': 'What to avoid: blurry, text, watermark…',
    'composer.negativeAria': 'Negative prompt',
    'composer.clear': 'Clear',
    'composer.hint': 'Ctrl + Enter generates · Enter adds a new line',
    'composer.chars': '{count} / 8000',

    'inspector.title': 'Parameters',
    'inspector.reset': 'Reset',
    'inspector.resetTitle': 'Reset to the values from Settings',
    'section.size': 'Size',
    'section.generation': 'Generation',
    'section.sampler': 'Sampler',
    'section.engine': 'Engine',
    'section.lora': 'LoRA',
    'section.vae': 'VAE',
    'section.extra': 'Desktop & extra',
    'size.desktop': 'Desktop',
    'size.desktopTip': 'Your primary display: {w} × {h}',
    'size.desktopMissing': 'No display information yet',
    'size.width': 'Width',
    'size.height': 'Height',
    'size.swap': 'Swap width and height',
    'size.hint': '64–8192 px, multiples of 8',
    'size.area': '{w} × {h} · {mp} MP',
    'gen.steps': 'Steps',
    'gen.stepsHint': 'More steps add detail and time; 20–30 suits most models.',
    'gen.cfg': 'CFG scale',
    'gen.cfgHint': 'How closely the image follows the prompt. 4–8 is a safe range.',
    'gen.seed': 'Seed',
    'gen.stepsShort': 'steps',
    'gen.seedPlaceholder': 'Random',
    'gen.seedHint': 'Leave this field empty to pick a new random seed on every run. Any other number repeats the result.',
    'gen.random': 'Random seed',
    'sampler.sampler': 'Sampler',
    'sampler.scheduler': 'Scheduler',
    'sampler.hint': 'Auto follows the model and engine defaults.',
    'engine.backend': 'Compute backend',
    'engine.hint': 'Auto lets the service pick the fastest available backend.',
    'engine.devices': 'Detected devices',
    'engine.noDevices': 'No devices reported yet',
    'engine.deviceLine': '{name} · {free} free of {total}',
    'engine.deviceUnavailable': 'Unavailable: {reason}',
    'engine.deviceDefault': '{name} · {backend}',
    'lora.empty': 'No LoRA adapters in the library',
    'lora.emptyCta': 'Add in Settings',
    'lora.boundUnavailable': 'The LoRAs bound to this model are not available in the library',
    'lora.boundUnavailableHint': 'Check the LoRA library in Settings or bind available adapters again.',
    'lora.noneBound': 'No LoRAs are bound to this model',
    'lora.noneBoundHint': 'Bind adapters to this model in Settings — they will appear here.',
    'lora.openSettings': 'Manage LoRA',
    'lora.summaryNone': 'None bound',
    'lora.selected': '{count} of {max} selected',
    'lora.weight': 'Weight',
    'lora.weightAria': 'Weight for {name}',
    'lora.limit': 'Max {count}',
    'lora.unverified': 'Unverified',
    'lora.inherited': 'From model',
    'lora.inheritedTip': 'This LoRA is bound to the selected model in Settings',
    'vae.effective': 'Effective VAE',
    'vae.sourceBuiltin': 'Built-in',
    'vae.sourceSettings': 'From Settings',
    'vae.sourceCustom': 'Override',
    'vae.builtinName': 'Model VAE',
    'vae.summaryBuiltin': 'Built-in',
    'vae.summarySettings': 'Settings · {name}',
    'vae.summaryCustom': 'Custom · {name}',
    'vae.path': 'VAE file',
    'vae.pathPh': 'Empty — Settings default or model built-in',
    'vae.pathHint': 'A file here overrides the VAE for this generation only. Leave empty to use the VAE from Settings → Advanced, or the model’s built-in VAE when Settings has none.',
    'vae.browse': 'Choose a VAE file',
    'vae.clear': 'Clear VAE file',
    'vae.pickTitle': 'Choose a VAE file',
    'vae.pickFailed': 'Could not open the VAE file picker',
    'vae.builtinToggle': 'Use the model’s built-in VAE',
    'vae.builtinHint': 'Ignores the VAE file from Settings for this generation.',
    'vae.decode': 'VAE decode',
    'vae.decodeTiled': 'Tiled',
    'vae.decodeFull': 'Full',
    'vae.decodeHint': 'Auto tiles large images and quiet jobs to save memory. Tiled always decodes in tiles; Full decodes the whole frame at once (quiet mode still tiles).',
    'extra.quiet': 'Quiet mode',
    'extra.quietHint': 'Lets the model use only part of your hardware while you work at the PC.',
    'extra.fit': 'Fit to desktop',
    'extra.fitHint': 'Crops and resizes the result to your screen when it becomes wallpaper.',
    'extra.upscale': 'Allow upscaling',
    'extra.upscaleHint': 'Scales small images up to the desktop size with Lanczos.',
    'extra.upscaleNeedsFit': 'Works only together with “Fit to desktop”.',

    'validation.title': 'Check the parameters',
    'validation.promptEmpty': 'Describe what you want to generate.',
    'validation.promptLong': 'The prompt is longer than 8000 characters.',
    'validation.negativeLong': 'The negative prompt is longer than 8000 characters.',
    'validation.width': 'Width must be a whole number from 64 to 8192.',
    'validation.height': 'Height must be a whole number from 64 to 8192.',
    'validation.multiple': 'Width and height must be multiples of 8.',
    'validation.area': 'The image is too large: {w} × {h} exceeds the 4096 × 4096 pixel limit.',
    'validation.steps': 'Steps must be a whole number from 1 to 150.',
    'validation.cfg': 'CFG scale must be a number from 0 to 30.',
    'validation.seed': 'Seed must be −1 or a non-negative whole number.',
    'validation.sampler': 'Pick a sampler from the list.',
    'validation.scheduler': 'Pick a scheduler from the list.',
    'validation.backend': 'Pick a backend from the list.',
    'validation.loraWeight': 'LoRA weight must be a number from −4 to 4.',
    'validation.loraLimit': 'At most 16 LoRAs can be used at once.',
    'validation.vaePath': 'The VAE path must not contain NUL characters or exceed 4096 characters.',
    'validation.vaeDecode': 'Pick a VAE decode mode from the list.',
    'validation.noModel': 'No ready models. Import a model in Settings first.',

    'details.title': 'Generation details',
    'details.prompt': 'Prompt',
    'details.negative': 'Negative prompt',
    'details.noPrompt': 'No prompt recorded.',
    'details.file': 'File',
    'details.copyPath': 'Copy path',
    'details.pathCopied': 'Path copied',
    'details.noRecord': 'This image is not in the generation history, so only the file is known.',

    'fs.hideUi': 'Hide',
    'fs.close': 'Close',
    'fs.hint': 'Esc closes · scroll to zoom the browser view',
    'fs.apply': 'Set as wallpaper',
    'fs.applyLock': 'Set lock screen',
    'fs.save': 'Save a copy',
  },
  ru: {
    eyebrow: 'Работа',
    title: 'Студия',
    sub: 'Опишите идею — модель нарисует обои для рабочего стола.',
    openImages: 'Папка с изображениями',
    parameters: 'Параметры',
    'toggleParams': 'Показать или скрыть параметры',

    'model.label': 'Модель',
    'model.default': 'Модель по умолчанию',
    'model.defaultHint': 'Использует модель, выбранную в настройках',
    'model.search': 'Поиск моделей…',
    'model.empty': 'Пока нет готовых моделей',
    'model.emptyHint': 'Импортируйте файл модели в «Настройки → Модели», чтобы начать генерацию.',
    'model.openSettings': 'Открыть модели',

    generate: 'Сгенерировать',
    generating: 'Отправка…',
    kbdTip: 'Ctrl + Enter',
    cancel: 'Отменить',

    'stage.aria': 'Предпросмотр обоев',
    'stage.emptyTitle': 'Холст пока пуст',
    'stage.emptyText': 'Введите prompt ниже и нажмите «Сгенерировать». Результат появится здесь.',
    'stage.missing': 'Файл изображения не найден',
    'stage.missingHint': 'Возможно, его переместили или удалили из папки с изображениями.',
    'stage.rendering': 'Rendering',
    'stage.starting': 'Запуск worker…',
    'stage.loading': 'Загрузка модели…',
    'stage.sampling': 'Шаг {step} из {total}',
    'stage.samplingPlain': 'Генерация',
    'stage.executing': 'Выполнение модели…',
    'stage.preparing': 'Подготовка модели…',
    'stage.compiling': 'Компиляция движка…',
    'stage.tiling': 'Разбиение изображения на фрагменты…',
    'stage.vaeEncode': 'Кодирование VAE…',
    'stage.vaeDecode': 'Декодирование изображения…',
    'stage.audioDecode': 'Декодирование аудио…',
    'stage.videoUpscale': 'Увеличение видео…',
    'stage.saving': 'Сохранение изображения…',
    'stage.paused': 'Пауза',
    'stage.pausedAt': 'Пауза на этапе: {stage}',
    'stage.waitingFor': 'Ожидание: {reasons}',
    'stage.continueAnyway': 'Продолжить',
    'stage.continueHint': 'Снимает фоновые ограничения; проверка безопасности памяти остаётся.',
    'wait.userActive': 'вы активно работаете за компьютером',
    'wait.schedulerPaused': 'планировщик на паузе',
    'wait.battery': 'питание от батареи',
    'wait.externalCpu': 'другие приложения нагружают CPU',
    'wait.externalGpu': 'другие приложения нагружают GPU',
    'wait.lowRam': 'мало свободной памяти',
    'wait.other': 'фоновые условия не выполнены',
    'wait.schedLocked': 'рабочий стол не заблокирован',
    'wait.schedIdle': 'компьютер не простаивает',
    'wait.schedCpu': 'слишком высокая загрузка CPU',
    'wait.schedGpu': 'слишком высокая загрузка GPU',
    'wait.schedGpuUnavailable': 'загрузка GPU недоступна',
    'wait.schedRam': 'мало свободной памяти',
    'wait.schedBusy': 'worker занят',
    'wait.schedMemory': 'недостаточно свободной памяти',
    'wait.schedPaused': 'планировщик на паузе',
    'wait.schedNoUser': 'нет активного пользователя',
    'wait.schedOther': 'условия расписания не выполнены',
    'stage.elapsed': 'Прошло {time}',
    'stage.eta': 'осталось {time}',
    'stage.stepPill': 'Шаг {step} / {total}',
    'stage.activeBadge': 'Генерация',
    'stage.queuedBadge': 'В очереди: {count}',
    'stage.cancelHint': 'Останавливает текущую генерацию; результат не сохранится.',

    'tool.fullscreen': 'На весь экран',
    'tool.details': 'Подробности',
    'tool.folder': 'Показать в папке',

    'caption.latest': 'Последняя генерация',
    'caption.selected': 'Из истории',
    'meta.model': 'Модель',
    'meta.size': 'Размер',
    'meta.steps': 'Steps',
    'meta.cfg': 'CFG',
    'meta.sampler': 'Sampler',
    'meta.seed': 'Seed',
    'meta.backend': 'Backend',
    'meta.created': 'Создано',
    'meta.duration': 'Время',
    'meta.device': 'Устройство',

    'action.apply': 'Установить как обои',
    'action.applyLock': 'На экран блокировки',
    'action.applyLockTitle': 'Установить это изображение на экран блокировки',
    'action.save': 'Сохранить копию',
    'action.copyImage': 'Копировать изображение',
    'action.copyPrompt': 'Копировать prompt',
    'action.details': 'Подробности',
    'action.folder': 'Показать в папке',
    'action.regenerate': 'Сгенерировать ещё раз',

    'toast.queued': 'Генерация поставлена в очередь',
    'toast.done': 'Обои готовы',
    'toast.doneBackend': 'Обои готовы ({backend})',
    'toast.failed': 'Ошибка генерации',
    'toast.cancelled': 'Генерация отменена',
    'toast.interrupted': 'Генерация прервана',
    'toast.draft': 'Параметры сценария загружены в Студию',
    'toast.draftModel': 'Параметры сценария загружены — модель недоступна, выбрана модель по умолчанию',
    'toast.loraLimit': 'Можно включить не более {count} LoRA',
    'toast.nothingToCopy': 'Нечего копировать',
    'toast.reset': 'Восстановлены значения из настроек',
    'toast.continueRequested': 'Продолжаем приостановленную генерацию',
    'composer.label': 'Prompt',
    'composer.placeholder': 'Опишите обои, которые хотите создать…',
    'composer.promptAria': 'Prompt для обоев',
    'composer.negative': 'Negative prompt',
    'composer.negativePlaceholder': 'Чего избегать: размытость, текст, водяные знаки…',
    'composer.negativeAria': 'Negative prompt',
    'composer.clear': 'Очистить',
    'composer.hint': 'Ctrl + Enter — сгенерировать · Enter — новая строка',
    'composer.chars': '{count} / 8000',

    'inspector.title': 'Параметры',
    'inspector.reset': 'Сбросить',
    'inspector.resetTitle': 'Сбросить к значениям из настроек',
    'section.size': 'Размер',
    'section.generation': 'Генерация',
    'section.sampler': 'Sampler',
    'section.engine': 'Backend',
    'section.lora': 'LoRA',
    'section.vae': 'VAE',
    'section.extra': 'Рабочий стол и прочее',
    'size.desktop': 'Рабочий стол',
    'size.desktopTip': 'Основной дисплей: {w} × {h}',
    'size.desktopMissing': 'Данных о дисплеях пока нет',
    'size.width': 'Ширина',
    'size.height': 'Высота',
    'size.swap': 'Поменять ширину и высоту местами',
    'size.hint': '64–8192 px, кратно 8',
    'size.area': '{w} × {h} · {mp} Мп',
    'gen.steps': 'Steps',
    'gen.stepsHint': 'Чем больше steps, тем выше детализация и время генерации; большинству моделей хватает 20–30.',
    'gen.cfg': 'CFG scale',
    'gen.cfgHint': 'Насколько строго изображение следует prompt. Оптимальный диапазон — 4–8.',
    'gen.seed': 'Seed',
    'gen.stepsShort': 'steps',
    'gen.seedPlaceholder': 'Случайный',
    'gen.seedHint': 'Оставьте поле пустым — при каждом запуске будет выбираться новый случайный seed. Любое другое число повторяет результат.',
    'gen.random': 'Случайный seed',
    'sampler.sampler': 'Sampler',
    'sampler.scheduler': 'Scheduler',
    'sampler.hint': '«Авто» использует значения модели и engine по умолчанию.',
    'engine.backend': 'Backend',
    'engine.hint': '«Авто» — служба сама выберет самый быстрый доступный backend.',
    'engine.devices': 'Найденные устройства',
    'engine.noDevices': 'Устройства пока не обнаружены',
    'engine.deviceLine': '{name} · свободно {free} из {total}',
    'engine.deviceUnavailable': 'Недоступно: {reason}',
    'engine.deviceDefault': '{name} · {backend}',
    'lora.empty': 'В библиотеке нет LoRA-адаптеров',
    'lora.emptyCta': 'Добавить в настройках',
    'lora.boundUnavailable': 'Привязанные к модели LoRA недоступны в библиотеке',
    'lora.boundUnavailableHint': 'Проверьте библиотеку LoRA в настройках или привяжите доступные адаптеры заново.',
    'lora.noneBound': 'К этой модели не привязаны LoRA',
    'lora.noneBoundHint': 'Привяжите адаптеры к модели в настройках — они появятся здесь.',
    'lora.openSettings': 'Настроить LoRA',
    'lora.summaryNone': 'Не привязаны',
    'lora.selected': 'Выбрано {count} из {max}',
    'lora.weight': 'Вес',
    'lora.weightAria': 'Вес для {name}',
    'lora.limit': 'Не более {count}',
    'lora.unverified': 'Не проверено',
    'lora.inherited': 'От модели',
    'lora.inheritedTip': 'Эта LoRA привязана к выбранной модели в настройках',
    'vae.effective': 'Итоговый VAE',
    'vae.sourceBuiltin': 'Встроенный',
    'vae.sourceSettings': 'Из настроек',
    'vae.sourceCustom': 'Переопределён',
    'vae.builtinName': 'VAE модели',
    'vae.summaryBuiltin': 'Встроенный',
    'vae.summarySettings': 'Настройки · {name}',
    'vae.summaryCustom': 'Свой · {name}',
    'vae.path': 'Файл VAE',
    'vae.pathPh': 'Пусто — VAE из настроек или встроенный',
    'vae.pathHint': 'Файл здесь заменяет VAE только для этой генерации. Оставьте пустым, чтобы использовать VAE из «Настройки → Дополнительно», а если он там не задан — встроенный VAE модели.',
    'vae.browse': 'Выбрать файл VAE',
    'vae.clear': 'Очистить файл VAE',
    'vae.pickTitle': 'Выберите файл VAE',
    'vae.pickFailed': 'Не удалось открыть выбор файла VAE',
    'vae.builtinToggle': 'Использовать встроенный VAE модели',
    'vae.builtinHint': 'Игнорирует файл VAE из настроек для этой генерации.',
    'vae.decode': 'Декодирование VAE',
    'vae.decodeTiled': 'Плитками',
    'vae.decodeFull': 'Полный кадр',
    'vae.decodeHint': '«Авто» включает плитки для больших изображений и тихих задач, чтобы экономить память. «Плитками» всегда декодирует по частям; «Полный кадр» — целиком (в тихом режиме всё равно используются плитки).',
    'extra.quiet': 'Тихий режим',
    'extra.quietHint': 'Модель использует лишь часть ресурсов, пока вы работаете за компьютером.',
    'extra.fit': 'Вписать в рабочий стол',
    'extra.fitHint': 'Обрезает и масштабирует результат под экран при установке обоев.',
    'extra.upscale': 'Разрешить увеличение',
    'extra.upscaleHint': 'Увеличивает небольшие изображения до размера экрана методом Lanczos.',
    'extra.upscaleNeedsFit': 'Работает только вместе с «Вписать в рабочий стол».',

    'validation.title': 'Проверьте параметры',
    'validation.promptEmpty': 'Введите prompt для генерации.',
    'validation.promptLong': 'Prompt длиннее 8000 символов.',
    'validation.negativeLong': 'Negative prompt длиннее 8000 символов.',
    'validation.width': 'Ширина — целое число от 64 до 8192.',
    'validation.height': 'Высота — целое число от 64 до 8192.',
    'validation.multiple': 'Ширина и высота должны быть кратны 8.',
    'validation.area': 'Слишком большое изображение: {w} × {h} превышает предел 4096 × 4096 пикселей.',
    'validation.steps': 'Steps — целое число от 1 до 150.',
    'validation.cfg': 'CFG scale — число от 0 до 30.',
    'validation.seed': 'Seed — −1 или целое неотрицательное число.',
    'validation.sampler': 'Выберите sampler из списка.',
    'validation.scheduler': 'Выберите scheduler из списка.',
    'validation.backend': 'Выберите backend из списка.',
    'validation.loraWeight': 'Вес LoRA — число от −4 до 4.',
    'validation.loraLimit': 'Одновременно можно использовать не более 16 LoRA.',
    'validation.vaePath': 'Путь к VAE не должен содержать NUL-символы или быть длиннее 4096 символов.',
    'validation.vaeDecode': 'Выберите режим декодирования VAE из списка.',
    'validation.noModel': 'Нет готовых моделей. Сначала импортируйте модель в настройках.',

    'details.title': 'Подробности генерации',
    'details.prompt': 'Prompt',
    'details.negative': 'Negative prompt',
    'details.noPrompt': 'Prompt не сохранён.',
    'details.file': 'Файл',
    'details.copyPath': 'Копировать путь',
    'details.pathCopied': 'Путь скопирован',
    'details.noRecord': 'Этого изображения нет в истории генераций, известен только файл.',

    'fs.hideUi': 'Скрыть',
    'fs.close': 'Закрыть',
    'fs.hint': 'Esc — закрыть',
    'fs.apply': 'Установить как обои',
    'fs.applyLock': 'На экран блокировки',
    'fs.save': 'Сохранить копию',
  },
});

/* ==========================================================================
   Constants & module state (persists while the app is open)
   ========================================================================== */

const SAMPLERS = ['auto', 'euler', 'euler_a', 'heun', 'dpm2', 'dpm++2s_a', 'dpm++2m', 'dpm++2mv2', 'ipndm', 'ipndm_v', 'lcm', 'ddim_trailing', 'er_sde'];
const SCHEDULERS = ['auto', 'discrete', 'karras', 'exponential', 'ays', 'gits', 'sgm_uniform', 'simple', 'normal', 'ddim_uniform', 'beta', 'kl_optimal'];
const BACKENDS = ['auto', 'cpu', 'cuda', 'vulkan'];
const VAE_DECODE_MODES = ['auto', 'tiled', 'full'];
const BACKEND_ICONS = { auto: 'sparkles', cpu: 'cpu', cuda: 'zap', vulkan: 'gauge' };
const NICE = {
  euler: 'Euler', euler_a: 'Euler a', heun: 'Heun', dpm2: 'DPM2', 'dpm++2s_a': 'DPM++ 2S a',
  'dpm++2m': 'DPM++ 2M', 'dpm++2mv2': 'DPM++ 2M v2', ipndm: 'iPNDM', ipndm_v: 'iPNDM v1',
  lcm: 'LCM', ddim_trailing: 'DDIM trailing', er_sde: 'ER-SDE',
  discrete: 'Discrete', karras: 'Karras', exponential: 'Exponential', ays: 'AYS', gits: 'GITS',
  sgm_uniform: 'SGM uniform', simple: 'Simple', normal: 'Normal', ddim_uniform: 'DDIM uniform',
  beta: 'Beta', kl_optimal: 'KL-optimal', cpu: 'CPU', cuda: 'CUDA', vulkan: 'Vulkan',
};
const MIN_SIDE = 64, MAX_SIDE = 8192, MAX_AREA = 4096 * 4096;
const MAX_PROMPT_BYTES = 8000, MAX_STEPS = 150, MAX_CFG = 30, MAX_LORA_WEIGHT = 4, MAX_LORAS = 16;
const MAX_VAE_PATH = 4096;
const SIZE_PRESETS = [
  { id: 'desktop', desktop: true },
  // Squares / small
  { id: '512x512', w: 512, h: 512 },
  { id: '768x768', w: 768, h: 768 },
  { id: '1:1', w: 1024, h: 1024 },
  // Landscape
  { id: '1024x768', w: 1024, h: 768 },
  { id: '1280x720', w: 1280, h: 720 },
  { id: '16:9', w: 1920, h: 1080 },
  { id: '21:9', w: 2560, h: 1080 },
  // Portrait
  { id: '768x1024', w: 768, h: 1024 },
  { id: '9:16', w: 1080, h: 1920 },
  { id: '1440x2560', w: 1440, h: 2560 },
  // Large
  { id: '2560x1440', w: 2560, h: 1440 },
  { id: '3840x2160', w: 3840, h: 2160 },
];
const WALLPAPER_TARGETS = ['desktop', 'lock', 'both'];
const SECTION_DEFAULTS = { size: true, generation: true, sampler: false, engine: false, lora: false, vae: false, extra: false };

let form = null;                 // working copy of the generation form (strings, like the old GUI)
let pickedGenModelId = '';       // '' = default model from settings
let preview = null;              // { path, record|null } shown on the stage
let stageBrokenFor = null;       // path that failed to load
let lastCompletedHandled = null; // job id already surfaced as toast/preview
let lastDefaults = null;         // snapshot of settings-derived defaults
let lastDefaultModelId = null;
let lastInheritedSig = null;     // effective model id + inherited LoRAs last applied to form.loras
let submitting = false;
let cancelRequestedAt = 0;
let sections = { ...SECTION_DEFAULTS, ...(readSession('studioSections') || {}) };
if (typeof sections.negative !== 'boolean') sections.negative = false;

/* ==========================================================================
   Small helpers
   ========================================================================== */

function byteLen(s) {
  const str = String(s ?? '');
  if (!str) return 0;
  try { return new TextEncoder().encode(str).length; } catch { return unescape(encodeURIComponent(str)).length; }
}

function cfgText(v) {
  const n = Number(v);
  return Number.isFinite(n) ? n.toFixed(1) : '7.0';
}

// Seed field text: empty means random (-1/unset); concrete seeds (including 0) stay visible.
function seedFieldText(value) {
  if (value === null || value === undefined) return '';
  const s = String(value).trim();
  if (!s) return '';
  if (/^-?\d+$/.test(s) && Number(s) === -1) return '';
  return s;
}

function samplerLabel(v) {
  if (!v || v === 'auto') return tc('status.auto');
  return NICE[v] || String(v);
}

function backendLabel(v) {
  if (!v || v === 'auto') return tc('status.auto');
  return NICE[v] || String(v);
}

function vaeDecodeLabel(v) {
  if (v === 'tiled') return t('studio.vae.decodeTiled');
  if (v === 'full') return t('studio.vae.decodeFull');
  return tc('status.auto');
}

function globalVaePath() {
  return String((getState().settings || {}).vae_path ?? '').trim();
}

// What the engine will actually use for the current Studio selection:
// an explicit Studio file → the Settings VAE (unless built-in is forced) → model built-in.
function effectiveVae() {
  const custom = String(form.vae_path ?? '').trim();
  if (custom) return { source: 'custom', path: custom };
  if (form.vae_builtin) return { source: 'builtin', path: '' };
  const globalPath = globalVaePath();
  if (globalPath) return { source: 'settings', path: globalPath };
  return { source: 'builtin', path: '' };
}

function vaeSourceLabel(source) {
  if (source === 'custom') return t('studio.vae.sourceCustom');
  if (source === 'settings') return t('studio.vae.sourceSettings');
  return t('studio.vae.sourceBuiltin');
}

function vaeSummary() {
  const eff = effectiveVae();
  let label;
  if (eff.source === 'builtin') label = t('studio.vae.summaryBuiltin');
  else {
    const name = basename(eff.path) || eff.path;
    label = eff.source === 'settings'
      ? t('studio.vae.summarySettings', { name })
      : t('studio.vae.summaryCustom', { name });
  }
  return `${label} · ${vaeDecodeLabel(form.vae_decode)}`;
}

function effectiveVaeHtml() {
  const eff = effectiveVae();
  const name = eff.path ? (basename(eff.path) || eff.path) : t('studio.vae.builtinName');
  const title = eff.path ? ` title="${esc(eff.path)}"` : '';
  return `
    <span class="studio-vae-effective-label">${esc(t('studio.vae.effective'))}</span>
    <span class="studio-vae-effective-main">
      <span class="studio-vae-badge is-${eff.source}">${esc(vaeSourceLabel(eff.source))}</span>
      <span class="studio-vae-effective-path"${title}>${esc(name)}</span>
    </span>`;
}

// Destination used by the service when a generated job applies itself.
function wallpaperTargetDefault() {
  const v = (getState().settings || {}).wallpaper_target;
  return WALLPAPER_TARGETS.includes(v) ? v : 'desktop';
}

function desktopDims(monitors) {
  const usable = (monitors || []).find((m) => m.primary && m.width >= MIN_SIDE && m.height >= MIN_SIDE)
    || (monitors || []).find((m) => m.width >= MIN_SIDE && m.height >= MIN_SIDE);
  if (!usable) return null;
  return { w: Math.min(MAX_SIDE, roundTo8(usable.width)), h: Math.min(MAX_SIDE, roundTo8(usable.height)) };
}

function stateDefaults(s, monitors) {
  const desk = s.width === 512 && s.height === 512 ? desktopDims(monitors) : null;
  return {
    prompt: String(s.prompt ?? ''),
    negative_prompt: String(s.negative_prompt ?? ''),
    width: String(desk ? desk.w : (s.width ?? 1024)),
    height: String(desk ? desk.h : (s.height ?? 1024)),
    steps: String(s.steps ?? 20),
    cfg: cfgText(s.cfg_scale),
    seed: seedFieldText(s.seed),
    sampler: SAMPLERS.includes(s.sampler) ? s.sampler : 'auto',
    scheduler: SCHEDULERS.includes(s.scheduler) ? s.scheduler : 'auto',
    backend: BACKENDS.includes(s.backend) ? s.backend : 'auto',
    quiet: Boolean(s.quiet_mode),
    fit_desktop: Boolean(s.auto_fit_desktop),
    allow_upscale: Boolean(s.upscale_to_desktop),
    vae_path: '',
    vae_builtin: false,
    vae_decode: 'auto',
    loras: inheritedEntriesFor(defaultModelIdFor(s)),
  };
}

function ensureForm() {
  if (form) return;
  const st = getState();
  if (st.settings) {
    lastDefaults = stateDefaults(st.settings, st.monitors);
    form = { ...lastDefaults, loras: [] };
    lastDefaultModelId = st.settings.default_model_id ?? null;
  } else {
    form = {
      prompt: '', negative_prompt: '', width: '1024', height: '1024', steps: '20', cfg: '7.0', seed: '',
      sampler: 'auto', scheduler: 'auto', backend: 'auto', quiet: false, fit_desktop: false, allow_upscale: false,
      vae_path: '', vae_builtin: false, vae_decode: 'auto', loras: [],
    };
  }
  applyModelInheritance();
}

function readyModels() {
  return (getState().models || []).filter((m) => m.status === 'ready');
}

/* ---- LoRA inheritance: Studio only uses the LoRAs bound to the effective model ---- */

function sanitizeWeight(raw, fallback = 1) {
  const n = Number(raw);
  if (!Number.isFinite(n) || n < -MAX_LORA_WEIGHT || n > MAX_LORA_WEIGHT) return fallback;
  return n;
}

// Valid model/db LoRA lists: non-empty ids, finite weights in range, no duplicates, capped at MAX_LORAS.
function sanitizeLoras(list) {
  const out = [];
  const seen = new Set();
  for (const l of Array.isArray(list) ? list : []) {
    const id = l && l.lora_id ? String(l.lora_id) : '';
    if (!id || seen.has(id)) continue;
    seen.add(id);
    out.push({ lora_id: id, weight: sanitizeWeight(l.weight, 1) });
    if (out.length >= MAX_LORAS) break;
  }
  return out;
}

function defaultModelIdFor(s) {
  const models = readyModels();
  const def = s && s.default_model_id;
  if (def && models.some((m) => m.id === def)) return def;
  return models.length ? models[0].id : '';
}

// Model that will actually run: the one picked in Studio → the default from Settings → first ready.
function effectiveModelId() {
  const models = readyModels();
  if (pickedGenModelId && models.some((m) => m.id === pickedGenModelId)) return pickedGenModelId;
  return defaultModelIdFor(getState().settings || {});
}

// LoRA adapters bound to the model record itself.
function modelLorasFor(modelId) {
  if (!modelId) return [];
  const model = (getState().models || []).find((m) => m.id === modelId);
  return sanitizeLoras(model && model.loras);
}

// What the model brings along: only its own bindings; legacy settings.default_loras is ignored here.
function inheritedLorasFor(modelId) {
  return modelLorasFor(modelId);
}

function inheritedEntriesFor(modelId) {
  return inheritedLorasFor(modelId).map((l) => ({
    lora_id: l.lora_id, weight: fmtWeight(l.weight), enabled: true, source: 'model',
  }));
}

function inheritedSignature(modelId) {
  const id = modelId === undefined ? effectiveModelId() : modelId;
  return JSON.stringify([id, inheritedLorasFor(id)]);
}

// Rebuild entries from the effective model's bindings only; no manual or legacy entries survive.
function applyModelInheritance() {
  if (!form) return;
  const modelId = effectiveModelId();
  lastInheritedSig = inheritedSignature(modelId);
  form.loras = inheritedEntriesFor(modelId);
}

// Re-apply only when the effective model or its inherited list actually changed (keeps user toggles otherwise).
function syncInheritedLoras() {
  if (!form) return false;
  if (inheritedSignature() === lastInheritedSig) return false;
  applyModelInheritance();
  return true;
}

function loraLibrary() {
  return (getState().loras || []).filter((l) => l.status !== 'missing' && l.status !== 'unsupported');
}

function enabledLoras() {
  const lib = loraLibrary();
  return form.loras.filter((l) => l.enabled && lib.some((r) => r.id === l.lora_id));
}

function loraDisplayName(l) {
  return l.name || l.file_name || l.id;
}

function primaryMonitor() {
  const list = getState().monitors || [];
  return list.find((m) => m.primary) || list[0] || null;
}

/* ==========================================================================
   Progress
   ========================================================================== */

function activeProgress() {
  const st = getState();
  const active = (st.status && st.status.active_job)
    || (st.jobs || []).find((j) => j.status === 'running')
    || null;
  const queuedJobs = (st.jobs || []).filter((j) => j.status === 'queued');
  const queuedStatus = st.status && Array.isArray(st.status.queued_jobs) ? st.status.queued_jobs.length : 0;
  return { active, queuedCount: Math.max(queuedJobs.length, queuedStatus) };
}

function stageLabelFor(stage, step, total) {
  switch (String(stage || '').trim().toLowerCase()) {
    case 'starting': return t('studio.stage.starting');
    case 'loading': return t('studio.stage.loading');
    case 'executing': return t('studio.stage.executing');
    case 'preparing': return t('studio.stage.preparing');
    case 'compiling': return t('studio.stage.compiling');
    case 'tiling': return t('studio.stage.tiling');
    case 'vae_encode': return t('studio.stage.vaeEncode');
    case 'decode':
    case 'vae_decode': return t('studio.stage.vaeDecode');
    case 'audio_decode': return t('studio.stage.audioDecode');
    case 'video_upscale': return t('studio.stage.videoUpscale');
    case 'saving': return t('studio.stage.saving');
    case 'sampling': return total > 0 ? t('studio.stage.sampling', { step, total }) : t('studio.stage.samplingPlain');
    default: return '';
  }
}

function waitReasonText(reason) {
  const key = String(reason || '').trim();
  if (key === 'user-active') return t('studio.wait.userActive');
  if (key === 'scheduler-paused') return t('studio.wait.schedulerPaused');
  if (key === 'battery') return t('studio.wait.battery');
  if (key === 'external-cpu') return t('studio.wait.externalCpu');
  if (key === 'external-gpu') return t('studio.wait.externalGpu');
  if (key === 'low-ram') return t('studio.wait.lowRam');
  return t('studio.wait.other');
}

function scheduleWaitText(key) {
  switch (String(key || '').trim()) {
    case 'locked': return t('studio.wait.schedLocked');
    case 'idle': return t('studio.wait.schedIdle');
    case 'cpu': return t('studio.wait.schedCpu');
    case 'gpu': return t('studio.wait.schedGpu');
    case 'gpu-unavailable': return t('studio.wait.schedGpuUnavailable');
    case 'ram': return t('studio.wait.schedRam');
    case 'busy': return t('studio.wait.schedBusy');
    case 'battery': return t('studio.wait.battery');
    case 'memory': return t('studio.wait.schedMemory');
    case 'paused': return t('studio.wait.schedulerPaused');
    case 'no-user': return t('studio.wait.schedNoUser');
    default: return t('studio.wait.schedOther');
  }
}

function pausedWaitText(job) {
  const parts = [];
  const seen = new Set();
  const add = (value) => {
    const text = String(value || '').trim();
    if (!text || seen.has(text)) return;
    seen.add(text);
    parts.push(text);
  };
  const reasons = Array.isArray(job && job.wait_reasons) ? job.wait_reasons : [];
  for (const reason of reasons) add(waitReasonText(reason));
  const scheduleId = job && job.params ? String(job.params.schedule_id || '').trim() : '';
  if (scheduleId) {
    const st = getState();
    const waits = st && st.status && Array.isArray(st.status.schedule_waits) ? st.status.schedule_waits : [];
    const match = waits.find((w) => w && String(w.schedule_id) === scheduleId);
    if (match) {
      const key = String(match.key || '').trim();
      const detail = String(match.detail || '').trim();
      add(key && key !== 'generic' ? scheduleWaitText(key) : (detail || scheduleWaitText(key)));
    }
  }
  return parts.join(' · ');
}

function jobProgress(job) {
  const total = Number(job.progress_total) || Number(job.params && job.params.steps) || 0;
  const rawStep = Number(job.progress_step) || 0;
  const step = total > 0 ? Math.min(rawStep, total) : rawStep;
  const stage = String(job.stage || '').trim().toLowerCase();
  const paused = stage === 'paused';
  const stageBefore = String(job.stage_before_pause || '').trim().toLowerCase();
  const visualStage = paused ? stageBefore : stage;
  const determinate = total > 0 && (visualStage === 'sampling' || rawStep > 0);
  const pct = determinate ? Math.max(0, Math.min(100, (step / total) * 100)) : 0;
  const stageText = stageLabelFor(visualStage, step, total);
  const label = paused ? t('studio.stage.paused') : (stageText || t('studio.stage.samplingPlain'));
  const pausedWhere = paused && stageText
    ? t('studio.stage.pausedAt', { stage: stageText.replace(/…$/, '') })
    : '';
  const waitText = paused ? pausedWaitText(job) : '';
  const elapsedMs = Number(job.elapsed_ms) || 0;
  const etaMs = !paused && determinate && step > 0 && total > step
    ? Math.round((elapsedMs / step) * (total - step))
    : null;
  return {
    total, step, stage, paused, activeStage: visualStage, determinate, pct, label,
    pausedWhere, waitText, elapsedMs, etaMs,
  };
}

/* ==========================================================================
   Summaries (inspector section headers & chips)
   ========================================================================== */

function rangeValue(raw, fallback, min, max) {
  const n = Number(String(raw).replace(',', '.'));
  if (!Number.isFinite(n)) return fallback;
  return Math.max(min, Math.min(max, n));
}

function activePresetId() {
  const desk = desktopDims(getState().monitors);
  const w = Number(form.width), h = Number(form.height);
  if (desk && w === desk.w && h === desk.h) return 'desktop';
  const found = SIZE_PRESETS.find((p) => !p.desktop && p.w === w && p.h === h);
  return found ? found.id : '';
}

function summaryFor(sec) {
  if (sec === 'size') return `${String(form.width).trim() || '?'} × ${String(form.height).trim() || '?'}`;
  if (sec === 'generation') {
    const seed = String(form.seed).trim();
    return `${String(form.steps).trim() || '?'} ${t('studio.gen.stepsShort')} · CFG ${String(form.cfg).trim() || '?'} · ${seed === '' || seed === '-1' ? t('studio.gen.seedPlaceholder') : '#' + seed}`;
  }
  if (sec === 'sampler') return `${samplerLabel(form.sampler)} · ${samplerLabel(form.scheduler)}`;
  if (sec === 'engine') return backendLabel(form.backend);
  if (sec === 'lora') {
    const bound = modelLorasFor(effectiveModelId());
    if (!bound.length) return t('studio.lora.summaryNone');
    return `${enabledLoras().length} / ${bound.length}`;
  }
  if (sec === 'vae') return vaeSummary();
  if (sec === 'extra') {
    const on = [];
    if (form.quiet) on.push(t('studio.extra.quiet'));
    if (form.fit_desktop) on.push(t('studio.extra.fit'));
    return on.length ? on.join(' · ') : tc('status.off');
  }
  return '';
}

function sizeInfoText() {
  const w = Number(form.width), h = Number(form.height);
  if (!Number.isFinite(w) || !Number.isFinite(h) || w <= 0 || h <= 0) return t('studio.size.hint');
  const mp = (w * h / 1e6).toFixed(w * h >= 1e6 ? 1 : 2);
  return t('studio.size.area', { w, h, mp });
}

function presetTarget(p) {
  return p.desktop ? desktopDims(getState().monitors) : { w: p.w, h: p.h };
}

function presetTitle(p) {
  if (!p.desktop) return `${p.w} × ${p.h}`;
  const desk = desktopDims(getState().monitors);
  return desk ? t('studio.size.desktopTip', { w: desk.w, h: desk.h }) : t('studio.size.desktopMissing');
}

function updateSummaries(page) {
  page.querySelectorAll('[data-sum]').forEach((el) => {
    const key = el.dataset.sum;
    if (key === 'sizeInfo') el.textContent = sizeInfoText();
    else if (key === 'loraCount') el.textContent = t('studio.lora.selected', { count: enabledLoras().length, max: MAX_LORAS });
    else if (el.classList.contains('studio-sec-sum')) el.textContent = summaryFor(key);
  });
  page.querySelectorAll('.studio-preset').forEach((btn) => {
    const p = SIZE_PRESETS.find((x) => x.id === btn.dataset.preset);
    btn.setAttribute('aria-pressed', String(activePresetId() === btn.dataset.preset));
    if (p) btn.title = presetTitle(p);
  });
}

/* ==========================================================================
   Stage
   ========================================================================== */

function emptyStageHtml() {
  const hasModel = readyModels().length > 0;
  return `
    <div class="studio-stage is-empty" data-stage="empty">
      <div class="studio-stage-empty">
        <div class="studio-orb studio-orb-idle" aria-hidden="true">${icon('aperture', 30)}</div>
        <div class="bar-title">${esc(t('studio.stage.emptyTitle'))}</div>
        <p class="studio-stage-text">${esc(hasModel ? t('studio.stage.emptyText') : t('studio.model.emptyHint'))}</p>
        ${hasModel ? '' : `<button type="button" class="btn btn-secondary btn-sm" data-act="open-models">${icon('settings-2', 15)}<span>${esc(t('studio.model.openSettings'))}</span></button>`}
      </div>
    </div>`;
}

function missingStageHtml() {
  return `
    <div class="studio-stage is-empty is-missing" data-stage="missing">
      <div class="studio-stage-empty">
        <div class="studio-orb studio-orb-warn" aria-hidden="true">${icon('triangle-alert', 28)}</div>
        <div class="bar-title">${esc(t('studio.stage.missing'))}</div>
        <p class="studio-stage-text">${esc(t('studio.stage.missingHint'))}</p>
        <button type="button" class="btn btn-secondary btn-sm" data-act="folder">${icon('folder-open', 15)}<span>${esc(t('studio.tool.folder'))}</span></button>
      </div>
    </div>`;
}

const MAGIC_SPARKS = [
  [8, 22, 0, 3.4, 1.15], [17, 68, -0.8, 2.8, 0.8], [27, 14, -1.6, 3.8, 0.9],
  [76, 18, -0.4, 3.1, 1.1], [88, 40, -1.2, 4.0, 0.75], [91, 74, -2.0, 2.9, 1.0],
  [70, 84, -0.6, 3.5, 0.7], [24, 86, -1.4, 3.3, 0.85], [48, 8, -2.4, 4.2, 0.65],
  [62, 30, -1.0, 2.6, 0.6],
];
const MAGIC_MOTES = [
  [12, 0, 7, 5], [24, 2.2, 9, 6], [37, 4.1, 8, -4], [51, 1.4, 10, 7],
  [64, 3.2, 7.5, -6], [78, 0.6, 9.5, 5], [88, 4.6, 8.2, -3], [44, 5.2, 7.8, 4],
];

function generatingStageHtml(active) {
  const info = jobProgress(active);
  const prompt = String((active.params && active.params.prompt) || form.prompt || '').trim();
  const sparks = MAGIC_SPARKS.map(([x, y, d, t, s]) => `<i style="--x:${x}%;--y:${y}%;--d:${d}s;--t:${t}s;--s:${s}"></i>`).join('');
  const motes = MAGIC_MOTES.map(([x, d, t, dx]) => `<i style="--x:${x}%;--d:${d}s;--t:${t}s;--dx:${dx}px"></i>`).join('');
  return `
    <div class="studio-stage is-generating" data-stage="generating">
      <div class="studio-magic" aria-hidden="true">
        <div class="studio-magic-aurora"><i></i><i></i><i></i><i></i></div>
        <div class="studio-magic-stars"></div>
        <div class="studio-magic-sparks">${sparks}</div>
        <div class="studio-magic-motes">${motes}</div>
        <div class="studio-magic-veil"></div>
      </div>
      <div class="studio-gen${info.paused ? ' is-paused' : ''}">
        <div class="studio-gen-phase">
          <span class="studio-gen-spinner" aria-hidden="true">${ui.spinner(18)}</span>
          <span class="studio-gen-sub" data-gen="label">${esc(info.label)}</span>
        </div>
        ${prompt ? `<div class="studio-gen-prompt">${esc(prompt)}</div>` : ''}
        <div class="studio-gen-paused" data-gen="paused"${info.paused ? '' : ' hidden'}>
          <div class="studio-gen-paused-where" data-gen="paused-where">${esc(info.pausedWhere)}</div>
          <div class="studio-gen-paused-waits" data-gen="paused-waits">${info.waitText ? esc(t('studio.stage.waitingFor', { reasons: info.waitText })) : ''}</div>
          <button type="button" class="btn btn-primary btn-sm" data-act="continue-anyway" title="${esc(t('studio.stage.continueHint'))}">${icon('play', 13)}<span>${esc(t('studio.stage.continueAnyway'))}</span></button>
        </div>
        <div class="bar studio-gen-bar ${info.determinate ? '' : 'bar-indeterminate'}"><i data-gen="bar" style="width:${info.pct.toFixed(1)}%"></i></div>
        <div class="studio-gen-stats">
          <span data-gen="elapsed">${esc(t('studio.stage.elapsed', { time: fmtDuration(info.elapsedMs) }))}</span>
          <span class="studio-gen-dot" data-gen="dot" ${info.etaMs != null ? '' : 'hidden'}>·</span>
          <span data-gen="eta" ${info.etaMs != null ? '' : 'hidden'}>${info.etaMs != null ? esc(t('studio.stage.eta', { time: fmtDuration(info.etaMs) })) : ''}</span>
        </div>
        <button type="button" class="btn btn-secondary btn-sm" data-act="cancel">${icon('square', 13)}<span>${esc(t('studio.cancel'))}</span></button>
      </div>
    </div>`;
}

function stageHtml() {
  const { active, queuedCount } = activeProgress();
  if (active) return generatingStageHtml(active);
  if (preview && preview.path) {
    if (stageBrokenFor === preview.path) return missingStageHtml();
    const url = imageUrl(preview.path);
    const record = preview.record;
    let pill = '';
    if (queuedCount > 0) {
      pill = `<div class="studio-stage-pill is-queued" data-stage-pill>${ui.spinner(13)}<span data-pill="text">${esc(t('studio.stage.queuedBadge', { count: queuedCount }))}</span></div>`;
    }
    return `
      <div class="studio-stage has-image" data-stage="image" role="img" aria-label="${esc(t('studio.stage.aria'))}">
        <div class="studio-stage-backdrop" style="background-image:url('${url}')" aria-hidden="true"></div>
        <img class="studio-stage-img" id="st-stage-img" src="${url}" alt="${esc(record && record.prompt ? record.prompt : t('studio.stage.aria'))}" draggable="false">
        <div class="studio-stage-shade" aria-hidden="true"></div>
        <div class="studio-stage-tools">
          <button type="button" class="studio-stage-tool" data-tool="fullscreen" title="${esc(t('studio.tool.fullscreen'))}" aria-label="${esc(t('studio.tool.fullscreen'))}">${icon('maximize-2', 16)}</button>
          <button type="button" class="studio-stage-tool" data-tool="details" title="${esc(t('studio.tool.details'))}" aria-label="${esc(t('studio.tool.details'))}">${icon('info', 16)}</button>
          <button type="button" class="studio-stage-tool" data-tool="folder" title="${esc(t('studio.tool.folder'))}" aria-label="${esc(t('studio.tool.folder'))}">${icon('folder-open', 16)}</button>
        </div>
        ${pill}
      </div>`;
  }
  return emptyStageHtml();
}

function stageKey() {
  const { active, queuedCount } = activeProgress();
  if (active) return `gen|${active.id}|${getLang()}`;
  if (preview && preview.path) {
    return `img|${preview.path}|${stageBrokenFor === preview.path ? 'broken' : 'ok'}|${queuedCount > 0 ? 'q' : ''}|${getLang()}`;
  }
  return `empty|${readyModels().length > 0 ? 1 : 0}|${getLang()}`;
}

/* ==========================================================================
   Caption, action bar, composer
   ========================================================================== */

function captionHtml() {
  if (!preview || !preview.path) return '';
  const r = preview.record;
  const title = r && r.prompt ? r.prompt : basename(preview.path);
  const meta = [];
  if (r) {
    if (r.model_name) meta.push(['meta.model', r.model_name]);
    if (r.width && r.height) meta.push(['meta.size', `${r.width} × ${r.height}`]);
    if (r.steps) meta.push(['meta.steps', String(r.steps)]);
    if (r.cfg_scale !== null && r.cfg_scale !== undefined && r.cfg_scale !== '') meta.push(['meta.cfg', Number(r.cfg_scale).toFixed(1)]);
    if (r.sampler) meta.push(['meta.sampler', samplerLabel(r.sampler)]);
    if (r.seed !== null && r.seed !== undefined && r.seed !== '') meta.push(['meta.seed', String(r.seed)]);
    if (r.backend && r.backend !== 'auto') meta.push(['meta.backend', String(r.backend).toUpperCase()]);
  } else {
    meta.push(['details.file', basename(preview.path)]);
  }
  return `
    <div class="studio-caption">
      <div class="studio-caption-head">
        <span class="studio-caption-tag">${icon('image', 13)}<span>${esc(r ? t('studio.caption.selected') : t('studio.caption.latest'))}</span></span>
        <p class="studio-caption-prompt selectable" title="${esc(title)}">${esc(title)}</p>
      </div>
      <div class="studio-caption-meta">
        ${meta.map(([k, v]) => `<span class="studio-caption-stat"><span class="studio-caption-k">${esc(t('studio.' + k))}</span><span class="studio-caption-v">${esc(v)}</span></span>`).join('')}
      </div>
    </div>`;
}

function actionBarHtml() {
  const has = !!(preview && preview.path);
  const dis = has ? '' : ' disabled';
  return `
    <div class="studio-actions">
      <button type="button" class="btn btn-primary btn-sm studio-act-apply" data-act="apply"${dis}>${icon('monitor', 15)}<span>${esc(t('studio.action.apply'))}</span></button>
      <button type="button" class="btn btn-secondary btn-sm studio-act-apply-lock" data-act="apply-lock" title="${esc(t('studio.action.applyLockTitle'))}" aria-label="${esc(t('studio.action.applyLock'))}"${dis}>${icon('lock', 15)}<span>${esc(t('studio.action.applyLock'))}</span></button>
      <button type="button" class="btn btn-secondary btn-sm" data-act="save"${dis}>${icon('download', 15)}<span>${esc(t('studio.action.save'))}</span></button>
      <span class="studio-actions-spacer"></span>
      <button type="button" class="btn btn-ghost btn-sm btn-icon" data-act="copy-image" title="${esc(t('studio.action.copyImage'))}" aria-label="${esc(t('studio.action.copyImage'))}"${dis}>${icon('copy', 15)}</button>
      <button type="button" class="btn btn-ghost btn-sm btn-icon" data-act="copy-prompt" title="${esc(t('studio.action.copyPrompt'))}" aria-label="${esc(t('studio.action.copyPrompt'))}">${icon('clipboard', 15)}</button>
      <button type="button" class="btn btn-ghost btn-sm btn-icon" data-act="details" title="${esc(t('studio.action.details'))}" aria-label="${esc(t('studio.action.details'))}"${dis}>${icon('info', 15)}</button>
      <button type="button" class="btn btn-ghost btn-sm btn-icon" data-act="folder" title="${esc(t('studio.action.folder'))}" aria-label="${esc(t('studio.action.folder'))}"${dis}>${icon('folder-open', 15)}</button>
      <button type="button" class="btn btn-soft btn-sm btn-icon studio-regen" data-act="generate" title="${esc(t('studio.action.regenerate'))}" aria-label="${esc(t('studio.action.regenerate'))}"${has ? '' : ' disabled'}>${icon('refresh-cw', 15)}</button>
    </div>`;
}

function composerHtml() {
  const promptBytes = byteLen(form.prompt);
  const negBytes = byteLen(form.negative_prompt);
  const negOpen = !!sections.negative;
  return `
    <section class="card studio-composer">
      <div class="studio-composer-head">
        <label class="field-label" for="st-prompt">${icon('type', 14)}<span>${esc(t('studio.composer.label'))}</span></label>
        <span class="studio-composer-hint">${esc(t('studio.composer.hint'))}</span>
        <span class="studio-counter${promptBytes > MAX_PROMPT_BYTES ? ' is-over' : ''}" data-counter="prompt">${esc(t('studio.composer.chars', { count: fmtNumber(promptBytes) }))}</span>
      </div>
      <textarea class="textarea studio-prompt" id="st-prompt" data-f="prompt" rows="2" spellcheck="false" placeholder="${esc(t('studio.composer.placeholder'))}" aria-label="${esc(t('studio.composer.promptAria'))}">${esc(form.prompt)}</textarea>
      <div class="studio-neg${negOpen ? ' is-open' : ''}">
        <button type="button" class="studio-neg-toggle" data-act="toggle-neg" aria-expanded="${negOpen}">
          <span class="studio-neg-chev">${icon('chevron-right', 14)}</span>
          <span class="field-label">${esc(t('studio.composer.negative'))}</span>
          <span class="studio-neg-state">${negOpen ? '' : (form.negative_prompt.trim() ? fmtNumber(negBytes) + ' / 8000' : '')}</span>
        </button>
        <div class="studio-neg-body" ${negOpen ? '' : 'hidden'}>
          <textarea class="textarea studio-prompt studio-prompt-neg" id="st-negative" data-f="negative_prompt" rows="2" spellcheck="false" placeholder="${esc(t('studio.composer.negativePlaceholder'))}" aria-label="${esc(t('studio.composer.negativeAria'))}">${esc(form.negative_prompt)}</textarea>
          <div class="studio-neg-foot">
            <span class="studio-counter${negBytes > MAX_PROMPT_BYTES ? ' is-over' : ''}" data-counter="negative">${esc(t('studio.composer.chars', { count: fmtNumber(negBytes) }))}</span>
          </div>
        </div>
      </div>
      <div class="studio-composer-foot">
        <span class="studio-actions-spacer"></span>
        <button type="button" class="btn btn-ghost btn-sm btn-icon" data-act="clear-prompt" title="${esc(t('studio.composer.clear'))}" aria-label="${esc(t('studio.composer.clear'))}"${form.prompt || form.negative_prompt ? '' : ' disabled'}>${icon('x', 15)}</button>
        <button type="button" class="btn btn-primary studio-generate" data-act="generate" aria-keyshortcuts="Control+Enter" title="${esc(t('studio.generate'))} · Ctrl + Enter">${generateButtonHtml()}</button>
      </div>
    </section>`;
}

/* ==========================================================================
   Inspector (parameters)
   ========================================================================== */

function sectionHtml(id, iconName, body) {
  const open = !!sections[id];
  return `
    <section class="studio-sec${open ? ' is-open' : ''}" data-sec="${id}">
      <button type="button" class="studio-sec-head" data-act="toggle-sec" data-sec="${id}" aria-expanded="${open}">
        <span class="studio-sec-icon">${icon(iconName, 15)}</span>
        <span class="studio-sec-name">${esc(t('studio.section.' + id))}</span>
        <span class="studio-sec-sum" data-sum="${id}">${esc(summaryFor(id))}</span>
        <span class="studio-sec-chev">${icon('chevron-down', 15)}</span>
      </button>
      <div class="studio-sec-body" ${open ? '' : 'hidden'}>${body}</div>
    </section>`;
}

function sizeSectionBody() {
  const presets = SIZE_PRESETS.map((p) => {
    const label = p.desktop ? t('studio.size.desktop') : `${p.w}×${p.h}`;
    return `<button type="button" class="chip studio-preset" data-act="preset" data-preset="${p.id}" aria-pressed="${activePresetId() === p.id}" title="${esc(presetTitle(p))}">${esc(label)}</button>`;
  }).join('');
  return `
    <div class="studio-presets">${presets}</div>
    <div class="studio-wh">
      <div class="field">
        <label class="field-label" for="st-width">${esc(t('studio.size.width'))}</label>
        <input class="input" id="st-width" type="number" inputmode="numeric" min="${MIN_SIDE}" max="${MAX_SIDE}" step="8" data-f="width" value="${esc(form.width)}">
      </div>
      <div class="field">
        <label class="field-label" for="st-height">${esc(t('studio.size.height'))}</label>
        <input class="input" id="st-height" type="number" inputmode="numeric" min="${MIN_SIDE}" max="${MAX_SIDE}" step="8" data-f="height" value="${esc(form.height)}">
      </div>
      <button type="button" class="btn btn-secondary btn-icon studio-swap" data-act="swap" title="${esc(t('studio.size.swap'))}" aria-label="${esc(t('studio.size.swap'))}">${icon('arrow-left-right', 16)}</button>
    </div>
    <div class="studio-size-info" data-sum="sizeInfo">${esc(sizeInfoText())}</div>
    <p class="field-hint">${esc(t('studio.size.hint'))}</p>`;
}

function generationSectionBody() {
  const steps = rangeValue(form.steps, 20, 1, MAX_STEPS);
  const cfg = rangeValue(form.cfg, 7, 0, MAX_CFG);
  return `
    <div class="studio-ctl">
      <div class="studio-ctl-head">
        <label class="field-label" for="st-steps">${esc(t('studio.gen.steps'))}</label>
        <input class="input input-sm studio-num" id="st-steps" type="number" inputmode="numeric" min="1" max="${MAX_STEPS}" step="1" data-f="steps" value="${esc(form.steps)}">
      </div>
      <input type="range" class="range" min="1" max="${MAX_STEPS}" step="1" data-range="steps" value="${steps}" style="--fill:${((steps - 1) / (MAX_STEPS - 1) * 100).toFixed(1)}%" aria-label="${esc(t('studio.gen.steps'))}">
      <p class="field-hint">${esc(t('studio.gen.stepsHint'))}</p>
    </div>
    <div class="studio-ctl">
      <div class="studio-ctl-head">
        <label class="field-label" for="st-cfg">${esc(t('studio.gen.cfg'))}</label>
        <input class="input input-sm studio-num" id="st-cfg" type="number" inputmode="decimal" min="0" max="${MAX_CFG}" step="0.5" data-f="cfg" value="${esc(form.cfg)}">
      </div>
      <input type="range" class="range" min="0" max="${MAX_CFG}" step="0.5" data-range="cfg" value="${cfg}" style="--fill:${(cfg / MAX_CFG * 100).toFixed(1)}%" aria-label="${esc(t('studio.gen.cfg'))}">
      <p class="field-hint">${esc(t('studio.gen.cfgHint'))}</p>
    </div>
    <div class="studio-ctl">
      <label class="field-label" for="st-seed">${esc(t('studio.gen.seed'))}</label>
      <div class="studio-seed-row">
        <input class="input" id="st-seed" type="text" inputmode="numeric" autocomplete="off" spellcheck="false" data-f="seed" value="${esc(form.seed)}" placeholder="${esc(t('studio.gen.seedPlaceholder'))}">
        <button type="button" class="btn btn-secondary btn-icon" data-act="random-seed" title="${esc(t('studio.gen.random'))}" aria-label="${esc(t('studio.gen.random'))}">${icon('dices', 16)}</button>
      </div>
      <p class="field-hint">${esc(t('studio.gen.seedHint'))}</p>
    </div>`;
}

function samplerSectionBody() {
  return `
    <div class="field">
      <label class="field-label">${esc(t('studio.sampler.sampler'))}</label>
      <div data-select="sampler"></div>
    </div>
    <div class="field">
      <label class="field-label">${esc(t('studio.sampler.scheduler'))}</label>
      <div data-select="scheduler"></div>
    </div>
    <p class="field-hint">${esc(t('studio.sampler.hint'))}</p>`;
}

function engineSectionBody() {
  return `
    <div class="field">
      <label class="field-label">${esc(t('studio.engine.backend'))}</label>
      <div data-select="backend"></div>
    </div>
    <p class="field-hint">${esc(t('studio.engine.hint'))}</p>
    <div class="studio-devices-wrap">
      <div class="section-label">${esc(t('studio.engine.devices'))}</div>
      <div data-slot="devices">${devicesHtml()}</div>
    </div>`;
}

function devicesHtml() {
  const devs = getState().devices || [];
  if (!devs.length) return `<p class="field-hint">${esc(t('studio.engine.noDevices'))}</p>`;
  const rows = devs.map((d) => {
    const name = d.name || d.id || tc('status.unknown');
    let text;
    if (!d.available) text = t('studio.engine.deviceUnavailable', { reason: d.unavailable_reason || tc('status.unavailable') });
    else if (Number(d.total_bytes) > 0) text = t('studio.engine.deviceLine', { name, free: fmtBytes(d.free_bytes), total: fmtBytes(d.total_bytes) });
    else text = t('studio.engine.deviceDefault', { name, backend: backendLabel(d.backend) });
    const title = d.description ? ` title="${esc(d.description)}"` : '';
    return `<div class="studio-device${d.available ? '' : ' is-off'}"${title}><span class="dot ${d.available ? 'dot-ok' : 'dot-muted'}"></span><span class="studio-device-text">${esc(text)}</span></div>`;
  }).join('');
  return `<div class="studio-devices">${rows}</div>`;
}

function loraSectionBody() {
  const bound = modelLorasFor(effectiveModelId());
  const lib = getState().loras || [];
  const usable = (r) => !!r && r.status !== 'missing' && r.status !== 'unsupported';
  const rows = [];
  for (const b of bound) {
    const rec = lib.find((r) => r && r.id === b.lora_id && usable(r));
    if (!rec) continue;
    const sel = form.loras.find((x) => x.lora_id === rec.id);
    const on = sel ? !!sel.enabled : true;
    const weight = sel ? sel.weight : fmtWeight(b.weight);
    const name = loraDisplayName(rec);
    rows.push(`
      <div class="studio-lora${on ? ' is-on' : ''} is-inherited" data-lora="${esc(rec.id)}">
        <label class="check studio-lora-check">
          <input type="checkbox" data-lora-toggle="${esc(rec.id)}" ${on ? 'checked' : ''}>
          <span class="check-box" aria-hidden="true"></span>
          <span class="studio-lora-name" title="${esc(name)}">${esc(name)}</span>
        </label>
        <input class="input input-sm studio-lora-weight" type="number" inputmode="decimal" step="0.05" min="-${MAX_LORA_WEIGHT}" max="${MAX_LORA_WEIGHT}" data-lora-weight="${esc(rec.id)}" value="${esc(weight)}" ${on ? '' : 'disabled'} aria-label="${esc(t('studio.lora.weightAria', { name }))}">
      </div>`);
  }
  if (!rows.length) {
    const unavailable = bound.length > 0;
    return `
      <div class="studio-lora-empty${unavailable ? ' is-warn' : ''}">
        <span class="studio-lora-empty-icon" aria-hidden="true">${icon(unavailable ? 'triangle-alert' : 'layers', 16)}</span>
        <div class="studio-lora-empty-copy">
          <div class="studio-lora-empty-title">${esc(t(unavailable ? 'studio.lora.boundUnavailable' : 'studio.lora.noneBound'))}</div>
          <p class="studio-lora-empty-hint">${esc(t(unavailable ? 'studio.lora.boundUnavailableHint' : 'studio.lora.noneBoundHint'))}</p>
        </div>
        <button type="button" class="btn btn-secondary btn-sm studio-lora-empty-cta" data-act="open-loras">${icon('settings-2', 14)}<span>${esc(t('studio.lora.openSettings'))}</span></button>
      </div>`;
  }
  return `
    <div class="studio-loras">${rows.join('')}</div>
    <div class="studio-lora-foot">
      <span class="field-hint" data-sum="loraCount">${esc(t('studio.lora.selected', { count: enabledLoras().length, max: MAX_LORAS }))}</span>
      <span class="field-hint">${esc(t('studio.lora.limit', { count: MAX_LORAS }))}</span>
    </div>`;
}

function vaeSectionBody() {
  const pathVal = String(form.vae_path ?? '');
  const hasCustom = !!pathVal.trim();
  const hasGlobal = !!globalVaePath();
  const showBuiltin = !hasCustom && hasGlobal;
  const builtinChecked = showBuiltin && !!form.vae_builtin;
  return `
    <div class="studio-vae-effective" data-vae-effective>${effectiveVaeHtml()}</div>
    <div class="field">
      <label class="field-label" for="st-vae-path">${esc(t('studio.vae.path'))}</label>
      <div class="studio-vae-row">
        <input class="input" id="st-vae-path" type="text" data-f="vae_path" value="${esc(pathVal)}" placeholder="${esc(t('studio.vae.pathPh'))}" autocomplete="off" spellcheck="false">
        <button type="button" class="btn btn-secondary btn-icon" data-act="browse-vae" title="${esc(t('studio.vae.browse'))}" aria-label="${esc(t('studio.vae.browse'))}">${icon('folder-search', 16)}</button>
        <button type="button" class="btn btn-ghost btn-icon" data-act="clear-vae" title="${esc(t('studio.vae.clear'))}" aria-label="${esc(t('studio.vae.clear'))}"${hasCustom ? '' : ' disabled'}>${icon('x', 16)}</button>
      </div>
      <p class="field-hint">${esc(t('studio.vae.pathHint'))}</p>
    </div>
    <div class="studio-vae-builtin-wrap" data-vae-builtin-row${showBuiltin ? '' : ' hidden'}>
      <label class="check studio-vae-builtin" for="st-vae-builtin">
        <input id="st-vae-builtin" type="checkbox" data-vae-builtin aria-describedby="st-vae-builtin-hint"${builtinChecked ? ' checked' : ''}${showBuiltin ? '' : ' disabled'}>
        <span class="check-box" aria-hidden="true"></span>
        <span class="studio-vae-builtin-text">${esc(t('studio.vae.builtinToggle'))}</span>
      </label>
      <p class="field-hint" id="st-vae-builtin-hint">${esc(t('studio.vae.builtinHint'))}</p>
    </div>
    <div class="field">
      <label class="field-label">${esc(t('studio.vae.decode'))}</label>
      <div data-select="vae_decode"></div>
      <p class="field-hint">${esc(t('studio.vae.decodeHint'))}</p>
    </div>`;
}

function switchRowHtml(key, label, hint, checked, extra = '') {
  return `
    <div class="studio-switch-row${extra ? ' ' + extra : ''}">
      <div class="studio-switch-text">
        <div class="field-label">${esc(label)}</div>
        <p class="field-hint">${esc(hint)}</p>
      </div>
      <button type="button" class="switch" role="switch" aria-checked="${checked ? 'true' : 'false'}" data-switch="${key}" data-f="${key}" aria-label="${esc(label)}"></button>
    </div>`;
}

function extraSectionBody() {
  const upscaleOn = form.allow_upscale && form.fit_desktop;
  return `
    ${switchRowHtml('quiet', t('studio.extra.quiet'), t('studio.extra.quietHint'), form.quiet)}
    ${switchRowHtml('fit_desktop', t('studio.extra.fit'), t('studio.extra.fitHint'), form.fit_desktop)}
    <div class="studio-switch-up" data-upscale-row>
      ${switchRowHtml('allow_upscale', t('studio.extra.upscale'), t('studio.extra.upscaleHint'), upscaleOn, form.fit_desktop ? '' : 'is-linked')}
      <p class="field-hint studio-upscale-note" ${form.fit_desktop ? 'hidden' : ''}>${esc(t('studio.extra.upscaleNeedsFit'))}</p>
    </div>`;
}

function inspectorHtml() {
  return `
    <div class="studio-inspector-head">
      <span class="studio-inspector-title">${icon('sliders-horizontal', 16)}<span>${esc(t('studio.inspector.title'))}</span></span>
      <button type="button" class="btn btn-ghost btn-sm" data-act="reset" title="${esc(t('studio.inspector.resetTitle'))}" aria-label="${esc(t('studio.inspector.resetTitle'))}">${icon('rotate-ccw', 14)}<span>${esc(t('studio.inspector.reset'))}</span></button>
    </div>
    <div class="studio-model-field">
      <span class="field-label">${icon('box', 14)}<span>${esc(t('studio.model.label'))}</span></span>
      <div class="studio-model-slot" data-select="model"></div>
    </div>
    <div class="studio-secs">
      ${sectionHtml('lora', 'layers', loraSectionBody())}
      ${sectionHtml('vae', 'image', vaeSectionBody())}
      ${sectionHtml('size', 'ruler', sizeSectionBody())}
      ${sectionHtml('generation', 'gauge', generationSectionBody())}
      ${sectionHtml('sampler', 'orbit', samplerSectionBody())}
      ${sectionHtml('engine', 'cpu', engineSectionBody())}
      ${sectionHtml('extra', 'monitor', extraSectionBody())}
    </div>`;
}

/* ==========================================================================
   Page template
   ========================================================================== */

function generateButtonHtml() {
  if (submitting) return `${ui.spinner(18)}<span>${esc(t('studio.generating'))}</span>`;
  return `${icon('sparkles', 19)}<span>${esc(t('studio.generate'))}</span>`;
}

function pageHtml() {
  const inspect = prefs.studioInspector !== false;
  return `
    <div class="page-root studio-page">
      <div class="page-inner studio-inner">
        <header class="studio-head">
          <div class="studio-head-text">
            <h1 class="studio-title">${esc(t('studio.title'))}</h1>
            <p class="studio-sub">${esc(t('studio.sub'))}</p>
          </div>
          <div class="studio-head-actions">
            <button type="button" class="btn btn-ghost btn-sm" data-act="images-folder" title="${esc(t('studio.openImages'))}">${icon('folder-open', 15)}<span>${esc(t('studio.openImages'))}</span></button>
            <button type="button" class="btn btn-soft btn-sm studio-params-toggle" data-act="toggle-params" aria-pressed="${inspect}" title="${esc(t('studio.toggleParams'))}">${icon('sliders-horizontal', 15)}<span>${esc(t('studio.parameters'))}</span></button>
          </div>
        </header>

        <div class="studio-validation" data-slot="validation" role="alert" hidden></div>

        <div class="studio-grid${inspect ? '' : ' is-side-hidden'}">
          <div class="studio-main">
            <div class="studio-stage-wrap">
              <div class="studio-stage-host" data-slot="stage">${stageHtml()}</div>
              <div class="studio-caption-wrap" data-slot="caption">${captionHtml()}</div>
            </div>
            <div class="studio-actions-wrap" data-slot="actions">${actionBarHtml()}</div>
            ${composerHtml()}
          </div>
          <aside class="studio-aside" data-slot="aside" ${inspect ? '' : 'hidden'}>
            ${inspectorHtml()}
          </aside>
        </div>
      </div>
    </div>`;
}

/* ==========================================================================
   DOM sync helpers
   ========================================================================== */

function autoGrow(el, max) {
  if (!el) return;
  el.style.height = 'auto';
  const h = Math.min(Math.max(el.scrollHeight + 2, 44), max);
  el.style.height = `${h}px`;
}

function updateCounters(P) {
  const page = P.page;
  const pb = byteLen(form.prompt);
  const nb = byteLen(form.negative_prompt);
  const pc = page.querySelector('[data-counter="prompt"]');
  if (pc) {
    pc.textContent = t('studio.composer.chars', { count: fmtNumber(pb) });
    pc.classList.toggle('is-over', pb > MAX_PROMPT_BYTES);
  }
  const nc = page.querySelector('[data-counter="negative"]');
  if (nc) {
    nc.textContent = t('studio.composer.chars', { count: fmtNumber(nb) });
    nc.classList.toggle('is-over', nb > MAX_PROMPT_BYTES);
  }
  const negState = page.querySelector('.studio-neg-state');
  if (negState) negState.textContent = sections.negative || !form.negative_prompt.trim() ? '' : `${fmtNumber(nb)} / 8000`;
  const clearBtn = page.querySelector('[data-act="clear-prompt"]');
  if (clearBtn) clearBtn.disabled = !(form.prompt || form.negative_prompt);
}

function updateAutoGrow(P) {
  autoGrow(P.refs.prompt, 150);
  if (sections.negative) autoGrow(P.refs.negative, 110);
}

function updateUpscaleState(P) {
  const page = P.page;
  const sw = page.querySelector('.switch[data-f="allow_upscale"]');
  const row = page.querySelector('[data-upscale-row]');
  const linked = !form.fit_desktop;
  if (sw) {
    sw.disabled = linked;
    setSwitch(sw, linked ? false : !!form.allow_upscale);
  }
  if (row) row.classList.toggle('is-linked', linked);
  const note = row ? row.querySelector('.studio-upscale-note') : null;
  if (note) note.hidden = !linked;
}

function updateGenerateButton(P) {
  const btn = P.refs.generate;
  if (!btn) return;
  btn.innerHTML = generateButtonHtml();
  btn.disabled = submitting;
  btn.setAttribute('aria-busy', submitting ? 'true' : 'false');
}

function renderLoraList(P) {
  const sec = P.page.querySelector('.studio-sec[data-sec="lora"]');
  if (!sec) return;
  const body = sec.querySelector('.studio-sec-body');
  if (body) body.innerHTML = loraSectionBody();
}

function updateVaeState(P) {
  const page = P && P.page;
  if (!page) return;
  const effBox = page.querySelector('[data-vae-effective]');
  if (effBox) effBox.innerHTML = effectiveVaeHtml();
  const hasCustom = !!String(form.vae_path ?? '').trim();
  const hasGlobal = !!globalVaePath();
  const showBuiltin = !hasCustom && hasGlobal;
  if (!showBuiltin) form.vae_builtin = false;
  const wrap = page.querySelector('[data-vae-builtin-row]');
  if (wrap) wrap.hidden = !showBuiltin;
  const check = page.querySelector('[data-vae-builtin]');
  if (check) {
    check.disabled = !showBuiltin;
    check.checked = showBuiltin && !!form.vae_builtin;
  }
  const clearBtn = page.querySelector('[data-act="clear-vae"]');
  if (clearBtn) clearBtn.disabled = !hasCustom;
}

function syncAll(P) {
  const page = P.page;
  page.querySelectorAll('textarea[data-f], input[data-f]').forEach((el) => {
    const key = el.dataset.f;
    el.value = form[key] ?? '';
    el.classList.remove('is-invalid');
  });
  page.querySelectorAll('[data-range]').forEach((el) => {
    const key = el.dataset.range;
    const min = Number(el.min), max = Number(el.max);
    const v = rangeValue(form[key], key === 'cfg' ? 7 : 20, min, max);
    el.value = String(v);
    setRangeFill(el);
  });
  page.querySelectorAll('.switch[data-f]').forEach((el) => {
    const key = el.dataset.f;
    if (key === 'allow_upscale') { updateUpscaleState(P); return; }
    setSwitch(el, !!form[key]);
  });
  updateUpscaleState(P);
  P.selects.sampler?.setValue(form.sampler, { silent: true });
  P.selects.scheduler?.setValue(form.scheduler, { silent: true });
  P.selects.backend?.setValue(form.backend, { silent: true });
  P.selects.vae_decode?.setValue(VAE_DECODE_MODES.includes(form.vae_decode) ? form.vae_decode : 'auto', { silent: true });
  P.selects.model?.setValue(pickedGenModelId, { silent: true });
  renderLoraList(P);
  updateVaeState(P);
  updateCounters(P);
  updateAutoGrow(P);
  updateSummaries(page);
  updateGenerateButton(P);
}

function refreshModelSelect(P) {
  const models = readyModels();
  if (pickedGenModelId && !models.some((m) => m.id === pickedGenModelId)) pickedGenModelId = '';
  P.selects.model?.setOptions(modelOptions(), pickedGenModelId);
}

function modelOptions() {
  const s = getState().settings || {};
  const models = readyModels();
  const def = models.find((m) => m.id === s.default_model_id);
  const opts = [{
    value: '',
    label: t('studio.model.default'),
    hint: models.length ? (def ? (def.file_name || def.id) : t('studio.model.defaultHint')) : t('studio.model.empty'),
  }];
  for (const m of models) {
    const hint = [m.family, m.size_bytes ? fmtBytes(m.size_bytes) : ''].filter(Boolean).join(' · ');
    opts.push({ value: m.id, label: m.file_name || m.id, hint: hint || m.id });
  }
  return opts;
}

/* ==========================================================================
   Preview & stage updates
   ========================================================================== */

function recordForJob(job, history) {
  if (!job) return null;
  const list = history || [];
  return list.find((r) => r && (r.job_id === job.id || (job.history_id && r.id === job.history_id)))
    || list.find((r) => r && r.image_path && job.image_path && r.image_path === job.image_path)
    || null;
}

function attachStageHandlers(P) {
  const img = P.refs.stage.querySelector('#st-stage-img');
  if (!img) return;
  img.addEventListener('error', () => {
    if (!preview || !preview.path) return;
    stageBrokenFor = preview.path;
    renderStage(P);
  });
}

function renderStage(P) {
  P.refs.stage.innerHTML = stageHtml();
  attachStageHandlers(P);
  P.stageSig = stageKey();
}

function updatePreviewDependent(P) {
  const { active } = activeProgress();
  P.refs.caption.innerHTML = active ? '' : captionHtml();
  P.refs.actions.innerHTML = active ? '' : actionBarHtml();
  P.previewSig = `${preview && preview.path ? preview.path : ''}|${active ? active.id : ''}`;
}

function setPreview(P, path, record) {
  if (!path) return;
  if (!preview || preview.path !== path) stageBrokenFor = null;
  preview = { path, record: record || null };
  renderStage(P);
  updatePreviewDependent(P);
}

function updateLive(P) {
  const { active } = activeProgress();
  // stage live bits (only when the mode itself didn't change)
  if (P.stageSig === stageKey()) {
    const pill = P.refs.stage.querySelector('[data-pill="text"]');
    if (pill && active) {
      const info = jobProgress(active);
      pill.textContent = info.determinate ? t('studio.stage.stepPill', { step: info.step, total: info.total }) : t('studio.stage.activeBadge');
    }
    const gen = P.refs.stage.querySelector('.studio-gen');
    if (gen && active) {
      const info = jobProgress(active);
      gen.classList.toggle('is-paused', info.paused);
      const gLabel = gen.querySelector('[data-gen="label"]');
      const gElapsed = gen.querySelector('[data-gen="elapsed"]');
      const gEta = gen.querySelector('[data-gen="eta"]');
      const gDot = gen.querySelector('[data-gen="dot"]');
      const gBar = gen.querySelector('[data-gen="bar"]');
      const gPaused = gen.querySelector('[data-gen="paused"]');
      const gPausedWhere = gen.querySelector('[data-gen="paused-where"]');
      const gPausedWaits = gen.querySelector('[data-gen="paused-waits"]');
      const gContinueTitle = gen.querySelector('[data-act="continue-anyway"]');
      if (gLabel) gLabel.textContent = info.label;
      if (gElapsed) gElapsed.textContent = t('studio.stage.elapsed', { time: fmtDuration(info.elapsedMs) });
      if (gEta) {
        gEta.hidden = info.etaMs == null;
        gEta.textContent = info.etaMs != null ? t('studio.stage.eta', { time: fmtDuration(info.etaMs) }) : '';
      }
      if (gDot) gDot.hidden = info.etaMs == null;
      if (gBar) {
        gBar.style.width = `${info.pct.toFixed(1)}%`;
        gBar.parentElement.classList.toggle('bar-indeterminate', !info.determinate);
      }
      if (gPaused) gPaused.hidden = !info.paused;
      if (gPausedWhere) gPausedWhere.textContent = info.paused ? info.pausedWhere : '';
      if (gPausedWaits) {
        gPausedWaits.textContent = info.paused && info.waitText
          ? t('studio.stage.waitingFor', { reasons: info.waitText })
          : '';
      }
      if (gContinueTitle) gContinueTitle.title = t('studio.stage.continueHint');
    }
  }
}

/* ==========================================================================
   Preview actions: apply / save / copy / folder / details / fullscreen
   ========================================================================== */

function trackOverlay(P, handle) {
  if (handle) P.overlays.push(handle);
  return handle;
}

function closeOverlays(P) {
  for (const h of P.overlays.splice(0)) {
    try { if (h && h.isOpen) h.close(); } catch { /* ignore */ }
  }
}

async function copyPromptText(text) {
  const value = String(text || '').trim();
  if (!value) {
    ui.toast.info(t('studio.toast.nothingToCopy'));
    return;
  }
  await ui.copyTextToClipboard(value, t('common.action.copied'));
}

function openPreviewFolder() {
  if (!preview || !preview.path) return;
  ui.openFolderWithToast(preview.path, true);
}

function detailsHtml(rec, path) {
  const lang = getLang();
  const blocks = [];
  if (rec) {
    blocks.push(`
      <div class="studio-detail-block">
        <div class="section-label">${esc(t('studio.details.prompt'))}</div>
        <p class="studio-detail-prompt selectable">${esc(rec.prompt || t('studio.details.noPrompt'))}</p>
      </div>`);
    if (rec.negative_prompt) {
      blocks.push(`
        <div class="studio-detail-block">
          <div class="section-label">${esc(t('studio.details.negative'))}</div>
          <p class="studio-detail-prompt selectable">${esc(rec.negative_prompt)}</p>
        </div>`);
    }
    const be = rec.backend && rec.backend !== 'auto' ? backendLabel(rec.backend) : '';
    const dev = rec.device && rec.device !== 'auto' && String(rec.device).toLowerCase() !== String(rec.backend || '').toLowerCase() ? rec.device : '';
    const rows = [
      ['meta.model', rec.model_name || '—'],
      ['meta.size', rec.width && rec.height ? `${rec.width} × ${rec.height}` : '—'],
      ['meta.steps', rec.steps ? String(rec.steps) : '—'],
      ['meta.cfg', rec.cfg_scale !== null && rec.cfg_scale !== undefined && rec.cfg_scale !== '' ? Number(rec.cfg_scale).toFixed(1) : '—'],
      ['meta.sampler', rec.sampler ? samplerLabel(rec.sampler) : '—'],
      ['meta.seed', rec.seed !== null && rec.seed !== undefined && rec.seed !== '' ? String(rec.seed) : '—'],
      ['meta.backend', [be, dev].filter(Boolean).join(' · ') || '—'],
      ['meta.duration', rec.duration_ms ? fmtDuration(rec.duration_ms) : '—'],
      ['meta.created', rec.created_at ? fmtDateTime(rec.created_at, lang) : '—'],
    ];
    blocks.push(`<dl class="studio-detail-grid">${rows.map(([k, v]) => `<div class="studio-detail-cell"><dt>${esc(t('studio.' + k))}</dt><dd>${esc(v)}</dd></div>`).join('')}</dl>`);
  } else {
    blocks.push(`<div class="callout">${icon('info', 15)}<span>${esc(t('studio.details.noRecord'))}</span></div>`);
  }
  blocks.push(`
    <div class="studio-detail-file">
      <div class="section-label">${esc(t('studio.details.file'))}</div>
      <div class="studio-detail-path">
        <code class="studio-detail-path-text selectable" title="${esc(path)}">${esc(path)}</code>
        <button type="button" class="btn btn-ghost btn-sm" data-details="copy-path">${icon('copy', 14)}<span>${esc(t('studio.details.copyPath'))}</span></button>
      </div>
    </div>`);
  return blocks.join('');
}

function openDetails(P) {
  if (!preview || !preview.path) return;
  const path = preview.path;
  const rec = preview.record;
  const lang = getLang();
  const subtitle = rec
    ? [rec.model_name, rec.created_at ? fmtDateTime(rec.created_at, lang) : ''].filter(Boolean).join(' · ')
    : basename(path);
  const modal = ui.showModal({
    title: t('studio.details.title'),
    subtitle,
    size: 'lg',
    className: 'studio-details-modal',
    body: detailsHtml(rec, path),
    footer: `
      <button type="button" class="btn btn-ghost left" data-details="close">${esc(t('studio.fs.close'))}</button>
      <button type="button" class="btn btn-ghost" data-details="folder">${icon('folder-open', 15)}<span>${esc(t('studio.action.folder'))}</span></button>
      <button type="button" class="btn btn-secondary" data-details="copy-prompt">${icon('clipboard', 15)}<span>${esc(t('studio.action.copyPrompt'))}</span></button>
      <button type="button" class="btn btn-secondary" data-details="save">${icon('download', 15)}<span>${esc(t('studio.action.save'))}</span></button>
      <button type="button" class="btn btn-secondary" data-details="apply-lock" title="${esc(t('studio.action.applyLockTitle'))}">${icon('lock', 15)}<span>${esc(t('studio.action.applyLock'))}</span></button>
      <button type="button" class="btn btn-primary" data-details="apply">${icon('monitor', 15)}<span>${esc(t('studio.action.apply'))}</span></button>`,
    onMount(handle) {
      const onClick = (ev) => {
        const btn = ev.target.closest('[data-details]');
        if (!btn) return;
        const kind = btn.dataset.details;
        if (kind === 'close') handle.close();
        else if (kind === 'folder') openPreviewFolder();
        else if (kind === 'copy-prompt') copyPromptText(rec ? rec.prompt : form.prompt);
        else if (kind === 'copy-path') ui.copyTextToClipboard(path, t('studio.details.pathCopied'));
        else if (kind === 'save') ui.saveImageWithDialog(path, ui.suggestedImageName(path));
        else if (kind === 'apply') actions.applyWallpaper(path);
        else if (kind === 'apply-lock') actions.applyWallpaper(path, 'lock');
      };
      handle.foot.addEventListener('click', onClick);
      handle.body.addEventListener('click', onClick);
    },
  });
  trackOverlay(P, modal);
}

function openFullscreen(P) {
  if (!preview || !preview.path) return;
  const path = preview.path;
  const rec = preview.record;
  const lang = getLang();
  const subtitle = rec
    ? [rec.model_name, rec.created_at ? fmtDateTime(rec.created_at, lang) : ''].filter(Boolean).join(' · ')
    : '';
  const modal = ui.showModal({
    title: basename(path),
    subtitle,
    size: 'xl',
    className: 'studio-fs-layer',
    body: `<div class="studio-fs-stage"><img class="studio-fs-img" src="${imageUrl(path)}" alt="${esc(rec && rec.prompt ? rec.prompt : t('studio.stage.aria'))}" draggable="false"></div>`,
    footer: `
      <button type="button" class="btn btn-primary" data-fs="apply">${icon('monitor', 16)}<span>${esc(t('studio.fs.apply'))}</span></button>
      <button type="button" class="btn btn-secondary" data-fs="apply-lock" title="${esc(t('studio.action.applyLockTitle'))}">${icon('lock', 16)}<span>${esc(t('studio.fs.applyLock'))}</span></button>
      <button type="button" class="btn btn-secondary" data-fs="save">${icon('download', 16)}<span>${esc(t('studio.fs.save'))}</span></button>
      <span class="studio-fs-hint">${esc(t('studio.fs.hint'))}</span>
      <button type="button" class="btn btn-ghost" data-fs="close">${esc(t('studio.fs.close'))}</button>`,
    onMount(handle) {
      const img = handle.body.querySelector('.studio-fs-img');
      if (img) {
        img.addEventListener('error', () => {
          handle.body.innerHTML = `
            <div class="studio-fs-missing">
              ${icon('triangle-alert', 30)}
              <div class="bar-title">${esc(t('studio.stage.missing'))}</div>
              <p class="muted">${esc(t('studio.stage.missingHint'))}</p>
            </div>`;
        });
      }
      const onClick = (ev) => {
        const btn = ev.target.closest('[data-fs]');
        if (!btn) return;
        const kind = btn.dataset.fs;
        if (kind === 'close') handle.close();
        else if (kind === 'apply') actions.applyWallpaper(path);
        else if (kind === 'apply-lock') actions.applyWallpaper(path, 'lock');
        else if (kind === 'save') ui.saveImageWithDialog(path, ui.suggestedImageName(path));
      };
      handle.foot.addEventListener('click', onClick);
    },
  });
  trackOverlay(P, modal);
}

function handleTool(tool, P) {
  if (!preview || !preview.path) return;
  if (tool === 'fullscreen') openFullscreen(P);
  else if (tool === 'details') openDetails(P);
  else if (tool === 'folder') openPreviewFolder();
}

function handlePreviewAction(kind) {
  if (!preview || !preview.path) return;
  const path = preview.path;
  if (kind === 'apply') actions.applyWallpaper(path);
  else if (kind === 'apply-lock') actions.applyWallpaper(path, 'lock');
  else if (kind === 'save') ui.saveImageWithDialog(path, ui.suggestedImageName(path));
  else if (kind === 'copy-image') ui.copyImageWithToast(path);
  else if (kind === 'copy-prompt') copyPromptText(preview.record ? preview.record.prompt : form.prompt);
  else if (kind === 'folder') openPreviewFolder();
}

/* ==========================================================================
   Validation & generation
   ========================================================================== */

function truncateText(s, n) {
  const t0 = String(s ?? '').replace(/\s+/g, ' ').trim();
  return t0.length > n ? `${t0.slice(0, n - 1)}…` : t0;
}

function hideValidation(P) {
  const box = P.refs.validation;
  if (!box) return;
  if (box.hidden && !box.innerHTML) return;
  box.hidden = true;
  box.innerHTML = '';
  P.page.querySelectorAll('.is-invalid').forEach((el) => el.classList.remove('is-invalid'));
}

function showValidation(P, errors, focusField) {
  const box = P.refs.validation;
  if (!box) return;
  P.page.querySelectorAll('.is-invalid').forEach((el) => el.classList.remove('is-invalid'));
  if (!errors.length) {
    box.hidden = true;
    box.innerHTML = '';
    return;
  }
  box.innerHTML = `
    <div class="callout callout-danger">
      ${icon('circle-alert', 17)}
      <div class="studio-validation-body">
        <div class="studio-validation-title">${esc(t('studio.validation.title'))}</div>
        <ul class="studio-validation-list">${errors.map((e) => `<li>${esc(e.msg)}</li>`).join('')}</ul>
      </div>
    </div>`;
  box.hidden = false;
  const seen = new Set();
  for (const e of errors) {
    if (!e.field || seen.has(e.field)) continue;
    seen.add(e.field);
    P.page.querySelectorAll(`[data-f="${e.field}"], [data-range="${e.field}"], [data-lora-weight="${e.field}"]`).forEach((el) => el.classList.add('is-invalid'));
  }
  if (focusField) {
    const el = P.page.querySelector(`[data-f="${focusField}"]`);
    if (el && typeof el.focus === 'function') {
      try { el.focus({ preventScroll: false }); } catch { /* ignore */ }
    } else if (typeof box.scrollIntoView === 'function') {
      try { box.scrollIntoView({ block: 'nearest' }); } catch { /* ignore */ }
    }
  }
}

function validateForm() {
  const errors = [];
  const add = (field, msg) => errors.push({ field, msg });
  const prompt = String(form.prompt ?? '').trim();
  const negative = String(form.negative_prompt ?? '').trim();

  if (!prompt) add('prompt', t('studio.validation.promptEmpty'));
  if (byteLen(prompt) > MAX_PROMPT_BYTES) add('prompt', t('studio.validation.promptLong'));
  if (byteLen(negative) > MAX_PROMPT_BYTES) add('negative_prompt', t('studio.validation.negativeLong'));

  const w = parseIntStrict(String(form.width ?? '').trim());
  const h = parseIntStrict(String(form.height ?? '').trim());
  const wOk = Number.isSafeInteger(w) && w >= MIN_SIDE && w <= MAX_SIDE;
  const hOk = Number.isSafeInteger(h) && h >= MIN_SIDE && h <= MAX_SIDE;
  if (!wOk) add('width', t('studio.validation.width'));
  if (!hOk) add('height', t('studio.validation.height'));
  if (wOk && hOk) {
    if (w % 8 !== 0 || h % 8 !== 0) add('width', t('studio.validation.multiple'));
    else if (w * h > MAX_AREA) add('width', t('studio.validation.area', { w: fmtNumber(w), h: fmtNumber(h) }));
  }

  const steps = parseIntStrict(String(form.steps ?? '').trim());
  const stepsOk = Number.isSafeInteger(steps) && steps >= 1 && steps <= MAX_STEPS;
  if (!stepsOk) add('steps', t('studio.validation.steps'));

  const cfg = parseNum(String(form.cfg ?? '').trim());
  const cfgOk = Number.isFinite(cfg) && cfg >= 0 && cfg <= MAX_CFG;
  if (!cfgOk) add('cfg', t('studio.validation.cfg'));

  const seedText = String(form.seed ?? '').trim();
  let seed = -1;
  if (seedText !== '') {
    if (!/^-?\d+$/.test(seedText)) add('seed', t('studio.validation.seed'));
    else {
      seed = Number(seedText);
      if (!Number.isSafeInteger(seed) || seed < -1) add('seed', t('studio.validation.seed'));
    }
  }

  if (!SAMPLERS.includes(form.sampler)) add('sampler', t('studio.validation.sampler'));
  if (!SCHEDULERS.includes(form.scheduler)) add('scheduler', t('studio.validation.scheduler'));
  if (!BACKENDS.includes(form.backend)) add('backend', t('studio.validation.backend'));

  if (!VAE_DECODE_MODES.includes(form.vae_decode)) add('vae_decode', t('studio.validation.vaeDecode'));
  const vaeRaw = String(form.vae_path ?? '').trim();
  if (vaeRaw.includes('\0') || vaeRaw.length > MAX_VAE_PATH) add('vae_path', t('studio.validation.vaePath'));

  if (!readyModels().length) add('model', t('studio.validation.noModel'));

  const lib = loraLibrary();
  const loras = [];
  for (const entry of form.loras) {
    if (!entry.enabled) continue;
    if (!lib.some((l) => l.id === entry.lora_id)) continue;
    const wt = String(entry.weight ?? '').trim();
    const weight = wt === '' ? 1 : parseNum(wt);
    if (!Number.isFinite(weight) || weight < -MAX_LORA_WEIGHT || weight > MAX_LORA_WEIGHT) {
      add(entry.lora_id, t('studio.validation.loraWeight'));
      continue;
    }
    loras.push({ lora_id: entry.lora_id, path: '', weight });
  }
  if (loras.length > MAX_LORAS) add('lora', t('studio.validation.loraLimit'));

  const settings = getState().settings || {};
  // null = follow the Settings VAE path (or the model's built-in VAE when
  // Settings is empty); '' = explicitly use the model's built-in VAE; a path =
  // per-generation override. Never send an empty string as a custom file path.
  let vaePath = null;
  if (vaeRaw) vaePath = vaeRaw;
  else if (form.vae_builtin) vaePath = '';
  const params = {
    prompt,
    negative_prompt: negative,
    model_id: pickedGenModelId || '',
    width: Math.trunc(w),
    height: Math.trunc(h),
    steps: Math.trunc(steps),
    cfg_scale: cfg,
    seed,
    sampler: form.sampler || 'auto',
    scheduler: form.scheduler || 'auto',
    backend: form.backend && form.backend !== 'auto' ? form.backend : null,
    device: null,
    quiet: !!form.quiet,
    auto_apply: !!settings.apply_after_manual,
    wallpaper_target: wallpaperTargetDefault(),
    source: 'manual',
    schedule_id: null,
    loras,
    use_model_loras: false,
    vae_path: vaePath,
    vae_decode: VAE_DECODE_MODES.includes(form.vae_decode) ? form.vae_decode : 'auto',
    fit_to_desktop: !!form.fit_desktop,
    allow_upscale: !!(form.fit_desktop && form.allow_upscale),
    target_width: 0,
    target_height: 0,
  };
  return { errors, params };
}

async function submitGenerate(P) {
  if (submitting) return;
  normalizeSeedEntry(P);
  const { errors, params } = validateForm();
  if (errors.length) {
    showValidation(P, errors, errors[0].field);
    return;
  }
  hideValidation(P);
  submitting = true;
  updateGenerateButton(P);
  P.selects.model?.setDisabled(true);
  try {
    await api.request({ cmd: 'GENERATE_IMAGE', params, priority: 0 }, 30000);
    ui.toast.info(t('studio.toast.queued'), { detail: truncateText(params.prompt, 140) });
    actions.forceTick();
    actions.finishFirstRun().catch(() => {});
  } catch (err) {
    const msg = api.humanError(err);
    showValidation(P, [{ msg }]);
    ui.toast.error(t('studio.toast.failed'), { detail: msg });
  } finally {
    submitting = false;
    if (P.page && document.body.contains(P.page)) {
      updateGenerateButton(P);
      P.selects.model?.setDisabled(false);
    }
  }
}

async function cancelJob() {
  cancelRequestedAt = Date.now();
  try { await actions.cancelActiveJob(); } catch { /* actions already reports */ }
}

async function continuePausedJob(btn) {
  if (!(btn instanceof HTMLElement)) return;
  if (btn.disabled || btn.getAttribute('aria-busy') === 'true') return;
  const { active } = activeProgress();
  btn.setAttribute('aria-busy', 'true');
  btn.disabled = true;
  try {
    const ok = await actions.continueJobAnyway(active ? active.id : '');
    if (ok) ui.toast.info(t('studio.toast.continueRequested'));
  } finally {
    if (btn.isConnected) {
      btn.removeAttribute('aria-busy');
      btn.disabled = false;
    }
  }
}

/* ==========================================================================
   Field interactions
   ========================================================================== */

function handleSwitch(el, P) {
  const key = el.dataset.f;
  if (key === 'allow_upscale' && !form.fit_desktop) return;
  const next = toggleSwitch(el);
  if (key === 'allow_upscale') {
    form.allow_upscale = next;
    updateUpscaleState(P);
  } else {
    form[key] = next;
    if (key === 'fit_desktop') updateUpscaleState(P);
  }
  updateSummaries(P.page);
  hideValidation(P);
}

function toggleSection(btn, P) {
  const id = btn.dataset.sec;
  sections[id] = !sections[id];
  persistSession('studioSections', sections);
  const sec = btn.closest('.studio-sec');
  if (!sec) return;
  sec.classList.toggle('is-open', !!sections[id]);
  btn.setAttribute('aria-expanded', String(!!sections[id]));
  const body = sec.querySelector('.studio-sec-body');
  if (body) body.hidden = !sections[id];
}

function toggleInspector(P) {
  const next = !(prefs.studioInspector !== false);
  savePrefs({ studioInspector: next });
  P.refs.grid.classList.toggle('is-side-hidden', !next);
  P.refs.aside.hidden = !next;
  P.refs.toggleParams.setAttribute('aria-pressed', String(next));
}

function toggleNegative(P) {
  sections.negative = !sections.negative;
  persistSession('studioSections', sections);
  const wrap = P.page.querySelector('.studio-neg');
  if (!wrap) return;
  wrap.classList.toggle('is-open', !!sections.negative);
  const btn = wrap.querySelector('.studio-neg-toggle');
  if (btn) btn.setAttribute('aria-expanded', String(!!sections.negative));
  const body = wrap.querySelector('.studio-neg-body');
  if (body) body.hidden = !sections.negative;
  updateCounters(P);
  if (sections.negative) {
    updateAutoGrow(P);
    if (P.refs.negative) P.refs.negative.focus();
  }
}

function clearPrompt(P) {
  form.prompt = '';
  form.negative_prompt = '';
  if (P.refs.prompt) { P.refs.prompt.value = ''; P.refs.prompt.classList.remove('is-invalid'); P.refs.prompt.focus(); }
  if (P.refs.negative) { P.refs.negative.value = ''; P.refs.negative.classList.remove('is-invalid'); }
  updateCounters(P);
  updateAutoGrow(P);
  hideValidation(P);
}

function swapDims(P) {
  const w = form.width;
  form.width = form.height;
  form.height = w;
  const wi = P.page.querySelector('[data-f="width"]');
  const hi = P.page.querySelector('[data-f="height"]');
  if (wi) { wi.value = form.width; wi.classList.remove('is-invalid'); }
  if (hi) { hi.value = form.height; hi.classList.remove('is-invalid'); }
  updateSummaries(P.page);
  hideValidation(P);
}

function applyPreset(id, P) {
  const p = SIZE_PRESETS.find((x) => x.id === id);
  let target = p ? presetTarget(p) : null;
  if (p && p.desktop && !target) {
    ui.toast.info(t('studio.size.desktopMissing'));
    return;
  }
  if (!target) return;
  target = { w: Math.min(MAX_SIDE, Math.max(MIN_SIDE, target.w)), h: Math.min(MAX_SIDE, Math.max(MIN_SIDE, target.h)) };
  form.width = String(target.w);
  form.height = String(target.h);
  const wi = P.page.querySelector('[data-f="width"]');
  const hi = P.page.querySelector('[data-f="height"]');
  if (wi) { wi.value = form.width; wi.classList.remove('is-invalid'); }
  if (hi) { hi.value = form.height; hi.classList.remove('is-invalid'); }
  updateSummaries(P.page);
  hideValidation(P);
}

function setSeedMinusOne(P) {
  form.seed = '';
  const input = P.page.querySelector('[data-f="seed"]');
  if (input) { input.value = ''; input.classList.remove('is-invalid'); }
  updateSummaries(P.page);
  hideValidation(P);
}

// Typed -1 becomes an empty field (= random) on blur/submit; other text is left for validation.
function normalizeSeedEntry(P) {
  if (!form) return;
  const norm = seedFieldText(form.seed);
  if (norm !== form.seed) form.seed = norm;
  const input = P && P.page ? P.page.querySelector('[data-f="seed"]') : null;
  if (input && input.value !== norm) {
    input.value = norm;
    input.classList.remove('is-invalid');
  }
  if (P && P.page) updateSummaries(P.page);
}

function applySettingsChange(P, s) {
  const prevModel = lastDefaultModelId;
  lastDefaultModelId = s.default_model_id ?? null;
  if (prevModel !== lastDefaultModelId) pickedGenModelId = '';
  const next = stateDefaults(s, getState().monitors);
  const prev = lastDefaults;
  let changed = false;
  if (!prev) {
    changed = true;
    for (const k of Object.keys(next)) if (k !== 'loras') form[k] = next[k];
  } else {
    for (const k of Object.keys(next)) {
      if (k === 'loras') continue;
      if (prev[k] !== next[k]) {
        form[k] = next[k];
        changed = true;
      }
    }
  }
  lastDefaults = next;
  // LoRA picks survive unrelated settings edits: only re-apply when the inherited set actually changed.
  const lorasChanged = syncInheritedLoras();
  if (changed) syncAll(P);
  else {
    refreshModelSelect(P);
    if (lorasChanged) renderLoraList(P);
    updateVaeState(P);
    updateSummaries(P.page);
  }
  hideValidation(P);
}

function applyDraft(d) {
  const models = readyModels();
  const wanted = String(d.model_id || '');
  let ok = true;
  if (wanted && models.some((m) => m.id === wanted)) pickedGenModelId = wanted;
  else { pickedGenModelId = ''; ok = !wanted; }
  form.prompt = String(d.prompt ?? '');
  form.negative_prompt = String(d.negative_prompt ?? '');
  if (Number(d.width) > 0) form.width = String(Math.trunc(Number(d.width)));
  if (Number(d.height) > 0) form.height = String(Math.trunc(Number(d.height)));
  if (Number(d.steps) > 0) form.steps = String(Math.trunc(Number(d.steps)));
  if (d.cfg_scale !== null && d.cfg_scale !== undefined && Number.isFinite(Number(d.cfg_scale))) form.cfg = cfgText(Number(d.cfg_scale));
  form.seed = seedFieldText(d.seed);
  if (SAMPLERS.includes(d.sampler)) form.sampler = d.sampler;
  if (SCHEDULERS.includes(d.scheduler)) form.scheduler = d.scheduler;
  if (d.backend !== undefined && d.backend !== null) {
    const be = String(d.backend || 'auto').trim() || 'auto';
    if (BACKENDS.includes(be)) form.backend = be;
  }
  if (typeof d.quiet === 'boolean') form.quiet = d.quiet;
  if (typeof d.fit_desktop === 'boolean') form.fit_desktop = d.fit_desktop;
  if (typeof d.allow_upscale === 'boolean') form.allow_upscale = d.allow_upscale;
  if (Object.prototype.hasOwnProperty.call(d, 'vae_path')) {
    if (typeof d.vae_path === 'string') {
      const v = d.vae_path.trim();
      form.vae_path = v;
      if (v) form.vae_builtin = false;
      else if (typeof d.vae_builtin === 'boolean') form.vae_builtin = d.vae_builtin;
      else form.vae_builtin = true; // explicit empty string = model built-in VAE
    } else if (d.vae_path === null) {
      form.vae_path = '';
      form.vae_builtin = false;
    }
  }
  if (typeof d.vae_builtin === 'boolean' && !String(form.vae_path ?? '').trim()) {
    form.vae_builtin = d.vae_builtin;
  }
  if (VAE_DECODE_MODES.includes(d.vae_decode)) form.vae_decode = d.vae_decode;
  if (form.negative_prompt && !sections.negative) {
    sections.negative = true;
    persistSession('studioSections', sections);
  }
  // The model from history may carry different bound LoRAs.
  applyModelInheritance();
  // A draft with an explicit loras array overrides the inherited selection:
  // bound LoRAs present in the draft are enabled with their weights, the rest disabled.
  if (Array.isArray(d.loras)) {
    const draftLoras = sanitizeLoras(d.loras);
    const bound = modelLorasFor(effectiveModelId());
    form.loras = bound.map((b) => {
      const sel = draftLoras.find((l) => l.lora_id === b.lora_id);
      return sel
        ? { lora_id: b.lora_id, weight: fmtWeight(sel.weight), enabled: true, source: 'model' }
        : { lora_id: b.lora_id, weight: fmtWeight(b.weight), enabled: false, source: 'model' };
    });
  }
  return ok ? 'studio.toast.draft' : 'studio.toast.draftModel';
}

async function browseVae(P) {
  let picked;
  try {
    picked = await api.pickFile('vae', false, t('studio.vae.pickTitle'));
  } catch (err) {
    ui.toast.error(t('studio.vae.pickFailed'), { detail: api.humanError(err) });
    return;
  }
  const path = Array.isArray(picked) ? picked[0] : (picked || '');
  if (!path || !P.page || !document.body.contains(P.page)) return;
  form.vae_path = path;
  form.vae_builtin = false;
  const input = P.page.querySelector('[data-f="vae_path"]');
  if (input) { input.value = path; input.classList.remove('is-invalid'); }
  updateVaeState(P);
  updateSummaries(P.page);
  hideValidation(P);
}

function clearVae(P) {
  form.vae_path = '';
  form.vae_builtin = false;
  const input = P.page.querySelector('[data-f="vae_path"]');
  if (input) { input.value = ''; input.classList.remove('is-invalid'); }
  updateVaeState(P);
  updateSummaries(P.page);
  hideValidation(P);
}

function handleAction(kind, act, P) {
  switch (kind) {
    case 'images-folder': ui.openFolderWithToast(getState().imagesDir || (getState().boot && getState().boot.imagesDir) || ''); break;
    case 'toggle-params': toggleInspector(P); break;
    case 'generate': submitGenerate(P); break;
    case 'cancel': cancelJob(); break;
    case 'continue-anyway': continuePausedJob(act); break;
    case 'toggle-neg': toggleNegative(P); break;
    case 'clear-prompt': clearPrompt(P); break;
    case 'swap': swapDims(P); break;
    case 'preset': applyPreset(act.dataset.preset, P); break;
    case 'random-seed': setSeedMinusOne(P); break;
    case 'reset': resetToDefaults(P); break;
    case 'toggle-sec': toggleSection(act, P); break;
    case 'open-models': navigate('settings', { tab: 'models' }); break;
    case 'open-loras': navigate('settings', { tab: 'loras' }); break;
    case 'browse-vae': browseVae(P); break;
    case 'clear-vae': clearVae(P); break;
    case 'apply': case 'apply-lock': case 'save': case 'copy-image': case 'copy-prompt': case 'folder': handlePreviewAction(kind); break;
    case 'details': openDetails(P); break;
    default: break;
  }
}

function resetToDefaults(P) {
  const s = getState().settings;
  if (!s) return;
  lastDefaults = stateDefaults(s, getState().monitors);
  form = { ...lastDefaults, loras: [] };
  pickedGenModelId = '';
  lastDefaultModelId = s.default_model_id ?? null;
  applyModelInheritance();
  hideValidation(P);
  syncAll(P);
  updateLive(P);
  syncStage(P);
  ui.toast.info(t('studio.toast.reset'));
}

function mountSelects(P) {
  const page = P.page;
  P.selects.model = createSelect({
    options: modelOptions(),
    value: pickedGenModelId,
    searchable: true,
    searchPlaceholder: t('studio.model.search'),
    emptyText: t('studio.model.empty'),
    ariaLabel: t('studio.model.label'),
    className: 'studio-model-select',
    onChange: (v) => {
      pickedGenModelId = v || '';
      if (syncInheritedLoras()) {
        renderLoraList(P);
        updateSummaries(page);
      }
      hideValidation(P);
    },
  });
  page.querySelector('[data-select="model"]').appendChild(P.selects.model.el);

  const make = (key, list, ariaLabel, iconFor) => {
    const sel = createSelect({
      options: list.map((v) => {
        const opt = { value: v, label: v === 'auto' ? tc('status.auto') : (NICE[v] || v) };
        const ic = iconFor ? iconFor(v) : '';
        if (ic) opt.icon = ic;
        return opt;
      }),
      value: list.includes(form[key]) ? form[key] : 'auto',
      searchable: false,
      ariaLabel,
      onChange: (v) => {
        form[key] = v;
        updateSummaries(page);
        hideValidation(P);
      },
    });
    const slot = page.querySelector(`[data-select="${key}"]`);
    if (slot) slot.appendChild(sel.el);
    P.selects[key] = sel;
  };
  make('sampler', SAMPLERS, t('studio.sampler.sampler'));
  make('scheduler', SCHEDULERS, t('studio.sampler.scheduler'));
  make('backend', BACKENDS, t('studio.engine.backend'), (v) => BACKEND_ICONS[v] || '');
  const vaeDecode = createSelect({
    options: VAE_DECODE_MODES.map((v) => ({ value: v, label: vaeDecodeLabel(v) })),
    value: VAE_DECODE_MODES.includes(form.vae_decode) ? form.vae_decode : 'auto',
    searchable: false,
    ariaLabel: t('studio.vae.decode'),
    onChange: (v) => {
      form.vae_decode = v;
      updateSummaries(page);
      hideValidation(P);
    },
  });
  const vaeSlot = page.querySelector('[data-select="vae_decode"]');
  if (vaeSlot) vaeSlot.appendChild(vaeDecode.el);
  P.selects.vae_decode = vaeDecode;
}

function syncStage(P) {
  const key = stageKey();
  if (key !== P.stageSig) renderStage(P);
  const { active } = activeProgress();
  const sig = `${preview && preview.path ? preview.path : ''}|${active ? active.id : ''}`;
  if (sig !== P.previewSig) updatePreviewDependent(P);
}

function initPreview(P) {
  const st = getState();
  const lc = st.status && st.status.last_completed_job;
  if (lc && lc.id && lc.id !== lastCompletedHandled) {
    lastCompletedHandled = lc.id;
    const rec = recordForJob(lc, st.history || []);
    const path = (rec && rec.image_path) || lc.image_path || '';
    preview = path ? { path, record: rec } : preview;
  } else if (!preview) {
    const first = (st.history || []).find((r) => r && r.image_path);
    if (first) preview = { path: first.image_path, record: first };
  }
}

function handleLoraToggle(id, checked, input, P) {
  const page = P.page;
  const row = loraLibrary().find((l) => l.id === id);
  if (!row) { input.checked = false; return; }
  if (checked) {
    if (enabledLoras().length >= MAX_LORAS) {
      input.checked = false;
      ui.toast.info(t('studio.toast.loraLimit', { count: MAX_LORAS }));
      return;
    }
    let entry = form.loras.find((x) => x.lora_id === id);
    if (!entry) {
      const bound = modelLorasFor(effectiveModelId()).find((l) => l.lora_id === id);
      entry = { lora_id: id, weight: fmtWeight(bound ? bound.weight : 1), enabled: true, source: bound ? 'model' : 'manual' };
      form.loras.push(entry);
    } else {
      entry.enabled = true;
    }
  } else {
    // Keep the entry when switching off so its weight is remembered until the model changes or Reset.
    const entry = form.loras.find((x) => x.lora_id === id);
    if (entry) entry.enabled = false;
  }
  const wrap = input.closest('.studio-lora');
  if (wrap) {
    wrap.classList.toggle('is-on', checked);
    const w = wrap.querySelector('[data-lora-weight]');
    if (w) {
      w.disabled = !checked;
      if (checked) {
        const e = form.loras.find((x) => x.lora_id === id);
        if (e) w.value = e.weight;
        w.classList.remove('is-invalid');
      }
    }
  }
  updateSummaries(page);
  hideValidation(P);
}

function focusPromptSoon(P, smooth) {
  const el = P.refs.prompt;
  if (!el) return;
  try { el.scrollIntoView({ block: 'center', behavior: smooth ? 'smooth' : 'auto' }); } catch { /* ignore */ }
  try { el.focus({ preventScroll: true }); } catch { /* ignore */ }
}

/* ==========================================================================
   Page entry
   ========================================================================== */

function mount(root, params) {
  ensureForm();
  // Models or their LoRA bindings may have changed while another page was open.
  syncInheritedLoras();
  const P = { root, page: null, refs: {}, selects: {}, overlays: [], stageSig: '', previewSig: '' };

  let draftToast = null;
  const draft = readSession('studioDraft', null);
  if (draft && typeof draft === 'object') {
    persistSession('studioDraft', null);
    draftToast = applyDraft(draft);
  }
  initPreview(P);

  root.innerHTML = pageHtml();
  const page = root.querySelector('.studio-page');
  P.page = page;
  P.refs.stage = page.querySelector('[data-slot="stage"]');
  P.refs.caption = page.querySelector('[data-slot="caption"]');
  P.refs.actions = page.querySelector('[data-slot="actions"]');
  P.refs.validation = page.querySelector('[data-slot="validation"]');
  P.refs.aside = page.querySelector('[data-slot="aside"]');
  P.refs.grid = page.querySelector('.studio-grid');
  P.refs.generate = page.querySelector('.studio-generate');
  P.refs.prompt = page.querySelector('#st-prompt');
  P.refs.negative = page.querySelector('#st-negative');
  P.refs.toggleParams = page.querySelector('.studio-params-toggle');

  mountSelects(P);
  updateVaeState(P);
  renderStage(P);
  updatePreviewDependent(P);
  updateCounters(P);
  updateUpscaleState(P);
  updateGenerateButton(P);
  requestAnimationFrame(() => {
    if (!P.page || !document.body.contains(P.page)) return;
    updateAutoGrow(P);
    if (params && params.focusPrompt) focusPromptSoon(P, true);
  });
  if (draftToast) ui.toast.info(t(draftToast));

  /* ------------------------------ listeners ------------------------------ */
  const onClick = (ev) => {
    const target = ev.target instanceof Element ? ev.target : null;
    if (!target) return;
    const sw = target.closest('.switch[data-f]');
    if (sw && page.contains(sw)) { handleSwitch(sw, P); return; }
    const tool = target.closest('[data-tool]');
    if (tool && page.contains(tool)) { handleTool(tool.dataset.tool, P); return; }
    const act = target.closest('[data-act]');
    if (act && page.contains(act)) handleAction(act.dataset.act, act, P);
  };

  const onInput = (ev) => {
    const el = ev.target;
    if (!el || !el.matches) return;
    if (el.matches('textarea[data-f], input[data-f]')) {
      const key = el.dataset.f;
      form[key] = el.value;
      el.classList.remove('is-invalid');
      if (key === 'prompt' || key === 'negative_prompt') {
        updateCounters(P);
        autoGrow(el, key === 'prompt' ? 150 : 110);
      } else if (key === 'vae_path') {
        if (el.value.trim()) form.vae_builtin = false;
        updateVaeState(P);
        updateSummaries(page);
      } else if (key === 'width' || key === 'height' || key === 'steps' || key === 'cfg' || key === 'seed') {
        updateSummaries(page);
      }
      hideValidation(P);
      return;
    }
    if (el.matches('input[data-range]')) {
      const key = el.dataset.range;
      form[key] = el.value;
      const num = page.querySelector(`input[data-f="${key}"]`);
      if (num) { num.value = el.value; num.classList.remove('is-invalid'); }
      setRangeFill(el);
      updateSummaries(page);
      hideValidation(P);
      return;
    }
    if (el.matches('[data-lora-weight]')) {
      const entry = form.loras.find((x) => x.lora_id === el.dataset.loraWeight);
      if (entry) entry.weight = el.value;
      el.classList.remove('is-invalid');
      hideValidation(P);
    }
  };

  const onChange = (ev) => {
    const el = ev.target;
    if (!el || !el.matches) return;
    if (el.matches('[data-vae-builtin]')) {
      form.vae_builtin = el.checked && !String(form.vae_path ?? '').trim();
      updateVaeState(P);
      updateSummaries(page);
      hideValidation(P);
      return;
    }
    if (el.matches('[data-lora-toggle]')) {
      handleLoraToggle(el.dataset.loraToggle, el.checked, el, P);
      return;
    }
    if (el.matches('input[data-f]')) {
      const key = el.dataset.f;
      if (key === 'cfg') {
        const n = parseNum(String(el.value).replace(',', '.'));
        if (Number.isFinite(n) && n >= 0 && n <= MAX_CFG) {
          form.cfg = n.toFixed(1);
          el.value = form.cfg;
          const range = page.querySelector('[data-range="cfg"]');
          if (range) { range.value = String(n); setRangeFill(range); }
        }
      }
      if (key === 'steps') {
        const n = parseIntStrict(String(el.value).trim());
        const range = page.querySelector('[data-range="steps"]');
        if (range && Number.isFinite(n)) { range.value = String(Math.max(1, Math.min(MAX_STEPS, n))); setRangeFill(range); }
      }
      if (key === 'seed') {
        form.seed = seedFieldText(el.value);
        if (el.value !== form.seed) el.value = form.seed;
        updateSummaries(page);
        hideValidation(P);
        return;
      }
      if (key === 'vae_path') updateVaeState(P);
      updateSummaries(page);
    }
  };

  const onKey = (ev) => {
    if (!(ev.ctrlKey || ev.metaKey) || ev.altKey || ev.shiftKey) return;
    if (ev.key !== 'Enter' && ev.code !== 'NumpadEnter') return;
    if (!document.body.contains(page)) return;
    if (document.querySelector('.modal-layer')) return;
    const tgt = ev.target instanceof Element ? ev.target : null;
    if (tgt && tgt.closest('.select')) return;
    ev.preventDefault();
    submitGenerate(P);
  };

  page.addEventListener('click', onClick);
  page.addEventListener('input', onInput);
  page.addEventListener('change', onChange);
  document.addEventListener('keydown', onKey);

  /* ------------------------------ store sync ----------------------------- */
  const onState = (state, changed) => {
    if (!P.page || !document.body.contains(P.page)) return;
    if (changed.has('settings') && state.settings) applySettingsChange(P, state.settings);
    if (changed.has('monitors')) {
      const s = state.settings;
      const desk = desktopDims(state.monitors);
      if (s && s.width === 512 && s.height === 512 && desk && form.width === '512' && form.height === '512') {
        form.width = String(desk.w);
        form.height = String(desk.h);
        if (lastDefaults) { lastDefaults.width = form.width; lastDefaults.height = form.height; }
        const wi = page.querySelector('[data-f="width"]');
        const hi = page.querySelector('[data-f="height"]');
        if (wi) wi.value = form.width;
        if (hi) hi.value = form.height;
      }
      updateSummaries(page);
    }
    if (changed.has('loras')) {
      renderLoraList(P);
      updateSummaries(page);
    }
    if (changed.has('models')) {
      refreshModelSelect(P);
      // Model bindings may have changed: re-apply inheritance only if the inherited set differs.
      if (syncInheritedLoras()) {
        renderLoraList(P);
        updateSummaries(page);
        hideValidation(P);
      }
    }
    if (changed.has('history')) {
      const hist = state.history || [];
      const first = hist.find((r) => r && r.image_path);
      if (!preview && first) {
        preview = { path: first.image_path, record: first };
        stageBrokenFor = null;
        renderStage(P);
      }
      if (preview) {
        const fresh = hist.find((r) => r && r.image_path === preview.path);
        if (fresh && fresh !== preview.record) preview.record = fresh;
      }
      updatePreviewDependent(P);
    }
    if (changed.has('devices')) {
      const slot = page.querySelector('[data-slot="devices"]');
      if (slot) slot.innerHTML = devicesHtml();
    }
    if (changed.has('status') || changed.has('jobs')) updateLive(P);
    syncStage(P);
  };

  const offState = subscribe(onState);

  const offDone = on('job:done', async (job) => {
    if (!job) return;
    if (job.id) lastCompletedHandled = job.id;
    try { await actions.refreshHistory(); } catch { /* the poller retries */ }
    if (!P.page || !document.body.contains(P.page)) return;
    let rec = recordForJob(job, getState().history || []);
    const path = (rec && rec.image_path) || job.image_path || '';
    if (!rec && path) {
      rec = (getState().history || []).find((r) => r && r.image_path === path) || null;
    }
    if (path) setPreview(P, path, rec);
    syncStage(P);
    const detail = truncateText((rec && rec.prompt) || (job.params && job.params.prompt) || '', 140);
    const be = rec && rec.backend && rec.backend !== 'auto' ? String(rec.backend).toUpperCase() : '';
    if (be) ui.toast.success(t('studio.toast.doneBackend', { backend: be }), { detail });
    else ui.toast.success(t('studio.toast.done'), { detail });
  });

  const offFailed = on('job:failed', (job) => {
    if (!job) return;
    const status = job.status;
    if (status === 'cancelled') {
      if (Date.now() - cancelRequestedAt < 15000) return;
      ui.toast.info(t('studio.toast.cancelled'), { detail: truncateText(job.params && job.params.prompt, 120) });
      return;
    }
    if (status === 'interrupted') {
      ui.toast.warning(t('studio.toast.interrupted'), { detail: job.error || '' });
      return;
    }
    ui.toast.error(t('studio.toast.failed'), { detail: job.error || tc('status.failed') });
  });

  /* -------------------------------- teardown ------------------------------ */
  function destroy() {
    page.removeEventListener('click', onClick);
    page.removeEventListener('input', onInput);
    page.removeEventListener('change', onChange);
    document.removeEventListener('keydown', onKey);
    try { offState(); } catch { /* ignore */ }
    try { offDone(); } catch { /* ignore */ }
    try { offFailed(); } catch { /* ignore */ }
    closeOverlays(P);
    for (const sel of Object.values(P.selects)) {
      try { sel.close(); sel.destroy(); } catch { /* ignore */ }
    }
    P.selects = {};
    P.page = null;
  }

  function onNavigate(np) {
    if (np && np.focusPrompt && P.page && document.body.contains(P.page)) focusPromptSoon(P, true);
  }

  return { destroy, onNavigate };
}

export default {
  icon: 'aperture',
  titleKey: 'common.nav.studio',
  mount,
};
