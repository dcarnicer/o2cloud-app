#!/usr/bin/env node
// Capturas de la interfaz de Cúmulo con el IPC de Tauri simulado.
//
//   node scripts/ui-harness/capture.mjs [--only nombre[,nombre…]] [--width 1100]
//        [--height 750] [--platform mac|windows|linux] [--scale 2] [--out carpeta]
//        [--scenarios archivo.mjs] [--no-build] [--no-axe] [--osm-tiles] [--list] [--headed]
//        [--port 5199]
//
// Compila el front (`npm run build`), lo sirve con `vite preview` en el
// puerto 5199 (u otro con --port: dos copias del repo capturando a la vez no
// comparten servidor), abre el Chrome del sistema en headless con stable.js y
// mock-tauri.js inyectados y recorre los escenarios de scenarios.mjs. Deja los
// PNG y su INDEX.md en design/diagnostico/capturas/ (o en --out) y el resultado
// de axe-core en design/diagnostico/axe.json (o en --out). Nunca abre la app
// real ni llama al CLI. Para comparar dos ejecuciones: compare.mjs.

import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { chromium } from "playwright-core";

import { buildFixture } from "./fixture.mjs";
import { placeholderTile, silentWav, toneWav } from "./media.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, "..", "..");
const AXE_TAGS = ["wcag2a", "wcag2aa", "wcag21aa"];
const HEIGHTS = { 550: 360, 900: 700, 1100: 720, 1280: 800, 1440: 900 }; // 1100×720: la ventana por defecto; 550×360, la misma al 200 %

/**
 * La plataforma que ve la app (main.ts la saca de navigator.userAgent): en
 * macOS la barra de herramientas es también la de título, con los semáforos
 * sobre la franja de arriba de la barra lateral; en Windows y Linux la
 * ventana conserva su barra de título (que el arnés no dibuja, como no dibuja
 * la de macOS). Chrome en el Mac ya dice «Macintosh»: para las otras dos se
 * cambia el agente de usuario del contexto. Los semáforos de macOS se simulan
 * como en el prototipo (design/prototipo/prototipo.css, capa «simulacion»).
 */
const PLATFORMS = {
  mac: null,
  windows: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36 Edg/140.0.0.0",
  linux: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15",
};

/**
 * Los semáforos de la ventana en macOS, donde los pone `trafficLightPosition`
 * (tauri.conf.json): `x` es el borde izquierdo del primero y su centro queda
 * 2,3 pt por encima de `y` (medido en la app en macOS 27: con `y` 24, a 21,7 pt
 * del borde de arriba). Con `y` 28, a 25,7: en el centro de la fila de 52 px de
 * la barra, a la altura del título. Se dibujan de 12 px.
 */
const LIGHTS = (() => {
  const conf = JSON.parse(readFileSync(join(REPO, "src-tauri", "tauri.conf.json"), "utf8"));
  const { x = 20, y = 28 } = conf.app?.windows?.[0]?.trafficLightPosition ?? {};
  return { left: x, top: Math.round(y - 2.3 - 6) };
})();
const TRAFFIC_LIGHTS = `(() => {
  const draw = () => {
    if (document.documentElement.dataset.platform !== "mac" || document.getElementById("harness-traffic")) return;
    const box = document.createElement("div");
    box.id = "harness-traffic";
    box.setAttribute("aria-hidden", "true");
    box.style.cssText = "position:fixed;top:${LIGHTS.top}px;left:${LIGHTS.left}px;z-index:2147483647;display:flex;gap:8px;pointer-events:none";
    for (const color of ["#ff5f57", "#febc2e", "#28c840"]) {
      const light = document.createElement("span");
      light.style.cssText = \`width:12px;height:12px;border-radius:50%;background:\${color};box-shadow:inset 0 0 0 0.5px rgba(0,0,0,0.18)\`;
      box.appendChild(light);
    }
    document.body.appendChild(box);
  };
  document.addEventListener("DOMContentLoaded", () => {
    draw();
    new MutationObserver(draw).observe(document.documentElement, { attributes: true, attributeFilter: ["data-platform"] });
  });
})();`;

