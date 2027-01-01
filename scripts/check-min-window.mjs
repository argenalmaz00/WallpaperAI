#!/usr/bin/env node
// Minimum-window regression checks: the Tauri window must not be resizable
// below a usable size, and the responsive CSS that keeps the shell and pages
// usable there must stay in place.
//
// Usable minimum (verified with a Playwright audit against the mock harness at
// 1024x720 in EN/RU): titlebar controls stay visible, the sidebar collapses to
// its 72px rail at <=1120px, Studio switches to stacked/scrolling layouts at
// <=1040px/<=1000px, and every page scrolls vertically without horizontal
// overflow. 1024x720 also fits common 1366x768 laptop screens.
// Run with: node scripts/check-min-window.mjs
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const read = (rel) => fs.readFileSync(path.join(root, rel), 'utf8');

const USABLE_MIN = { width: 1024, height: 720 };
const LAPTOP_MAX = { width: 1366, height: 768 };
const STYLE_DIR = 'crates/wallpaper-gui/webui/styles';

const errors = [];
const fail = (msg) => errors.push(msg);

// ---------------------------------------------------------------------------
// Minimal CSS rule parser: turns a stylesheet into leaf rules with preludes.
// ---------------------------------------------------------------------------
function parseRules(css) {
  const clean = css.replace(/\/\*[\s\S]*?\*\//g, '');
  const walk = (text) => {
    const out = [];
    let i = 0;
    let prelude = '';
    while (i < text.length) {
      const ch = text[i];
      if (ch === '{') {
        let depth = 1;
        let j = i + 1;
        while (j < text.length && depth > 0) {
          if (text[j] === '{') depth += 1;
          else if (text[j] === '}') depth -= 1;
          j += 1;
        }
        const body = text.slice(i + 1, j - 1);
        const p = prelude.trim().replace(/\s+/g, ' ');
        if (p) {
          const children = body.includes('{') ? walk(body) : [];
          out.push({ prelude: p, body, children });
        }
        prelude = '';
        i = j;
      } else {
        prelude += ch;
        i += 1;
      }
    }
    return out;
  };
  return walk(clean);
}

const flatten = (rules) => rules.flatMap((r) => [r, ...flatten(r.children)]).filter((r) => !r.children.length);
const isMedia = (r) => /^@media\b/.test(r.prelude);

function rulesFor(rules, file) {
  const parsed = parseRules(rules);
  const all = flatten(parsed);
  const selectors = (r) => r.prelude.split(',').map((s) => s.trim()).filter(Boolean);
  const escapeRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  // Match a selector as a whole compound/class token: `.foo` matches `.foo`,
  // `.foo:hover`, `.foo .bar`, `.foo.bar` but not `.foo-hint` or `.foo::part`.
  const selectorHas = (r, needle) => {
    const re = new RegExp(`(^|[\\s>+~])${escapeRe(needle)}(?=$|[\\s>+~.#\\[]|:(?!:))`);
    return selectors(r).some((s) => re.test(s));
  };
  const decl = (r, pattern) => pattern.test(r.body);

  return {
    parsed,
    all,
    // All leaf rules that live in an `@media (max-width: Npx)` block.
    media(maxWidth) {
      const out = [];
      for (const r of parsed) {
        const m = r.prelude.match(/^@media\s*\(\s*max-width\s*:\s*(\d+)px\s*\)$/);
        if (m && Number(m[1]) === maxWidth) out.push(...flatten(r.children));
      }
      return out;
    },
    mediaWidths() {
      return [...new Set(parsed.filter(isMedia).map((r) => {
        const m = r.prelude.match(/^@media\s*\(\s*max-width\s*:\s*(\d+)px\s*\)$/);
        return m ? Number(m[1]) : null;
      }).filter((n) => n !== null))].sort((a, b) => b - a);
    },
    // True if some rule with a matching selector in `list` declares pattern.
    has(list, selector, pattern, label) {
      const ok = list.some((r) => selectorHas(r, selector) && decl(r, pattern));
      if (!ok) fail(`${file}: missing rule \`${selector}\` with ${label}`);
      return ok;
    },
    // Fail if any rule in `list` matching selector declares pattern (e.g. display: none).
    none(list, selector, pattern, label) {
      for (const r of list) {
        if (selectorHas(r, selector) && decl(r, pattern)) {
          fail(`${file}: \`${selector}\` must not ${label} (found in "${r.prelude}")`);
        }
      }
    },
  };
}

// ---------------------------------------------------------------------------
// 1. Tauri window configuration.
// ---------------------------------------------------------------------------
const confRel = 'crates/wallpaper-gui/tauri.conf.json';
let conf = null;
try {
  conf = JSON.parse(read(confRel));
} catch (err) {
  fail(`${confRel}: invalid JSON (${err.message})`);
}
if (conf) {
  const windows = conf?.app?.windows;
  const win = Array.isArray(windows) ? (windows.find((w) => w.label === 'main') || windows[0]) : null;
  if (!win) fail(`${confRel}: app.windows is missing the main window`);
  else {
    const { width, height, minWidth, minHeight, resizable } = win;
    for (const [key, value] of Object.entries({ width, height, minWidth, minHeight })) {
      if (!Number.isInteger(value) || value <= 0) fail(`${confRel}: window.${key} must be a positive integer (got ${JSON.stringify(value)})`);
    }
    if (minWidth < USABLE_MIN.width) fail(`${confRel}: minWidth ${minWidth} is below the usable minimum ${USABLE_MIN.width}px`);
    if (minHeight < USABLE_MIN.height) fail(`${confRel}: minHeight ${minHeight} is below the usable minimum ${USABLE_MIN.height}px`);
    if (minWidth > LAPTOP_MAX.width) fail(`${confRel}: minWidth ${minWidth} exceeds common laptop width ${LAPTOP_MAX.width}px`);
    if (minHeight > LAPTOP_MAX.height) fail(`${confRel}: minHeight ${minHeight} exceeds common laptop height ${LAPTOP_MAX.height}px`);
    if (width < minWidth) fail(`${confRel}: default width ${width} is smaller than minWidth ${minWidth}`);
    if (height < minHeight) fail(`${confRel}: default height ${height} is smaller than minHeight ${minHeight}`);
    if (resizable !== true) fail(`${confRel}: main window should stay resizable (within min/max bounds)`);
  }
}

// ---------------------------------------------------------------------------
// 2. Stylesheet brace sanity (the responsive checks below rely on clean blocks).
// ---------------------------------------------------------------------------
const walkStyles = (dir) => fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
  const full = path.join(dir, entry.name);
  return entry.isDirectory() ? walkStyles(full) : [full];
});
for (const file of walkStyles(path.join(root, STYLE_DIR)).filter((f) => f.endsWith('.css'))) {
  const css = fs.readFileSync(file, 'utf8');
  let depth = 0;
  for (const ch of css) {
    if (ch === '{') depth += 1;
    if (ch === '}') depth -= 1;
  }
  if (depth !== 0) fail(`${path.relative(root, file)}: unbalanced CSS braces (end depth ${depth})`);
}

