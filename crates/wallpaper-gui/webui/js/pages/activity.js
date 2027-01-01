// Activity — service health, generation queue and live logs.
// Everything here is derived from real store data and real IPC commands.

import * as api from '../api.js';
import * as actions from '../actions.js';
import * as ui from '../ui.js';
import { icon } from '../icons.js';
import { register, t } from '../i18n.js';
import { getState, subscribe, prefs, savePrefs, persistSession } from '../store.js';
import { createTabs } from '../components.js';
import { navigate } from '../router.js';
import {
  esc, isTerminal, statusTone, clamp, fmtDuration, fmtDurationLong, fmtUptime,
  fmtNumber, fmtPercent, fmtDateTime, fmtRelative, fmtTime,
} from '../format.js';

/* ==========================================================================
   Strings
   ========================================================================== */
register('activity', {
  en: {
    'eyebrow': 'System',
    'title': 'Activity',
    'sub': 'Service health, generation queue and live logs.',
    'tabs.aria': 'Activity sections',
    'tab.overview': 'Overview',
    'tab.queue': 'Queue',
    'tab.logs': 'Logs',
    'offline.title': 'Service is offline',
    'offline.text': 'Showing the last known state while reconnecting automatically.',
    'status.eyebrow': 'Service status',
    'status.online': 'Service online',
    'status.offline': 'Service offline',
    'status.connecting': 'Connecting…',
    'status.noData': 'Waiting for service data…',
    'status.workerError': 'Last worker error',
    'fact.version': 'Version',
    'fact.uptime': 'Uptime',
    'fact.host': 'Service host',
    'fact.windows': 'Windows service',
    'fact.worker': 'Worker',
    'fact.scheduler': 'Scheduler',
    'fact.agent': 'Desktop agent',
    'fact.user': 'User session',
    'fact.power': 'Power mode',
    'fact.device': 'Device',
    'fact.model': 'Model',
    'value.running': 'Running',
    'value.stopped': 'Stopped',
    'value.notInstalled': 'Not installed',
    'value.workerBusy': 'Busy',
    'value.workerIdle': 'Idle',
    'value.workerStopped': 'Not running',
    'value.restarts': '{count} restarts',
    'value.schedulerActive': 'Active',
    'value.schedulerPaused': 'Paused',
    'value.noUser': 'No active user',
    'value.session': 'Session #{id}',
    'value.locked': 'Locked',
    'value.unlocked': 'Unlocked',
    'value.fullPower': 'Full power',
    'value.standard': 'Standard',
    'stats.eyebrow': 'Jobs',
    'stats.running': 'Running',
    'stats.queued': 'Queued',
    'stats.completed': 'Completed',
    'stats.failed': 'Failed',
    'stats.today': '{count} today',
    'res.eyebrow': 'Resources',
    'res.system': 'System',
    'res.backend': 'Wallpaper AI processes',
    'res.waiting': 'Collecting metrics…',
    'res.cpu': 'CPU',
    'res.ram': 'Memory',
    'res.gpu': 'GPU',
    'res.disk': 'Disk',
    'res.queue': 'Queue',
    'res.power': 'Power',
    'res.idle': 'Idle',
    'res.cores': '{count} logical cores',
    'res.memUsed': '{used} used of {total}',
    'res.private': 'Private {value}',
    'res.backendSub': 'Backend: {backend}',
    'res.diskIo': '{read} read · {write} write',
    'res.powerAc': 'Plugged in',
    'res.powerBattery': 'On battery',
    'res.battery': 'Battery {pct}%',
    'res.idleSub': 'Since last input',
    'res.queueSub': '{running} running · {queued} queued',
    'res.na': 'n/a',
    'res.gpuFallback': 'Counters unavailable',
    'res.updated': 'Updated {time}',
    'unit.mb': 'MB',
    'unit.gb': 'GB',
    'unit.kbps': 'KB/s',
    'queue.summary': '{running} running · {queued} queued · {history} in history',
    'queue.sectionActive': 'Active & queued',
    'queue.sectionHistory': 'History',
    'queue.idle': 'Nothing is generating right now.',
    'queue.clearFinished': 'Clear finished',
    'queue.empty.title': 'No jobs yet',
    'queue.empty.text': 'Queued generations and finished runs will appear here.',
    'queue.empty.action': 'Open Studio',
    'queue.defaultModel': 'Default model',
    'queue.cancel': 'Cancel',
    'queue.showFolder': 'Show in folder',
    'queue.priority': 'Priority {n}',
    'queue.stage.loading': 'Loading model',
    'queue.stage.starting': 'Starting worker',
    'queue.stage.sampling': 'Step {step} of {total}',
    'queue.stage.running': 'Running',
    'queue.stage.paused': 'Paused — waiting for conditions',
    'queue.stage.samplingPlain': 'Generating',
    'queue.stage.executing': 'Running the model',
    'queue.stage.preparing': 'Preparing the model',
    'queue.stage.compiling': 'Compiling the engine',
    'queue.stage.tiling': 'Tiling the image',
    'queue.stage.vaeEncode': 'Encoding with VAE',
    'queue.stage.vaeDecode': 'Decoding the image',
    'queue.stage.audioDecode': 'Decoding audio',
    'queue.stage.videoUpscale': 'Upscaling video',
    'queue.stage.saving': 'Saving the image',
    'queue.continueAnyway': 'Continue anyway',
    'queue.continueHint': 'Bypasses background waiting conditions; memory safety checks still apply.',
    'queue.pausedAt': 'Paused at {stage}',
    'queue.waitingFor': 'Waiting for: {reasons}',
    'queue.wait.userActive': 'you are actively using the PC',
    'queue.wait.schedulerPaused': 'scheduler is paused',
    'queue.wait.battery': 'running on battery power',
    'queue.wait.externalCpu': 'other apps are using the CPU',
    'queue.wait.externalGpu': 'other apps are using the GPU',
    'queue.wait.lowRam': 'low free memory',
    'queue.wait.other': 'background conditions are not met',
    'queue.wait.schedLocked': 'desktop is not locked',
    'queue.wait.schedIdle': 'PC is not idle',
    'queue.wait.schedCpu': 'CPU load is too high',
    'queue.wait.schedGpu': 'GPU load is too high',
    'queue.wait.schedGpuUnavailable': 'GPU load is unavailable',
    'queue.wait.schedRam': 'low free memory',
    'queue.wait.schedBusy': 'worker is busy',
    'queue.wait.schedMemory': 'not enough free memory',
    'queue.wait.schedPaused': 'scheduler is paused',
    'queue.wait.schedNoUser': 'no signed-in user',
    'queue.wait.schedOther': 'schedule conditions are not met',
    'queue.pausedBadge': 'Paused',
    'queue.stage.elapsed': '{time} elapsed',
    'queue.stage.eta': 'ETA {time}',
    'queue.took': 'Took {time}',
    'queue.created': 'Created {time}',
    'queue.useInStudio': 'Use in Studio',
    'queue.useInStudioTip': 'Load this scenario into Studio to edit and generate again',
    'confirm.clearTitle': 'Clear finished jobs?',
    'confirm.clearMessage': 'Remove {count} finished jobs from the list? Generated images stay in History.',
    'toast.removed': 'Job removed',
    'toast.cleared': 'Finished jobs removed: {count}',
    'toast.clearFailed': 'Could not remove some jobs: {count}',
    'toast.refreshed': 'Data refreshed',
    'toast.logsRefreshed': 'Logs refreshed',
    'toast.logsCopied': 'Logs copied to clipboard',
    'toast.continueRequested': 'Continuing the paused generation',
    'logs.eyebrow': 'Service log',
    'logs.follow': 'Follow tail',
    'logs.lines': 'Lines: {count}',
    'logs.emptyTitle': 'No log output yet',
    'logs.emptyText': 'Service events will appear here as soon as they are recorded.',
    'logs.noFolder': 'Logs folder is not available yet',
    'logs.emptyCopy': 'Nothing to copy yet',
    'logs.jumpLatest': 'Jump to latest',
  },
  ru: {
    'eyebrow': 'Система',
    'title': 'Активность',
    'sub': 'Состояние службы, очередь генераций и журналы в реальном времени.',
    'tabs.aria': 'Разделы активности',
    'tab.overview': 'Обзор',
    'tab.queue': 'Очередь',
    'tab.logs': 'Журналы',
    'offline.title': 'Служба недоступна',
    'offline.text': 'Показано последнее известное состояние, переподключение идёт автоматически.',
    'status.eyebrow': 'Состояние службы',
    'status.online': 'Служба работает',
    'status.offline': 'Служба недоступна',
    'status.connecting': 'Подключение…',
    'status.noData': 'Ожидаем данные от службы…',
    'status.workerError': 'Последняя ошибка worker',
    'fact.version': 'Версия',
    'fact.uptime': 'Время работы',
    'fact.host': 'Service host',
    'fact.windows': 'Служба Windows',
    'fact.worker': 'Worker',
    'fact.scheduler': 'Планировщик',
    'fact.agent': 'Агент рабочего стола',
    'fact.user': 'Сессия пользователя',
    'fact.power': 'Режим питания',
    'fact.device': 'Устройство',
    'fact.model': 'Модель',
    'value.running': 'Работает',
    'value.stopped': 'Остановлена',
    'value.notInstalled': 'Не установлена',
    'value.workerBusy': 'Занят',
    'value.workerIdle': 'Свободен',
    'value.workerStopped': 'Не запущен',
    'value.restarts': 'Перезапусков: {count}',
    'value.schedulerActive': 'Активен',
    'value.schedulerPaused': 'На паузе',
    'value.noUser': 'Нет активного пользователя',
    'value.session': 'Сессия #{id}',
    'value.locked': 'Заблокирована',
    'value.unlocked': 'Разблокирована',
    'value.fullPower': 'Полная мощность',
    'value.standard': 'Обычный',
    'stats.eyebrow': 'Задачи',
    'stats.running': 'Выполняются',
    'stats.queued': 'В очереди',
    'stats.completed': 'Завершено',
    'stats.failed': 'С ошибкой',
    'stats.today': 'За сегодня: {count}',
    'res.eyebrow': 'Ресурсы',
    'res.system': 'Система',
    'res.backend': 'Процессы Wallpaper AI',
    'res.waiting': 'Собираем показатели…',
    'res.cpu': 'CPU',
    'res.ram': 'Память',
    'res.gpu': 'GPU',
    'res.disk': 'Диск',
    'res.queue': 'Очередь',
    'res.power': 'Питание',
    'res.idle': 'Простой',
    'res.cores': 'Логических ядер: {count}',
    'res.memUsed': '{used} из {total}',
    'res.private': 'Private memory: {value}',
    'res.backendSub': 'Backend: {backend}',
    'res.diskIo': 'Чтение {read} · запись {write}',
    'res.powerAc': 'От сети',
    'res.powerBattery': 'От батареи',
    'res.battery': 'Батарея {pct}%',
    'res.idleSub': 'С последнего ввода',
    'res.queueSub': 'Выполняется: {running} · в очереди: {queued}',
    'res.na': 'н/д',
    'res.gpuFallback': 'Счётчики недоступны',
    'res.updated': 'Обновлено в {time}',
    'unit.mb': 'МБ',
    'unit.gb': 'ГБ',
    'unit.kbps': 'КБ/с',
    'queue.summary': 'Выполняются: {running} · в очереди: {queued} · в истории: {history}',
    'queue.sectionActive': 'Активные и в очереди',
    'queue.sectionHistory': 'История',
    'queue.idle': 'Сейчас ничего не генерируется.',
    'queue.clearFinished': 'Очистить завершённые',
    'queue.empty.title': 'Задач пока нет',
    'queue.empty.text': 'Здесь появятся генерации в очереди и завершённые запуски.',
    'queue.empty.action': 'Открыть студию',
    'queue.defaultModel': 'Модель по умолчанию',
    'queue.cancel': 'Отменить',
    'queue.showFolder': 'Показать в папке',
    'queue.priority': 'Приоритет {n}',
    'queue.stage.loading': 'Загрузка модели',
    'queue.stage.starting': 'Запуск worker',
    'queue.stage.sampling': 'Шаг {step} из {total}',
    'queue.stage.running': 'Выполняется',
    'queue.stage.paused': 'Пауза — ожидание условий',
    'queue.stage.samplingPlain': 'Генерация',
    'queue.stage.executing': 'Выполнение модели',
    'queue.stage.preparing': 'Подготовка модели',
    'queue.stage.compiling': 'Компиляция движка',
    'queue.stage.tiling': 'Разбиение изображения на фрагменты',
    'queue.stage.vaeEncode': 'Кодирование VAE',
    'queue.stage.vaeDecode': 'Декодирование изображения',
    'queue.stage.audioDecode': 'Декодирование аудио',
    'queue.stage.videoUpscale': 'Увеличение видео',
    'queue.stage.saving': 'Сохранение изображения',
    'queue.continueAnyway': 'Продолжить',
    'queue.continueHint': 'Снимает фоновые ограничения; проверка безопасности памяти остаётся.',
    'queue.pausedAt': 'Пауза на этапе: {stage}',
    'queue.waitingFor': 'Ожидание: {reasons}',
    'queue.wait.userActive': 'вы активно работаете за компьютером',
    'queue.wait.schedulerPaused': 'планировщик на паузе',
    'queue.wait.battery': 'питание от батареи',
    'queue.wait.externalCpu': 'другие приложения нагружают CPU',
    'queue.wait.externalGpu': 'другие приложения нагружают GPU',
    'queue.wait.lowRam': 'мало свободной памяти',
    'queue.wait.other': 'фоновые условия не выполнены',
    'queue.wait.schedLocked': 'рабочий стол не заблокирован',
    'queue.wait.schedIdle': 'компьютер не простаивает',
    'queue.wait.schedCpu': 'слишком высокая загрузка CPU',
    'queue.wait.schedGpu': 'слишком высокая загрузка GPU',
    'queue.wait.schedGpuUnavailable': 'загрузка GPU недоступна',
    'queue.wait.schedRam': 'мало свободной памяти',
    'queue.wait.schedBusy': 'worker занят',
    'queue.wait.schedMemory': 'недостаточно свободной памяти',
    'queue.wait.schedPaused': 'планировщик на паузе',
    'queue.wait.schedNoUser': 'нет активного пользователя',
    'queue.wait.schedOther': 'условия расписания не выполнены',
    'queue.pausedBadge': 'Пауза',
    'queue.stage.elapsed': 'Прошло {time}',
    'queue.stage.eta': 'Осталось {time}',
    'queue.took': 'Заняло {time}',
    'queue.created': 'Создано {time}',
    'queue.useInStudio': 'Установить сценарий',
    'queue.useInStudioTip': 'Загрузить сценарий в Студию, чтобы изменить параметры и сгенерировать снова',
    'confirm.clearTitle': 'Очистить завершённые задачи?',
    'confirm.clearMessage': 'Убрать из списка завершённые задачи ({count})? Готовые изображения останутся в истории.',
    'toast.removed': 'Задача убрана из списка',
    'toast.cleared': 'Удалено завершённых задач: {count}',
    'toast.clearFailed': 'Не удалось удалить часть задач: {count}',
    'toast.refreshed': 'Данные обновлены',
    'toast.logsRefreshed': 'Журнал обновлён',
    'toast.logsCopied': 'Журнал скопирован в буфер обмена',
    'toast.continueRequested': 'Продолжаем приостановленную генерацию',
    'logs.eyebrow': 'Журнал службы',
    'logs.follow': 'Автопрокрутка',
    'logs.lines': 'Строк: {count}',
    'logs.emptyTitle': 'Журнал пока пуст',
    'logs.emptyText': 'События службы появятся здесь, как только будут записаны.',
    'logs.noFolder': 'Папка журналов пока недоступна',
    'logs.emptyCopy': 'Пока нечего копировать',
    'logs.jumpLatest': 'К последним строкам',
  },
});

