// Lo que la interfaz del móvil sabe de los archivos, las fechas y los
// tamaños, sin DOM (`npm run test:web`).

import { plural } from "../src/counts.ts";

/** Un archivo de `list_dir` (types.rs: LogicalFile). */
export interface FileEntry {
  name: string;
  size: number;
  date: string | null;
  added: string | null;
  normal_id: number | null;
  parts: { id: number }[];
  incomplete: boolean;
  /** En partes (de la app o del CLI): varios archivos de O2 que son uno. */
  chunked?: boolean;
  cli_split?: boolean;
  manifest_id?: number | null;
  /** Dónde está, en lo que junta carpetas: Recientes, Documentos, una búsqueda. */
  folder_path?: string;
}

export interface FolderEntry {
  id: number;
  name: string;
  files: number;
  size: number;
  /** Solo en los resultados de una búsqueda. */
  path?: string;
}

/** Una carpeta que no lo es en O2: Cámara, un año, un momento, un álbum… */
export interface VirtualEntry {
  key: string;
  name: string;
  files: number;
  size: number;
  kind?: string;
  thumbnail?: string;
  preview?: string;
  face?: { x: number; y: number; w: number; h: number };
  location?: { lat: number; lon: number };
  date?: string;
  artist?: string;
  albums?: number;
  artists?: number;
}

/** Una huella de un listado: si al leerlo otra vez es la misma, no ha cambiado. */
export function printOf(entries: (Partial<FileEntry> | FolderEntry | VirtualEntry)[]): string {
  let hash = 0;
  for (const entry of entries) {
    const { name, size, files, id, key, normal_id, date, folder_path, incomplete } = entry as FileEntry & FolderEntry & VirtualEntry;
    const text = `${id ?? key ?? normal_id}|${name}|${size}|${files}|${date}|${folder_path}|${incomplete}`;
    for (let at = 0; at < text.length; at++) hash = (Math.imul(hash, 31) + text.charCodeAt(at)) | 0;
  }
  return `${entries.length}:${hash}`;
}

export type FileKind = "photo" | "video" | "music" | "document" | "archive" | "other";

const KINDS: Record<Exclude<FileKind, "other">, string> = {
  photo: "jpg jpeg png gif heic heif webp avif bmp tif tiff dng cr2 cr3 nef arw",
  video: "mp4 mov m4v mkv avi webm mpg mpeg 3gp wmv ts",
  music: "mp3 m4a flac wav aac ogg opus aiff wma",
  document: "pdf doc docx xls xlsx ppt pptx txt md rtf csv odt ods pages numbers key epub",
  archive: "zip rar 7z tar gz bz2 xz iso dmg",
};

const KIND_OF = new Map<string, FileKind>(
  Object.entries(KINDS).flatMap(([kind, extensions]) =>
    extensions.split(" ").map((extension) => [extension, kind as FileKind] as const),
  ),
);

function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot + 1).toLowerCase();
}

export function kindOf(name: string): FileKind {
  return KIND_OF.get(extensionOf(name)) ?? "other";
}

export function isPdf(name: string): boolean {
  return extensionOf(name) === "pdf";
}

/** Un archivo entero de O2, no uno en partes: lo único que O2 enseña o deja
 * oír sin descargarlo. */
function whole(file: FileEntry): boolean {
  return file.normal_id != null && !file.chunked && !file.incomplete;
}

/** El ID con el que O2 da la miniatura de una foto o un vídeo; ninguno para
 * un archivo en partes. */
export function previewId(file: FileEntry): number | null {
  const kind = kindOf(file.name);
  return (kind === "photo" || kind === "video") && whole(file) ? file.normal_id : null;
}

/** Lo mismo, y también para un PDF: O2 guarda la imagen de su primera página. */
export function pictureId(file: FileEntry): number | null {
  return isPdf(file.name) && whole(file) ? file.normal_id : previewId(file);
}

/** Una canción que se puede oír sin descargarla. */
export function playable(file: FileEntry): boolean {
  return kindOf(file.name) === "music" && whole(file);
}

/** Por qué el móvil no cambia un archivo (renombrar, compartir, borrar), si
 * no lo hace: los que están en partes se llevan desde el escritorio, que
 * sabe mover sus partes juntas. */
export function cantChange(file: FileEntry): string | null {
  if (file.incomplete) return "Le faltan partes: complétalo o bórralo desde el ordenador.";
  if (file.chunked || file.normal_id == null) return "Está en partes: se cambia desde el ordenador.";
  return null;
}

/** Por qué no se puede traer un archivo al teléfono (abrirlo, compartirlo),
 * si no se puede: uno en partes hay que juntarlo, y eso lo hace el escritorio. */
export function cantFetch(file: FileEntry): string | null {
  return whole(file) ? null : "Está en partes: se abre desde el ordenador.";
}

/** Los ID de un archivo entero, como los toman `delete_entries` y
 * `move_entries`. */
export function fileIds(file: FileEntry): { ids: number[]; manifest_id: null } {
  return { ids: file.normal_id != null ? [file.normal_id] : [], manifest_id: null };
}