// ---------- Argumentos ----------

function parseArgs(argv) {
  const args = { only: null, width: null, height: null, platform: null, scale: 1, build: true, axe: true, list: false, headed: false, out: null, osmTiles: false, scenarios: null, port: 5199 };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    const value = () => {
      const next = argv[++i];
      if (next === undefined) throw new Error(`Falta el valor de ${arg}`);
      return next;
    };
    if (arg === "--only") args.only = value().split(",").map((s) => s.trim()).filter(Boolean);
    else if (arg === "--width") args.width = Number(value());
    else if (arg === "--height") args.height = Number(value());
    else if (arg === "--platform") args.platform = value();
    else if (arg === "--scale") args.scale = Number(value());
    else if (arg === "--no-build") args.build = false;
    else if (arg === "--no-axe") args.axe = false;
    else if (arg === "--list") args.list = true;
    else if (arg === "--headed") args.headed = true;
    else if (arg === "--out") args.out = value();
    else if (arg === "--osm-tiles") args.osmTiles = true;
    else if (arg === "--scenarios") args.scenarios = value();
    else if (arg === "--port") args.port = Number(value());
    else if (arg === "--help" || arg === "-h") {
      console.log(readFileSync(fileURLToPath(import.meta.url), "utf8").split("\n").slice(1, 7).join("\n"));
      process.exit(0);
    } else throw new Error(`Argumento desconocido: ${arg}`);
  }
  if (args.width != null && !(args.width >= 400)) throw new Error("--width debe ser un número ≥ 400");
  if (args.platform != null && !PLATFORMS[args.platform]) throw new Error("--platform debe ser mac, windows o linux");
  return args;
}

const args = parseArgs(process.argv.slice(2));

const PORT = args.port;
const BASE_URL = `http://127.0.0.1:${PORT}/`;

// Los escenarios: los de scenarios.mjs o, con --scenarios, los de otro módulo
// con la misma forma (docs-scenarios.mjs: las capturas de la documentación).
const { scenarios, NOT_CAPTURED = [] } = await import(
  args.scenarios ? pathToFileURL(resolve(args.scenarios)).href : "./scenarios.mjs"
);

// La línea base, salvo --out: entonces las capturas, INDEX.md y axe.json van allí.
const OUT = args.out ? resolve(args.out) : join(REPO, "design", "diagnostico", "capturas");
const AXE_OUT = args.out ? join(OUT, "axe.json") : join(REPO, "design", "diagnostico", "axe.json");

/** Número de cada escenario (01, 02…), fijo según su orden en scenarios.mjs. */
const numbered = scenarios.map((scenario, index) => ({ ...scenario, nn: String(index + 1).padStart(2, "0") }));

if (args.list) {
  for (const s of numbered) console.log(`${s.nn}-${s.name}  ${s.title}`);
  process.exit(0);
}

/** Por nombre exacto («carpeta», «04-carpeta», «04») o, si no hay, por parte del nombre. */
function pick(wanted) {
  const exact = numbered.filter((s) => s.name === wanted || s.nn === wanted || `${s.nn}-${s.name}` === wanted);
  return exact.length ? exact : numbered.filter((s) => s.name.includes(wanted));
}

const selected = args.only ? numbered.filter((s) => args.only.some((wanted) => pick(wanted).includes(s))) : numbered;
if (!selected.length) {
  console.error(`Ningún escenario coincide con --only ${args.only.join(",")}. Usa --list.`);
  process.exit(1);
}

// ---------- Compilar y servir ----------

function run(command, commandArgs, options = {}) {
  const result = spawnSync(command, commandArgs, { cwd: REPO, stdio: "inherit", ...options });
  if (result.status !== 0) throw new Error(`${command} ${commandArgs.join(" ")} terminó con ${result.status}`);
}

async function serverUp() {
  try {
    const response = await fetch(BASE_URL, { signal: AbortSignal.timeout(1500) });
    return response.ok && (await response.text()).includes("<title>Cúmulo</title>");
  } catch {
    return false;
  }
}