/* ==========================================================================
   Constants + derived data helpers
   ========================================================================== */
const TABS = ['overview', 'queue', 'logs'];
let activeTab = 'overview'; // module state: survives remount within the session

function lang() {
  return getState().lang === 'ru' ? 'ru' : 'en';
}

function fmtMb(mb) {
  const n = Math.max(0, Number(mb) || 0);
  return n >= 1024
    ? `${fmtNumber(n / 1024)} ${t('activity.unit.gb')}`
    : `${fmtNumber(n)} ${t('activity.unit.mb')}`;
}

function isToday(iso) {
  if (!iso) return false;
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return false;
  const now = new Date();
  return d.getFullYear() === now.getFullYear() && d.getMonth() === now.getMonth() && d.getDate() === now.getDate();
}

function jobIdOf(job) {
  if (!job || typeof job !== 'object' || job.id === null || job.id === undefined) return '';
  return String(job.id).trim();
}

function jobStatusOf(job) {
  return String(job?.status || '').trim().toLowerCase();
}

function isLiveJobStatus(status) {
  return status === 'running' || status === 'queued';
}

/**
 * Canonical live-job view shared by the shell (Activity nav badge) and this
 * page. The service mirrors the same rows in `status.active_job`,
 * `status.queued_jobs` and the `jobs` list, so rows are deduplicated by id and
 * terminal rows never count. Rows without an id fall back to object identity
 * (counted once per object, never collapsed into a single anonymous bucket).
 */
