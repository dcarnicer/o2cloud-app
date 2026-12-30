// Las subidas, sin pantalla (`npm run test:web`): la cola como la da el
// backend (src-tauri/src/queue.rs), cómo se reparte y cómo se cuenta: por
// cuál va, cuánto le queda, qué la para y cómo ha acabado una tanda.

import { agree, plural } from "../src/counts.ts";
import { aboutDuration, amountText } from "../src/transfer-rate.ts";
import { explain } from "./errors.ts";
import { formatDay, formatSize, kindOf, lastSegment } from "./files.ts";
import { PHONE, SYSTEM } from "./phone.ts";

// ---------- Lo que da el backend ----------

/** Un archivo que O2 ya tiene con otro tamaño (types.rs: UploadConflict). */
export interface Conflict {
  local: string;
  name: string;
  size: number;
  modified?: string | null;
  cloud: { size: number; modified?: string | null };
}

export type UploadSpec =
  | {
      kind: "upload_path";
      path: string;
      folder_id: number | null;
      folder_path: string;
      on_conflict?: "overwrite" | null;
      known_sha256?: string | null;
    }
  /** `auto`: la ha puesto la copia automática (backup.ts). */
  | { kind: "upload_photo"; asset_id: string; folder_id: null; folder_path: string; auto?: boolean };

export interface Job {
  id: string;
  spec: UploadSpec;
  name: string;
  /** 0: no se sabe. */
  size: number;
  state: "queued" | "running" | "waiting" | "done" | "failed";
  message: string;
  /** Lo que ha llegado a medias, de un archivo que va en partes. */
  partials?: { name: string }[];
  conflicts?: Conflict[];
  /** Espera a una sesión de su cuenta: la de ahora es otra. */
  waits_for?: string;
}

export interface QueueView {
  jobs: { id: string; spec: { kind?: string } }[];
  paused: "user" | "session" | "session_unreadable" | null;
}

/** Cómo va lo que se está subiendo (types.rs: TransferProgress). */
export interface Progress {
  id: string;
  kind: string;
  phase: string;
  bytes_done: number;
  bytes_total: number;
  message: string;
}

/** Lo que decide iOS de las subidas (`ios_uploads`). */
export interface Uploads {
  mobile_data: boolean;
  /** Solo lo elegido a mano, y hasta que acabe de subir. */
  once: boolean;
  network: "wifi" | "mobile" | "none";
  /** Por qué no empieza la siguiente, si no es cosa de quien usa la app. */
  held: "network" | "background" | null;
}

/** En la cola también van los movimientos por partes (move.ts). */
export function uploadJobs(view: QueueView): Job[] {
  return view.jobs.filter((job): job is Job => job.spec.kind === "upload_path" || job.spec.kind === "upload_photo");
}

const pending = (job: Job) => job.state === "queued" || job.state === "running";

/** La ha puesto la copia automática, no quien usa la app. */
export const isAuto = (job: Pick<Job, "spec">) => job.spec.kind === "upload_photo" && !!job.spec.auto;

/** Se preguntó por su otra versión y ya se ha contestado: si se sobrescribe,
 * lo cuenta la subida nueva. */
const answered = (job: Job) => job.state === "done" && !job.conflicts?.length && /otra versión en O2: elige/.test(job.message);

const wasThere = (job: Job) => /^Ya estaba/.test(job.message);

export interface Sections {
  conflicts: Job[];
  failed: Job[];
  running: Job[];
  waiting: Job[];
  done: Job[];
}

export function sections(jobs: Job[], removing: ReadonlySet<string> = new Set()): Sections {
  const parts: Sections = { conflicts: [], failed: [], running: [], waiting: [], done: [] };
  for (const job of jobs) {
    if (removing.has(job.id) || answered(job)) continue;
    if (job.conflicts?.length) parts.conflicts.push(job);
    else if (job.state === "failed") parts.failed.push(job);
    else if (job.state === "running") parts.running.push(job);
    else if (job.state === "done") parts.done.push(job);
    else parts.waiting.push(job);
  }
  // Lo último, arriba.
  parts.done.reverse();
  return parts;
}

