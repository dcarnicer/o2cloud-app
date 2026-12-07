#!/usr/bin/env node
// Capturas del prototipo con el Playwright del arnés y el Chrome del sistema:
//
//   node design/prototipo/herramientas/capturas.mjs [--only archivos,camara] [--scale 2]
//
// Abre cada página por file:// (sin servidor ni red) en claro y en oscuro
// (prefers-color-scheme emulado) y deja los PNG en design/prototipo/capturas/.
// Usa scripts/ui-harness/node_modules solo para leer playwright-core.

import { mkdirSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..");
const OUT = join(ROOT, "capturas");
const require = createRequire(join(HERE, "..", "..", "..", "scripts", "ui-harness", "package.json"));
const { chromium } = require("playwright-core");

const args = process.argv.slice(2);
const only = args.includes("--only") ? args[args.indexOf("--only") + 1].split(",") : null;
const scale = args.includes("--scale") ? Number(args[args.indexOf("--scale") + 1]) : 2;

const THEMES = [
  ["claro", "light"],
  ["oscuro", "dark"],
];

/** Cada captura: página, nombre, tamaño de ventana, parámetros y si es de página entera. */
const shots = [
  { page: "archivos", name: "archivos-1100", size: [1100, 720] },
  { page: "archivos", name: "archivos-900", size: [900, 600], query: "actividad=cerrada" },
  { page: "archivos", name: "archivos-900-actividad", size: [900, 600] },
  { page: "archivos", name: "archivos-1440", size: [1440, 900] },
  { page: "archivos", name: "archivos-linux", size: [1100, 720], query: "plataforma=linux", themes: ["claro"] },
  { page: "camara", name: "camara-1100", size: [1100, 720] },
  { page: "actividad", name: "actividad-1100", size: [1100, 720] },
  { page: "actividad", name: "actividad-completa", size: [1100, 720], fullPage: true },
  { page: "personas", name: "personas-1100", size: [1100, 720] },
  { page: "musica", name: "musica-1100", size: [1100, 720] },
];

mkdirSync(OUT, { recursive: true });
const browser = await chromium.launch({ channel: "chrome", headless: true });
let failures = 0;
try {
  for (const shot of shots) {
    if (only && !only.some((o) => shot.name.startsWith(o))) continue;
    for (const [label, scheme] of THEMES) {
      if (shot.themes && !shot.themes.includes(label)) continue;
      const context = await browser.newContext({
        viewport: { width: shot.size[0], height: shot.size[1] },
        deviceScaleFactor: scale,
        colorScheme: scheme,
        locale: "es-ES",
        reducedMotion: "reduce", // capturas deterministas: el indicador giratorio queda quieto
      });
      const page = await context.newPage();
      const problems = [];
      page.on("console", (m) => m.type() === "error" && problems.push(m.text()));
      page.on("pageerror", (e) => problems.push(String(e)));
      page.on("requestfailed", (r) => problems.push(`falla ${r.url()}`));
      const url = pathToFileURL(join(ROOT, `${shot.page}.html`)).href + (shot.query ? `?${shot.query}` : "");
      await page.goto(url, { waitUntil: "load" });
      await page.evaluate(() => document.fonts.ready);
      // Referencias a iconos que no están en el sprite de la página
      const missing = await page.evaluate(() =>
        [...document.querySelectorAll("use")]
          .map((u) => u.getAttribute("href"))
          .filter((h) => h && !document.querySelector(h)),
      );
      if (missing.length) problems.push(`iconos sin símbolo: ${[...new Set(missing)].join(", ")}`);
      const file = join(OUT, `${shot.name}-${label}.png`);
      await page.screenshot({ path: file, fullPage: Boolean(shot.fullPage) });
      console.log(`${problems.length ? "✗" : "✓"} ${shot.name}-${label}.png${problems.length ? `\n    ${problems.join("\n    ")}` : ""}`);
      failures += problems.length;
      await context.close();
    }
  }
} finally {
  await browser.close();
}
process.exit(failures ? 1 : 0);
