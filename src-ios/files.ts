// Lo que la pantalla del iPhone sabe de los archivos y las fechas, sin DOM
// (`npm run test:web`).

import { plural } from "../src/counts.ts";

/** Un archivo de `list_dir` (types.rs: LogicalFile), lo que se usa aquí. */
export interface FileEntry {
  name: string;
  size: number;
  date: string | null;
  added: string | null;
  normal_id: number | null;
  parts: { id: number }[];
  incomplete: boolean;
}

export interface FolderEntry {
  id: number;
  name: string;
  files: number;
  size: number;
}

export interface VirtualEntry {
  key: string;
  name: string;
  files: number;
  size: number;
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

export function kindOf(name: string): FileKind {
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "other" : (KIND_OF.get(name.slice(dot + 1).toLowerCase()) ?? "other");
}

/** El ID con el que O2 da la miniatura; ninguno para un archivo en partes. */
export function previewId(file: FileEntry): number | null {
  const kind = kindOf(file.name);
  return kind === "photo" || kind === "video" ? file.normal_id : null;
}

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

export function formatDay(value: string | null): string {
  const time = value ? new Date(value).getTime() : NaN;
  if (Number.isNaN(time)) return "";
  return new Date(time).toLocaleDateString("es-ES", { day: "numeric", month: "short", year: "numeric" });
}

const byName = new Intl.Collator("es", { numeric: true, sensitivity: "base" });

export function sortFolders<T extends { name: string }>(folders: T[]): T[] {
  return [...folders].sort((a, b) => byName.compare(a.name, b.name));
}

/** Si casi todo son fotos y vídeos, lo más nuevo primero, como en Fotos; si
 * no, por nombre. */
export function sortFiles(files: FileEntry[]): FileEntry[] {
  if (!mostlyMedia(files)) return [...files].sort((a, b) => byName.compare(a.name, b.name));
  const time = (file: FileEntry) => {
    const at = new Date(file.date ?? file.added ?? "").getTime();
    return Number.isNaN(at) ? -Infinity : at;
  };
  const timed = files.map((file) => ({ file, at: time(file) }));
  // Resta de -Infinity da NaN: se compara, no se resta.
  timed.sort((a, b) => (a.at === b.at ? byName.compare(a.file.name, b.file.name) : a.at < b.at ? 1 : -1));
  return timed.map(({ file }) => file);
}

export function mostlyMedia(files: FileEntry[]): boolean {
  if (files.length < 4) return false;
  return files.filter((file) => previewId(file) != null).length >= files.length * 0.8;
}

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
