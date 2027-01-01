#!/usr/bin/env node
// Focused sanity checks for UI themes: CSS token coverage, contrast, and
// frontend/backend theme-id parity. Run with: node scripts/check-themes.mjs
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const read = (rel) => fs.readFileSync(path.join(root, rel), 'utf8');

const tokensCss = read('crates/wallpaper-gui/webui/styles/tokens.css');
const settingsJs = read('crates/wallpaper-gui/webui/js/pages/settings.js');
const actionsJs = read('crates/wallpaper-gui/webui/js/actions.js');
const settingsCss = read('crates/wallpaper-gui/webui/styles/pages/settings.css');
const settingsRs = read('crates/wallpaper-core/src/settings.rs');

const errors = [];
const fail = (msg) => errors.push(msg);

// 1. CSS braces balanced across all stylesheets.
const styleRoot = path.join(root, 'crates/wallpaper-gui/webui/styles');
const walk = (dir) => fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
  const full = path.join(dir, entry.name);
  return entry.isDirectory() ? walk(full) : [full];
});
for (const file of walk(styleRoot).filter((f) => f.endsWith('.css'))) {
  const css = fs.readFileSync(file, 'utf8');
  let depth = 0;
  let min = 0;
  for (const ch of css) {
    if (ch === '{') depth += 1;
    if (ch === '}') depth -= 1;
    if (depth < min) min = depth;
  }
  if (depth !== 0 || min < 0) fail(`${path.relative(root, file)}: unbalanced CSS braces (end ${depth}, min ${min})`);
}

// 2. Parse tokens.css theme blocks.
const parseVars = (block) => {
  const map = new Map();
  for (const match of block.matchAll(/(--[a-z0-9-]+)\s*:\s*([^;]+);/gi)) {
    map.set(match[1], match[2].trim());
  }
  return map;
};
const rootBlock = tokensCss.match(/:root\s*\{([\s\S]*?)\n\}/);
if (!rootBlock) fail('tokens.css: missing :root block');
const rootVars = rootBlock ? parseVars(rootBlock[1]) : new Map();

const BUILTIN_THEMES = ['light', 'dark'];
const CUSTOM_THEMES = ['sepia', 'rose', 'slate', 'forest', 'ocean', 'aurora'];
const ALL_THEMES = ['system', ...BUILTIN_THEMES, ...CUSTOM_THEMES];
const blocks = new Map();
for (const name of ['light', 'dark', ...CUSTOM_THEMES]) {
  const re = name === 'light'
    ? /:root,\s*\[data-theme="light"\]\s*\{([\s\S]*?)\n\}/
    : new RegExp(`\\[data-theme="${name}"\\]\\s*\\{([\\s\\S]*?)\\n\\}`);
  const block = tokensCss.match(re);
  if (!block) {
    fail(`tokens.css: missing [data-theme="${name}"] block`);
    continue;
  }
  blocks.set(name, parseVars(block[1]));
}

// Brand + semantic tokens that every custom palette must define itself.
const brandTokens = [
  '--accent', '--accent-hover', '--accent-press', '--accent-bright', '--accent-hot',
  '--accent-rgb', '--on-accent', '--on-danger', '--grad-brand', '--grad-ember', '--grad-iris',
];
const baseTokens = new Set(brandTokens);
for (const name of BUILTIN_THEMES) {
  for (const token of blocks.get(name)?.keys() || []) baseTokens.add(token);
}
for (const name of CUSTOM_THEMES) {
  const vars = blocks.get(name);
  if (!vars) continue;
  const missing = [...baseTokens].filter((token) => !vars.has(token));
  if (missing.length) fail(`tokens.css: theme "${name}" missing tokens: ${missing.join(', ')}`);
  const scheme = tokensCss.match(new RegExp(`\\[data-theme="${name}"\\]\\s*\\{[\\s\\S]*?color-scheme:\\s*(\\w+)`));
  if (!scheme || !['light', 'dark'].includes(scheme[1])) fail(`tokens.css: theme "${name}" needs color-scheme light|dark`);
}
for (const token of ['--accent-bright', '--accent-hot', '--accent-rgb', '--on-danger']) {
  if (!rootVars.has(token)) fail(`tokens.css: :root missing ${token}`);
}

// 3. Theme IDs aligned across frontend, backend and CSS previews.
const themeListMatch = settingsJs.match(/const THEMES = \[([^\]]+)\]/);
if (!themeListMatch) fail('settings.js: THEMES array not found');
else {
  const listed = [...themeListMatch[1].matchAll(/'([^']+)'/g)].map((m) => m[1]);
  for (const id of ALL_THEMES) {
    if (!listed.includes(id)) fail(`settings.js: THEMES missing "${id}"`);
  }
  for (const id of listed) {
    if (!ALL_THEMES.includes(id)) fail(`settings.js: THEMES has unexpected "${id}"`);
  }
}

