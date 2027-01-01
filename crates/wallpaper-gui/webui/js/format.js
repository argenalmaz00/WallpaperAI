// Formatting helpers shared by all pages. All date/time output is local time.

const encoder = new TextEncoder();

export function escapeHtml(value) {
  if (value === null || value === undefined) return '';
  return String(value)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

export const esc = escapeHtml;

/**
 * Local image URL served by the Rust `wallpaper:` URI scheme (hex of the UTF-8 path).
 * Pass `{ thumb: 480 }` to get a cached JPEG thumbnail no larger than 480px.
 */
export function imageUrl(path, opts = null) {
  if (!path) return '';
  let hex = '';
  for (const byte of encoder.encode(String(path))) {
    hex += byte.toString(16).padStart(2, '0');
  }
  const query = opts && opts.thumb ? `?w=${Math.round(Number(opts.thumb) || 480)}` : '';
  return `http://wallpaper.localhost/${hex}${query}`;
}

export function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}

export function roundTo8(value) {
  return Math.max(8, Math.round(Number(value) / 8) * 8);
}

export function basename(path) {
  if (!path) return '';
  const parts = String(path).split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

export function dirname(path) {
  if (!path) return '';
  const s = String(path);
  const idx = Math.max(s.lastIndexOf('\\'), s.lastIndexOf('/'));
  return idx > 0 ? s.slice(0, idx) : s;
}

export function isTerminal(status) {
  return status === 'completed' || status === 'failed' || status === 'cancelled' || status === 'interrupted';
}

/** Old-GUI style elapsed time: "12s", "1:05", "1:02:03". */
export function fmtDuration(ms) {
  const total = Math.max(0, Math.round((Number(ms) || 0) / 1000));
  if (total < 60) return `${total}s`;
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  return `${m}:${String(s).padStart(2, '0')}`;
}

/** Compact duration from milliseconds: "850 ms", "12 с", "3 мин 20 с". */
export function fmtDurationLong(ms, lang = 'en') {
  const total = Math.max(0, Number(ms) || 0);
  const ru = lang === 'ru';
  if (total < 1000) return `${Math.round(total)} ${ru ? 'мс' : 'ms'}`;
  const sec = Math.round(total / 1000);
  if (sec < 60) return `${sec} ${ru ? 'с' : 's'}`;
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  if (m < 60) return ru ? `${m} мин${s ? ` ${s} с` : ''}` : `${m}m${s ? ` ${s}s` : ''}`;
  const h = Math.floor(m / 60);
  const rm = m % 60;
  return ru ? `${h} ч${rm ? ` ${rm} мин` : ''}` : `${h}h${rm ? ` ${rm}m` : ''}`;
}

/** Uptime clock: "HH:MM:SS", with days prefix when long. */
export function fmtUptime(totalSec, lang = 'en') {
  const total = Math.max(0, Math.floor(Number(totalSec) || 0));
  const d = Math.floor(total / 86400);
  const h = Math.floor((total % 86400) / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const clock = `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  if (d > 0) return lang === 'ru' ? `${d} д ${clock}` : `${d}d ${clock}`;
  return clock;
}

export function fmtBytes(bytes, digits = 1) {
  const n = Number(bytes) || 0;
  if (n < 1024) return `${Math.max(0, Math.round(n))} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let value = n / 1024;
  let idx = 0;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx += 1;
  }
  const fixed = value >= 100 ? 0 : value >= 10 ? Math.min(1, digits) : digits;
  return `${value.toFixed(fixed)} ${units[idx]}`;
}

export function fmtNumber(value) {
  const n = Number(value);
  if (!Number.isFinite(n)) return '0';
  return n.toLocaleString('en-US', { maximumFractionDigits: 1 });
}

export function fmtPercent(value) {
  const n = Number(value);
  if (!Number.isFinite(n)) return '0%';
  return `${n >= 10 ? Math.round(n) : n.toFixed(1)}%`;
}

export function fmtWeight(value) {
  const n = Number(value);
  if (!Number.isFinite(n)) return '1.00';
  return n.toFixed(2);
}

export function parseLocale(lang) {
  return lang === 'ru' ? 'ru-RU' : 'en-US';
}

export function parseDate(value) {
  if (!value) return null;
  if (value instanceof Date) return value;
  const d = new Date(value);
  return Number.isNaN(d.getTime()) ? null : d;
}

/** "22 дек., 14:05" / "Dec 22, 14:05" */
export function fmtDateTime(value, lang = 'en') {
  const d = parseDate(value);
  if (!d) return '—';
  try {
    return new Intl.DateTimeFormat(parseLocale(lang), {
      day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit',
    }).format(d).replace(',', lang === 'ru' ? ',' : ',');
  } catch {
    return d.toLocaleString();
  }
}

export function fmtDate(value, lang = 'en') {
  const d = parseDate(value);
  if (!d) return '—';
  try {
    return new Intl.DateTimeFormat(parseLocale(lang), { day: 'numeric', month: 'long', year: 'numeric' }).format(d);
  } catch {
    return d.toLocaleDateString();
  }
}

export function fmtTime(value, lang = 'en') {
  const d = parseDate(value);
  if (!d) return '—';
  try {
    return new Intl.DateTimeFormat(parseLocale(lang), { hour: '2-digit', minute: '2-digit' }).format(d);
  } catch {
    return d.toLocaleTimeString();
  }
}

/** Short relative phrase: "через 2 ч 10 мин" / "in 2h 10m", "5 мин назад" / "5m ago". */
export function fmtRelative(value, lang = 'en', now = Date.now()) {
  const d = parseDate(value);
  if (!d) return '—';
  const diffMs = d.getTime() - now;
  const future = diffMs >= 0;
  const total = Math.round(Math.abs(diffMs) / 1000);
  const ru = lang === 'ru';
  const parts = [];
  const dDays = Math.floor(total / 86400);
  const h = Math.floor((total % 86400) / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (dDays > 0) {
    parts.push(ru ? `${dDays} д` : `${dDays}d`);
    if (h > 0) parts.push(ru ? `${h} ч` : `${h}h`);
  } else if (h > 0) {
    parts.push(ru ? `${h} ч` : `${h}h`);
    if (m > 0) parts.push(ru ? `${m} мин` : `${m}m`);
  } else if (m > 0) {
    parts.push(ru ? `${m} мин` : `${m}m`);
  } else if (s > 2) {
    parts.push(ru ? `${s} с` : `${s}s`);
  }
  if (parts.length === 0) return ru ? (future ? 'меньше чем через минуту' : 'только что') : (future ? 'in a moment' : 'just now');
  if (future) return ru ? `через ${parts.join(' ')}` : `in ${parts.join(' ')}`;
  return ru ? `${parts.join(' ')} назад` : `${parts.join(' ')} ago`;
}

/** Compact countdown for badges and list rows. */
export function fmtCountdown(value, lang = 'en', now = Date.now()) {
  const d = parseDate(value);
  if (!d) return '—';
  const diff = d.getTime() - now;
  if (diff <= 0) return lang === 'ru' ? 'вот-вот' : 'any moment';
  const total = Math.round(diff / 1000);
  const ru = lang === 'ru';
  const days = Math.floor(total / 86400);
  const h = Math.floor((total % 86400) / 3600);
  const m = Math.floor((total % 3600) / 60);
  if (days > 0) return ru ? `${days} д ${h} ч` : `${days}d ${h}h`;
  if (h > 0) return ru ? `${h} ч ${m} мин` : `${h}h ${m}m`;
  if (m > 0) return ru ? `${m} мин` : `${m}m`;
  return ru ? '< 1 мин' : '< 1m';
}

/** "1:23" from seconds. */
export function fmtSeconds(sec) {
  const total = Math.max(0, Math.round(Number(sec) || 0));
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${m}:${String(s).padStart(2, '0')}`;
}

export function pad2(n) {
  return String(n).padStart(2, '0');
}

/** Local date string YYYY-MM-DD offset by days (default tomorrow). */
export function isoDate(offsetDays = 0, from = new Date()) {
  const d = new Date(from.getFullYear(), from.getMonth(), from.getDate() + offsetDays);
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
}

/**
 * Northern-hemisphere calendar season for a local date, matching the scheduler's
 * `current_season` month ranges (Mar–May spring, Jun–Aug summer, Sep–Nov autumn,
 * Dec–Feb winter).
 */
export function calendarSeason(date = new Date()) {
  const d = date instanceof Date ? date : new Date(date);
  const month = Number.isNaN(d.getTime()) ? new Date().getMonth() : d.getMonth();
  if (month >= 2 && month <= 4) return 'spring';
  if (month >= 5 && month <= 7) return 'summer';
  if (month >= 8 && month <= 10) return 'autumn';
  return 'winter';
}

/**
 * Effective season for a hemisphere: the southern hemisphere flips the northern
 * calendar season (spring ↔ autumn, summer ↔ winter), matching the scheduler's
 * seasonal prompt mapping.
 */
export function effectiveSeason(hemisphere = 'north', date = new Date()) {
  const season = calendarSeason(date);
  if (String(hemisphere || '').toLowerCase() !== 'south') return season;
  return { spring: 'autumn', summer: 'winter', autumn: 'spring', winter: 'summer' }[season];
}

export function uid(prefix = 'id') {
  return `${prefix}-${Math.random().toString(36).slice(2, 9)}`;
}

export function debounce(fn, ms = 250) {
  let t = null;
  const wrapped = (...args) => {
    clearTimeout(t);
    t = setTimeout(() => fn(...args), ms);
  };
  wrapped.cancel = () => clearTimeout(t);
  return wrapped;
}

export function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/** Parse a float accepting comma as a decimal separator. Returns NaN when invalid. */
export function parseNum(value) {
  if (typeof value === 'number') return value;
  const text = String(value ?? '').trim().replace(',', '.');
  if (text === '' || text === '-' || text === '.') return NaN;
  return Number(text);
}

export function parseIntStrict(value) {
  if (typeof value === 'number') return Number.isInteger(value) ? value : NaN;
  const text = String(value ?? '').trim();
  if (!/^-?\d+$/.test(text)) return NaN;
  return Number(text);
}

/** human-friendly job status → {labelKey, tone} — translation is done by callers via t(`status.${status}`). */
export function statusTone(status) {
  switch (status) {
    case 'completed': case 'ready': case 'online': return 'ok';
    case 'running': return 'accent';
    case 'queued': return 'info';
    case 'failed': case 'unsupported': return 'danger';
    case 'cancelled': case 'interrupted': return 'warn';
    case 'missing': return 'danger';
    default: return 'neutral';
  }
}
