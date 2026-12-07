#!/usr/bin/env node
// Genera las imágenes inventadas del prototipo en design/prototipo/img/:
//
//   node design/prototipo/herramientas/miniaturas.mjs
//
// - escena-<semilla>.svg: el mismo «paisaje» que dibuja el arnés (media.mjs,
//   scenePng): cielo en degradado, sol y dos colinas, con el mismo generador con
//   semilla. En SVG para que valga a cualquier tamaño (lista de 20 px o
//   cuadrícula de 240 px) sin PNG pesados.
// - cara-<n>.svg: retratos abstractos (silueta sobre fondo de color) para
//   «Persona 1…6». No son caras reales.
// - disco-<n>.svg: portadas generadas para los álbumes inventados de Música.
//
// Nada sale de la red.

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { seeded } from "../../../scripts/ui-harness/media.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const OUT = join(HERE, "..", "img");
mkdirSync(OUT, { recursive: true });

function hsl(h, s, l) {
  s /= 100;
  l /= 100;
  const k = (n) => (n + h / 30) % 12;
  const a = s * Math.min(l, 1 - l);
  const f = (n) => l - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
  return `rgb(${Math.round(f(0) * 255)},${Math.round(f(8) * 255)},${Math.round(f(4) * 255)})`;
}

const fixed = (n) => Number(n.toFixed(2));

/** Mismo algoritmo y mismas tiradas que scenePng() del arnés. */
function scene(seed) {
  const rnd = seeded(seed);
  const hue = Math.floor(rnd() * 360);
  const sky1 = hsl(hue, 70, 78);
  const sky2 = hsl((hue + 40) % 360, 60, 58);
  const hill1 = hsl((hue + 150) % 360, 38, 42);
  const hill2 = hsl((hue + 170) % 360, 45, 30);
  const sun = hsl((hue + 20) % 360, 90, 88);
  const sx = 0.2 + rnd() * 0.6;
  const sy = 0.2 + rnd() * 0.2;
  const p1 = rnd() * Math.PI * 2;
  const p2 = rnd() * Math.PI * 2;
  const hill = (base, amp, freq, phase) => {
    let d = `M0 100 L0 ${fixed((base + amp * Math.sin(phase)) * 100)}`;
    for (let x = 4; x <= 100; x += 4) d += ` L${x} ${fixed((base + amp * Math.sin((x / 100) * freq + phase)) * 100)}`;
    return `${d} L100 100Z`;
  };
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" preserveAspectRatio="xMidYMid slice">
<defs><linearGradient id="c" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${sky1}"/><stop offset="1" stop-color="${sky2}"/></linearGradient></defs>
<rect width="100" height="100" fill="url(#c)"/>
<circle cx="${fixed(sx * 100)}" cy="${fixed(sy * 100)}" r="11" fill="${sun}"/>
<path d="${hill(0.62, 0.08, 5, p1)}" fill="${hill1}"/>
<path d="${hill(0.78, 0.06, 8, p2)}" fill="${hill2}"/>
</svg>
`;
}

/** Retrato abstracto: fondo, hombros y cabeza, sin rasgos. */
function portrait(n) {
  const rnd = seeded(7000 + n * 13);
  const hue = Math.floor(rnd() * 360);
  const bg1 = hsl(hue, 35, 82);
  const bg2 = hsl((hue + 30) % 360, 30, 64);
  const tones = [hsl(28, 45, 72), hsl(24, 38, 58), hsl(30, 50, 80), hsl(20, 35, 46), hsl(32, 42, 66), hsl(26, 30, 52)];
  const skin = tones[(n - 1) % tones.length];
  const hair = hsl((hue + 200) % 360, 20, 18 + Math.floor(rnd() * 30));
  const cloth = hsl((hue + 160) % 360, 40, 38 + Math.floor(rnd() * 14));
  const tilt = fixed((rnd() - 0.5) * 6);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" preserveAspectRatio="xMidYMid slice">
<defs><radialGradient id="f" cx="0.35" cy="0.3" r="0.9"><stop offset="0" stop-color="${bg1}"/><stop offset="1" stop-color="${bg2}"/></radialGradient></defs>
<rect width="100" height="100" fill="url(#f)"/>
<g transform="rotate(${tilt} 50 60)">
<path d="M14 104 C16 80 30 72 50 72 C70 72 84 80 86 104Z" fill="${cloth}"/>
<rect x="43" y="58" width="14" height="16" rx="6" fill="${skin}"/>
<ellipse cx="50" cy="44" rx="17" ry="20" fill="${skin}"/>
<path d="M32 44 C30 26 40 20 50 20 C62 20 71 27 68 44 C66 34 58 30 50 31 C42 31 35 35 32 44Z" fill="${hair}"/>
</g>
</svg>
`;
}

/** Portada de disco: degradado y formas geométricas, sin texto. */
function cover(n) {
  const rnd = seeded(9100 + n * 31);
  const hue = Math.floor(rnd() * 360);
  const a = hsl(hue, 55, 42);
  const b = hsl((hue + 50) % 360, 60, 62);
  const c = hsl((hue + 180) % 360, 70, 82);
  const shapes = [
    `<circle cx="64" cy="40" r="22" fill="${c}" opacity="0.9"/>`,
    `<rect x="18" y="18" width="40" height="40" fill="${c}" opacity="0.85" transform="rotate(12 38 38)"/>`,
    `<path d="M0 70 L50 30 L100 70 L100 100 L0 100Z" fill="${c}" opacity="0.8"/>`,
    `<g fill="none" stroke="${c}" stroke-width="3" opacity="0.9"><circle cx="50" cy="50" r="12"/><circle cx="50" cy="50" r="24"/><circle cx="50" cy="50" r="36"/></g>`,
    `<g fill="${c}" opacity="0.85"><rect x="12" y="20" width="76" height="6"/><rect x="12" y="36" width="56" height="6"/><rect x="12" y="52" width="66" height="6"/><rect x="12" y="68" width="40" height="6"/></g>`,
  ];
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
<defs><linearGradient id="d" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs>
<rect width="100" height="100" fill="url(#d)"/>
${shapes[(n - 1) % shapes.length]}
</svg>
`;
}

let count = 0;
const write = (name, svg) => {
  writeFileSync(join(OUT, name), svg);
  count++;
};

// Viajes: IMG_2041…2074 (como el arnés: la semilla es el número de la foto) y algún vídeo.
for (let n = 2041; n <= 2074; n++) write(`escena-${n}.svg`, scene(n));
for (const n of [1203, 1615, 1840, 2059, 2066, 2080, 2112, 2121]) write(`escena-${n}.svg`, scene(n));
// Cámara: las semillas de las miniaturas de Fotos del arnés (4100 + 7·i), ampliadas.
for (let i = 0; i < 48; i++) write(`escena-${4100 + i * 7}.svg`, scene(4100 + i * 7));
for (let n = 1; n <= 6; n++) write(`cara-${n}.svg`, portrait(n));
for (let n = 1; n <= 5; n++) write(`disco-${n}.svg`, cover(n));

console.log(`${count} imágenes en ${OUT}`);
