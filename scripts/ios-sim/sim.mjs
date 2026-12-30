#!/usr/bin/env node
// La pasada de la app del iPhone en el simulador (README.md).
//
//   node scripts/ios-sim/sim.mjs <orden> [lo que lleve]

import { spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, openSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { answers, ask, common, makeConfig, makeOriginals, O2, run, SESSION, startServers, stopServers } from "./shared.mjs";
import { APP, DEVICE, HERE, REPO, WORK } from "./where.mjs";

const BUILT = join(REPO, "src-tauri", "gen", "apple", "build", "arm64-sim", "Cúmulo.app");
const PRODUCT = join(WORK, "Cumulo.app");

const simctl = (...args) => run("xcrun", ["simctl", ...args]);

/** El identificador del iPhone de las pruebas. */
function device() {
  const all = Object.values(JSON.parse(simctl("list", "devices", "available", "-j")).devices).flat();
  const found = all.find((one) => one.udid === DEVICE || one.name === DEVICE);
  if (!found) throw new Error(`No hay ningún «${DEVICE}» en el simulador (CUMULO_SIM_DEVICE).`);
  return found;
}

const orders = {
  ...common,

  /** Compila la app de pruebas (depuración, arm64) y la deja en WORK. */
  async build() {
    const config = await makeConfig();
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
    const { udid, state } = device();
    if (state !== "Booted") simctl("boot", udid);
    simctl("bootstatus", udid, "-b");
    await startServers();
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
        writeFileSync(auth, SESSION);
      }
      env.SIMCTL_CHILD_O2CLOUD_TEST_SERVER = O2;
      env.SIMCTL_CHILD_O2CLOUD_TEST_DIR = dir;
    }
    const out = openSync(join(WORK, "console.log"), "w");
    spawn("xcrun", ["simctl", "launch", "--console-pty", udid, APP], { detached: true, stdio: ["ignore", out, out], env }).unref();
    await answers();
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

  /** Llena la fototeca y «En mi iPhone» con lo que se va a subir. */
  originals() {
    const { udid } = device();
    const { photos, files } = makeOriginals();
    simctl("addmedia", udid, ...photos);
    const groups = simctl("get_app_container", udid, "com.apple.DocumentsApp", "groups");
    const local = /group\.com\.apple\.FileProvider\.LocalStorage\t(.+)/.exec(groups)?.[1];
    if (!local) throw new Error("No encuentro «En mi iPhone»: abre Archivos una vez en el simulador.");
    const storage = join(local, "File Provider Storage");
    mkdirSync(storage, { recursive: true });
    for (const path of files) cpSync(path, join(storage, path.split("/").pop()), { preserveTimestamps: true });
    console.log(`${photos.length} en Fotos y ${files.length} en Archivos.`);
  },

  /** El permiso de Fotos: `all`, `no` o `ask` (sin decidir). iOS cierra la app. */
  access(what) {
    simctl("privacy", device().udid, { all: "grant", no: "revoke", ask: "reset" }[what], "photos", APP);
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
    stopServers();
    spawnSync("xcrun", ["simctl", "shutdown", device().udid]);
  },
};

const [order, ...rest] = process.argv.slice(2);
if (!orders[order]) {
  console.error(`sim.mjs ${Object.keys(orders).join(" | ")}`);
  process.exit(2);
}
await orders[order](...rest);
