#!/usr/bin/env node
// La pasada de la app del iPhone en el simulador (README.md).
//
//   node scripts/ios-sim/sim.mjs <orden> [lo que lleve]

import { execFileSync, spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";

import { APP, DEVICE, DRIVER_PORT, HERE, O2_PORT, REPO, WORK } from "./where.mjs";

const DRIVER = `http://127.0.0.1:${DRIVER_PORT}`;
const O2 = `http://127.0.0.1:${O2_PORT}`;
const HARNESS = join(REPO, "scripts", "ui-harness");
const BUILT = join(REPO, "src-tauri", "gen", "apple", "build", "arm64-sim", "Cúmulo.app");
const PRODUCT = join(WORK, "Cumulo.app");

const run = (command, args, options = {}) => execFileSync(command, args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], ...options });
const simctl = (...args) => run("xcrun", ["simctl", ...args]);

/** El identificador del iPhone de las pruebas. */
function device() {
  const all = Object.values(JSON.parse(simctl("list", "devices", "available", "-j")).devices).flat();
  const found = all.find((one) => one.udid === DEVICE || one.name === DEVICE);
  if (!found) throw new Error(`No hay ningún «${DEVICE}» en el simulador (CUMULO_SIM_DEVICE).`);
  return found;
}

const ask = async (path, body) => {
  const answer = await fetch(DRIVER + path, body === undefined ? {} : { method: "POST", body: typeof body === "string" ? body : JSON.stringify(body) });
  return answer.json();
};

/** Los archivos de muestra: nada con sonido, que sale por los altavoces del Mac. */
function makeMedia() {
  const dir = join(WORK, "media");
  if (existsSync(join(dir, "carta.docx"))) return;
  mkdirSync(dir, { recursive: true });
  const ffmpeg = (...args) => run("ffmpeg", ["-loglevel", "error", "-y", ...args]);
  ffmpeg("-f", "lavfi", "-i", "testsrc2=size=1440x1080:rate=1", "-frames:v", "1", join(dir, "foto.jpg"));
  ffmpeg("-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo", "-t", "45", "-c:a", "aac", "-b:a", "96k", join(dir, "audio.m4a"));
  ffmpeg(
    ..."-f lavfi -i testsrc2=size=1280x720:rate=30 -f lavfi -i anullsrc=r=44100:cl=stereo -t 8 -c:v libx264 -pix_fmt yuv420p".split(" "),
    ..."-c:a aac -movflags +faststart".split(" "),
    join(dir, "video.mp4"),
  );
  writeFileSync(join(dir, "raiz.txt"), "Hola desde la raíz.\n");
  const text = join(dir, "carta.txt");
  writeFileSync(text, "Una carta inventada, para Quick Look.\n");
  run("textutil", ["-convert", "docx", text, "-output", join(dir, "carta.docx")]);
  writeFileSync(join(dir, "apuntes.pdf"), pdf(["Pagina uno", "Pagina dos", "Pagina tres"]));
}

