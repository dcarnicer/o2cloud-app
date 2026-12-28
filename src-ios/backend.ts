// Lo que la interfaz le pide al backend (los mismos comandos que el
// escritorio: src-tauri/src/commands.rs): la sesión, los listados, las
// miniaturas y los enlaces de los vídeos.

import { invoke } from "@tauri-apps/api/core";
import { isSessionError } from "../src/session.ts";
import { say } from "./dom.ts";
import type { FileEntry, FolderEntry, Track, VirtualEntry } from "./files.ts";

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

// ---------- La sesión ----------

/** El servicio de la sesión: cada cambio en la cuenta lo lleva, y el backend
 * lo rechaza si la sesión es ya de otro. */
let service = "o2";

export const currentService = () => service;

export function noteStatus(status: Status) {
  if (status.service) service = status.service;
}

let loggingIn: Promise<void> | null = null;

/** Un solo inicio de sesión a la vez, lo pida quien lo pida. */
export function logIn(): Promise<void> {
  loggingIn ??= invoke<Status>("login", { service: "o2", method: "web" })
    .then((status) => {
      if (status) noteStatus(status);
    })
    .finally(() => {
      loggingIn = null;
    });
  return loggingIn;
}

/** `work`, y otra vez con una sesión nueva si la que había ha caducado. */
export async function withSession<T>(work: () => Promise<T>): Promise<T> {
  try {
    return await work();
  } catch (error) {
    if (!isSessionError(String(error))) throw error;
  }
  say("Renovando la sesión");
  await logIn();
  return work();
}

/** Un comando del backend, con la sesión renovada si hace falta. */
export function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return withSession(() => invoke<T>(command, args));
}

/** Un comando que cambia la cuenta: lleva el servicio de la sesión. */
export function change<T>(command: string, args: Record<string, unknown>): Promise<T> {
  return call<T>(command, { ...args, service });
}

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
    void call<Thumbnail[]>("file_thumbnails", { ids })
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
    take(await call<{ id: number; duration: number | null }[]>("video_durations", { cachedOnly: false }));
  } catch {
    // Sin duraciones: los vídeos se ven igual, con su ▶ sin tiempo.
  }
}

/** Al cerrar sesión: nada de la cuenta anterior. */
export function forgetAccount() {
  forgetThumbnails();
  links = null;
  lengths.clear();
  lengthsAsked = 0;
}