// ---------------------------------------------------------------------------
// 3. Shell: titlebar window controls never disappear; sidebar collapses to a rail.
// ---------------------------------------------------------------------------
{
  const file = `${STYLE_DIR}/shell.css`;
  const css = rulesFor(read(file), file);
  const minWinBtn = 36;

  css.has(css.all, '.win-controls', /display\s*:\s*flex/, 'display: flex');
  css.has(css.all, '.win-btn', /width\s*:\s*44px/, 'width: 44px');
  // Window controls must remain present and sized at every breakpoint.
  css.none(css.all, '.win-controls', /(display\s*:\s*none|visibility\s*:\s*hidden|opacity\s*:\s*0\b)/, 'be hidden');
  css.none(css.all, '.win-btn', /(display\s*:\s*none|visibility\s*:\s*hidden|opacity\s*:\s*0\b)/, 'be hidden');
  for (const r of css.all) {
    const isWinBtn = r.prelude.split(',').some((s) => s.trim() === '.win-btn');
    if (!isWinBtn) continue;
    const m = r.body.match(/(?:^|;|\s)width\s*:\s*(\d+)px/);
    if (m && Number(m[1]) < minWinBtn) fail(`${file}: .win-btn width ${m[1]}px is below the ${minWinBtn}px usable hit target`);
  }

  // <=1120px: sidebar collapses to the icon rail instead of squeezing the page.
  const m1120 = css.media(1120);
  if (!m1120.length) fail(`${file}: missing @media (max-width: 1120px) sidebar collapse rules`);
  css.has(m1120, '.sidebar', /width\s*:\s*var\(--sidebar-w-collapsed\)/, 'width: var(--sidebar-w-collapsed)');
  css.has(m1120, '.nav-label', /display\s*:\s*none/, 'display: none');
  css.has(m1120, '.side-service-text', /display\s*:\s*none/, 'display: none');
  css.has(m1120, '.nav-item', /justify-content\s*:\s*center/, 'justify-content: center');

  // <=900px: titlebar de-clutters labels before touching the window controls.
  const m900 = css.media(900);
  if (!m900.length) fail(`${file}: missing @media (max-width: 900px) titlebar compaction rules`);
  css.has(m900, '.tb-drag-hint', /display\s*:\s*none/, 'display: none');
  css.has(m900, '.tb-cmd-label', /display\s*:\s*none/, 'display: none');

  // <=640px: window buttons stay tappable, only the command chip is hidden.
  const m640 = css.media(640);
  if (!m640.length) fail(`${file}: missing @media (max-width: 640px) shell rules`);
  css.has(m640, '.win-btn', /width\s*:\s*38px/, 'width: 38px');
  css.has(m640, '.tb-cmd', /display\s*:\s*none/, 'display: none');
}

