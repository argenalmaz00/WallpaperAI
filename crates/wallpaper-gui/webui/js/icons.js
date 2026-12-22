// Lucide icon sprite helper. All icons come from the locally bundled icons.svg.

export function icon(name, size = 18, cls = '') {
  const s = Number(size) || 18;
  return `<svg class="icon${cls ? ' ' + cls : ''}" width="${s}" height="${s}" aria-hidden="true" focusable="false"><use href="icons.svg#i-${name}"></use></svg>`;
}

export function setIcon(el, name) {
  if (!el) return;
  const use = el.querySelector('use') || (el.tagName.toLowerCase() === 'use' ? el : null);
  if (use) use.setAttribute('href', `icons.svg#i-${name}`);
}

export function brandTile(size = '', extra = '') {
  const cls = ['brand-tile', size, extra].filter(Boolean).join(' ');
  return `<span class="${cls}" aria-hidden="true"><svg class="icon"><use href="icons.svg#i-aperture"></use></svg></span>`;
}
