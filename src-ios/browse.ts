// Archivos: una carpeta en lista o en cuadrícula, y lo que se parece a una
// (Recientes, Documentos); las filas y lo que se puede hacer con cada cosa.

import { plural } from "../src/counts.ts";
import { ROOT, change, listDir, wantThumbnail, type Listing, type Place } from "./backend.ts";
import { button, el, icon, iconButton, loadImage, onLongPress, remembered, say, whenNear, type IconName } from "./dom.ts";
import {
  SORTS,
  cantChange,
  cantFetch,
  fileIds,
  formatAgo,
  formatDay,
  formatMoment,
  formatSize,
  isInside,
  isPdf,
  joinPath,
  kindOf,
  lastSegment,
  mostlyMedia,
  nameProblem,
  parentPath,
  pictureId,
  playable,
  previewId,
  printOf,
  sortFiles,
  sortFolders,
  type FileEntry,
  type FileKind,
  type FolderEntry,
  type SortKey,
} from "./files.ts";
import { fetchFile } from "./handoff.ts";
import { anchorOf, backTo, paged, source, type Source } from "./load.ts";
import { copyTo, moveTo, type Moving } from "./move.ts";
import { playFile } from "./music.ts";
import { ANDROID } from "./phone.ts";
import { uploadFiles, uploadPhotos } from "./pick.ts";
import { openSearch } from "./search.ts";
import { actionSheet, confirmSheet, copyText, openSheet, promptName, sayError, shareLink, toast, type Action } from "./sheets.ts";
import { message, moreButton, openScreen, refresh, type Screen, type TabKey } from "./shell.ts";
import { openViewer } from "./viewer.ts";

export const KIND_ICONS: Record<FileKind, IconName> = {
  photo: "file-image",
  video: "file-video-camera",
  music: "file-music",
  document: "file-text",
  archive: "file-archive",
  other: "file",
};

const KIND_WORDS: Record<FileKind, string> = {
  photo: "Foto",
  video: "Vídeo",
  music: "Audio",
  document: "Documento",
  archive: "Archivo comprimido",
  other: "Archivo",
};

const sortChoice = remembered<SortKey>("cumulo.ios.sort", SORTS.map((sort) => sort.key), "auto");

// ---------- Miniaturas de las filas ----------

/** El hueco de la miniatura de un archivo: su icono hasta que llega la
 * imagen, y otra vez cuando se ha alejado mucho. */
export function picture(className: string, file: FileEntry): HTMLElement {
  const kind = () => icon(KIND_ICONS[kindOf(file.name)], "lg");
  const slot = el("span", className, kind());
  const id = pictureId(file);
  if (id != null) {
    whenNear(slot, () => {
      let shown = true;
      const forget = wantThumbnail(id, (found) => {
        const url = found?.thumbnail ?? found?.preview;
        if (url && shown) loadImage(url, (image) => shown && slot.replaceChildren(image));
      });
      return () => {
        shown = false;
        forget();
        slot.replaceChildren(kind());
      };
    });
  }
  return slot;
}

// ---------- Filas ----------

/** Una fila que se pulsa, con su «⋯» (o mantener pulsado) para lo demás. */
export function entryRow(options: {
  lead: HTMLElement;
  name: string;
  detail: string;
  warning?: string;
  open?: () => void;
  menu?: () => void;
  chevron?: boolean;
}): HTMLElement {
  const text = el("span", "row-text", el("span", "row-name", options.name));
  if (options.detail || options.warning) {
    text.append(
      el("span", "row-detail", options.warning ? el("span", "row-warning", options.warning) : null, options.warning && options.detail ? " · " : "", options.detail),
    );
  }
  const main = options.open ? button("row-main", options.name, options.open, options.lead, text) : el("div", "row-main", options.lead, text);
  const row = el("div", "row", main);
  if (options.chevron) main.append(icon("chevron-right"));
  if (options.menu) {
    row.append(iconButton("ellipsis", `Acciones de ${options.name}`, options.menu, "row-more"));
    onLongPress(main, options.menu);
  }
  return row;
}

export function folderLead(name: IconName = "folder"): HTMLElement {
  return el("span", "row-icon folder", icon(name, "lg"));
}

export function folderDetail(entry: { files: number; size: number }): string {
  return entry.files ? `${plural(entry.files, "archivo", "archivos")} · ${formatSize(entry.size)}` : "Vacía";
}

