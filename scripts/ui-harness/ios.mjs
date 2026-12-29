#!/usr/bin/env node
// Capturas de la interfaz del móvil (src-ios) con el IPC de Tauri simulado.
//
//   node scripts/ui-harness/ios.mjs [--only nombre[,nombre…]] [--out carpeta]
//        [--no-build] [--axe] [--list] [--port 5198] [--jobs 5]
//
// Compila `src-ios` (`npm run build:ios`), sirve `dist-ios` desde aquí mismo y
// abre el Chrome del sistema en headless con la pantalla de un iPhone (393×852
// a 3×, táctil), con stable.js y mock-tauri.js inyectados: la misma cuenta
// inventada que el arnés del escritorio. Recorre los escenarios de
// ios-scenarios.mjs y deja los PNG en `scripts/ui-harness/out/ios/` (o en
// --out). Nunca abre la app ni el simulador, ni llama al CLI.
//
// Chrome no es el WebKit del iPhone: sirve para ver la composición y el
// comportamiento, no para dar por buena la app. Las zonas seguras (la isla de
// arriba y la barra de inicio de abajo) se simulan con `--safe-top` y
// `--safe-bottom` (ios.css las toma de `env()` en el teléfono).

import { spawnSync } from "node:child_process";
import { createReadStream, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { dirname, extname, join, normalize, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

import { buildFixture } from "./fixture.mjs";
import { placeholderTile, silentWav } from "./media.mjs";
import { scenarios } from "./ios-scenarios.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, "..", "..");
const DIST = join(REPO, "dist-ios");

const args = { only: null, out: join(HERE, "out", "ios"), build: true, axe: false, list: false, port: 5198, jobs: 5 };
for (let i = 2; i < process.argv.length; i++) {
  const arg = process.argv[i];
  const value = () => {
    const next = process.argv[++i];
    if (next === undefined) throw new Error(`Falta el valor de ${arg}`);
    return next;
  };
  if (arg === "--only") args.only = value().split(",").map((s) => s.trim()).filter(Boolean);
  else if (arg === "--out") args.out = resolve(value());
  else if (arg === "--no-build") args.build = false;
  else if (arg === "--axe") args.axe = true;
  else if (arg === "--list") args.list = true;
  else if (arg === "--port") args.port = Number(value());
  else if (arg === "--jobs") args.jobs = Math.max(1, Number(value()));
  else throw new Error(`Argumento desconocido: ${arg}`);
}

if (args.list) {
  for (const scenario of scenarios) console.log(`${scenario.name}  ${scenario.title}`);
  process.exit(0);
}

const selected = args.only
  ? scenarios.filter((s) => args.only.some((wanted) => s.name === wanted || s.name.includes(wanted)))
  : scenarios;
if (!selected.length) {
  console.error(`Ningún escenario coincide con --only ${args.only.join(",")}. Usa --list.`);
  process.exit(1);
}

if (args.build) {
  const built = spawnSync("npm", ["run", "build:ios"], { cwd: REPO, stdio: "inherit" });
  if (built.status !== 0) process.exit(built.status ?? 1);
}
if (!existsSync(join(DIST, "index.html"))) throw new Error("No hay dist-ios: quita --no-build.");

// ---------- Servir dist-ios ----------

const TYPES = { ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png" };
const server = createServer((request, response) => {
  const path = normalize(decodeURIComponent(new URL(request.url, "http://x").pathname));
  const file = join(DIST, path === "/" ? "index.html" : path);
  if (!file.startsWith(DIST) || !existsSync(file) || !statSync(file).isFile()) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream", "cache-control": "no-store" });
  createReadStream(file).pipe(response);
});
await new Promise((done, failed) => server.once("error", failed).listen(args.port, "127.0.0.1", done));
const BASE_URL = `http://127.0.0.1:${args.port}/`;

// ---------- Los escenarios ----------

const fixture = buildFixture();
const MOCK = readFileSync(join(HERE, "mock-tauri.js"), "utf8");
const STABLE = readFileSync(join(HERE, "stable.js"), "utf8");
const TILE = placeholderTile();
const WAV = silentWav(230);
const PHONE = {
  viewport: { width: 393, height: 852 },
  deviceScaleFactor: 3,
  isMobile: true,
  hasTouch: true,
  userAgent:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148",
};
/** Lo que `env(safe-area-inset-*)` vale en un iPhone con isla: de pie y de
 *  lado (`safe: "landscape"` en el escenario). */
const SAFE_AREAS = {
  portrait: { top: 59, bottom: 34, left: 0, right: 0 },
  landscape: { top: 0, bottom: 21, left: 59, right: 59 },
};
const safeScript = (safe) => `document.addEventListener("DOMContentLoaded", () => {
  for (const [side, px] of Object.entries(${JSON.stringify(safe)})) {
    document.documentElement.style.setProperty("--safe-" + side, px + "px");
  }
});`;

/** Con --axe: axe-core (WCAG 2.1 A y AA) en cada captura; lo que encuentra
 *  se lista al final y queda en axe.json, sin hacer fallar la pasada. */
const AXE_SOURCE = args.axe ? readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8") : "";
const AXE_TAGS = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"];
const axeFound = [];

mkdirSync(args.out, { recursive: true });
const browser = await chromium.launch({ channel: "chrome", headless: true });
let failed = 0;

/** Un escenario, en su propia página: varios van a la vez, y lo que dice
 *  cada uno sale junto al acabar. */
async function runScenario({ scenario, dark }) {
  const lines = [];
  let h = null;
  const context = await browser.newContext({
    ...PHONE,
    ...(scenario.size ? { viewport: scenario.size } : {}),
    locale: "es-ES",
    timezoneId: "Europe/Madrid",
    colorScheme: dark ? "dark" : "light",
    reducedMotion: "reduce",
  });
  await context.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.origin === new URL(BASE_URL).origin) return route.continue();
    if (["blob:", "data:"].includes(url.protocol)) return route.continue();
    if (url.hostname === "media.harness.invalid") {
      if (h.mediaDown) return route.abort();
      return route.fulfill({ status: 200, contentType: "audio/wav", body: WAV, headers: { "accept-ranges": "bytes" } });
    }
    if (url.hostname === "tile.openstreetmap.org") return route.fulfill({ status: 200, contentType: "image/png", body: TILE });
    return route.abort();
  });
  // Algo que no aparece se sabe en unos segundos: el backend es simulado.
  context.setDefaultTimeout(8_000);
  const page = await context.newPage();
  const problems = [];
  page.on("pageerror", (error) => problems.push(`pageerror: ${error.message}`));
  page.on("console", (message) => {
    // Con la música cortada a propósito, que falle es lo que se prueba.
    if (message.location().url.includes("media.harness.invalid") && message.text().includes("ERR_FAILED")) return;
    if (message.type() === "error") problems.push(`console: ${message.text()}`);
  });
  await page.addInitScript({
    content: `window.__HARNESS_FIXTURE__ = ${JSON.stringify(fixture)};\nwindow.__HARNESS_CONFIG__ = ${JSON.stringify(scenario.config ?? {})};`,
  });
  await page.addInitScript({ content: STABLE });
  await page.addInitScript({ content: MOCK });
  await page.addInitScript({ content: safeScript(SAFE_AREAS[scenario.safe ?? "portrait"]) });

  const suffix = dark ? "-oscuro" : "";
  h = {
    /** Los enlaces de la música y los vídeos no abren. */
    mediaDown: false,
    page,
    fixture,
    dark,
    wait: (ms) => page.waitForTimeout(ms),
    /** Nada pendiente en el backend simulado y las imágenes cargadas. */
    async settle(extra = 200) {
      for (let round = 0; round < 3; round++) {
        await page.waitForFunction(() => window.__harness && window.__harness.pending === 0, null, { timeout: 15000 });
        await page.waitForTimeout(150);
      }
      await page
        .waitForFunction(() => [...document.images].every((image) => image.complete), null, { timeout: 8000 })
        .catch(() => {});
      await page.waitForTimeout(extra);
    },
    /** Toca el primer elemento con ese nombre accesible o ese texto. */
    async tap(name, { role = null, exact = true } = {}) {
      const target = role
        ? page.getByRole(role, { name, exact })
        : page.getByRole("button", { name, exact }).or(page.getByRole("tab", { name, exact })).or(page.getByRole("link", { name, exact }));
      await target.filter({ visible: true }).first().click();
      await h.settle();
    },
    /** Arrastra un dedo de un punto a otro (CDP: Playwright solo sabe tocar). */
    async swipe(from, to, steps = 8) {
      const cdp = await context.newCDPSession(page);
      const at = (x, y) => [{ x: Math.round(x), y: Math.round(y), id: 1 }];
      await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: at(from.x, from.y) });
      for (let step = 1; step <= steps; step++) {
        const part = step / steps;
        await cdp.send("Input.dispatchTouchEvent", {
          type: "touchMove",
          touchPoints: at(from.x + (to.x - from.x) * part, from.y + (to.y - from.y) * part),
        });
        await page.waitForTimeout(16);
      }
      await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      await cdp.detach();
      await page.waitForTimeout(350);
    },
    async shot(part = "") {
      const file = `${scenario.name}${part ? `-${part}` : ""}${suffix}.png`;
      await page.screenshot({ path: join(args.out, file), animations: "disabled" });
      lines.push(`  ${file}`);
      if (!args.axe) return;
      await page.evaluate(AXE_SOURCE);
      // Lo que está a la vista: la hoja abierta, o la página.
      const violations = await page.evaluate(async (tags) => {
        const open = document.querySelector("dialog[open]");
        const out = await window.axe.run(open ?? document, {
          runOnly: { type: "tag", values: tags },
          // `meta-viewport`: la app no se amplía con un pellizco, como
          // cualquier app (lo que crece es su letra, con la del sistema).
          rules: { "meta-viewport": { enabled: false } },
          resultTypes: ["violations"],
        });
        return out.violations.map((rule) => ({
          id: rule.id,
          impact: rule.impact,
          help: rule.help,
          nodes: rule.nodes.slice(0, 6).map((node) => ({
            target: node.target.join(" "),
            html: node.html.replace(/\s+/g, " ").slice(0, 140),
            failure: (node.failureSummary ?? "").replace(/\s+/g, " ").trim().slice(0, 240),
          })),
          count: rule.nodes.length,
        }));
      }, AXE_TAGS);
      for (const violation of violations) axeFound.push({ shot: file, ...violation });
    },
    /** Cambia lo que simula el backend (mock-tauri.js), también al recargar. */
    configure: (change) => page.evaluate((c) => window.__harness.configure(c), change),
    /** La página otra vez, como cuando iOS cierra la app y se vuelve a abrir. */
    async reload() {
      await page.reload({ waitUntil: "domcontentloaded" });
      await h.settle();
    },
    /** Las llamadas a ese comando, con sus argumentos. */
    calls: (command) => page.evaluate((c) => window.__harness.calls.filter((call) => call.cmd === c), command),
    /** La última llamada a ese comando lleva esos argumentos (y puede llevar más). */
    async called(command, wanted) {
      const last = (await h.calls(command)).at(-1);
      const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
      if (!last) problems.push(`no se llamó a ${command}`);
      else if (!Object.entries(wanted).every(([key, value]) => same(last.args[key], value))) {
        problems.push(`${command} llevó ${JSON.stringify(last.args)}, no ${JSON.stringify(wanted)}`);
      }
    },
    /** Una línea más en lo que se dice de este escenario: una medida. */
    note: (text) => lines.push(`  ${text}`),
    expect(condition, text) {
      if (!condition) problems.push(`no se cumple: ${text}`);
    },
  };
  lines.push(`${scenario.name}${suffix}: ${scenario.title}`);
  try {
    await page.goto(BASE_URL, { waitUntil: "domcontentloaded" });
    await scenario.run(h);
    const unknown = await page.evaluate(() => window.__harness?.unknown ?? []);
    if (unknown.length) problems.push(`comandos sin simular: ${[...new Set(unknown)].join(", ")}`);
  } catch (error) {
    const line = /ios-(?:scenarios|uploads|backup)\.mjs:\d+/.exec(error.stack ?? "")?.[0] ?? "";
    problems.push(`fallo: ${error.message.split("\n")[0]} ${line}`);
    await page.screenshot({ path: join(args.out, `${scenario.name}${suffix}-FALLO.png`) }).catch(() => {});
  }
  for (const problem of problems) lines.push(`  ✗ ${problem}`);
  failed += problems.length ? 1 : 0;
  await context.close();
  console.log(lines.join("\n"));
}

const pending = selected.flatMap((scenario) => (scenario.dark ? [false, true] : [false]).map((dark) => ({ scenario, dark })));
await Promise.all(
  Array.from({ length: Math.min(args.jobs, pending.length) }, async () => {
    for (let next = pending.shift(); next; next = pending.shift()) await runScenario(next);
  }),
);

await browser.close();
server.close();
if (args.axe) {
  writeFileSync(join(args.out, "axe.json"), JSON.stringify(axeFound, null, 2));
  axeFound.sort((a, b) => a.shot.localeCompare(b.shot));
  const rules = new Map();
  for (const found of axeFound) rules.set(found.id, [...(rules.get(found.id) ?? []), found]);
  console.log(axeFound.length ? "\naxe:" : "\naxe: nada");
  for (const [id, list] of rules) {
    console.log(`  ${id} (${list[0].impact}): ${list[0].help}`);
    for (const found of list.slice(0, 8)) console.log(`    ${found.shot}: ${found.count} · ${found.nodes[0].target}`);
    if (list.length > 8) console.log(`    … y ${list.length - 8} capturas más`);
  }
}
console.log(failed ? `\n${failed} con problemas` : "\nTodo bien");
process.exit(failed ? 1 : 0);
