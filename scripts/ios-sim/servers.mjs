// Los dos servidores de la pasada del simulador, solo en 127.0.0.1:
//
//  - El de control (DRIVER): qué tiene que hacer la página (`/run`, `/next`,
//    `/result`), con qué arranca (`/boot`), los archivos de muestra
//    (`/media/…`) y cómo se porta el O2 de mentira (`/control`).
//  - Un O2 Cloud de mentira (O2), con una cuenta inventada, al que habla el
//    backend de verdad (O2CLOUD_TEST_SERVER) y también su inicio de sesión.
//
// Los arranca `sim.mjs up`.

import { createHash } from "node:crypto";
import { appendFileSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { basename, extname, join } from "node:path";

import { DRIVER_PORT, O2_PORT, WORK } from "./where.mjs";

const O2 = `http://127.0.0.1:${O2_PORT}`;
const LOG = join(WORK, "o2.log");
writeFileSync(LOG, "");
/** Lo que llega subido, y con qué datos (una línea por archivo). */
const UPLOADS = join(WORK, "uploads");
rmSync(UPLOADS, { recursive: true, force: true });
mkdirSync(UPLOADS, { recursive: true });
// La cuenta empieza de nuevo: lo que el CLI recordaba de la de antes, no vale.
rmSync(join(WORK, "o2", "cache"), { recursive: true, force: true });

/** Cómo se porta el O2 de mentira; se cambia con `sim.mjs control`. */
const state = {
  /** La sesión que hay no vale: 401 a todo hasta que se entre otra vez. */
  expired: false,
  /** Telefónica ya no recuerda a nadie: el login pide el «SMS». */
  asks: false,
  /** No se llega a O2: la conexión se rechaza. */
  offline: false,
  /** Bytes por segundo de los archivos, al bajar y al subir; 0, sin límite. */
  rate: 0,
  /** Cuántas descargas o subidas se cortan a la mitad antes de dejar pasar una. */
  cuts: 0,
  /** De cuántas subidas O2 se queda el archivo, pero su respuesta se pierde. */
  lost: 0,
  /** El siguiente cambio en la cuenta falla con este código de O2 (FOL-1010…). */
  refuse: "",
};

/** Con qué arranca la página: `real` (el backend de la app) o `mock` (el IPC
 * simulado del arnés, con `config`). */
let boot = { mode: "real", config: {} };

const TYPES = {
  ".mp4": "video/mp4",
  ".m4a": "audio/mp4",
  ".mp3": "audio/mpeg",
  ".jpg": "image/jpeg",
  ".pdf": "application/pdf",
  ".txt": "text/plain; charset=utf-8",
  ".docx": "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
};

const bodyOf = async (request) => {
  const chunks = [];
  for await (const chunk of request) chunks.push(chunk);
  return Buffer.concat(chunks);
};

function send(response, body, { code = 200, type = "application/json", headers = {} } = {}) {
  const data = Buffer.isBuffer(body) ? body : Buffer.from(typeof body === "string" ? body : JSON.stringify(body));
  response.writeHead(code, { "content-type": type, "content-length": data.length, "access-control-allow-origin": "*", ...headers });
  response.end(data);
}

/** Un archivo de muestra (o de los subidos), entero o el trozo que se pida. */
async function sendFile(request, response, name, { slow = false, dir = join(WORK, "media") } = {}) {
  const path = join(dir, basename(name));
  if (!existsSync(path)) return send(response, "no", { code: 404, type: "text/plain" });
  const size = statSync(path).size;
  const range = /bytes=(\d*)-(\d*)/.exec(request.headers.range ?? "");
  let from = 0;
  let to = size - 1;
  if (range) {
    from = range[1] ? Number(range[1]) : Math.max(0, size - Number(range[2]));
    if (range[1] && range[2]) to = Math.min(to, Number(range[2]));
  }
  const data = readFileSync(path).subarray(from, to + 1);
  response.writeHead(range ? 206 : 200, {
    "content-type": TYPES[extname(path)] ?? "application/octet-stream",
    "content-length": data.length,
    "accept-ranges": "bytes",
    "access-control-allow-origin": "*",
    ...(range ? { "content-range": `bytes ${from}-${to}/${size}` } : {}),
  });
  if (request.method === "HEAD") return response.end();
  const cut = slow && state.cuts > 0 && state.cuts--;
  if (!slow || (!state.rate && !cut)) return response.end(data);
  const end = cut ? Math.floor(data.length / 2) : data.length;
  const step = state.rate ? Math.max(1, Math.floor(state.rate / 10)) : end;
  for (let at = 0; at < end; at += step) {
    if (response.destroyed) return;
    response.write(data.subarray(at, Math.min(end, at + step)));
    if (state.rate) await new Promise((done) => setTimeout(done, 100));
  }
  if (cut) response.destroy();
  else response.end();
}

// ---------- El de control ----------

const waiting = [];
let answer = null;

createServer(async (request, response) => {
  const url = new URL(request.url, "http://x");
  const body = await bodyOf(request);
  if (url.pathname.startsWith("/media/")) return sendFile(request, response, url.pathname);
  if (url.pathname === "/boot") {
    if (request.method === "POST") boot = JSON.parse(body);
    return send(response, boot);
  }
  if (url.pathname === "/control") {
    if (request.method === "POST") Object.assign(state, JSON.parse(body));
    await setListening(!state.offline);
    return send(response, state);
  }
  if (url.pathname === "/there") return send(response, JSON.parse(body).map(put));
  if (url.pathname === "/next") return send(response, waiting.shift() ?? "", { type: "text/plain; charset=utf-8" });
  if (url.pathname === "/result") {
    answer?.(body);
    return send(response, "");
  }
  if (url.pathname === "/run") {
    // La anterior, si la app no llegó a contestar: quien la hizo no espera más.
    answer?.("null");
    waiting.length = 0;
    waiting.push(body);
    let mine;
    const answered = new Promise((done) => (answer = mine = done));
    const late = setTimeout(() => mine(Buffer.from('"SIN RESPUESTA: ¿está la app abierta y a la vista?"')), 40_000);
    const result = await answered;
    clearTimeout(late);
    if (answer === mine) answer = null;
    return send(response, result);
  }
  send(response, "no", { code: 404, type: "text/plain" });
}).listen(DRIVER_PORT, "127.0.0.1");

// ---------- El O2 de mentira ----------

const ROOT = 1;
const DAY = 86_400_000;
const NOW = Date.now();
const folders = [
  [ROOT, "/", 0],
  [2, "Viajes", ROOT],
  [3, "Documentos", ROOT],
  [4, "Playa", 2],
  [5, "Música", ROOT],
  [6, "Vídeos", ROOT],
  [7, "Los Inventados", 5],
  [8, "Primer disco", 7],
  [9, "En directo", 5],
];
const sizeOf = (name) => statSync(join(WORK, "media", name)).size;
const thumbnails = (id) => [
  { w: 320, h: 240, url: `/t/${id}/s` },
  { w: 1440, h: 1080, url: `/t/${id}/l` },
];
const media = [];
const add = (id, name, mediatype, folder, days, file, extra = {}) => {
  const when = NOW - days * DAY;
  media.push({ id: String(id), name, mediatype, folder, size: sizeOf(file), date: when, uploaded: when, creationdate: when, url: `${O2}/file/${file}?id=${id}`, ...extra });
};
for (let i = 0; i < 36; i++) {
  add(100 + i, `foto ${String(i).padStart(2, "0")}.jpg`, "picture", i % 3 ? 2 : 4, i * 9 + 1, "foto.jpg", { thumbnails: thumbnails(100 + i) });
}
for (let i = 0; i < 2; i++) {
  add(300 + i, `vídeo ${i + 1}.mp4`, "video", 6, i * 30 + 3, "video.mp4", {
    thumbnails: thumbnails(300 + i),
    metadata: JSON.stringify({ duration: "8000" }),
  });
}
const songs = [
  ["Amanecer", "Los Inventados", "Primer disco", 1, 8, "disco.m4a"],
  ["Mediodía", "Los Inventados", "Primer disco", 2, 8, "disco.m4a"],
  ["Atardecer", "Los Inventados", "Primer disco", 3, 8, "disco.m4a"],
  ["Marea", "Trío Ficticio", "En directo", 1, 9, "directo.mp3"],
  ["Bruma", "Trío Ficticio", "En directo", 2, 9, "directo.mp3"],
  ["Sin etiquetas", null, null, null, 5, "audio.m4a"],
];
songs.forEach(([title, artist, album, track, folder, file], i) => {
  const tags = artist ? { title, artist, album, track_number: `${track}/3`, genre: "Pop" } : {};
  add(400 + i, `0${i + 1} ${title}${extname(file)}`, "audio", folder, i + 2, file, {
    metadata: JSON.stringify({ duration: "45000", codecname: "aac", formatname: "m4a", bitrate: "96000", ...tags }),
  });
});
add(410, "cover.jpg", "picture", 9, 400, "cover.jpg", { thumbnails: ["s", "l"].map((size) => ({ w: size === "s" ? 320 : 900, h: size === "s" ? 320 : 900, url: `/file/cover.jpg?t=${size}` })) });
add(200, "apuntes.pdf", "file", 3, 5, "apuntes.pdf");
add(201, "raíz.txt", "file", ROOT, 0.1, "raiz.txt");
add(202, "carta.docx", "file", 3, 6, "carta.docx");
const trash = [
  { type: "media", mediatype: "file", name: "borrador viejo.txt", id: 900, date: NOW - 2 * DAY, size: 300 },
  { type: "media", mediatype: "picture", name: "repetida.jpg", id: 901, date: NOW - 9 * DAY, size: 1_800_000 },
];

const page = (title, inner) =>
  `<!doctype html><html lang="es"><meta name="viewport" content="width=device-width, initial-scale=1"><title>${title}</title>` +
  `<body style="font:20px -apple-system;padding:24px"><h1>${title}</h1>${inner}`;
const html = (response, body, headers = {}, code = 200) => send(response, body, { code, type: "text/html; charset=utf-8", headers });

/** El inicio de sesión: O2 manda a Telefónica, que recuerda a quien entró (una
 * cookie que dura lo que el navegador, como la suya) o pide el «SMS». */
function login(url, request, response, body) {
  const session = ["JSESSIONID=sesion-de-prueba; Path=/", "validationKey=clave-de-prueba; Path=/"];
  if (url.pathname === "/sapi/oauth/pkce/authorize") {
    const remembered = /(?:^|; )recordado=si/.test(request.headers.cookie ?? "") && !state.asks;
    if (!remembered) return html(response, "", { location: "/telefonica/login" }, 302);
    state.expired = false;
    return html(response, "", { location: "/ui/", "set-cookie": session }, 302);
  }
  if (url.pathname === "/telefonica/login" && request.method === "POST") {
    state.expired = false;
    state.asks = false;
    return html(response, "", { location: "/ui/", "set-cookie": ["recordado=si; Path=/", ...session] }, 302);
  }
  if (url.pathname === "/telefonica/login") {
    return html(
      response,
      page("Telefónica de mentira", '<form method="post"><p><label>Código del SMS <input name="sms" inputmode="numeric" style="font:inherit"></label></p><button style="font:inherit">Entrar</button></form>'),
    );
  }
  if (url.pathname === "/ui/") return html(response, page("O2 de mentira", "Dentro."));
  return body && false;
}

/** De lo que se sube no se guardan más de estos bytes: de ahí en adelante, solo
 * cuántos y su huella (un vídeo de más de 4 GB no cabe en memoria). */
const KEPT = 64 * 1024 * 1024;

/** Lo que llega con una subida, al ritmo de `rate`: sus datos (`data`), y del
 * archivo, su tamaño, su huella y lo que se guarda. `null` si se corta. */
async function receive(request) {
  const cut = state.cuts > 0 && state.cuts--;
  const half = Number(request.headers["content-length"]) / 2;
  const hash = createHash("sha256");
  const chunks = [];
  let head = Buffer.alloc(0);
  let meta = null;
  let [got, size] = [0, 0];
  // El formulario son dos partes: `data` (JSON) y `file`, de `data.size` bytes.
  const take = (bytes) => {
    const part = bytes.subarray(0, meta.size - size);
    size += part.length;
    hash.update(part);
    if (meta.size <= KEPT) chunks.push(part);
  };
  try {
    for await (const chunk of request) {
      got += chunk.length;
      if (cut && got > half) {
        request.destroy();
        return null;
      }
      if (meta) take(chunk);
      else {
        head = Buffer.concat([head, chunk]);
        const start = head.indexOf("\r\n\r\n", head.indexOf('name="file"'));
        if (head.includes('name="file"') && start > 0) {
          const text = head.subarray(0, start).toString();
          meta = JSON.parse(/\{"data":\{.*\}\}/.exec(text)[0]).data;
          take(head.subarray(start + 4));
        }
      }
      if (state.rate) await new Promise((done) => setTimeout(done, (chunk.length / state.rate) * 1000));
    }
  } catch {
    return null;
  }
  return { data: meta, size, sha256: hash.digest("hex"), content: Buffer.concat(chunks) };
}

const KINDS = { image: "picture", video: "video", audio: "audio" };
/** «20240102T030405», con «Z» o sin ella, en milisegundos. */
const dateOf = (text) => Date.parse(text.replace(/^(\d{4})(\d\d)(\d\d)T(\d\d)(\d\d)(\d\d)Z?$/, "$1-$2-$3T$4:$5:$6Z"));
let nextId = 5000;

/** Lo que ha cambiado en la cuenta, como lo cuenta O2: el CLI no vuelve a
 * pedir lo que no sale aquí. */
const changes = [];
const changed = (one, op) => changes.push({ at: Date.now(), kind: one.mediatype, op, id: Number(one.id) });
function changesSince(from) {
  const data = {};
  for (const { at, kind, op, id } of changes) {
    if (at < from) continue;
    for (const ids of Object.values(data[kind] ?? {})) if (ids.includes(id)) ids.splice(ids.indexOf(id), 1);
    ((data[kind] ??= {})[op] ??= []).push(id);
  }
  return data;
}

/** Un archivo nuevo en la cuenta, con fechas en milisegundos. */
function keep(id, { name, contenttype, folderid, size, creationdate, modificationdate }) {
  const mediatype = KINDS[contenttype.split("/")[0]] ?? "file";
  media.push({
    id: String(id),
    name,
    mediatype,
    folder: Number(folderid),
    size,
    date: Date.now(),
    uploaded: Date.now(),
    creationdate,
    modificationdate,
    url: `${O2}/up/${id}`,
    ...(mediatype === "picture" || mediatype === "video" ? { thumbnails: thumbnails(id) } : {}),
  });
  changed(media.at(-1), "N");
  return String(id);
}

/** Un archivo subido: queda en la cuenta, y lo que ha llegado, en `uploads/`. */
function store({ data, size, sha256, content }) {
  if (size !== data.size) return { error: { code: "MED-1000", message: "Incomplete file" } };
  const id = nextId++;
  if (size === content.length) writeFileSync(join(UPLOADS, String(id)), content);
  appendFileSync(join(UPLOADS, "uploads.jsonl"), `${JSON.stringify({ id, ...data, sha256 })}\n`);
  keep(id, { ...data, creationdate: dateOf(data.creationdate), modificationdate: dateOf(data.modificationdate) });
  return { success: "Media uploaded successfully", id: String(id) };
}

/** Un archivo que ya estaba, subido por otra app (`sim.mjs there`). */
function put({ name, contenttype, date, bytes }) {
  const id = nextId++;
  const content = Buffer.from(bytes, "base64");
  writeFileSync(join(UPLOADS, String(id)), content);
  return keep(id, { name, contenttype, folderid: ROOT, size: content.length, creationdate: date, modificationdate: date });
}

function api(path, action, query, data) {
  const first = Number(query.get("offset") ?? 0) === 0;
  const kind = /^\/sapi\/media\/(picture|video|audio|file)$/.exec(path)?.[1];
  if (path === "/sapi/media/folder" && action === "get") {
    return { data: { folders: folders.map(([id, name, parentid]) => ({ id, name, parentid })) } };
  }
  if (path === "/sapi/media" && action === "get-storage-space") return { data: { quota: 1e12, used: 4e11, free: 6e11, softdeleted: 2e6 } };
  if (path === "/sapi/media" && action === "get") {
    let items = data.ids ? media.filter((one) => data.ids.map(String).includes(one.id)) : media;
    if (query.has("folderid")) items = items.filter((one) => String(one.folder) === query.get("folderid"));
    return { data: { media: first ? items : [] } };
  }
  if (kind && action === "get") return { data: { [`${kind}s`]: first ? media.filter((one) => one.mediatype === kind) : [] } };
  if (path === "/sapi/media/trash" && action === "get") return { data: { entries: trash } };
  if (path === "/sapi/link" && action === "get") {
    return { data: { links: [{ id: 50, folderid: 2, foldername: "Viajes", url: "https://cloud.o2online.es/s/InventadoA1", usages: 3 }] } };
  }
  if (path === "/sapi/media/set" && action === "list-media-sets") {
    const cover = { id: "200", type: "file", name: "apuntes.pdf" };
    return { data: { links: [{ id: 70, url: "https://cloud.o2online.es/s/InventadoB2", creationdate: NOW - 4 * DAY, numberofmedia: 1, cover }] } };
  }
  if (path === "/sapi/label" && action === "get") return { data: { more: false, labels: [] } };
  if (path === "/sapi/profile/changes") {
    return { requesttime: Date.now(), responsetime: Date.now(), data: changesSince(Number(query.get("from"))) };
  }
  if (path === "/sapi/profile/role") return { data: { roles: [] } };
  if (path === "/sapi/media/folder" && action === "save") {
    const known = folders.find(([id]) => id === Number(data.id));
    const id = known ? known[0] : nextId++;
    if (known) known.splice(1, 2, data.name, Number(data.parentid));
    else folders.push([id, data.name, Number(data.parentid)]);
    return { success: "Folder saved", id };
  }
  if (path === "/sapi/media/file" && action === "delete" && data.files) {
    for (const id of data.files.map(String)) {
      const at = media.findIndex((other) => other.id === id);
      if (at < 0) continue;
      const [gone] = media.splice(at, 1);
      changed(gone, "D");
      trash.push({ type: "media", mediatype: gone.mediatype, name: gone.name, id: Number(id), date: Date.now(), size: gone.size });
    }
    return { success: "Deleted" };
  }
  if (path === "/sapi/media" && action === "delete" && data.ids) {
    for (const id of data.ids.map(Number)) {
      const at = trash.findIndex((other) => other.id === id);
      if (at >= 0) trash.splice(at, 1);
    }
    return { success: "Deleted" };
  }
  // Mover y copiar un archivo, de verdad: la carpeta de después lo enseña.
  const one = media.find(({ id }) => id === String(data.id));
  if (path === "/sapi/upload/file" && action === "save-metadata" && one && data.folderid) {
    one.folder = data.folderid;
    changed(one, "U");
    return { data: {} };
  }
  if (path === "/sapi/media/file" && action === "copy" && one) {
    const id = String(900 + media.length);
    media.push({ ...one, id, folder: data.parentid });
    changed(media.at(-1), "N");
    return { data: { id: Number(id) } };
  }
  return null;
}

const o2 = createServer(async (request, response) => {
  const url = new URL(request.url, O2);
  const uploading = url.pathname === "/sapi/upload";
  const body = uploading ? await receive(request) : await bodyOf(request);
  const action = url.searchParams.get("action");
  const log = (note = "", what = uploading ? JSON.stringify(body.data) : body.toString().slice(0, 200)) =>
    appendFileSync(LOG, `${note}${request.method} ${url.pathname} ${action ?? ""} ${request.headers.range ?? ""} ${what}\n`);
  if (!body) return log("CORTADA ", "");
  if (url.pathname.startsWith("/t/")) return sendFile(request, response, "foto.jpg");
  if (url.pathname.startsWith("/file/")) {
    log();
    return sendFile(request, response, url.pathname, { slow: true });
  }
  if (url.pathname.startsWith("/up/")) {
    log();
    return sendFile(request, response, url.pathname, { slow: true, dir: UPLOADS });
  }
  if (login(url, request, response, body) !== false && response.headersSent) return log("LOGIN ");
  if (state.expired) {
    log("401 ");
    return send(response, { error: { code: "SEC-1000", message: "Invalid session" } }, { code: 401 });
  }
  if (uploading && !state.refuse) {
    const stored = store(body);
    const lost = !stored.error && state.lost > 0 && state.lost--;
    log(stored.error ? `${stored.error.code} ` : lost ? "SIN RESPUESTA " : "", JSON.stringify(body.data));
    if (lost) return request.socket.destroy();
    return send(response, stored);
  }
  let data = {};
  try {
    const text = body.toString();
    data = JSON.parse((text.startsWith("data=") ? new URLSearchParams(text).get("data") : text) || "{}").data ?? {};
  } catch {
    // Otro formulario: no lleva nada que haga falta aquí.
  }
  if (state.refuse && /save|update|move|copy|softdelete/.test(action ?? "")) {
    log(`${state.refuse} `);
    const code = state.refuse;
    state.refuse = "";
    return send(response, { error: { code, message: "Refused by the test" } });
  }
  const out = api(url.pathname, action, url.searchParams, data);
  log(out ? "" : "?? ");
  send(response, out ?? { data: {} });
});
const sockets = new Set();
o2.on("connection", (socket) => {
  sockets.add(socket);
  socket.on("close", () => sockets.delete(socket));
});

async function setListening(on) {
  if (on === o2.listening) return;
  if (on) await new Promise((done) => o2.listen(O2_PORT, "127.0.0.1", done));
  else {
    const closed = new Promise((done) => o2.close(done));
    for (const socket of sockets) socket.destroy();
    await closed;
  }
}
await setListening(true);
