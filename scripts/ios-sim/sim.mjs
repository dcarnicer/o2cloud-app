#!/usr/bin/env node
// La pasada de la app del iPhone en el simulador (README.md).
//
//   node scripts/ios-sim/sim.mjs <orden> [lo que lleve]

import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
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
  if (existsSync(join(dir, "directo.mp3"))) return;
  mkdirSync(dir, { recursive: true });
  const ffmpeg = (...args) => run("ffmpeg", ["-loglevel", "error", "-y", ...args]);
  ffmpeg("-f", "lavfi", "-i", "testsrc2=size=1440x1080:rate=1", "-frames:v", "1", join(dir, "foto.jpg"));
  ffmpeg("-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo", "-t", "45", "-c:a", "aac", "-b:a", "96k", join(dir, "audio.m4a"));
  // Un disco sin pérdida con su portada dentro, y otro que la tiene en su carpeta.
  ffmpeg("-i", join(dir, "audio.m4a"), "-i", join(dir, "foto.jpg"), ..."-map 0 -map 1 -c:a alac -c:v copy -disposition:v attached_pic".split(" "), join(dir, "disco.m4a"));
  ffmpeg("-f", "lavfi", "-i", "testsrc=size=900x900:rate=1", "-frames:v", "1", join(dir, "cover.jpg"));
  ffmpeg("-i", join(dir, "audio.m4a"), "-c:a", "libmp3lame", "-b:a", "192k", join(dir, "directo.mp3"));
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

/** `jpeg` con la fecha en que se hizo, donde la deja una cámara (EXIF). */
function withDate(jpeg, date) {
  // Un directorio de TIFF: [etiqueta, tipo, cuántos, valor]; un texto va
  // detrás, y su sitio se cuenta desde `base`.
  const directory = (entries, base) => {
    const head = Buffer.alloc(2 + entries.length * 12 + 4);
    head.writeUInt16BE(entries.length);
    let tail = Buffer.alloc(0);
    entries.forEach(([tag, type, count, value], i) => {
      const at = 2 + i * 12;
      head.writeUInt16BE(tag, at);
      head.writeUInt16BE(type, at + 2);
      head.writeUInt32BE(count, at + 4);
      if (typeof value === "number") return head.writeUInt32BE(value, at + 8);
      head.writeUInt32BE(base + head.length + tail.length, at + 8);
      tail = Buffer.concat([tail, value, Buffer.alloc(value.length % 2)]);
    });
    return Buffer.concat([head, tail]);
  };
  const ascii = (text) => Buffer.from(`${text}\0`);
  const taken = date.toISOString().slice(0, 19).replaceAll("-", ":").replace("T", " ");
  const first = directory([[0x8769, 4, 1, 26]], 8);
  const dates = directory([[0x9003, 2, 20, ascii(taken)], [0x9011, 2, 7, ascii("+00:00")]], 8 + first.length);
  const body = Buffer.concat([Buffer.from("Exif\0\0MM\0\x2a\0\0\0\x08", "latin1"), first, dates]);
  const head = Buffer.from([0xff, 0xe1, 0, 0]);
  head.writeUInt16BE(body.length + 2, 2);
  return Buffer.concat([jpeg.subarray(0, 2), head, body, jpeg.subarray(2)]);
}

/** Lo que se sube: fotos (la 5, una Live Photo) y un vídeo para la fototeca, y
 * archivos sueltos. */
