#!/usr/bin/env node
// Las capturas de la documentación, con los datos inventados del arnés.
//
//   node scripts/ui-harness/docs-shots.mjs [--only nombre[,nombre…]] [--no-build]
//        [--no-capture] [--scale 2]
//
// 1. Captura los escenarios de docs-scenarios.mjs con capture.mjs (Chrome
//    headless, IPC simulado, a 2×) en scripts/ui-harness/out/docs/.
// 2. A cada captura le pone el marco de una ventana, como una captura de
//    ventana de macOS: esquinas redondeadas, borde fino, sombra suave y fondo
//    transparente. A la de Windows, además, la barra de título del sistema,
//    que el arnés no dibuja (la app no la pinta: es de Windows).
// 3. La recomprime y la deja en docs/screenshots/<nombre>.png, y avisa de las
//    que pasen de 600 KB o de un total de 5 MB.
//
// Nunca abre la app real ni llama al CLI: lo mismo que capture.mjs.

import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { PNG } from "pngjs";

import { scenarios } from "./docs-scenarios.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, "..", "..");
const RAW = join(HERE, "out", "docs");
const DEST = join(REPO, "docs", "screenshots");
const MAX_FILE = 600 * 1024;
const MAX_TOTAL = 5 * 1024 * 1024;

function parseArgs(argv) {
  const args = { only: null, build: true, capture: true, scale: 2 };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    const value = () => {
      const next = argv[++i];
      if (next === undefined) throw new Error(`Falta el valor de ${arg}`);
      return next;
    };
    if (arg === "--only") args.only = value().split(",").map((s) => s.trim()).filter(Boolean);
    else if (arg === "--no-build") args.build = false;
    else if (arg === "--no-capture") args.capture = false;
    else if (arg === "--scale") args.scale = Number(value());
    else if (arg === "--help" || arg === "-h") {
      console.log(readFileSync(fileURLToPath(import.meta.url), "utf8").split("\n").slice(1, 5).join("\n"));
      process.exit(0);
    } else throw new Error(`Argumento desconocido: ${arg}`);
  }
  if (!(args.scale >= 1)) throw new Error("--scale debe ser 1 o más");
  return args;
}

const args = parseArgs(process.argv.slice(2));

/** Cada captura: su escenario, su número (el que le da capture.mjs) y su ventana. */
const shots = scenarios
  .map((scenario, index) => {
    const nn = String(index + 1).padStart(2, "0");
    const { width = 1280, height = 800 } = scenario.size ?? {};
    const platform = scenario.variant?.platform ?? "mac";
    const dark = !!scenario.variant?.dark;
    // El nombre que le da capture.mjs (fileName): NN-nombre[-ancho][-sistema][-dark].png.
    const raw =
      `${nn}-${scenario.name}` +
      (width !== 1280 ? `-${width}` : "") +
      (platform !== "mac" ? `-${platform}` : "") +
      (dark ? "-dark" : "") +
      ".png";
    return { name: scenario.name, raw, width, height, platform, dark };
  })
  .filter((shot) => !args.only || args.only.includes(shot.name));

if (!shots.length) {
  console.error(`Ninguna captura se llama ${args.only.join(",")}: ${scenarios.map((s) => s.name).join(", ")}`);
  process.exit(1);
}

// ---------- 1. Capturar ----------

if (args.capture) {
  const captureArgs = [
    join(HERE, "capture.mjs"),
    "--scenarios",
    join(HERE, "docs-scenarios.mjs"),
    "--scale",
    String(args.scale),
    "--out",
    RAW,
    "--no-axe",
  ];
  if (args.only) captureArgs.push("--only", shots.map((s) => s.name).join(","));
  if (!args.build) captureArgs.push("--no-build");
  const result = spawnSync(process.execPath, captureArgs, { cwd: REPO, stdio: "inherit" });
  if (result.status !== 0) {
    console.error(`capture.mjs terminó con ${result.status}: no se tocan las capturas de docs/screenshots/.`);
    process.exit(1);
  }
}

// ---------- 2. El marco ----------

const dataUrl = (file) => `data:image/png;base64,${readFileSync(file).toString("base64")}`;
const ICON = dataUrl(join(REPO, "src-tauri", "icons", "32x32.png"));

