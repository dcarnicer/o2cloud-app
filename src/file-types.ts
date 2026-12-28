// «Sincronizar carpeta» and «Descargar carpeta» with only some types of
// file (the CLI's `--ext`): the lists of each type, what the user writes
// in «Otras extensiones…», and what the app says of what was chosen.
// Apart from the page so it can be tested (`npm run test:web`).

const PHOTOS = [
  "jpg", "jpeg", "jfif", "png", "gif", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff",
  // RAW, by camera maker.
  "dng", "raw", "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2",
  "rwl", "pef", "srw", "x3f", "3fr", "iiq", "dcr", "kdc", "mrw", "erf", "mef", "mos", "gpr", "hif",
];
const VIDEOS = [
  "mp4", "m4v", "mov", "avi", "mkv", "webm", "3gp", "3g2", "mpg", "mpeg", "mts", "m2ts", "wmv",
  "flv", "vob", "ogv", "insv",
];
const MUSIC = [
  "mp3", "m4a", "m4b", "wav", "flac", "aac", "ogg", "oga", "opus", "wma", "aif", "aiff", "alac",
  "ape", "wv", "dsf", "dff", "mid", "midi", "amr",
];
const DOCUMENTS = [
  "pdf", "doc", "docx", "docm", "xls", "xlsx", "xlsm", "ppt", "pptx", "pps", "ppsx", "odt", "ods",
  "odp", "rtf", "txt", "md", "csv", "tsv", "pages", "numbers", "key", "epub", "mobi", "azw3",
];

export type TypeChoice = "all" | "media" | "music" | "documents" | "custom";

const GROUPS = {
  media: {
    name: "fotos y vídeos",
    extensions: [...PHOTOS, ...VIDEOS],
    hint: "Fotos (JPG, HEIC, PNG, RAW…) y vídeos (MP4, MOV, MKV, M2TS…).",
  },
  music: { name: "música", extensions: MUSIC, hint: "MP3, M4A, FLAC, WAV, OGG, Opus…" },
  documents: {
    name: "documentos",
    extensions: DOCUMENTS,
    hint: "PDF, Word, Excel, PowerPoint, texto, libros…",
  },
};

const MOST_CUSTOM = 40;
const LONGEST = 30;

/** What is written in «Otras extensiones…» («pdf, .EPUB *.tar.gz»): the
 * extensions as the CLI takes them, or what is wrong with them. */
export function parseExtensions(text: string): { ext: string[] } | { error: string } {
  const words = text.split(/[\s,;]+/).filter(Boolean);
  if (!words.length) return { error: "Escribe al menos una extensión, por ejemplo: pdf, epub." };
  const ext: string[] = [];
  for (const word of words) {
    const one = word.replace(/^\*?\./, "").toLowerCase();
    // No path, no wildcard, no option (`-x`), no dot left at either end.
    if (!one || one.length > LONGEST || /^[.-]|\.$|[\\/:*?"<>|\u0000-\u001f]/.test(one)) {
      return { error: `«${word}» no es una extensión. Escríbelas separadas por comas, por ejemplo: pdf, epub.` };
    }
    if (!ext.includes(one)) ext.push(one);
  }
  if (ext.length > MOST_CUSTOM) return { error: `Son demasiadas extensiones: como mucho, ${MOST_CUSTOM}.` };
  return { ext };
}

/** The extensions of a choice (none: every file), or what is wrong. */
export function chosenTypes(choice: TypeChoice, custom: string): { ext: string[] } | { error: string } {
  if (choice === "all") return { ext: [] };
  if (choice === "custom") return parseExtensions(custom);
  return { ext: [...GROUPS[choice].extensions] };
}

/** What a choice takes, under the list. */
export function typesHint(choice: TypeChoice): string {
  if (choice === "all") return "";
  if (choice === "custom") return "Separadas por comas, por ejemplo: pdf, epub.";
  return GROUPS[choice].hint;
}

/** «fotos y vídeos», «archivos .pdf, .epub»: what `ext` is called. */
export function typesName(ext: readonly string[]): string {
  const group = Object.values(GROUPS).find(
    ({ extensions }) => extensions.length === ext.length && extensions.every((e) => ext.includes(e)),
  );
  if (group) return group.name;
  const shown = 5;
  const list = ext.slice(0, shown).map((e) => `.${e}`).join(", ");
  return ext.length > shown ? `archivos ${list} y ${ext.length - shown} más` : `archivos ${list}`;
}

/** «Solo fotos y vídeos», said of a job; nothing for every file. */
export function onlyTypes(ext: readonly string[] | null | undefined): string {
  return ext?.length ? `Solo ${typesName(ext)}` : "";
}

/** The types of a job of the queue: a sync's or a folder download's. */
export function jobTypes(spec: { kind: string; ext?: string[]; sync?: { ext?: string[] } | null } | undefined): string[] {
  if (spec?.kind === "upload_path") return spec.sync?.ext ?? [];
  if (spec?.kind === "download_folder") return spec.ext ?? [];
  return [];
}

/** What the CLI does with the types, said next to the choice. */
export function typesNote(direction: "sync" | "download"): string {
  const name = "Se mira el nombre de cada archivo: lo que va dentro de un .zip no cuenta.";
  const folders = "Las carpetas sin archivos de esos tipos no se crean";
  return direction === "sync"
    ? `${name} ${folders}, y no se quita nada.`
    : `${name} ${folders}, y no se quita nada del disco. Lo que subió en partes una versión antigua de Cúmulo no se descarga así: para eso, «Todos los archivos».`;
}

/** A sync with nothing to send: of the whole folder, or only of its types. */
export function syncUpToDate(name: string, target: string, ext: readonly string[]): string {
  return ext.length
    ? `En «${name}», lo elegido (${typesName(ext)}) ya está al día en ${target}. Lo demás no se ha mirado.`
    : `«${name}» ya está al día en ${target}.`;
}

export function syncNoMatches(name: string, ext: readonly string[]): string {
  return `En «${name}» no hay ${typesName(ext)}: no hay nada que sincronizar.`;
}

/** A download's preview with nothing to do. `found`: whether there was any
 * file to look at. */
export function nothingToDownload(found: boolean, ext: readonly string[]): string {
  if (!ext.length) return "Todo está al día: no hay nada que descargar.";
  return found
    ? `Lo elegido (${typesName(ext)}) está al día: no hay nada que descargar.`
    : `No hay ${typesName(ext)} que descargar.`;
}
