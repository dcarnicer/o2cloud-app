// Las subidas: la cola del backend (los mismos comandos que el escritorio) y
// lo que iOS deja hacer con ella, seguidas mientras la app está abierta; el
// indicador sobre las pestañas y el aviso del final. Lo que se cuenta se
// decide en queue.ts; la hoja está en uploads-sheet.ts.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Cleanup } from "../src/cleanup.ts";
import { change, currentConnection, onConnection, renewQuietly } from "./backend.ts";
import { button, el, icon, say } from "./dom.ts";
import { kindOf, type FileKind } from "./files.ts";
import { note } from "./log.ts";
import {
  Batch,
  Pace,
  mixCount,
  nothingBeyond,
  sections,
  stateOf,
  tallyText,
  uploadJobs,
  waitingCopies,
  wordsOf,
  type Beyond,
  type Job,
  type Progress,
  type QueueView,
  type Sections,
  type State,
  type Tally,
  type UploadSpec,
  type Uploads,
  type Words,
} from "./queue.ts";
import { toast } from "./sheets.ts";
import { noteUploaded, setUploadsBar, type Uploaded } from "./shell.ts";

// ---------- Cómo está ----------

let jobs: Job[] = [];
let paused: QueueView["paused"] = null;
let system: Uploads = { mobile_data: false, once: false, network: "wifi", held: null };
let running: Progress | null = null;
let batch = new Batch();
let pace = new Pace();
/** Las que se han quitado y el backend aún no ha soltado: ya no se ven. */
const removing = new Set<string>();
/** Han fallado o piden que se elija, y no se ha abierto Subidas desde entonces. */
let unseen = 0;

/** Qué ha cambiado: la cola, o solo cómo va la que está subiendo. */
export type News = "queue" | "progress";
const watchers = new Set<(news: News) => void>();

/** Avisa de cada cambio, sin prisa: a lo sumo cuatro veces por segundo. */
export function onUploads(watcher: (news: News) => void): () => void {
  watchers.add(watcher);
  return () => watchers.delete(watcher);
}

const tellAll = (news: News) => {
  for (const watcher of watchers) watcher(news);
};

export interface Now {
  parts: Sections;
  running: Progress | null;
  state: State;
  words: Words;
  /** Lo que lleva la tanda (0 a 1), si se puede medir. */
  part: number | null;
}

function stateNow(): State {
  const live = jobs.some((job) => job.state === "running" && !removing.has(job.id));
  return stateOf({ paused, running: live, left: batch.left, uploads: system, offline: currentConnection() === "offline" });
}

export function uploadsNow(): Now {
  const state = stateNow();
  const words = wordsOf(state, batch, running, pace.speed(Date.now()), system.held);
  const bytes = batch.bytes(running);
  // Sin saber lo que ocupan todas, por cuántas van.
  const part = !batch.left ? null : bytes?.total ? bytes.done / bytes.total : (batch.at - 1) / batch.total;
  return { parts: sections(jobs, removing), running, state, words, part };
}

/** Lo que la copia automática aún no ha puesto en la cola (backup.ts). */
export function setBeyond(more: Beyond) {
  batch.beyond(more);
  beyond = more;
  if (active) tellAll("queue");
}
let beyond: Beyond = nothingBeyond();
export const beyondNow = () => beyond;

/** Los archivos que esperan ocupan sitio en el iPhone: su copia. */
export const copiesNow = () => waitingCopies(jobs.filter((job) => !removing.has(job.id)));

/** En Inicio, junto a «Subidas». */
export function uploadsValue(): string {
  const state = stateNow();
  const many = (count: number) => count.toLocaleString("es-ES");
  if (state === "running") return `${many(batch.at)} de ${many(batch.total)}`;
  if (state !== "none") return state === "user" ? "en pausa" : `${many(batch.left)} en espera`;
  const parts = sections(jobs, removing);
  const stuck = parts.failed.length + parts.conflicts.length + parts.waiting.length;
  return stuck ? `${many(stuck)} sin subir` : "";
}