async function startServer() {
  if (await serverUp()) {
    console.log(`Usando el vite preview que ya responde en ${BASE_URL}`);
    return null;
  }
  const child = spawn("npx", ["vite", "preview", "--port", String(PORT), "--strictPort", "--host", "127.0.0.1"], {
    cwd: REPO,
    stdio: ["ignore", "pipe", "pipe"],
  });
  let log = "";
  child.stdout.on("data", (d) => (log += d));
  child.stderr.on("data", (d) => (log += d));
  for (let i = 0; i < 60; i++) {
    if (await serverUp()) return child;
    if (child.exitCode != null) break;
    await new Promise((r) => setTimeout(r, 250));
  }
  child.kill();
  throw new Error(`vite preview no arrancó en ${PORT}:\n${log}`);
}

// ---------- Un escenario ----------

const fixture = buildFixture();
const MOCK = readFileSync(join(HERE, "mock-tauri.js"), "utf8");
const STABLE = readFileSync(join(HERE, "stable.js"), "utf8");
const TILE = placeholderTile();
const AXE_SOURCE = readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8");
const WAV = silentWav(230);
const TONE = toneWav(230);
/** The app's CSP (tauri.conf.json), for the scenarios that ask for it
 * (`csp: true`), with the harness's fake audio host allowed as media. */
const APP_CSP = (() => {
  const conf = JSON.parse(readFileSync(join(REPO, "src-tauri", "tauri.conf.json"), "utf8"));
  return String(conf.app?.security?.csp ?? "").replace("media-src", "media-src https://media.harness.invalid");
})();

/** Las variantes que se capturan de un escenario: 1280 claro y las que pida. */
function variantsOf(scenario) {
  const platform = args.platform ?? "mac";
  if (args.width) {
    return [{ width: args.width, height: args.height ?? HEIGHTS[args.width] ?? Math.round(args.width * 0.625), dark: false, base: true, platform }];
  }
  // Un escenario puede tener otro tamaño de ventana (`size`): sus variantes, también.
  const { width: W, height: H } = scenario.size ?? { width: 1280, height: 800 };
  // Una sola ventana fija (`variant: { dark, platform }`), sin las demás
  // variantes ni las partes de la principal: las capturas de la documentación.
  if (scenario.variant) {
    return [{ width: W, height: H, dark: !!scenario.variant.dark, base: false, platform: scenario.variant.platform ?? platform }];
  }
  const list = [{ width: W, height: H, dark: false, base: true, platform }];
  for (const width of scenario.widths ?? []) list.push({ width, height: HEIGHTS[width], dark: false, base: false, platform });
  if (scenario.dark) list.push({ width: W, height: H, dark: true, base: false, platform });
  // La otra ventana: Windows o Linux (barra de título del sistema, sin semáforos).
  if (!args.platform) {
    for (const other of scenario.platforms ?? []) list.push({ width: W, height: H, dark: false, base: false, platform: other });
  }
  return list;
}

/** El «enlace firmado» de una canción: el WAV de silencio (o el tono), con
 * rangos para poder saltar y CORS, como lo sirve la app a la vista Winamp. */
function serveAudio(route, wav = WAV) {
  const WAV = wav;
  const cors = { "accept-ranges": "bytes", "access-control-allow-origin": "*" };
  const range = /bytes=(\d+)-(\d*)/.exec(route.request().headers().range ?? "");
  if (!range) {
    return route.fulfill({ status: 200, contentType: "audio/wav", body: WAV, headers: cors });
  }
  const start = Number(range[1]);
  const end = range[2] ? Math.min(Number(range[2]), WAV.length - 1) : WAV.length - 1;
  return route.fulfill({
    status: 206,
    contentType: "audio/wav",
    body: WAV.subarray(start, end + 1),
    headers: { ...cors, "content-range": `bytes ${start}-${end}/${WAV.length}` },
  });
}

