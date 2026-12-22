// Weather — an honest "coming soon" page. Weather-driven moods are not part of
// this version, so there is nothing to configure here: only real navigation.

import { icon } from '../icons.js';
import { register, t } from '../i18n.js';
import { subscribe } from '../store.js';
import { navigate } from '../router.js';
import { esc } from '../format.js';

/* ==========================================================================
   Strings
   ========================================================================== */
register('weather', {
  en: {
    eyebrow: 'Atmosphere',
    title: 'Weather',
    sub: 'Weather-driven wallpaper moods are planned for a future release.',
    heroEyebrow: 'In development',
    heroTitle: 'Weather is coming',
    heroText: 'Weather-based moods aren’t available in this version yet. Wallpaper AI already generates wallpapers fully offline, and schedules refresh your desktop on their own.',
    actionStudio: 'Open Studio',
    actionSchedules: 'Open schedules',
    ideasLabel: 'Planned inspiration',
    ideasNote: 'Concepts only — not settings yet.',
    ideaRain: 'Rainy evenings',
    ideaClear: 'Clear mornings',
    ideaSnow: 'First snow',
  },
  ru: {
    eyebrow: 'Атмосфера',
    title: 'Погода',
    sub: 'Погодные сцены для обоев появятся в одном из будущих обновлений.',
    heroEyebrow: 'В разработке',
    heroTitle: 'Погода скоро',
    heroText: 'Погодных сцен в этой версии ещё нет. Wallpaper AI уже сейчас работает полностью офлайн, а расписания сами обновляют обои на рабочем столе.',
    actionStudio: 'Открыть студию',
    actionSchedules: 'Открыть расписания',
    ideasLabel: 'Идеи для будущих сцен',
    ideasNote: 'Пока только задумки — не настройки.',
    ideaRain: 'Дождливые вечера',
    ideaClear: 'Ясные утра',
    ideaSnow: 'Первый снег',
  },
});

/* ==========================================================================
   Template
   ========================================================================== */
function template() {
  const ideas = [
    { icon: 'cloud-rain', label: t('weather.ideaRain') },
    { icon: 'sun-medium', label: t('weather.ideaClear') },
    { icon: 'snowflake', label: t('weather.ideaSnow') },
  ];
  return `
    <div class="page-root weather-page">
      <div class="page-inner weather-inner">
        <header class="page-head weather-head">
          <div class="page-head-titles">
            <div class="eyebrow">${esc(t('weather.eyebrow'))}</div>
            <h1 class="page-title">${esc(t('weather.title'))}</h1>
            <p class="page-sub">${esc(t('weather.sub'))}</p>
          </div>
        </header>

        <section class="weather-hero" aria-labelledby="weather-hero-title">
          <div class="weather-sky" aria-hidden="true">
            <span class="weather-sun"></span>
            <span class="weather-moon"></span>
            <span class="weather-cloud weather-cloud-a"></span>
            <span class="weather-cloud weather-cloud-b"></span>
            <span class="weather-cloud weather-cloud-c"></span>
            <span class="weather-horizon"></span>
          </div>

          <div class="weather-hero-inner">
            <div class="weather-glyphs" aria-hidden="true">
              <span class="weather-glyph weather-glyph-sun">${icon('cloud-sun', 24)}</span>
              <span class="weather-glyph weather-glyph-moon">${icon('cloud-moon', 24)}</span>
              <span class="weather-glyph weather-glyph-rain">${icon('cloud-rain', 24)}</span>
            </div>
            <span class="weather-chip">${icon('sparkle', 12)}${esc(t('weather.heroEyebrow'))}</span>
            <h2 class="weather-hero-title" id="weather-hero-title">${esc(t('weather.heroTitle'))}</h2>
            <p class="weather-hero-text">${esc(t('weather.heroText'))}</p>
            <div class="weather-actions">
              <button type="button" class="btn btn-primary btn-lg" data-weather-go="studio">
                ${icon('sparkles', 17)}<span>${esc(t('weather.actionStudio'))}</span>
              </button>
              <button type="button" class="btn btn-secondary btn-lg" data-weather-go="schedules">
                ${icon('calendar-clock', 17)}<span>${esc(t('weather.actionSchedules'))}</span>
              </button>
            </div>
          </div>

          <div class="weather-ideas">
            <div class="weather-ideas-head">
              <span class="eyebrow">${esc(t('weather.ideasLabel'))}</span>
              <span class="weather-ideas-note">${esc(t('weather.ideasNote'))}</span>
            </div>
            <div class="weather-idea-list" role="list">
              ${ideas.map((idea) => `
                <span class="weather-idea" role="listitem">
                  ${icon(idea.icon, 14)}<span>${esc(idea.label)}</span>
                </span>`).join('')}
            </div>
          </div>
        </section>
      </div>
    </div>`;
}

/* ==========================================================================
   Page definition
   ========================================================================== */
export default {
  icon: 'cloud-sun',
  titleKey: 'common.nav.weather',

  mount(root) {
    let destroyed = false;
    let scroller = null;

    function render() {
      root.innerHTML = template();
      scroller = root.querySelector('.weather-page');
    }

    function onClick(event) {
      const btn = event.target.closest?.('[data-weather-go]');
      if (!btn || !root.contains(btn)) return;
      const target = btn.dataset.weatherGo;
      if (target === 'studio' || target === 'schedules') navigate(target);
    }

    root.addEventListener('click', onClick);

    const unsub = subscribe((_state, changed) => {
      if (destroyed) return;
      if (!changed.has('lang')) return;
      const top = scroller ? scroller.scrollTop : 0;
      render();
      if (scroller) scroller.scrollTop = top;
    });

    render();

    return {
      destroy() {
        if (destroyed) return;
        destroyed = true;
        unsub();
        root.removeEventListener('click', onClick);
      },
    };
  },
};
