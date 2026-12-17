#!/usr/bin/env node
// Comprobaciones de accesibilidad del front de Cúmulo con el IPC de Tauri simulado.
//
//   node scripts/ui-harness/a11y.mjs [--only nombre[,nombre…]] [--no-build] [--list]
//        [--headed] [--port 5198] [--strict] [--out carpeta] [--baseline a11y.json]
//
// Cada comprobación recorre la interfaz con el teclado o la mide (foco, nombres y
// estados, menús y diálogos, tamaños de objetivo, zoom, movimiento reducido, axe en
// oscuro) y anota afirmaciones «ok/fallo» con sus datos: lo que el rediseño tiene que
// cumplir. Escribe design/diagnostico/a11y.json, design/diagnostico/axe-oscuro.json
// y capturas en design/diagnostico/accesibilidad/ (o en --out). Con --baseline, sale
// con código 1 si algo que pasaba en esa base falla ahora (la puerta de cada cambio).
// Nunca abre la app real ni el CLI.

import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { inflateSync } from "node:zlib";
import { chromium } from "playwright-core";

import { buildFixture } from "./fixture.mjs";
import { placeholderTile, silentWav } from "./media.mjs";
import { scenarios } from "./scenarios.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, "..", "..");
const AXE_TAGS = ["wcag2a", "wcag2aa", "wcag21aa"];

// ---------- Argumentos ----------

const args = { only: null, build: true, list: false, headed: false, port: 5198, strict: false, out: null, baseline: null };
for (let i = 2; i < process.argv.length; i++) {
  const arg = process.argv[i];
  if (arg === "--only") args.only = process.argv[++i].split(",").map((s) => s.trim());
  else if (arg === "--no-build") args.build = false;
  else if (arg === "--list") args.list = true;
  else if (arg === "--headed") args.headed = true;
  else if (arg === "--port") args.port = Number(process.argv[++i]);
  else if (arg === "--strict") args.strict = true;
  else if (arg === "--out") args.out = resolve(process.argv[++i]);
  else if (arg === "--baseline") args.baseline = resolve(process.argv[++i]);
  else throw new Error(`Argumento desconocido: ${arg}`);
}
if (args.baseline && !existsSync(args.baseline)) throw new Error(`No existe ${args.baseline}`);
// La línea base, salvo --out: entonces a11y.json, axe-oscuro.json y las capturas van allí.
const DIAG = args.out ?? join(REPO, "design", "diagnostico");
const SHOTS = join(DIAG, "accesibilidad");
const OUT = join(DIAG, "a11y.json");
const AXE_DARK_OUT = join(DIAG, "axe-oscuro.json");
const BASE_URL = `http://127.0.0.1:${args.port}/`;

// ---------- Datos y código inyectado ----------

const fixture = buildFixture();
const MOCK = readFileSync(join(HERE, "mock-tauri.js"), "utf8");
const STABLE = readFileSync(join(HERE, "stable.js"), "utf8");
const TILE = placeholderTile();
const PAGE_UTILS = readFileSync(join(HERE, "a11y-page.js"), "utf8");
const AXE_SOURCE = readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8");
const WAV = silentWav(230);
const scenarioConfig = (name) => structuredClone(scenarios.find((s) => s.name === name)?.config ?? {});

// ---------- PNG → píxeles (para medir el indicador de foco) ----------

function decodePng(buffer) {
  let pos = 8;
  let width = 0;
  let height = 0;
  let colorType = 0;
  const idat = [];
  while (pos < buffer.length) {
    const length = buffer.readUInt32BE(pos);
    const type = buffer.toString("ascii", pos + 4, pos + 8);
    const data = buffer.subarray(pos + 8, pos + 8 + length);
    if (type === "IHDR") {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      colorType = data[9];
    } else if (type === "IDAT") idat.push(data);
    else if (type === "IEND") break;
    pos += 12 + length;
  }
  const bpp = { 6: 4, 2: 3, 0: 1, 4: 2 }[colorType];
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * bpp;
  const out = Buffer.alloc(width * height * 4);
  let prev = Buffer.alloc(stride);
  let p = 0;
  for (let y = 0; y < height; y++) {
    const filter = raw[p++];
    const line = Buffer.from(raw.subarray(p, p + stride));
    p += stride;
    for (let x = 0; x < stride; x++) {
      const a = x >= bpp ? line[x - bpp] : 0;
      const b = prev[x];
      const c = x >= bpp ? prev[x - bpp] : 0;
      if (filter === 1) line[x] = (line[x] + a) & 255;
      else if (filter === 2) line[x] = (line[x] + b) & 255;
      else if (filter === 3) line[x] = (line[x] + ((a + b) >> 1)) & 255;
      else if (filter === 4) {
        const pp = a + b - c;
        const pa = Math.abs(pp - a);
        const pb = Math.abs(pp - b);
        const pc = Math.abs(pp - c);
        line[x] = (line[x] + (pa <= pb && pa <= pc ? a : pb <= pc ? b : c)) & 255;
      }
    }
    for (let x = 0; x < width; x++) {
      const o = (y * width + x) * 4;
      if (bpp >= 3) {
        out[o] = line[x * bpp];
        out[o + 1] = line[x * bpp + 1];
        out[o + 2] = line[x * bpp + 2];
      } else {
        out[o] = out[o + 1] = out[o + 2] = line[x * bpp];
      }
      out[o + 3] = 255;
    }
    prev = line;
  }
  return { width, height, data: out };
}

function luminance(r, g, b) {
  const lin = (c) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

// ---------- Servidor ----------

async function serverUp() {
  try {
    const response = await fetch(BASE_URL, { signal: AbortSignal.timeout(1500) });
    return response.ok && (await response.text()).includes("<title>Cúmulo</title>");
  } catch {
    return false;
  }
}

async function startServer() {
  if (await serverUp()) return null;
  const child = spawn("npx", ["vite", "preview", "--port", String(args.port), "--strictPort", "--host", "127.0.0.1"], {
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
  throw new Error(`vite preview no arrancó en ${args.port}:\n${log}`);
}

function serveAudio(route) {
  const range = /bytes=(\d+)-(\d*)/.exec(route.request().headers().range ?? "");
  if (!range) return route.fulfill({ status: 200, contentType: "audio/wav", body: WAV, headers: { "accept-ranges": "bytes" } });
  const start = Number(range[1]);
  const end = range[2] ? Math.min(Number(range[2]), WAV.length - 1) : WAV.length - 1;
  return route.fulfill({
    status: 206,
    contentType: "audio/wav",
    body: WAV.subarray(start, end + 1),
    headers: { "accept-ranges": "bytes", "content-range": `bytes ${start}-${end}/${WAV.length}` },
  });
}

// ---------- Contexto de una comprobación ----------

const escapeRe = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

async function openPage(browser, check) {
  const viewport = check.viewport ?? { width: 1280, height: 800 };
  const context = await browser.newContext({
    viewport,
    deviceScaleFactor: 1,
    locale: "es-ES",
    timezoneId: "Europe/Madrid",
    colorScheme: check.dark ? "dark" : "light",
    reducedMotion: check.reducedMotion ?? "no-preference",
    forcedColors: check.forcedColors ?? "none",
  });
  await context.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.hostname === "media.harness.invalid") return serveAudio(route);
    if (url.origin === new URL(BASE_URL).origin) return route.continue();
    // Las teselas, las de relleno (como en capture.mjs): sin red.
    if (url.hostname === "tile.openstreetmap.org") return route.fulfill({ status: 200, contentType: "image/png", body: TILE });
    return route.abort();
  });
  const page = await context.newPage();
  await page.addInitScript({
    content: `window.__HARNESS_FIXTURE__ = ${JSON.stringify(fixture)};\nwindow.__HARNESS_CONFIG__ = ${JSON.stringify(check.config ?? {})};`,
  });
  await page.addInitScript({ content: STABLE });
  await page.addInitScript({ content: MOCK });
  await page.addInitScript({ content: PAGE_UTILS });
  const cdp = await context.newCDPSession(page);
  await cdp.send("Accessibility.enable");
  await page.goto(BASE_URL, { waitUntil: "domcontentloaded" });
  return { context, page, cdp, viewport };
}

function makeHelpers(page, cdp, check, result) {
  const t = {
    page,
    cdp,
    wait: (ms) => page.waitForTimeout(ms),

    async settle(extra = 200) {
      for (let round = 0; round < 3; round++) {
        await page.waitForFunction(() => window.__harness && window.__harness.pending === 0, null, { timeout: 15000 });
        await page.waitForTimeout(120);
      }
      await page.waitForTimeout(extra);
    },
    /** Arranque terminado. La app abre en Inicio (1.2); las comprobaciones
     * empiezan en la raíz, como antes (salvo con un diálogo ya abierto). */
    async ready() {
      await page.waitForFunction(() => window.__harness && (document.body.dataset.session ?? "checking") !== "checking", null, {
        timeout: 15000,
      });
      const onHome = await page.evaluate(
        () => !(document.querySelector("#home")?.classList.contains("hidden") ?? true) && !document.querySelector(".modal:not(.hidden)"),
      );
      if (onHome) {
        const toggle = page.locator("#sidebar-toggle");
        if ((await toggle.isVisible()) && (await toggle.getAttribute("aria-expanded")) !== "true") {
          await toggle.click();
          await page.waitForTimeout(100);
        }
        await page.locator('.sidebar .place[data-key="root"]').first().click();
      }
      await t.listed();
    },
    async listed() {
      await page.waitForFunction(
        () => {
          const hidden = (s) => document.querySelector(s)?.classList.contains("hidden") ?? true;
          return hidden("#loading-state") && hidden("#refresh-line");
        },
        null,
        { timeout: 15000 },
      );
      await t.settle();
    },
    /** Un lugar de la barra lateral, con el ratón (preparación). */
    async sidebar(label) {
      const section =
        {
          Cámara: "#nav-photos",
          Momentos: "#nav-photos",
          Lugares: "#nav-photos",
          Personas: "#nav-photos",
          Música: "#nav-library",
          Documentos: "#nav-library",
          Papelera: "#nav-more",
          "Enlaces compartidos": "#nav-more",
        }[label] ?? "#nav-files";
      await t.showSidebar();
      await page.locator(`${section} .place`).filter({ has: page.locator(".place-label", { hasText: new RegExp(`^${escapeRe(label)}$`) }) }).first().click();
      await t.listed();
    },
    /** En una ventana estrecha (o con zoom) la barra lateral es un cajón: lo abre. */
    async showSidebar() {
      const toggle = page.locator("#sidebar-toggle");
      // Tras cambiar el tamaño, el botón aparece con la clase del cajón, que
      // llega en el fotograma siguiente (el evento de matchMedia): se espera.
      await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
      if ((await toggle.isVisible()) && (await toggle.getAttribute("aria-expanded")) !== "true") {
        await toggle.click();
        await page.waitForTimeout(100);
      }
    },
    /** Ajustes con el ratón: su botón está al pie de la barra lateral (en el cajón, si lo es). */
    async openSettings() {
      await t.showSidebar();
      await page.click("#settings-btn");
    },
    /** «Nueva carpeta…» desde el menú de «Subir», con el ratón. */
    async newFolder() {
      await page.click("#upload-btn");
      await page.locator("#menu .menu-item", { hasText: "Nueva carpeta…" }).click();
    },
    row(name) {
      return page.locator("#file-list tr").filter({ has: page.locator(".name-text", { hasText: new RegExp(`^${escapeRe(name)}$`) }) }).first();
    },
    /** Clic derecho en una fila (antes, a la vista: desplazar la lista cierra el menú). */
    async contextMenu(name) {
      await t.row(name).scrollIntoViewIfNeeded();
      await page.waitForTimeout(250);
      await t.row(name).click({ button: "right" });
      await page.waitForSelector("#menu:not(.hidden)");
      await page.waitForTimeout(120);
    },
    async closeToasts() {
      for (const close of await page.locator(".toast .toast-close").all()) await close.click().catch(() => {});
      await page.evaluate(() => document.querySelectorAll(".toast").forEach((el) => el.remove()));
    },
    /** La ruta actual, tal como la ve el usuario. */
    crumb: () => page.evaluate(() => document.querySelector("#breadcrumbs .crumb.current")?.textContent ?? ""),

    /** Rol, nombre y estados (árbol de accesibilidad de Chrome) del elemento que da `expression`. */
    async axOf(expression) {
      const { result: handle } = await cdp.send("Runtime.evaluate", { expression });
      if (!handle.objectId) return null;
      const { node } = await cdp.send("DOM.describeNode", { objectId: handle.objectId });
      const { nodes } = await cdp.send("Accessibility.getPartialAXTree", { backendNodeId: node.backendNodeId, fetchRelatives: false });
      const ax = nodes.find((n) => n.backendDOMNodeId === node.backendNodeId) ?? nodes[0];
      if (!ax) return null;
      const props = Object.fromEntries((ax.properties ?? []).map((p) => [p.name, p.value?.value]));
      return {
        role: ax.role?.value ?? null,
        name: ax.name?.value ?? "",
        nameFrom: ax.name?.sources?.find((s) => s.value)?.type ?? null,
        ignored: !!ax.ignored,
        props,
      };
    },
    focusedAX: () => t.axOf("document.activeElement"),
    focused: () => page.evaluate(() => window.__a11y.describe(document.activeElement)),
    async press(key, wait = 150) {
      await page.keyboard.press(key);
      await page.waitForTimeout(wait);
    },
    /** Un Tab (o Mayús+Tab) y lo que queda enfocado. */
    async tab(shift = false) {
      await t.press(shift ? "Shift+Tab" : "Tab", 160);
      const info = await t.focused();
      const ax = await t.focusedAX();
      return { ...info, role: ax?.role, name: ax?.name };
    },

    /**
     * El indicador de foco, medido en píxeles: el elemento con foco frente al
     * mismo sin foco. Cuenta los píxeles que cambian y los que cambian con
     * contraste ≥ 3:1, y los compara con el perímetro del elemento.
     */
    async focusIndicator() {
      const rect = await page.evaluate(() => {
        const el = document.activeElement;
        if (!el || el === document.body) return null;
        el.scrollIntoView({ block: "nearest", inline: "nearest" });
        const r = el.getBoundingClientRect();
        return { x: r.left, y: r.top, w: r.width, h: r.height };
      });
      if (!rect || rect.w <= 0 || rect.h <= 0) return null;
      const vp = page.viewportSize();
      const pad = 6;
      const clip = {
        x: Math.max(0, Math.floor(rect.x - pad)),
        y: Math.max(0, Math.floor(rect.y - pad)),
      };
      clip.width = Math.min(vp.width, Math.ceil(rect.x + rect.w + pad)) - clip.x;
      clip.height = Math.min(vp.height, Math.ceil(rect.y + rect.h + pad)) - clip.y;
      if (clip.width <= 0 || clip.height <= 0) return { offscreen: true };
      await page.waitForTimeout(220);
      const focusedPng = decodePng(await page.screenshot({ clip, animations: "disabled" }));
      await page.evaluate(() => {
        window.__a11yLast = document.activeElement;
        document.activeElement.blur();
      });
      await page.waitForTimeout(220);
      const plainPng = decodePng(await page.screenshot({ clip, animations: "disabled" }));
      await page.evaluate(() => window.__a11yLast?.focus({ preventScroll: true }));
      await page.waitForTimeout(60);
      let changed = 0;
      let strong = 0;
      let best = 1;
      for (let i = 0; i < focusedPng.data.length; i += 4) {
        const a = focusedPng.data;
        const b = plainPng.data;
        if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) < 12) continue;
        changed++;
        const la = luminance(a[i], a[i + 1], a[i + 2]);
        const lb = luminance(b[i], b[i + 1], b[i + 2]);
        const ratio = (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
        if (ratio >= 3) strong++;
        best = Math.max(best, ratio);
      }
      const perimeter = Math.round(2 * (rect.w + rect.h));
      return {
        changed,
        strong,
        perimeter,
        maxRatio: Math.round(best * 100) / 100,
        visible: changed >= Math.min(perimeter, 40),
        contrast3: strong >= perimeter,
      };
    },

    async axe(scope = null) {
      await page.evaluate(AXE_SOURCE);
      return page.evaluate(
        async ([selector, tags]) => {
          const context = selector ? { include: [selector] } : document;
          const out = await window.axe.run(context, { runOnly: { type: "tag", values: tags }, resultTypes: ["violations"] });
          return out.violations.map((rule) => ({
            id: rule.id,
            impact: rule.impact,
            help: rule.help,
            count: rule.nodes.length,
            nodes: rule.nodes.slice(0, 12).map((node) => {
              const data = [...node.any, ...node.all, ...node.none].find((c) => c.id === "color-contrast")?.data;
              return {
                target: node.target.join(" "),
                html: node.html.replace(/\s+/g, " ").slice(0, 140),
                ...(data && typeof data === "object"
                  ? { contrast: { fg: data.fgColor, bg: data.bgColor, ratio: data.contrastRatio, expected: data.expectedContrastRatio, size: data.fontSize, weight: data.fontWeight } }
                  : { failure: (node.failureSummary ?? "").replace(/\s+/g, " ").slice(0, 200) }),
              };
            }),
          }));
        },
        [scope, AXE_TAGS],
      );
    },

    async shot(name) {
      mkdirSync(SHOTS, { recursive: true });
      await page.mouse.move(5, 5);
      await page.waitForTimeout(120);
      await page.screenshot({ path: join(SHOTS, `${name}.png`) });
      result.shots.push(`${name}.png`);
    },

    /** Una afirmación: lo que debería cumplirse. */
    expect(id, ok, text, data = undefined) {
      result.items.push({ id, ok: !!ok, text, ...(data === undefined ? {} : { data }) });
      process.stdout.write(`  ${ok ? "ok   " : "FALLO"} ${id}: ${text}\n`);
    },
    /** Un dato medido, sin juicio. */
    info(id, text, data = undefined) {
      result.items.push({ id, ok: null, text, ...(data === undefined ? {} : { data }) });
      process.stdout.write(`  ·     ${id}: ${text}\n`);
    },
  };
  return t;
}