function fileName(scenario, variant, part) {
  return (
    `${scenario.nn}-${scenario.name}` +
    (part ? `-${part}` : "") +
    (variant.width !== 1280 ? `-${variant.width}` : "") +
    (variant.platform !== "mac" ? `-${variant.platform}` : "") +
    (variant.dark ? "-dark" : "") +
    ".png"
  );
}

async function runScenario(browser, scenario, variant, report) {
  const context = await browser.newContext({
    viewport: { width: variant.width, height: variant.height },
    deviceScaleFactor: args.scale,
    locale: "es-ES",
    timezoneId: "Europe/Madrid",
    colorScheme: variant.dark ? "dark" : "light",
    reducedMotion: "no-preference",
    ...(PLATFORMS[variant.platform] ? { userAgent: PLATFORMS[variant.platform] } : {}),
  });
  // Solo la página servida y, con --osm-tiles, las teselas del mapa: nada más
  // sale a la red. Sin --osm-tiles, cada tesela es la de relleno de media.mjs,
  // y la URL inventada del audio, el WAV de silencio.
  const blocked = new Set();
  await context.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.hostname === "media.harness.invalid") return serveAudio(route, scenario.config?.tone ? TONE : WAV);
    if (url.origin === new URL(BASE_URL).origin) {
      // The page with the app's CSP, as in the webview.
      if (scenario.csp && route.request().resourceType() === "document") {
        return route.fetch().then((response) =>
          route.fulfill({ response, headers: { ...response.headers(), "content-security-policy": APP_CSP } }),
        );
      }
      return route.continue();
    }
    // El PDF entero del visor: un blob: que hace la propia página, y el lector de PDF de
    // Chrome (una extensión suya, local): nada de eso sale a la red.
    if (["blob:", "chrome-extension:", "chrome:", "chrome-untrusted:"].includes(url.protocol)) return route.continue();
    if (url.hostname === "tile.openstreetmap.org") {
      return args.osmTiles ? route.continue() : route.fulfill({ status: 200, contentType: "image/png", body: TILE });
    }
    blocked.add(url.origin === "null" ? url.protocol : url.origin);
    return route.abort();
  });
  const page = await context.newPage();
  const problems = [];
  page.on("pageerror", (error) => problems.push(`pageerror: ${error.message}`));
  page.on("console", (message) => {
    if (message.type() === "error") problems.push(`console: ${message.text()}`);
  });

  const config = { ...(scenario.config ?? {}) };
  await page.addInitScript({
    content: `window.__HARNESS_FIXTURE__ = ${JSON.stringify(fixture)};\nwindow.__HARNESS_CONFIG__ = ${JSON.stringify(config)};`,
  });
  await page.addInitScript({ content: STABLE });
  await page.addInitScript({ content: MOCK });
  await page.addInitScript({ content: TRAFFIC_LIGHTS });

  const shots = [];
  const h = makeHelpers(page, scenario, variant, shots, report);
  try {
    await page.goto(BASE_URL, { waitUntil: "domcontentloaded" });
    await scenario.run(h);
    const unknown = await page.evaluate(() => window.__harness?.unknown ?? []);
    if (unknown.length) problems.push(`comandos sin simular: ${[...new Set(unknown)].join(", ")}`);
    // Un diálogo nativo sin botones propios los tendría en inglés («OK», «Cancel»): src/dialogs.ts.
    const english = await page.evaluate(() =>
      (window.__harness?.dialogs ?? []).filter((d) => "message" in d && (!d.buttons || typeof d.buttons !== "object")).map((d) => d.title),
    );
    if (english.length) problems.push(`diálogos nativos con los botones del sistema, en inglés: ${english.join(", ")}`);
  } catch (error) {
    problems.push(`fallo: ${error.message.split("\n")[0]}`);
    try {
      const name = fileName(scenario, variant, "ERROR");
      await page.screenshot({ path: join(OUT, name) });
      shots.push({ file: name, error: true });
    } catch {
      // sin captura del fallo
    }
  } finally {
    await context.close();
  }
  if (blocked.size) problems.push(`peticiones bloqueadas: ${[...blocked].join(", ")}`);
  return { shots, problems };
}

