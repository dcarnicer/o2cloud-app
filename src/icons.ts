// Line icons for the sidebar and the views: 24×24, drawn with the text's
// colour (`currentColor`), so they follow the theme and the active state.
// Drawn for this app; no icon library.

const paths = {
  home: '<path d="M4 11.5 12 5l8 6.5"/><path d="M6.5 10v9h11v-9"/><path d="M10 19v-5h4v5"/>',
  cloud:
    '<path d="M7.5 18.5h9.25a4 4 0 0 0 .6-7.95A5.5 5.5 0 0 0 6.7 9.1 4.75 4.75 0 0 0 7.5 18.5Z"/>',
  clock: '<circle cx="12" cy="12" r="8"/><path d="M12 7.5V12l3 2"/>',
  camera:
    '<path d="M4 8.5h3.5L9 6h6l1.5 2.5H20v10H4Z"/><circle cx="12" cy="13" r="3.25"/>',
  folder: '<path d="M3.5 7.5V18h17V9H11.5L9.5 6.5h-6Z"/>',
  sparkles:
    '<path d="M10 4.5 11.4 9l4.6 1.5-4.6 1.5L10 16.5 8.6 12 4 10.5 8.6 9Z"/><path d="M17.5 14.5l.7 2 2 .7-2 .7-.7 2-.7-2-2-.7 2-.7Z"/>',
  pin: '<path d="M12 20.5s6-5.4 6-10.25a6 6 0 0 0-12 0C6 15.1 12 20.5 12 20.5Z"/><circle cx="12" cy="10.25" r="2.25"/>',
  person: '<circle cx="12" cy="8.5" r="3.5"/><path d="M5 19.5c.8-3.6 3.6-5.5 7-5.5s6.2 1.9 7 5.5"/>',
  "person-off": '<circle cx="12" cy="8.5" r="3.5"/><path d="M5 19.5c.8-3.6 3.6-5.5 7-5.5s6.2 1.9 7 5.5"/><path d="M4 4l16 16"/>',
  "person-swap": '<circle cx="9" cy="8.5" r="3.25"/><path d="M3 19.5c.7-3.3 3.1-5 6-5 1.4 0 2.6.4 3.6 1.1"/><path d="M15 13h6m-2.25-2.25L21 13l-2.25 2.25"/><path d="M21 18h-6m2.25-2.25L15 18l2.25 2.25"/>',
  music: '<path d="M9 17.5V6.5l10-2v11"/><circle cx="6.75" cy="17.5" r="2.25"/><circle cx="16.75" cy="15.5" r="2.25"/>',
  file: '<path d="M6.5 3.5h7.5l4 4v13h-11.5Z"/><path d="M13.5 3.5v4.5h4.5"/><path d="M9 13h6M9 16.5h4.5"/>',
  link: '<path d="M10.5 13.5a3.5 3.5 0 0 0 5 0l3-3a3.5 3.5 0 0 0-5-5l-1 1"/><path d="M13.5 10.5a3.5 3.5 0 0 0-5 0l-3 3a3.5 3.5 0 0 0 5 5l1-1"/>',
  trash: '<path d="M4.5 7h15"/><path d="M9.5 7V4.5h5V7"/><path d="M6.5 7l1 13h9l1-13"/><path d="M10.25 11v5.5M13.75 11v5.5"/>',
  download: '<path d="M12 4v11"/><path d="m7.5 10.5 4.5 4.5 4.5-4.5"/><path d="M5 19.5h14"/>',
  move: '<path d="M3.5 7.5V18h17V9H11.5L9.5 6.5h-6Z"/><path d="M10 13.5h5.5"/><path d="m13.5 11.25 2.25 2.25-2.25 2.25"/>',
  share: '<circle cx="17" cy="6" r="2.5"/><circle cx="7" cy="12" r="2.5"/><circle cx="17" cy="18" r="2.5"/><path d="m9.2 10.8 5.6-3.4M9.2 13.2l5.6 3.4"/>',
  photo: '<rect x="4" y="5" width="16" height="14" rx="2"/><circle cx="9" cy="10" r="1.75"/><path d="m20 15.5-4.5-4.5L7 19"/>',
  video: '<rect x="3.5" y="6.5" width="12" height="11" rx="2"/><path d="m15.5 10.5 5-3v9l-5-3Z"/>',
  archive: '<path d="M4 5.5h16v4H4Z"/><path d="M5.5 9.5v9h13v-9"/><path d="M10 13h4"/>',
  calendar: '<rect x="4" y="5.5" width="16" height="14" rx="2"/><path d="M4 10h16M8.5 3.5v4M15.5 3.5v4"/>',
  disc: '<circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="2"/>',
  parts: '<rect x="4" y="4" width="7" height="7" rx="1.5"/><rect x="13" y="4" width="7" height="7" rx="1.5"/><rect x="4" y="13" width="7" height="7" rx="1.5"/><rect x="13" y="13" width="7" height="7" rx="1.5"/>',
  back: '<path d="m14.5 6-6 6 6 6"/>',
  refresh: '<path d="M19 12a7 7 0 1 1-2.05-4.95"/><path d="M19.5 4.5V9H15"/>',
  search: '<circle cx="10.5" cy="10.5" r="6"/><path d="m15 15 5 5"/>',
  transfers: '<path d="M8 19V5"/><path d="m4.5 8.5 3.5-3.5 3.5 3.5"/><path d="M16 5v14"/><path d="m12.5 15.5 3.5 3.5 3.5-3.5"/>',
  settings:
    '<path d="M18.47 10.69 L20.53 10.89 L20.53 13.11 L18.47 13.31 L17.50 15.65 L18.82 17.24 L17.24 18.82 L15.65 17.50 L13.31 18.47 L13.11 20.53 L10.89 20.53 L10.69 18.47 L8.35 17.50 L6.76 18.82 L5.18 17.24 L6.50 15.65 L5.53 13.31 L3.47 13.11 L3.47 10.89 L5.53 10.69 L6.50 8.35 L5.18 6.76 L6.76 5.18 L8.35 6.50 L10.69 5.53 L10.89 3.47 L13.11 3.47 L13.31 5.53 L15.65 6.50 L17.24 5.18 L18.82 6.76 L17.50 8.35Z"/><circle cx="12" cy="12" r="2.75"/>',
  "folder-plus": '<path d="M3.5 7.5V18h17V9H11.5L9.5 6.5h-6Z"/><path d="M12 11v5M9.5 13.5h5"/>',
  upload: '<path d="M12 15.5V4.5"/><path d="m7.5 9 4.5-4.5L16.5 9"/><path d="M5 19.5h14"/>',
  list: '<path d="M9 6.5h11M9 12h11M9 17.5h11"/><path d="M4.5 6.5h.01M4.5 12h.01M4.5 17.5h.01" stroke-width="2.4"/>',
  grid: '<rect x="4" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.5"/>',
  close: '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>',
  sliders: '<path d="M4 7h10M18 7h2M4 17h4M12 17h8"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>',
  gauge: '<path d="M4.5 16a7.5 7.5 0 1 1 15 0"/><path d="m12 16 3.5-4"/>',
  keyboard: '<rect x="3" y="6" width="18" height="12" rx="2"/><path d="M7 10h.01M11 10h.01M15 10h.01M7 14h10"/>',
  library: '<path d="M5 4.5v15M9.5 4.5v15"/><path d="m14 5 4.5 14"/>',
  app: '<rect x="4" y="4" width="16" height="16" rx="4"/><path d="M9 12h6M12 9v6"/>',
  terminal: '<rect x="3.5" y="5" width="17" height="14" rx="2"/><path d="m7.5 10 2.5 2-2.5 2M12.5 14h4"/>',
  play: '<path d="M8 5.5v13l10.5-6.5Z" fill="currentColor"/>',
  pause: '<path d="M8.5 5.5v13M15.5 5.5v13" stroke-width="2.6"/>',
  info: '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5"/><path d="M12 7.75h.01" stroke-width="2.4"/>',
  alert: '<path d="M12 4 21 19.5H3Z"/><path d="M12 10v4.5"/><path d="M12 17.25h.01" stroke-width="2.4"/>',
  copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5v-2a2 2 0 0 0-2-2h-7a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h2"/>',
  unlink: '<path d="M10.5 13.5a3.5 3.5 0 0 0 5 0l3-3a3.5 3.5 0 0 0-3.2-5.9"/><path d="M13.5 10.5a3.5 3.5 0 0 0-5 0l-3 3a3.5 3.5 0 0 0 3.2 5.9"/><path d="M4 4l16 16"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  sync: '<path d="M19 12a7 7 0 0 1-12.2 4.7"/><path d="M5 12a7 7 0 0 1 12.2-4.7"/><path d="M17.5 3.5v4h-4"/><path d="M6.5 20.5v-4h4"/>',
} as const;

export type IconName = keyof typeof paths;

/** An icon as an `<svg>` element, hidden from screen readers (its button
 * or row says what it is). */
export function icon(name: IconName, size = 18): SVGSVGElement {
  const template = document.createElement("template");
  template.innerHTML =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="${size}" height="${size}" ` +
    `fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" ` +
    `aria-hidden="true" focusable="false">${paths[name]}</svg>`;
  return template.content.firstElementChild as SVGSVGElement;
}