export function liveJobs(state = getState()) {
  const status = state?.status;
  const listed = Array.isArray(state?.jobs) ? state.jobs : [];
  const active = status?.active_job && typeof status.active_job === 'object' ? status.active_job : null;
  const queuedList = Array.isArray(status?.queued_jobs) ? status.queued_jobs : [];

  // Entries coming from status inherit their bucket when the payload omits `status`.
  const sources = [];
  if (active) sources.push([active, 'running']);
  for (const job of queuedList) sources.push([job, 'queued']);
  for (const job of listed) sources.push([job, '']);

  const byId = new Map();
  const terminalIds = new Set();
  const anonymous = [];
  const seenAnonymous = new Set();

  for (const [job, implicit] of sources) {
    if (!job || typeof job !== 'object') continue;
    const explicit = jobStatusOf(job);
    const id = jobIdOf(job);
    if (isTerminal(explicit)) {
      // A stale live snapshot must never resurrect a job that is already finished.
      if (id) terminalIds.add(id);
      continue;
    }
    const bucket = isLiveJobStatus(explicit) ? explicit : (explicit ? '' : implicit);
    if (!bucket) continue;
    if (id) {
      const prev = byId.get(id);
      // Prefer the more advanced live state when mirrored snapshots disagree.
      if (!prev || (prev.bucket === 'queued' && bucket === 'running')) byId.set(id, { job, bucket });
    } else if (!seenAnonymous.has(job)) {
      seenAnonymous.add(job);
      anonymous.push({ job, bucket });
    }
  }

  const running = [];
  const queued = [];
  for (const [id, rec] of byId) {
    if (terminalIds.has(id)) continue;
    if (rec.bucket === 'queued') queued.push(rec.job);
    else running.push(rec.job);
  }
  for (const rec of anonymous) {
    if (rec.bucket === 'queued') queued.push(rec.job);
    else running.push(rec.job);
  }
  return { running, queued };
}

export function liveJobCount(state = getState()) {
  const { running, queued } = liveJobs(state);
  return running.length + queued.length;
}

function jobBuckets(state) {
  const listed = Array.isArray(state?.jobs) ? state.jobs.filter((j) => j && typeof j === 'object') : [];
  const { running, queued } = liveJobs(state);
  const listedIds = new Set(listed.map(jobIdOf).filter(Boolean));
  // Live rows that exist only in `status` (not yet mirrored in `jobs`) still belong in the UI.
  const extras = [...running, ...queued].filter((j) => {
    const id = jobIdOf(j);
    return !id || !listedIds.has(id);
  });
  // Terminal rows always come from the jobs list; status snapshots only carry live work.
  const finished = listed.filter((j) => isTerminal(jobStatusOf(j)));
  const jobs = [...extras, ...listed];
  return { jobs, running, queued, finished };
}

function activeJobCount(state = getState()) {
  return liveJobCount(state);
}

function modelLabel(job, state) {
  const pid = String(job?.params?.model_id || '').trim();
  const wanted = pid || String(state.settings?.default_model_id || '').trim();
  const models = state.models || [];
  if (!wanted) return t('activity.queue.defaultModel');
  const rec = models.find((m) => m.id === wanted) || (pid ? null : models.find((m) => m.is_default));
  return rec ? (rec.file_name || rec.id) : (pid || t('activity.queue.defaultModel'));
}

function stageLabelFor(stage, step, total) {
  switch (String(stage || '').trim().toLowerCase()) {
    case 'starting': return t('activity.queue.stage.starting');
    case 'loading': return t('activity.queue.stage.loading');
    case 'executing': return t('activity.queue.stage.executing');
    case 'preparing': return t('activity.queue.stage.preparing');
    case 'compiling': return t('activity.queue.stage.compiling');
    case 'tiling': return t('activity.queue.stage.tiling');
    case 'vae_encode': return t('activity.queue.stage.vaeEncode');
    case 'decode':
    case 'vae_decode': return t('activity.queue.stage.vaeDecode');
    case 'audio_decode': return t('activity.queue.stage.audioDecode');
    case 'video_upscale': return t('activity.queue.stage.videoUpscale');
    case 'saving': return t('activity.queue.stage.saving');
    case 'sampling': return total > 0
      ? t('activity.queue.stage.sampling', { step, total })
      : t('activity.queue.stage.samplingPlain');
    default: return '';
  }
}

function waitReasonText(reason) {
  const key = String(reason || '').trim();
  if (key === 'user-active') return t('activity.queue.wait.userActive');
  if (key === 'scheduler-paused') return t('activity.queue.wait.schedulerPaused');
  if (key === 'battery') return t('activity.queue.wait.battery');
  if (key === 'external-cpu') return t('activity.queue.wait.externalCpu');
  if (key === 'external-gpu') return t('activity.queue.wait.externalGpu');
  if (key === 'low-ram') return t('activity.queue.wait.lowRam');
  return t('activity.queue.wait.other');
}