function makeHelpers(page, scenario, variant, shots, report) {
  const notes = [];
  const h = {
    page,
    fixture,
    variant,
    /** Solo en la variante principal (1280, claro). */
    base: variant.base,
    wait: (ms) => page.waitForTimeout(ms),

    /** Espera a que no quede ningún comando pendiente y las imágenes estén cargadas. */
    async settle(extra = 250) {
      for (let round = 0; round < 3; round++) {
        await page.waitForFunction(() => window.__harness && window.__harness.pending === 0, null, { timeout: 15000 });
        // Las miniaturas se piden 80 ms después de que la fila se ve.
        await page.waitForTimeout(150);
      }
      await page
        .waitForFunction(() => [...document.images].every((img) => img.complete), null, { timeout: 10000 })
        .catch(() => {});
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(extra);
    },

    /** Arranque terminado: sesión comprobada y la vista cargada. La app
     * abre en Inicio (1.2); los escenarios empiezan en la raíz, como antes,
     * salvo con `{ home: true }` o si al arrancar ya hay un diálogo abierto
     * (lo tapa todo: se queda en Inicio). */
    async ready({ home = false } = {}) {
      await page.waitForFunction(() => window.__harness && (document.body.dataset.session ?? "checking") !== "checking", null, {
        timeout: 15000,
      });
      const onHome = await page.evaluate(
        () => !(document.querySelector("#home")?.classList.contains("hidden") ?? true) && !document.querySelector(".modal:not(.hidden)"),
      );
      if (onHome && !home) {
        await h.showSidebar();
        await page.locator('.sidebar .place[data-key="root"]').first().click();
      }
      await h.listed();
    },

    /** La vista actual ha terminado de cargar. */
    async listed() {
      await page.waitForFunction(
        () => {
          const hidden = (s) => document.querySelector(s)?.classList.contains("hidden") ?? true;
          return hidden("#loading-state") && hidden("#refresh-line");
        },
        null,
        { timeout: 15000 },
      );
      await h.settle();
    },

    /** Pulsa un lugar de la barra lateral por su nombre exacto; `section`:
     * files (O2 Cloud y las fijadas), photos, library o more (Enlaces y Papelera). */
    async sidebar(label, section = null) {
      await h.showSidebar();
      const scope = section ? `#nav-${section}` : ".sidebar";
      await page.locator(`${scope} .place`).filter({ has: page.locator(".place-label", { hasText: new RegExp(`^${escape(label)}$`) }) }).first().click();
      await h.listed();
    },

    /** En una ventana estrecha la barra lateral es un cajón: lo abre. */
    async showSidebar() {
      const toggle = page.locator("#sidebar-toggle");
      if ((await toggle.isVisible()) && (await toggle.getAttribute("aria-expanded")) !== "true") {
        await toggle.click();
        await page.waitForTimeout(100);
      }
    },

    /** La fila de la lista con ese nombre. */
    row(name) {
      return page.locator("#file-list tr").filter({ has: page.locator(".name-text", { hasText: new RegExp(`^${escape(name)}$`) }) }).first();
    },

    async open(name) {
      await h.row(name).dblclick();
      await h.listed();
    },

    emit: (event, payload) => page.evaluate(([e, p]) => window.__harness.emit(e, p), [event, payload]),

    /** Una nota para INDEX.md en las capturas que siguen de este escenario. */
    note(text) {
      notes.push(text);
    },

    /** Guarda la captura `NN-nombre[-parte][-ancho][-dark].png`. */
    async shot(part = null, { what = null, keepMouse = false } = {}) {
      const name = fileName(scenario, variant, part);
      // El ratón, fuera de filas y botones: sin estados :hover por accidente
      // (en la franja de arriba de la barra lateral, o en el borde del todo).
      if (!keepMouse) await page.mouse.move(variant.width >= 760 ? 120 : 2, 30);
      await page.waitForTimeout(120);
      // Animaciones y transiciones, paradas: las finitas, en su final; las
      // infinitas (indicadores de carga, barras indeterminadas), en su inicio.
      await page.screenshot({ path: join(OUT, name), animations: "disabled" });
      shots.push({ file: name, part, what });
      report.notes[name] = notes.join(" ");
      process.stdout.write(`  ${name}\n`);
    },

    /** axe-core sobre la página o un diálogo (solo en la variante principal). */
    async axe(scope = null, key = null) {
      if (!variant.base || !args.axe) return;
      await page.evaluate(AXE_SOURCE);
      const result = await page.evaluate(
        async ([selector, tags]) => {
          const context = selector ? { include: [selector] } : document;
          const out = await window.axe.run(context, { runOnly: { type: "tag", values: tags }, resultTypes: ["violations", "incomplete"] });
          // Para el contraste, los colores y la proporción de cada elemento.
          const contrast = (node) => {
            const data = [...node.any, ...node.all, ...node.none].find((check) => check.id === "color-contrast")?.data;
            if (!data || typeof data !== "object") return {};
            const { fgColor, bgColor, contrastRatio, expectedContrastRatio, fontSize, fontWeight, messageKey } = data;
            return { contrast: { fgColor, bgColor, contrastRatio, expectedContrastRatio, fontSize, fontWeight, ...(messageKey ? { messageKey } : {}) } };
          };
          const shape = (list, limit) =>
            list.map((rule) => ({
              id: rule.id,
              impact: rule.impact,
              help: rule.help,
              helpUrl: rule.helpUrl,
              count: rule.nodes.length,
              targets: rule.nodes.map((node) => node.target.join(" ")).slice(0, limit),
              nodes: rule.nodes.slice(0, limit).map((node) => ({
                target: node.target.join(" "),
                html: node.html.replace(/\s+/g, " ").slice(0, 160),
                failure: (node.failureSummary ?? "").replace(/\s+/g, " ").trim().slice(0, 320),
                ...contrast(node),
              })),
            }));
          return { violations: shape(out.violations, 25), incomplete: shape(out.incomplete, 10) };
        },
        [scope, AXE_TAGS],
      );
      const screen = key ? `${scenario.nn}-${scenario.name}-${key}` : `${scenario.nn}-${scenario.name}`;
      report.axe[screen] = { title: scenario.title + (key ? ` (${key})` : ""), scope: scope ?? "document", ...result };
    },
  };
  return h;
}

