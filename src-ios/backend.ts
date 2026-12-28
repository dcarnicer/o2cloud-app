// Lo que la interfaz le pide al backend (los mismos comandos que el
// escritorio: src-tauri/src/commands.rs): la sesión, los listados, las
// miniaturas y los enlaces de los vídeos.

import { invoke } from "@tauri-apps/api/core";
import { isSessionError } from "../src/session.ts";
import { say } from "./dom.ts";
import { SESSION_ENDED, closedLogin, isOffline, needsLogin, wasCancelled } from "./errors.ts";
import { lastSegment, parentPath, type FileEntry, type FolderEntry, type Track, type VirtualEntry } from "./files.ts";
import { note } from "./log.ts";

export interface Listing {
  folders: FolderEntry[];
  files: FileEntry[];
  virtual_folders: VirtualEntry[];
  stale: boolean;
  warnings?: string[];
  tracks?: Track[];
}

export interface Quota {
  quota: number;
  used: number;
  free?: number;
  /** Lo que ocupa la papelera. */
  softdeleted?: number;
  nolimit: boolean;
}

export interface Status {
  logged_in: boolean;
  phone: string | null;
  /** Dónde está guardada la sesión, aunque haya caducado; null si no hay. */
  stored: string | null;
  storage: Quota | null;
  service: string | null;
}

/** Dónde se está: una carpeta de O2 (su ID, o la raíz) o una vista (`virtual`). */
export interface Place {
  title: string;
  id: number | null;
  path: string | null;
  virtual: string | null;
}

export const ROOT: Place = { title: "O2 Cloud", id: null, path: "/", virtual: null };

// ---------- La sesión y la conexión ----------

/** El servicio de la sesión: cada cambio en la cuenta lo lleva, y el backend
 * lo rechaza si la sesión es ya de otro. */
let service = "o2";

export const currentService = () => service;

export function noteStatus(status: Status) {
  if (status.service) service = status.service;
}

/** Cómo se está con O2: sin problemas, sin llegar a él, o con la sesión
 * caducada y a la espera de que se quiera entrar. */
export type Connection = "ok" | "offline" | "login";

let connection: Connection = "ok";
const watchers = new Set<(now: Connection, before: Connection) => void>();

export const currentConnection = () => connection;

export function onConnection(watcher: (now: Connection, before: Connection) => void) {
  watchers.add(watcher);
}

function setConnection(now: Connection) {
  if (now === connection) return;
  const before = connection;
  connection = now;
  for (const watcher of watchers) watcher(now, before);
}

/** Cerró el inicio de sesión sin entrar: no vuelve a salir solo, hasta que
 * pida algo que lo necesite. */
let later = false;

/** Lo que sigue lo ha pedido quien usa la app (Reintentar, tirar para
 * recargar): el inicio de sesión puede volver a salir. */
export function allowLogin() {
  later = false;
}

const enter = (quiet: boolean) =>
  invoke<Status>("login", { service: "o2", method: "web", quiet }).then((found) => {
    if (found) noteStatus(found);
    later = false;
    setConnection("ok");
  });

let renewing: Promise<void> | null = null;
let entering: Promise<void> | null = null;

/** Renueva la sesión sin enseñar nada: si hace falta el SMS, falla. */
function renew(): Promise<void> {
  renewing ??= enter(true).finally(() => {
    renewing = null;
  });
  return renewing;
}

/** Lo mismo, para lo que está parado hasta que haya sesión (las subidas): si
 * hace falta el SMS, lo dice el aviso de abajo. */
export async function renewQuietly(): Promise<void> {
  if (connection === "login" || entering) return;
  try {
    await renew();
  } catch (error) {
    if (needsLogin(String(error))) setConnection("login");
  }
}

/** Inicia sesión, enseñando la página de O2 si hace falta. Una vez a la vez,
 * lo pida quien lo pida, y nunca a la vez que una renovación callada. */
export function logIn(): Promise<void> {
  entering ??= (renewing ?? Promise.reject())
    .catch(() => enter(false))
    .catch((error) => {
      if (closedLogin(String(error))) later = true;
      throw error;
    })
    .finally(() => {
      entering = null;
    });
  return entering;
}

export interface CallOptions {
  /** Nadie lo está esperando (miniaturas, duraciones): no enseña el inicio de sesión. */
  background?: boolean;
  /** Se manda una vez: con la sesión caducada falla, y no se repite. */
  once?: boolean;
}

/** `work`, y otra vez con una sesión nueva si la que había ha caducado. Con
 * la app en segundo plano, o si no quiso entrar, solo se renueva callada. */
