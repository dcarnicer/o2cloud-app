// El primer plano del icono de Android: la nube de c-ventana.svg, sola y a la
// medida de un icono que cada teléfono recorta a su manera (108 dp, con lo
// que importa en los 66 del centro). El fondo y la versión a una tinta son
// vectores, en src-tauri/gen/android/app/src/main/res/drawable.
//
//   node design/icono/herramientas/android.mjs
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = new URL("../../../", import.meta.url);
const { chromium } = createRequire(new URL("scripts/ui-harness/package.json", root))("playwright-core");
const svg = readFileSync(new URL("../c-ventana.svg", import.meta.url), "utf8")
  .replace(/<g id="sombra">[\s\S]*?<\/g>/, "")
  .replace(/<rect x="100" y="100"[^>]*fill="url\(#placa\)"\/>/, "")
  .replace("translate(514 509) scale(1.1) translate(-514 -509)", "translate(512 512) scale(0.92) translate(-514 -492)");

const SIDE = 432;
const browser = await chromium.launch({ channel: "chrome", headless: true });
const page = await browser.newPage({ viewport: { width: SIDE, height: SIDE } });
await page.setContent(`<style>*{margin:0}svg{display:block;width:${SIDE}px;height:${SIDE}px}</style>${svg}`);
await page.screenshot({
  path: fileURLToPath(new URL("src-tauri/gen/android/app/src/main/res/mipmap-xxxhdpi/ic_launcher_foreground.png", root)),
  omitBackground: true,
});
await browser.close();