/** Lo que se dice de un archivo debajo de su nombre. `where`: también su carpeta. */
export function fileDetail(file: FileEntry, where = false): string {
  const parts = [formatSize(file.size), formatDay(file.date ?? file.added)];
  if (where && file.folder_path != null) parts.unshift(lastSegment(file.folder_path));
  return parts.filter(Boolean).join(" · ");
}

// ---------- Lo que se hace con un archivo o una carpeta ----------

/** Lo que una acción necesita de la vista desde la que se pide. */
export interface Context {
  tab: TabKey;
  /** Vuelve a leer la vista: algo ha cambiado en O2. */
  reload(): void;
  /** La carpeta de la vista, si es una: la de los archivos que no dicen la suya. */
  path?: string | null;
}

/** En qué carpeta está un archivo, si se sabe. */
const folderOf = (file: FileEntry, context: Context) => file.folder_path ?? context.path ?? null;

function sheetHeader(lead: HTMLElement, name: string, detail: string): HTMLElement {
  return el("div", "menu-entry", lead, el("div", "row-text", el("strong", "row-name", name), el("span", "row-detail", detail)));
}

/** El enlace público recién creado (o uno de Enlaces compartidos): se enseña,
 * y copiarlo o compartirlo es ya otro toque (iOS solo abre su hoja de
 * compartir desde uno). */
export function linkSheet(url: string, name: string, extra: Action[] = []) {
  actionSheet({
    title: "Enlace público",
    message: `Cualquiera que tenga el enlace puede ver «${name}».`,
    detail: el("p", "link-url", url),
    actions: [
      { label: "Copiar enlace", icon: "copy", run: () => copyText(url, "Enlace copiado") },
      { label: "Compartir…", icon: "upload", run: () => shareLink(url, name) },
      ...extra,
    ],
  });
}

export async function share(id: number, folder: boolean, name: string) {
  toast("Creando el enlace…");
  try {
    const link = await change<{ url: string }>("share_entry", { id, folder, splitPath: null });
    document.querySelector(".toast")?.remove();
    linkSheet(link.url, name);
  } catch (error) {
    sayError(error, "No se ha creado el enlace");
  }
}

async function rename(id: number, folder: boolean, name: string, context: Context) {
  const next = await promptName({
    title: folder ? "Renombrar carpeta" : "Renombrar archivo",
    label: "Nombre",
    value: name,
    confirm: "Renombrar",
    stem: !folder,
    check: (value) => nameProblem(value) ?? (value === name ? "Es el nombre que ya tiene." : null),
  });
  if (next == null) return;
  try {
    await change("rename_entry", { id, folder, splitPath: null, newName: next, inParts: null });
    toast(`Ahora se llama «${next}»`);
    context.reload();
  } catch (error) {
    sayError(error, "No se ha renombrado");
  }
}

export async function trash(what: { file?: FileEntry; folder?: FolderEntry }, context: Context, done?: () => void) {
  const name = what.file?.name ?? what.folder!.name;
  const sure = await confirmSheet({
    title: `¿Mover «${name}» a la papelera?`,
    message: what.folder
      ? "Con todo lo que tiene dentro. Se puede restaurar desde la Papelera hasta que O2 la vacíe."
      : "Se puede restaurar desde la Papelera hasta que O2 la vacíe.",
    confirm: "Mover a la papelera",
    icon: "trash-2",
    danger: true,
  });
  if (!sure) return;
  try {
    await change("delete_entries", {
      files: what.file ? [fileIds(what.file)] : [],
      folders: what.folder ? [what.folder.id] : [],
    });
    toast(`«${name}» está en la papelera`);
    done?.();
    context.reload();
  } catch (error) {
    sayError(error, "No se ha movido a la papelera");
  }
}

/** La ficha de un archivo. */
export function fileInfo(file: FileEntry) {
  const sheet = openSheet({ title: "Información" });
  const facts = el("dl", "facts");
  const fact = (name: string, value: string) => value && facts.append(el("div", "fact", el("dt", "", name), el("dd", "", value)));
  fact("Nombre", file.name);
  fact("Tipo", isPdf(file.name) ? "PDF" : KIND_WORDS[kindOf(file.name)]);
  fact("Tamaño", formatSize(file.size));
  fact("Fecha", formatMoment(file.date));
  fact("Añadido", formatMoment(file.added));
  if (file.folder_path != null) fact("Carpeta", file.folder_path === "/" ? "O2 Cloud" : file.folder_path);
  if (file.chunked) fact("Guardado", `En ${plural(file.parts.length, "parte", "partes")}${file.incomplete ? ", incompleto" : ""}`);
  sheet.content.append(facts);
}