// ---------------------------------------------------------------------------
// 4. Base scaffolding: pages scroll vertically, never horizontally.
// ---------------------------------------------------------------------------
{
  const file = `${STYLE_DIR}/base.css`;
  const css = rulesFor(read(file), file);
  css.has(css.all, '.page-root', /overflow-y\s*:\s*auto/, 'overflow-y: auto');
  css.has(css.all, '.page-root', /overflow-x\s*:\s*hidden/, 'overflow-x: hidden');
  css.has(css.all, 'html', /overflow\s*:\s*hidden/, 'overflow: hidden');
  css.has(css.all, 'body', /overflow-wrap\s*:\s*anywhere/, 'overflow-wrap: anywhere');
  for (const bp of [900, 640]) {
    if (!css.media(bp).length) fail(`${file}: missing @media (max-width: ${bp}px) page padding rules`);
  }
}

// ---------------------------------------------------------------------------
// 5. Studio: side column narrows, then stacks; inspector scrolls; page scrolls.
// ---------------------------------------------------------------------------
{
  const file = `${STYLE_DIR}/pages/studio.css`;
  const css = rulesFor(read(file), file);

  css.has(css.media(1240), '.studio-grid', /grid-template-columns\s*:\s*minmax\(0,\s*1fr\)\s+320px/, 'minmax(0, 1fr) 320px');
  css.has(css.media(1040), '.studio-grid', /grid-template-columns\s*:\s*minmax\(0,\s*1fr\)/, 'single column grid');
  const m1000 = css.media(1000);
  if (!m1000.length) fail(`${file}: missing @media (max-width: 1000px) stacked Studio layout`);
  css.has(m1000, '.studio-grid', /grid-template-columns\s*:\s*minmax\(0,\s*1fr\)/, 'single column grid');
  css.has(m1000, '.studio-aside', /(overflow\s*:\s*visible|max-height\s*:\s*none)/, 'overflow: visible / max-height: none');
  css.has(m1000, '.studio-aside', /overflow\s*:\s*visible/, 'overflow: visible');

  // Compact two-column layout: inspector scrolls on its own so every control is reachable.
  css.has(css.all, '.studio-aside', /overflow-y\s*:\s*auto/, 'overflow-y: auto');
  css.has(css.all, '.page-root.studio-page', /overflow-x\s*:\s*hidden/, 'overflow-x: hidden');
  css.has(css.all, '.page-root.studio-page', /overflow-y\s*:\s*auto/, 'overflow-y: auto');
  css.has(css.all, '.studio-actions', /flex-wrap\s*:\s*wrap/, 'flex-wrap: wrap');
  css.has(css.all, '.studio-caption-meta', /overflow\s*:\s*hidden/, 'overflow: hidden');

  // Critical Studio actions must never be removed by responsive rules.
  for (const sel of ['.studio-generate', '.studio-composer', '.studio-actions']) {
    css.none(css.all, sel, /display\s*:\s*none/, 'be hidden');
  }
}