/** Lo que ocupan en el teléfono las copias de los archivos elegidos: las de
 * los que aún no han subido. Las fotos se leen de Fotos al subirlas. */
export function waitingCopies(jobs: Job[]): { count: number; bytes: number } {
  const kept = jobs.filter((job) => job.spec.kind === "upload_path" && (job.state !== "done" || job.conflicts?.length));
  return { count: kept.length, bytes: kept.reduce((sum, job) => sum + job.size, 0) };
}

// ---------- Cómo se llama lo que se sube ----------

/** Cuántas cosas de cada clase: «3 fotos», «5 fotos y vídeos», «8 archivos». */
export interface Mix {
  photos: number;
  videos: number;
  files: number;
}

export const noMix = (): Mix => ({ photos: 0, videos: 0, files: 0 });
export const mixCount = (mix: Mix) => mix.photos + mix.videos + mix.files;

type Named = Pick<Job, "spec" | "name">;

function addTo(mix: Mix, job: Named) {
  if (job.spec.kind !== "upload_photo") mix.files++;
  else if (kindOf(job.name) === "video") mix.videos++;
  else mix.photos++;
}

export function mixOf(jobs: Iterable<Named>): Mix {
  const mix = noMix();
  for (const job of jobs) addTo(mix, job);
  return mix;
}

export function mixText(mix: Mix): string {
  const { photos, videos, files } = mix;
  if (files) return plural(photos + videos + files, "archivo", "archivos");
  if (!videos) return plural(photos, "foto", "fotos");
  if (!photos) return plural(videos, "vídeo", "vídeos");
  return `${(photos + videos).toLocaleString("es-ES")} fotos y vídeos`;
}

/** «subida», «subidos»…: `stem` («subid»), como toque con lo que se cuenta. */
export function mixAgree(mix: Mix, stem: string): string {
  const many = mixCount(mix) === 1 ? "" : "s";
  return `${stem}${mix.photos && !mix.videos && !mix.files ? "a" : "o"}${many}`;
}

/** Lo que ocupan, si se sabe de alguna: «12 MB», «más de 12 MB». */
export function sizeText(sizes: number[]): string {
  const known = sizes.filter((size) => size > 0);
  if (!known.length) return "";
  const total = formatSize(known.reduce((sum, size) => sum + size, 0));
  return known.length < sizes.length ? `más de ${total}` : total;
}

// ---------- Una tanda ----------

/** Cómo ha acabado una tanda. */
export interface Tally {
  uploaded: Mix;
  /** Ya estaban en O2: no se han vuelto a subir. */
  already: number;
  conflicts: number;
  failed: number;
}

type End = "uploaded" | "already" | "conflicts" | "failed";

/** Lo que la copia automática aún no ha puesto en la cola: entran de pocas en
 * pocas, y lo que falta son todas (ios_backup.rs: Waiting). */
export interface Beyond {
  photos: number;
  videos: number;
  bytes: number;
}
export const nothingBeyond = (): Beyond => ({ photos: 0, videos: 0, bytes: 0 });

/** Lo que se sube desde que la cola se puso en marcha hasta que se queda sin
 * nada: el «3 de 12» y el aviso del final son suyos. El backend olvida los
 * que acaban bien cuando son muchos, así que se cuentan aquí. */
export class Batch {
  private open = new Map<string, Job>();
  private closed = new Map<string, { job: Job; end: End }>();
  private added = new Set<string>();
  private more = nothingBeyond();

  /** Lo que queda por entrar en la cola. */
  beyond(more: Beyond) {
    this.more = more;
  }

  private get moreCount() {
    return this.open.size ? this.more.photos + this.more.videos : 0;
  }

  /** Se van a poner en la cola: son de la tanda aunque acaben antes de que se
   * las vea esperando. `not`: al final no se han puesto. */
  expect(list: Pick<Job, "id">[], not = false) {
    for (const { id } of list) {
      if (not) this.added.delete(id);
      else this.added.add(id);
    }
  }

