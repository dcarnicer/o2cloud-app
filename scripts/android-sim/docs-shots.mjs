#!/usr/bin/env node
// La imagen de Android en la documentación (docs/screenshots/android.png): la app de
// verdad en el emulador, con los datos inventados del arnés, y su teléfono dibujado.
//
//   node scripts/android-sim/docs-shots.mjs [carpeta con docs/screenshots]
//
// Con el emulador encendido, en español y con la app de pruebas (`sim.mjs up`). La página
// web usa la misma imagen: después, scripts/ui-harness/site-images.mjs.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(process.argv[2] ?? join(HERE, "..", ".."));
const DEST = join(REPO, "docs", "screenshots", "android.png");
const WORK = process.env.CUMULO_SIM_DIR ?? "/tmp/cumulo-android-sim";
const SERIAL = `emulator-${process.env.CUMULO_AVD_PORT ?? 5580}`;
const ADB = join(process.env.ANDROID_HOME ?? join(homedir(), "Library", "Android", "sdk"), "platform-tools", "adb");
const harness = createRequire(join(HERE, "..", "ui-harness", "package.json"));
const { chromium } = harness("playwright-core");
const { PNG } = harness("pngjs");

const sim = (...args) => execFileSync(process.execPath, [join(HERE, "sim.mjs"), ...args], { stdio: ["ignore", "ignore", "inherit"] });
const shell = (...args) => execFileSync(ADB, ["-s", SERIAL, "shell", ...args], { encoding: "utf8" });
const bar = (...args) => shell("am", "broadcast", "-a", "com.android.systemui.demo", "-e", "command", ...args);

/** Las capturas, de izquierda a derecha, y los toques que llevan a cada una. La app
 * recuerda dónde se quedó: dos toques en la pestaña de Inicio, y está al principio. */
const SHOTS = [
  ["docs-inicio", "touch 143,2270\nwait 1\ntouch 143,2270\nwait 2"],
  ["docs-copia", "touch Ajustes\nwait 2"],
  ["docs-musica", "key BACK\nwait 1\ntouch Música\nwait 3"],
];

/** La copia automática, encendida y al día desde hace dos minutos. */
const BACKUP = {
  enabled: true, videos: true, live_videos: false, access: "authorized", looking: null, left: 0,
  waiting: { photos: 0, videos: 0, bytes: 0 }, failed: 0, earlier: 0, up_to_date: Date.now() - 2 * 60_000,
  wakes: 0, woken: null, problem: null,
};

// La barra de abajo, la de los gestos. La de arriba, la de los anuncios de Android:
// ni avisos ni la hora de ahora.
shell("cmd", "overlay", "enable", "com.android.internal.systemui.navbar.gestural");
shell("settings", "put", "global", "sysui_demo_allowed", "1");
bar("enter");
bar("clock", "-e", "hhmm", "0941");
bar("notifications", "-e", "visible", "false");
bar("battery", "-e", "level", "100", "-e", "plugged", "false");
try {
  sim("open", "mock", JSON.stringify({ iosBackup: BACKUP }));
  for (const [name, steps] of SHOTS) sim("touch", `${steps}\nshot ${name}`);
} finally {
  bar("exit");
}

const phone = ([name]) => {
  const shot = readFileSync(join(WORK, "shots", `${name}.png`)).toString("base64");
  return `<div class="phone"><img src="data:image/png;base64,${shot}" alt=""><span></span></div>`;
};
const html = `<!doctype html><meta charset="utf-8"><style>
  html, body { margin: 0; background: transparent; }
  .stage { display: inline-flex; gap: 44px; padding: 40px 56px 72px; }
  .phone { position: relative; padding: 9px; border-radius: 48px; background: #17181c;
           box-shadow: inset 0 0 0 2px #4b4d55, 0 2px 6px rgb(0 0 0 / 0.1), 0 18px 46px rgb(0 0 0 / 0.28); }
  .phone img { display: block; width: 393px; border-radius: 39px; }
  .phone span { position: absolute; top: 20px; left: calc(50% - 9px); width: 18px; height: 18px; border-radius: 50%; background: #000; }
</style><div class="stage">${SHOTS.map(phone).join("")}</div>`;

const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 1500, height: 1100 }, deviceScaleFactor: 1.5 });
  await page.setContent(html);
  const shot = await page.locator(".stage").screenshot({ omitBackground: true });
  const small = PNG.sync.write(PNG.sync.read(shot), { deflateLevel: 9, deflateStrategy: 1, filterType: -1 });
  writeFileSync(DEST, small.length < shot.length ? small : shot);
  console.log(DEST);
} finally {
  await browser.close();
}
