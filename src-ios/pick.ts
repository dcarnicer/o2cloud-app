// Elegir qué subir: el selector de fotos o el de archivos de iOS, el permiso
// de Fotos, y lo que hay que decidir antes, solo si hay algo que decidir. Con
// una foto nueva y Wi‑Fi, elegirla es todo lo que hay que hacer.

import { invoke } from "@tauri-apps/api/core";
import { agree, plural } from "../src/counts.ts";
import { call, withId, type Place } from "./backend.ts";
import { el, icon, say } from "./dom.ts";
import { lastSegment } from "./files.ts";
import { note } from "./log.ts";
import { chooseUploadFolder } from "./move.ts";
import { ANDROID, PHONE } from "./phone.ts";
import { mixCount, mixOf, mixText, placesText, sizeText, splitChosen, type Match } from "./queue.ts";
import { actionSheet, askSheet, openSheet, sayError, toast, type Action } from "./sheets.ts";
import {
  addUploads,
  discardFiles,
  isPaused,
  mobileAllowed,
  newJob,
  resumeUploads,
  setMobileData,
  systemNow,
  waitsForWifi,
  type NewJob,
} from "./uploads.ts";

interface PickedPhoto {
  asset_id: string;
  name: string;
  /** 0: no se sabe. */
  size: number;
  kind: "image" | "video";
  /** Cuándo se hizo, en milisegundos: ayuda a reconocer la que ya está. */
  date?: number | null;
}

interface PickedFile {
  path: string;
  name: string;
  size: number;
}

const openIosSettings = () => void invoke("ios_open_settings").catch((error) => sayError(error, "No se han abierto los ajustes"));

/** Un selector a la vez: iOS no enseña dos, y dos toques seguidos los pedirían. */
let picking = false;

async function once(work: () => Promise<void>, problem: string) {
  if (picking) return;
  picking = true;
  try {
    await work();
  } catch (error) {
    sayError(error, problem);
  } finally {
    picking = false;
  }
}

// ---------- Fotos ----------

const ONLY_SOME = "Cúmulo solo ve algunas de tus fotos";

async function canSeePhotos(): Promise<boolean> {
  type Access = { status: string };
  let { status } = await invoke<Access>("photos_access_status");
  if (status === "not_determined") ({ status } = await invoke<Access>("photos_request_access"));
  if (status === "authorized" || status === "limited") return true;
  if (status === "restricted") {
    const sheet = openSheet({ title: `Este ${PHONE} no deja usar tus fotos`, done: "Entendido" });
    sheet.content.append(el("p", "sheet-text", `Lo impide ${ANDROID ? "" : "«Tiempo de uso» o "}quien gestiona el ${PHONE}. Los archivos sí se pueden subir.`));
  } else {
    actionSheet({
      title: "Cúmulo no puede leer tus fotos",
      message: "Dale acceso a Fotos en Ajustes y vuelve a intentarlo. Solo se suben las que elijas.",
      actions: [{ label: "Abrir Ajustes", icon: "settings", run: openIosSettings }],
    });
  }
  return false;
}

/** Sube las fotos que se elijan. Siempre a la raíz: ahí van las que
 * sincroniza el móvil, y así salen todas en Cámara. */
export const uploadPhotos = () =>
  once(async () => {
    if (!(await canSeePhotos())) return;
    const { photos, unreadable } = await invoke<{ photos: PickedPhoto[]; unreadable: number }>("ios_pick_photos");
    if (!photos.length) {
      if (unreadable) {
        actionSheet({
          title: ONLY_SOME,
          message: `Y ${agree(unreadable, "la que has elegido no está", "las que has elegido no están")} entre ellas. En Ajustes puedes darle acceso a todas o añadir más.`,
          actions: [{ label: "Abrir Ajustes", icon: "settings", run: openIosSettings }],
        });
      }
      return;
    }
    const jobs = photos.map((photo) => newJob({ kind: "upload_photo", asset_id: photo.asset_id, folder_id: null, folder_path: "" }, photo.name, photo.size));
    const look = async () => {
      // Sin saber lo que ocupa no se la puede reconocer: lo mira la cola al subirla.
      const assets = photos.flatMap(({ asset_id: id, name, size, kind, date }) =>
        size > 0 ? [{ id, name, size, date: date ?? null, media_type: kind === "video" ? "video" : "photo" }] : [],
      );
      if (!assets.length) return new Map<string, Match>();
      const found = await call<(Match & { asset_id: string })[]>("library_match_photos", { assets, folderId: null, folderPath: "" }, { background: true });
      const byAsset = new Map(found.map((match) => [match.asset_id, match]));
      return new Map(photos.flatMap((photo, at) => (byAsset.has(photo.asset_id) ? [[jobs[at].id, byAsset.get(photo.asset_id)!]] : [])));
    };
    await upload(jobs, look, "Cámara", unreadable);
  }, "No se han podido subir las fotos");