  /** La cola, como está ahora. `removed`: los que se han quitado a mano.
   * Devuelve lo recién subido y, si ya no queda nada, cómo ha ido. */
  follow(jobs: Job[], removed: ReadonlySet<string> = new Set()): { uploaded: Job[]; ended: Tally | null } {
    const now = new Map(jobs.map((job) => [job.id, job]));
    const uploaded: Job[] = [];
    for (const job of this.added.size ? jobs : []) if (this.added.delete(job.id)) this.open.set(job.id, job);
    for (const id of this.closed.keys()) if (removed.has(id)) this.closed.delete(id);
    for (const [id, before] of this.open) {
      const job = now.get(id);
      if (job && pending(job)) continue;
      this.open.delete(id);
      // Apartada (es de otra cuenta, o su archivo no está): no es de esta tanda.
      if (removed.has(id) || job?.state === "waiting") continue;
      const end = !job ? "uploaded" : job.conflicts?.length ? "conflicts" : job.state === "failed" ? "failed" : wasThere(job) ? "already" : "uploaded";
      this.closed.set(id, { job: job ?? before, end });
      if (end === "uploaded") uploaded.push(job ?? before);
    }
    for (const job of jobs) {
      if (!pending(job)) continue;
      // Una que falló y se reintenta vuelve a contar como pendiente.
      this.closed.delete(job.id);
      this.open.set(job.id, job);
    }
    if (this.open.size || !this.closed.size) return { uploaded, ended: null };
    const ended: Tally = { uploaded: noMix(), already: 0, conflicts: 0, failed: 0 };
    for (const { job, end } of this.closed.values()) {
      if (end === "uploaded") addTo(ended.uploaded, job);
      // Que la copia automática no repita una no es noticia.
      else if (end !== "already" || !isAuto(job)) ended[end]++;
    }
    this.closed.clear();
    return { uploaded, ended };
  }

  get left() {
    return this.open.size + this.moreCount;
  }

  get total() {
    return this.left + this.closed.size;
  }

  /** Por cuál va: la tercera de doce. */
  get at() {
    return Math.min(this.closed.size + 1, this.total);
  }

  leftMix() {
    const mix = mixOf(this.open.values());
    if (this.moreCount) {
      mix.photos += this.more.photos;
      mix.videos += this.more.videos;
    }
    return mix;
  }

  leftSizes() {
    return [...[...this.open.values()].map((job) => job.size), ...(this.moreCount ? [this.more.bytes] : [])];
  }

  /** Lo que ya no queda por subir, y todo; null si no se sabe lo que ocupa alguna. */
  bytes(running: Progress | null): { done: number; total: number } | null {
    let done = 0;
    let total = 0;
    for (const { job } of this.closed.values()) {
      if (!job.size) return null;
      done += job.size;
      total += job.size;
    }
    for (const job of this.open.values()) {
      if (!job.size) return null;
      total += job.size;
      if (running?.id === job.id && running.phase === "upload") done += Math.min(running.bytes_done, job.size);
    }
    if (this.moreCount) total += this.more.bytes;
    return { done, total };
  }
}

/** El aviso del final de una tanda: uno por tanda, no uno por foto. */
export function tallyText({ uploaded, already, conflicts, failed }: Tally): string {
  const parts: string[] = [];
  const count = mixCount(uploaded);
  if (count) parts.push(`${mixText(uploaded)} ${mixAgree(uploaded, "subid")}`);
  const many = (one: number) => one.toLocaleString("es-ES");
  if (already) parts.push(already === 1 && !count ? "Ya estaba en O2 Cloud" : `${many(already)} ya ${agree(already, "estaba", "estaban")} en O2 Cloud`);
  if (conflicts) parts.push(`${many(conflicts)} ${agree(conflicts, "espera", "esperan")} a que elijas`);
  if (failed) parts.push(`${many(failed)} no se ${agree(failed, "ha", "han")} subido`);
  return parts.join(". ");
}