export async function withSession<T>(work: () => Promise<T>, options: CallOptions = {}): Promise<T> {
  try {
    return await work();
  } catch (error) {
    if (!isSessionError(String(error))) throw error;
  }
  const quiet = options.background || later || document.hidden;
  try {
    if (!quiet) {
      say("Renovando la sesión");
      await logIn();
    } else if (connection === "login") {
      // Ya se sabe que pide entrar: no se vuelve a intentar por cada foto.
      throw SESSION_ENDED;
    } else {
      await renew();
    }
  } catch (error) {
    if (needsLogin(String(error))) setConnection("login");
    throw error;
  }
  return work();
}

/** Un comando del backend, con la sesión renovada si hace falta. */
export async function call<T>(command: string, args?: Record<string, unknown>, options: CallOptions = {}): Promise<T> {
  try {
    const send = () => invoke<T>(command, args);
    const done = await (options.once ? send() : withSession(send, options));
    if (connection === "offline") {
      // Lo pedido de nuevo ha llegado de O2; lo demás puede ser lo guardado.
      if (args?.fresh === true) setConnection("ok");
      else void probe();
    }
    return done;
  } catch (error) {
    const text = String(error);
    if (!wasCancelled(text)) note(command, text);
    if (isOffline(text)) setConnection("offline");
    throw error;
  }
}

/** Un comando que cambia la cuenta: lleva el servicio de la sesión, y lo ha
 * pedido quien usa la app. */
export function change<T>(command: string, args: Record<string, unknown>): Promise<T> {
  allowLogin();
  return call<T>(command, { ...args, service });
}

/** Un cambio que no se puede repetir sin que se pida (juntar personas): la
 * sesión se renueva antes, con una pregunta que no toca nada, y el cambio
 * sale una sola vez. */
export async function changeOnce<T>(command: string, args: Record<string, unknown>): Promise<T> {
  allowLogin();
  await call("get_quota");
  try {
    return await call<T>(command, { ...args, service }, { once: true });
  } catch (error) {
    // Que la siguiente vez la encuentre renovada, o lo diga el aviso de abajo.
    if (isSessionError(String(error))) void renewQuietly();
    throw error;
  }
}

const PROBE_MS = 15_000;
let probing = false;

/** Mira si se vuelve a llegar a O2: `get_quota` siempre le pregunta. */
export async function probe(): Promise<void> {
  if (connection !== "offline" || probing || document.hidden || navigator.onLine === false) return;
  probing = true;
  try {
    await withSession(() => invoke("get_quota"), { background: true });
    setConnection("ok");
  } catch (error) {
    // Otro error es que O2 contesta (la sesión caducada ya se ha dicho).
    if (!isOffline(String(error)) && currentConnection() === "offline") setConnection("ok");
  } finally {
    probing = false;
  }
}

window.setInterval(() => void probe(), PROBE_MS);
window.addEventListener("online", () => void probe());
window.addEventListener("offline", () => setConnection("offline"));

export function status(): Promise<Status> {
  return invoke<Status>("get_session_status").then((found) => {
    noteStatus(found);
    return found;
  });
}

export function listDir(place: Pick<Place, "id" | "path" | "virtual">, fresh: boolean): Promise<Listing> {
  return call<Listing>("list_dir", {
    folderId: place.id,
    path: place.path ?? "/",
    virtualPath: place.virtual,
    fresh,
  });
}

/** `place` con su ID: una carpeta abierta por su ruta no lo sabe, y sin él
 * lo que se sube iría a la raíz. */
export async function withId(place: Place): Promise<Place> {
  if (place.id != null || !place.path || place.path === "/") return place;
  const name = lastSegment(place.path);
  for (const fresh of [false, true]) {
    const { folders } = await listDir({ id: null, path: parentPath(place.path), virtual: null }, fresh);
    const found = folders.find((folder) => folder.name === name);
    if (found) return { ...place, id: found.id };
  }
  throw `La carpeta «${name}» ya no está en O2 Cloud.`;
}

// ---------- Miniaturas ----------

export interface Thumbnail {
  id: number;
  /** Unos 320 px. */
  thumbnail: string | null;
  /** Hasta 1440 px. */
  preview: string | null;
}

type Waiter = (found: Thumbnail | null) => void;

/** O2 da hasta 200 de una vez; de 100 en 100, y dos peticiones a la vez. */
const BATCH = 100;
const AT_ONCE = 2;
/** Lo que se guarda: con decenas de miles de fotos, no todas. */
const KEPT = 8000;
/** Una foto sin miniatura (O2 aún la prepara) no se vuelve a pedir enseguida. */
const MISSING_MS = 60_000;

const known = new Map<number, Thumbnail>();
const missing = new Map<number, number>();
const waiters = new Map<number, Waiter[]>();
const inFlight = new Set<number>();
let running = 0;
let timer = 0;