// ---------- Lo que llega del backend ----------

let started = false;
/** Hay sesión: sin ella, lo que pase en la cola no se cuenta. */
let active = false;
let latest: QueueView | null = null;
let timer = 0;
let ticking = 0;
let heard = 0;

/** Desde que hay sesión: lee la cola y la sigue. */
export function startUploads() {
  active = true;
  if (!started) {
    started = true;
    void listen<QueueView>("queue-changed", ({ payload }) => {
      heard++;
      latest = payload;
      // Con miles, la cola entera llega muy seguido: se mira la última.
      if (active && !document.hidden) timer ||= window.setTimeout(take, 200);
    });
    void listen<Progress>("transfer-progress", ({ payload }) => {
      if (document.hidden || (payload.kind !== "upload" && payload.id !== running?.id)) return;
      if (!jobs.some((job) => job.id === payload.id)) return;
      running = payload;
      pace.note(payload, Date.now());
      ticking ||= window.setTimeout(() => {
        ticking = 0;
        tellAll("progress");
        drawBar();
      }, 400);
    });
    void listen<Uploads>("ios-uploads-changed", ({ payload }) => takeSystem(payload));
    document.addEventListener("visibilitychange", () => !document.hidden && active && void read());
    onConnection((now) => {
      if (now === "ok") triedSession = false;
      if (active) changed();
    });
  }
  onUploads(drawBar);
  void forgetOldOnce();
  void read();
}

/** Al cerrar sesión: la cola es de la cuenta y se queda en el backend, a la
 * espera de que se vuelva a entrar en ella. */
export function stopUploads() {
  active = false;
  window.clearTimeout(timer);
  window.clearTimeout(again);
  window.clearTimeout(saying);
  timer = saying = 0;
  watchers.clear();
  setUploadsBar(null);
  bar = null;
  jobs = [];
  running = null;
  batch = new Batch();
  beyond = nothingBeyond();
  pace = new Pace();
  unseen = 0;
  said = "none";
  removing.clear();
  since = nothing();
  toSeeAgain = nothing();
}

/** Lo que haya pasado sin que se oyera: al abrir la app y al volver a ella. */
async function read() {
  const before = heard;
  try {
    const [view, now] = await Promise.all([invoke<QueueView>("queue_view"), invoke<Uploads>("ios_uploads")]);
    if (!active) return;
    system = now;
    // Lo que se haya oído mientras tanto es más nuevo.
    if (heard === before) latest = view;
    take();
  } catch (error) {
    note("queue_view", error);
  }
}

function takeSystem(now: Uploads) {
  system = now;
  if (active) changed();
}

function take() {
  window.clearTimeout(timer);
  timer = 0;
  if (!latest) return;
  jobs = uploadJobs(latest);
  paused = latest.paused;
  latest = null;
  if (!jobs.some((job) => job.id === running?.id && job.state === "running")) running = null;
  const { uploaded, ended } = batch.follow(jobs, removing);
  const there = new Set(jobs.map((job) => job.id));
  for (const id of removing) if (!there.has(id)) removing.delete(id);
  if (uploaded.length) noteUploaded(gather(uploaded), true);
  if (ended) finish(ended);
  changed();
}

let said: State = "none";
let triedSession = false;

/** Lo que tarda la cola en acabar de cambiar: al caducar la sesión, la que
 * estaba subiendo vuelve a su sitio un poco después. */
const SETTLED_MS = 500;
let saying = 0;

/** A VoiceOver, cuando empieza, se para o sigue: no a cada archivo. */
function announce() {
  saying = 0;
  const { state, words } = uploadsNow();
  if (state === said || state === "starting") return;
  if (state !== "none" && state !== "user") say(state === "running" && said === "user" ? "Las subidas siguen" : words.short);
  said = state;
}

function changed() {
  const state = stateNow();
  if (state !== "session") triedSession = false;
  else if (!triedSession) {
    // Muchas veces se renueva sola; si no, lo pide el aviso de abajo.
    triedSession = true;
    void renewQuietly();
  }
  if (state === "none") pace.reset();
  if (state !== said) saying ||= window.setTimeout(announce, SETTLED_MS);
  tellAll("queue");
}