// ---------------------------------------------------------------------------
// 6. Other pages: responsive rules exist so content collapses instead of clipping.
// ---------------------------------------------------------------------------
{
  const file = `${STYLE_DIR}/pages/history.css`;
  const css = rulesFor(read(file), file);
  css.has(css.media(1000), '.history-hero', /grid-template-columns\s*:\s*1fr/, 'grid-template-columns: 1fr');
  css.has(css.media(820), '.history-lb', /flex-direction\s*:\s*column/, 'flex-direction: column');
  css.has(css.media(640), '.history-search', /flex-basis\s*:\s*100%/, 'flex-basis: 100%');
  for (const bp of [1180, 900, 640]) {
    if (!css.media(bp).length) fail(`${file}: missing @media (max-width: ${bp}px) rules`);
  }
  css.none(css.all, '.history-search', /display\s*:\s*none/, 'be hidden');
}
{
  const file = `${STYLE_DIR}/pages/schedules.css`;
  const css = rulesFor(read(file), file);
  for (const bp of [1060, 760, 640, 520, 480]) {
    if (!css.media(bp).length) fail(`${file}: missing @media (max-width: ${bp}px) rules`);
  }
  css.has(css.media(1060), '.sched-row', /grid-template-columns\s*:\s*42px\s+minmax\(0,\s*1fr\)\s+auto/, '3-column compact grid');
  css.none(css.all, '.sched-row-actions', /display\s*:\s*none/, 'be hidden');
}
{
  const file = `${STYLE_DIR}/pages/activity.css`;
  const css = rulesFor(read(file), file);
  for (const bp of [1180, 960, 720, 480]) {
    if (!css.media(bp).length) fail(`${file}: missing @media (max-width: ${bp}px) rules`);
  }
  css.has(css.media(1180), '.activity-facts', /grid-template-columns\s*:\s*repeat\(2,\s*minmax\(0,\s*1fr\)\)/, '2-column facts');
  css.has(css.media(720), '.activity-facts', /grid-template-columns\s*:\s*minmax\(0,\s*1fr\)/, 'single-column facts');
  css.none(css.all, '.activity-tabs', /display\s*:\s*none/, 'be hidden');
}
{
  const file = `${STYLE_DIR}/pages/weather.css`;
  const css = rulesFor(read(file), file);
  for (const bp of [900, 640]) {
    if (!css.media(bp).length) fail(`${file}: missing @media (max-width: ${bp}px) rules`);
  }
}
{
  const file = `${STYLE_DIR}/pages/setup.css`;
  const css = rulesFor(read(file), file);
  css.has(css.media(900), '.setup-card', /grid-template-columns\s*:\s*minmax\(0,\s*1fr\)/, 'single-column card');
  if (!css.media(640).length) fail(`${file}: missing @media (max-width: 640px) rules`);
}
{
  const file = `${STYLE_DIR}/pages/settings.css`;
  const css = rulesFor(read(file), file);
  if (!css.media(640).length && !css.media(560).length) fail(`${file}: missing narrow-window rules`);
}
{
  const file = `${STYLE_DIR}/components.css`;
  const css = rulesFor(read(file), file);
  css.has(css.media(640), '.field-row', /grid-template-columns\s*:\s*1fr/, 'grid-template-columns: 1fr');
}

if (errors.length) {
  console.error(`Minimum-window checks failed (${errors.length}):`);
  for (const error of errors) console.error(` - ${error}`);
  process.exit(1);
}
console.log(`Minimum-window checks passed: main window >= ${USABLE_MIN.width}x${USABLE_MIN.height} and <= ${LAPTOP_MAX.width}x${LAPTOP_MAX.height}; responsive shell/studio/page rules present.`);