function scheduleWaitText(key) {
  switch (String(key || '').trim()) {
    case 'locked': return t('activity.queue.wait.schedLocked');
    case 'idle': return t('activity.queue.wait.schedIdle');
    case 'cpu': return t('activity.queue.wait.schedCpu');
    case 'gpu': return t('activity.queue.wait.schedGpu');
    case 'gpu-unavailable': return t('activity.queue.wait.schedGpuUnavailable');
    case 'ram': return t('activity.queue.wait.schedRam');
    case 'busy': return t('activity.queue.wait.schedBusy');
    case 'battery': return t('activity.queue.wait.battery');
    case 'memory': return t('activity.queue.wait.schedMemory');
    case 'paused': return t('activity.queue.wait.schedulerPaused');
    case 'no-user': return t('activity.queue.wait.schedNoUser');
    default: return t('activity.queue.wait.schedOther');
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
  const total = Number(job.progress_total) || Number(job.params?.steps) || 0;
  const rawStep = Number(job.progress_step) || 0;
  const step = total > 0 ? Math.min(rawStep, total) : rawStep;
  const stage = String(job.stage || '').trim().toLowerCase();
  const paused = stage === 'paused';
  const stageBefore = String(job.stage_before_pause || '').trim().toLowerCase();
  const visualStage = paused ? stageBefore : stage;
  const determinate = total > 0 && (visualStage === 'sampling' || rawStep > 0);
  const pct = determinate ? clamp((step / total) * 100, 0, 100) : 0;
  const stageText = stageLabelFor(visualStage, step, total);
  let label = paused ? t('activity.queue.stage.paused') : (stageText || t('activity.queue.stage.running'));
  const pausedWhere = paused && stageText ? t('activity.queue.pausedAt', { stage: stageText }) : '';
  const waitText = paused ? pausedWaitText(job) : '';
  const elapsedMs = Number(job.elapsed_ms) || 0;
  const etaMs = !paused && determinate && step > 0 && total > step
    ? Math.round((elapsedMs / step) * (total - step))
    : null;
  return { determinate, pct, label, elapsedMs, etaMs, paused, pausedWhere, waitText };
}

function progressMeta(p) {
  const elapsed = t('activity.queue.stage.elapsed', { time: fmtDuration(p.elapsedMs) });
  return p.etaMs != null ? `${elapsed} · ${t('activity.queue.stage.eta', { time: fmtDuration(p.etaMs) })}` : elapsed;
}

function logLineClass(line) {
  const text = String(line || '');
  if (/\b(ERROR|FATAL|PANIC)\b/.test(text) || /\berror\b/i.test(text)) return ' is-error';
  if (/\bWARN(ING)?\b/.test(text) || /\bwarn\b/i.test(text)) return ' is-warn';
  if (/\b(DEBUG|TRACE)\b/.test(text) || /\bdebug\b/i.test(text)) return ' is-dim';
  return '';
}

/* ==========================================================================
   Overview
   ========================================================================== */
function factHtml(f) {
  return `<div class="activity-fact">
    <dt class="activity-fact-label">${esc(f.label)}</dt>
    <dd class="activity-fact-value">
      <span class="activity-fact-main${f.tone ? ` ${f.tone}` : ''}">${f.icon ? icon(f.icon, 14) : ''}${esc(f.value)}</span>
      ${f.sub ? `<span class="activity-fact-sub">${esc(f.sub)}</span>` : ''}
    </dd>
  </div>`;
}

function statusFacts(s) {
  const st = s.status;
  const worker = st.worker || {};
  const svc = s.service || {};
  const facts = [];

  let svcVal = '—';
  let svcTone = 'muted';
  if (svc.running === true) { svcVal = t('activity.value.running'); svcTone = 'ok'; }
  else if (svc.installed === false) { svcVal = t('activity.value.notInstalled'); svcTone = 'danger'; }
  else if (svc.installed === true) { svcVal = t('activity.value.stopped'); svcTone = 'warn'; }

  facts.push({ label: t('activity.fact.windows'), value: svcVal, tone: svcTone });
  facts.push({ label: t('activity.fact.version'), value: st.version || s.boot?.version || '—' });
  facts.push({ label: t('activity.fact.uptime'), value: fmtUptime(st.uptime_secs || 0, lang()) });
  facts.push({ label: t('activity.fact.host'), value: st.service_host || '—' });

  const restarts = Number(worker.restarts) || 0;
  const workerSub = restarts > 0 ? t('activity.value.restarts', { count: restarts }) : '';
  if (worker.alive) {
    // WorkerStatus.stage is "idle" between jobs and "loading"/"sampling" while generating.
    const stage = String(worker.stage || '');
    const busy = stage !== '' && stage !== 'idle';
    const pid = worker.pid ? ` · PID ${worker.pid}` : '';
    facts.push({
      label: t('activity.fact.worker'),
      value: `${t(busy ? 'activity.value.workerBusy' : 'activity.value.workerIdle')}${pid}`,
      sub: workerSub,
      tone: busy ? 'accent' : 'ok',
      icon: 'cpu',
    });
  } else {
    facts.push({ label: t('activity.fact.worker'), value: t('activity.value.workerStopped'), sub: workerSub, tone: restarts > 0 ? 'warn' : 'muted', icon: 'cpu' });
  }
  facts.push({
    label: t('activity.fact.scheduler'),
    value: st.scheduler_paused ? t('activity.value.schedulerPaused') : t('activity.value.schedulerActive'),
    tone: st.scheduler_paused ? 'warn' : 'ok',
    icon: 'calendar-clock',
  });
  facts.push({
    label: t('activity.fact.agent'),
    value: st.agent_online ? t('common.status.online') : t('common.status.offline'),
    tone: st.agent_online ? 'ok' : 'warn',
    icon: 'radio',
  });

  const user = st.active_user || '';
  const sessionSub = [];
  if (user && st.active_session != null) sessionSub.push(t('activity.value.session', { id: st.active_session }));
  if (user) sessionSub.push(st.session_locked ? t('activity.value.locked') : t('activity.value.unlocked'));
  facts.push({
    label: t('activity.fact.user'),
    value: user || t('activity.value.noUser'),
    sub: sessionSub.join(' · '),
    tone: user ? '' : 'muted',
    icon: 'lock',
  });
  facts.push({
    label: t('activity.fact.power'),
    value: st.full_power_background ? t('activity.value.fullPower') : t('activity.value.standard'),
    sub: st.presence_detail || '',
    tone: st.full_power_background ? 'accent' : '',
    icon: 'zap',
  });
  facts.push({ label: t('activity.fact.device'), value: st.device_summary || '—' });
  facts.push({ label: t('activity.fact.model'), value: st.model_summary || '—' });
  return facts;
}

function statusCardHtml(s) {
  const st = s.status;
  const online = Boolean(s.connected);
  const dotCls = online ? (st ? 'dot-ok' : 'dot-warn dot-pulse') : (st ? 'dot-danger' : 'dot-warn dot-pulse');
  const title = online ? (st ? t('activity.status.online') : t('activity.status.connecting')) : t('activity.status.offline');
  const version = st?.version || s.boot?.version || '';
  const workerErr = st?.worker?.last_error || '';
  const body = st
    ? `<dl class="activity-facts">${statusFacts(s).map(factHtml).join('')}</dl>
       ${workerErr ? `<div class="callout callout-danger activity-note">${icon('triangle-alert', 15)}<div class="activity-note-body"><strong>${esc(t('activity.status.workerError'))}</strong><div class="activity-note-text">${esc(String(workerErr))}</div></div></div>` : ''}`
    : `<div class="activity-placeholder">${ui.spinner(15)}<span>${esc(t('activity.status.noData'))}</span></div>`;
  return `<section class="card activity-status" aria-labelledby="activity-status-title">
    <div class="activity-status-head">
      <div class="activity-status-lead">
        <div class="eyebrow">${esc(t('activity.status.eyebrow'))}</div>
        <div class="activity-status-line">
          <span class="dot ${dotCls}"></span>
          <span class="activity-status-title" id="activity-status-title">${esc(title)}</span>
          ${version ? `<span class="badge badge-outline">v${esc(version)}</span>` : ''}
          ${st?.full_power_background ? `<span class="badge badge-accent">${icon('zap', 11)}${esc(t('activity.value.fullPower'))}</span>` : ''}
        </div>
      </div>
    </div>
    ${body}
  </section>`;
}

function statTile(label, value, sub, tone) {
  return `<div class="card activity-stat${tone ? ` is-${tone}` : ''}">
    <div class="activity-stat-label">${esc(label)}</div>
    <div class="activity-stat-value">${esc(String(value))}</div>
    <div class="activity-stat-sub">${esc(sub)}</div>
  </div>`;
}

function statsHtml(s) {
  const { running, queued, finished } = jobBuckets(s);
  const completed = finished.filter((j) => jobStatusOf(j) === 'completed');
  const failed = finished.filter((j) => jobStatusOf(j) === 'failed');
  const today = (list, field) => list.filter((j) => isToday(j[field])).length;
  return `<section class="activity-stats" aria-label="${esc(t('activity.stats.eyebrow'))}">
    <div class="activity-section-head"><span class="eyebrow">${esc(t('activity.stats.eyebrow'))}</span></div>
    <div class="activity-stat-grid">
      ${statTile(t('activity.stats.running'), running.length, t('activity.stats.today', { count: today(running, 'created_at') }), 'accent')}
      ${statTile(t('activity.stats.queued'), queued.length, t('activity.stats.today', { count: today(queued, 'created_at') }), 'info')}
      ${statTile(t('activity.stats.completed'), completed.length, t('activity.stats.today', { count: today(completed, 'finished_at') }), 'ok')}
      ${statTile(t('activity.stats.failed'), failed.length, t('activity.stats.today', { count: today(failed, 'finished_at') }), 'danger')}
    </div>
  </section>`;
}

function meterHtml({ iconName, label, value, pct = null, sub = '', tone = '' }) {
  const hasBar = pct !== null && pct !== undefined && Number.isFinite(Number(pct));
  const width = hasBar ? clamp(Number(pct), 0, 100).toFixed(1) : '0';
  return `<div class="activity-meter${tone ? ` is-${tone}` : ''}">
    <div class="activity-meter-top">
      <span class="activity-meter-label">${icon(iconName, 14)}<span>${esc(label)}</span></span>
      <span class="activity-meter-value">${esc(value)}</span>
    </div>
    ${hasBar ? `<div class="bar activity-meter-bar"><i style="width:${width}%"></i></div>` : ''}
    ${sub ? `<div class="activity-meter-sub">${esc(sub)}</div>` : ''}
  </div>`;
}

function systemMeters(s) {
  const m = s.metrics;
  const total = Number(m.total_ram_mb) || 0;
  const avail = Number(m.avail_ram_mb) || 0;
  const used = Math.max(0, total - avail);
  const memPct = total > 0 ? (used / total) * 100 : null;
  const onBattery = Boolean(m.on_battery);
  const batt = m.battery_percent;
  let powerValue = t('activity.res.powerAc');
  let powerSub = '';
  let powerPct = null;
  let powerIcon = 'plug';
  if (onBattery) {
    powerIcon = 'battery-charging';
    powerValue = batt != null ? t('activity.res.battery', { pct: batt }) : t('activity.res.powerBattery');
    powerPct = batt != null ? Number(batt) : null;
  }
  return [
    meterHtml({
      iconName: 'cpu', label: t('activity.res.cpu'), value: fmtPercent(m.cpu_percent), pct: m.cpu_percent,
      sub: m.logical_cpus ? t('activity.res.cores', { count: m.logical_cpus }) : '',
    }),
    meterHtml({
      iconName: 'memory-stick', label: t('activity.res.ram'), value: memPct != null ? fmtPercent(memPct) : '—', pct: memPct,
      sub: t('activity.res.memUsed', { used: fmtMb(used), total: fmtMb(total) }),
    }),
    meterHtml({ iconName: powerIcon, label: t('activity.res.power'), value: powerValue, pct: powerPct, sub: powerSub }),
    meterHtml({
      iconName: 'timer', label: t('activity.res.idle'), value: fmtDurationLong((Number(m.idle_secs) || 0) * 1000, lang()),
      sub: t('activity.res.idleSub'),
    }),
  ].join('');
}

function backendMeters(s) {
  const a = s.appMetrics;
  const b = jobBuckets(s);
  const totalRam = Number(s.metrics?.total_ram_mb) || 0;
  const ramPct = totalRam > 0 ? ((Number(a.ram_used_mb) || 0) / totalRam) * 100 : null;
  const gpuPct = a.gpu_percent != null && Number.isFinite(Number(a.gpu_percent)) ? Number(a.gpu_percent) : null;
  const backendSub = a.backend ? t('activity.res.backendSub', { backend: a.backend }) : '';
  const gpuSub = gpuPct == null ? (a.gpu_note || t('activity.res.gpuFallback')) : backendSub;
  const kbps = (v) => `${fmtNumber(Math.round(Number(v) || 0))} ${t('activity.unit.kbps')}`;
  return [
    meterHtml({
      iconName: 'cpu', label: t('activity.res.cpu'), value: fmtPercent(a.cpu_percent), pct: Number(a.cpu_percent) || 0, sub: backendSub,
    }),
    meterHtml({
      iconName: 'memory-stick', label: t('activity.res.ram'), value: fmtMb(a.ram_used_mb), pct: ramPct,
      sub: a.ram_private_mb ? t('activity.res.private', { value: fmtMb(a.ram_private_mb) }) : '',
    }),
    meterHtml({
      iconName: 'gauge', label: t('activity.res.gpu'), value: gpuPct != null ? fmtPercent(gpuPct) : t('activity.res.na'),
      pct: gpuPct, sub: gpuSub, tone: gpuPct == null ? 'muted' : '',
    }),
    meterHtml({
      iconName: 'hard-drive', label: t('activity.res.disk'), value: fmtMb(a.disk_used_mb),
      sub: t('activity.res.diskIo', { read: kbps(a.disk_read_kbps), write: kbps(a.disk_write_kbps) }),
    }),
    meterHtml({
      iconName: 'layers', label: t('activity.res.queue'), value: String(b.running.length + b.queued.length),
      sub: t('activity.res.queueSub', { running: b.running.length, queued: b.queued.length }),
    }),
  ].join('');
}

function resourcesHtml(s) {
  const a = s.appMetrics;
  const pids = a && Number(a.service_pid)
    ? (a.worker_pid ? `PID ${a.service_pid} + ${a.worker_pid}` : `PID ${a.service_pid}`)
    : '';
  const placeholder = `<div class="activity-placeholder">${ui.spinner(15)}<span>${esc(t('activity.res.waiting'))}</span></div>`;
  return `<section class="activity-res" aria-label="${esc(t('activity.res.eyebrow'))}">
    <div class="activity-section-head">
      <span class="eyebrow">${esc(t('activity.res.eyebrow'))}</span>
      ${a?.sampled_at ? `<span class="activity-res-updated">${esc(t('activity.res.updated', { time: fmtTime(a.sampled_at, lang()) }))}</span>` : ''}
    </div>
    <div class="activity-res-grid">
      <div class="card activity-res-card">
        <div class="activity-res-head">
          <span class="activity-res-title">${icon('monitor', 15)}<span>${esc(t('activity.res.system'))}</span></span>
        </div>
        ${s.metrics ? `<div class="activity-meters">${systemMeters(s)}</div>` : placeholder}
      </div>
      <div class="card activity-res-card">
        <div class="activity-res-head">
          <span class="activity-res-title">${icon('server', 15)}<span>${esc(t('activity.res.backend'))}</span></span>
          ${pids ? `<span class="activity-res-pids">${esc(pids)}</span>` : ''}
        </div>
        ${a ? `<div class="activity-meters">${backendMeters(s)}</div>` : placeholder}
      </div>
    </div>
  </section>`;
}

function overviewHtml(s) {
  const offline = !s.connected
    ? `<div class="callout callout-warn activity-offline">${icon('server', 16)}<div class="activity-note-body"><strong>${esc(t('activity.offline.title'))}</strong><div class="activity-note-text">${esc(t('activity.offline.text'))}</div></div></div>`
    : '';
  return `<div class="activity-overview">
    ${offline}
    ${statusCardHtml(s)}
    ${statsHtml(s)}
    ${resourcesHtml(s)}
  </div>`;
}

function overviewSig(s) {
  const st = s.status;
  const buckets = jobBuckets(s);
  const countToday = (list, field) => list.filter((j) => isToday(j[field])).length;
  return JSON.stringify([
    s.connected, s.service?.installed, s.service?.running,
    st ? [
      st.version, Math.floor((Number(st.uptime_secs) || 0) / 60), st.scheduler_paused, st.agent_online, st.active_user, st.active_session,
      st.session_locked, st.full_power_background, st.presence_detail, st.service_host, st.device_summary,
      st.model_summary, st.worker?.alive, st.worker?.pid, st.worker?.restarts, st.worker?.last_error,
      st.queued_jobs?.length,
    ] : null,
    s.metrics, s.appMetrics,
    buckets.jobs.length, buckets.running.length, buckets.queued.length, buckets.finished.length,
    countToday(buckets.finished.filter((j) => jobStatusOf(j) === 'completed'), 'finished_at'),
    countToday(buckets.finished.filter((j) => jobStatusOf(j) === 'failed'), 'finished_at'),
    countToday(buckets.running, 'created_at'), countToday(buckets.queued, 'created_at'),
    s.boot?.version,
  ]);
}

/* ==========================================================================
   Queue
   ========================================================================== */
function jobActionsHtml(job, terminal) {
  const id = esc(job.id);
  if (!terminal) {
    const paused = String(job.status || '') === 'running' && String(job.stage || '').trim().toLowerCase() === 'paused';
    const cont = paused
      ? `<button type="button" class="btn btn-primary btn-sm" data-act="continue-job" data-id="${id}" title="${esc(t('activity.queue.continueHint'))}">${icon('play', 14)}<span>${esc(t('activity.queue.continueAnyway'))}</span></button>`
      : '';
    return `${cont}<button type="button" class="btn btn-danger-soft btn-sm" data-act="cancel-job" data-id="${id}">${icon('circle-x', 14)}<span>${esc(t('activity.queue.cancel'))}</span></button>`;
  }
  const folder = job.image_path
    ? `<button type="button" class="btn btn-ghost btn-icon btn-sm" data-act="show-image" data-id="${id}" aria-label="${esc(t('activity.queue.showFolder'))}" data-tip="${esc(t('activity.queue.showFolder'))}">${icon('folder-open', 15)}</button>`
    : '';
  return `${folder}<button type="button" class="btn btn-secondary btn-sm" data-act="load-studio" data-id="${id}" title="${esc(t('activity.queue.useInStudioTip'))}">${icon('wand-sparkles', 14)}<span>${esc(t('activity.queue.useInStudio'))}</span></button><button type="button" class="btn btn-ghost btn-icon btn-sm" data-act="remove-job" data-id="${id}" aria-label="${esc(t('common.action.remove'))}" data-tip="${esc(t('common.action.remove'))}">${icon('trash-2', 15)}</button>`;
}

function jobExtraHtml(job, status, running, terminal) {
  if (running) {
    const p = jobProgress(job);
    const pausedBits = [];
    if (p.pausedWhere) pausedBits.push(p.pausedWhere);
    if (p.paused && p.waitText) pausedBits.push(t('activity.queue.waitingFor', { reasons: p.waitText }));
    return `<div class="activity-job-progress">
      <div class="activity-job-progress-head">
        <span class="activity-job-stage" data-qp="label">${esc(p.label)}</span>
        <span class="activity-job-time" data-qp="meta">${esc(progressMeta(p))}</span>
      </div>
      <div class="bar${p.determinate ? '' : ' bar-indeterminate'}" data-qp="bar"><i style="width:${p.pct.toFixed(1)}%"></i></div>
      ${pausedBits.length ? `<div class="activity-job-paused-note" data-qp="paused">${icon('pause', 12)}<span>${esc(pausedBits.join(' · '))}</span></div>` : ''}
    </div>`;
  }
  if (status === 'failed' && job.error) {
    return `<div class="activity-job-error">${icon('circle-alert', 14)}<span>${esc(String(job.error))}</span></div>`;
  }
  if (terminal && job.started_at && job.finished_at) {
    const ms = new Date(job.finished_at).getTime() - new Date(job.started_at).getTime();
    if (Number.isFinite(ms) && ms >= 0) {
      return `<div class="activity-job-took">${icon('timer', 13)}<span>${esc(t('activity.queue.took', { time: fmtDurationLong(ms, lang()) }))}</span></div>`;
    }
  }
  return '';
}

function jobRowHtml(job, s) {
  const l = lang();
  const status = job.status || 'queued';
  const tone = statusTone(status);
  const badgeTone = tone === 'neutral' ? 'outline' : tone;
  const running = status === 'running';
  const paused = running && String(job.stage || '').trim().toLowerCase() === 'paused';
  const terminal = isTerminal(status);
  const params = job.params || {};
  const prompt = String(params.prompt || '').trim() || '—';
  const size = params.width && params.height ? `${params.width}×${params.height}` : '';
  const steps = Number(params.steps) || 0;
  const meta = [
    `<span class="activity-job-meta-item">${icon('image', 13)}<span>${esc(modelLabel(job, s))}</span></span>`,
    size ? `<span class="activity-job-meta-item">${icon('ratio', 13)}<span>${esc(size)}</span></span>` : '',
    steps ? `<span class="activity-job-meta-item">${icon('sliders-horizontal', 13)}<span>${esc(String(steps))}</span></span>` : '',
    job.created_at ? `<span class="activity-job-meta-item" title="${esc(fmtDateTime(job.created_at, l))}">${icon('clock', 13)}<span>${esc(t('activity.queue.created', { time: fmtRelative(job.created_at, l) }))}</span></span>` : '',
  ].filter(Boolean).join('');
  const extra = jobExtraHtml(job, status, running, terminal);
  return `<article class="card activity-job${running ? ' is-running' : ''}${paused ? ' is-paused' : ''}${terminal ? ' is-terminal' : ''}" data-job-id="${esc(job.id)}"${running ? ' data-job-running="1"' : ''}>
    <div class="activity-job-main">
      <div class="activity-job-top">
        <span class="badge badge-${badgeTone} activity-job-badge">${running ? '<span class="dot dot-accent dot-pulse"></span>' : ''}${esc(t(`common.status.${status}`))}</span>
        ${paused ? `<span class="badge badge-warn activity-job-paused">${icon('pause', 11)}${esc(t('activity.queue.pausedBadge'))}</span>` : ''}
        <span class="activity-job-id" title="${esc(job.id)}">#${esc(String(job.id || '').slice(0, 8))}</span>
        ${job.priority ? `<span class="badge badge-outline">${esc(t('activity.queue.priority', { n: job.priority }))}</span>` : ''}
      </div>
      <p class="activity-job-prompt clamp-2">${esc(prompt)}</p>
      <div class="activity-job-meta">${meta}</div>
    </div>
    <div class="activity-job-side"><div class="activity-job-actions">${jobActionsHtml(job, terminal)}</div></div>
    ${extra ? `<div class="activity-job-extra">${extra}</div>` : ''}
  </article>`;
}

function queueHtml(s) {
  const { jobs, running, queued, finished } = jobBuckets(s);
  const active = [...running, ...queued];
  const head = `<div class="activity-qhead">
    <div class="activity-qhead-lead">
      <div class="eyebrow">${esc(t('activity.tab.queue'))}</div>
      <div class="activity-qsummary">${esc(t('activity.queue.summary', { running: running.length, queued: queued.length, history: finished.length }))}</div>
    </div>
    <button type="button" class="btn btn-soft btn-sm" data-act="clear-finished"${finished.length ? '' : ' disabled'}>${icon('trash-2', 14)}<span>${esc(t('activity.queue.clearFinished'))}</span></button>
  </div>`;
  if (!jobs.length) {
    const action = `<button type="button" class="btn btn-primary" data-act="go-studio">${icon('sparkles', 16)}<span>${esc(t('activity.queue.empty.action'))}</span></button>`;
    return `${head}<div class="card activity-empty">${ui.emptyState({ icon: 'layers', title: t('activity.queue.empty.title'), text: t('activity.queue.empty.text'), action })}</div>`;
  }
  const activeSection = active.length
    ? `<div class="activity-joblist">${active.map((j) => jobRowHtml(j, s)).join('')}</div>`
    : `<div class="activity-qidle">${icon('circle-check', 15)}<span>${esc(t('activity.queue.idle'))}</span></div>`;
  let html = `${head}<section class="activity-qsection">
    <div class="activity-qsection-head"><span class="section-label">${esc(t('activity.queue.sectionActive'))}</span><span class="badge badge-outline">${active.length}</span></div>
    ${activeSection}
  </section>`;
  if (finished.length) {
    html += `<section class="activity-qsection">
      <div class="activity-qsection-head"><span class="section-label">${esc(t('activity.queue.sectionHistory'))}</span><span class="badge badge-outline">${finished.length}</span></div>
      <div class="activity-joblist">${finished.map((j) => jobRowHtml(j, s)).join('')}</div>
    </section>`;
  }
  return html;
}

function queueSig(s) {
  const models = (s.models || []).map((m) => [m.id, m.file_name, m.is_default ? 1 : 0]);
  const jobs = jobBuckets(s).jobs.map((j) => [
    j.id, j.status, j.priority, j.attempts || 0, j.stage || '', j.stage_before_pause || '',
    Array.isArray(j.wait_reasons) ? j.wait_reasons.join(',') : '', j.resume_override ? 1 : 0,
    j.error || '', j.created_at || '',
    j.started_at || '', j.finished_at || '', j.image_path || '', j.progress_total || 0,
    j.params?.prompt || '', modelLabel(j, s), j.params?.width || 0, j.params?.height || 0, j.params?.steps || 0,
    j.params?.schedule_id || '',
  ]);
  const scheduleWaits = (Array.isArray(s.status?.schedule_waits) ? s.status.schedule_waits : [])
    .map((w) => [w?.schedule_id || '', w?.key || '', w?.detail || '']);
  return JSON.stringify([
    Math.floor(Date.now() / 60000), models, s.settings?.default_model_id || '', scheduleWaits, jobs,
  ]);
}

/* ==========================================================================
   Logs
   ========================================================================== */
function logsHtml(s) {
  const logs = s.logs || [];
  const follow = prefs.logsFollow !== false;
  const dir = s.boot?.logsDir || '';
  return `<div class="activity-logs">
    <div class="activity-logs-toolbar">
      <div class="activity-logs-lead">
        <div class="eyebrow">${esc(t('activity.logs.eyebrow'))}</div>
        <div class="activity-logs-count" data-logs-count></div>
      </div>
      <div class="activity-logs-tools">
        <div class="activity-follow" data-act="toggle-follow">
          <span class="activity-follow-label">${esc(t('activity.logs.follow'))}</span>
          <button type="button" class="switch" role="switch" aria-checked="${follow}" aria-label="${esc(t('activity.logs.follow'))}" data-follow-switch></button>
        </div>
        <span class="activity-logs-divider" aria-hidden="true"></span>
        <button type="button" class="btn btn-soft btn-sm" data-act="copy-logs">${icon('copy', 14)}<span>${esc(t('common.action.copy'))}</span></button>
        <button type="button" class="btn btn-soft btn-sm" data-act="refresh-logs">${icon('refresh-cw', 14)}<span>${esc(t('common.action.refresh'))}</span></button>
        <button type="button" class="btn btn-soft btn-sm" data-act="open-logs"${dir ? '' : ' disabled'}>${icon('folder-open', 14)}<span>${esc(t('common.action.openFolder'))}</span></button>
      </div>
    </div>
    <div class="activity-console-wrap">
      <div class="activity-console" data-logs-console tabindex="0" role="log" aria-label="${esc(t('activity.logs.eyebrow'))}">
        <pre class="activity-log-pre" data-logs-pre></pre>
      </div>
      <div class="activity-logs-empty" data-logs-empty${logs.length ? ' hidden' : ''}>
        ${icon('terminal', 26)}
        <div class="activity-logs-empty-title">${esc(t('activity.logs.emptyTitle'))}</div>
        <div class="activity-logs-empty-text">${esc(t('activity.logs.emptyText'))}</div>
      </div>
      <button type="button" class="btn btn-primary btn-sm activity-jump" data-act="jump-latest" hidden>${icon('arrow-down', 14)}<span>${esc(t('activity.logs.jumpLatest'))}</span></button>
    </div>
  </div>`;
}

/* ==========================================================================
   Service mutations (verified against wallpaper-ipc protocol.rs)
   ========================================================================== */
async function cancelJob(id) {
  if (!id) return;
  await api.request({ cmd: 'CANCEL_GENERATION', job_id: id });
  ui.toast.info(t('common.toast.cancelled'));
  await Promise.allSettled([actions.refreshJobs(), actions.refreshStatus(), actions.refreshLogs()]);
}

async function resumeJob(id) {
  if (!id) return;
  await api.request({ cmd: 'CONTINUE_JOB', job_id: id });
  ui.toast.info(t('activity.toast.continueRequested'));
  await Promise.allSettled([actions.refreshJobs(), actions.refreshStatus(), actions.refreshLogs()]);
}

// Loads a finished job's full generation scenario into Studio as an editable draft.
// The history row stays in the queue; nothing is re-enqueued on the service.
function loadScenarioInStudio(id) {
  if (!id) return;
  const s = getState();
  const listed = Array.isArray(s.jobs) ? s.jobs : [];
  const active = s.status?.active_job && typeof s.status.active_job === 'object' ? [s.status.active_job] : [];
  const queued = Array.isArray(s.status?.queued_jobs) ? s.status.queued_jobs : [];
  const job = listed.find((j) => j && j.id === id)
    || active.find((j) => j && j.id === id)
    || queued.find((j) => j && j.id === id);
  if (!job) return;
  const p = job.params || {};
  const draft = {
    prompt: String(p.prompt || ''),
    negative_prompt: String(p.negative_prompt || ''),
    model_id: String(p.model_id || ''),
    width: Number(p.width) || 0,
    height: Number(p.height) || 0,
    steps: Number(p.steps) || 0,
    cfg_scale: p.cfg_scale,
    seed: p.seed,
    sampler: String(p.sampler || 'auto').trim() || 'auto',
    scheduler: String(p.scheduler || 'auto').trim() || 'auto',
    backend: p.backend ? String(p.backend).trim() : 'auto',
    quiet: !!p.quiet,
    fit_desktop: !!p.fit_to_desktop,
    allow_upscale: !!p.allow_upscale,
    loras: Array.isArray(p.loras) ? p.loras.filter((l) => l && l.lora_id).map((l) => ({ lora_id: String(l.lora_id), weight: l.weight })) : [],
    vae_path: typeof p.vae_path === 'string' ? p.vae_path : null,
    vae_decode: ['auto', 'tiled', 'full'].includes(p.vae_decode) ? p.vae_decode : 'auto',
  };
  persistSession('studioDraft', draft);
  navigate('studio');
}

async function removeJob(id) {
  if (!id) return;
  await api.request({ cmd: 'REMOVE_JOB', job_id: id });
  ui.toast.success(t('activity.toast.removed'));
  await Promise.allSettled([actions.refreshJobs(), actions.refreshStatus()]);
}

async function refreshAllManual() {
  await Promise.all([actions.refreshStatus(), actions.refreshJobs(), actions.refreshLogs()]);
  await Promise.allSettled([actions.refreshMetrics(), actions.refreshAppMetrics(), actions.refreshServiceState()]);
  ui.toast.success(t('activity.toast.refreshed'));
}

/* ==========================================================================
   Page definition
   ========================================================================== */
export default {
  icon: 'activity',
  titleKey: 'common.nav.activity',

  mount(root, params) {
    let destroyed = false;
    let pageEl = null;
    let bodyEl = null;
    let tabsApi = null;
    let consoleEl = null;
    let lastOverviewSig = '';
    let lastQueueSig = '';
    let lastLogsText = null;
    let lastBadge = null;
    let lastConn = null;

    const initialTab = params?.tab || params?.section;
    if (TABS.includes(initialTab)) activeTab = initialTab;

    function shellHtml() {
      return `<div class="page-root activity-page">
        <div class="page-inner activity-inner">
          <header class="page-head activity-head">
            <div class="page-head-titles">
              <div class="eyebrow">${esc(t('activity.eyebrow'))}</div>
              <h1 class="page-title activity-title">${esc(t('activity.title'))}</h1>
              <p class="page-sub activity-sub">${esc(t('activity.sub'))}</p>
            </div>
            <div class="page-actions activity-head-actions">
              <span class="activity-conn" data-activity-conn></span>
              <button type="button" class="btn btn-secondary btn-sm activity-refresh" data-act="refresh-all">
                <span class="activity-refresh-icon">${icon('refresh-cw', 15)}</span><span>${esc(t('common.action.refresh'))}</span>
              </button>
            </div>
          </header>
          <div class="activity-tabsbar"><div class="activity-tabs-host" data-activity-tabs></div></div>
          <div class="activity-body" data-activity-body></div>
        </div>
      </div>`;
    }

    function syncHead() {
      const el = root.querySelector('[data-activity-conn]');
      if (!el) return;
      const s = getState();
      const sig = `${s.connected}|${Boolean(s.status)}`;
      if (sig === lastConn) return;
      lastConn = sig;
      const online = Boolean(s.connected && s.status);
      const dot = online ? 'dot-ok' : (s.connected ? 'dot-warn dot-pulse' : (s.status ? 'dot-danger' : 'dot-warn dot-pulse'));
      const label = online ? t('activity.status.online') : (s.connected ? t('activity.status.connecting') : t('activity.status.offline'));
      el.classList.toggle('is-online', online);
      el.classList.toggle('is-offline', !online);
      el.innerHTML = `<span class="dot ${dot}"></span><span>${esc(label)}</span>`;
    }

    function syncBadge() {
      if (!tabsApi) return;
      const n = activeJobCount();
      const badge = n > 0 ? String(n) : '';
      if (badge === lastBadge) return;
      lastBadge = badge;
      tabsApi.setBadge('queue', badge);
    }

    function tabsConfig() {
      const n = activeJobCount();
      return {
        tabs: [
          { id: 'overview', label: t('activity.tab.overview'), icon: 'gauge' },
          { id: 'queue', label: t('activity.tab.queue'), icon: 'layers', badge: n > 0 ? String(n) : '' },
          { id: 'logs', label: t('activity.tab.logs'), icon: 'terminal' },
        ],
        value: activeTab,
        className: 'activity-tabs',
        onChange(id) {
          if (!TABS.includes(id) || id === activeTab) return;
          activeTab = id;
          renderBody({ resetScroll: true });
        },
      };
    }

    function renderAll() {
      const top = pageEl ? pageEl.scrollTop : 0;
      root.innerHTML = shellHtml();
      pageEl = root.querySelector('.activity-page');
      bodyEl = root.querySelector('[data-activity-body]');
      consoleEl = null;
      lastOverviewSig = '';
      lastQueueSig = '';
      lastLogsText = null;
      lastBadge = null;
      lastConn = null;
      tabsApi = createTabs(tabsConfig());
      tabsApi.el.setAttribute('aria-label', t('activity.tabs.aria'));
      root.querySelector('[data-activity-tabs]')?.replaceChildren(tabsApi.el);
      syncHead();
      syncBadge();
      renderBody({ resetScroll: false });
      if (pageEl) pageEl.scrollTop = top;
    }

    function renderBody({ resetScroll = false } = {}) {
      if (!bodyEl) return;
      consoleEl = null;
      lastLogsText = null;
      bodyEl.dataset.tab = activeTab;
      const s = getState();
      if (activeTab === 'overview') {
        bodyEl.innerHTML = overviewHtml(s);
        lastOverviewSig = overviewSig(s);
      } else if (activeTab === 'queue') {
        bodyEl.innerHTML = queueHtml(s);
        lastQueueSig = queueSig(s);
      } else {
        bodyEl.innerHTML = logsHtml(s);
        consoleEl = bodyEl.querySelector('.activity-console');
        updateLogs({ force: true });
      }
      if (resetScroll && pageEl) pageEl.scrollTop = 0;
    }

    function patchQueueProgress(s) {
      const rows = bodyEl.querySelectorAll('[data-job-running]');
      if (!rows.length) return;
      const byId = new Map(jobBuckets(s).jobs.map((j) => [jobIdOf(j), j]));
      rows.forEach((row) => {
        const job = byId.get(row.dataset.jobId);
        if (!job || job.status !== 'running') return;
        const p = jobProgress(job);
        const bar = row.querySelector('[data-qp="bar"]');
        if (bar) {
          bar.classList.toggle('bar-indeterminate', !p.determinate);
          const fill = bar.querySelector('i');
          if (fill) fill.style.width = `${p.pct.toFixed(1)}%`;
        }
        const label = row.querySelector('[data-qp="label"]');
        if (label) label.textContent = p.label;
        const meta = row.querySelector('[data-qp="meta"]');
        if (meta) meta.textContent = progressMeta(p);
      });
    }

    function scrollLogsToBottom() {
      if (consoleEl) consoleEl.scrollTop = consoleEl.scrollHeight;
    }

    function updateJumpButton() {
      const btn = bodyEl?.querySelector('.activity-jump');
      if (!btn) return;
      btn.hidden = prefs.logsFollow !== false || (getState().logs || []).length === 0;
    }

    function setFollow(on, { save = false, scroll = false } = {}) {
      prefs.logsFollow = Boolean(on);
      if (save) savePrefs({ logsFollow: prefs.logsFollow });
      const sw = bodyEl?.querySelector('[data-follow-switch]');
      if (sw) sw.setAttribute('aria-checked', prefs.logsFollow ? 'true' : 'false');
      updateJumpButton();
      if (prefs.logsFollow && scroll) scrollLogsToBottom();
    }

    function updateLogs({ force = false } = {}) {
      if (!consoleEl || !bodyEl) return;
      const logs = getState().logs || [];
      const text = logs.join('\n');
      const changed = force || text !== lastLogsText;
      if (changed) {
        lastLogsText = text;
        const pre = consoleEl.querySelector('[data-logs-pre]');
        if (pre) {
          pre.innerHTML = logs.map((line) => `<span class="activity-log-line${logLineClass(line)}">${esc(line)}</span>`).join('\n');
        }
        const countEl = bodyEl.querySelector('[data-logs-count]');
        if (countEl) countEl.textContent = t('activity.logs.lines', { count: logs.length });
        const emptyEl = bodyEl.querySelector('[data-logs-empty]');
        if (emptyEl) emptyEl.hidden = logs.length > 0;
      }
      updateJumpButton();
      if (changed && prefs.logsFollow !== false && logs.length) scrollLogsToBottom();
    }

    function onScrollCapture(event) {
      const el = event.target;
      if (!(el instanceof HTMLElement) || !el.classList.contains('activity-console')) return;
      if (!consoleEl || el !== consoleEl) return;
      const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight <= 24;
      if (atBottom && prefs.logsFollow === false) setFollow(true, { save: true });
      else if (!atBottom && prefs.logsFollow !== false) setFollow(false, { save: true });
    }

    function toggleFollow() {
      setFollow(prefs.logsFollow === false, { save: true, scroll: true });
    }

    async function copyLogs() {
      const logs = getState().logs || [];
      if (!logs.length) {
        ui.toast.info(t('activity.logs.emptyCopy'));
        return;
      }
      await ui.copyTextToClipboard(logs.join('\n'), t('activity.toast.logsCopied'));
    }

    async function refreshLogsManual() {
      await actions.refreshLogs();
      updateLogs();
      ui.toast.success(t('activity.toast.logsRefreshed'));
    }

    function openLogs() {
      const dir = getState().boot?.logsDir || '';
      if (!dir) {
        ui.toast.warning(t('activity.logs.noFolder'));
        return;
      }
      ui.openFolderWithToast(dir);
    }

    async function clearFinished() {
      const ids = (getState().jobs || []).filter((j) => isTerminal(j.status)).map((j) => j.id);
      if (!ids.length) return;
      const ok = await ui.confirmDialog({
        title: t('activity.confirm.clearTitle'),
        message: t('activity.confirm.clearMessage', { count: ids.length }),
        confirmLabel: t('common.action.clear'),
        cancelLabel: t('common.action.cancel'),
        danger: true,
        icon: 'trash-2',
      });
      if (!ok || destroyed) return;
      // No batch command exists in the protocol: remove terminal rows one by one.
      const results = await Promise.allSettled(ids.map((jobId) => api.request({ cmd: 'REMOVE_JOB', job_id: jobId })));
      const failed = results.filter((r) => r.status === 'rejected');
      if (failed.length) ui.toast.warning(t('activity.toast.clearFailed', { count: failed.length }));
      else ui.toast.success(t('activity.toast.cleared', { count: ids.length }));
      await Promise.allSettled([actions.refreshJobs(), actions.refreshStatus()]);
    }

    async function withBusy(btn, fn) {
      if (!btn || btn.disabled || btn.getAttribute('aria-busy') === 'true') return;
      btn.setAttribute('aria-busy', 'true');
      btn.disabled = true;
      try {
        await fn();
      } catch (err) {
        ui.toast.error(api.humanError(err));
      } finally {
        if (!destroyed) {
          btn.removeAttribute('aria-busy');
          btn.disabled = false;
        }
      }
    }

    async function runAction(act, btn) {
      const id = btn?.dataset?.id || '';
      switch (act) {
        case 'refresh-all': await withBusy(btn, refreshAllManual); break;
        case 'go-studio': navigate('studio'); break;
        case 'continue-job': await withBusy(btn, () => resumeJob(id)); break;
        case 'cancel-job': await withBusy(btn, () => cancelJob(id)); break;
        case 'load-studio': await withBusy(btn, () => loadScenarioInStudio(id)); break;
        case 'remove-job': await withBusy(btn, () => removeJob(id)); break;
        case 'show-image': {
          const job = (getState().jobs || []).find((j) => j.id === id);
          if (job?.image_path) ui.openFolderWithToast(job.image_path, true);
          break;
        }
        case 'clear-finished': await withBusy(btn, clearFinished); break;
        case 'toggle-follow': toggleFollow(); break;
        case 'copy-logs': await copyLogs(); break;
        case 'refresh-logs': await withBusy(btn, refreshLogsManual); break;
        case 'open-logs': openLogs(); break;
        case 'jump-latest': setFollow(true, { save: true, scroll: true }); break;
        default: break;
      }
    }

    function onClick(event) {
      const target = event.target instanceof Element ? event.target.closest('[data-act]') : null;
      if (!target || !root.contains(target)) return;
      runAction(target.dataset.act, target).catch((err) => ui.toast.error(api.humanError(err)));
    }

    function onStore(s, changed) {
      if (destroyed) return;
      if (changed.has('lang')) {
        renderAll();
        return;
      }
      syncHead();
      syncBadge();
      if (!bodyEl) return;
      if (activeTab === 'overview') {
        const sig = overviewSig(s);
        if (sig !== lastOverviewSig) {
          lastOverviewSig = sig;
          bodyEl.innerHTML = overviewHtml(s);
        }
      } else if (activeTab === 'queue') {
        const sig = queueSig(s);
        if (sig !== lastQueueSig) {
          lastQueueSig = sig;
          bodyEl.innerHTML = queueHtml(s);
        } else {
          patchQueueProgress(s);
        }
      } else if (activeTab === 'logs') {
        if (changed.has('boot')) {
          const btn = bodyEl.querySelector('[data-act="open-logs"]');
          if (btn) btn.disabled = !s.boot?.logsDir;
        }
        if (changed.has('logs')) updateLogs();
      }
    }

    root.addEventListener('click', onClick);
    root.addEventListener('scroll', onScrollCapture, true);
    renderAll();
    const unsub = subscribe(onStore);

    return {
      destroy() {
        if (destroyed) return;
        destroyed = true;
        unsub();
        root.removeEventListener('click', onClick);
        root.removeEventListener('scroll', onScrollCapture, true);
        root.innerHTML = '';
      },
      onNavigate(next) {
        if (destroyed) return;
        const tab = next?.tab || next?.section;
        if (!TABS.includes(tab)) return;
        if (tab === activeTab) {
          if (pageEl) pageEl.scrollTop = 0;
          return;
        }
        activeTab = tab;
        if (tabsApi) tabsApi.setValue(activeTab);
        renderBody({ resetScroll: true });
      },
    };
  },
};