// ---------- Al acabar ----------

interface Arrived extends Uploaded {
  paths: Set<string>;
  kinds: Set<FileKind>;
}
const nothing = (): Arrived => ({ paths: new Set(), kinds: new Set() });

/** Lo subido desde el último aviso, para lo que se tenga que poner al día. */
let since = nothing();

/** O2 tarda un poco en enseñar lo último: se vuelve a mirar, como en el escritorio. */
const AGAIN_MS = 20_000;
let again = 0;
let toSeeAgain = nothing();

function gather(uploaded: Job[]): Uploaded {
  for (const { spec, name } of uploaded) {
    since.paths.add(spec.folder_path.replace(/\/+$/, "") || "/");
    since.kinds.add(kindOf(name));
  }
  return since;
}

function finish(tally: Tally) {
  const stuck = tally.failed + tally.conflicts;
  const text = tallyText(tally);
  if (!text) return;
  if (watching) say(text);
  else {
    unseen += stuck;
    toast(text, {
      // Una foto sube en un momento: lo que se ha dicho al elegirla (que hay
      // otras que no se han podido leer) aún está puesto, y hay que leerlo.
      joins: true,
      error: !!tally.failed && !mixCount(tally.uploaded),
      ...(stuck ? { action: { label: "Ver", run: () => openSheet() } } : {}),
    });
  }
  if (!mixCount(tally.uploaded)) return;
  noteUploaded(since);
  for (const path of since.paths) toSeeAgain.paths.add(path);
  for (const kind of since.kinds) toSeeAgain.kinds.add(kind);
  since = nothing();
  window.clearTimeout(again);
  again = window.setTimeout(() => {
    noteUploaded(toSeeAgain);
    toSeeAgain = nothing();
  }, AGAIN_MS);
}

// ---------- Lo que se le pide ----------

export type NewJob = Pick<Job, "id" | "name" | "size"> & { spec: UploadSpec };

const newId = () => crypto.randomUUID?.() ?? `t-${Date.now()}-${Math.random().toString(36).slice(2)}`;

export const newJob = (spec: UploadSpec, name: string, size: number): NewJob => ({ id: newId(), spec, name, size });

export async function addUploads(list: NewJob[]) {
  batch.expect(list);
  try {
    await change<void>("queue_add", { jobs: list });
  } catch (error) {
    batch.expect(list, true);
    throw error;
  }
}

export const pauseUploads = () => invoke("queue_pause");
export const resumeUploads = () => invoke("queue_resume");
export const retryUploads = (ids: string[]) => invoke("queue_retry", { ids });
export const clearUploaded = () => invoke("queue_clear_finished");

/** Quita `list` de la cola, todas a la vez, y dice qué ha sido de sus partes.
 * Dejan de verse ya; si no se pueden quitar, vuelven y se dice por qué. */
export async function removeUploads(list: Job[]): Promise<Cleanup> {
  const ids = list.map((job) => job.id);
  for (const id of ids) removing.add(id);
  tellAll("queue");
  try {
    return await invoke<Cleanup>("queue_remove_many", { ids });
  } catch (error) {
    for (const id of ids) removing.delete(id);
    tellAll("queue");
    throw error;
  }
}

/** La respuesta a «ya hay otro con ese nombre»: sobrescribirlo es subirlo
 * otra vez, diciéndolo; omitirlo es no subirlo. */
export async function answerConflicts(list: Job[], overwrite: boolean) {
  if (overwrite) {
    // Primero la nueva: la copia del iPhone no se queda sin nadie que la use.
    await addUploads(
      list.flatMap((job) =>
        job.spec.kind === "upload_path"
          ? [newJob({ kind: "upload_path", path: job.spec.path, folder_id: job.spec.folder_id, folder_path: job.spec.folder_path, on_conflict: "overwrite" }, job.name, job.size)]
          : [],
      ),
    );
  }
  for (const { id } of list) await invoke("queue_conflicts_answered", { id });
  if (!overwrite) await discardFiles(list.map((job) => (job.spec.kind === "upload_path" ? job.spec.path : "")));
}