// ---------- A qué velocidad ----------

/** Lo mínimo que se mira antes de decir una velocidad, y lo que se recuerda. */
const PACE_MIN_MS = 8_000;
const PACE_KEPT_MS = 45_000;
/** Sin que nada se mueva este rato, la de antes ya no dice nada. */
const PACE_STALE_MS = 15_000;

/** A qué ritmo van las subidas, contando lo que pasa entre una y otra. */
export class Pace {
  private samples: { at: number; bytes: number }[] = [];
  private moved = 0;
  private last = { id: "", bytes: 0 };
  private heard = 0;

  note(item: Progress, now: number) {
    // Un rato sin saber nada es que han estado paradas (sin Wi‑Fi, con la app
    // cerrada, a la espera de reintentar): no dice a qué velocidad van.
    if (now - this.heard > PACE_STALE_MS) this.samples = [];
    this.heard = now;
    // Leer la foto, prepararla o saber que ya estaba no es subir.
    if (item.phase !== "upload" && !(item.phase === "done" && item.id === this.last.id)) return;
    const before = item.id === this.last.id && item.bytes_done >= this.last.bytes ? this.last.bytes : 0;
    this.last = { id: item.id, bytes: item.bytes_done };
    this.moved += item.bytes_done - before;
    this.samples.push({ at: now, bytes: this.moved });
    while (this.samples.length > 2 && now - this.samples[1].at > PACE_KEPT_MS) this.samples.shift();
  }

  reset() {
    this.samples = [];
    this.moved = 0;
    this.last = { id: "", bytes: 0 };
  }

  /** Bytes por segundo, cuando hay de qué fiarse. */
  speed(now: number): number | null {
    const first = this.samples[0];
    const last = this.samples.at(-1);
    if (!first || !last || now - last.at > PACE_STALE_MS || last.at - first.at < PACE_MIN_MS) return null;
    const speed = ((last.bytes - first.bytes) / (now - first.at)) * 1000;
    return speed > 0 ? speed : null;
  }
}

// ---------- Cómo está la cola ----------

export type State =
  | "none"
  | "running"
  | "starting"
  /** En pausa porque se ha pedido. */
  | "user"
  /** La sesión ha caducado. */
  | "session"
  /** iOS no deja leer la sesión. */
  | "unreadable"
  | "offline"
  | "wifi"
  /** iOS la paró al salir de la app. */
  | "background";

export function stateOf(queue: { paused: QueueView["paused"]; running: boolean; left: number; uploads: Uploads; offline: boolean }): State {
  const { paused, running, left, uploads, offline } = queue;
  if (!left) return "none";
  if (paused) return paused === "user" ? "user" : paused === "session" ? "session" : "unreadable";
  if (running) return "running";
  // También con una Wi‑Fi que no llega a O2 (ios_uploads.rs).
  if (uploads.network === "none") return "offline";
  if (uploads.held === "network" && !uploads.mobile_data) return "wifi";
  if (offline) return "offline";
  return uploads.held === "background" ? "background" : "starting";
}

export interface Words {
  /** En una línea, para el indicador. */
  short: string;
  title: string;
  detail: string;
}

