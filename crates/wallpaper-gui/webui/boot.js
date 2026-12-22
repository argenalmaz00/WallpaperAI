// Classic (non-module) safety net. The app normally calls app_ready() itself
// once the first screen is painted; if a module fails to load on an outdated
// WebView2 runtime, reveal the window with an explanation instead of leaving
// it hidden forever.
(function () {
  window.__WP_BOOTED = false;

  function fallback() {
    if (window.__WP_BOOTED) return;
    var sub = document.getElementById('splash-sub');
    if (sub) {
      sub.textContent = 'Не удалось загрузить интерфейс. Проверьте, что установлен Microsoft Edge WebView2 Runtime, и перезапустите Wallpaper AI.';
    }
    var dots = document.querySelector('.splash-dots');
    if (dots) dots.style.display = 'none';
    try {
      if (window.__TAURI__ && window.__TAURI__.core) {
        window.__TAURI__.core.invoke('app_ready');
      }
    } catch (e) { /* nothing else we can do here */ }
    window.__WP_BOOTED = true;
  }

  function arm() {
    setTimeout(fallback, 4500);
  }
  if (document.readyState === 'complete') arm();
  else window.addEventListener('load', arm);
})();