/** Un PDF mínimo, con una página por texto. */
function pdf(pages) {
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    `<< /Type /Pages /Kids [${pages.map((_, i) => `${4 + i * 2} 0 R`).join(" ")}] /Count ${pages.length} >>`,
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  pages.forEach((text, i) => {
    const stream = `BT /F1 48 Tf 80 700 Td (${text}) Tj ET`;
    objects.push(
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents ${5 + i * 2} 0 R >>`,
      `<< /Length ${stream.length} >>\nstream\n${stream}\nendstream`,
    );
  });
  let out = "%PDF-1.4\n";
  const offsets = objects.map((body, i) => {
    const at = out.length;
    out += `${i + 1} 0 obj\n${body}\nendobj\n`;
    return at;
  });
  const xref = out.length;
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n${offsets.map((at) => `${String(at).padStart(10, "0")} 00000 n \n`).join("")}`;
  return `${out}trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF`;
}

/** La interfaz, más el control y el IPC simulado del arnés, que se eligen al
 * abrir la app (`open real` u `open mock`): una compilación vale para los dos. */
async function makeDist() {
  const out = join(WORK, "dist");
  run("npx", ["tsc", "-p", "src-ios"], { cwd: REPO });
  run("npx", ["vite", "build", "--config", "vite.ios.config.ts", "--outDir", out, "--emptyOutDir"], { cwd: REPO });
  // El `__TAURI_INTERNALS__` de la app no se puede sustituir: la interfaz usa otro nombre.
  const renamed = (text) =>
    text.replaceAll("__TAURI_INTERNALS__", "__CUMULO_IPC__").replaceAll("__TAURI_EVENT_PLUGIN_INTERNALS__", "__CUMULO_EVENTS__");
  for (const name of readdirSync(join(out, "assets")).filter((one) => one.endsWith(".js"))) {
    const path = join(out, "assets", name);
    writeFileSync(path, renamed(readFileSync(path, "utf8")));
  }
  const { buildFixture } = await import(join(HARNESS, "fixture.mjs"));
  const swap = (text, from, to) => {
    if (!text.includes(from)) throw new Error(`mock-tauri.js ya no lleva ${from}`);
    return text.replace(from, to);
  };
  let mock = renamed(readFileSync(join(HARNESS, "mock-tauri.js"), "utf8"));
  mock = swap(mock, "`https://media.harness.invalid/stream/${id}.wav`", `\`${DRIVER}/media/audio.m4a?id=\${id}\``);
  mock = swap(mock, "`https://media.harness.invalid/video/${id}.wav`", `\`${DRIVER}/media/video.mp4?id=\${id}\``);
  writeFileSync(
    join(out, "sim.js"),
    `(() => {
  const request = new XMLHttpRequest();
  request.open("GET", "${DRIVER}/boot", false);
  let boot = { mode: "real" };
  try { request.send(); boot = JSON.parse(request.responseText); } catch {}
  window.__SIM__ = { ...boot, driver: "${DRIVER}" };
  if (boot.mode === "mock") {
    window.__HARNESS_FIXTURE__ = ${JSON.stringify(buildFixture())};
    window.__HARNESS_CONFIG__ = boot.config ?? {};
    ${readFileSync(join(HARNESS, "stable.js"), "utf8")}
    ;${mock}
  } else {
    window.__CUMULO_IPC__ = window.__TAURI_INTERNALS__;
    window.__CUMULO_EVENTS__ = window.__TAURI_EVENT_PLUGIN_INTERNALS__;
  }
  ;${readFileSync(join(HERE, "driver.js"), "utf8")}
})();`,
  );
  const page = join(out, "index.html");
  const html = readFileSync(page, "utf8");
  if (!html.includes('<script type="module"')) throw new Error("index.html ya no es como era");
  writeFileSync(page, html.replace('<script type="module"', '<script src="/sim.js"></script>\n    <script type="module"'));
  return out;
}

const orders = {
  /** Compila la app de pruebas (depuración, arm64) y la deja en WORK. */
  async build() {
    mkdirSync(WORK, { recursive: true });
    const dist = await makeDist();
    const real = JSON.parse(readFileSync(join(REPO, "src-tauri", "tauri.conf.json"), "utf8")).app.security.csp;
    const csp = real
      .replace("connect-src 'self'", `script-src 'self' 'unsafe-eval'; connect-src 'self' ${DRIVER}`)
      .replace("img-src 'self'", `img-src 'self' ${O2}`)
      .replace("media-src 'self'", `media-src 'self' ${DRIVER} ${O2}`);
    const config = join(WORK, "tauri.sim.json");
    writeFileSync(config, JSON.stringify({ build: { beforeBuildCommand: "", frontendDist: dist }, app: { security: { csp } } }, null, 2));
    const log = join(WORK, "build.log");
    const out = openSync(log, "w");
    const built = spawnSync("npx", ["tauri", "ios", "build", "--debug", "--target", "aarch64-sim", "--ci", "--config", config], {
      cwd: REPO,
      stdio: ["ignore", out, out],
    });
    if (built.status !== 0) throw new Error(`No ha compilado: ${log}`);
    rmSync(PRODUCT, { recursive: true, force: true });
    cpSync(BUILT, PRODUCT, { recursive: true });
    // Hablar por http con 127.0.0.1: solo esta copia.
    const plist = (command) => run("/usr/libexec/PlistBuddy", ["-c", command, join(PRODUCT, "Info.plist")]);
    plist("Add :NSAppTransportSecurity dict");
    plist("Add :NSAppTransportSecurity:NSAllowsLocalNetworking bool true");
    run("codesign", ["-f", "-s", "-", PRODUCT]);
    console.log(PRODUCT);
  },

  /** Enciende el iPhone (sin ventana) y los servidores, y deja instalada la app. */
  async up() {
    mkdirSync(join(WORK, "shots"), { recursive: true });
    makeMedia();
    const { udid, state } = device();
    if (state !== "Booted") simctl("boot", udid);
    simctl("bootstatus", udid, "-b");
    if (await ask("/boot").catch(() => null)) console.log("Los servidores ya estaban en marcha.");
    else {
      const out = openSync(join(WORK, "servers.log"), "a");
      const servers = spawn(process.execPath, [join(HERE, "servers.mjs")], { detached: true, stdio: ["ignore", out, out] });
      servers.unref();
      writeFileSync(join(WORK, "servers.pid"), String(servers.pid));
      for (let i = 0; i < 20 && !(await ask("/boot").catch(() => null)); i++) await wait(150);
      await ask("/boot");
    }
    orders.install();
  },

  install() {
    simctl("install", device().udid, PRODUCT);
    console.log(`Instalada en ${device().name}.`);
  },

  /** Cierra la app y la abre: `open real [fuera]` contra el O2 de mentira
   * (`fuera`: sin sesión) u `open mock [{config}]` con el IPC simulado. */
  async open(mode = "real", option = "") {
    const { udid } = device();
    spawnSync("xcrun", ["simctl", "terminate", udid, APP]);
    await ask("/boot", { mode, config: mode === "mock" && option ? JSON.parse(option) : {} });
    const env = { ...process.env };
    if (mode === "real") {
      const dir = join(WORK, "o2");
      const auth = join(dir, "config", "o2cli", "auth.json");
      if (option === "fuera") rmSync(dir, { recursive: true, force: true });
      else if (!existsSync(auth)) {
        mkdirSync(join(auth, ".."), { recursive: true });
        const session = { validationkey: "clave-de-prueba", jsessionid: "sesion-de-prueba", platform: "web", msisdn: "600000000", device_id: "prueba", logged_in_at: 1_700_000_000 };
        writeFileSync(auth, JSON.stringify(session));
      }
      env.SIMCTL_CHILD_O2CLOUD_TEST_SERVER = O2;
      env.SIMCTL_CHILD_O2CLOUD_TEST_DIR = dir;
    }
    const out = openSync(join(WORK, "console.log"), "w");
    spawn("xcrun", ["simctl", "launch", "--console-pty", udid, APP], { detached: true, stdio: ["ignore", out, out], env }).unref();
    for (let i = 0; i < 20; i++) {
      await wait(500);
      if (await Promise.race([ask("/run", "return !!document.querySelector('#app')?.childElementCount"), wait(1500)]).catch(() => false)) return;
    }
    throw new Error("La app no contesta.");
  },

  /** Ejecuta JavaScript en la página (con las ayudas de driver.js). */
  async js(code) {
    console.log(JSON.stringify(await ask("/run", code), null, 1));
  },

  /** Cambia cómo se porta el O2 de mentira: `control '{"offline":true}'`. */
  async control(change = "") {
    console.log(JSON.stringify(await ask("/control", change || undefined)));
  },

  shot(name) {
    const path = join(WORK, "shots", `${name}.png`);
    simctl("io", device().udid, "screenshot", path);
    console.log(path);
  },

  /** Toques de verdad (touch/Steps/Steps.swift): un paso por línea. */
  touch(steps) {
    const project = join(WORK, "touch");
    cpSync(join(HERE, "touch"), project, { recursive: true });
    if (!existsSync(join(project, "CumuloTouch.xcodeproj"))) run("xcodegen", ["generate", "--quiet"], { cwd: project });
    writeFileSync(join(WORK, "steps.txt"), steps);
    rmSync(join(WORK, "steps.log"), { force: true });
    const out = openSync(join(WORK, "touch.log"), "w");
    const done = spawnSync(
      "xcodebuild",
      [..."test -project CumuloTouch.xcodeproj -scheme Steps -derivedDataPath build -destination".split(" "), `platform=iOS Simulator,id=${device().udid}`],
      { cwd: project, stdio: ["ignore", out, out], env: { ...process.env, TEST_RUNNER_CUMULO_SIM_DIR: WORK } },
    );
    if (existsSync(join(WORK, "steps.log"))) console.log(readFileSync(join(WORK, "steps.log"), "utf8").trimEnd());
    if (done.status !== 0) {
      const why = readFileSync(join(WORK, "touch.log"), "utf8").split("\n").filter((line) => /error:/.test(line));
      console.error([...new Set(why)].slice(0, 6).join("\n") || `Ha fallado: ${join(WORK, "touch.log")}`);
      process.exitCode = 1;
    }
  },

  /** Los mandos de música que iOS ha recibido de la página en los últimos
   * minutos: el bloqueo del simulador no los pinta. */
  controls(minutes = "3") {
    const said = 'process == "mediaremoted" AND eventMessage CONTAINS "supportedCommands to"';
    const log = simctl("spawn", device().udid, "log", "show", "--last", `${minutes}m`, "--predicate", said);
    for (const one of log.split(/(?=^\d{4}-\d\d-\d\d )/m).filter((text) => text.includes("MRCommandInfo"))) {
      console.log(one.slice(11, 19), [...one.matchAll(/MRCommandInfo: \w+, (\w+)/g)].map((found) => found[1]).join(" "));
    }
  },

  /** Para los servidores y apaga el iPhone. */
  down() {
    const pid = Number(existsSync(join(WORK, "servers.pid")) && readFileSync(join(WORK, "servers.pid"), "utf8"));
    if (pid) {
      try {
        process.kill(pid);
      } catch {
        // Ya no estaba.
      }
      rmSync(join(WORK, "servers.pid"));
    }
    spawnSync("xcrun", ["simctl", "shutdown", device().udid]);
  },
};

const [order, ...rest] = process.argv.slice(2);
if (!orders[order]) {
  console.error(`sim.mjs ${Object.keys(orders).join(" | ")}`);
  process.exit(2);
}
await orders[order](...rest);