function makeOriginals() {
  const photos = join(WORK, "originals", "photos");
  const files = join(WORK, "originals", "files");
  if (!existsSync(join(files, "Presupuesto año nuevo.pdf"))) {
    for (const dir of [photos, files]) mkdirSync(dir, { recursive: true });
    const ffmpeg = (...args) => run("ffmpeg", ["-loglevel", "error", "-y", ...args]);
    ffmpeg("-f", "lavfi", "-i", "testsrc2=size=1440x1080:rate=1", "-frames:v", "5", join(photos, "MUESTRA_000%d.JPG"));
    for (let i = 1; i <= 5; i++) {
      const path = join(photos, `MUESTRA_000${i}.JPG`);
      writeFileSync(path, withDate(readFileSync(path), new Date(Date.UTC(2023, 5, i, 10, 20, 30))));
    }
    const video = (out, seconds) =>
      ffmpeg("-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=30", "-t", seconds, ..."-c:v libx264 -b:v 24M -minrate 24M -pix_fmt yuv420p -metadata creation_time=2023-06-06T10:20:30Z".split(" "), out);
    video(join(photos, "MUESTRA_0006.MOV"), "12");
    const [still, moving] = [join(WORK, "originals", "viva.jpg"), join(WORK, "originals", "viva.mov")];
    renameSync(join(photos, "MUESTRA_0005.JPG"), still);
    video(moving, "2");
    run("swift", ["-suppress-warnings", join(HERE, "live.swift"), still, moving, join(photos, "MUESTRA_0005.JPG"), join(photos, "MUESTRA_0005.MOV")]);
    writeFileSync(join(files, "Presupuesto año nuevo.pdf"), pdf(["Presupuesto"]));
    writeFileSync(join(files, "notas.txt"), "Unas notas inventadas.\n");
    writeFileSync(join(files, "grande.bin"), Buffer.alloc(30 * 1024 * 1024, "relleno "));
    readdirSync(files).forEach((name, i) => utimesSync(join(files, name), new Date(), new Date(Date.UTC(2022, 1, i + 1, 9, 8, 7))));
  }
  const all = (dir) => readdirSync(dir).map((name) => join(dir, name));
  return { photos: all(photos), files: all(files) };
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

  /** Pone en O2 lo que otra app ya habría subido de `originals`, para la copia
   * automática: solo la 3 y el vídeo faltan de verdad. O2 enseña como UTC la
   * hora de aquí, así que la de la 1 y la 5 no es la del original. */
  async there() {
    const photos = join(WORK, "originals", "photos");
    makeOriginals();
    const read = (name) => readFileSync(join(photos, name));
    const taken = (day, hours = 0) => Date.UTC(2023, 5, day, 10 + hours, 20, 30);
    const other = Buffer.from(read("MUESTRA_0003.JPG"));
    other[other.length - 1000] ^= 0xff;
    const all = [
      // La app oficial: mismo nombre, u otro número detrás.
      ["MUESTRA_0001.JPG", read("MUESTRA_0001.JPG"), taken(1, 2)],
      ["MUESTRA_0005 (1).jpg", read("MUESTRA_0005.JPG"), taken(5, 2)],
      // La misma con otro nombre y otra fecha: solo la delatan sus bytes.
      ["vacaciones.jpg", read("MUESTRA_0002.JPG"), taken(20)],
      // Pesa lo mismo que la 3, pero no es la 3.
      ["otra.jpg", other, taken(21)],
      // La 4, antes o después de editarla en el iPhone.
      ["MUESTRA_0004.JPG", Buffer.concat([read("MUESTRA_0004.JPG"), Buffer.alloc(999)]), taken(4)],
    ].map(([name, bytes, date]) => ({ name, contenttype: "image/jpeg", date, bytes: bytes.toString("base64") }));
    console.log(`En O2: ${(await ask("/there", all)).join(", ")}.`);
  },

  /** El permiso de Fotos: `all`, `no` o `ask` (sin decidir). iOS cierra la app. */
  access(what) {
    simctl("privacy", device().udid, { all: "grant", no: "revoke", ask: "reset" }[what], "photos", APP);
  },

  /** Lo que ha llegado al O2 de mentira, y de qué original es cada cosa. */
  uploads() {
    const log = join(WORK, "uploads", "uploads.jsonl");
    const { photos, files } = makeOriginals();
    const hash = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");
    const known = new Map([...photos, ...files].map((path) => [hash(path), path]));
    const lines = existsSync(log) ? readFileSync(log, "utf8").split("\n") : [];
    for (const line of lines.filter(Boolean)) {
      const one = JSON.parse(line);
      // Lo que la app apunta de cada subida (biblioteca), no un original.
      if (/^library-.+\.json$/.test(one.name)) continue;
      const path = known.get(one.sha256);
      const date = path && files.includes(path) ? ` (era ${statSync(path).mtime.toISOString()})` : "";
      console.log(`${one.id} ${one.name} en ${one.folderid}, ${one.size} bytes, ${one.modificationdate}${date}: ${path ? `igual que ${path.split("/").pop()}` : "no es ninguno de los de `originals`"}`);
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
