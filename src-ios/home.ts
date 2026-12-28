// Inicio: el espacio, lo último que se ha añadido, qué ocupa sitio, y la
// entrada a lo que no tiene pestaña propia (Recientes, Documentos, Enlaces
// compartidos, Papelera y Ajustes).

import { plural } from "../src/counts.ts";
import { call, type Quota } from "./backend.ts";
import { openDocuments, openFile, openFolder, openRecents, picture, type Context } from "./browse.ts";
import { button, el, icon, iconButton, say, type IconName } from "./dom.ts";
import { formatAgo, formatSize, lastSegment, type FileEntry } from "./files.ts";
import { openShares, openTrash } from "./more.ts";
import { uploadFiles, uploadPhotos } from "./pick.ts";
import { openSearch } from "./search.ts";
import { hasUpdate, onUpdate, openSettings } from "./settings.ts";
import { actionSheet, sayQuietly } from "./sheets.ts";
import { failure, openScreen, showTab, type TabKey } from "./shell.ts";
import { onUploads, showUploads, uploadsValue } from "./uploads.ts";

interface Overview {
  recent: FileEntry[];
  kinds: { kind: "photos" | "videos" | "music" | "documents"; bytes: number; files: number }[];
}

interface FolderLimit {
  used: number;
  max: number;
  trash: number | null;
}

interface Usage {
  rows: { id: number; name: string; path: string; size: number; files: number; folders: number }[];
}

const KINDS: Record<Overview["kinds"][number]["kind"], { label: string; icon: IconName }> = {
  videos: { label: "Vídeos", icon: "film" },
  photos: { label: "Fotos", icon: "image" },
  music: { label: "Música", icon: "music" },
  documents: { label: "Documentos", icon: "file-text" },
};

function meter(part: number, whole: number): HTMLElement {
  const bar = el("span", "meter", el("span", ""));
  (bar.firstElementChild as HTMLElement).style.width = `${whole > 0 ? Math.max(1, Math.min(100, (part / whole) * 100)) : 0}%`;
  return bar;
}

function percent(part: number, whole: number): string {
  if (whole <= 0) return "";
  const value = (part / whole) * 100;
  return `${value > 0 && value < 1 ? "<1" : Math.round(value)} %`;
}

/** Lo último que se enseñó, para abrir la app con algo a la vista (también
 * sin conexión) mientras llega lo de ahora. */
interface Seen {
  overview: Overview | null;
  space: Quota | null;
  limit: FolderLimit | null;
  usage: Usage | null;
}

const SEEN = "cumulo.ios.home";

function readSeen(): Seen {
  try {
    const seen = JSON.parse(localStorage.getItem(SEEN) ?? "null") as Seen | null;
    if (seen) return seen;
  } catch {
    // Nada que enseñar aún.
  }
  return { overview: null, space: null, limit: null, usage: null };
}

export function forgetHome() {
  try {
    localStorage.removeItem(SEEN);
  } catch {
    // Nada guardado.
  }
}