/** El menú de un archivo. `first`: lo propio de la vista (Ver, Reproducir). */
export function fileMenu(file: FileEntry, context: Context, first: Action[] = [], removed?: () => void) {
  const blocked = cantChange(file);
  const unfetchable = cantFetch(file);
  const id = file.normal_id ?? 0;
  const moving: Moving = { file, from: folderOf(file, context) };
  const moved = () => {
    removed?.();
    context.reload();
  };
  actionSheet({
    header: sheetHeader(picture("row-icon", file), file.name, fileDetail(file, true)),
    actions: [
      ...first,
      (kindOf(file.name) === "document" || !!unfetchable) && {
        label: "Abrir",
        icon: "eye",
        blocked: unfetchable,
        run: () => fetchFile(file, "open"),
      },
      ANDROID && { label: "Guardar en Descargas", icon: "download", blocked: unfetchable, run: () => fetchFile(file, "save") },
      { label: ANDROID ? "Compartir…" : "Guardar o compartir…", icon: "upload", blocked: unfetchable, run: () => fetchFile(file, "share") },
      { label: "Compartir enlace…", icon: "link", blocked, run: () => share(id, false, file.name) },
      "",
      { label: "Renombrar…", icon: "pencil", blocked, run: () => rename(id, false, file.name, context) },
      { label: "Mover a…", icon: "folder-input", blocked, run: () => moveTo(moving, moved) },
      { label: "Copiar a…", icon: "copy", blocked, run: () => copyTo(moving, context.reload) },
      "",
      file.folder_path != null && {
        label: "Mostrar en su carpeta",
        icon: "folder-open",
        run: () => void openFolder(context.tab, placeOfPath(file.folder_path!)),
      },
      { label: "Información", icon: "info", run: () => fileInfo(file) },
      { label: "Mover a la papelera", icon: "trash-2", danger: true, blocked, run: () => trash({ file }, context, removed) },
    ],
  });
}

export function folderMenu(folder: FolderEntry, context: Context, open: () => void) {
  const moving: Moving = { folder, from: folder.path != null ? parentPath(folder.path) : (context.path ?? null) };
  actionSheet({
    header: sheetHeader(folderLead(), folder.name, folderDetail(folder)),
    actions: [
      { label: "Abrir", icon: "folder-open", run: open },
      { label: "Compartir enlace…", icon: "link", run: () => share(folder.id, true, folder.name) },
      "",
      { label: "Renombrar…", icon: "pencil", run: () => rename(folder.id, true, folder.name, context) },
      { label: "Mover a…", icon: "folder-input", run: () => moveTo(moving, context.reload) },
      { label: "Copiar a…", icon: "copy", run: () => copyTo(moving, context.reload) },
      "",
      { label: "Mover a la papelera", icon: "trash-2", danger: true, run: () => trash({ folder }, context) },
    ],
  });
}

/** La carpeta de una ruta («/Viajes/Roma»), para abrirla sin saber su ID. */
export function placeOfPath(path: string): Place {
  return path === "/" || !path ? ROOT : { title: lastSegment(path), id: null, path, virtual: null };
}

/** Abre un archivo: la foto, el vídeo o el PDF en el visor (con los demás de
 * `files`, para pasar de uno a otro), la canción en el reproductor, el
 * documento con lo que tiene iOS para verlos (Quick Look) y lo demás, su menú. */
export function openFile(files: FileEntry[], index: number, context: Context, opener: HTMLElement | null) {
  const file = files[index];
  if (pictureId(file) != null) {
    const seen = files.filter((one) => pictureId(one) != null);
    openViewer({ files: seen, index: seen.indexOf(file), opener, context });
  } else if (playable(file)) {
    void playFile(file, files.filter(playable));
  } else if (kindOf(file.name) === "document" && !cantFetch(file)) {
    void fetchFile(file, "open");
  } else {
    fileMenu(file, context);
  }
}

// ---------- Una carpeta ----------

interface Folder {
  screen: Screen;
  place: Place;
  listing: Listing | null;
  /** La huella de lo pintado. */
  print: string;
  files: FileEntry[];
  /** null: sola, según lo que haya. */
  grid: boolean | null;
  /** Recientes y Documentos: cada archivo dice su carpeta y el orden es el suyo. */
  mixed: boolean;
  context: Context;
}

function showsGrid(folder: Folder): boolean {
  return folder.grid ?? (!folder.mixed && mostlyMedia(folder.files));
}

