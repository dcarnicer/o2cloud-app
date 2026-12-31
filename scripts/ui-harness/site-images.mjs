#!/usr/bin/env node
// Las imágenes de la página web (site/img/), hechas con Chrome headless a
// partir de las capturas de la documentación y del icono de la app.
//
//   node scripts/ui-harness/site-images.mjs [otra copia del repositorio]
//
// - Cada captura de docs/screenshots/ que usa la página, en WebP a 1392 px (la
//   ventana a 1×) y a 720 px (móviles).
// - Los iconos: icon-32.png e icon-96.png (favicon y cabecera) y
//   apple-touch-icon.png (180 px, con fondo), recortados al cuadrado del icono.
// - social.png (1200 × 630): la imagen al compartir un enlace (Open Graph,
//   la vista previa del repositorio en GitHub).
//
// Las capturas salen del arnés (docs-shots.mjs), con datos inventados: rehaz
// primero esas si cambia la interfaz. No abre la app ni llama al CLI, y la
// página que dibuja social.png no sale a la red.

import { readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { PNG } from "pngjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(process.argv[2] ?? join(HERE, "..", ".."));
const SHOTS = join(REPO, "docs", "screenshots");
const DEST = join(REPO, "site", "img");

/** Las capturas que usa site/index.html, y sus anchos. */
const SCREENSHOTS = ["main-window", "windows", "activity", "camera", "music-dark", "home", "iphone", "android"];
const WIDTHS = [1392, 720];
const WEBP_QUALITY = 0.86;

const dataUrl = (file) => `data:image/png;base64,${readFileSync(file).toString("base64")}`;

function recompress(buffer) {
  const png = PNG.sync.read(buffer);
  const smaller = PNG.sync.write(png, { deflateLevel: 9, deflateStrategy: 1, filterType: -1 });
  return smaller.length < buffer.length ? smaller : buffer;
}

function save(name, buffer) {
  const file = join(DEST, name);
  writeFileSync(file, buffer);
  console.log(`${relative(REPO, file)}  ${(statSync(file).size / 1024).toFixed(0)} KB`);
}

/** En la página: escala una imagen a un ancho, a mitades (se ve más nítido que de una vez). */
const RESIZE = `
  window.loadImage = async (src) => { const img = new Image(); img.src = src; await img.decode(); return img; };
  window.scaleTo = (source, sx, sy, sw, sh, width, height, background) => {
    let cur = source, x = sx, y = sy, w = sw, h = sh;
    while (w / 2 >= width) {
      const c = document.createElement("canvas");
      c.width = Math.round(w / 2); c.height = Math.round(h / 2);
      const ctx = c.getContext("2d");
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(cur, x, y, w, h, 0, 0, c.width, c.height);
      cur = c; x = 0; y = 0; w = c.width; h = c.height;
    }
    const c = document.createElement("canvas");
    c.width = width; c.height = height;
    const ctx = c.getContext("2d");
    if (background) { ctx.fillStyle = background; ctx.fillRect(0, 0, width, height); }
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(cur, x, y, w, h, 0, 0, width, height);
    return c;
  };
  /** El cuadrado que ocupa el icono, sin el margen transparente ni la sombra. */
  window.iconBox = (img) => {
    const c = document.createElement("canvas");
    c.width = img.naturalWidth; c.height = img.naturalHeight;
    const ctx = c.getContext("2d");
    ctx.drawImage(img, 0, 0);
    const { data, width, height } = ctx.getImageData(0, 0, c.width, c.height);
    let left = width, right = 0, top = height, bottom = 0;
    for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
      if (data[(y * width + x) * 4 + 3] > 200) {
        if (x < left) left = x; if (x > right) right = x;
        if (y < top) top = y; if (y > bottom) bottom = y;
      }
    }
    const side = Math.max(right - left, bottom - top) + 1;
    return { x: Math.round((left + right + 1 - side) / 2), y: Math.round((top + bottom + 1 - side) / 2), side };
  };
`;

const fromDataUrl = (url) => Buffer.from(url.slice(url.indexOf(",") + 1), "base64");

function socialPage(icon, shot) {
  return `<!doctype html><html lang="es"><head><meta charset="utf-8"><style>
  html, body { margin: 0; width: 1200px; height: 630px; overflow: hidden; }
  body {
    position: relative; color: #fff;
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
    background:
      radial-gradient(circle at 86% 92%, rgba(244, 184, 160, 0.55) 0, rgba(244, 184, 160, 0) 42%),
      linear-gradient(135deg, #1d1640 0%, #31246f 45%, #5b43b4 100%);
  }
  .text { position: absolute; left: 64px; top: 64px; width: 470px; }
  .icon { display: block; width: 104px; height: 104px; margin: 0 0 26px; }
  h1 { margin: 0 0 14px; font-size: 72px; line-height: 1; font-weight: 800; letter-spacing: -1px; }
  .lead { margin: 0 0 18px; font-size: 35px; line-height: 1.18; font-weight: 650; }
  .os { margin: 0 0 34px; font-size: 27px; color: #e9e4ff; }
  .tag { display: inline-block; padding: 9px 18px; border-radius: 999px; font-size: 21px; font-weight: 600;
         background: rgba(255, 255, 255, 0.14); border: 1px solid rgba(255, 255, 255, 0.4); }
  .shot { position: absolute; left: 512px; top: 140px; width: 680px; height: auto; }
</style></head><body>
  <div class="text">
    <img class="icon" src="${icon}" alt="">
    <h1>Cúmulo</h1>
    <p class="lead">O2&nbsp;Cloud en el ordenador<br>y en el móvil</p>
    <p class="os">macOS · Windows · Linux<br>iPhone · Android</p>
    <span class="tag">Gratis · Código abierto · No oficial</span>
  </div>
  <img class="shot" src="${shot}" alt="">
</body></html>`;
}

const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1 });
  // Nada de red: todo va en data: URLs.
  await page.route("**/*", (route) => (route.request().url().startsWith("data:") ? route.continue() : route.abort()));
  await page.setContent("<!doctype html><title>site-images</title>");
  await page.addScriptTag({ content: RESIZE });

  for (const name of SCREENSHOTS) {
    const src = dataUrl(join(SHOTS, `${name}.png`));
    for (const width of WIDTHS) {
      const out = await page.evaluate(
        async ({ src, width, quality }) => {
          const img = await window.loadImage(src);
          const height = Math.round((img.naturalHeight * width) / img.naturalWidth);
          const canvas = window.scaleTo(img, 0, 0, img.naturalWidth, img.naturalHeight, width, height);
          return canvas.toDataURL("image/webp", quality);
        },
        { src, width, quality: WEBP_QUALITY },
      );
      if (!out.startsWith("data:image/webp")) throw new Error("Este Chrome no codifica WebP");
      save(`${name}-${width}.webp`, fromDataUrl(out));
    }
  }

  const icon = dataUrl(join(REPO, "app-icon.png"));
  const icons = [
    ["icon-32.png", 32, null],
    ["icon-96.png", 96, null],
    ["apple-touch-icon.png", 180, "#eef0f6"],
  ];
  for (const [file, size, background] of icons) {
    const out = await page.evaluate(
      async ({ icon, size, background }) => {
        const img = await window.loadImage(icon);
        const box = window.iconBox(img);
        return window.scaleTo(img, box.x, box.y, box.side, box.side, size, size, background).toDataURL("image/png");
      },
      { icon, size, background },
    );
    save(file, recompress(fromDataUrl(out)));
  }

  const iconForSocial = await page.evaluate(async ({ icon }) => {
    const img = await window.loadImage(icon);
    const box = window.iconBox(img);
    return window.scaleTo(img, box.x, box.y, box.side, box.side, 208, 208).toDataURL("image/png");
  }, { icon });
  await page.setContent(socialPage(iconForSocial, dataUrl(join(SHOTS, "main-window.png"))));
  await page.evaluate(() => Promise.all([...document.images].map((img) => img.decode())));
  save("social.png", recompress(await page.screenshot({ type: "png" })));
} finally {
  await browser.close();
}
