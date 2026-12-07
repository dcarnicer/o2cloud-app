#!/usr/bin/env node
// Hojas «antes / después» de la fase 3 para el dueño: cada una, una captura del
// arnés de antes del cambio y la de después, una al lado de la otra.
//
//   node design/fase3/herramientas/antes-despues.mjs <antes> <después> [--out carpeta]
//
// <antes> y <después> son carpetas de capturas del arnés (scripts/ui-harness):
// la línea base de design/diagnostico/capturas antes de rehacerla, y la salida
// de `capture.mjs --out …` con el cambio. Deja un PNG por pantalla en
// design/fase3/antes-despues/ (o en --out). Usa el Playwright del arnés y el
// Chrome del sistema; abre las imágenes por file://, sin red.

import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const require = createRequire(join(HERE, "..", "..", "..", "scripts", "ui-harness", "package.json"));
const { chromium } = require("playwright-core");

const args = process.argv.slice(2);
const outAt = args.indexOf("--out");
const OUT = resolve(outAt >= 0 ? args.splice(outAt, 2)[1] : join(HERE, "..", "antes-despues"));
const [before, after] = args.map((a) => resolve(a));
if (!before || !after) {
  console.error("Uso: antes-despues.mjs <antes> <después> [--out carpeta]");
  process.exit(2);
}

/** Pantalla: nombre de la hoja, captura del arnés y qué enseña. */
const SHEETS = [
  ["01-raiz", "03-raiz.png", "La raíz de O2 Cloud"],
  ["02-carpeta", "04-carpeta.png", "Una carpeta con fotos, documentos y subcarpetas"],
  ["03-seleccion", "06-seleccion.png", "Varias filas seleccionadas"],
  ["04-busqueda", "09-busqueda.png", "Búsqueda en toda la cuenta"],
  ["05-papelera", "45-papelera.png", "Papelera"],
  ["06-enlaces", "43-enlaces.png", "Enlaces compartidos"],
  ["07-actividad", "30-transferencias.png", "El panel Actividad acoplado"],
  ["08-ajustes", "50-modal-ajustes-1.png", "Ajustes"],
  ["09-musica", "28-reproductor.png", "Música con el reproductor"],
  ["10-ventana-900", "04-carpeta-900.png", "La ventana a 900 px (la mínima)"],
  ["11-raiz-oscuro", "03-raiz-dark.png", "La raíz, en oscuro"],
  ["12-actividad-oscuro", "30-transferencias-dark.png", "Actividad, en oscuro"],
  ["13-ajustes-oscuro", "50-modal-ajustes-1-dark.png", "Ajustes, en oscuro"],
];

const html = (title, a, b) => `<!doctype html><html lang="es"><meta charset="utf-8">
<style>
  body { margin: 0; padding: 16px; background: #d1d1d6; font: 600 15px -apple-system, BlinkMacSystemFont, sans-serif; color: #1d1d1f; }
  h1 { margin: 0 0 12px; font-size: 17px; }
  .pair { display: flex; gap: 16px; align-items: flex-start; }
  figure { margin: 0; }
  figcaption { margin: 0 0 6px; font-size: 13px; color: #3a3a3c; }
  img { display: block; border: 1px solid #8a8a8f; }
</style>
<h1>${title}</h1>
<div class="pair">
  <figure><figcaption>Antes</figcaption><img src="${a}"></figure>
  <figure><figcaption>Después</figcaption><img src="${b}"></figure>
</div>`;

mkdirSync(OUT, { recursive: true });
const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 800, height: 600 }, deviceScaleFactor: 1 });
  const tmp = join(OUT, ".hoja.html");
  for (const [name, file, title] of SHEETS) {
    const a = join(before, file);
    const b = join(after, file);
    if (!existsSync(a) || !existsSync(b)) {
      console.warn(`  falta ${file} en ${existsSync(a) ? after : before}: sin hoja ${name}`);
      continue;
    }
    writeFileSync(tmp, html(title, pathToFileURL(a).href, pathToFileURL(b).href));
    await page.goto(pathToFileURL(tmp).href);
    await page.waitForFunction(() => [...document.images].every((i) => i.complete && i.naturalWidth > 0));
    const box = await page.evaluate(() => {
      const r = document.body.getBoundingClientRect();
      return { width: Math.ceil(document.body.scrollWidth), height: Math.ceil(r.height) };
    });
    await page.setViewportSize(box);
    await page.screenshot({ path: join(OUT, `${name}.png`), fullPage: true });
    console.log(`  ${name}.png`);
  }
  rmSync(tmp, { force: true });
} finally {
  await browser.close();
}