const escape = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

// ---------- INDEX.md y axe.json ----------

const NOTES_FILE = join(OUT, "notas.json");

/** Las notas de cada captura (de esta ejecución y de las anteriores). */
function saveNotes(report) {
  let notes = {};
  if (existsSync(NOTES_FILE)) {
    try {
      notes = JSON.parse(readFileSync(NOTES_FILE, "utf8"));
    } catch {
      notes = {};
    }
  }
  for (const [file, note] of Object.entries(report.notes)) {
    if (note) notes[file] = note;
    else delete notes[file];
  }
  writeFileSync(NOTES_FILE, `${JSON.stringify(notes, null, 2)}\n`);
  return notes;
}

/** «900×700, modo oscuro» de `NN-nombre-parte-900-dark.png`; parte aparte. */
function describeFile(scenario, file) {
  let rest = file.slice(`${scenario.nn}-${scenario.name}`.length, -".png".length);
  const dark = rest.endsWith("-dark");
  if (dark) rest = rest.slice(0, -"-dark".length);
  const platform = rest.match(/-(windows|linux)$/)?.[1] ?? null;
  if (platform) rest = rest.slice(0, -platform.length - 1);
  const width = rest.match(/-(\d{3,4})$/)?.[1] ?? null;
  if (width) rest = rest.slice(0, -width.length - 1);
  const part = rest.replace(/^-/, "") || null;
  const variant = [];
  if (width) variant.push(`${width}×${HEIGHTS[width] ?? Math.round(width * 0.625)}`);
  if (platform) variant.push(platform === "windows" ? "Windows (barra de título del sistema)" : "Linux (barra de título del sistema)");
  if (dark) variant.push("modo oscuro");
  return { part, width, platform, dark, variant: variant.join(", ") };
}