export function joinPath(parent: string, name: string): string {
  return parent === "/" ? `/${name}` : `${parent.replace(/\/+$/, "")}/${name}`;
}

/** La carpeta que contiene a la de `path`: la de «/Viajes/Roma» es «/Viajes». */
export function parentPath(path: string): string {
  return `/${path.split("/").filter(Boolean).slice(0, -1).join("/")}`;
}

/** Si `path` es la carpeta `folder` o está dentro de ella. */
export function isInside(path: string, folder: string): boolean {
  return path === folder || path.startsWith(`${folder.replace(/\/+$/, "")}/`);
}

/** La última parte de una ruta: `/a/b` → `b`; la raíz, el nombre de la cuenta. */
export function lastSegment(path: string, root = "O2 Cloud"): string {
  return path.split("/").filter(Boolean).pop() ?? root;
}

/** Por qué un nombre no vale para una carpeta o un archivo, si no vale. */
export function nameProblem(name: string): string | null {
  const trimmed = name.trim();
  if (!trimmed) return "Escribe un nombre.";
  if (/[/\\]/.test(trimmed)) return "El nombre no puede llevar barras.";
  if (trimmed === "." || trimmed === "..") return "Ese nombre no vale.";
  if (trimmed.length > 255) return "El nombre es demasiado largo.";
  return null;
}

// ---------- Tamaños y fechas ----------

export function formatSize(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = Math.max(0, bytes);
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  const digits = value >= 100 || unit === 0 ? 0 : 1;
  return `${value.toFixed(digits).replace(".", ",")} ${units[unit]}`;
}

export function timeOf(value: string | null | undefined): number | null {
  const time = value ? new Date(value).getTime() : NaN;
  return Number.isNaN(time) ? null : time;
}

export function formatDay(value: string | null | undefined): string {
  const time = timeOf(value);
  if (time == null) return "";
  return new Date(time).toLocaleDateString("es-ES", { day: "numeric", month: "short", year: "numeric" });
}