// ---------- Comprobaciones ----------

/** Tab desde el principio hasta volver al primero (o `max`), midiendo el foco. */
async function walkTabs(t, { max = 140, measure = true, maxMeasured = 3 } = {}) {
  const stops = [];
  const kinds = new Map();
  for (let i = 0; i < max; i++) {
    const stop = await t.tab();
    if (stops.length && stop.selector === stops[0].selector && stop.rect.y === stops[0].rect.y && stop.name === stops[0].name) break;
    const kind = `${stop.tag}|${stop.selector.replace(/#[\w-]+ /, "")}`;
    const seen = kinds.get(kind) ?? 0;
    kinds.set(kind, seen + 1);
    if (measure && stop.selector !== "body" && seen < maxMeasured) stop.indicator = await t.focusIndicator();
    stops.push(stop);
  }
  return stops;
}

const brief = (s) => `${s.role ?? s.tag} «${s.name ?? s.text}» (${s.selector})`;

const checks = [
  {
    name: "tab-raiz",
    title: "Orden de tabulación e indicador de foco en la raíz",
    wcag: ["2.1.1", "2.4.3", "2.4.7", "1.4.11", "2.4.1"],
    reducedMotion: "reduce",
    async run(t) {
      await t.ready();
      await t.closeToasts();
      const stops = await walkTabs(t, { max: 150 });
      t.info("orden", `${stops.length} paradas de Tab hasta dar la vuelta`, stops.map((s) => brief(s)));
      const firstInList = stops.findIndex((s) => /#file-list|table-wrap/.test(s.selector));
      const firstRow = stops.findIndex((s) => s.selector.startsWith("#file-list"));
      t.expect(
        "paradas-hasta-la-lista",
        firstInList >= 0 && firstInList < 12,
        `la primera parada dentro de la lista es la n.º ${firstInList + 1} (cabecera) y la primera fila, la n.º ${firstRow + 1}: antes van la barra superior y la lateral, sin atajo para saltarlas`,
      );
      const measured = stops.filter((s) => s.indicator && !s.indicator.offscreen);
      const invisible = measured.filter((s) => !s.indicator.visible);
      const weak = measured.filter((s) => s.indicator.visible && !s.indicator.contrast3);
      t.expect("foco-visible", invisible.length === 0, `${invisible.length} de ${measured.length} paradas medidas no cambian al recibir el foco`, invisible.map(brief));
      t.expect(
        "foco-contraste-3",
        weak.length === 0,
        `${weak.length} de ${measured.length} paradas tienen un indicador por debajo de 3:1 en un perímetro de 1 px (2.4.7 / 1.4.11)`,
        weak.map((s) => `${brief(s)}: ${s.indicator.strong}/${s.indicator.perimeter} px ≥3:1, máx. ${s.indicator.maxRatio}:1`),
      );
      const hiddenFocus = stops.filter((s) => s.selector !== "body" && (!s.visible || s.inView < 0.5));
      t.expect("foco-en-elementos-visibles", hiddenFocus.length === 0, `${hiddenFocus.length} paradas en elementos invisibles o tapados`, hiddenFocus.map(brief));
      // Mayús+Tab deshace el camino.
      const back = [];
      for (let i = 0; i < 6; i++) back.push(await t.tab(true));
      const expected = stops.slice(0, 0);
      t.info("mayus-tab", "Mayús+Tab desde el final", back.map(brief).concat(expected));
      // Muestras del indicador de foco, ampliadas para el informe.
      await t.sidebar("Viajes");
      for (const [name, selector] of [
        ["foco-lateral", ".sidebar .place.active"],
        ["foco-ruta", "#breadcrumbs .crumb"],
        ["foco-subir", "#upload-btn"],
        ["foco-casilla", "#file-list tr:nth-child(2) input"],
      ]) {
        await t.page.evaluate(() => document.activeElement?.blur());
        await t.page.focus(selector);
        // :focus-visible tras foco por programa: igual que tras teclado en Chrome si la última interacción fue de teclado.
        await t.page.keyboard.press("Shift");
        await t.wait(200);
        const box = await t.page.evaluate((s) => {
          const r = document.querySelector(s).getBoundingClientRect();
          return { x: Math.max(0, r.left - 24), y: Math.max(0, r.top - 14), width: r.width + 48, height: r.height + 28 };
        }, selector);
        mkdirSync(SHOTS, { recursive: true });
        await t.page.screenshot({ path: join(SHOTS, `${name}.png`), clip: box, scale: "device" });
      }
    },
  },
  {
    name: "tab-lista",
    title: "Paradas de Tab dentro de la lista de archivos («Viajes»)",
    wcag: ["2.1.1", "2.4.3", "2.4.7"],
    reducedMotion: "reduce",
    async run(t) {
      await t.ready();
      await t.closeToasts();
      await t.sidebar("Viajes");
      await t.page.focus("#select-all");
      let inside = 0;
      const sample = [];
      for (let i = 0; i < 400; i++) {
        const stop = await t.tab();
        if (!/#file-list|#select-all|\.sort|table-wrap/.test(stop.selector) && !(await t.page.evaluate(() => !!document.activeElement.closest("#table-wrap")))) break;
        inside++;
        if (sample.length < 12) {
          stop.indicator = sample.length < 6 ? await t.focusIndicator() : undefined;
          sample.push(stop);
        }
      }
      const rows = await t.page.locator("#file-list tr").count();
      t.expect("lista-una-parada", inside <= 3, `recorrer la lista de ${rows} filas pide ${inside} pulsaciones de Tab (${sample.map((s) => `${s.role ?? s.tag} «${(s.name ?? "").slice(0, 24)}»`).join(", ")}); el modelo esperado es una sola parada con flechas dentro`);
      t.info("muestra", "primeras paradas dentro de la lista", sample.map((s) => `${brief(s)}${s.indicator ? ` · cambio ${s.indicator.changed}px, ≥3:1 ${s.indicator.strong}/${s.indicator.perimeter}` : ""}`));
      // La cabecera, una parada: → y ← entre los botones de orden.
      const header = sample.find((s) => /\.sort/.test(s.selector));
      if (header) {
        await t.page.focus(".file-table thead .sort[tabindex='0']");
        const start = await t.page.evaluate(() => document.activeElement.textContent);
        await t.press("ArrowRight");
        const right = await t.page.evaluate(() => document.activeElement.textContent);
        await t.press("ArrowLeft");
        const left = await t.page.evaluate(() => document.activeElement.textContent);
        const stops = await t.page.evaluate(() => document.querySelectorAll(".file-table thead .sort[tabindex='0']").length);
        t.expect(
          "cabecera-flechas",
          right !== start && left === start && stops === 1,
          `en la cabecera, → pasa de «${start}» a «${right}» y ← vuelve a «${left}»; ${stops} botón(es) de orden con tabindex 0`,
        );
      }
      const rowAx = await t.axOf("document.querySelector('#file-list tr')");
      t.info("fila", "la fila en el árbol de accesibilidad", rowAx);
    },
  },
  {
    name: "lista-teclado",
    title: "La lista con el teclado: flechas, Intro, Espacio, ⌘↑ y el foco",
    wcag: ["2.1.1", "2.4.3", "2.4.7", "4.1.2"],
    reducedMotion: "reduce",
    async run(t) {
      const { page } = t;
      await t.ready();
      await t.closeToasts();
      // Como alguien con teclado: «Viajes» en la barra lateral con Intro.
      const viajes = page.locator(".sidebar .place", { has: page.locator(".place-label", { hasText: /^Viajes$/ }) });
      await viajes.focus();
      await t.press("Enter");
      await t.listed();
      t.expect("abrir-lugar-con-intro", (await t.crumb()) === "Viajes", `Intro en la barra lateral abre «${await t.crumb()}»`);
      const afterNav = await t.focused();
      t.expect("foco-tras-navegar", afterNav.selector !== "body", `tras abrir «Viajes» desde la barra lateral el foco queda en ${afterNav.selector} (la barra se vuelve a dibujar y el botón enfocado desaparece)`);
      await t.press("ArrowDown");
      const selected = await page.evaluate(() => [...document.querySelectorAll("#file-list tr.selected .name-text")].map((n) => n.textContent));
      t.expect("flecha-selecciona", selected.length === 1, `↓ (con el foco en ${afterNav.selector}) selecciona ${JSON.stringify(selected)}`);
      const focus = await t.focused();
      const focusInList = await page.evaluate(() => !!document.activeElement.closest("#file-list, #table-wrap"));
      t.expect("foco-sigue-al-cursor", focusInList, `tras ↓ el foco sigue en ${focus.selector}: la fila elegida no tiene el foco, ni el lector de pantalla la anuncia`);
      const rowAx = await t.axOf("document.querySelector('#file-list tr.selected')");
      t.expect(
        "fila-seleccionada-expuesta",
        rowAx && (rowAx.props.selected === true || rowAx.props.focused === true),
        `la fila elegida se expone como ${rowAx?.role} «${(rowAx?.name ?? "").slice(0, 40)}» sin estado seleccionado (solo la casilla, si se llega a ella)`,
        rowAx,
      );
      const before = await t.crumb();
      await t.press("Enter", 400);
      await t.listed();
      const after = await t.crumb();
      t.expect(
        "intro-abre-la-fila",
        after === selected[0],
        `Intro con la fila «${selected[0]}» elegida: la ruta pasa de «${before}» a «${after}»${after === selected[0] ? " (funciona porque el foco se había perdido en body)" : " (Intro pulsa el botón enfocado, no abre la fila)"}`,
      );
      // Desde el fondo de la página (sin foco en un botón) sí funciona.
      await t.sidebar("Viajes");
      await page.evaluate(() => document.activeElement?.blur());
      await t.press("ArrowDown");
      const name = await page.evaluate(() => document.querySelector("#file-list tr.selected .name-text")?.textContent);
      await t.press("Enter", 400);
      await t.listed();
      t.info("intro-sin-foco", `sin foco en ningún control, ↓ + Intro abre «${await t.crumb()}» (fila «${name}»)`);
      await t.press("Meta+ArrowUp", 400);
      await t.listed();
      t.expect("cmd-arriba", (await t.crumb()) === "Viajes", `⌘↑ vuelve a «${await t.crumb()}»`);
      // Con el foco en un botón de la barra de herramientas, Intro pulsa el botón.
      await page.focus("#refresh-btn");
      await t.press("ArrowDown");
      const chosen = await page.evaluate(() => document.querySelector("#file-list tr.selected .name-text")?.textContent);
      await t.press("Enter", 400);
      await t.listed();
      const where = await t.crumb();
      t.expect("intro-con-foco-en-boton", where === chosen, `con el foco en «Recargar», ↓ elige «${chosen}» e Intro ${where === chosen ? "lo abre" : `pulsa «Recargar» y se queda en «${where}»`}`);
      // Lo abrió: de vuelta a «Viajes» para lo que sigue.
      if (where === chosen) {
        await t.press("Meta+ArrowUp", 400);
        await t.listed();
      }
      await page.evaluate(() => document.activeElement?.blur());
      // La ruta: Intro en una miga de pan.
      await t.press("ArrowDown");
      await t.press("Enter", 400);
      await t.listed();
      await page.locator("#breadcrumbs .crumb", { hasText: /^Viajes$/ }).focus();
      await t.press("Enter", 400);
      await t.listed();
      const afterCrumb = await t.focused();
      t.expect("foco-tras-ruta", afterCrumb.selector !== "body", `tras Intro en la ruta («Viajes») el foco queda en ${afterCrumb.selector}`);
      // Espacio: vista previa de una foto.
      await page.evaluate(() => document.activeElement?.blur());
      let reached = false;
      for (let i = 0; i < 80 && !reached; i++) {
        await page.keyboard.press("ArrowDown");
        reached = await page.evaluate(() => document.querySelector("#file-list tr.selected .name-text")?.textContent === "IMG_2045.jpg");
      }
      await page.waitForTimeout(150);
      await t.press("Space", 400);
      const viewerOpen = await page.evaluate(() => !document.querySelector("#viewer").classList.contains("hidden"));
      t.expect("espacio-vista-previa", reached && viewerOpen, `↓ hasta «IMG_2045.jpg» y Espacio abre la vista previa: ${viewerOpen}`);
      if (viewerOpen) {
        const first = await t.focused();
        t.info("visor-foco-inicial", `el foco entra en ${first.selector}`);
        // Tab hasta «Descargar» y Espacio: debería descargar.
        let onDownload = false;
        for (let i = 0; i < 5 && !onDownload; i++) {
          await t.press("Tab");
          onDownload = (await t.focused()).selector === "#viewer-download";
        }
        const dialogsBefore = await page.evaluate(() => window.__harness.dialogs.length);
        await t.press("Space", 300);
        const downloaded = (await page.evaluate(() => window.__harness.dialogs.length)) > dialogsBefore;
        const stillOpen = await page.evaluate(() => !document.querySelector("#viewer").classList.contains("hidden"));
        t.expect(
          "visor-espacio-en-boton",
          onDownload && downloaded,
          `Espacio con el foco en «Descargar» ${downloaded ? "descarga" : stillOpen ? "no hace nada" : "cierra el visor sin descargar"} (Intro sí lo pulsa)`,
        );
        if (stillOpen) await t.press("Escape");
        const back = await t.focused();
        t.expect("visor-devuelve-el-foco", back.selector !== "body", `al cerrar el visor el foco vuelve a ${back.selector}`);
      }
    },
  },
  {
    name: "filas-virtuales",
    title: "Filas que solo se abren con doble clic: Cámara, álbumes, carpetas de música, Personas, Lugares (lista)",
    wcag: ["2.1.1"],
    reducedMotion: "reduce",
    async run(t) {
      const { page } = t;
      await t.ready();
      await t.closeToasts();
      const views = [
        {
          // Cámara is a grid of photos by default (fase 4); its years are its list.
          name: "Cámara (por años)",
          go: async () => {
            await t.sidebar("Cámara");
            await page.click("#layout-toggle [data-layout=list]");
            await t.listed();
          },
        },
        {
          name: "Música › Álbumes",
          go: async () => {
            await t.sidebar("Música");
            await page.click("#music-toggle [data-view=albums]");
            await t.listed();
          },
        },
        {
          name: "Música › Carpetas",
          go: async () => {
            await t.sidebar("Música");
            await page.click("#music-toggle [data-view=folders]");
            await t.listed();
          },
        },
        { name: "Personas", go: () => t.sidebar("Personas") },
        {
          name: "Lugares › Lista",
          go: async () => {
            await t.sidebar("Lugares");
            await page.click("#view-toggle [data-view=list]");
            await t.listed();
          },
        },
      ];
      for (const view of views) {
        await view.go();
        const before = await t.crumb();
        const rows = await page.locator("#file-list tr").count();
        const focusables = await page.evaluate(() =>
          [...document.querySelectorAll("#file-list button, #file-list input, #file-list [tabindex]")].map(
            (el) => el.getAttribute("aria-label") || el.textContent.trim(),
          ),
        );
        await page.evaluate(() => document.activeElement?.blur());
        await t.press("ArrowDown");
        await t.press("Enter", 400);
        await t.listed();
        const after = await t.crumb();
        t.expect(
          `abrir-${view.name}`,
          after !== before,
          `${view.name}: ${rows} filas; ↓ + Intro ${after !== before ? `abre «${after}»` : "no hace nada"}; controles dentro de las filas: ${focusables.length ? [...new Set(focusables)].join(", ") : "ninguno"}`,
        );
        await t.sidebar("O2 Cloud");
      }
    },
  },
  {
    name: "cuadricula-fotos",
    title: "La cuadrícula de fotos (Cámara), las caras (Personas) y los álbumes con el teclado y para un lector de pantalla",
    wcag: ["2.1.1", "2.4.3", "2.4.7", "4.1.2"],
    reducedMotion: "reduce",
    async run(t) {
      const { page } = t;
      await t.ready();
      await t.closeToasts();
      await t.sidebar("Cámara");
      const grid = await t.axOf('document.querySelector("#photo-grid [role=grid]")');
      const meta = await page.evaluate(() => {
        const g = document.querySelector("#photo-grid [role=grid]");
        return {
          rows: g?.getAttribute("aria-rowcount"),
          cols: g?.getAttribute("aria-colcount"),
          multi: g?.getAttribute("aria-multiselectable"),
          cells: document.querySelectorAll("#photo-grid [role=gridcell]").length,
        };
      });
      t.expect(
        "cuadricula-rol-y-nombre",
        grid?.role === "grid" && !!grid.name && meta.multi === "true" && !!meta.rows,
        `Cámara: ${grid?.role} «${grid?.name}», ${meta.rows} filas × ${meta.cols} columnas (en la página, ${meta.cells} celdas), multiselección ${meta.multi}`,
      );
      const cellWords = await page.evaluate(() => {
        const cells = [...document.querySelectorAll("#photo-grid [role=gridcell]")];
        return {
          n: cells.length,
          withText: cells.filter((c) => (c.textContent ?? "").trim().length > 0).length,
          example: (cells[0]?.textContent ?? "").trim().slice(0, 60),
        };
      });
      t.expect(
        "cuadricula-texto-en-celdas",
        cellWords.n > 0 && cellWords.withText === cellWords.n,
        `${cellWords.withText}/${cellWords.n} celdas con texto propio (no solo aria-label; VoiceOver lee el contenido al recorrer la tabla), p. ej. «${cellWords.example}»`,
      );
      // Into the grid with the keyboard: one Tab stop, the arrows inside.
      await page.focus("#table-wrap");
      await t.press("ArrowRight");
      await t.press("ArrowRight");
      await t.press("ArrowDown");
      const cell = await t.focusedAX();
      const where = await page.evaluate(() => ({
        row: document.activeElement?.closest("[role=row]")?.getAttribute("aria-rowindex"),
        col: document.activeElement?.getAttribute("aria-colindex"),
        selected: document.activeElement?.getAttribute("aria-selected"),
        stops: [...document.querySelectorAll("#photo-grid [role=gridcell]")].filter((c) => c.tabIndex === 0).length,
      }));
      t.expect(
        "cuadricula-flechas",
        cell?.role === "gridcell" && /, (foto|vídeo)/.test(cell.name) && where.selected === "true",
        `→ → ↓: el foco en «${cell?.name}» (${cell?.role}, fila ${where.row}, columna ${where.col}, seleccionada ${where.selected})`,
      );
      t.expect("cuadricula-una-parada", where.stops === 1, `${where.stops} celda(s) con tabindex 0 (una sola parada de Tab)`);
      await t.press("Shift+ArrowRight");
      const status = await page.evaluate(() => document.querySelector("#status-text")?.textContent ?? "");
      t.expect("cuadricula-amplia", /2 seleccionados/.test(status), `⇧→ amplía la selección: la barra de estado dice «${status}»`);
      // Space: the preview; Esc: back to the cell.
      await t.press("ArrowLeft");
      await t.press("Space", 400);
      const viewer = await page.evaluate(() => !document.querySelector("#viewer").classList.contains("hidden"));
      await t.press("Escape", 250);
      const back = await t.focusedAX();
      t.expect(
        "cuadricula-vista-previa",
        viewer && back?.role === "gridcell",
        `Espacio ${viewer ? "abre" : "no abre"} la vista previa; Esc la cierra y el foco vuelve a «${back?.name}» (${back?.role})`,
      );
      // Mayús+F10: the cell's menu, the focus in it, and back.
      await t.press("Shift+F10", 250);
      const item = await t.focusedAX();
      await t.press("Escape", 250);
      const after = await t.focusedAX();
      t.expect(
        "cuadricula-menu",
        item?.role === "menuitem" && after?.role === "gridcell",
        `Mayús+F10: el foco en «${item?.name}» (${item?.role}); Esc: de vuelta en «${after?.name}» (${after?.role})`,
      );
      // Tab leaves the grid (one stop), to the rail of years.
      await t.press("Tab");
      const next = await t.focusedAX();
      const rail = await page.evaluate(() =>
        [...document.querySelectorAll(".photo-grid__rail button")].map((b) => `${b.textContent}${b.getAttribute("aria-current") ? " (actual)" : ""}`),
      );
      t.expect(
        "cuadricula-sale-con-tab",
        next?.role !== "gridcell",
        `Tab sale de la cuadrícula a «${next?.name}» (${next?.role}); raíl de años: ${rail.join(", ")}`,
      );
      // Lista/Galería and the slider, named.
      const toggle = await page.evaluate(() =>
        [...document.querySelectorAll("#layout-toggle button")].map((b) => `${b.getAttribute("aria-label")}=${b.getAttribute("aria-pressed")}`),
      );
      const slider = await t.axOf('document.querySelector("#grid-size-input")');
      t.expect(
        "cuadricula-controles",
        toggle.length === 2 && slider?.role === "slider" && !!slider.name,
        `Lista/Galería: ${toggle.join(", ")}; tamaño: ${slider?.role} «${slider?.name}»`,
      );
      // Personas: faces named with their count; ↓ and Intro open one.
      await t.sidebar("Personas");
      await page.evaluate(() => document.activeElement?.blur());
      await t.press("ArrowDown");
      const face = await t.focusedAX();
      await t.press("Enter", 400);
      await t.listed();
      const opened = await t.crumb();
      t.expect(
        "caras-con-nombre",
        face?.role === "gridcell" && /fotos?$/.test(face.name) && opened !== "Personas",
        `Personas: ↓ en «${face?.name}» (${face?.role}); Intro abre «${opened}»`,
      );
    },
  },
  {
    name: "menu-contextual-teclado",
    title: "Renombrar, mover, copiar y compartir sin ratón",
    wcag: ["2.1.1"],
    reducedMotion: "reduce",
    async run(t) {
      const { page } = t;
      await t.ready();
      await t.closeToasts();
      await t.sidebar("Viajes");
      const box = t.row("Notas del viaje.docx").locator("input[type=checkbox]");
      await box.focus();
      await t.press("Space");
      for (const key of ["Shift+F10", "ContextMenu"]) {
        await t.press(key, 250);
        const open = await page.evaluate(() => !document.querySelector("#menu").classList.contains("hidden"));
        t.info(`tecla-${key}`, `${key} con el foco en la fila: ${open ? "abre" : "no abre"} el menú contextual (en Chrome headless; en macOS/WKWebView no hay tecla de menú)`);
        if (open) await t.press("Escape");
      }
      // ¿Hay otro camino con el teclado a esas órdenes?
      const reachable = await page.evaluate(() =>
        [...document.querySelectorAll("button, [role=menuitem], a[href]")]
          .filter((el) => el.closest("#menu") === null && window.__a11y.visible(el))
          .map((el) => (el.getAttribute("aria-label") || el.textContent).trim())
          .filter((name) => /renombrar|mover a…|mover a\b(?! la papelera)|copiar a|compartir/i.test(name)),
      );
      t.expect(
        "acciones-sin-menu",
        reachable.length > 0,
        `con una fila seleccionada, controles visibles fuera del menú contextual para Renombrar/Mover a/Copiar a/Compartir: ${reachable.length ? reachable.join(", ") : "ninguno"}`,
      );
    },
  },
  {
    name: "menu-subir",
    title: "Menú «Subir» con el teclado: apertura, flechas, Tab, Esc y foco",
    wcag: ["2.1.1", "2.4.3", "4.1.2"],
    reducedMotion: "reduce",
    async run(t) {
      const { page } = t;
      await t.ready();
      await t.closeToasts();
      const trigger = page.getByRole("button", { name: /Subir/ }).first();
      await trigger.focus();
      const ax0 = await t.focusedAX();
      t.expect("disparador-haspopup", !!ax0?.props.hasPopup, `el botón «${ax0?.name}» anuncia que abre un menú (hasPopup=${ax0?.props.hasPopup})`);
      await t.press("Enter", 250);
      const open = await page.evaluate(() => !document.querySelector("#menu").classList.contains("hidden"));
      const ax1 = await t.axOf("document.querySelector('#upload-btn')");
      t.expect("abre-con-intro", open, `Intro abre el menú: ${open}`);
      t.expect("aria-expanded", ax1?.props.expanded === true, `el botón expone expanded=${ax1?.props.expanded} con el menú abierto`);
      let focus = await t.focused();
      t.expect("foco-entra-en-el-menu", focus.selector.startsWith("#menu"), `al abrirse el foco queda en ${focus.selector}`);
      await t.press("ArrowDown");
      focus = await t.focused();
      const ax2 = await t.focusedAX();
      t.expect("flecha-abajo", focus.selector.startsWith("#menu"), `↓ lleva el foco a ${ax2?.role} «${ax2?.name}»`);
      const indicator = await t.focusIndicator();
      t.info("indicador-item", "cambio al enfocar un elemento del menú", indicator);
      await t.press("End");
      const end = await t.focusedAX();
      const last = await page.evaluate(() => [...document.querySelectorAll("#menu .menu-item:not(:disabled)")].pop()?.textContent ?? "");
      t.expect("fin-inicio", !!end?.name && last.startsWith(end.name), `Fin lleva a «${end?.name}» (el último elemento es «${last}»)`);
      // Tab recorre los elementos (todos son paradas) y acaba saliendo con el menú abierto.
      let leftOpen = false;
      let tabs = 0;
      for (; tabs < 10; tabs++) {
        await t.press("Tab", 80);
        const state = await page.evaluate(() => ({ open: !document.querySelector("#menu").classList.contains("hidden"), inside: !!document.activeElement.closest("#menu") }));
        if (!state.inside) {
          leftOpen = state.open;
          break;
        }
      }
      const stillOpen = await page.evaluate(() => !document.querySelector("#menu").classList.contains("hidden"));
      focus = await t.focused();
      t.expect("tab-cierra", !leftOpen, `Tab dentro del menú pasa de un elemento a otro (${tabs} paradas) y sale a ${focus.selector} con el menú ${leftOpen ? "aún abierto" : "cerrado"}`);
      if (stillOpen) await page.evaluate(() => document.querySelector("#menu").classList.add("hidden"));
      await trigger.focus();
      await t.press("Enter", 250);
      await t.press("ArrowDown");
      await t.press("Escape", 250);
      focus = await t.focused();
      t.expect("esc-devuelve-el-foco", focus.selector === "#upload-btn", `Esc cierra el menú y el foco queda en ${focus.selector}`);
      // Menú contextual con el ratón: ¿el foco entra?
      await t.sidebar("Viajes");
      await t.contextMenu("Notas del viaje.docx");
      await page.waitForTimeout(250);
      focus = await t.focused();
      t.info("contextual-raton", `tras abrir el menú contextual con el ratón el foco queda en ${focus.selector}`);
      const items = await page.evaluate(() => [...document.querySelectorAll("#menu .menu-item")].map((el) => `${el.getAttribute("role")} «${el.textContent}»${el.disabled ? " (desactivado)" : ""}`));
      t.info("contextual-items", "elementos del menú contextual", items);
    },
  },
  {
    name: "dialogos",
    title: "Diálogos: foco al abrir y cerrar, nombres de los campos y errores anunciados",
    wcag: ["2.4.3", "3.3.1", "3.3.2", "4.1.2", "4.1.3"],
    reducedMotion: "reduce",
    async run(t) {
      const { page } = t;
      await t.ready();
      await t.closeToasts();
      // Nueva carpeta desde el menú de «Subir», con el teclado (Intro, Fin, Intro).
      await page.focus("#upload-btn");
      await t.press("Enter", 200);
      await t.press("End", 100);
      await t.press("Enter", 300);
      let focus = await t.focused();
      const input = await t.focusedAX();
      t.expect("nueva-foco-en-campo", focus.selector === "#folder-name", `el foco entra en ${focus.selector}`);
      t.expect(
        "nueva-campo-con-etiqueta",
        input?.name && input.nameFrom !== "placeholder",
        `el campo se llama «${input?.name}» (de ${input?.nameFrom}): ${input?.nameFrom === "placeholder" ? "solo el texto de ejemplo, que desaparece al escribir" : "ok"}`,
      );
      let trapped = true;
      for (let i = 0; i < 6; i++) {
        await t.press("Tab", 80);
        trapped &&= await page.evaluate(() => !!document.activeElement.closest("#folder-modal"));
      }
      t.expect("nueva-tab-atrapado", trapped, "Tab no sale del diálogo");
      await page.focus("#folder-name");
      await t.press("Enter", 300);
      const error = await page.evaluate(() => {
        const el = document.querySelector("#folder-error");
        const input = document.querySelector("#folder-name");
        const live = el.closest("[aria-live], [role=alert], [role=status]");
        const described = (input.getAttribute("aria-describedby") ?? "").split(/\s+/).includes(el.id);
        return { text: el.textContent, live: !!live, described, invalid: input.getAttribute("aria-invalid") };
      });
      t.expect(
        "nueva-error-anunciado",
        error.text && (error.live || error.described),
        `con el nombre vacío sale «${error.text}»: región viva ${error.live}, aria-describedby ${error.described}, aria-invalid ${error.invalid}`,
      );
      await t.press("Escape", 300);
      focus = await t.focused();
      t.expect("nueva-devuelve-foco", focus.selector === "#upload-btn", `Esc cierra y el foco vuelve a ${focus.selector}`);

      // Renombrar.
      await t.sidebar("Viajes");
      await t.contextMenu("Notas del viaje.docx");
      await page.locator("#menu .menu-item", { hasText: "Renombrar…" }).click();
      await page.waitForSelector("#rename-modal:not(.hidden)");
      const rename = await t.focusedAX();
      t.expect("renombrar-campo-con-nombre", !!rename?.name, `el campo de Renombrar se llama «${rename?.name ?? ""}»`);
      focus = await t.focused();
      t.expect("renombrar-foco-en-campo", focus.selector === "#rename-name", `el foco entra en ${focus.selector}`);
      await page.fill("#rename-name", "a/b");
      await t.press("Enter", 300);
      const renameError = await page.evaluate(() => {
        const el = document.querySelector("#rename-error");
        return { text: el.textContent, live: !!el.closest("[aria-live], [role=alert], [role=status]") };
      });
      t.expect("renombrar-error-anunciado", renameError.live, `error «${renameError.text}»: región viva ${renameError.live}`);
      await t.press("Escape", 300);
      focus = await t.focused();
      t.expect("renombrar-devuelve-foco", focus.selector !== "body", `al cerrar Renombrar (abierto desde el menú) el foco queda en ${focus.selector}`);

      // Mover a…
      await t.contextMenu("Notas del viaje.docx");
      await page.locator("#menu .menu-item", { hasText: "Mover a…" }).click();
      await page.waitForSelector("#move-list .move-item");
      await t.settle();
      const listAx = await t.axOf("document.querySelector('#move-list')");
      const itemAx = await t.axOf("document.querySelector('#move-list .move-item')");
      t.expect("mover-roles", itemAx?.role === "option", `#move-list es ${listAx?.role} pero sus hijos son ${itemAx?.role} «${itemAx?.name}» (un listbox necesita option)`);
      // Se abre en «Viajes»: a la raíz, por su ruta.
      await page.locator("#move-path .crumb").first().click();
      await page.locator("#move-list .move-item", { hasText: "Casa" }).focus();
      await t.press("Enter", 400);
      await t.settle();
      focus = await t.focused();
      t.expect("mover-foco-tras-entrar", focus.selector !== "body", `tras entrar en «Casa» con Intro el foco queda en ${focus.selector}`);
      // Las flechas: ← sube con el foco en la carpeta de la que sale; ↓ pasa a la siguiente.
      await t.press("ArrowLeft", 400);
      await t.settle();
      const backOn = await page.evaluate(() => document.activeElement?.closest?.(".move-item")?.textContent ?? document.activeElement?.id ?? "");
      await t.press("ArrowDown", 150);
      const downOn = await page.evaluate(() => document.activeElement?.closest?.(".move-item")?.textContent ?? "");
      const moveStops = await page.evaluate(() => document.querySelectorAll("#move-list .move-item[tabindex='0']").length);
      t.expect(
        "mover-flechas",
        backOn === "Casa" && !!downOn && downOn !== backOn && moveStops === 1,
        `← sube con el foco en «${backOn}», ↓ pasa a «${downOn}»; ${moveStops} carpeta(s) con tabindex 0`,
      );
      await t.press("Escape", 300);

      // Ajustes: con el teclado desde ⚙.
      await page.focus("#settings-btn");
      await t.press("Enter", 300);
      focus = await t.focused();
      t.expect(
        "ajustes-foco-inicial",
        focus.selector === "#settings-title",
        `el foco entra en ${focus.selector} (su título: el diálogo es largo; no el primer campo de texto, «Límite de subida», muy abajo)`,
      );
      const settingsFields = await page.evaluate(() =>
        [...document.querySelectorAll("#settings-modal input, #settings-modal select")].map((el) => el.id),
      );
      const names = [];
      for (const id of settingsFields) names.push({ id, ...(await t.axOf(`document.getElementById(${JSON.stringify(id)})`)) });
      const unnamed = names.filter((n) => !n.name);
      t.expect("ajustes-campos-con-nombre", unnamed.length === 0, `${unnamed.length} campos de Ajustes sin nombre`, names.map((n) => `${n.id}: ${n.role} «${n.name}»`));
      await t.press("Escape", 300);
      focus = await t.focused();
      t.expect("ajustes-devuelve-foco", focus.selector === "#settings-btn", `Esc cierra Ajustes y el foco vuelve a ${focus.selector}`);

      // ⌘, desde la lista; Esc con el foco en un campo de más abajo.
      await page.focus("#table-wrap");
      await t.press("Meta+Comma", 300);
      focus = await t.focused();
      t.expect("ajustes-atajo-foco", focus.selector === "#settings-title", `⌘, abre Ajustes con el foco en ${focus.selector}`);
      await page.focus("#upload-limit");
      await t.press("Escape", 300);
      const settingsClosed = await page.evaluate(() => document.querySelector("#settings-modal").classList.contains("hidden"));
      focus = await t.focused();
      t.expect(
        "ajustes-esc-desde-campo",
        settingsClosed && focus.selector === "#table-wrap",
        `Esc con el foco en «Límite de subida»: Ajustes ${settingsClosed ? "se cierra" : "sigue abierto"} y el foco queda en ${focus.selector}`,
      );
    },
  },
  {
    name: "dialogo-login",
    title: "Diálogo de login al arrancar sin sesión",
    wcag: ["2.4.3", "4.1.2"],
    config: { session: "out" },
    reducedMotion: "reduce",
    async run(t) {
      await t.page.waitForSelector("#login-modal:not(.hidden)", { timeout: 15000 });
      await t.wait(300);
      const focus = await t.focused();
      const dialog = await t.axOf("document.querySelector('#login-modal [role=dialog]')");
      t.expect("login-foco", focus.selector.startsWith("#login"), `el foco entra en ${focus.selector}`);
      t.info("login-dialogo", `${dialog?.role} «${dialog?.name}» modal=${dialog?.props.modal}`);
    },
  },
  {
    name: "transferencias",
    title: "Actividad (panel de transferencias): llegar con el teclado, progreso, nombres, avisos de hitos y F6",
    wcag: ["2.1.1", "2.4.3", "4.1.2", "4.1.3", "2.4.6", "1.3.1"],
    reducedMotion: "reduce",
    config: scenarioConfig("transferencias"),
    async run(t) {
      const { page } = t;
      await t.ready();
      await t.closeToasts();
      const button = await t.axOf("document.querySelector('#activity-btn')");
      const count = await page.evaluate(() => document.querySelector("#activity-count").textContent);
      t.expect("boton-nombre-con-cuenta", button?.name.includes(count), `el botón de Actividad muestra «${count}» y se llama «${button?.name}»`);
      await page.focus("#activity-btn");
      await t.press("Enter", 300);
      const expanded = (await t.axOf("document.querySelector('#activity-btn')"))?.props.expanded;
      t.expect("aria-expanded", expanded === true, `expanded=${expanded} con el panel abierto`);
      let focus = await t.focused();
      t.expect("foco-al-abrir", focus.selector.startsWith("#activity"), `al abrir, el foco queda en ${focus.selector}`);
      const panel = await t.axOf("document.querySelector('#activity')");
      t.expect("panel-region", panel?.role === "complementary" && panel?.name === "Actividad", `el panel es ${panel?.role} «${panel?.name}»`);
      let presses = 0;
      let inside = false;
      for (; presses < 300 && !inside; presses++) {
        await page.keyboard.press("Tab");
        inside = await page.evaluate(() => !!document.activeElement.closest("#activity") && document.activeElement.matches("button"));
      }
      t.expect("llegar-al-panel", inside && presses <= 2, `hacen falta ${presses} pulsaciones de Tab para llegar al primer botón del panel`);
      // La subida y la descarga en curso, con su progreso (como en la captura).
      await page.evaluate(() => {
        const GB = 1024 ** 3;
        const item = (id, kind, name, done, total) => ({ id, kind, name, phase: kind, current: 0, total: 0, bytes_done: Math.round(done * GB), bytes_total: Math.round(total * GB), message: "" });
        window.__harness.emit("transfer-progress", item("job-up-run", "upload", "Ruta en bici 4K.mp4", 4.31, 9.6));
        window.__harness.emit("transfer-progress", item("job-down-run", "download", "Timelapse puerto.mov", 1.12, 3.8));
      });
      await t.wait(200);
      const bars = await page.evaluate(() => {
        const shown = [...document.querySelectorAll("#activity .progress")].filter((b) => window.__a11y.visible(b));
        const exposed = shown.filter((b) => b.matches("[role=progressbar][aria-valuenow][aria-valuetext]"));
        return { bars: shown.length, progressbars: exposed.length, texts: exposed.map((b) => `${b.getAttribute("aria-label")}: ${b.getAttribute("aria-valuetext")}`) };
      });
      t.expect("barras-progressbar", bars.progressbars >= bars.bars && bars.bars > 0, `${bars.bars} barras de progreso, ${bars.progressbars} con role=progressbar, valor y texto`, bars.texts);
      const buttonNames = await page.evaluate(() =>
        [...document.querySelectorAll("#activity button")]
          .filter((b) => window.__a11y.visible(b))
          .map((b) => (b.getAttribute("aria-label") || b.textContent).trim()),
      );
      const dupes = Object.entries(buttonNames.reduce((acc, n) => ({ ...acc, [n]: (acc[n] ?? 0) + 1 }), {})).filter(([, n]) => n > 1);
      t.expect("botones-con-contexto", dupes.length === 0, `botones con el mismo nombre sin decir de qué archivo: ${dupes.map(([n, c]) => `«${n}» ×${c}`).join(", ") || "ninguno"}`, buttonNames);
      // Los errores, enteros en la página (no solo en un title).
      const failed = await page.evaluate(() => {
        const queue = window.__harness.config.queue;
        const messages = queue.jobs.filter((job) => job.state === "failed").map((job) => job.message);
        const shown = [...document.querySelectorAll("#activity .activity-msg")].map((el) => el.textContent);
        return messages.map((message) => ({ message, shown: shown.some((text) => text.includes(message)) }));
      });
      t.expect("errores-enteros", failed.length > 0 && failed.every((f) => f.shown), `${failed.filter((f) => f.shown).length} de ${failed.length} mensajes de error enteros en el panel`, failed.map((f) => `${f.shown ? "ok" : "falta"}: ${f.message}`));
      const live = await page.evaluate(() =>
        [...document.querySelectorAll("[aria-live], [role=status], [role=alert], [role=log]")].map((el) => `${window.__a11y.selector(el)} (${el.getAttribute("aria-live") ?? el.getAttribute("role")})`),
      );
      t.info("regiones-vivas", "regiones vivas en la página", live);
      // Un hito (la cola en pausa) se anuncia en una región viva educada; el progreso no.
      const before = await page.evaluate(() => document.querySelector("#activity-announcer")?.textContent ?? null);
      await page.evaluate(() =>
        window.__harness.progress(
          { id: "job-up-run", kind: "upload", name: "Ruta en bici 4K.mp4", phase: "upload", current: 1, total: 3, bytes_done: 4_700_000_000, bytes_total: 10_307_921_510, message: "" },
          { to: 4_750_000_000, steps: 2, every: 200 },
        ),
      );
      await t.wait(600);
      const afterProgress = await page.evaluate(() => document.querySelector("#activity-announcer")?.textContent ?? null);
      await page.click("#activity-pause");
      await t.wait(900);
      const announcer = await page.evaluate(() => {
        const el = document.querySelector("#activity-announcer");
        return el ? { text: el.textContent, live: el.getAttribute("aria-live"), role: el.getAttribute("role") } : null;
      });
      t.expect(
        "anuncia-hitos",
        announcer?.live === "polite" && /pausa/i.test(announcer.text) && afterProgress === before,
        `región ${announcer?.role}/${announcer?.live}: tras el progreso «${afterProgress ?? "—"}», tras Pausar «${announcer?.text ?? "—"}»`,
      );
      await page.click("#activity-pause");
      await t.wait(200);
      await page.focus("#activity-title");
      await t.press("Escape", 300);
      focus = await t.focused();
      t.expect("esc-devuelve-foco", focus.selector === "#activity-btn", `Esc en el panel acoplado devuelve el foco a ${focus.selector}`);
      // F6: barra lateral → contenido → Actividad → barra lateral.
      await page.evaluate(() => document.activeElement?.blur());
      const regions = [];
      for (let i = 0; i < 4; i++) {
        await t.press("F6", 120);
        regions.push(await page.evaluate(() => (document.activeElement.closest(".sidebar") ? "barra lateral" : document.activeElement.closest("#activity") ? "Actividad" : document.activeElement.closest("#content") ? "contenido" : document.activeElement.tagName)));
      }
      t.expect("f6-regiones", regions.join(" → ") === "barra lateral → contenido → Actividad → barra lateral", `F6 cuatro veces: ${regions.join(" → ")}`);
      // Superpuesto (por debajo de 1100 px): Esc lo cierra y el foco vuelve al botón.
      await page.setViewportSize({ width: 900, height: 700 });
      await t.wait(200);
      await page.focus("#activity-title");
      await t.press("Escape", 300);
      focus = await t.focused();
      const closed = await page.evaluate(() => document.querySelector("#activity").classList.contains("hidden"));
      t.expect("esc-cierra-superpuesto", closed && focus.selector === "#activity-btn", `a 900 px Esc ${closed ? "cierra" : "no cierra"} el panel y el foco queda en ${focus.selector}`);
      await page.setViewportSize({ width: 1280, height: 800 });
      await page.click("#activity-btn");
      await t.wait(300);
      await t.shot("transferencias");
    },
  },
  {
    name: "avisos",
    title: "Avisos (toasts): región viva, tiempo en pantalla y botón alcanzable",
    wcag: ["4.1.3", "2.2.1", "2.1.1"],
    reducedMotion: "reduce",
    config: { appUpdate: "0.5.7" },
    async run(t) {
      const { page } = t;
      await t.ready();
      await page.waitForSelector(".toast.actionable", { timeout: 10000 });
      const container = await page.evaluate(() => {
        const c = document.querySelector("#toast-container");
        return { role: c.getAttribute("role"), live: c.getAttribute("aria-live") };
      });
      t.expect("contenedor-vivo", container.role === "status" && container.live === "polite", `contenedor role=${container.role} aria-live=${container.live}`);
      await page.evaluate(() => document.activeElement?.blur());
      let presses = 0;
      let reached = false;
      for (; presses < 300 && !reached; presses++) {
        await page.keyboard.press("Tab");
        reached = await page.evaluate(() => !!document.activeElement.closest(".toast"));
      }
      // El atajo (accesibilidad.md §3.3): F6 pasa por las regiones y llega a los avisos.
      await page.evaluate(() => document.activeElement?.blur());
      let f6 = 0;
      let byF6 = false;
      for (; f6 < 8 && !byF6; f6++) {
        await page.keyboard.press("F6");
        byF6 = await page.evaluate(() => !!document.activeElement.closest(".toast.actionable") && document.activeElement.tagName === "BUTTON");
      }
      const f6On = await page.evaluate(() => document.activeElement?.textContent?.trim() ?? "");
      t.expect(
        "boton-del-aviso",
        (reached && presses <= 3) || (byF6 && f6 <= 3),
        `el botón del aviso de actualización está a ${presses} pulsaciones de Tab${byF6 ? ` y a ${f6} de F6 (en «${f6On}»)` : " (sin atajo para ir a él)"}`,
      );
      await page.evaluate(() => document.activeElement?.blur());
      await t.wait(6000);
      const stays = await page.evaluate(() => !!document.querySelector(".toast.actionable"));
      t.expect("aviso-con-boton-no-caduca", stays, `el aviso con botón ${stays ? "sigue" : "desaparece"} a los 6 s`);
      // Uno de éxito y uno de error: cuánto duran sin tocarlos (el ratón lejos).
      await t.closeToasts();
      const lifetime = async (trigger, type) => {
        await trigger();
        await page.waitForSelector(`.toast.${type}`, { timeout: 10000 });
        await page.mouse.move(5, 5);
        const start = Date.now();
        await page.waitForFunction((tp) => !document.querySelector(`.toast.${tp}`), type, { timeout: 40000, polling: 100 }).catch(() => {});
        return Math.round((Date.now() - start) / 100) / 10;
      };
      const newFolder = async (name) => {
        await t.newFolder();
        await page.keyboard.type(name);
        await page.keyboard.press("Enter");
      };
      const success = await lifetime(() => newFolder("Aviso de prueba"), "success");
      const errorRole = async () => page.evaluate(() => document.querySelector(".toast.error")?.getAttribute("role"));
      let role = null;
      const error = await lifetime(async () => {
        await page.click("#search");
        await page.keyboard.type("a");
        await page.keyboard.press("Enter");
        await page.waitForSelector(".toast.error", { timeout: 10000 });
        role = await errorRole();
      }, "error");
      t.expect("error-alert", role === "alert", `el aviso de error tiene role=${role}`);
      // Pausa y reanudación (2.2.1): uno con el ratón encima y otro con el foco
      // en su ✕ siguen pasado su tiempo; al dejarlos, se van solos.
      await t.closeToasts();
      await page.evaluate(() => document.activeElement?.blur());
      await newFolder("Aviso con el ratón");
      await page.waitForSelector(".toast.success", { timeout: 10000 });
      await newFolder("Aviso con el foco");
      await page.waitForFunction(() => document.querySelectorAll(".toast.success").length === 2, null, { timeout: 10000 });
      const notice = (text) => page.locator(".toast.success", { hasText: text });
      await notice("Aviso con el ratón").hover();
      await notice("Aviso con el foco").locator(".toast-close").focus();
      const shownFor = Math.max(success, 10) + 2;
      await t.wait(shownFor * 1000);
      const heldHover = (await notice("Aviso con el ratón").count()) === 1;
      const heldFocus = (await notice("Aviso con el foco").count()) === 1;
      await page.mouse.move(5, 5);
      await page.evaluate(() => document.activeElement?.blur());
      const resumed = await page
        .waitForFunction(() => !document.querySelector(".toast.success"), null, { timeout: (shownFor + 4) * 1000, polling: 200 })
        .then(() => true)
        .catch(() => false);
      t.expect(
        "tiempo-suficiente",
        success >= 10 && error >= 20 && heldHover && heldFocus && resumed,
        `un aviso de éxito dura ${success} s y uno de error ${error} s; a los ${shownFor} s siguen el que tiene el ratón encima (${heldHover}) y el que tiene el foco (${heldFocus}); al dejarlos, ${resumed ? "se van" : "no se van"}`,
      );
    },
  },
  {
    name: "orden-columnas",
    title: "Columnas ordenables: estado expuesto (aria-sort)",
    wcag: ["1.3.1", "4.1.2"],
    async run(t) {
      const { page } = t;
      await t.ready();
      await t.sidebar("Viajes");
      const headers = await page.evaluate(() =>
        [...document.querySelectorAll(".file-table thead th")].map((th) => ({
          text: th.textContent.trim(),
          sort: th.getAttribute("aria-sort"),
          sorted: !!th.querySelector(".sort.asc, .sort.desc"),
        })),
      );
      const sorted = headers.find((h) => h.sorted);
      t.expect("aria-sort", sorted && sorted.sort, `la columna ordenada («${sorted?.text}») tiene aria-sort=${sorted?.sort}`, headers);
      const button = await t.axOf("document.querySelector('.sort.asc, .sort.desc')");
      t.info("boton-orden", `el botón de la columna ordenada se anuncia como ${button?.role} «${button?.name}»`);
    },
  },
  {
    name: "nombres",
    title: "Nombres accesibles, landmarks y encabezados",
    wcag: ["1.1.1", "1.3.1", "2.4.6", "4.1.2"],
    async run(t) {
      const { page, cdp } = t;
      await t.ready();
      await t.closeToasts();
      await t.sidebar("Viajes");
      await t.row("IMG_2045.jpg").click();
      const { nodes } = await cdp.send("Accessibility.getFullAXTree");
      const interactive = new Set(["button", "checkbox", "link", "menuitem", "textbox", "searchbox", "combobox", "slider", "option", "tab", "radio", "switch", "spinbutton"]);
      const items = nodes
        .filter((n) => !n.ignored && interactive.has(n.role?.value))
        .map((n) => ({ role: n.role.value, name: n.name?.value ?? "" }));
      const unnamed = items.filter((i) => !i.name.trim());
      t.expect("sin-nombre", unnamed.length === 0, `${unnamed.length} controles sin nombre`, unnamed);
      const emoji = /\p{Extended_Pictographic}/u;
      const withEmoji = [...new Set(items.filter((i) => emoji.test(i.name)).map((i) => `${i.role} «${i.name}»`))];
      t.expect("sin-emoji-en-nombres", withEmoji.length === 0, `${withEmoji.length} nombres con emoji (el lector lee «destellos», «chincheta»…)`, withEmoji.slice(0, 20));
      const counts = items.filter((i) => i.role === "button").reduce((acc, i) => ({ ...acc, [i.name]: (acc[i.name] ?? 0) + 1 }), {});
      const repeated = Object.entries(counts).filter(([, n]) => n > 3).map(([name, n]) => `«${name}» ×${n}`);
      t.expect("acciones-con-contexto", repeated.length === 0, `botones repetidos sin el nombre del archivo: ${repeated.join(", ")}`);
      const landmarks = nodes
        .filter((n) => !n.ignored && ["banner", "main", "navigation", "complementary", "region", "contentinfo", "search", "form"].includes(n.role?.value))
        .map((n) => `${n.role.value}${n.name?.value ? ` «${n.name.value}»` : ""}`);
      t.info("landmarks", "landmarks", landmarks);
      const asideInMain = await page.evaluate(() => !!document.querySelector("main aside"));
      t.expect("aside-fuera-de-main", !asideInMain, `la barra lateral (complementary) ${asideInMain ? "está dentro de <main>" : "está fuera de main"}`);
      const headings = nodes.filter((n) => !n.ignored && n.role?.value === "heading").map((n) => `${n.properties?.find((p) => p.name === "level")?.value?.value} «${n.name?.value}»`);
      t.info("encabezados", "encabezados", headings);
      const crumb = await t.crumb();
      t.expect("encabezado-de-la-carpeta", headings.some((h) => h.includes(`«${crumb}»`)), `ningún encabezado dice dónde se está («${crumb}» es un botón de la ruta)`);
      const title = await page.title();
      t.info("titulo", `título del documento: «${title}»`);
      // Con la ventana estrecha (o con zoom) la barra lateral queda en iconos.
      await page.setViewportSize({ width: 740, height: 600 });
      await t.wait(300);
      await t.showSidebar();
      const placeNames = [];
      const count = await page.locator(".sidebar .place").count();
      for (let i = 0; i < Math.min(count, 6); i++) {
        const ax = await t.axOf(`document.querySelectorAll('.sidebar .place')[${i}]`);
        placeNames.push(`«${ax?.name}»`);
      }
      t.expect("barra-estrecha-nombres", !placeNames.some((n) => emoji.test(n) && n.length < 8), `a 740 px los lugares se llaman ${placeNames.join(", ")}`);
    },
  },
  {
    name: "objetivos",
    title: "Tamaño de los objetivos (WCAG 2.2 · 2.5.8: 24×24 o separados)",
    wcag: ["2.5.8"],
    reducedMotion: "reduce",
    config: scenarioConfig("transferencias"),
    async run(t) {
      const { page } = t;
      await t.ready();
      await t.closeToasts();
      const screens = [];
      const measure = async (name, scope = null) => {
        const r = await page.evaluate((s) => window.__a11y.targetSizes(s ?? document), scope);
        const failing = r.undersized.filter((u) => !u.spacingOk);
        const group = (items) => {
          const groups = {};
          for (const u of items) {
            const key = `${u.selector.replace(/^#[\w-]+ /, "")} ${u.width}×${u.height}`;
            groups[key] = groups[key] ?? { ...u, count: 0 };
            groups[key].count++;
          }
          return Object.values(groups).map(
            (g) => `${g.selector} «${g.name}» ${g.width}×${g.height}${g.count > 1 ? ` (×${g.count})` : ""}${g.spacingOk ? "" : ` · choca con ${g.conflictWith}`}`,
          );
        };
        const list = group(failing);
        screens.push({ name, total: r.total, undersized: r.undersized.length, failing: failing.length, small: group(r.undersized) });
        t.expect(`objetivos-${name}`, failing.length === 0, `${name}: ${r.total} objetivos, ${r.undersized.length} de menos de 24 px, ${failing.length} sin el espacio de la excepción`, list);
      };
      await measure("raiz");
      await t.sidebar("Viajes");
      await t.row("IMG_2045.jpg").click();
      await t.row("IMG_2047.jpg").click({ modifiers: ["Meta"] });
      await measure("carpeta-con-seleccion");
      await page.click("#upload-btn");
      await measure("menu-subir", "#menu");
      await page.keyboard.press("Escape");
      await page.click("#activity-btn");
      await t.wait(300);
      await measure("transferencias", "#activity");
      await page.click("#activity-btn");
      await page.click("#settings-btn");
      await t.wait(300);
      await measure("ajustes", "#settings-modal");
      await page.keyboard.press("Escape");
      // Papelera es una vista: su tabla y su barra de acciones.
      await t.sidebar("Papelera");
      await page.waitForSelector("#file-list .trash-row");
      await measure("papelera", "#content");
      // De vuelta a la raíz, donde está «Subir».
      await t.sidebar("O2 Cloud");
      await page.click("#upload-btn");
      await page.locator("#menu .menu-item", { hasText: "Desde Fotos…" }).click();
      await page.waitForSelector("#photos-list .photos-row");
      await t.settle();
      await measure("fotos", "#photos-modal");
      await page.keyboard.press("Escape");
      await t.sidebar("Música");
      await page.click("#play-music-btn");
      await page.waitForSelector("#player:not(.hidden)");
      await t.wait(300);
      await measure("reproductor", "#player");
      t.info("resumen", "objetivos por pantalla", screens);
    },
  },
  {
    name: "contraste-no-texto",
    title: "Contraste de bordes, estados e indicadores (1.4.11) en claro",
    wcag: ["1.4.11"],
    async run(t) {
      await runNonText(t, false);
    },
  },
  {
    name: "contraste-no-texto-oscuro",
    title: "Contraste de bordes, estados e indicadores (1.4.11) en oscuro",
    wcag: ["1.4.11"],
    dark: true,
    async run(t) {
      await runNonText(t, true);
    },
  },
  {
    name: "axe-estados",
    title: "axe en estados que axe.json no cubre (claro): menú con foco, insignia de transferencias, arrastrar",
    wcag: ["1.4.3"],
    config: scenarioConfig("transferencias"),
    async run(t) {
      await runAxeStates(t, "claro");
    },
  },
  {
    name: "axe-oscuro",
    title: "axe-core (wcag2a/2aa/21aa) en modo oscuro",
    wcag: ["1.4.3", "1.4.11", "4.1.2"],
    dark: true,
    config: scenarioConfig("transferencias"),
    async run(t, result) {
      await runAxeStates(t, "oscuro", result);
    },
  },
  {
    name: "zoom",
    title: "Zoom al 200 % y ventanas estrechas (1.4.4, 1.4.10)",
    wcag: ["1.4.4", "1.4.10"],
    reducedMotion: "reduce",
    config: scenarioConfig("transferencias"),
    async run(t) {
      const { page } = t;
      const conf = JSON.parse(readFileSync(join(REPO, "src-tauri", "tauri.conf.json"), "utf8"));
      const win = conf.app?.windows?.[0] ?? {};
      t.expect(
        "zoom-permitido",
        win.zoomHotkeysEnabled === true,
        `tauri.conf.json: zoomHotkeysEnabled=${win.zoomHotkeysEnabled ?? "(no está: false)"}; ventana ${win.width}×${win.height}, mínimo ${win.minWidth}×${win.minHeight}. Sin él ⌘+ no amplía y la app no ofrece otro modo de agrandar el texto`,
      );
      const fontSizes = await page.evaluate(() => {
        const sizes = {};
        for (const el of document.querySelectorAll("body *")) {
          if (!el.childNodes.length || ![...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim())) continue;
          const size = getComputedStyle(el).fontSize;
          sizes[size] = (sizes[size] ?? 0) + 1;
        }
        return sizes;
      });
      t.info("tamanos-de-letra", "tamaños de letra en uso (px: elementos)", fontSizes);
      await t.ready();
      await t.closeToasts();
      const sizes = [
        { w: 640, h: 400, why: "1280×800 al 200 %" },
        { w: 550, h: 360, why: "la ventana por defecto (1100×720) al 200 %" },
        { w: 450, h: 300, why: "la ventana mínima (900×600) al 200 %" },
      ];
      await t.sidebar("Viajes");
      const base = await page.evaluate(() => window.__a11y.truncated(document));
      t.info("textos-truncados-1280", `a 1280×800: ${base.length} textos recortados con «…»`, base.map((c) => `${c.selector} «${c.text}» se ve ${Math.round(c.shown * 100)} %`));
      for (const size of sizes) {
        await page.setViewportSize({ width: size.w, height: size.h });
        await t.sidebar("Viajes");
        await t.wait(300);
        const overflow = await page.evaluate(() => ({
          doc: document.documentElement.scrollWidth - innerWidth,
          bodyHidden: getComputedStyle(document.body).overflow,
        }));
        const cut = await page.evaluate(() => window.__a11y.clipped(document));
        t.expect(
          `reflow-${size.w}`,
          cut.length === 0,
          `${size.w}×${size.h} (${size.why}): ${cut.length} controles cortados o fuera de la ventana (body overflow ${overflow.bodyHidden}: no se puede desplazar para verlos)`,
          cut.map((c) => `${c.selector} «${c.text}» visible ${Math.round(c.fraction * 100)} %`),
        );
        // Estrecha, la barra lateral es un cajón: se mide abierto.
        await t.showSidebar();
        const iconOnly = await page.evaluate(() =>
          [...document.querySelectorAll(".sidebar nav button")].filter((b) => !/[\p{L}\p{N}]/u.test(b.innerText)).length,
        );
        const places = await page.locator(".sidebar nav button").count();
        if (await page.evaluate(() => document.documentElement.classList.contains("drawer-open"))) {
          await page.keyboard.press("Escape");
          await t.wait(100);
        }
        t.expect(`lateral-con-texto-${size.w}`, iconOnly === 0, `${size.w}×${size.h}: ${iconOnly} de ${places} lugares de la barra lateral se ven solo como icono (todas las carpetas, el mismo 📁)`);
        const cutText = await page.evaluate(() => window.__a11y.truncated(document));
        const lost = cutText.filter((c) => c.shown < 0.5);
        t.expect(
          `textos-truncados-${size.w}`,
          lost.length === 0,
          `${size.w}×${size.h}: ${cutText.length} textos recortados con «…», ${lost.length} de ellos muestran menos de la mitad (nombres de archivo, ruta, recuento)`,
          lost.slice(0, 25).map((c) => `${c.selector} «${c.text}» se ve ${Math.round(c.shown * 100)} %`),
        );
        await t.shot(`zoom-${size.w}x${size.h}-carpeta`);
        await t.openSettings();
        await t.wait(300);
        const modal = await page.evaluate(() => {
          const card = document.querySelector("#settings-modal .modal-card");
          const r = card.getBoundingClientRect();
          return { w: Math.round(r.width), h: Math.round(r.height), scrolls: card.scrollHeight > card.clientHeight };
        });
        t.info(`ajustes-${size.w}`, `Ajustes a ${size.w}×${size.h}: tarjeta ${modal.w}×${modal.h}, se desplaza ${modal.scrolls}`);
        await t.shot(`zoom-${size.w}x${size.h}-ajustes`);
        await page.keyboard.press("Escape");
        await page.click("#activity-btn");
        await t.wait(300);
        const pop = await page.evaluate(() => window.__a11y.clipped("#activity"));
        t.expect(`transferencias-${size.w}`, pop.length === 0, `Actividad a ${size.w}×${size.h}: ${pop.length} controles cortados`, pop.map((c) => `${c.selector} «${c.text}»`));
        // Superpuesto, tapa el final de la barra de herramientas (como en el
        // prototipo): se cierra con el suyo.
        await page.click("#activity-close");
      }
      // Espaciado de texto (1.4.12) a 1280×800.
      await page.setViewportSize({ width: 1280, height: 800 });
      await page.addStyleTag({
        content: "* { line-height: 1.5 !important; letter-spacing: 0.12em !important; word-spacing: 0.16em !important; } p { margin-bottom: 2em !important; }",
      });
      await t.wait(300);
      const spaced = await page.evaluate(() => window.__a11y.clipped(document));
      t.expect("espaciado-texto", spaced.length === 0, `con el espaciado de 1.4.12: ${spaced.length} controles cortados`, spaced.map((c) => `${c.selector} «${c.text}»`));
      await t.shot("espaciado-texto");
    },
  },
  {
    name: "columnas-y-barra",
    title: "Columnas de la lista y barra de herramientas al estrecharse: Actividad acoplada, ventanas estrechas y zoom",
    wcag: ["1.4.4", "1.4.10"],
    reducedMotion: "reduce",
    config: scenarioConfig("transferencias"),
    async run(t) {
      const { page, cdp } = t;
      await t.ready();
      await t.closeToasts();
      // Con el zoom de WKWebView (⌘+) las container queries leían el ancho del
      // 100 %: las columnas y la barra van por el ancho que mide main.ts.
      const containerRules = await page.evaluate(() => {
        let count = 0;
        const walk = (rules) => {
          for (const rule of rules) {
            if (rule instanceof CSSContainerRule) count++;
            if (rule.cssRules) walk(rule.cssRules);
          }
        };
        for (const sheet of document.styleSheets) walk(sheet.cssRules);
        return count;
      });
      t.expect("sin-container-queries", containerRules === 0, `${containerRules} reglas @container en el CSS (con el zoom de WKWebView no se aplicaban)`);
      const measure = () =>
        page.evaluate(() => {
          const wrap = document.querySelector("#table-wrap");
          const style = getComputedStyle(wrap);
          const list = wrap.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
          const row = document.querySelector("#file-list tr.row");
          const shown = (name) => {
            const cell = row?.querySelector(name);
            return !!cell && getComputedStyle(cell).display !== "none";
          };
          const refresh = document.querySelector("#refresh-btn");
          const r = refresh.getBoundingClientRect();
          const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
          return {
            list: Math.round(list),
            trash: !!row?.classList.contains("trash-row"),
            added: shown(".col-added"),
            date: shown(".col-date"),
            name: Math.round(row?.querySelector(".col-name")?.clientWidth ?? 0),
            refresh: { shown: window.__a11y.visible(refresh), inView: window.__a11y.visibleFraction(refresh), onTop: !!hit && refresh.contains(hit) },
            upload: getComputedStyle(document.querySelector("#upload-btn .toolbar-btn-label")).position === "absolute" ? "solo icono" : "con nombre",
            search: Math.round(document.querySelector(".toolbar .search").offsetWidth),
            clipped: window.__a11y.clipped(".toolbar").map((c) => c.selector),
            drawer: document.documentElement.classList.contains("sidebar-drawer"),
          };
        });
      const activityOpen = () => page.evaluate(() => !document.querySelector("#activity").classList.contains("hidden"));
      const cases = [
        { id: "1280-acoplada", w: 1280, h: 800, activity: true, why: "Actividad acoplada a 1280" },
        { id: "1100-acoplada", w: 1100, h: 720, activity: true, why: "la ventana por defecto con Actividad acoplada" },
        { id: "1100-acoplada-papelera", w: 1100, h: 720, activity: true, place: "Papelera", why: "Papelera con Actividad acoplada" },
        { id: "900-superpuesta", w: 900, h: 700, activity: true, overlay: true, why: "900 con Actividad superpuesta" },
        { id: "900", w: 900, h: 700, why: "la ventana mínima" },
        { id: "550", w: 550, h: 360, why: "la ventana por defecto al 200 % (cajón)" },
        { id: "450", w: 450, h: 300, why: "la ventana mínima al 200 % (cajón)" },
        { id: "zoom-160", w: 1100, h: 720, scale: 1.6, why: "la ventana por defecto con ⌘+ al 160 %: como el zoom de WKWebView, la vista mide 688×450 en px de CSS" },
        { id: "zoom-css-160", w: 1100, h: 720, cssZoom: 1.6, why: "la ventana por defecto con `zoom: 1.6` en <html> (la barra lateral sigue en su sitio)" },
      ];
      for (const c of cases) {
        if (c.scale) {
          await cdp.send("Emulation.setDeviceMetricsOverride", { width: Math.round(c.w / c.scale), height: Math.round(c.h / c.scale), deviceScaleFactor: c.scale, mobile: false });
        } else {
          await page.setViewportSize({ width: c.w, height: c.h });
        }
        if (c.cssZoom) await page.evaluate((zoom) => (document.documentElement.style.zoom = String(zoom)), c.cssZoom);
        await t.wait(200);
        await t.sidebar(c.place ?? "Viajes");
        if (c.activity && !(await activityOpen())) await page.click("#activity-btn");
        await t.wait(300);
        const m = await measure();
        const expectAdded = m.trash ? m.list >= 520 : m.list >= 720;
        const expectDate = m.trash ? m.list >= 720 : m.list >= 520;
        t.expect(
          `recargar-${c.id}`,
          m.refresh.shown && m.refresh.inView >= 0.98 && (c.overlay || m.refresh.onTop),
          `${c.why}: Recargar ${m.refresh.shown ? "a la vista" : "oculto"} (${Math.round(m.refresh.inView * 100)} % dentro${c.overlay ? ", bajo Actividad superpuesta" : m.refresh.onTop ? "" : ", tapado"}); buscador de ${m.search} px, «Subir» ${m.upload}`,
        );
        t.expect(
          `columnas-${c.id}`,
          m.added === expectAdded && m.date === expectDate && m.name >= 240,
          `${c.why}: lista de ${m.list} px${m.drawer ? " (cajón)" : ""}; ${m.trash ? "«Borrado»" : "«Fecha»"} ${m.date ? "visible" : "oculta"}, ${m.trash ? "«Se borra»" : "«Añadido»"} ${m.added ? "visible" : "oculta"} (se esperaba ${expectDate ? "visible" : "oculta"} y ${expectAdded ? "visible" : "oculta"}); nombre de ${m.name} px`,
        );
        t.expect(`barra-sin-cortes-${c.id}`, m.clipped.length === 0, `${c.why}: ${m.clipped.length} controles de la barra cortados`, m.clipped);
        if (["1100-acoplada", "zoom-160", "zoom-css-160", "450"].includes(c.id)) await t.shot(`columnas-${c.id}`);
        if (c.activity) await page.click("#activity-close");
        if (c.cssZoom) await page.evaluate(() => (document.documentElement.style.zoom = ""));
        if (c.scale) await cdp.send("Emulation.clearDeviceMetricsOverride");
      }
    },
  },
  {
    name: "atajos-menu",
    title: "Atajos y la barra de menús de macOS: ⌥⌘L, ⌃⌘ para el sistema, ⌘+ sin repetirse y las órdenes del menú (simuladas)",
    wcag: ["2.1.1", "2.4.3"],
    reducedMotion: "reduce",
    config: scenarioConfig("transferencias"),
    async run(t) {
      const { page } = t;
      await t.ready();
      await t.closeToasts();
      // Al final de la cadena: si la app se ha quedado la tecla (preventDefault),
      // en WKWebView no llega al menú.
      await page.evaluate(() => {
        window.__keys = [];
        window.addEventListener("keydown", (e) =>
          window.__keys.push({ key: e.key, meta: e.metaKey, trusted: e.isTrusted, taken: e.defaultPrevented }),
        );
      });
      const lastKey = () => page.evaluate(() => window.__keys[window.__keys.length - 1] ?? null);
      const open = () => page.evaluate(() => !document.querySelector("#activity").classList.contains("hidden"));
      const viewMenu = () => page.evaluate(() => ({ ...window.__harness.viewMenu }));
      const fromMenu = async (id, wait = 300) => {
        await page.evaluate((id) => window.__harness.emit("menu", id), id);
        await t.wait(wait);
      };

      const button = await page.evaluate(() => {
        const b = document.querySelector("#activity-btn");
        return { keys: b.getAttribute("aria-keyshortcuts"), title: b.title, listed: document.querySelector('[data-shortcut="activity"]').textContent };
      });
      t.expect(
        "actividad-atajo-anunciado",
        button.keys === "Alt+Meta+L" && button.title.includes("⌥⌘L") && button.listed === "⌥⌘L",
        `#activity-btn: aria-keyshortcuts «${button.keys}», title «${button.title}»; en Ajustes, «${button.listed}»`,
      );

      // ⌥⌘L abre y cierra Actividad, también desde el buscador (como ⌘, y ⌘F).
      await page.focus("#table-wrap");
      await t.press("Meta+Alt+KeyL", 300);
      let key = await lastKey();
      let focus = await t.focused();
      t.expect(
        "alt-cmd-l-abre",
        (await open()) && focus.selector === "#activity-title" && key?.taken,
        `⌥⌘L: Actividad ${(await open()) ? "abierta" : "cerrada"}, el foco en ${focus.selector}, la tecla ${key?.taken ? "tomada (no llega al menú)" : "sin tomar"}`,
      );
      t.expect("menu-ocultar-actividad", (await viewMenu()).activity === "Ocultar Actividad", `el menú dice «${(await viewMenu()).activity}»`);
      await t.press("Meta+Alt+KeyL", 300);
      t.expect("alt-cmd-l-cierra", !(await open()), "⌥⌘L otra vez la cierra");
      await page.focus("#search");
      await t.press("Meta+Alt+KeyL", 300);
      t.expect("alt-cmd-l-desde-buscador", await open(), "con el foco en el buscador, ⌥⌘L también la abre");
      await t.press("Meta+Alt+KeyL", 300);
      await page.focus("#table-wrap");
      await t.press("Meta+Alt+Digit0", 300);
      t.expect("alt-cmd-0-ya-no", !(await open()), "⌥⌘0 ya no es de Actividad (en WKWebView el zoom de Tauri lo toma por «tamaño real»)");

      // ⌃⌘F es del sistema (pantalla completa, en el menú): la página no lo toma.
      await page.focus("#table-wrap");
      await t.press("Control+Meta+KeyF", 200);
      key = await lastKey();
      focus = await t.focused();
      t.expect(
        "ctrl-cmd-f-al-menu",
        !key?.taken && focus.selector !== "#search",
        `⌃⌘F: la página ${key?.taken ? "se lo queda" : "lo deja al menú"}; el foco queda en ${focus.selector}`,
      );
      await t.press("Meta+KeyF", 200);
      t.expect("cmd-f-busca", (await t.focused()).selector === "#search", "⌘F sigue llevando al buscador");
      await t.press("Escape", 150);

      // ⌘+ ⌘− ⌘0 son del script de zoom de Tauri: la página las toma para que
      // Ampliar, Reducir y Tamaño real del menú no amplíen otra vez.
      await page.focus("#table-wrap");
      const zoomKeys = [];
      for (const press of ["Meta+Equal", "Meta+Minus", "Meta+Digit0"]) {
        await t.press(press, 80);
        zoomKeys.push(await lastKey());
      }
      t.expect("zoom-teclas-tomadas", zoomKeys.every((k) => k?.taken), "⌘= ⌘− ⌘0 tomadas por la página", zoomKeys.map((k) => `${k?.key}: ${k?.taken ? "tomada" : "sin tomar"}`));

      // La barra de menús, simulada: los eventos «menu» de app_menu.rs.
      await fromMenu("toggle-activity");
      t.expect("menu-actividad-abre", (await open()) && (await viewMenu()).activity === "Ocultar Actividad", "Visualización › Mostrar Actividad la abre");
      await fromMenu("toggle-activity");
      t.expect("menu-actividad-cierra", !(await open()) && (await viewMenu()).activity === "Mostrar Actividad", "y Ocultar Actividad la cierra");
      // La tecla y, justo después, el mismo orden del menú (si un día llegara por las dos vías): una vez.
      await page.focus("#table-wrap");
      await page.keyboard.press("Meta+Alt+KeyL");
      await fromMenu("toggle-activity");
      t.expect("menu-sin-repetir", await open(), "⌥⌘L y el mismo orden del menú justo después: Actividad abierta, una sola vez");
      await t.press("Meta+Alt+KeyL", 300);

      // Ajustes… desde el menú: el foco en su título; Esc lo cierra y vuelve.
      await page.focus("#table-wrap");
      await fromMenu("settings", 400);
      focus = await t.focused();
      t.expect("menu-ajustes", focus.selector === "#settings-title", `Cúmulo › Ajustes… abre Ajustes con el foco en ${focus.selector}`);
      await fromMenu("toggle-activity");
      t.expect("menu-con-dialogo", !(await open()), "con un diálogo abierto, Mostrar Actividad no hace nada (como su tecla)");
      await t.press("Escape", 300);
      focus = await t.focused();
      t.expect("menu-ajustes-esc", focus.selector === "#table-wrap", `Esc cierra Ajustes y el foco vuelve a ${focus.selector}`);

      // La barra lateral: ancha, se oculta (pasa a cajón) y vuelve; estrecha, abre y cierra el cajón.
      const sidebar = () =>
        page.evaluate(() => ({
          docked: getComputedStyle(document.querySelector("#sidebar")).display !== "none" && !document.documentElement.classList.contains("sidebar-drawer"),
          toggle: getComputedStyle(document.querySelector("#sidebar-toggle")).display !== "none",
          drawer: document.documentElement.classList.contains("drawer-open"),
          menu: window.__harness.viewMenu.sidebar,
        }));
      await fromMenu("toggle-sidebar");
      let side = await sidebar();
      t.expect("menu-ocultar-lateral", !side.docked && side.toggle && side.menu === "Mostrar barra lateral", `a 1280, Ocultar barra lateral: ${side.docked ? "sigue" : "se va"}, botón del cajón ${side.toggle ? "a la vista" : "oculto"}; el menú dice «${side.menu}»`);
      await fromMenu("toggle-sidebar");
      side = await sidebar();
      t.expect("menu-mostrar-lateral", side.docked && !side.toggle && side.menu === "Ocultar barra lateral", `y Mostrar barra lateral la devuelve (el menú dice «${side.menu}»)`);
      await page.setViewportSize({ width: 700, height: 600 });
      await t.wait(300);
      await fromMenu("toggle-sidebar");
      side = await sidebar();
      t.expect("menu-cajon-abre", side.drawer && side.menu === "Ocultar barra lateral", `a 700 (cajón), Mostrar barra lateral lo abre: ${side.drawer}; el menú dice «${side.menu}»`);
      await fromMenu("toggle-sidebar");
      side = await sidebar();
      t.expect("menu-cajon-cierra", !side.drawer && side.menu === "Mostrar barra lateral", `y Ocultar barra lateral lo cierra (el menú dice «${side.menu}»)`);
      await page.setViewportSize({ width: 1280, height: 800 });
      await t.wait(300);

      // Ampliar desde el menú: pulsa ⌘+ para el script de zoom de Tauri (un solo nivel de zoom).
      await page.evaluate(() => (window.__keys = []));
      await fromMenu("zoom-in", 200);
      const pressed = await page.evaluate(() => window.__keys);
      t.expect(
        "menu-ampliar",
        pressed.length === 1 && pressed[0].key === "+" && pressed[0].meta && !pressed[0].trusted,
        `Visualización › Ampliar: ${pressed.map((k) => `${k.meta ? "⌘" : ""}${k.key}${k.trusted ? "" : " (de la app)"}`).join(", ") || "ninguna tecla"}`,
      );
    },
  },
  {
    name: "colores-forzados",
    title: "Colores forzados (contraste alto de Windows): foco en menús, selección y estados",
    wcag: ["1.4.11", "2.4.7", "1.4.1"],
    forcedColors: "active",
    reducedMotion: "reduce",
    async run(t) {
      const { page } = t;
      await t.ready();
      await t.closeToasts();
      await t.sidebar("Viajes");
      await t.contextMenu("Notas del viaje.docx");
      await page.keyboard.press("ArrowDown");
      const item = await t.focusIndicator();
      t.expect("menu-foco-visible", item?.visible, `elemento del menú con foco: ${item?.changed ?? 0} píxeles cambian (con outline: 0, el fondo de acento desaparece en colores forzados)`, item);
      await t.shot("forzados-menu");
      await page.keyboard.press("Escape");
      await t.row("IMG_2045.jpg").click();
      const rows = await page.evaluate(() => {
        const sel = document.querySelector("#file-list tr.selected");
        const other = document.querySelector("#file-list tr:not(.selected)");
        const A = window.__a11y;
        const bg = (el) => A.hex(A.background(el).color);
        const active = document.querySelector(".sidebar .place.active");
        const place = document.querySelector(".sidebar .place:not(.active)");
        const look = (el) => { const c = getComputedStyle(el); return `${bg(el)} ${c.borderTopStyle} ${c.outlineStyle} ${c.fontWeight}`; };
        return { row: [bg(sel), bg(other)], place: [look(active), look(place)] };
      });
      t.expect("fila-seleccionada-distinta", rows.row[0] !== rows.row[1], `fondo de la fila seleccionada ${rows.row[0]} frente a ${rows.row[1]} (si son iguales, solo la casilla marca la selección)`);
      t.expect("lugar-activo-distinto", rows.place[0].split(" ")[0] !== rows.place[1].split(" ")[0], `lugar activo de la barra lateral «${rows.place[0]}» frente a otro «${rows.place[1]}» (fondo, borde, contorno, peso)`);
      const segmented = await page.evaluate(() => {
        const toggle = document.querySelector("#music-toggle");
        toggle.classList.remove("hidden");
        const [on, off] = [toggle.querySelector("[aria-pressed=true]"), toggle.querySelector("[aria-pressed=false]")];
        const style = (el) => { const c = getComputedStyle(el); return `${c.backgroundColor}|${c.borderTopStyle}|${c.outlineStyle}|${c.fontWeight}`; };
        const r = [style(on), style(off)];
        toggle.classList.add("hidden");
        return r;
      });
      t.info("segmentado", `opción elegida ${segmented[0]} frente a ${segmented[1]} (fondo|borde|contorno|peso)`);
      await t.shot("forzados-seleccion");
    },
  },
  {
    name: "movimiento-reducido",
    title: "prefers-reduced-motion: animaciones que siguen",
    wcag: ["2.3.3 (AAA)", "2.2.2"],
    reducedMotion: "reduce",
    config: { ...scenarioConfig("transferencias") },
    async run(t) {
      const { page } = t;
      await t.ready();
      const running = () =>
        page.evaluate(() =>
          document.getAnimations().map((a) => {
            const timing = a.effect?.getComputedTiming?.() ?? {};
            const target = a.effect?.target;
            return {
              name: a.animationName ?? a.transitionProperty ?? a.constructor.name,
              target: target ? window.__a11y.selector(target) : null,
              duration: timing.duration,
              iterations: timing.iterations,
            };
          }),
        );
      await page.click("#activity-btn");
      await t.wait(100);
      const list = await running();
      const infinite = list.filter((a) => a.iterations === Infinity);
      t.expect("sin-animaciones-infinitas", infinite.length === 0, `${infinite.length} animaciones infinitas con reduce`, infinite);
      t.info("animaciones", "animaciones vivas justo tras abrir el panel", list);
      const slideshowCss = await page.evaluate(() => {
        const rules = [];
        // También las que están dentro de un @layer (src/styles/index.css).
        const walk = (list) => {
          for (const rule of list) {
            if (rule.media && /reduced-motion/.test(rule.media.mediaText)) rules.push(rule.cssText.replace(/\s+/g, " ").slice(0, 300));
            else if (rule.cssRules) walk(rule.cssRules);
          }
        };
        for (const sheet of document.styleSheets) walk(sheet.cssRules);
        return rules;
      });
      t.info("reglas-reduce", "reglas @media (prefers-reduced-motion: reduce)", slideshowCss);
    },
  },
];

/** Bordes, estados y foco frente a su fondo, en el tema de la página. */
async function runNonText(t, dark) {
  const { page } = t;
  await t.ready();
  await t.closeToasts();
  await t.sidebar("Viajes");
  await t.row("IMG_2045.jpg").click();
  const pairs = await page.evaluate(() => {
    const A = window.__a11y;
    const $ = (s) => document.querySelector(s);
    const pair = (what, fg, bg, need = 3) => ({ what, fg: A.hex(fg), bg: A.hex(bg), ratio: fg && bg ? A.contrast(fg, bg) : null, need });
    const bgOf = (s) => A.background($(s)).color;
    const border = (s) => A.over(A.parse(getComputedStyle($(s)).borderTopColor), A.background($(s).parentElement).color);
    const out = [];
    out.push(pair("borde del buscador frente a la barra", border(".search"), bgOf(".content")));
    out.push(pair("borde de los campos de texto (.text-input) frente al diálogo", A.parse(getComputedStyle($(".text-input")).borderTopColor), A.parse(getComputedStyle($(".modal-card")).backgroundColor)));
    out.push(pair("borde de un campo de Ajustes (#upload-limit)", A.parse(getComputedStyle($("#upload-limit")).borderTopColor), A.parse(getComputedStyle($(".modal-card")).backgroundColor)));
    // El fondo de una fila lo pintan sus celdas (desde la fase 3 del rediseño:
    // una fila de tabla no se puede redondear): se mide en la del nombre.
    const cellOf = (tr) => tr.querySelector(".col-name") ?? tr;
    const selected = $("#file-list tr.selected");
    const normal = $("#file-list tr:not(.selected)");
    const selectedBg = A.background(cellOf(selected)).color;
    out.push(pair("fondo de fila seleccionada frente a una normal (el estado también lo da la casilla)", selectedBg, A.background(cellOf(normal)).color));
    // El anillo de foco global: el color de la regla «:focus-visible», resuelto
    // donde se pinta (el color puede cambiar por zonas: dentro de una fila
    // seleccionada es el del texto sobre el acento). Las reglas, también las de
    // dentro de @layer y @media.
    const flat = (list) => [...list].flatMap((r) => [r, ...(r.cssRules ? flat(r.cssRules) : [])]);
    const rule = [...document.styleSheets].flatMap((sheet) => flat(sheet.cssRules)).find((r) => r.selectorText === ":focus-visible");
    const ringIn = (host) => {
      const probe = document.createElement("span");
      probe.style.outline = rule?.style.outline || "2px solid currentColor";
      host.appendChild(probe);
      const color = A.parse(getComputedStyle(probe).outlineColor);
      probe.remove();
      return color;
    };
    const ring = ringIn($(".content"));
    const ringOn = (bg, color = ring) => (color ? A.over(color, bg) : null);
    out.push(pair("anillo de foco global sobre la barra (--bg)", ringOn(bgOf(".content")), bgOf(".content")));
    out.push(pair("anillo de foco global sobre un panel (--panel)", ringOn(bgOf(".table-wrap")), bgOf(".table-wrap")));
    out.push(pair("anillo de foco global sobre una fila seleccionada", ringOn(selectedBg, ringIn(cellOf(selected))), selectedBg));
    // Segmentado: la opción pulsada frente a la otra.
    const seg = $("#music-toggle");
    seg.classList.remove("hidden");
    const on = A.background($("#music-toggle [aria-pressed=true]")).color;
    const off = A.background($("#music-toggle [aria-pressed=false]")).color;
    out.push(pair("control segmentado: fondo de la opción elegida frente a la otra", on, off));
    seg.classList.add("hidden");
    // Barras de progreso: pista frente al panel. Lo que marca dónde acaba la
    // pista es su contorno si lo tiene (accesibilidad.md M4: «un borde de 1 px
    // en las pistas»), o si no su fondo; el relleno se mide frente al interior.
    const track = document.createElement("div");
    track.className = "progress";
    const fill = document.createElement("div");
    fill.className = "progress-fill";
    track.appendChild(fill);
    $("#activity-body").appendChild(track);
    const trackStyle = getComputedStyle(track);
    const panel = A.parse(getComputedStyle($("#activity")).backgroundColor);
    const edge =
      parseFloat(trackStyle.borderTopWidth) >= 1 && trackStyle.borderTopStyle !== "none"
        ? A.over(A.parse(trackStyle.borderTopColor), A.background(track.parentElement).color)
        : A.background(track).color;
    out.push(pair("pista de una barra de progreso frente al panel", edge, panel));
    out.push(pair("relleno de una barra de progreso frente a su pista", A.background(fill).color, A.background(track).color));
    track.remove();
    out.push(pair("relleno de la cuota frente a su pista", A.parse(getComputedStyle($("#quota-fill")).backgroundColor), A.background($(".quota-bar")).color));
    out.push(pair("separador de la ruta «›» (texto)", A.foreground($(".crumb-sep") ?? $(".crumb")), A.background($(".crumb")).color, 4.5));
    return out;
  });
  for (const p of pairs) {
    if (p.ratio == null) t.info(p.what, "no medible", p);
    else t.expect(p.what, p.ratio >= p.need, `${p.fg} sobre ${p.bg}: ${p.ratio}:1 (mín. ${p.need}:1)`);
  }
}

/** axe en pantallas y estados, en el tema de la página. Devuelve y guarda los resultados. */
async function runAxeStates(t, theme, result) {
  const { page } = t;
  const out = {};
  const run = async (key, scope = null) => {
    const violations = await t.axe(scope);
    out[key] = { scope: scope ?? "document", violations };
    const nodes = violations.reduce((s, v) => s + v.count, 0);
    t.expect(`axe-${key}`, violations.length === 0, `${key}: ${violations.length} reglas, ${nodes} elementos`, violations.map((v) => `${v.id}: ${v.nodes.map((n) => `${n.target}${n.contrast ? ` ${n.contrast.fg}/${n.contrast.bg} ${n.contrast.ratio}:1` : ""}`).join("; ")}`));
  };
  await t.ready();
  await t.closeToasts();
  if (theme === "oscuro") {
    await run("raiz");
    await t.shot("oscuro-raiz");
    await t.sidebar("Viajes");
    await t.row("IMG_2045.jpg").click();
    await t.row("IMG_2047.jpg").click({ modifiers: ["Meta"] });
    await t.row("Itinerario.pdf").click({ modifiers: ["Meta"] });
    await run("carpeta-seleccion");
    await t.shot("oscuro-seleccion");
  } else {
    await t.sidebar("Viajes");
  }
  // Menú contextual con el último elemento (peligroso) enfocado con el teclado.
  await t.contextMenu("Notas del viaje.docx");
  await page.waitForSelector("#menu:not(.hidden)");
  await page.keyboard.press("ArrowDown");
  await t.wait(200);
  await run("menu-enfocado", "#menu");
  await t.shot(`${theme}-menu-enfocado`);
  // ↑ desde el primero da la vuelta al último: «Mover a la papelera».
  await page.keyboard.press("ArrowUp");
  await t.wait(200);
  await run("menu-peligroso-enfocado", "#menu");
  await page.keyboard.press("Escape");
  // La insignia con la cuenta de transferencias.
  // La barra de arriba es ahora la de herramientas (en macOS, también la de título).
  await run("barra-superior", ".toolbar");
  await page.click("#activity-btn");
  await t.wait(300);
  if (theme === "oscuro") await run("transferencias", "#activity");
  await page.click("#activity-btn");
  // Arrastrar sobre la ventana.
  await page.evaluate(() => window.__harness.emit("tauri://drag-enter", { paths: ["/Users/usuario/Pictures/IMG_9001.jpg"], position: { x: 640, y: 400 } }));
  await t.wait(300);
  await run("arrastrar", "#drop-overlay");
  await page.evaluate(() => window.__harness.emit("tauri://drag-leave", {}));
  await page.evaluate(() => document.querySelector("#drop-overlay").classList.add("hidden"));
  if (theme === "oscuro") {
    // Avisos.
    await page.click("#search");
    await page.keyboard.type("a");
    await page.keyboard.press("Enter");
    await page.waitForSelector(".toast.error");
    await page.evaluate(() => document.activeElement.blur());
    await t.wait(600);
    await run("aviso-error", "#toast-container");
    await t.closeToasts();
    for (const [key, open, scope] of [
      ["ajustes", () => t.openSettings(), "#settings-modal"],
      ["nueva-carpeta", () => t.newFolder(), "#folder-modal"],
    ]) {
      await open();
      await t.wait(300);
      await run(key, scope);
      if (key === "ajustes") await t.shot("oscuro-ajustes");
      await page.keyboard.press("Escape");
    }
    // Papelera y Enlaces son vistas: su contenido.
    await t.sidebar("Papelera");
    await page.waitForSelector("#file-list .trash-row");
    await run("papelera", "#content");
    await page.keyboard.press("Escape");
    await t.sidebar("Enlaces compartidos");
    await page.waitForSelector("#file-list .share-row");
    await run("enlaces", "#content");
    await page.keyboard.press("Escape");
    await t.sidebar("Viajes");
    await t.contextMenu("Lisboa 2024");
    await page.locator("#menu .menu-item", { hasText: "Compartir enlace…" }).click();
    await page.waitForSelector("#share-modal:not(.hidden)");
    await t.settle();
    await run("compartir", "#share-modal");
    await page.keyboard.press("Escape");
    await page.click("#upload-btn");
    await page.locator("#menu .menu-item", { hasText: "Desde Fotos…" }).click();
    await page.waitForSelector("#photos-list .photos-row");
    await t.settle();
    await run("fotos", "#photos-modal");
    await page.keyboard.press("Escape");
    await t.sidebar("Música");
    await page.click("#play-music-btn");
    await page.waitForSelector("#player:not(.hidden)");
    await t.wait(400);
    await run("reproductor");
    await t.sidebar("Momentos");
    await run("momentos");
    if (result) {
      const screens = {};
      for (const [key, value] of Object.entries(out)) screens[key] = { title: key, ...value };
      result.axeDark = screens;
    }
  }
}

// ---------- Principal ----------

async function main() {
  if (args.list) {
    for (const c of checks) console.log(`${c.name}  ${c.title}`);
    return;
  }
  const selected = args.only ? checks.filter((c) => args.only.some((w) => c.name === w || c.name.includes(w))) : checks;
  if (!selected.length) throw new Error("Ninguna comprobación coincide. Usa --list.");
  if (args.build) {
    console.log("Compilando el front (npm run build)…");
    const r = spawnSync("npm", ["run", "build"], { cwd: REPO, stdio: "inherit" });
    if (r.status !== 0) throw new Error("npm run build falló");
  } else if (!existsSync(join(REPO, "dist", "index.html"))) throw new Error("No hay dist/: quita --no-build");
  const server = await startServer();
  const browser = await chromium.launch({ channel: "chrome", headless: !args.headed, args: ["--autoplay-policy=no-user-gesture-required"] });
  const previous = existsSync(OUT) && args.only ? JSON.parse(readFileSync(OUT, "utf8")).checks ?? {} : {};
  const results = { ...previous };
  let axeDark = null;
  try {
    for (const check of selected) {
      console.log(`\n${check.name} — ${check.title}`);
      const result = { title: check.title, wcag: check.wcag, theme: check.dark ? "oscuro" : "claro", items: [], shots: [], error: null };
      const { context, page, cdp } = await openPage(browser, check);
      const errors = [];
      page.on("pageerror", (e) => errors.push(e.message));
      try {
        const t = makeHelpers(page, cdp, check, result);
        await check.run(t, result);
      } catch (error) {
        result.error = error.message.split("\n")[0];
        console.error(`  ERROR ${result.error}`);
        try {
          mkdirSync(SHOTS, { recursive: true });
          await page.screenshot({ path: join(SHOTS, `ERROR-${check.name}.png`) });
        } catch {
          // sin captura
        }
      } finally {
        await context.close();
      }
      if (errors.length) result.pageErrors = errors;
      if (result.axeDark) {
        axeDark = result.axeDark;
        delete result.axeDark;
      }
      results[check.name] = result;
    }
  } finally {
    await browser.close();
    server?.kill();
  }
  const chrome = browser.version();
  const summary = Object.fromEntries(
    Object.entries(results).map(([name, r]) => [name, { ok: r.items.filter((i) => i.ok === true).length, fallos: r.items.filter((i) => i.ok === false).length, error: r.error }]),
  );
  const generated = new Date().toISOString().slice(0, 16).replace("T", " ");
  mkdirSync(DIAG, { recursive: true });
  writeFileSync(OUT, `${JSON.stringify({ generated, chrome, note: "Afirmaciones de accesibilidad (ok: true/false; null = dato medido). Ver scripts/ui-harness/README.md.", summary, checks: results }, null, 2)}\n`);
  if (axeDark) {
    writeFileSync(
      AXE_DARK_OUT,
      `${JSON.stringify({ generated, tool: "axe-core", tags: AXE_TAGS, note: "Modo oscuro (prefers-color-scheme: dark), 1280×800, datos sintéticos. Mismo formato reducido que a11y.json.", screens: axeDark }, null, 2)}\n`,
    );
  }
  const fails = Object.values(summary).reduce((s, x) => s + x.fallos, 0);
  const errs = Object.values(summary).filter((x) => x.error).length;
  console.log(`\n${relative(REPO, OUT)}: ${fails} fallos${errs ? `, ${errs} comprobaciones con error` : ""}`);
  const regressions = args.baseline ? compareWithBaseline(results, selected) : 0;
  if (errs || regressions || (args.strict && fails)) process.exitCode = 1;
}

/**
 * Lo que pasaba en la base (`ok: true`) y ahora falla o ya no se comprueba, y lo
 * que fallaba y ahora pasa. Solo las comprobaciones de esta ejecución; los datos
 * medidos (`ok: null`) no cuentan.
 */
function compareWithBaseline(results, selected) {
  const base = JSON.parse(readFileSync(args.baseline, "utf8")).checks ?? {};
  const worse = [];
  const better = [];
  for (const check of selected) {
    const before = base[check.name];
    const now = results[check.name];
    if (!before) continue;
    if (now.error && !before.error) worse.push(`${check.name}: error al ejecutarse (${now.error})`);
    for (const item of before.items) {
      const current = now.items.find((i) => i.id === item.id);
      if (item.ok === true && current?.ok !== true) {
        worse.push(`${check.name} › ${item.id}: ${current ? `falla («${current.text}»)` : "ya no se comprueba"}`);
      } else if (item.ok === false && current?.ok === true) {
        better.push(`${check.name} › ${item.id}: pasa («${current.text}»)`);
      }
    }
  }
  const shown = relative(REPO, args.baseline);
  console.log(`\nFrente a ${shown.startsWith("..") ? args.baseline : shown}: ${worse.length} empeoran, ${better.length} mejoran.`);
  for (const line of worse) console.log(`  ✗ ${line}`);
  for (const line of better) console.log(`  ✓ ${line}`);
  return worse.length;
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