/** Lo elegido que no se va a subir: fuera su copia del iPhone. */
export async function discardFiles(paths: string[]) {
  const copies = paths.filter(Boolean);
  if (!copies.length) return;
  await invoke("ios_discard_files", { paths: copies }).catch((error) => note("ios_discard_files", error));
}

// ---------- Con datos móviles ----------

/** Hasta la 0.1.0, «Subir ahora» se recordaba aquí. Si se quedó a medias, no
 * vale para siempre: eso se elige en Ajustes. */
async function forgetOldOnce() {
  const OLD = "cumulo.ios.mobile-once";
  try {
    if (localStorage.getItem(OLD) !== "1") return;
    await setMobileData(false);
    localStorage.removeItem(OLD);
  } catch (error) {
    note("ios_uploads_mobile_data", error);
  }
}

/** Lo elegido en Ajustes. */
export const mobileAllowed = () => system.mobile_data && !system.once;

/** `justNow`: solo para lo elegido que hay en la cola, hasta que suba. Lo de
 * la copia automática sigue esperando a la Wi‑Fi. */
export async function setMobileData(allow: boolean, justNow = false) {
  const once = allow && justNow;
  await invoke("ios_uploads_mobile_data", { allow, once });
  system = { ...system, mobile_data: allow, once };
  changed();
}

/** Lo que iOS dice ahora de la red, y no lo último que se oyó. */
export async function systemNow(): Promise<Uploads> {
  try {
    system = await invoke<Uploads>("ios_uploads");
  } catch (error) {
    note("ios_uploads", error);
  }
  return system;
}

export const isPaused = () => paused === "user";
export const waitsForWifi = () => stateNow() === "wifi";

// ---------- El indicador ----------

let openSheet: () => void = () => {};
/** La hoja está abierta: lo que pasa se ve en ella. */
let watching = false;

/** La hoja de Subidas dice cómo se abre: la usa este archivo, y ella a él. */
export function setUploadsSheet(open: () => void) {
  openSheet = open;
}

export const showUploads = () => openSheet();

export function watchUploads(on: boolean) {
  watching = on;
  if (on) unseen = 0;
  drawBar();
}

let bar: { root: HTMLElement; text: HTMLElement; fill: HTMLElement; mark: HTMLElement } | null = null;

function buildBar() {
  const text = el("span", "uploads-bar-text");
  const fill = el("span", "");
  const mark = el("span", "uploads-bar-mark");
  const root = button(
    "uploads-bar",
    "",
    () => openSheet(),
    el("span", "mini-progress", fill),
    mark,
    text,
    el("span", "visually-hidden", ". Ver las subidas"),
    icon("chevron-right", "md"),
  );
  return { root, text, fill, mark };
}

function drawBar() {
  const { state, words, part, parts } = uploadsNow();
  const stuck = Math.min(unseen, parts.failed.length + parts.conflicts.length);
  if (state === "none" && !stuck) {
    if (bar) setUploadsBar(null);
    bar = null;
    return;
  }
  if (!bar) {
    bar = buildBar();
    setUploadsBar(bar.root);
  }
  const problem = state === "none";
  const line = problem ? `${stuck.toLocaleString("es-ES")} sin subir` : words.short;
  if (bar.text.textContent !== line) bar.text.textContent = line;
  const mark = problem ? "circle-alert" : state === "running" || state === "starting" ? "cloud-upload" : state === "user" ? "pause" : "clock";
  if (bar.mark.dataset.icon !== mark) {
    bar.mark.dataset.icon = mark;
    bar.mark.replaceChildren(icon(mark, "md"));
  }
  bar.root.classList.toggle("is-problem", problem);
  bar.fill.style.transform = `scaleX(${problem || part == null ? 0 : part})`;
}