/** La miniatura de `id`, pedida junto con las demás que hacen falta ahora.
 * Devuelve cómo dejar de esperarla: lo que sale de la pantalla antes de
 * pedirse no se pide. */
export function wantThumbnail(id: number, done: Waiter): () => void {
  const have = known.get(id);
  if (have) {
    done(have);
    return () => {};
  }
  if (Date.now() - (missing.get(id) ?? 0) < MISSING_MS) {
    done(null);
    return () => {};
  }
  const list = waiters.get(id);
  if (list) list.push(done);
  else waiters.set(id, [done]);
  if (!timer) timer = window.setTimeout(askThumbnails, 60);
  return () => {
    const now = waiters.get(id);
    if (!now) return;
    const at = now.indexOf(done);
    if (at >= 0) now.splice(at, 1);
    if (!now.length && !inFlight.has(id)) waiters.delete(id);
  };
}

export function thumbnailOf(id: number): Promise<Thumbnail | null> {
  return new Promise((resolve) => wantThumbnail(id, resolve));
}

/** Un enlace que ya no abre (caducan): la próxima vez se pide otro. */
export function forgetThumbnail(id: number) {
  known.delete(id);
}

export function forgetThumbnails() {
  known.clear();
  missing.clear();
}

function askThumbnails() {
  timer = 0;
  while (running < AT_ONCE) {
    // Las últimas pedidas primero: son las que están a la vista.
    const ids = [...waiters.keys()].filter((id) => !inFlight.has(id)).slice(-BATCH);
    if (!ids.length) return;
    for (const id of ids) inFlight.add(id);
    running++;
    void call<Thumbnail[]>("file_thumbnails", { ids }, { background: true })
      .then(
        (found) => {
          for (const one of found) known.set(one.id, one);
          for (const id of ids) if (!known.has(id)) missing.set(id, Date.now());
          if (known.size > KEPT) {
            for (const id of [...known.keys()].slice(0, known.size - KEPT * 0.75)) known.delete(id);
          }
        },
        () => {
          // Sin red o sin sesión: se queda el icono, y se piden al volver a verse.
        },
      )
      .then(() => {
        for (const id of ids) {
          inFlight.delete(id);
          const list = waiters.get(id);
          waiters.delete(id);
          for (const done of list ?? []) done(known.get(id) ?? null);
        }
        running--;
        if (waiters.size && !timer) timer = window.setTimeout(askThumbnails, 0);
      });
  }
}

// ---------- Vídeos ----------

/** Los enlaces valen un rato: como el escritorio, 20 minutos. */
const LINKS_MS = 20 * 60_000;
let links: { at: number; byId: Map<number, string> } | null = null;

async function videoLinks(fresh: boolean): Promise<Map<number, string>> {
  if (!fresh && links && Date.now() - links.at < LINKS_MS) return links.byId;
  const found = await call<{ id: number; url: string }[]>("video_links", { fresh });
  links = { at: Date.now(), byId: new Map(found.map((link) => [link.id, link.url])) };
  return links.byId;
}

/** De dónde se ve el vídeo `id` sin descargarlo. `fresh`: enlaces nuevos (el
 * que había no abre). */
export async function videoUrl(id: number, fresh = false): Promise<string | null> {
  const url = (await videoLinks(fresh)).get(id);
  if (url || fresh) return url ?? null;
  // Uno subido después de pedir los enlaces.
  return (await videoLinks(true)).get(id) ?? null;
}

const lengths = new Map<number, number>();
let lengthsAsked = 0;

/** Cuánto dura el vídeo `id`, si se sabe ya. */
export const videoLength = (id: number) => lengths.get(id);

/** Las duraciones de los vídeos: primero las guardadas (al momento) y, una
 * vez cada tanto, las que O2 dé de nuevas. `changed` avisa de cada tanda. */
export async function loadVideoLengths(changed: () => void) {
  const take = (found: { id: number; duration: number | null }[]) => {
    let news = false;
    for (const { id, duration } of found) {
      if (duration != null && lengths.get(id) !== duration) {
        lengths.set(id, duration);
        news = true;
      }
    }
    if (news) changed();
  };
  try {
    take(await invoke<{ id: number; duration: number | null }[]>("video_durations", { cachedOnly: true }));
    if (Date.now() - lengthsAsked < 2 * 60_000) return;
    lengthsAsked = Date.now();
    take(await call<{ id: number; duration: number | null }[]>("video_durations", { cachedOnly: false }, { background: true }));
  } catch {
    // Sin duraciones: los vídeos se ven igual, con su ▶ sin tiempo.
  }
}

/** Al cerrar sesión: nada de la cuenta anterior. */
export function forgetAccount() {
  later = false;
  setConnection("ok");
  forgetThumbnails();
  links = null;
  lengths.clear();
  lengthsAsked = 0;
}
