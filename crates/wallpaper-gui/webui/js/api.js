// Bridge to the Rust side. Everything that is not the service IPC goes through
// the Tauri commands defined in src/main.rs. No Tauri plugins are required.

import { t } from './i18n.js';

function getInvoke() {
  const tauri = window.__TAURI__;
  if (tauri && tauri.core && typeof tauri.core.invoke === 'function') {
    return tauri.core.invoke.bind(tauri.core);
  }
  return null;
}

export function bridgeAvailable() {
  return getInvoke() !== null;
}

export async function invoke(cmd, args) {
  const fn = getInvoke();
  if (!fn) {
    const err = new ApiError('bridge', t('common.errors.bridge'));
    throw err;
  }
  try {
    return await fn(cmd, args || {});
  } catch (raw) {
    throw normalizeError(raw);
  }
}

export class ApiError extends Error {
  constructor(kind, message, raw) {
    super(message);
    this.name = 'ApiError';
    this.kind = kind;
    this.raw = raw;
  }
}

// While the service is doing its heavy startup work it answers Ping, but all
// other IPC requests fail with code "starting" (or arrive as raw "starting").
const STARTING_TEXT = /\bstarting\b|\[starting\]/i;

export function isStartingError(err) {
  if (!err) return false;
  if (typeof err === 'string') return STARTING_TEXT.test(err);
  return err.kind === 'starting' || STARTING_TEXT.test(String(err.message ?? ''));
}

function normalizeError(raw) {
  if (raw instanceof ApiError) return raw;
  let text = '';
  if (typeof raw === 'string') text = raw;
  else if (raw && typeof raw.message === 'string') text = raw.message;
  else text = String(raw ?? '');

  if (text === 'unavailable') return new ApiError('unavailable', t('common.errors.unavailable'), raw);
  if (text === 'timeout') return new ApiError('timeout', t('common.errors.timeout'), raw);
  if (text === 'missing') return new ApiError('missing', t('common.errors.missing'), raw);
  if (text.startsWith('invalid:')) return new ApiError('invalid', t('common.errors.invalid', { message: text.slice(8) }), raw);
  if (text.startsWith('protocol:')) return new ApiError('protocol', t('common.errors.protocol', { message: text.slice(9) }), raw);
  if (STARTING_TEXT.test(text)) return new ApiError('starting', t('common.errors.starting'), raw);
  if (text.startsWith('service:')) return new ApiError('service', stripCode(text.slice(8)), raw);
  return new ApiError('unknown', text || t('common.errors.unknown'), raw);
}

/** Service errors arrive as "[code] message" over IPC. */
export function stripCode(message) {
  return String(message ?? '').replace(/^\[[^\]]+\]\s*/, '');
}

/** Localized, human friendly error text for toasts and inline messages. */
export function humanError(err) {
  if (!err) return t('common.errors.unknown');
  const kind = err instanceof ApiError ? err.kind : (typeof err === 'object' ? err.kind : null);
  if (kind === 'starting') return t('common.errors.starting');
  if (kind === 'unavailable' || kind === 'io') return t('common.errors.unavailable');
  if (kind === 'timeout') return t('common.errors.timeout');
  if (err instanceof ApiError) return translateServerMessage(err.message);
  if (typeof err === 'string') {
    if (STARTING_TEXT.test(err)) return t('common.errors.starting');
    return translateServerMessage(stripCode(err));
  }
  if (err.message) {
    if (STARTING_TEXT.test(String(err.message))) return t('common.errors.starting');
    return translateServerMessage(stripCode(err.message));
  }
  return t('common.errors.unknown');
}

