#!/usr/bin/env node
// La pasada de la app de Android en el emulador (README.md). La página, los
// servidores y los archivos de muestra son los de la del iPhone (ios-sim).
//
//   node scripts/android-sim/sim.mjs <orden> [lo que lleve]

import { spawn, spawnSync } from "node:child_process";
import { copyFileSync, openSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";

// Aparte de los del iPhone: las dos pasadas pueden ir a la vez.
process.env.CUMULO_SIM_DIR ??= "/tmp/cumulo-android-sim";
process.env.CUMULO_SIM_PORT ??= "8797";
const { answers, ask, common, makeConfig, makeOriginals, O2, run, SESSION, startServers, stopServers } = await import("../ios-sim/shared.mjs");
const { APP, DRIVER_PORT, O2_PORT, REPO, WORK } = await import("../ios-sim/where.mjs");

const SDK = process.env.ANDROID_HOME ?? join(homedir(), "Library", "Android", "sdk");
/** El emulador de las pruebas y el puerto por el que se le habla. */
const AVD = process.env.CUMULO_AVD ?? "cumulo";
const PORT = Number(process.env.CUMULO_AVD_PORT ?? 5580);
const SERIAL = `emulator-${PORT}`;
const APK = join(WORK, "Cumulo.apk");
const built = (kind) => join(REPO, `src-tauri/gen/android/app/build/outputs/apk/universal/${kind}/app-universal-${kind}.apk`);

const adb = (...args) => run(join(SDK, "platform-tools", "adb"), ["-s", SERIAL, ...args], { maxBuffer: 1 << 28 });
const shell = (...args) => adb("shell", ...args).trim();
const quoted = (text) => `'${text.replaceAll("'", "'\\''")}'`;
/** En la carpeta de datos de la app. */
function inside(command) {
  try {
    return shell("run-as", APP, "sh", "-c", quoted(command));
  } catch (error) {
    if (!String(error.stderr).includes("not debuggable")) throw error;
  }
  // La de publicar no deja: como administrador, que en este Android se puede.
  adb("root");
  adb("wait-for-device");
  const uid = /(?:userId|appId)=(\d+)/.exec(shell("dumpsys", "package", APP))[1];
  const said = shell("su", uid, "sh", "-c", quoted(`cd /data/data/${APP} && ${command}`));
  shell("restorecon", "-R", `/data/data/${APP}`);
  return said;
}
/** Deja `text` en `path`, dentro de esa carpeta. */
const leave = (path, text) => {
  const sent = join(WORK, "sent");
  writeFileSync(sent, text);
  adb("push", sent, "/data/local/tmp/cumulo-sent");
  shell("chmod", "644", "/data/local/tmp/cumulo-sent");
  inside(`mkdir -p "$(dirname ${path})" && cat /data/local/tmp/cumulo-sent > ${path}`);
};

const running = () => spawnSync(join(SDK, "platform-tools", "adb"), ["-s", SERIAL, "get-state"], { encoding: "utf8" }).stdout?.trim() === "device";

/** Lo que hay en pantalla, de cualquier app: sus textos y dónde están. */
function screen() {
  shell("uiautomator", "dump", "/data/local/tmp/ui.xml");
  const xml = shell("cat", "/data/local/tmp/ui.xml");
  return [...xml.matchAll(/<node ([^>]*)>/g)].map(([, all]) => {
    const of = (name) => new RegExp(`(?:^| )${name}="([^"]*)"`).exec(all)?.[1] ?? "";
    const [x1, y1, x2, y2] = of("bounds").match(/\d+/g).map(Number);
    return { text: of("text") || of("content-desc"), id: of("resource-id"), at: [(x1 + x2) >> 1, (y1 + y2) >> 1] };
  });
}

const orders = {
  ...common,

  /** Compila la app de pruebas (arm64) y la deja en WORK. `build release`:
   * recortada y optimizada como la que se publica, contra el mismo O2 de
   * mentira. Es donde se ve si se ha recortado algo que hacía falta. */
  async build(kind = "debug") {
    const config = await makeConfig();
    const log = join(WORK, "build.log");
    // Gradle rellena el de antes, y crece otro tanto cada vez.
    rmSync(built(kind), { force: true });
    const out = openSync(log, "w");
    const { status } = spawnSync("npx", ["tauri", "android", "build", ...(kind === "debug" ? ["--debug"] : []), "--apk", "--target", "aarch64", "--ci", "--config", config], {
      cwd: REPO,
      // De la de publicar, lo que hace falta para probarla (build.gradle.kts).
      env: kind === "debug" ? process.env : { ...process.env, CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS: "true", ORG_GRADLE_PROJECT_cumuloTried: "true" },
      stdio: ["ignore", out, out],
    });
    if (status !== 0) throw new Error(`No ha compilado: ${log}`);
    copyFileSync(built(kind), APK);
    console.log(APK);
  },

  /** Enciende el emulador (sin ventana) y los servidores, y deja instalada la app. */
  async up() {
    await startServers();
    if (!running()) {
      const out = openSync(join(WORK, "emulator.log"), "w");
      spawn(join(SDK, "emulator", "emulator"), ["-avd", AVD, "-port", String(PORT), ..."-no-window -no-audio -no-boot-anim -no-snapshot".split(" ")], {
        detached: true,
        stdio: ["ignore", out, out],
      }).unref();
    }
    for (let i = 0; i < 180; i++) {
      if (running() && shell("getprop", "sys.boot_completed") === "1") break;
      await wait(1000);
    }
    orders.install();
  },

  install() {
    // El 127.0.0.1 del teléfono, para esos puertos, es el del Mac.
    for (const port of [DRIVER_PORT, O2_PORT]) adb("reverse", `tcp:${port}`, `tcp:${port}`);
    adb("install", "-r", APK);
    console.log(`Instalada en ${SERIAL}.`);
  },

  /** Cierra la app y la abre: `open real [fuera]` contra el O2 de mentira
   * (`fuera`: sin sesión) u `open mock [{config}]` con el IPC simulado. */
  async open(mode = "real", option = "") {
    shell("am", "force-stop", APP);
    await ask("/boot", { mode, config: mode === "mock" && option ? JSON.parse(option) : {} });
    if (mode === "real") {
      const dir = `/data/data/${APP}/files/o2`;
      const auth = "files/o2/config/o2cli/auth.json";
      leave("files/test.env", `O2CLOUD_TEST_SERVER=${O2}\nO2CLOUD_TEST_DIR=${dir}\n`);
      if (option === "fuera") inside(`rm -rf files/o2 app_webview/Default/Cookies* "app_webview/Default/Local Storage"`);
      else if (inside(`[ -f ${auth} ] || echo no`)) leave(auth, SESSION);
    }
    shell("am", "start", "-W", "-n", `${APP}/.MainActivity`);
    await answers();
  },

  /** Lo que ha dicho la app desde que se encendió: `log [líneas]`. */
  log(lines = "80") {
    const pid = shell("pidof", APP);
    console.log(shell("logcat", "-d", "-t", lines, `--pid=${pid}`));
  },

  shot(name) {
    const path = join(WORK, "shots", `${name}.png`);
    writeFileSync(path, run(join(SDK, "platform-tools", "adb"), ["-s", SERIAL, "exec-out", "screencap", "-p"], { encoding: "buffer", maxBuffer: 1 << 28 }));
    console.log(path);
  },

  /** Los textos que hay en pantalla, también de Android y de otras apps. */
  screen() {
    console.log(screen().filter((one) => one.text).map((one) => `${one.text}  ${one.at.join(",")}`).join("\n"));
  },

  /** Toques de verdad, uno por línea: `touch Texto` (o `touch x,y`, en
   * píxeles), `long Texto`, `swipe x,y x,y [ms]`, `type texto`, `key BACK`,
   * `wait 2`, `shot nombre`. */
  async touch(steps) {
    const place = async (what) => {
      const point = /^(\d+),(\d+)$/.exec(what);
      if (point) return [point[1], point[2]];
      // La página tarda en contar sus textos, la primera vez que se le piden.
      for (let i = 0; i < 4; i++, await wait(700)) {
        const all = screen();
        const found = all.find((one) => one.text === what) ?? all.find((one) => one.text.startsWith(what) || one.id.endsWith(`/${what}`));
        if (found) return found.at.map(String);
      }
      throw new Error(`No está en pantalla: ${what}`);
    };
    for (const step of steps.split("\n").map((line) => line.trim()).filter(Boolean)) {
      const [, order, rest] = /^(\S+)\s*(.*)$/.exec(step);
      if (order === "touch") shell("input", "tap", ...(await place(rest)));
      else if (order === "long") {
        const at = await place(rest);
        shell("input", "swipe", ...at, ...at, "800");
      } else if (order === "swipe") {
        const [from, to, ms = "250"] = rest.split(" ");
        shell("input", "swipe", ...from.split(","), ...to.split(","), ms);
      } else if (order === "type") shell("input", "text", quoted(rest.replaceAll(" ", "%s")));
      else if (order === "key") shell("input", "keyevent", `KEYCODE_${rest}`);
      else if (order === "wait") await wait(Number(rest) * 1000);
      else if (order === "shot") orders.shot(rest);
      else throw new Error(`No sé hacer «${order}»`);
      if (order !== "wait") await wait(500);
    }
  },

  /** Llena la galería y Descargas con lo que se va a subir. */
  originals() {
    const { photos, files } = makeOriginals();
    // La Live Photo es cosa del iPhone: aquí, su foto sola.
    const camera = photos.filter((path) => basename(path) !== "MUESTRA_0005.MOV");
    shell("mkdir", "-p", "/sdcard/DCIM/Camera", "/sdcard/Download");
    for (const path of camera) adb("push", path, `/sdcard/DCIM/Camera/${basename(path)}`);
    for (const path of files) adb("push", path, `/sdcard/Download/${basename(path)}`);
    // Lo que deja otra app, que la copia automática no toca.
    shell("mkdir", "-p", "/sdcard/Pictures/Chats");
    adb("push", photos[0], "/sdcard/Pictures/Chats/recibida.jpg");
    shell("content", "call", "--uri", "content://media", "--method", "scan_volume", "--arg", "external_primary");
    console.log(`${camera.length} en la cámara, 1 de otra app y ${files.length} en Descargas.`);
  },

  /** Quita de la galería y de Descargas lo que puso `originals`. */
  clear() {
    shell("rm", "-rf", "/sdcard/DCIM/Camera", "/sdcard/Pictures/Chats", "/sdcard/Download/*");
    shell("content", "call", "--uri", "content://media", "--method", "scan_volume", "--arg", "external_primary");
  },

  /** El permiso de las fotos: `all`, `no` o `ask` (sin decidir). */
  access(what) {
    const all = ["READ_MEDIA_IMAGES", "READ_MEDIA_VIDEO", "READ_MEDIA_VISUAL_USER_SELECTED", "ACCESS_MEDIA_LOCATION"];
    for (const one of all) {
      shell("pm", what === "all" ? "grant" : "revoke", APP, `android.permission.${one}`);
      if (what === "ask") shell("pm", "clear-permission-flags", APP, `android.permission.${one}`, "user-set", "user-fixed");
    }
    if (what === "ask") inside("rm -f shared_prefs/photos.xml");
  },

  /** Lo que la app tiene en marcha y los avisos que enseña. */
  services() {
    console.log(shell("dumpsys", "activity", "services", APP).match(/ServiceRecord\{[^}]*\}|isForeground=\S+|types=\S+/g)?.join("\n") ?? "Ningún servicio.");
    const notices = shell("dumpsys", "notification", "--noredact").split("NotificationRecord(").filter((one) => one.includes(`pkg=${APP}`));
    for (const one of notices) console.log((one.match(/android\.(?:title|text|progress)=[^\n]*/g) ?? []).join(" · "));
  },

  /** Los mandos de música que ve Android. */
  controls() {
    const all = shell("dumpsys", "media_session").split(/\n(?=\s+\S+ es\.dabi)/).filter((one) => one.includes(APP));
    console.log(all.join("\n").match(/state=PlaybackState[^\n]*|metadata:[^\n]*|active=\S+/g)?.join("\n") ?? "Ninguno.");
  },

  /** Para los servidores y apaga el emulador. */
  down() {
    stopServers();
    if (running()) adb("emu", "kill");
  },
};

const [order, ...rest] = process.argv.slice(2);
if (!orders[order]) {
  console.error(`sim.mjs ${Object.keys(orders).join(" | ")}`);
  process.exit(2);
}
await orders[order](...rest);
