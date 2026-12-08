#!/usr/bin/env node
// Hojas «antes / después» de la fase 4 (Fotos y Biblioteca) para el dueño:
// cada una, una captura del arnés de antes del cambio y la de después, una al
// lado de la otra. Copia de design/fase3/herramientas/antes-despues.mjs con
// las hojas de esta fase.
//
//   node design/fase4/herramientas/antes-despues.mjs <antes> <después> [--out carpeta]
//
// <antes> y <después> son carpetas de capturas del arnés (scripts/ui-harness):
// la línea base de design/diagnostico/capturas antes de rehacerla, y la de
// después. Algunas hojas comparan capturas de nombre distinto (Cámara en años
// de antes con su cuadrícula de ahora). Deja un PNG por pantalla en
// design/fase4/antes-despues/ (o en --out). Usa el Playwright del arnés y el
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

/** Hoja: nombre, captura de antes, captura de después y qué enseña. */
const SHEETS = [
  ["01-camara", "13-camara-anos.png", "67-camara-cuadricula.png", "Cámara: de sus años en una tabla a la cuadrícula por meses, con el raíl de años, la duración de los vídeos y lo que se está subiendo"],
  ["02-camara-1100", "extra/14-camara-2025-1100.png", "67-camara-cuadricula-1100.png", "Cámara en la ventana por defecto (1100 × 720): antes, un año en lista; ahora, la cuadrícula"],
  ["03-camara-ano", "14-camara-2025.png", "69-camara-seleccion.png", "Las fotos de Cámara: antes, nombres con una miniatura de 20 px; ahora, las fotos, con la selección (✓) y sus acciones abajo"],
  ["04-camara-teclado", "63-camara-teclado.png", "70-camara-teclado-cuadricula.png", "Con el teclado: antes, las filas de los años; ahora, las flechas en dos dimensiones por las fotos"],
  ["05-camara-tamano", "13-camara-anos.png", "68-camara-tamano.png", "El tamaño de las fotos, con el deslizador de la barra de estado"],
  ["06-momento", "22-momento-abierto.png", "22-momento-abierto.png", "Un momento abierto: de una lista de nombres a su cuadrícula"],
  ["07-personas", "21-personas.png", "21-personas.png", "Personas: de filas con un icono a caras redondas, recortadas de la portada donde O2 dice que está la cara"],
  ["08-musica-canciones", "24-musica-canciones.png", "24-musica-canciones.png", "Música: de nombres de archivo («01 Brisa.mp3») a sus etiquetas: # · Título · Artista · Álbum · Duración"],
  ["09-musica-albumes", "25-musica-albumes.png", "25-musica-albumes.png", "Música › Álbumes: de filas a portadas (las de O2, o una hecha con el nombre del álbum)"],
  ["10-musica-album", "27-musica-album.png", "27-musica-album.png", "Un álbum abierto: su portada, artista y duración, y las canciones por número de pista"],
  ["11-reproductor", "28-reproductor.png", "28-reproductor.png", "El reproductor: de una barra dentro del contenido a lo ancho de la ventana, con la portada; la canción que suena, marcada"],
  ["12-documentos", "29-documentos.png", "29-documentos.png", "Documentos: con «Ubicación», la carpeta de cada uno"],
  ["13-miniaturas-al-ordenar", "05-orden-anadido.png", "05-orden-anadido.png", "De paso: al volver a dibujar una lista (ordenar), las miniaturas ya conocidas salían como icono"],
];

const html = (title, a, b) => `<!doctype html><html lang="es"><meta charset="utf-8">
<style>
  body { display: inline-block; margin: 0; padding: 16px; background: #d1d1d6; font: 600 15px -apple-system, BlinkMacSystemFont, sans-serif; color: #1d1d1f; }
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
  for (const [name, fileBefore, fileAfter, title] of SHEETS) {
    const a = join(before, fileBefore);
    const b = join(after, fileAfter);
    if (!existsSync(a) || !existsSync(b)) {
      console.warn(`  falta ${existsSync(a) ? fileAfter : fileBefore} en ${existsSync(a) ? after : before}: sin hoja ${name}`);
      continue;
    }
    writeFileSync(tmp, html(title, pathToFileURL(a).href, pathToFileURL(b).href));
    // A window larger than any sheet (the body takes its content's width),
    // and a clip of it: resizing the window right before the screenshot made
    // headless Chrome repeat the top of the sheet under it.
    await page.setViewportSize({ width: 3000, height: 1400 });
    await page.goto(pathToFileURL(tmp).href);
    await page.waitForFunction(() => [...document.images].every((i) => i.complete && i.naturalWidth > 0));
    const box = await page.evaluate(() => {
      const r = document.body.getBoundingClientRect();
      return { width: Math.ceil(r.width), height: Math.ceil(r.height) };
    });
    await page.screenshot({ path: join(OUT, `${name}.png`), clip: { x: 0, y: 0, ...box } });
    console.log(`  ${name}.png`);
  }
  rmSync(tmp, { force: true });
} finally {
  await browser.close();
}