function countOf(folder: Folder): string {
  const folders = folder.listing!.folders.length + folder.listing!.virtual_folders.length;
  const parts = [];
  if (folders) parts.push(plural(folders, "carpeta", "carpetas"));
  if (folder.files.length) parts.push(plural(folder.files.length, "archivo", "archivos"));
  return parts.join(" y ") || "vacía";
}

/** Una carpeta de O2 (o Recientes y Documentos, con `mixed`) en una pantalla
 * nueva de `tab`. */
export function openFolder(tab: TabKey, place: Place, options: { large?: boolean; mixed?: boolean; title?: string } = {}): Screen {
  const route = options.mixed
    ? ({ screen: place.virtual === "recent" ? "recents" : "documents" } as const)
    : ({ screen: "folder", place } as const);
  const screen = openScreen(tab, { title: options.title ?? place.title, large: options.large, route });
  const folder: Folder = {
    screen,
    place,
    listing: null,
    print: "",
    files: [],
    grid: null,
    mixed: !!options.mixed,
    context: { tab, reload: () => void view.load(true), path: place.virtual ? null : place.path },
  };
  const view: Source = source(screen, {
    problem: "No se pudo abrir",
    read: (fresh) => listDir(place, fresh),
    draw(listing) {
      const print = printOf([...listing.folders, ...listing.virtual_folders, ...listing.files]);
      const same = print === folder.print;
      // Igual que estaba: solo se vuelve a pintar por las miniaturas que faltaran.
      if (same && !listing.files.some((file) => pictureId(file) != null)) return;
      folder.print = print;
      folder.listing = listing;
      folder.files = folder.mixed ? listing.files : sortFiles(listing.files, sortChoice.get());
      drawActions(folder);
      draw(folder);
      if (!same) say(`${screen.title}: ${countOf(folder)}`);
    },
  });
  screen.onRefresh = () => view.load(true);
  screen.shows = ({ paths, kinds }) => {
    if (place.virtual === "recent") return true;
    if (place.virtual === "media:documents") return kinds.has("document");
    // Cámara, por años: lo que hay en la raíz.
    if (place.virtual) return place.virtual.startsWith("camera") && paths.has("/");
    return [...paths].some((path) => isInside(path, place.path ?? "/"));
  };
  drawActions(folder);
  screen.whenSeen(() => void view.load(false));
  return screen;
}

function drawActions(folder: Folder) {
  const { screen, place } = folder;
  const real = !place.virtual;
  const menu = () => {
    const grid = showsGrid(folder);
    actionSheet({
      title: screen.title,
      actions: [
        folder.files.some((file) => previewId(file) != null) && {
          label: grid ? "Ver como lista" : "Ver como cuadrícula",
          icon: grid ? "list" : "layout-grid",
          run: () => {
            folder.grid = !grid;
            draw(folder);
          },
        },
        !folder.mixed && { label: "Ordenar por…", icon: "arrow-down-up", run: () => sortMenu(folder) },
        { label: "Recargar", icon: "rotate-cw", run: () => refresh(screen) },
      ],
    });
  };
  const add = () =>
    actionSheet({
      title: `Añadir a ${place.title}`,
      actions: [
        { label: "Subir archivos", icon: "file-up", run: () => uploadFiles(place) },
        { label: "Subir fotos", detail: "Van a Cámara, con las del móvil", icon: "images", run: uploadPhotos },
        { label: "Nueva carpeta", icon: "folder-plus", run: () => newFolder(folder) },
      ],
    });
  screen.setActions(
    iconButton("search", real ? `Buscar en ${place.title}` : "Buscar", () =>
      openSearch(screen.tab, real && place.path && place.path !== "/" ? { path: place.path, name: place.title } : null),
    ),
    ...(real ? [iconButton("plus", `Añadir a ${place.title}`, add)] : []),
    moreButton(`Opciones de ${screen.title}`, menu),
  );
}

function sortMenu(folder: Folder) {
  actionSheet({
    title: "Ordenar por",
    actions: SORTS.map((sort) => ({
      label: sort.label,
      checked: sortChoice.get() === sort.key,
      run: () => {
        sortChoice.set(sort.key);
        folder.files = sortFiles(folder.listing?.files ?? [], sort.key);
        folder.screen.body.scrollTop = 0;
        draw(folder);
      },
    })),
  });
}