function writeIndex(runInfo, notes) {
  const files = readdirSync(OUT).filter((f) => f.endsWith(".png") && !f.includes("-ERROR")).sort();
  const lines = [
    "# Capturas de diagnóstico de la interfaz",
    "",
    "Línea base de cada pantalla y estado de la app (con la que `compare.mjs` compara cada",
    "cambio), hecha con el arnés `scripts/ui-harness/` (Chrome headless + IPC de Tauri simulado",
    "+ datos sintéticos). Para regenerarlas: `node scripts/ui-harness/capture.mjs` (ver",
    "`scripts/ui-harness/README.md`).",
    "",
    `Última ejecución: ${runInfo.date} · Chrome ${runInfo.chrome} · escala ${args.scale}× · app ${fixture.appVersion}.`,
    `Reloj de la página fijo en el 7 dic 2026, 15:20 (Madrid); animaciones paradas al capturar; teselas del mapa ${args.osmTiles ? "de OpenStreetMap (--osm-tiles: no comparables)" : "de relleno del arnés"}.`,
    "Todo lo que se ve es inventado: nombres de carpetas y archivos, «Persona N», el teléfono",
    "+34600000000 y las miniaturas (degradados SVG/PNG generados por el arnés).",
    "",
    "Salvo que se diga otra cosa, cada captura es a 1280×800 en modo claro y con la ventana de",
    "macOS (la barra de herramientas es la de título; los semáforos, simulados como en el",
    "prototipo). Los nombres siguen `NN-nombre[-parte][-ancho][-windows|-linux][-dark].png`;",
    "las de Windows y Linux no dibujan la barra de título del sistema. Advertencia común a todas:",
    "las fuentes son las del Chrome del Mac (San Francisco, como WKWebView), pero el render no es",
    "idéntico al de la app.",
    "",
    "| Archivo | Qué muestra | Cómo se llega | Advertencias |",
    "| --- | --- | --- | --- |",
  ];
  const cell = (text) => (text ?? "").replace(/\|/g, "\\|").replace(/\n/g, " ");
  let count = 0;
  for (const scenario of numbered) {
    const partOrder = ["", ...Object.keys(scenario.parts ?? {})];
    const rank = (file) => {
      const { part, width, platform, dark } = describeFile(scenario, file);
      const p = partOrder.indexOf(part ?? "");
      return [p < 0 ? partOrder.length : p, dark ? 9 : platform ? 8 : width ? { 550: 1, 900: 2, 1440: 3 }[width] ?? 4 : 0];
    };
    const mine = files
      .filter((f) => f.startsWith(`${scenario.nn}-${scenario.name}`))
      .sort((a, b) => {
        const [pa, va] = rank(a);
        const [pb, vb] = rank(b);
        return pa - pb || va - vb || a.localeCompare(b);
      });
    for (const file of mine) {
      const { part, variant } = describeFile(scenario, file);
      const partText = scenario.parts?.[part ?? ""] ? ` — ${scenario.parts[part ?? ""]}` : part ? ` — ${part}` : "";
      const what = `${scenario.title}${partText}${variant ? ` (${variant})` : ""}`;
      const caveat = [scenario.caveat, notes[file]].filter(Boolean).join(" ");
      lines.push(`| [${file}](${file}) | ${cell(what)} | ${cell(scenario.how)} | ${cell(caveat)} |`);
      count++;
    }
  }
  lines.splice(lines.indexOf("| Archivo | Qué muestra | Cómo se llega | Advertencias |"), 0, `${count} capturas.`, "");
  lines.push("", "## No capturado", "");
  for (const item of NOT_CAPTURED) lines.push(`- **${item.what}**: ${item.why}`);
  if (runInfo.failures.length) {
    lines.push("", "## Fallos en la última ejecución", "");
    for (const failure of runInfo.failures) lines.push(`- ${failure}`);
  }
  lines.push("");
  writeFileSync(join(OUT, "INDEX.md"), lines.join("\n"));
}

