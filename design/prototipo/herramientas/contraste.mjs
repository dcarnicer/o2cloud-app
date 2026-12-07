#!/usr/bin/env node
// Comprueba los pares de color del prototipo leyendo tokens.css:
//
//   node design/prototipo/herramientas/contraste.mjs [--md]
//
// - Resuelve los var() de cada tema (claro; oscuro forzado) hasta el valor literal.
// - Compone las transparencias sobre su fondo (hover, selección de la barra
//   lateral, barra lateral translúcida sobre los dos extremos del escritorio
//   simulado) antes de medir.
// - Texto ≥ 4,5:1; componentes, iconos y anillos de foco ≥ 3:1 (WCAG 1.4.3 y 1.4.11).
// - Comprueba que las dos copias del bloque oscuro (prefers-color-scheme y
//   [data-theme="dark"]) son idénticas.
// Con --md imprime la tabla en Markdown (la del README). Sale con 1 si algo falla.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(join(HERE, "..", "tokens.css"), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");

/** Bloques «selector { declaraciones }» de primer nivel y dentro de @media. */
function blocks(text) {
  const out = [];
  const re = /([^{}]+)\{([^{}]*)\}/g;
  let m;
  while ((m = re.exec(text))) {
    const decls = {};
    for (const d of m[2].matchAll(/(--o2-[\w-]+)\s*:\s*([^;]+);/g)) decls[d[1]] = d[2].trim();
    out.push({ selector: m[1].trim().replace(/^@media[^{]*\{\s*/, ""), decls });
  }
  return out;
}

const all = blocks(css);
const rootBlocks = all.filter((b) => b.selector === ":root");
const primitives = Object.assign({}, rootBlocks[0].decls);
const light = Object.assign({}, primitives, ...rootBlocks.slice(1).map((b) => b.decls));
const darkMedia = all.find((b) => b.selector === ':root:not([data-theme="light"])').decls;
const darkForced = all.find((b) => b.selector === ':root[data-theme="dark"]').decls;
const dark = Object.assign({}, light, darkForced);

const problems = [];
const a = JSON.stringify(Object.entries(darkMedia).sort());
const b = JSON.stringify(Object.entries(darkForced).sort());
if (a !== b) problems.push("Las dos copias del bloque oscuro no son idénticas");

function resolve(map, name, seen = new Set()) {
  if (seen.has(name)) throw new Error(`var() circular en ${name}`);
  seen.add(name);
  const value = map[name];
  if (value == null) throw new Error(`No existe ${name}`);
  const v = value.match(/^var\((--o2-[\w-]+)\)$/);
  return v ? resolve(map, v[1], seen) : value;
}

function parse(color) {
  let m = color.match(/^#([0-9a-f]{3}|[0-9a-f]{6})$/i);
  if (m) {
    const h = m[1].length === 3 ? [...m[1]].map((c) => c + c).join("") : m[1];
    return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16)).concat(1);
  }
  m = color.match(/^rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*(?:,\s*([\d.]+)\s*)?\)$/);
  if (m) return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] == null ? 1 : Number(m[4])];
  throw new Error(`Color no reconocido: ${color}`);
}

const over = (top, bottom) => [0, 1, 2].map((i) => top[i] * top[3] + bottom[i] * (1 - top[3])).concat(1);