const basesMatch = actionsJs.match(/const THEME_BASES = \{([\s\S]*?)\};/);
if (!basesMatch) fail('actions.js: THEME_BASES not found');
else {
  for (const id of [...BUILTIN_THEMES, ...CUSTOM_THEMES]) {
    const m = basesMatch[1].match(new RegExp(`(?:^|[\\s,{])['"]?${id}['"]?\\s*:\\s*['"](light|dark)['"]`));
    if (!m) {
      fail(`actions.js: THEME_BASES missing "${id}"`);
      continue;
    }
    const block = tokensCss.match(new RegExp(`\\[data-theme="${id}"\\]\\s*\\{[\\s\\S]*?color-scheme:\\s*(\\w+)`));
    if (block && block[1] !== m[1]) fail(`actions.js: THEME_BASES "${id}" is ${m[1]} but CSS says ${block[1]}`);
  }
}

const rustThemesMatch = settingsRs.match(/self\.theme\.as_str\(\),([\s\S]*?)\)\s*\{/);
if (!rustThemesMatch) fail('settings.rs: theme sanitize match not found');
else {
  const accepted = new Set([...rustThemesMatch[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]));
  for (const id of ALL_THEMES) {
    if (!accepted.has(id)) fail(`settings.rs: sanitize does not accept theme "${id}"`);
  }
}

for (const id of ALL_THEMES.filter((t) => t !== 'system')) {
  const nameCount = (settingsJs.match(new RegExp(`^    ${id}: `, 'gm')) || []).length;
  const descCount = (settingsJs.match(new RegExp(`^    ${id}Desc: `, 'gm')) || []).length;
  if (nameCount < 2) fail(`settings.js: missing en/ru translation for settings.${id}`);
  if (descCount < 2) fail(`settings.js: missing en/ru translation for settings.${id}Desc`);
}
for (const id of CUSTOM_THEMES) {
  if (!settingsCss.includes(`.set-mock[data-mock-theme="${id}"]`)) {
    fail(`settings.css: missing preview mock palette for "${id}"`);
  }
}

// 4. Contrast checks on custom palettes (WCAG ratios).
const hex = (value) => {
  const m = String(value || '').match(/#[0-9a-f]{6}\b/i);
  return m ? m[0] : null;
};
const luminance = (color) => {
  const h = color.slice(1);
  const channels = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16) / 255)
    .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
};
const contrast = (a, b) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};
const customContrastPairs = [
  ['text', 'bg', 7], ['text', 'surface', 7],
  ['text-3', 'bg', 4.5], ['text-3', 'surface', 4.5], ['text-3', 'surface-2', 4.5],
  ['accent-ink', 'surface', 4.5], ['on-accent', 'accent', 4.5],
  ['ok', 'surface', 4.5], ['warn', 'surface', 4.5], ['danger', 'surface', 4.5],
  ['info', 'surface', 4.5], ['iris', 'surface', 4.5], ['teal', 'surface', 4.5],
];
for (const name of CUSTOM_THEMES) {
  const vars = blocks.get(name);
  if (!vars) continue;
  for (const [fg, bg, minimum] of customContrastPairs) {
    const a = hex(vars.get(`--${fg}`));
    const b = hex(vars.get(`--${bg}`));
    if (!a || !b) {
      fail(`tokens.css: theme "${name}" needs hex colors for --${fg} and --${bg}`);
      continue;
    }
    const ratio = contrast(a, b);
    if (ratio < minimum) fail(`tokens.css: theme "${name}" --${fg} on --${bg} contrast ${ratio.toFixed(2)} < ${minimum}`);
  }
}
// Existing light/dark palettes: keep core text/accent contrast intact.
const builtinPairs = [
  ['text', 'bg', 7], ['text-2', 'bg', 4.5],
  ['accent-ink', 'surface', 4.5], ['on-accent', 'accent', 4.5],
];
for (const name of BUILTIN_THEMES) {
  const vars = blocks.get(name);
  if (!vars) continue;
  for (const [fg, bg, minimum] of builtinPairs) {
    const a = hex(vars.get(`--${fg}`) || rootVars.get(`--${fg}`));
    const b = hex(vars.get(`--${bg}`) || rootVars.get(`--${bg}`));
    if (!a || !b) {
      fail(`tokens.css: could not resolve --${fg}/--${bg} for "${name}"`);
      continue;
    }
    const ratio = contrast(a, b);
    if (ratio < minimum) fail(`tokens.css: theme "${name}" --${fg} on --${bg} contrast ${ratio.toFixed(2)} < ${minimum}`);
  }
}

if (errors.length) {
  console.error(`Theme checks failed (${errors.length}):`);
  for (const error of errors) console.error(` - ${error}`);
  process.exit(1);
}
console.log(`Theme checks passed: ${CUSTOM_THEMES.length} custom palettes, ${ALL_THEMES.length} total themes, contrast and parity OK.`);