/** Lo que se dice de la cola, según cómo está. */
export function wordsOf(state: State, batch: Batch, running: Progress | null, speed: number | null, held: Uploads["held"]): Words {
  const left = batch.left;
  const mix = mixText(batch.leftMix());
  const size = sizeText(batch.leftSizes());
  const what = size ? `${mix} · ${size}` : mix;
  const wait = (reason: string) => `${left.toLocaleString("es-ES")} ${agree(left, "espera", "esperan")} ${reason}`;
  const goOn = `${agree(left, "Sigue", "Siguen")} ${mixAgree(batch.leftMix(), "sol")}`;
  switch (state) {
    case "none":
      return { short: "", title: "Nada subiendo", detail: "" };
    case "running": {
      const title = batch.total === 1 ? `Subiendo ${mix}` : `Subiendo ${batch.at.toLocaleString("es-ES")} de ${batch.total.toLocaleString("es-ES")}`;
      const bytes = batch.bytes(running);
      const pace = retryOf(running) ? null : speed;
      const parts = [
        bytes && bytes.done ? amountText(formatSize(bytes.done), formatSize(bytes.total)) : size,
        bytes && pace ? timeLeft((bytes.total - bytes.done) / pace) : pace ? `${formatSize(pace)}/s` : "",
      ];
      // La que ya había empezado acaba; las demás, no con datos móviles.
      if (held === "network" && left > 1) parts.push("Las demás esperan a la Wi‑Fi");
      return { short: title, title, detail: parts.filter(Boolean).join(" · ") };
    }
    case "starting":
      return { short: `${mix} por subir`, title: "Empezando…", detail: what };
    case "user":
      return { short: `En pausa · ${mix}`, title: "En pausa", detail: what };
    case "session":
      return { short: wait("a que entres"), title: "Esperando a que entres", detail: `${what}. Tu sesión de O2 ha caducado: al entrar, ${goOn.toLowerCase()}.` };
    case "unreadable":
      return { short: wait("a que las sigas"), title: "En pausa", detail: `${what}. El ${PHONE} no ha dejado leer tu sesión de O2. Prueba a seguir.` };
    case "offline":
      return { short: wait("la conexión"), title: "Sin conexión", detail: `${what}. ${goOn} cuando vuelva.` };
    case "wifi":
      return { short: wait("a la Wi‑Fi"), title: "Esperando a la Wi‑Fi", detail: `${what}. ${goOn} al volver la Wi‑Fi.` };
    case "background":
      return { short: wait("a seguir"), title: `${SYSTEM} ha parado las subidas`, detail: `${what}. Fuera de Cúmulo, ${SYSTEM} solo deja subir un rato. ${goOn} ahora.` };
  }
}

/** Lo que queda, en palabras: «unos 4 min». */
function timeLeft(seconds: number): string {
  const text = aboutDuration(seconds);
  return text.charAt(0).toLowerCase() + text.slice(1);
}

// ---------- Una subida ----------

/** Ha fallado y espera para probar otra vez: cuándo, como lo dice el backend
 * (`retry_notice`; detrás va el error). */
const retryOf = (item: Progress | null) => (item?.phase === "upload" && /^Ha fallado; reintento/.test(item.message) ? item.message.split("\n")[0] : "");

/** Cómo va la que está subiendo, y cuánto lleva (0 a 1), si se puede medir. */
export function runningLine(job: Job, item: Progress | null): { text: string; part: number | null } {
  if (!item || item.id !== job.id) return { text: "Empezando…", part: null };
  const { phase, bytes_done: done, bytes_total: total } = item;
  const part = total > 0 && done > 0 ? Math.min(1, done / total) : null;
  if (phase === "export") {
    return part != null && part < 1
      ? { text: `Leyendo de Fotos · ${amountText(formatSize(done), formatSize(total))}`, part }
      : { text: part ? "Preparando…" : "Leyendo de Fotos…", part: null };
  }
  if (phase !== "upload") return { text: phase === "done" ? "Acabando…" : "Preparando…", part: null };
  const retry = retryOf(item);
  if (retry) return { text: retry, part: null };
  if (/comprobando una copia/.test(item.message)) return { text: "O2 está comprobando una copia reciente…", part };
  if (total > 0 && done >= total) return { text: "Enviado: O2 lo está guardando…", part: 1 };
  return { text: done ? amountText(formatSize(done), formatSize(total)) : total ? formatSize(total) : "Empezando…", part };
}

/** Adónde va un archivo; de una foto no hace falta: todas van a Cámara. */
const whereOf = (job: Job) => (job.spec.kind === "upload_path" ? lastSegment(job.spec.folder_path) : "");