// ---------- Archivos ----------

/** Sube los archivos que se elijan a `place`; sin él, pregunta a qué carpeta. */
export const uploadFiles = (place?: Place) =>
  once(async () => {
    const files = await invoke<PickedFile[]>("ios_pick_files");
    if (!files.length) return;
    const drop = () => discardFiles(files.map((file) => file.path));
    try {
      const size = sizeText(files.map((file) => file.size));
      const what = files.length === 1 ? `«${files[0].name}»` : plural(files.length, "archivo", "archivos");
      const chosen = place ?? (await chooseUploadFolder([what, size].filter(Boolean).join(" · ")));
      if (!chosen) return void (await drop());
      const { id, path, title } = await withId(chosen);
      const folder = { folder_id: id, folder_path: path ?? `/${title}` };
      const jobs = files.map((file) => newJob({ kind: "upload_path", path: file.path, ...folder }, file.name, file.size));
      const look = async () => {
        const found = await call<(Match & { path: string })[]>(
          "library_check_paths",
          { paths: files.map((file) => file.path), folderId: folder.folder_id, folderPath: folder.folder_path, progressId: null },
          { background: true },
        );
        const byPath = new Map(found.map((match) => [match.path, match]));
        return new Map(files.flatMap((file, at) => (byPath.has(file.path) ? [[jobs[at].id, byPath.get(file.path)!]] : [])));
      };
      await upload(jobs, look, folder.folder_path === "/" ? "O2 Cloud" : `«${lastSegment(folder.folder_path)}»`, 0);
    } catch (error) {
      await drop();
      throw error;
    }
  }, "No se han podido subir los archivos");

// ---------- Antes de subir ----------

/** Lo que se espera por saber si ya están antes de decir que se está mirando. */
const PATIENCE_MS = 700;

/** Mira si ya están en O2. Si tarda, lo dice y deja subirlas sin esperar: la
 * cola también lo mira antes de subir cada una. `null`: se ha cancelado. */
function lookFirst(look: () => Promise<Map<string, Match>>): Promise<Map<string, Match> | null> {
  return new Promise((resolve) => {
    let menu: { close(): void } | null = null;
    let settled = false;
    const settle = (found: Map<string, Match> | null) => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timer);
      menu?.close();
      resolve(found);
    };
    const timer = window.setTimeout(() => {
      menu = actionSheet({
        header: el("div", "up-looking", icon("loader-circle", "lg")),
        title: "Mirando si ya están en O2 Cloud…",
        actions: [{ label: "Subir sin mirar", icon: "cloud-upload", run: () => settle(new Map()) }],
        onCancel: () => settle(null),
      });
    }, PATIENCE_MS);
    look().then(settle, (error) => {
      note("library", error);
      settle(new Map());
    });
  });
}

const pathsOf = (jobs: NewJob[]) => jobs.flatMap(({ spec }) => (spec.kind === "upload_path" ? [spec.path] : []));

/** Pone `jobs` en la cola, menos lo que ya está en O2 y lo que se diga que no.
 * `where`: a dónde van, como se dice («Cámara», «Viajes»). */