function luminance([r, g, b]) {
  const lin = (c) => {
    c /= 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

const ratio = (x, y) => {
  const [l1, l2] = [luminance(x), luminance(y)].sort((p, q) => q - p);
  return (l1 + 0.05) / (l2 + 0.05);
};

const hex = (c) => "#" + c.slice(0, 3).map((v) => Math.round(v).toString(16).padStart(2, "0")).join("");

// Escritorio simulado tras la barra lateral translúcida (prototipo.css, capa simulacion)
const DESKTOP = {
  claro: { arriba: "#c6d4ea", abajo: "#ecdcd2" },
  oscuro: { arriba: "#1b2232", abajo: "#2a231d" },
};

/**
 * Cada par: qué es, color de primer plano, pila de fondo (de abajo arriba; «@arriba»
 * y «@abajo» son los extremos del escritorio simulado), mínimo.
 */
const T = 4.5;
const G = 3;
const pairs = [
  ["Texto principal sobre el contenido", "text-primary", ["surface-app"], 7],
  ["Texto principal sobre la fila de cebra", "text-primary", ["row-alt-bg"], 7],
  ["Texto secundario (tamaño, fecha) sobre el contenido", "text-secondary", ["surface-app"], T],
  ["Texto secundario sobre la fila de cebra", "text-secondary", ["row-alt-bg"], T],
  ["Texto secundario sobre la barra de herramientas", "text-secondary", ["surface-toolbar"], T],
  ["Texto secundario sobre Actividad", "text-secondary", ["surface-inspector"], T],
  ["Texto secundario sobre Actividad con el ratón encima", "text-secondary", ["surface-inspector", "hover-bg"], T],
  ["Texto secundario sobre la barra lateral sólida", "text-secondary", ["surface-sidebar"], T],
  ["Texto secundario sobre la barra lateral translúcida (arriba)", "text-secondary", ["@arriba", "surface-sidebar-vibrant"], T],
  ["Texto secundario sobre la barra lateral translúcida (abajo)", "text-secondary", ["@abajo", "surface-sidebar-vibrant"], T],
  ["Lugar actual de la barra lateral", "text-primary", ["@abajo", "surface-sidebar-vibrant", "nav-selected-bg"], T],
  ["Contador del lugar actual (Papelera 15)", "nav-selected-fg-secondary", ["@abajo", "surface-sidebar-vibrant", "nav-selected-bg"], T],
  ["Fila seleccionada (lista con foco)", "selected-fg", ["selected-bg"], T],
  ["Tamaño y fecha en fila seleccionada", "selected-fg-secondary", ["selected-bg"], T],
  ["Fila seleccionada sin foco", "text-primary", ["selected-inactive-bg"], T],
  ["Tamaño y fecha en fila seleccionada sin foco", "selected-inactive-fg-secondary", ["selected-inactive-bg"], T],
  ["Botón principal", "accent-on-solid", ["accent-solid"], T],
  ["Botón principal con el ratón encima", "accent-on-solid", ["accent-solid-hover"], T],
  ["Botón con borde", "text-primary", ["control-bg"], T],
  ["Opción no elegida del segmentado (texto)", "text-secondary", ["control-track"], T],
  ["Botón sin borde azul («Ver todo», «Limpiar») sobre Actividad", "accent-text", ["surface-inspector"], T],
  ["Enlace sobre el contenido", "text-link", ["surface-app"], T],
  ["Marcador de posición del buscador", "text-secondary", ["field-bg"], T],
  ["Error sobre el contenido", "danger-fg", ["surface-app"], T],
  ["Error sobre Actividad", "danger-fg", ["surface-inspector"], T],
  ["Error sobre su fondo tintado", "danger-fg", ["danger-bg"], T],
  ["Espera / aviso sobre el contenido", "warning-fg", ["surface-app"], T],
  ["«Incompleto» sobre la fila de cebra", "warning-fg", ["row-alt-bg"], T],
  ["Espera / aviso sobre su fondo tintado", "warning-fg", ["warning-bg"], T],
  ["Éxito sobre el contenido", "success-fg", ["surface-app"], T],
  ["Éxito sobre su fondo tintado", "success-fg", ["success-bg"], T],
  ["Información sobre su fondo tintado", "info-fg", ["info-bg"], T],
  ["Botón destructivo (solo irreversible)", "danger-on-solid", ["danger-solid"], T],
  ["Texto sobre relleno ámbar", "warning-on-solid", ["warning-solid"], T],
  // No textual (1.4.11)
  ["Anillo de foco sobre el contenido", "focus-color", ["surface-app"], G],
  ["Anillo de foco sobre la cebra", "focus-color", ["row-alt-bg"], G],
  ["Anillo de foco sobre la barra de herramientas", "focus-color", ["surface-toolbar"], G],
  ["Anillo de foco sobre Actividad", "focus-color", ["surface-inspector"], G],
  ["Anillo de foco sobre la barra lateral", "focus-color", ["@abajo", "surface-sidebar-vibrant"], G],
  ["Anillo de foco sobre un botón con borde", "focus-color", ["control-bg"], G],
  ["Anillo de foco dentro de la fila seleccionada", "focus-color-on-accent", ["selected-bg"], G],
  ["Fila seleccionada frente a una normal", "selected-bg", ["surface-app"], G],
  ["Fila seleccionada frente a la cebra", "selected-bg", ["row-alt-bg"], G],
  ["Borde del buscador frente a la barra", "border-control", ["surface-toolbar"], G],
  ["Borde del buscador frente al campo", "border-control", ["field-bg"], G],
  ["Relleno de progreso frente a la pista", "progress-fill", ["progress-track"], G],
  ["Relleno de progreso frente a Actividad", "progress-fill", ["surface-inspector"], G],
  ["Relleno de la cuota frente a la barra lateral", "progress-fill", ["@abajo", "surface-sidebar-vibrant"], G],
  ["Relleno en pausa frente a la pista", "progress-fill-paused", ["progress-track"], G],
  ["Cuota casi llena frente a la pista", "warning-fg", ["progress-track"], G],
  ["Iconos de la barra lateral (acento)", "accent-icon", ["@abajo", "surface-sidebar-vibrant"], G],
  ["Icono de error en el pie de la barra lateral", "danger-fg", ["@abajo", "surface-sidebar-vibrant"], G],
  ["Icono de la opción elegida del segmentado", "accent-text", ["control-bg"], G],
  ["Iconos de tipo de archivo", "text-secondary", ["surface-app"], G],
  ["Carpeta (icono en acento) sobre la cebra", "accent-icon", ["row-alt-bg"], G],
  ["Pista de progreso frente a Actividad (no se exige: ver README)", "progress-track", ["surface-inspector"], 0],
];

const rows = [];
for (const [label, fgName, stack, min] of pairs) {
  const cell = {};
  for (const [theme, map] of [
    ["claro", light],
    ["oscuro", dark],
  ]) {
    let bg = null;
    for (const layer of stack) {
      const color = layer.startsWith("@") ? parse(DESKTOP[theme][layer.slice(1)]) : parse(resolve(map, `--o2-${layer}`));
      bg = bg ? over(color, bg) : over(color, [255, 255, 255, 1]);
    }
    const fg = over(parse(resolve(map, `--o2-${fgName}`)), bg);
    const r = ratio(fg, bg);
    cell[theme] = { r, fg: hex(fg), bg: hex(bg), ok: r >= min };
    if (r < min) problems.push(`${label} (${theme}): ${r.toFixed(2)} < ${min}`);
  }
  rows.push({ label, fgName, stack, min, cell });
}

const fmt = (n) => n.toFixed(2).replace(".", ",");
if (process.argv.includes("--md")) {
  console.log("| Par | Tokens | Mín. | Claro | Oscuro |");
  console.log("| --- | --- | --- | --- | --- |");
  for (const { label, fgName, stack, min, cell } of rows) {
    const tokens = `\`${fgName}\` / ${stack.map((s) => (s.startsWith("@") ? "escritorio" : `\`${s}\``)).join(" + ")}`;
    const c = (t) => `${cell[t].fg} / ${cell[t].bg} **${fmt(cell[t].r)}**${min ? (cell[t].ok ? " ✓" : " ✗") : ""}`;
    console.log(`| ${label} | ${tokens} | ${min ? fmt(min).replace(",00", "") : "—"} | ${c("claro")} | ${c("oscuro")} |`);
  }
} else {
  for (const { label, min, cell } of rows) {
    const mark = (t) => `${cell[t].ok ? "✓" : "✗"} ${fmt(cell[t].r).padStart(5)}`;
    console.log(`${mark("claro")}  ${mark("oscuro")}  ≥${min}  ${label}`);
  }
}
if (problems.length) {
  console.error(`\n${problems.length} problema(s):\n  ${problems.join("\n  ")}`);
  process.exit(1);
}
console.error(`\n${rows.length} pares comprobados en claro y oscuro; bloques oscuros idénticos.`);