// A few validation messages produced by wallpaper-core; the UI validates first,
// so this is only a safety net.
const serverMessages = {
  ru: {
    'Prompt must not be empty': 'Введите prompt',
    'Prompt is too long (max 8000 characters)': 'Слишком длинный prompt (максимум 8000 символов)',
    'Image size must be at least 64x64': 'Минимальный размер изображения — 64×64',
    'Image size is too large (max 8192x8192)': 'Максимальный размер изображения — 8192×8192',
    'Width and height must be multiples of 8': 'Ширина и высота должны быть кратны 8',
    'Steps must be between 1 and 150': 'Steps — от 1 до 150',
    'CFG scale must be between 0 and 30': 'CFG scale — от 0 до 30',
    'Resolution is too large: memory requirements would be excessive': 'Слишком большое разрешение: не хватит памяти',
    'At most 16 LoRA adapters can be attached to one generation': 'К одной генерации можно прикрепить не больше 16 LoRA',
    'LoRA weight must be between -4.0 and 4.0': 'Вес LoRA должен быть от −4 до 4',
    'Schedule name must not be empty': 'Укажите название расписания',
    'Time must be in HH:MM format': 'Укажите время в формате ЧЧ:ММ',
    'Date must be in YYYY-MM-DD format': 'Укажите дату в формате ГГГГ-ММ-ДД',
    'Select at least one weekday': 'Выберите хотя бы один день недели',
    'Interval must be at least 1 minute': 'Интервал — не меньше 1 минуты',
    'CPU condition must be between 0 and 100 percent': 'Загрузка CPU должна быть от 0 до 100%',
    'Minimum idle minutes must be at least 1': 'Минимальное время простоя — не меньше 1 минуты',
    'The selected date/time is in the past': 'Выбранные дата и время уже прошли',
  },
};

export function translateServerMessage(message) {
  const text = String(message ?? '');
  const lang = document.documentElement.lang === 'ru' ? 'ru' : 'en';
  if (lang !== 'ru') return text;
  if (serverMessages.ru[text]) return serverMessages.ru[text];
  // Dynamic "Continue anyway" resource refusals from the service.
  let m = text.match(/^Cannot continue the paused job: critical free RAM: (\d+) MB available, below the (\d+) MB critical threshold\. Close memory-heavy applications and try again\.$/);
  if (m) return `Нельзя продолжить задачу: свободной RAM ${m[1]} МБ — меньше критических ${m[2]} МБ. Закройте требовательные к памяти программы и попробуйте снова.`;
  m = text.match(/^Cannot continue the paused job: free RAM (\d+) MB is below the (\d+) MB limit\. Close memory-heavy applications and try again\.$/);
  if (m) return `Нельзя продолжить задачу: свободной RAM ${m[1]} МБ — меньше лимита ${m[2]} МБ. Закройте требовательные к памяти программы и попробуйте снова.`;
  return text;
}

function throwIfError(response) {
  if (response && response.kind === 'ERROR') {
    if (response.code === 'starting') {
      throw new ApiError('starting', t('common.errors.starting'), response);
    }
    throw new ApiError('service', stripCode(response.message || 'Unknown error'), response);
  }
  return response;
}

/**
 * Sends one wallpaper_ipc::Request. Returns the parsed Response of a non-error
 * kind; service ERROR responses are thrown as ApiError with kind "service"
 * ("starting" while the service is still loading).
 */
export async function request(req, timeoutMs) {
  const args = { request: req };
  if (timeoutMs !== undefined && timeoutMs !== null) args.timeout = Math.round(timeoutMs);
  const response = await invoke('ipc', args);
  return throwIfError(response);
}

/* ------------------------------ App / window ------------------------------ */
export const bootstrap = () => invoke('bootstrap');
export const appReady = () => invoke('app_ready').catch(() => {});
export const quitApp = () => invoke('quit_app');
export const setCloseToTray = (enabled) => invoke('set_close_to_tray', { enabled }).catch(() => {});
export const windowAction = (action) => invoke('window_action', { action });
export const showSystemMenu = () => invoke('show_system_menu');
export const serviceState = () => invoke('service_state');
export const startService = () => invoke('start_service');
export const ensureAgent = () => invoke('ensure_agent').catch(() => null);
export const pickFile = (kind, multiple = false, title = null) => invoke('pick_file', { kind, multiple, title });
export const pickFolder = (title = null) => invoke('pick_folder', { title });
export const saveImage = (source, suggested, title = null) => invoke('save_image', { source, suggested, title });
export const copyText = (text) => invoke('copy_text', { text });
export const copyImage = (path) => invoke('copy_image', { path });
export const openPath = (path, reveal = false) => invoke('open_path', { path, reveal });

/* --------------------------- Application updates -------------------------- */
export const updateStatus = () => invoke('update_status');
export const updateCheck = () => invoke('update_check');
export const updateDownload = () => invoke('update_download');
export const updateCancelDownload = () => invoke('update_cancel_download');
export const updateDiscard = () => invoke('update_discard');
export const updateInstall = () => invoke('update_install');

export function systemLanguage() {
  const nav = (navigator.languages && navigator.languages[0]) || navigator.language || 'en';
  return String(nav).toLowerCase().startsWith('ru') ? 'ru' : 'en';
}