export function startHome(tab: TabKey, logOut: () => void) {
  const screen = openScreen(tab, { title: "Inicio", large: true });
  const settings = iconButton("settings", "Ajustes", () => openSettings(logOut));
  const add = () =>
    actionSheet({
      title: "Subir a O2 Cloud",
      actions: [
        { label: "Subir fotos", detail: "Van a Cámara, con las del móvil", icon: "images", run: uploadPhotos },
        { label: "Subir archivos", detail: "Eliges en qué carpeta", icon: "file-up", run: () => uploadFiles() },
      ],
    });
  screen.setActions(iconButton("plus", "Subir a O2 Cloud", add), settings);
  const drawUpdate = () => {
    settings.classList.toggle("has-dot", hasUpdate());
    settings.setAttribute("aria-label", hasUpdate() ? "Ajustes: hay una versión nueva" : "Ajustes");
  };
  onUpdate(drawUpdate);
  drawUpdate();
  const context: Context = { tab, reload: () => void load(true) };

  const search = button(
    "search-field is-button",
    "Buscar en O2 Cloud",
    () => openSearch(tab, null),
    icon("search", "md"),
    el("span", "", "Buscar en O2 Cloud"),
  );
  const cards = el("div", "stat-cards");
  const trashDetail = el("span", "link-value");
  const links = el("div", "group");
  const link = (name: IconName, label: string, open: () => void, value?: HTMLElement) =>
    links.append(button("group-row", label, open, el("span", "group-icon", icon(name, "md")), el("span", "group-label", label), value ?? "", icon("chevron-right")));
  const uploads = el("span", "link-value");
  const drawUploads = () => {
    const value = uploadsValue();
    if (uploads.textContent !== value) uploads.textContent = value;
  };
  drawUploads();
  onUploads((news) => news === "queue" && drawUploads());
  link("cloud-upload", "Subidas", showUploads, uploads);
  link("clock", "Recientes", () => openRecents(tab));
  link("file-text", "Documentos", () => openDocuments(tab));
  link("link", "Enlaces compartidos", () => openShares(tab));
  link("trash-2", "Papelera", () => openTrash(tab), trashDetail);

  const recent = el("section", "home-section");
  const kinds = el("section", "home-section");
  const folders = el("section", "home-section");
  screen.content.append(search, cards, links, recent, kinds, folders, el("p", "note home-note", "Cúmulo es un cliente no oficial de O2 Cloud."));

  const heading = (text: string, more?: HTMLElement) => el("div", "section-head", el("h2", "", text), more ?? "");

  function drawSpace(quota: Quota | null, limit: FolderLimit | null) {
    cards.replaceChildren();
    if (quota) {
      cards.append(
        el(
          "div",
          "stat",
          el("span", "stat-label", icon("hard-drive", "md"), "Espacio"),
          el("strong", "stat-value", formatSize(quota.used)),
          el("span", "stat-detail", quota.nolimit ? "sin límite" : `de ${formatSize(quota.quota)} · ${percent(quota.used, quota.quota)}`),
          quota.nolimit ? "" : meter(quota.used, quota.quota),
        ),
      );
      trashDetail.textContent = quota.softdeleted ? formatSize(quota.softdeleted) : "";
    }
    if (limit) {
      cards.append(
        el(
          "div",
          "stat",
          el("span", "stat-label", icon("folder", "md"), "Carpetas"),
          el("strong", "stat-value", limit.used.toLocaleString("es-ES")),
          el("span", "stat-detail", `de ${limit.max.toLocaleString("es-ES")}${limit.trash ? ` · ${limit.trash} borradas` : ""}`),
          meter(limit.used, limit.max),
        ),
      );
    }
  }

  function drawRecent(files: FileEntry[]) {
    if (!files.length) return recent.replaceChildren();
    const strip = el("div", "strip");
    // Si se había deslizado, se queda donde estaba.
    const at = recent.querySelector(".strip")?.scrollLeft ?? 0;
    files.forEach((file, index) => {
      const tile = button(
        "tile",
        file.name,
        () => openFile(files, index, context, tile),
        picture("tile-picture", file),
        el("span", "tile-name", file.name),
        el("span", "tile-detail", formatAgo(file.added ?? file.date) || (file.folder_path != null ? lastSegment(file.folder_path) : "")),
      );
      strip.append(tile);
    });
    recent.replaceChildren(heading("Recientes", button("section-more", "Ver todos", () => openRecents(tab))), strip);
    strip.scrollLeft = at;
  }

  function drawKinds(list: Overview["kinds"]) {
    if (!list.length) return kinds.replaceChildren();
    const most = Math.max(...list.map((kind) => kind.bytes));
    const rows = el("div", "group");
    for (const kind of list) {
      const { label, icon: name } = KINDS[kind.kind];
      const open = () => {
        if (kind.kind === "music") showTab("music");
        else if (kind.kind === "documents") openDocuments(tab);
        else showTab("photos");
      };
      rows.append(
        button(
          "group-row is-tall",
          label,
          open,
          el("span", "group-icon", icon(name, "md")),
          el("span", "group-label", el("span", "", label), el("span", "group-detail", plural(kind.files, "archivo", "archivos")), meter(kind.bytes, most)),
          el("span", "link-value", formatSize(kind.bytes)),
        ),
      );
    }
    kinds.replaceChildren(heading("Qué ocupa espacio"), rows);
  }

  function drawFolders(usage: Usage | null) {
    const list = (usage?.rows ?? []).slice(0, 6);
    if (!list.length) return folders.replaceChildren();
    const most = Math.max(...list.map((row) => row.size));
    const rows = el("div", "group");
    for (const row of list) {
      const detail = [plural(row.files, "archivo", "archivos"), row.folders ? plural(row.folders, "subcarpeta", "subcarpetas") : ""].filter(Boolean).join(" · ");
      rows.append(
        button(
          "group-row is-tall",
          row.name,
          () => void openFolder(tab, { title: row.name, id: row.id, path: row.path, virtual: null }),
          el("span", "group-icon", icon("folder", "md")),
          el("span", "group-label", el("span", "", row.name), el("span", "group-detail", detail), meter(row.size, most)),
          el("span", "link-value", formatSize(row.size)),
        ),
      );
    }
    folders.replaceChildren(heading("Carpetas por tamaño"), rows);
  }

  const seen = readSeen();
  const problem = el("div", "");
  recent.before(problem);
  let seq = 0;
  async function load(fresh: boolean): Promise<void> {
    const mine = ++seq;
    screen.busy(true);
    // Cada parte llega cuando llega: lo que falle se queda como estaba.
    const quiet = { background: true };
    const quota = call<Quota>("get_quota", undefined, quiet).catch(() => null);
    try {
      const overview = await call<Overview>("home_overview", { fresh });
      if (mine !== seq) return;
      screen.retry = null;
      problem.replaceChildren();
      seen.overview = overview;
      drawRecent(overview.recent);
      drawKinds(overview.kinds);
      say("Inicio");
    } catch (error) {
      if (mine !== seq) return;
      screen.retry = () => void load(true);
      if (seen.overview) sayQuietly(error);
      else problem.replaceChildren(failure("No se pudo leer tu cuenta", error, screen.retry));
    }
    // Después del resumen: usan lo que el CLI acaba de leer.
    const [space, limit, usage] = await Promise.all([
      quota,
      call<FolderLimit | null>("home_folders", undefined, quiet).catch(() => null),
      call<Usage>("home_du", undefined, quiet).catch(() => null),
    ]);
    if (mine !== seq) return;
    seen.space = space ?? seen.space;
    seen.limit = limit ?? seen.limit;
    seen.usage = usage ?? seen.usage;
    drawSpace(seen.space, seen.limit);
    drawFolders(seen.usage);
    screen.settle();
    screen.busy(false);
    try {
      localStorage.setItem(SEEN, JSON.stringify(seen));
    } catch {
      // Sin sitio: la próxima vez se espera a que llegue.
    }
  }

  screen.onRefresh = () => load(true);
  screen.shows = () => true;
  // Al volver a Inicio, lo que haya cambiado mientras (la papelera, lo último).
  let loadedAt = 0;
  screen.onShow = () => {
    if (Date.now() - loadedAt > 60_000) {
      loadedAt = Date.now();
      void load(false);
    }
  };
  if (seen.overview) {
    drawRecent(seen.overview.recent);
    drawKinds(seen.overview.kinds);
  }
  drawSpace(seen.space, seen.limit);
  drawFolders(seen.usage);
  screen.whenSeen(() => {
    loadedAt = Date.now();
    void load(false);
  });
}
