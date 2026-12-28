// Los dos servidores de la pasada del simulador, solo en 127.0.0.1:
//
//  - El de control (DRIVER): qué tiene que hacer la página (`/run`, `/next`,
//    `/result`), con qué arranca (`/boot`), los archivos de muestra
//    (`/media/…`) y cómo se porta el O2 de mentira (`/control`).
//  - Un O2 Cloud de mentira (O2), con una cuenta inventada, al que habla el
//    backend de verdad (O2CLOUD_TEST_SERVER) y también su inicio de sesión.
//
// Los arranca `sim.mjs up`.

import { appendFileSync, existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { basename, extname, join } from "node:path";

import { DRIVER_PORT, O2_PORT, WORK } from "./where.mjs";

const O2 = `http://127.0.0.1:${O2_PORT}`;
const LOG = join(WORK, "o2.log");
writeFileSync(LOG, "");

/** Cómo se porta el O2 de mentira; se cambia con `sim.mjs control`. */
const state = {
  /** La sesión que hay no vale: 401 a todo hasta que se entre otra vez. */
  expired: false,
  /** Telefónica ya no recuerda a nadie: el login pide el «SMS». */
  asks: false,
  /** No se llega a O2: la conexión se rechaza. */
  offline: false,
  /** Bytes por segundo de los archivos; 0, sin límite. */
  rate: 0,
  /** Cuántas descargas se cortan a la mitad antes de dejar pasar una. */
  cuts: 0,
  /** El siguiente cambio en la cuenta falla con este código de O2 (FOL-1010…). */
  refuse: "",
};

/** Con qué arranca la página: `real` (el backend de la app) o `mock` (el IPC
 * simulado del arnés, con `config`). */
let boot = { mode: "real", config: {} };

const TYPES = {
  ".mp4": "video/mp4",
  ".m4a": "audio/mp4",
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

/** Un archivo de muestra, entero o el trozo que se pida. */
async function sendFile(request, response, name, { slow = false } = {}) {
  const path = join(WORK, "media", basename(name));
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
    const late = setTimeout(() => answer?.(Buffer.from('"SIN RESPUESTA: ¿está la app abierta y a la vista?"')), 40_000);
    const result = await new Promise((done) => (answer = done));
    clearTimeout(late);
    answer = null;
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
  ["Amanecer", "Los Inventados", "Primer disco", 1],
  ["Mediodía", "Los Inventados", "Primer disco", 2],
  ["Atardecer", "Los Inventados", "Primer disco", 3],
  ["Marea", "Trío Ficticio", "En directo", 1],
  ["Bruma", "Trío Ficticio", "En directo", 2],
  ["Sin etiquetas", null, null, null],
];
songs.forEach(([title, artist, album, track], i) => {
  const tags = artist ? { title, artist, album, track_number: `${track}/3`, genre: "Pop" } : {};
  add(400 + i, `0${i + 1} ${title}.m4a`, "audio", 5, i + 2, "audio.m4a", {
    metadata: JSON.stringify({ duration: "45000", codecname: "aac", formatname: "m4a", bitrate: "96000", ...tags }),
  });
});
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
  if (path === "/sapi/profile/changes") return { requesttime: Date.now(), responsetime: Date.now(), data: {} };
  if (path === "/sapi/profile/role") return { data: { roles: [] } };
  // Mover y copiar un archivo, de verdad: la carpeta de después lo enseña.
  const one = media.find(({ id }) => id === String(data.id));
  if (path === "/sapi/upload/file" && action === "save-metadata" && one && data.folderid) {
    one.folder = data.folderid;
    return { data: {} };
  }
  if (path === "/sapi/media/file" && action === "copy" && one) {
    const id = String(900 + media.length);
    media.push({ ...one, id, folder: data.parentid });
    return { data: { id: Number(id) } };
  }
  return null;
}

const o2 = createServer(async (request, response) => {
  const url = new URL(request.url, O2);
  const body = await bodyOf(request);
  const action = url.searchParams.get("action");
  const log = (note = "") => appendFileSync(LOG, `${note}${request.method} ${url.pathname} ${action ?? ""} ${request.headers.range ?? ""} ${body.toString().slice(0, 200)}\n`);
  if (url.pathname.startsWith("/t/")) return sendFile(request, response, "foto.jpg");
  if (url.pathname.startsWith("/file/")) {
    log();
    return sendFile(request, response, url.pathname, { slow: true });
  }
  if (login(url, request, response, body) !== false && response.headersSent) return log("LOGIN ");
  if (state.expired) {
    log("401 ");
    return send(response, { error: { code: "SEC-1000", message: "Invalid session" } }, { code: 401 });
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
