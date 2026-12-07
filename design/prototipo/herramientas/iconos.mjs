#!/usr/bin/env node
// Incrusta en cada página del prototipo los iconos de Lucide que usa:
//
//   node design/prototipo/herramientas/iconos.mjs /ruta/a/lucide/icons
//
// Busca en cada *.html las referencias `href="#i-<nombre>"`, lee
// <nombre>.svg del directorio de iconos de Lucide (repositorio lucide-icons/
// lucide, licencia ISC; ver ../LICENSES.md) y escribe un <symbol> por icono
// entre los marcadores <!-- iconos:inicio --> y <!-- iconos:fin -->.
// Quita los atributos de trazo del SVG raíz: grosor, color y remates los pone
// .o2-icon en prototipo.css, así un icono de 16 px y uno de 20 px tienen el
// mismo trazo aparente. Las páginas quedan estáticas (sin red ni sprite
// externo, que file:// no deja usar con <use>).

import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const PAGES = join(HERE, "..");
const SOURCE = process.argv[2] ?? process.env.LUCIDE_ICONS;
if (!SOURCE || !existsSync(SOURCE)) {
  console.error("Uso: iconos.mjs <directorio icons/ de Lucide> (o LUCIDE_ICONS=…)");
  process.exit(1);
}

const START = "<!-- iconos:inicio -->";
const END = "<!-- iconos:fin -->";

function symbol(name) {
  const file = join(SOURCE, `${name}.svg`);
  if (!existsSync(file)) throw new Error(`No existe el icono de Lucide «${name}»`);
  const svg = readFileSync(file, "utf8");
  const inner = svg
    .replace(/^[\s\S]*?<svg[^>]*>/, "")
    .replace(/<\/svg>\s*$/, "")
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean)
    .join("");
  return `<symbol id="i-${name}" viewBox="0 0 24 24">${inner}</symbol>`;
}

const used = new Set();
for (const page of readdirSync(PAGES).filter((f) => f.endsWith(".html"))) {
  const path = join(PAGES, page);
  const html = readFileSync(path, "utf8");
  const a = html.indexOf(START);
  const b = html.indexOf(END);
  if (a < 0 || b < a) {
    console.warn(`${page}: sin marcadores de iconos, se salta`);
    continue;
  }
  const names = [...new Set([...html.matchAll(/href="#i-([a-z0-9-]+)"/g)].map((m) => m[1]))].sort();
  names.forEach((n) => used.add(n));
  const sprite =
    `${START}\n<svg class="o2-sprite" aria-hidden="true" focusable="false">` +
    names.map((n) => `\n${symbol(n)}`).join("") +
    `\n</svg>\n`;
  writeFileSync(path, html.slice(0, a) + sprite + html.slice(b));
  console.log(`${page}: ${names.length} iconos`);
}
console.log(`\nIconos de Lucide usados (${used.size}): ${[...used].sort().join(", ")}`);
