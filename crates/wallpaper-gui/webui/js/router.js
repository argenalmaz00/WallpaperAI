// Navigation facade so page modules can navigate without importing app.js.

let handler = null;
let pending = null;

export function setRouter(fn) {
  handler = fn;
  if (pending) {
    const p = pending;
    pending = null;
    handler(p.page, p.params);
  }
}

export const PAGES = ['studio', 'history', 'schedules', 'activity', 'settings', 'weather', 'setup'];

export function navigate(page, params = {}) {
  const target = PAGES.includes(page) ? page : 'studio';
  if (handler) handler(target, params);
  else pending = { page: target, params };
}

export function currentPage() {
  return window.__wpPage || 'studio';
}