async function upload(jobs: NewJob[], look: () => Promise<Map<string, Match>>, where: string, unreadable: number) {
  const matches = await lookFirst(look);
  if (!matches) return discardFiles(pathsOf(jobs));
  const split = splitChosen(jobs, (job) => matches.get(job.id));
  let going = split.fresh;
  if (split.elsewhere.length) {
    const answer = await askAgain(jobs, split);
    if (!answer) return discardFiles(pathsOf(jobs));
    if (answer === "all") going = jobs.filter((job) => !split.here.includes(job));
  }
  const left = jobs.filter((job) => !going.includes(job));
  if (!going.length) {
    await discardFiles(pathsOf(left));
    return tell([alreadyThere(split.here, where, true)], unreadable);
  }
  const network = await askNetwork(going);
  if (!network) return discardFiles(pathsOf(jobs));
  await addUploads(going);
  await discardFiles(pathsOf(left));
  // Después de ponerlas: el permiso «solo por esta vez» dura lo que la cola.
  if (network !== "ok") await setMobileData(network === "now", true).catch((error) => note("ios_uploads_mobile_data", error));
  const mix = mixOf(going);
  say(`${mixText(mix)} por subir`);
  tell([split.here.length ? alreadyThere(split.here, where, false) : "", isPaused() ? "Las subidas están en pausa" : ""], unreadable);
}

/** «3 fotos ya estaban en Cámara: no se suben otra vez». */
function alreadyThere(here: NewJob[], where: string, all: boolean): string {
  const mix = mixOf(here);
  const count = mixCount(mix);
  if (all) return `Ya ${agree(count, "está", "están")} en ${where}: no se ${agree(count, "sube", "suben")} otra vez`;
  return `${mixText(mix)} ya ${agree(count, "estaba", "estaban")} en ${where}`;
}

/** Hay copias en otras carpetas: subirlas ahí también, o solo las demás. */
function askAgain(jobs: NewJob[], split: { fresh: NewJob[]; elsewhere: NewJob[]; where: string[] }): Promise<"fresh" | "all" | null> {
  const many = split.elsewhere.length;
  const mix = mixText(mixOf(split.elsewhere));
  const rest = mixText(mixOf(split.fresh));
  return askSheet({
    title: many === jobs.length ? (many === 1 ? "Ya está en O2 Cloud" : "Ya están en O2 Cloud") : `${mix} ya ${agree(many, "está", "están")} en O2 Cloud`,
    message: `En ${placesText(split.where)}.`,
    cancel: split.fresh.length ? "Cancelar" : "No subir",
    choices: [
      ...(split.fresh.length ? [{ key: "fresh" as const, label: "Subir solo lo nuevo", detail: rest, icon: "cloud-upload" as const }] : []),
      { key: "all" as const, label: split.fresh.length ? "Subir todo" : "Subir otra copia", detail: split.fresh.length ? "Quedará otra copia de lo que ya está" : undefined, icon: "copy" as const },
    ],
  });
}

/** Con datos móviles, y sin haberlo permitido en Ajustes: ahora o con Wi‑Fi.
 * `ok`: nada que preguntar. */
async function askNetwork(jobs: NewJob[]): Promise<"ok" | "now" | "wait" | null> {
  const { network } = await systemNow();
  // Si ya hay otras esperando a la Wi‑Fi, ya se ha elegido esperar.
  if (network !== "mobile" || mobileAllowed() || waitsForWifi()) return "ok";
  const mix = mixOf(jobs);
  const size = sizeText(jobs.map((job) => job.size));
  return askSheet({
    title: "Estás con datos móviles",
    message: size ? `${mixText(mix)}: ${size} de tu tarifa.` : `${mixText(mix)}. No se sabe cuánto ocupan.`,
    choices: [
      { key: "wait", label: "Esperar a la Wi‑Fi", detail: "La subida empieza sola en cuanto haya", icon: "wifi" },
      { key: "now", label: "Subir ahora", detail: "Solo por esta vez", icon: "cloud-upload" },
    ],
  });
}

/** Lo que ha quedado fuera o hay que saber, en un solo aviso. */
function tell(parts: string[], unreadable: number) {
  const said = parts.filter(Boolean);
  let action: Pick<Action, "label"> & { run: () => void } | undefined;
  if (unreadable) {
    said.push(`${ONLY_SOME}: ${plural(unreadable, "no se ha podido leer", "no se han podido leer")}`);
    action = { label: "Ajustes", run: openIosSettings };
  } else if (isPaused() && said.length) {
    action = { label: "Seguir", run: () => void resumeUploads().catch((error) => sayError(error)) };
  }
  if (said.length) toast(said.join(". "), { action, stays: true });
}
