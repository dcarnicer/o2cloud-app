#!/usr/bin/env node
// La imagen del iPhone en la documentación (docs/screenshots/iphone.png), con
// los datos inventados del arnés: tres pantallas, cada una en su teléfono.
//
//   node scripts/ui-harness/ios-docs-shots.mjs [--no-build] [--no-capture]
//
// Captura las pantallas con ios.mjs (en scripts/ui-harness/out/ios-docs/) y les
// dibuja el teléfono, la isla y la hora, que en el arnés no salen. La página
// web usa la misma imagen: después, site-images.mjs.

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { PNG } from "pngjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, "..", "..");
const RAW = join(HERE, "out", "ios-docs");
const DEST = join(REPO, "docs", "screenshots", "iphone.png");
/** Lo que cabe sin que la imagen pese de más. */
const SCALE = 1.5;

/** Las capturas, de izquierda a derecha, y sus escenarios. */
const SHOTS = ["fotos", "copia-activar-activada", "musica-album"];
const SCENARIOS = ["fotos", "copia-activar", "musica"];

const flags = new Set(process.argv.slice(2));
if (!flags.has("--no-capture")) {
  const args = [join(HERE, "ios.mjs"), "--only", SCENARIOS.join(","), "--out", RAW];
  if (flags.has("--no-build")) args.push("--no-build");
  if (spawnSync(process.execPath, args, { cwd: REPO, stdio: "inherit" }).status !== 0) {
    console.error("ios.mjs ha fallado: la imagen se queda como estaba.");
    process.exit(1);
  }
}

const phone = (name) => {
  const file = join(RAW, `${name}.png`);
  if (!existsSync(file)) throw new Error(`Falta ${relative(REPO, file)}: ¿falló su escenario?`);
  return `<div class="phone"><div class="screen">
    <img src="data:image/png;base64,${readFileSync(file).toString("base64")}" alt="">
    <span class="time">9:41</span><span class="island"></span>
    <svg class="battery" width="27" height="13" viewBox="0 0 27 13"><rect x="0.5" y="0.5" width="23" height="12" rx="3.8" fill="none" stroke="#000" opacity="0.4"/><rect x="2" y="2" width="20" height="9" rx="2.4"/><path d="M25 4.5v4c.8-.3 1.4-1.1 1.4-2s-.6-1.7-1.4-2z" opacity="0.5"/></svg>
  </div></div>`;
};

const html = `<!doctype html><html><head><meta charset="utf-8"><style>
  html, body { margin: 0; background: transparent; }
  .stage { display: inline-flex; gap: 44px; padding: 40px 56px 72px; font-family: -apple-system, sans-serif; }
  .phone { padding: 11px; border-radius: 66px; background: #17181c;
           box-shadow: inset 0 0 0 2px #4b4d55, 0 2px 6px rgb(0 0 0 / 0.1), 0 18px 46px rgb(0 0 0 / 0.28); }
  .screen { position: relative; width: 393px; height: 852px; border-radius: 55px; overflow: hidden; background: #fff; }
  .screen > img { display: block; width: 393px; height: 852px; }
  .time { position: absolute; top: 21px; left: 0; width: 133px; text-align: center; font-size: 17px; font-weight: 600; line-height: 22px; }
  .island { position: absolute; top: 14px; left: 134px; width: 125px; height: 37px; border-radius: 19px; background: #000; }
  .battery { position: absolute; top: 26px; right: 38px; }
</style></head><body><div class="stage">${SHOTS.map(phone).join("")}</div></body></html>`;

const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 1600, height: 1100 }, deviceScaleFactor: SCALE });
  // Nada sale a la red: las imágenes van dentro de la página.
  await page.route("**/*", (route) => (route.request().url().startsWith("data:") ? route.continue() : route.abort()));
  await page.setContent(html);
  await page.waitForFunction(() => [...document.images].every((img) => img.complete && img.naturalWidth > 0));
  const shot = await page.locator(".stage").screenshot({ omitBackground: true });
  const small = PNG.sync.write(PNG.sync.read(shot), { deflateLevel: 9, deflateStrategy: 1, filterType: -1 });
  const best = small.length < shot.length ? small : shot;
  writeFileSync(DEST, best);
  const { width, height } = PNG.sync.read(best);
  console.log(`${relative(REPO, DEST)}  ${width}×${height}  ${Math.round(best.length / 1024)} KB`);
} finally {
  await browser.close();
}