function writeAxe(report, runInfo) {
  let previous = {};
  if (args.only && existsSync(AXE_OUT)) {
    try {
      previous = JSON.parse(readFileSync(AXE_OUT, "utf8")).screens ?? {};
    } catch {
      previous = {};
    }
  }
  const screens = { ...previous, ...report.axe };
  const byRule = {};
  for (const [screen, result] of Object.entries(screens)) {
    for (const v of result.violations) {
      byRule[v.id] ??= { impact: v.impact, help: v.help, screens: 0, nodes: 0 };
      byRule[v.id].screens++;
      byRule[v.id].nodes += v.count;
    }
  }
  const out = {
    generated: runInfo.date,
    tool: `axe-core ${JSON.parse(readFileSync(createRequire(import.meta.url).resolve("axe-core/package.json"), "utf8")).version}`,
    tags: AXE_TAGS,
    note:
      "Pantallas principales: axe sobre todo el documento. Diálogos y menús: solo dentro del elemento indicado en «scope». " +
      "Capturado en Chrome headless con datos sintéticos (1280×800, modo claro). «incomplete» son comprobaciones que axe no pudo decidir (p. ej. contraste sobre imágenes).",
    summary: Object.fromEntries(
      Object.entries(byRule).sort(([, a], [, b]) => b.nodes - a.nodes),
    ),
    screens: Object.fromEntries(Object.entries(screens).sort(([a], [b]) => a.localeCompare(b))),
  };
  writeFileSync(AXE_OUT, `${JSON.stringify(out, null, 2)}\n`);
}

// ---------- Principal ----------

async function main() {
  mkdirSync(OUT, { recursive: true });
  // Una ejecución completa empieza de cero: sin capturas de escenarios que ya no existen.
  if (!args.only && !args.width) {
    for (const file of readdirSync(OUT)) {
      if (file.endsWith(".png") || file === "notas.json") rmSync(join(OUT, file));
    }
  }
  if (args.build) {
    console.log("Compilando el front (npm run build)…");
    run("npm", ["run", "build"]);
  } else if (!existsSync(join(REPO, "dist", "index.html"))) {
    throw new Error("No hay dist/: quita --no-build");
  }
  const server = await startServer();
  const browser = await chromium.launch({
    channel: "chrome",
    headless: !args.headed,
    args: ["--autoplay-policy=no-user-gesture-required"],
  });
  const chrome = browser.version();
  const report = { axe: {}, notes: {} };
  const failures = [];
  const started = Date.now();
  try {
    for (const scenario of selected) {
      for (const variant of variantsOf(scenario)) {
        console.log(`${scenario.nn}-${scenario.name} · ${variant.width}×${variant.height}${variant.platform !== "mac" ? ` · ${variant.platform}` : ""}${variant.dark ? " · oscuro" : ""}`);
        const { shots, problems } = await runScenario(browser, scenario, variant, report);
        const expected = (scenario.allow ?? []).map((re) => new RegExp(re));
        const real = problems.filter((p) => !expected.some((re) => re.test(p)));
        for (const problem of real) console.warn(`  ⚠ ${problem}`);
        if (real.some((p) => p.startsWith("fallo") || p.startsWith("comandos sin simular")) || !shots.length) {
          failures.push(`${scenario.nn}-${scenario.name} (${variant.width}${variant.platform !== "mac" ? `, ${variant.platform}` : ""}${variant.dark ? ", oscuro" : ""}): ${real.join("; ")}`);
        }
      }
    }
  } finally {
    await browser.close();
    server?.kill();
  }
  const runInfo = {
    date: new Date().toISOString().slice(0, 16).replace("T", " "),
    chrome,
    failures,
  };
  writeIndex(runInfo, saveNotes(report));
  if (args.axe && !args.width) writeAxe(report, runInfo);
  console.log(`\nHecho en ${Math.round((Date.now() - started) / 1000)} s → ${relative(REPO, OUT)}/`);
  if (failures.length) {
    console.error(`\n${failures.length} con problemas:\n- ${failures.join("\n- ")}`);
    process.exitCode = 1;
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