/** Lo que se dice de una que espera, ha acabado o pide que se elija. */
export function jobLine(job: Job): string {
  const size = job.size > 0 ? formatSize(job.size) : "";
  if (job.conflicts?.length) {
    const { size: here, modified, cloud } = job.conflicts[0];
    const version = (bytes: number, date?: string | null) => [formatSize(bytes), formatDay(date)].filter(Boolean).join(", ");
    return `La del ${PHONE}: ${version(here, modified)}\nLa de O2 Cloud: ${version(cloud.size, cloud.modified)}`;
  }
  if (job.state === "failed") return uploadProblem(job);
  if (job.state === "waiting") {
    return job.waits_for ? "Es de otra cuenta: sigue sola al entrar con ella." : `Ya no está en el ${PHONE}. Quítalo y vuelve a elegirlo.`;
  }
  if (job.state === "done" && wasThere(job)) return "Ya estaba en O2 Cloud";
  return [whereOf(job), size].filter(Boolean).join(" · ");
}

/** Por qué no ha subido, sin el nombre que el backend le pone delante: ya
 * está en la fila. */
export function uploadProblem(job: Pick<Job, "spec" | "message">): string {
  let text = job.message;
  if (job.spec.kind === "upload_photo" && text.startsWith(`${job.spec.asset_id}: `)) text = text.slice(job.spec.asset_id.length + 2);
  text = text.replace(/^[^:\n]*\.[a-z0-9]{2,5}: /i, "");
  return explain(text || "No se ha podido subir.");
}

/** O2 no lo quiere, y no lo va a querer: reintentarlo no sirve. */
export const refused = (job: Pick<Job, "message">) => /MED-10(?:00|50)|Reintentarlo no servirá|no acepta|Ya no está en el (?:iPhone|teléfono)/.test(job.message);

/** El aviso antes de quitar una, si hay de qué avisar. */
export function removalWarning(job: Job): string | null {
  if (job.partials?.length) {
    const parts = "Lo que ha llegado a medias irá a la papelera de O2 Cloud.";
    return job.state === "failed" ? `${parts} Si la reintentas, sigue desde ahí.` : parts;
  }
  return job.state === "running" ? "Se está subiendo ahora y se cortará a medias." : null;
}

// ---------- Lo elegido, antes de subirlo ----------

/** Una copia que ya hay en O2 (library.rs: LibraryCopyView). */
export interface Copy {
  folder_path: string;
  remote_name: string;
  display_name: string;
}

export interface Match {
  in_target: boolean;
  copies: Copy[];
}

export interface Split<T> {
  fresh: T[];
  /** Ya están donde iban: el backend no las subiría otra vez. */
  here: T[];
  /** Están en otra carpeta: se puede subir otra copia. */
  elsewhere: T[];
  /** En qué carpetas están esas. */
  where: string[];
}

/** Reparte lo elegido según lo que ya hay en O2. */
export function splitChosen<T extends { name: string }>(chosen: T[], matchOf: (item: T) => Match | undefined): Split<T> {
  const split: Split<T> = { fresh: [], here: [], elsewhere: [], where: [] };
  const where = new Set<string>();
  for (const item of chosen) {
    const match = matchOf(item);
    if (!match || !match.copies.length) split.fresh.push(item);
    else if (match.in_target) split.here.push(item);
    else {
      split.elsewhere.push(item);
      for (const copy of match.copies) where.add(copyPlace(copy, item.name));
    }
  }
  split.where = [...where];
  return split;
}

/** En la raíz, las fotos y los vídeos salen en Cámara. */
function copyPlace(copy: Copy, name: string): string {
  if (copy.folder_path !== "/" && copy.folder_path !== "") return lastSegment(copy.folder_path);
  const kind = kindOf(name);
  return kind === "photo" || kind === "video" ? "Cámara" : "la carpeta principal";
}

/** «Viajes», «Viajes y Casa», «Viajes, Casa y 3 carpetas más». */
export function placesText(places: string[]): string {
  if (places.length <= 1) return places[0] ?? "";
  if (places.length === 2) return places.join(" y ");
  const more = places.length - 2;
  return `${places.slice(0, 2).join(", ")} y ${plural(more, "carpeta", "carpetas")} más`;
}