/** La barra de título de Windows 11 (claro): icono, título y los tres botones. */
const WINDOWS_TITLEBAR = `
  <div class="titlebar">
    <img class="titlebar__icon" src="${ICON}" alt="">
    <span class="titlebar__title">Cúmulo</span>
    <span class="titlebar__buttons">
      <span><svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5.5h10" stroke="#1a1a1a" stroke-width="1"/></svg></span>
      <span><svg width="10" height="10" viewBox="0 0 10 10"><rect x="0.5" y="0.5" width="9" height="9" fill="none" stroke="#1a1a1a" stroke-width="1"/></svg></span>
      <span><svg width="10" height="10" viewBox="0 0 10 10"><path d="M0.5 0.5l9 9M9.5 0.5l-9 9" stroke="#1a1a1a" stroke-width="1"/></svg></span>
    </span>
  </div>`;

function frameHtml(shot, image) {
  const windows = shot.platform === "windows";
  // macOS: esquinas de 12 pt; Windows 11: de 8 px.
  const radius = windows ? 8 : 12;
  return `<!doctype html>
<html><head><meta charset="utf-8"><style>
  html, body { margin: 0; background: transparent; }
  .stage { display: inline-block; padding: 40px 56px 72px; }
  .window {
    position: relative;
    border-radius: ${radius}px;
    overflow: hidden;
    background: ${shot.dark ? "#1e1e1e" : "#ffffff"};
    box-shadow:
      0 0 0 0.5px rgba(0, 0, 0, ${shot.dark ? 0.6 : 0.26}),
      0 2px 6px rgba(0, 0, 0, 0.08),
      0 18px 46px rgba(0, 0, 0, 0.28);
  }
  /* El borde claro de dentro de las ventanas oscuras de macOS. */
  .window::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    pointer-events: none;
    box-shadow: ${shot.dark ? "inset 0 0 0 0.5px rgba(255, 255, 255, 0.22)" : "none"};
  }
  .window > img.content { display: block; width: ${shot.width}px; height: ${shot.height}px; }
  .titlebar {
    display: flex;
    align-items: center;
    height: 32px;
    background: #ffffff;
    font: 12px "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif;
    color: #1a1a1a;
    border-bottom: 1px solid #ececec;
  }
  .titlebar__icon { width: 16px; height: 16px; margin: 0 10px 0 12px; }
  .titlebar__title { flex: 1; }
  .titlebar__buttons { display: flex; height: 100%; }
  .titlebar__buttons span { display: grid; place-items: center; width: 46px; }
</style></head>
<body><div class="stage"><div class="window">${windows ? WINDOWS_TITLEBAR : ""}<img class="content" src="${image}" alt=""></div></div></body></html>`;
}

/** Recomprime un PNG con zlib al máximo y los filtros por línea que mejor van. */
function recompress(buffer) {
  const png = PNG.sync.read(buffer);
  const smaller = PNG.sync.write(png, { deflateLevel: 9, deflateStrategy: 1, filterType: -1 });
  return smaller.length < buffer.length ? smaller : buffer;
}

async function main() {
  mkdirSync(DEST, { recursive: true });
  const browser = await chromium.launch({ channel: "chrome", headless: true });
  const written = [];
  try {
    for (const shot of shots) {
      const source = join(RAW, shot.raw);
      if (!existsSync(source)) throw new Error(`Falta ${relative(REPO, source)}: ¿falló su escenario?`);
      const context = await browser.newContext({
        viewport: { width: shot.width + 200, height: shot.height + 200 },
        deviceScaleFactor: args.scale,
      });
      // Nada sale a la red: la página es el HTML del marco con sus imágenes dentro.
      await context.route("**/*", (route) => route.abort());
      const page = await context.newPage();
      await page.setContent(frameHtml(shot, dataUrl(source)));
      await page.waitForFunction(() => [...document.images].every((img) => img.complete && img.naturalWidth > 0));
      const framed = await page.locator(".stage").screenshot({ omitBackground: true });
      await context.close();
      const out = join(DEST, `${shot.name}.png`);
      writeFileSync(out, recompress(framed));
      written.push(out);
    }
  } finally {
    await browser.close();
  }

  let total = 0;
  const heavy = [];
  for (const file of written) {
    const size = statSync(file).size;
    total += size;
    if (size > MAX_FILE) heavy.push(file);
    console.log(`  ${relative(REPO, file)}  ${Math.round(size / 1024)} KB`);
  }
  console.log(`${written.length} capturas, ${(total / 1024 / 1024).toFixed(2)} MB → ${relative(REPO, DEST)}/`);
  if (heavy.length) console.warn(`⚠ Más de ${MAX_FILE / 1024} KB: ${heavy.map((f) => relative(REPO, f)).join(", ")}`);
  if (!args.only && total > MAX_TOTAL) console.warn(`⚠ Entre todas pasan de ${MAX_TOTAL / 1024 / 1024} MB`);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