/** El día y la hora, para la ficha de un archivo. */
export function formatMoment(value: string | null | undefined): string {
  const time = timeOf(value);
  if (time == null) return "";
  return new Date(time).toLocaleString("es-ES", {
    day: "numeric",
    month: "long",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

/** «hoy», «ayer», «hace 3 días» o el día, contando días del calendario. */
export function formatAgo(value: string | null | undefined, now = Date.now()): string {
  const time = timeOf(value);
  if (time == null) return "";
  const midnight = (at: number) => new Date(at).setHours(0, 0, 0, 0);
  const days = Math.round((midnight(now) - midnight(time)) / 86_400_000);
  if (days <= 0) return "hoy";
  if (days === 1) return "ayer";
  if (days < 7) return `hace ${days} días`;
  return formatDay(value);
}

/** Cuánto falta para `value`: «hoy», «mañana», «en 12 días». */
export function formatUntil(value: string | null | undefined, now = Date.now()): string {
  const time = timeOf(value);
  if (time == null) return "";
  const days = Math.ceil((time - now) / 86_400_000);
  if (days <= 0) return "hoy";
  if (days === 1) return "mañana";
  return `en ${days} días`;
}

// ---------- Orden ----------

const byName = new Intl.Collator("es", { numeric: true, sensitivity: "base" });

export function sortFolders<T extends { name: string }>(folders: T[]): T[] {
  return [...folders].sort((a, b) => byName.compare(a.name, b.name));
}

export type SortKey = "auto" | "name" | "date" | "size" | "added";

export const SORTS: { key: SortKey; label: string }[] = [
  { key: "auto", label: "Automático" },
  { key: "name", label: "Nombre" },
  { key: "date", label: "Fecha" },
  { key: "added", label: "Añadido" },
  { key: "size", label: "Tamaño" },
];

/** Lo más nuevo primero y lo que no tiene fecha al final; el mismo momento,
 * por nombre. `time` da el de cada archivo. */
function newestFirst(files: FileEntry[], time: (file: FileEntry) => number | null): FileEntry[] {
  const timed = files.map((file) => ({ file, at: time(file) ?? -Infinity }));
  // Resta de -Infinity da NaN: se compara, no se resta.
  timed.sort((a, b) => (a.at === b.at ? byName.compare(a.file.name, b.file.name) : a.at < b.at ? 1 : -1));
  return timed.map(({ file }) => file);
}

/** Si casi todo son fotos y vídeos, lo más nuevo primero, como en Fotos; si
 * no, por nombre. Con otro orden elegido, ese: las fechas y los tamaños, de
 * mayor a menor. */
export function sortFiles(files: FileEntry[], key: SortKey = "auto"): FileEntry[] {
  if (key === "size") {
    return [...files].sort((a, b) => b.size - a.size || byName.compare(a.name, b.name));
  }
  if (key === "date" || (key === "auto" && mostlyMedia(files))) {
    return newestFirst(files, (file) => timeOf(file.date ?? file.added));
  }
  if (key === "added") return newestFirst(files, (file) => timeOf(file.added ?? file.date));
  return [...files].sort((a, b) => byName.compare(a.name, b.name));
}

export function mostlyMedia(files: FileEntry[]): boolean {
  if (files.length < 4) return false;
  return files.filter((file) => previewId(file) != null).length >= files.length * 0.8;
}

// ---------- Fotos por meses ----------

export type Grouping = "years" | "months" | "days";

/** Un grupo de la cuadrícula de fotos (src/photo-grid.ts: GridGroup). */
export interface PhotoGroup {
  key: string;
  label: string;
  meta: string;
  rail: string;
  count: number;
}

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

function periodKey(date: Date, grouping: Grouping): string {
  const year = date.getFullYear();
  if (grouping === "years") return String(year);
  if (grouping === "months") return `${year}-${date.getMonth()}`;
  return `${year}-${date.getMonth()}-${date.getDate()}`;
}

function periodLabel(date: Date, grouping: Grouping): string {
  if (grouping === "years") return String(date.getFullYear());
  if (grouping === "months") return capital(date.toLocaleDateString("es-ES", { month: "long", year: "numeric" }));
  return capital(date.toLocaleDateString("es-ES", { weekday: "short", day: "numeric", month: "long", year: "numeric" }));
}

export function photosText(total: number, videos: number): string {
  if (!videos) return plural(total, "foto", "fotos");
  if (videos === total) return plural(total, "vídeo", "vídeos");
  return `${total.toLocaleString("es-ES")} fotos y vídeos`;
}

/** Fotos y vídeos como los enseña la cuadrícula: lo más nuevo primero y «Sin
 * fecha» al final. Aquí manda la fecha de la foto, no la de la subida. */
export function sortPhotos(files: FileEntry[]): FileEntry[] {
  return newestFirst(files, (file) => timeOf(file.date));
}

/** Los grupos de unas fotos ya ordenadas con `sortPhotos`: el primero de cada
 * año lo empieza en el raíl. */
export function photoGroups(files: FileEntry[], grouping: Grouping): PhotoGroup[] {
  const groups: (PhotoGroup & { videos: number })[] = [];
  let lastYear = "";
  for (const file of files) {
    const time = timeOf(file.date);
    const date = time == null ? null : new Date(time);
    const key = date ? periodKey(date, grouping) : "none";
    let current = groups.at(-1);
    if (current?.key !== key) {
      const year = date ? String(date.getFullYear()) : "Sin fecha";
      current = {
        key,
        label: date ? periodLabel(date, grouping) : "Sin fecha",
        meta: "",
        rail: year !== lastYear ? year : "",
        count: 0,
        videos: 0,
      };
      lastYear = year;
      groups.push(current);
    }
    current.count++;
    if (kindOf(file.name) === "video") current.videos++;
  }
  return groups.map(({ videos, ...group }) => ({ ...group, meta: photosText(group.count, videos) }));
}

// ---------- La sesión ----------

/** Un inicio de sesión apuntado (ios_login.rs: Login). */
export interface Login {
  at: number;
  shown: boolean;
}

export function formatSpan(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return plural(Math.max(1, minutes), "minuto", "minutos");
  const hours = Math.floor(minutes / 60);
  if (hours < 48) return plural(hours, "hora", "horas");
  return plural(Math.floor(hours / 24), "día", "días");
}

export interface LoginSummary {
  /** Cuántas veces se renovó sola la sesión desde el último SMS. */
  renewals: number;
  /** Lo más que ha pasado desde un SMS hasta una renovación sin SMS: el
   * mínimo demostrado que dura el inicio de sesión. En segundos. */
  longest: number | null;
  /** Desde el último SMS hasta el siguiente, en cada caso: el máximo. */
  askedAgain: number[];
}

/** Qué dicen los inicios de sesión de cuánto dura el de Telefónica. */
export function summarize(logins: Login[]): LoginSummary {
  let sms: number | null = null;
  let renewals = 0;
  let longest: number | null = null;
  const askedAgain: number[] = [];
  for (const login of logins) {
    if (login.shown) {
      if (sms != null) askedAgain.push(login.at - sms);
      sms = login.at;
      renewals = 0;
    } else {
      renewals++;
      if (sms != null) longest = Math.max(longest ?? 0, login.at - sms);
    }
  }
  return { renewals, longest, askedAgain };
}

// ---------- Música ----------

/** Una canción con sus etiquetas (types.rs: Track). */
export interface Track {
  id: number;
  name: string;
  path: string | null;
  duration: number | null;
  url: string;
  title: string | null;
  artist: string | null;
  album: string | null;
  track: number | null;
  genre: string | null;
  album_key: string;
  thumbnail?: string;
}

/** El título de una canción: su etiqueta, o el nombre del archivo sin extensión. */
export function trackTitle(track: Pick<Track, "title" | "name">): string {
  return track.title ?? track.name.replace(/\.[^.]+$/, "");
}

/** Un número a partir de un texto, para el tinte de una portada sin imagen:
 * el mismo álbum, el mismo tinte (como en el escritorio). */
export function tintOf(text: string): number {
  let hash = 0;
  for (const char of text) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return hash % 6;
}