async function newFolder(folder: Folder) {
  const taken = new Set(folder.listing?.folders.map((entry) => entry.name.toLowerCase()));
  const name = await promptName({
    title: "Nueva carpeta",
    label: "Nombre",
    confirm: "Crear",
    check: (value) => nameProblem(value) ?? (taken.has(value.toLowerCase()) ? "Ya hay una carpeta con ese nombre." : null),
  });
  if (name == null) return;
  try {
    await change("create_folder", { parentId: folder.place.id, parentPath: folder.place.path ?? "/", name });
    toast(`Carpeta «${name}» creada`);
    folder.context.reload();
  } catch (error) {
    sayError(error, "No se ha creado la carpeta");
  }
}

function draw(folder: Folder) {
  const { listing, files, screen, context } = folder;
  if (!listing) return;
  const { body, content, tab } = screen;
  const at = body.scrollTop;
  const anchor = anchorOf(screen);
  content.replaceChildren();
  const folders = el("div", "rows");
  for (const entry of listing.virtual_folders) {
    const open = () => void openFolder(tab, { title: entry.name, id: null, path: null, virtual: entry.key });
    folders.append(
      entryRow({
        lead: folderLead(entry.key.startsWith("camera") ? "camera" : "folder"),
        name: entry.name,
        detail: folderDetail(entry),
        open,
        chevron: true,
      }),
    );
  }
  for (const entry of sortFolders(listing.folders)) {
    const path = folder.place.path != null ? joinPath(folder.place.path, entry.name) : null;
    const open = () => void openFolder(tab, { title: entry.name, id: entry.id, path, virtual: null });
    const row = entryRow({ lead: folderLead(), name: entry.name, detail: folderDetail(entry), open, menu: () => folderMenu(entry, context, open) });
    row.dataset.key = `d${entry.id}`;
    folders.append(row);
  }
  if (folders.childElementCount) content.append(folders);
  if (!folders.childElementCount && !files.length) {
    content.append(
      folder.mixed
        ? message("clock", "Nada todavía", "Aquí aparecerá lo que haya en tu cuenta.")
        : message("folder-open", "Carpeta vacía", "Aquí no hay nada."),
    );
    return;
  }
  const grid = showsGrid(folder);
  const pages = paged({
    screen,
    list: el("div", grid ? "grid" : "rows"),
    count: files.length,
    make: (index) => {
      const node = grid ? cell(folder, index) : fileRow(folder, index);
      node.dataset.key = keyOf(files[index]);
      return node;
    },
    end: el("p", "count", countOf(folder)),
  });
  content.append(...pages.nodes);
  // Al recargar, de vuelta a donde se estaba: a lo mismo, aunque encima haya algo nuevo.
  pages.reach(at, anchor ? files.findIndex((file) => keyOf(file) === anchor.key) : -1);
  body.scrollTop = at;
  backTo(screen, anchor);
}

const keyOf = (file: FileEntry) => `f${file.normal_id ?? file.name}`;

function fileRow(folder: Folder, index: number): HTMLElement {
  const { context } = folder;
  const file = folder.files[index];
  const detail = folder.mixed && folder.place.virtual === "recent"
    ? [file.folder_path != null ? lastSegment(file.folder_path) : "", formatAgo(file.added ?? file.date), formatSize(file.size)].filter(Boolean).join(" · ")
    : fileDetail(file, folder.mixed);
  const row = entryRow({
    lead: picture("row-icon", file),
    name: file.name,
    detail,
    warning: file.incomplete ? "Incompleto" : undefined,
    open: () => openFile(folder.files, index, context, row.querySelector("button")),
    menu: () => fileMenu(file, context),
  });
  return row;
}

function cell(folder: Folder, index: number): HTMLElement {
  const { context } = folder;
  const file = folder.files[index];
  const kind = kindOf(file.name);
  const slot = picture("cell-picture", file);
  const label = previewId(file) != null ? `${kind === "video" ? "Vídeo" : "Foto"} ${file.name}` : file.name;
  const node = button("cell", label, () => openFile(folder.files, index, context, node), slot);
  node.setAttribute("aria-label", label);
  if (previewId(file) == null) node.append(el("span", "cell-name", file.name));
  if (kind === "video") node.append(el("span", "cell-badge", icon("play", "xs")));
  onLongPress(node, () => fileMenu(file, context));
  return node;
}

/** Recientes: lo último que se ha añadido, esté donde esté. */
export function openRecents(tab: TabKey): Screen {
  return openFolder(tab, { title: "Recientes", id: null, path: null, virtual: "recent" }, { mixed: true });
}

/** Documentos: todos, con la carpeta de cada uno. */
export function openDocuments(tab: TabKey): Screen {
  return openFolder(tab, { title: "Documentos", id: null, path: null, virtual: "media:documents" }, { mixed: true });
}

