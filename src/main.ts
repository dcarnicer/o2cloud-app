import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { join } from "@tauri-apps/api/path";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import * as L from "leaflet";
import "leaflet/dist/leaflet.css";
import { confirm, message, open, save } from "@tauri-apps/plugin-dialog";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { getVersion } from "@tauri-apps/api/app";
import { cleanSpeedText } from "./speed";
import { cssUrl, faceSquare } from "./faces";
import { icon, type IconName } from "./icons";

/** WebView2 on Windows reports "Windows"; WKWebView on macOS reports "Mac". */
const IS_MAC = /Mac/i.test(navigator.userAgent);
const IS_WINDOWS = /Windows/i.test(navigator.userAgent);
// The top bar is the title bar on macOS: it leaves room for its buttons.
document.documentElement.classList.toggle("mac", IS_MAC);

const SHORTCUT = {
  refresh: IS_MAC ? "⌘R" : "Ctrl+R",
  search: IS_MAC ? "⌘F" : "Ctrl+F",
  up: IS_MAC ? "⌘↑" : "Ctrl+↑",
  selectAll: IS_MAC ? "⌘A" : "Ctrl+A",
  trash: IS_MAC ? "⌘⌫" : "Supr",
  newFolder: IS_MAC ? "⇧⌘N" : "Ctrl+Shift+N",
  open: IS_MAC ? "↩" : "Intro",
};

/** O2 allows characters and device names that Windows cannot save. */
function safeDownloadName(name: string): string {
  if (!IS_WINDOWS) return name;
  const reserved = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i;
  let safe = name
    .replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_")
    .replace(/[. ]+$/g, "");
  if (!safe || safe === "." || safe === "..") safe = "_";
  if (reserved.test(safe)) safe = `_${safe}`;
  if (safe.length > 180) {
    const dot = safe.lastIndexOf(".");
    const extension = dot > 0 && safe.length - dot <= 32 ? safe.slice(dot) : "";
    safe = safe.slice(0, 180 - extension.length) + extension;
    safe = safe.replace(/[. ]+$/g, "");
    if (!safe) safe = "_";
  }
  return safe;
}

interface RemoteFolder {
  id: number;
  name: string;
  files: number;
  size: number;
  /** Where it is, for one found by a search of the whole account. */
  path?: string;
}

interface CreatedFolder {
  folder: RemoteFolder;
  created: boolean;
}

interface PartRef {
  id: number;
  name: string;
  size: number;
}

interface LogicalFile {
  name: string;
  size: number;
  date: string | number | null;
  /** When it was added to the account (CLI 1.9); not changed by a rename or move. */
  added: string | number | null;
  chunked: boolean;
  cli_split: boolean;
  manifest_id: number | null;
  normal_id: number | null;
  parts: PartRef[];
  incomplete: boolean;
  /** The folder it's in, for one found by a search of the whole account. */
  folder_path?: string;
}

/** What `search_account` gives: everything whose name has the text. */
interface SearchResult {
  folders: { id: number; name: string; path: string }[];
  files: LogicalFile[];
  truncated: boolean;
}

/** A public link (`o2cloud share`). */
interface SharedLink {
  id: number;
  url: string;
  path: string | null;
  folder: boolean;
}

/** Something in O2's trash (`o2cloud trash`, CLI 1.7.0). */
interface TrashItem {
  id: number;
  kind: "folder" | "file" | string;
  name: string;
  mediatype: string | null;
  size: number | null;
  deleted: string | null;
  expires: string | null;
}

interface TrashListing {
  items: TrashItem[];
  trash_size: number;
  trash_expiry_minutes: number | null;
  truncated: boolean;
}

interface TrashOutcome {
  done: unknown[];
  failed: { kind?: string; id?: number; name?: string; error?: string }[];
  warnings: string[];
}

interface TrashEmptied {
  folders: number;
  files: number;
  /** Bytes; null when the CLI couldn't read the space after. */
  freed: number | null;
  /** Items listed afterwards, including any moved there meanwhile. */
  left: number | null;
  /** What O2's «empty» left, then deleted one by one (CLI 1.7.1). */
  purged: number | null;
  /** What is still there of what was, with why. */
  not_deleted: { id: number; kind: string; name: string; error: string }[];
}

/** A folder's public link (`o2cloud shares`). */
interface FolderLink {
  id: number;
  url: string;
  uses: number | null;
  folderid: number | null;
  path: string | null;
  foldername: string | null;
  /** "folder" or "file" (CLI 2.2); none, a folder. */
  target_kind?: string | null;
  count?: number | null;
  created?: string | null;
  thumbnail?: string | null;
}

interface VirtualFolder {
  key: string;
  name: string;
  files: number;
  size: number;
  kind: "camera" | "year" | "all" | string;
  /** A label's cover (signed O2 URL). */
  thumbnail?: string;
  /** Where a place is. */
  location?: { lat: number; lon: number };
  /** A moment's day (ISO). */
  date?: string;
  /** An album's artist, or «Varios artistas». */
  artist?: string;
  /** A person's face in its large cover, in fractions of it. */
  face?: Face;
}

interface Face {
  image: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

interface Track {
  id: number;
  name: string;
  path: string | null;
  duration: number | null;
  url: string;
  /** Its tags (none from CLIs before 1.5.0). */
  title: string | null;
  artist: string | null;
  album: string | null;
  track: number | null;
  genre: string | null;
  /** Its album in Música: `media:music-album:<album_key>`. */
  album_key: string;
}

interface Slide {
  id: number;
  name: string;
  date: string | null;
  preview: string;
}

interface LogicalListing {
  path: string;
  folders: RemoteFolder[];
  files: LogicalFile[];
  warnings: string[];
  virtual_folders: VirtualFolder[];
  /** Last listing saved on disk; a fresh one is loading in the background. */
  stale: boolean;
  /** Why the last try to list it failed (here only, not from Rust). */
  error?: string;
}

interface CliInfo {
  path: string;
  version: string;
  source: string;
  available: boolean;
  supported: boolean;
  minimum_version: string;
}

interface StorageSpace {
  quota: number;
  used: number;
  free: number;
  softdeleted: number;
  nolimit: boolean;
}

interface SessionStatus {
  logged_in: boolean;
  raw: string;
  phone: string | null;
  since: string | null;
  session: string | null;
  renews_silently: boolean;
  storage: StorageSpace | null;
  /** Where the CLI keeps the session (CLI 2.0): `keychain` or `file`. */
  stored?: string | null;
}

interface Settings {
  group_camera: boolean;
  hash_non_media: boolean;
  /** Folder uploads don't create folders with nothing to upload. */
  skip_empty_folders?: boolean;
  slideshow_music: string;
  /** "auto" (the system's), "light" or "dark". */
  theme?: string;
  /** Bytes a second; null or 0, no limit. */
  upload_limit?: number | null;
  download_limit?: number | null;
}

interface CliRelease {
  current: string;
  latest: string | null;
  update_available: boolean;
  asset_name: string | null;
  asset_url: string | null;
  notes: string | null;
}

interface TransferProgress {
  id: string;
  kind: "upload" | "download" | string;
  name: string;
  phase: string;
  current: number;
  total: number;
  bytes_done: number;
  bytes_total: number;
  message: string;
}

interface UploadSummary {
  uploaded: number;
  skipped: number;
  /** Left out of folders because O2 never takes them (.tmp, FrontPage's _vti_cnf). */
  left_out?: number;
  failed: string[];
  /** Files O2 already has with the same name and another size. */
  conflicts?: UploadConflict[];
  library_warning?: string | null;
}

/** A file the CLI didn't upload because O2 has one of another size (exit 5). */
interface UploadConflict {
  local: string;
  /** A folder that went as a .zip: uploading it again zips it again. */
  zip?: boolean;
  name: string;
  size: number;
  modified?: string | null;
  cloud: { size: number; modified?: string | null };
}

interface LibraryStats {
  files: number;
  bytes: number;
  copies: number;
  devices: number;
  last_sync: number | null;
  pending_snapshot: boolean;
  device_id: string;
}

interface LibraryCopy {
  folder_id: number | null;
  folder_path: string;
  remote_id: number | null;
  remote_name: string;
  display_name: string;
}

interface PhotoLibraryMatch {
  asset_id: string;
  sha256: string | null;
  copies: LibraryCopy[];
  in_target: boolean;
}

interface PathCheck {
  path: string;
  sha256: string | null;
  copies: LibraryCopy[];
  in_target: boolean;
  is_file: boolean;
}

interface PhotoAsset {
  id: string;
  name: string;
  size: number;
  date: number | null;
  duration: number;
  media_type: "video" | "photo" | string;
  width: number;
  height: number;
}

interface PhotoList {
  assets: PhotoAsset[];
  total: number;
  truncated: boolean;
}

interface PhotoAlbum {
  id: string;
  title: string;
}

interface PhotoAlbums {
  albums: PhotoAlbum[];
}

interface PhotoThumbnail {
  data: string;
}

interface PhotosAccess {
  available: boolean;
  status: string;
}

interface Crumb {
  id: number | null;
  name: string;
  path: string;
  virtual?: string;
  /** What a virtual folder is (`label-people`, `music-album`…). */
  kind?: string;
}

type SortKey = "name" | "size" | "date" | "added";

/** A row of the file list. */
type VirtualEntry = { kind: "virtual"; key: string; name: string; folder: VirtualFolder };
type FolderEntry = { kind: "folder"; key: string; name: string; folder: RemoteFolder };
type FileEntry = { kind: "file"; key: string; name: string; file: LogicalFile };
type Entry = VirtualEntry | FolderEntry | FileEntry;

type MenuEntry =
  | { label: string; hint?: string; danger?: boolean; disabled?: boolean; run: () => void }
  | "separator";

const ROOT: Crumb = { id: null, name: "O2 Cloud", path: "/" };
/** Where uploads from Photos go, whatever folder is open: the root, with
 * what the phone app syncs, so Cámara has all that comes from a photo sync
 * (the user's rule, 2026-12-02). */
const PHOTOS_TARGET = ROOT;
/** Cámara: every photo and video, newest first, in sections by period. */
const CAMERA: Crumb = { id: null, name: "Cámara", path: "/", virtual: "camera/all" };
/** What O2 groups photos into by itself (the CLI's `labels`). */
const MOMENTS: Crumb = { id: null, name: "Momentos", path: "/", virtual: "labels:moments" };
const PLACES: Crumb = { id: null, name: "Lugares", path: "/", virtual: "labels:places" };
const PEOPLE: Crumb = { id: null, name: "Personas", path: "/", virtual: "labels:people" };
/** What O2 files as music or documents, wherever it is. */
const MUSIC: Crumb = { id: null, name: "Música", path: "/", virtual: "media:music" };
const DOCUMENTS: Crumb = { id: null, name: "Documentos", path: "/", virtual: "media:documents" };
/** «Inicio»: space, folders, the trash and the newest files at a glance. */
const HOME: Crumb = { id: null, name: "Inicio", path: "/", virtual: "home" };
/** «Recientes»: the files added to the account last, newest first. */
const RECENT: Crumb = { id: null, name: "Recientes", path: "/", virtual: "recent" };
const PAGE = 500;
const PHOTO_PAGE = 300;
/** O2's per-file limit; the Photos view can filter to the files that hit it. */
const LARGE_FILE = 4 * 1024 ** 3;
const SORT_STORAGE = "o2cloud.sort";
const PLACES_VIEW_STORAGE = "o2cloud.placesView";
const MUSIC_VIEW_STORAGE = "o2cloud.musicView";
/** Música's folders open as `media:music-folder:<folder>`. */
const MUSIC_FOLDER = "media:music-folder:";
/** Música's albums open as `media:music-album:<key>`. */
const MUSIC_ALBUM = "media:music-album:";
/** A search of the whole account: `search:<text>`. */
const SEARCH = "search:";
/** Música's songs with no album tag. */
const NO_ALBUM = `${MUSIC_ALBUM}\u001f`;
/** Folders created in this session that are known to be empty, with expiry. */
const knownEmptyFolders = new Map<number, number>();
const EMPTY_FOLDER_GRACE_MS = 2 * 60_000;

const state = {
  stack: [HOME] as Crumb[],
  listing: null as LogicalListing | null,
  /** Folders at the root, listed in the sidebar. */
  rootFolders: [] as RemoteFolder[],
  cli: null as CliInfo | null,
  session: null as SessionStatus | null,
  settings: {
    group_camera: true,
    slideshow_music: "forget-me-not",
    theme: "auto",
    hash_non_media: false,
  } as Settings,
  queue: new Map<string, TransferProgress>(),
  pendingRelease: null as CliRelease | null,
  loading: false,
  visibleLimit: PAGE,
  sort: loadSort(),
  /** Recientes' own order (newest first), apart from the folders'. */
  recentSort: { key: "added", dir: -1 } as { key: SortKey; dir: 1 | -1 },
  /** Cámara's own order: by when they were taken, newest first. */
  timelineSort: { key: "date", dir: -1 } as { key: SortKey; dir: 1 | -1 },
  filter: "",
  selected: new Set<string>(),
  /** Where a Shift range starts, and the row the arrow keys move from. */
  anchor: null as string | null,
  cursor: null as string | null,
  /** Rows being moved to the trash. */
  trashing: new Set<string>(),
  libraryStats: null as LibraryStats | null,
  photos: {
    available: false,
    status: "unknown",
    assets: [] as PhotoAsset[],
    total: 0,
    truncated: false,
    selected: new Set<string>(),
    matches: new Map<string, PhotoLibraryMatch>(),
    loading: false,
    syncingLibrary: false,
    /** Resolves when the current library match finishes; uploads wait for it. */
    matchPromise: null as Promise<void> | null,
    uploading: false,
    filter: "",
    mediaType: "video",
    onlyLarge: false,
    hideExisting: false,
    albums: [] as PhotoAlbum[],
    albumId: "",
    favoritesOnly: false,
    dateFilter: false,
    startDate: "",
    endDate: "",
    visibleLimit: PHOTO_PAGE,
  },
};

const $ = <T extends HTMLElement>(selector: string): T => {
  const el = document.querySelector<T>(selector);
  if (!el) throw new Error(`No existe ${selector}`);
  return el;
};

function currentCrumb(): Crumb {
  return state.stack[state.stack.length - 1];
}

/** Whether the view is O2 Cloud's root folder (not Inicio or Recientes,
 * which are on their own too). */
function atRoot(): boolean {
  return state.stack.length === 1 && !state.stack[0].virtual;
}

function crumbKey(crumb: Crumb): string {
  return `${crumb.id ?? ""}|${crumb.path}|${crumb.virtual ?? ""}`;
}

function joinPath(parent: string, name: string): string {
  return parent === "/" ? `/${name}` : `${parent.replace(/\/+$/, "")}/${name}`;
}

function plural(count: number, one: string, many: string): string {
  return `${count.toLocaleString("es-ES")} ${count === 1 ? one : many}`;
}

function formatSize(bytes: number | null | undefined): string {
  if (bytes == null || bytes < 0) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  const digits = value >= 100 || unit === 0 ? 0 : 1;
  return `${value.toFixed(digits).replace(".", ",")} ${units[unit]}`;
}

function timeOf(value: string | number | null): number | null {
  if (value == null || value === "") return null;
  const time = new Date(value).getTime();
  return Number.isNaN(time) ? null : time;
}

function formatDate(value: string | number | null): string {
  const time = timeOf(value);
  if (time == null) return "—";
  return new Date(time).toLocaleString("es-ES", {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function formatAgo(timestamp: number | null): string {
  if (timestamp == null) return "nunca";
  const seconds = Math.max(0, Math.round((Date.now() - timestamp) / 1000));
  if (seconds < 60) return "hace un momento";
  if (seconds < 3600) return `hace ${Math.round(seconds / 60)} min`;
  if (seconds < 86400) return `hace ${Math.round(seconds / 3600)} h`;
  return `hace ${Math.round(seconds / 86400)} días`;
}

interface ToastAction {
  label: string;
  run: () => void;
}

/**
 * Show a notification, with a button to close it and, with `action`, that
 * button too. `timeout` 0 keeps it until it's closed: one with a button
 * mustn't vanish before it can be reached.
 */
function toast(
  message: string,
  type: "info" | "success" | "error" = "info",
  timeout = 5000,
  action?: ToastAction,
): () => void {
  const container = $("#toast-container");
  // The same notice again: the one showing stays, its time starts over.
  const same = [...container.querySelectorAll<HTMLElement>(".toast:not(.leaving)")].find(
    (shown) =>
      shown.dataset.message === message &&
      shown.dataset.type === type &&
      (shown.dataset.action ?? "") === (action?.label ?? ""),
  );
  if (same) {
    toastRestarts.get(same)?.();
    return () => same.querySelector<HTMLButtonElement>(".toast-close")?.click();
  }

  const el = document.createElement("div");
  el.className = `toast ${type}`;
  // One that waits to be closed (an update, a button) is never pushed out.
  if (timeout <= 0 || action) el.classList.add("sticky");
  el.dataset.message = message;
  el.dataset.type = type;
  if (action) el.dataset.action = action.label;
  // Errors interrupt a screen reader; the rest wait their turn (the
  // container is a polite live region).
  if (type === "error") el.setAttribute("role", "alert");
  let leaving = false;
  let timer = 0;
  let running = false;
  const dismiss = () => {
    if (leaving) return;
    leaving = true;
    window.clearTimeout(timer);
    el.classList.add("leaving");
    window.setTimeout(() => el.remove(), 250);
  };

  const badge = document.createElement("span");
  badge.className = "toast-icon";
  badge.appendChild(icon(type === "success" ? "check" : type === "error" ? "alert" : "info", 15));

  // The first line says it; the rest (a CLI's explanation) on request.
  const [first, ...rest] = message.trim().split("\n");
  const body = document.createElement("div");
  body.className = "toast-body";
  const text = document.createElement("div");
  text.className = "toast-text";
  text.textContent = first;
  body.appendChild(text);
  const more = rest.join("\n").trim();
  if (more) {
    const details = document.createElement("pre");
    details.className = "toast-details hidden";
    details.textContent = more;
    const toggle = document.createElement("button");
    toggle.type = "button";
    toggle.className = "link-btn toast-more";
    toggle.textContent = "Ver detalles";
    toggle.addEventListener("click", () => {
      const open = details.classList.toggle("hidden") === false;
      toggle.textContent = open ? "Ocultar detalles" : "Ver detalles";
      // Being read: it stays until closed.
      if (open) {
        window.clearTimeout(timer);
        running = false;
        el.classList.add("kept");
      }
    });
    body.append(toggle, details);
  }
  if (action) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "secondary-btn";
    button.textContent = action.label;
    button.addEventListener("click", () => {
      dismiss();
      action.run();
    });
    body.appendChild(button);
  }
  const close = document.createElement("button");
  close.type = "button";
  close.className = "icon-btn toast-close";
  close.setAttribute("aria-label", "Cerrar aviso");
  close.appendChild(icon("close", 14));
  close.addEventListener("click", dismiss);
  el.append(badge, body, close);

  // Time left, as a bar that empties; it waits while the pointer is on it.
  if (timeout > 0) {
    const bar = document.createElement("span");
    bar.className = "toast-timer";
    bar.style.animationDuration = `${timeout}ms`;
    el.appendChild(bar);
    let left = timeout;
    let started = 0;
    const run = () => {
      running = true;
      started = Date.now();
      timer = window.setTimeout(dismiss, left);
    };
    const pause = () => {
      if (!running) return;
      running = false;
      window.clearTimeout(timer);
      left = Math.max(1500, left - (Date.now() - started));
    };
    // With the pointer on it, or the keyboard in it, it waits.
    const resume = () => {
      if (!running && !el.classList.contains("kept") && !el.matches(":hover, :focus-within")) run();
    };
    el.addEventListener("mouseenter", pause);
    el.addEventListener("focusin", pause);
    el.addEventListener("mouseleave", resume);
    el.addEventListener("focusout", () => setTimeout(resume));
    toastRestarts.set(el, () => {
      if (el.classList.contains("kept")) return;
      window.clearTimeout(timer);
      left = timeout;
      bar.style.animation = "none";
      void bar.offsetWidth;
      bar.style.animation = "";
      bar.style.animationDuration = `${timeout}ms`;
      run();
    });
    run();
  }
  container.appendChild(el);
  // Not a wall of them: the oldest that would go by themselves go first.
  const shown = container.querySelectorAll<HTMLElement>(".toast:not(.leaving)");
  const passing = [...shown].filter((shownToast) => !shownToast.classList.contains("sticky"));
  for (const old of passing.slice(0, Math.max(0, shown.length - MAX_TOASTS))) {
    old.querySelector<HTMLButtonElement>(".toast-close")?.click();
  }
  return dismiss;
}

/** At most this many notices at once. */
const MAX_TOASTS = 4;
/** How to start a notice's time over, when it is shown again. */
const toastRestarts = new WeakMap<HTMLElement, () => void>();

function isSessionError(message: string): boolean {
  return /sesión de O2 ha caducado|Session expired|Authentication failed|Not logged in/i.test(message);
}

/** Show an error; if it says the O2 session is gone, ask for a new login. */
function reportError(error: unknown, timeout = 10000) {
  const message = String(error);
  toast(message, "error", timeout);
  if (isSessionError(message)) void refreshSession();
}

function loadSort(): { key: SortKey; dir: 1 | -1 } {
  try {
    const saved = JSON.parse(localStorage.getItem(SORT_STORAGE) ?? "null");
    if (
      saved &&
      ["name", "size", "date", "added"].includes(saved.key) &&
      (saved.dir === 1 || saved.dir === -1)
    ) {
      return saved;
    }
  } catch {
    // Storage unavailable: use the default.
  }
  return { key: "name", dir: 1 };
}

/** A view chosen before (how Lugares or Música are shown), or `fallback`. */
function loadChoice<T extends string>(key: string, choices: readonly T[], fallback: T): T {
  try {
    const saved = localStorage.getItem(key);
    if (saved && (choices as readonly string[]).includes(saved)) return saved as T;
  } catch {
    // Storage unavailable: the default.
  }
  return fallback;
}

function saveChoice(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Not remembered this time.
  }
}

function saveSort() {
  try {
    localStorage.setItem(SORT_STORAGE, JSON.stringify(state.sort));
  } catch {
    // Not remembered this time.
  }
}

// ---------- Modals ----------

function setLoginStatus(message: string, type: "info" | "error" = "info") {
  const el = $("#login-status");
  el.textContent = message;
  el.className = `login-status ${type === "error" ? "error" : ""}`;
}

function showLoginModal() {
  $("#login-modal").classList.remove("hidden");
  setLoginStatus("");
}

function hideLoginModal() {
  $("#login-modal").classList.add("hidden");
}

/** Ajustes' sections, in the order the side lists them, by their title. */
const SETTINGS_PANES: [string, string, IconName][] = [
  ["Subidas y vista", "General", "sliders"],
  ["Velocidad de las transferencias", "Transferencias", "gauge"],
  ["Sesión", "Sesión", "person"],
  ["Biblioteca de subidas", "Biblioteca", "library"],
  ["Caché", "Caché", "archive"],
  ["App O2 Cloud", "App", "app"],
  ["CLI de O2 Cloud", "CLI", "terminal"],
  ["Atajos de teclado", "Atajos", "keyboard"],
];
let settingsPane = 0;
const SESSION_PANE = 2;
const CLI_PANE = 6;

/** Ajustes: one list of sections; the side goes to one, and lights the
 * one in view. */
function buildSettingsNav() {
  const pane = $("#settings-pane");
  const sections = [...pane.querySelectorAll<HTMLElement>(".settings-section")];
  // In the side's order.
  for (const [title] of SETTINGS_PANES) {
    const section = sections.find((s) => s.querySelector("h3")?.textContent?.trim() === title);
    if (section) pane.appendChild(section);
  }
  pane.addEventListener("scroll", markSettingsPane, { passive: true });
  const list = $("#settings-nav-list");
  list.replaceChildren();
  SETTINGS_PANES.forEach(([title, label, glyph], index) => {
    const section = sections.find((s) => s.querySelector("h3")?.textContent?.trim() === title);
    if (!section) return;
    section.dataset.pane = String(index);
    const button = document.createElement("button");
    button.type = "button";
    button.className = "settings-nav-item";
    button.dataset.pane = String(index);
    button.append(icon(glyph, 18), label);
    button.addEventListener("click", () => showSettingsPane(index, true));
    list.appendChild(button);
  });
}

/** Go to a section of Ajustes (an index of SETTINGS_PANES). */
function showSettingsPane(index: number, smooth = false) {
  settingsPane = index;
  const pane = $("#settings-pane");
  const section = pane.querySelector<HTMLElement>(`.settings-section[data-pane="${index}"]`);
  pane.scrollTo({ top: index === 0 || !section ? 0 : section.offsetTop - 16, behavior: smooth ? "smooth" : "auto" });
  lightSettingsPane(index);
}

function lightSettingsPane(index: number) {
  for (const button of document.querySelectorAll<HTMLElement>(".settings-nav-item")) {
    const current = button.dataset.pane === String(index);
    button.classList.toggle("active", current);
    if (current) button.setAttribute("aria-current", "true");
    else button.removeAttribute("aria-current");
  }
}

/** The section at the top of the list, or the last at its end. */
function markSettingsPane() {
  const pane = $("#settings-pane");
  const sections = [...pane.querySelectorAll<HTMLElement>(".settings-section")];
  let current = sections[0];
  if (pane.scrollTop + pane.clientHeight >= pane.scrollHeight - 4) {
    current = sections[sections.length - 1];
  } else {
    for (const section of sections) {
      if (section.offsetTop - 40 <= pane.scrollTop) current = section;
    }
  }
  if (current?.dataset.pane) {
    settingsPane = Number(current.dataset.pane);
    lightSettingsPane(settingsPane);
  }
}

/** Open Ajustes, on `pane` (an index of SETTINGS_PANES) or the last one. */
function showSettings(pane?: number) {
  populateSettings();
  showSettingsPane(pane ?? settingsPane);
  $("#settings-modal").classList.remove("hidden");
}

/** Where the CLI in use comes from, as Ajustes says it. */
const CLI_SOURCES: Record<string, string> = {
  bundled: "Incluido en la app",
  managed: "Actualizado por la app",
  env: "O2CLOUD_CLI (variable de entorno)",
};

/** A box of details in Ajustes: «label: value» rows, or a line of text.
 * A third `true` sets the value in monospace (a path). */
function fillDetails(box: HTMLElement, rows: (string | null | [string, string, boolean?])[]) {
  box.replaceChildren();
  for (const row of rows) {
    if (!row) continue;
    const line = document.createElement("div");
    if (typeof row === "string") {
      line.className = "detail-note";
      line.textContent = row;
    } else {
      line.className = "detail-row";
      const label = document.createElement("span");
      label.className = "detail-label";
      label.textContent = row[0];
      const value = document.createElement("span");
      value.className = row[2] ? "detail-value mono" : "detail-value";
      value.textContent = row[1];
      line.append(label, value);
    }
    box.appendChild(line);
  }
}

// ---------- Ajustes: listening to the slideshow's music ----------

let musicPreview: HTMLAudioElement | null = null;

/** Show the preview button as playing or not, and off with no music. */
function showMusicPreview() {
  const button = $("#slideshow-music-preview") as HTMLButtonElement;
  const track = ($("#slideshow-music") as HTMLSelectElement).value;
  const playing = !!musicPreview && !musicPreview.paused;
  button.disabled = track === "none";
  button.setAttribute("aria-pressed", String(playing));
  button.setAttribute("aria-label", playing ? "Pausar" : "Escuchar");
  button.title = playing ? "Pausar" : "Escuchar";
  button.replaceChildren(icon(playing ? "pause" : "play", 16));
}

function toggleMusicPreview() {
  const track = ($("#slideshow-music") as HTMLSelectElement).value;
  if (track === "none") return;
  if (musicPreview && !musicPreview.paused) {
    musicPreview.pause();
  } else {
    if (!musicPreview || !musicPreview.src.endsWith(`/music/${track}.mp3`)) {
      stopMusicPreview();
      musicPreview = new Audio(`/music/${track}.mp3`);
      musicPreview.volume = 0.7;
      musicPreview.addEventListener("ended", showMusicPreview);
      musicPreview.addEventListener("pause", showMusicPreview);
      musicPreview.addEventListener("play", showMusicPreview);
    }
    void musicPreview.play().catch(() => showMusicPreview());
  }
  showMusicPreview();
}

/** Another track chosen: it plays instead, if one was playing. */
function changeMusicPreview() {
  const playing = !!musicPreview && !musicPreview.paused;
  stopMusicPreview();
  if (playing) toggleMusicPreview();
  showMusicPreview();
}

function stopMusicPreview() {
  if (!musicPreview) return;
  musicPreview.pause();
  musicPreview.src = "";
  musicPreview = null;
}

// ---------- Theme ----------

const systemLight = window.matchMedia("(prefers-color-scheme: light)");

/** Paint the page as Ajustes says: light, dark, or the system's. */
function applyTheme() {
  const theme = state.settings.theme ?? "auto";
  const light = theme === "light" || (theme === "auto" && systemLight.matches);
  document.documentElement.dataset.theme = light ? "light" : "dark";
  localStorage.setItem(THEME_STORAGE, theme);
}

/** The theme last used, applied before the settings are read: the page
 * doesn't start dark and then turn light. */
const THEME_STORAGE = "o2cloud.theme";
{
  const theme = localStorage.getItem(THEME_STORAGE) ?? "auto";
  const light = theme === "light" || (theme === "auto" && systemLight.matches);
  document.documentElement.dataset.theme = light ? "light" : "dark";
}

/** A theme chosen: shown at once, and kept (no need for Guardar). */
async function changeTheme(theme: string) {
  const before = state.settings;
  state.settings = { ...state.settings, theme };
  applyTheme();
  try {
    state.settings = await invoke<Settings>("save_settings", { settings: { ...before, theme } });
  } catch (err) {
    state.settings = before;
    ($("#theme") as HTMLSelectElement).value = before.theme ?? "auto";
    applyTheme();
    reportError(err);
  }
  applyTheme();
}

function hideSettings() {
  stopMusicPreview();
  showMusicPreview();
  $("#settings-modal").classList.add("hidden");
}

function anyModalOpen(): boolean {
  return [...document.querySelectorAll(".modal")].some((m) => !m.classList.contains("hidden"));
}

const FOCUSABLE =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function visibleFocusables(root: Element): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
    (el) => el.offsetParent !== null || el === document.activeElement,
  );
}

/**
 * Dialogs for keyboard and screen-reader users: focus moves into a dialog
 * when it opens, Tab stays inside it, and focus goes back where it was when
 * it closes. Works for every `.modal`, however it's shown or hidden.
 */
function manageDialogFocus() {
  const returnTo = new Map<Element, HTMLElement | null>();
  const observer = new MutationObserver((records) => {
    for (const record of records) {
      const modal = record.target as HTMLElement;
      const open = !modal.classList.contains("hidden");
      if (open && !returnTo.has(modal)) {
        returnTo.set(modal, document.activeElement as HTMLElement | null);
        // After the code that opened it has filled it in.
        window.setTimeout(() => {
          if (modal.contains(document.activeElement)) return;
          const dialog =
            modal.getAttribute("role") === "dialog"
              ? modal
              : (modal.querySelector<HTMLElement>("[role=dialog]") ?? modal);
          const first =
            dialog.querySelector<HTMLElement>("input:not([type=checkbox]):not([disabled])") ??
            visibleFocusables(dialog)[0];
          first?.focus();
          // Nothing to focus yet (still loading, or hidden): the dialog.
          if (!dialog.contains(document.activeElement)) dialog.focus();
        }, 0);
      } else if (!open && returnTo.has(modal)) {
        const previous = returnTo.get(modal);
        returnTo.delete(modal);
        if (previous && document.contains(previous)) previous.focus();
      }
    }
  });
  for (const modal of document.querySelectorAll(".modal")) {
    observer.observe(modal, { attributes: true, attributeFilter: ["class"] });
  }
  document.addEventListener("keydown", (event) => {
    if (event.key !== "Tab") return;
    const modal = [...document.querySelectorAll<HTMLElement>(".modal")].find(
      (m) => !m.classList.contains("hidden"),
    );
    if (!modal) return;
    const items = visibleFocusables(modal);
    if (!items.length) return;
    const first = items[0];
    const last = items[items.length - 1];
    if (event.shiftKey && (document.activeElement === first || !modal.contains(document.activeElement))) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && (document.activeElement === last || !modal.contains(document.activeElement))) {
      event.preventDefault();
      first.focus();
    }
  });
}

// ---------- Top bar ----------

function renderSession() {
  const badge = $("#session-badge");
  const text = $("#session-text");
  if (state.session?.logged_in) {
    badge.classList.add("online");
    badge.classList.remove("offline");
    text.textContent = "Conectado";
    badge.title = [
      "Conectado",
      state.session.phone,
      state.session.storage ? storageLabel(state.session.storage) : null,
    ]
      .filter(Boolean)
      .join(" · ");
  } else {
    badge.classList.add("offline");
    badge.classList.remove("online");
    text.textContent = "Sin sesión";
    badge.title = "Sin sesión: pulsa para iniciar sesión";
  }
}

function storageLabel(storage: StorageSpace): string {
  return storage.nolimit
    ? `${formatSize(storage.used)} usados`
    : `${formatSize(storage.used)} de ${formatSize(storage.quota)}`;
}

/** The account's space, last read (`quota`). */
let lastQuota: StorageSpace | null = null;

/** How full the account is, 0–100; null without a limit. */
function usedPercent(quota: StorageSpace): number | null {
  if (quota.nolimit || quota.quota <= 0) return null;
  return Math.min(100, (quota.used / quota.quota) * 100);
}

/** A percentage as the cards show it: «0,1 %» when small, whole otherwise. */
function formatPercent(percent: number): string {
  const digits = percent > 0 && percent < 10 ? 1 : 0;
  return `${percent.toLocaleString("es-ES", { maximumFractionDigits: digits })} %`;
}

async function refreshQuota() {
  const text = $("#quota-text");
  const bar = $("#quota-bar");
  try {
    const quota = await invoke<StorageSpace>("get_quota");
    lastQuota = quota;
    text.textContent = storageLabel(quota);
    const percent = usedPercent(quota);
    bar.classList.toggle("hidden", percent == null);
    $("#quota-percent").textContent = percent == null ? "" : formatPercent(percent);
    if (percent != null) {
      $("#quota-fill").style.width = `${percent}%`;
    }
    if (currentCrumb().virtual === "home") renderHomeSpace();
    $("#quota").title = [
      quota.free ? `Libre: ${formatSize(quota.free)}` : "",
      quota.softdeleted ? `En la papelera: ${formatSize(quota.softdeleted)}` : "",
    ]
      .filter(Boolean)
      .join(" · ");
  } catch {
    text.textContent = "—";
    $("#quota-percent").textContent = "";
    bar.classList.add("hidden");
  }
}

// ---------- Sidebar and path bar ----------

type Place = { icon: IconName; label: string; stack: Crumb[]; active: boolean; run?: () => void };

/** The sidebar: where files are, then what O2 groups by itself. */
function renderPlaces() {
  const top = state.stack[1];
  const view = currentCrumb().virtual;
  fillPlaces($("#home-nav"), [
    { icon: "home", label: "Inicio", stack: [HOME], active: view === "home" },
    { icon: "clock", label: "Recientes", stack: [RECENT], active: view === "recent" },
  ]);
  const places: Place[] = [{ icon: "cloud", label: "O2 Cloud", stack: [ROOT], active: atRoot() }];
  if (state.settings.group_camera) {
    places.push({
      icon: "camera",
      label: "Cámara",
      stack: [ROOT, CAMERA],
      active: top?.virtual?.startsWith("camera") ?? false,
    });
  }
  // A label opened from one of these keeps its place highlighted.
  const grouped = (items: (readonly [IconName, Crumb])[]): Place[] =>
    items.map(([icon, crumb]) => ({
      icon,
      label: crumb.name,
      stack: [ROOT, crumb],
      active: state.stack.some((c) => c.virtual === crumb.virtual),
    }));
  for (const folder of state.rootFolders) {
    places.push({
      icon: "folder",
      label: folder.name,
      stack: [ROOT, { id: folder.id, name: folder.name, path: joinPath("/", folder.name) }],
      active: top?.id === folder.id,
    });
  }

  // While in a grouped view, "O2 Cloud" is not where you are.
  if (
    state.stack.some(
      (c) => c.virtual?.startsWith("label") || c.virtual?.startsWith("media:") || c.virtual?.startsWith(SEARCH),
    )
  ) {
    places[0].active = false;
  }
  fillPlaces($("#places"), places);
  fillPlaces(
    $("#memories"),
    grouped([
      ["sparkles", MOMENTS],
      ["pin", PLACES],
      ["person", PEOPLE],
    ]),
  );
  fillPlaces($("#library"), [
    ...grouped([
      ["music", MUSIC],
      ["file", DOCUMENTS],
    ]),
    { icon: "link", label: "Enlaces compartidos", stack: [], active: false, run: () => void openShares() },
    { icon: "trash", label: "Papelera", stack: [], active: false, run: () => void openTrash() },
  ]);
}

function fillPlaces(nav: HTMLElement, places: Place[]) {
  nav.replaceChildren();
  for (const place of places) {
    const button = document.createElement("button");
    button.className = `place${place.active ? " active" : ""}`;
    if (place.active) button.setAttribute("aria-current", "page");
    button.title = place.label;
    const glyph = document.createElement("span");
    glyph.className = "place-icon";
    glyph.appendChild(icon(place.icon, 20));
    const label = document.createElement("span");
    label.className = "place-label";
    label.textContent = place.label;
    button.append(glyph, label);
    button.addEventListener("click", () => (place.run ? place.run() : navigate(place.stack)));
    nav.appendChild(button);
  }
}

function renderPathbar() {
  const nav = $("#breadcrumbs");
  nav.replaceChildren();
  // Recuerdos and Biblioteca are sections of their own, not folders of
  // O2 Cloud: their path starts with them.
  const section = state.stack[1]?.virtual ?? "";
  const first = section.startsWith("labels:") || section.startsWith("media:") ? 1 : 0;
  state.stack.forEach((crumb, index) => {
    if (index < first) return;
    if (index > first) {
      const sep = document.createElement("span");
      sep.className = "crumb-sep";
      sep.textContent = "›";
      nav.appendChild(sep);
    }
    const button = document.createElement("button");
    button.className = "crumb";
    button.textContent = crumb.name;
    button.title = crumb.name;
    if (index === state.stack.length - 1) button.classList.add("current");
    button.addEventListener("click", () => navigate(state.stack.slice(0, index + 1)));
    nav.appendChild(button);
  });
  ($("#back-btn") as HTMLButtonElement).disabled = state.stack.length === 1;
  const crumb = currentCrumb();
  const kinds: Record<string, string> = { "media:music": "Música", "media:documents": "Documentos" };
  $("#drop-text").textContent = kinds[crumb.virtual ?? ""]
    ? `Suelta para subir a O2 Cloud: aparecerá en ${kinds[crumb.virtual!]}`
    : groupedView() === "labels"
      ? "Aquí no se puede subir"
      : `Suelta para subir a ${crumb.virtual ? "O2 Cloud" : crumb.name}`;
}

function navigate(stack: Crumb[]) {
  state.stack = stack;
  state.selected.clear();
  state.anchor = null;
  state.cursor = null;
  state.filter = "";
  ($("#search") as HTMLInputElement).value = "";
  hideMenu();
  void refresh();
}

function goUp() {
  if (state.stack.length > 1) navigate(state.stack.slice(0, -1));
}

function openFolder(folder: RemoteFolder) {
  const crumb = currentCrumb();
  navigate([
    ...state.stack,
    { id: folder.id, name: folder.name, path: folder.path ?? joinPath(crumb.path, folder.name) },
  ]);
}

/** Open a folder by its path, with a crumb for each folder above it. */
function openFolderPath(path: string) {
  const stack: Crumb[] = [ROOT];
  let parent = "/";
  for (const name of path.split("/").filter(Boolean)) {
    parent = joinPath(parent, name);
    stack.push({ id: null, name, path: parent });
  }
  navigate(stack);
}

function openVirtualFolder(folder: VirtualFolder) {
  // Cámara opens on all its photos, in sections by period.
  if (folder.key === "camera") {
    navigate([...state.stack, CAMERA]);
    return;
  }
  navigate([
    ...state.stack,
    { id: null, name: folderTitle(folder), path: currentCrumb().path, virtual: folder.key, kind: folder.kind },
  ]);
}

/** A moment's name with its day as people read it ("… · 26 nov 2026"). */
function folderTitle(folder: VirtualFolder): string {
  if (folder.kind === "music-folder") return lastSegment(folder.name);
  // Two «Greatest Hits» apart in the path too.
  if (folder.kind === "music-album") return folder.artist ? `${folder.name} · ${folder.artist}` : folder.name;
  const day = folder.date?.slice(0, 10);
  if (!day || !/^\d{4}-\d{2}-\d{2}$/.test(day)) return folder.name;
  return `${folder.name} · ${new Date(`${day}T12:00:00`).toLocaleDateString("es-ES", { dateStyle: "medium" })}`;
}

// ---------- Entries: sorting and filtering ----------

const collator = new Intl.Collator("es", { numeric: true, sensitivity: "base" });

/** Names as compared by the filter, worked out once each: filtering a
 * list of thousands doesn't redo them on every key. */
const normalized = new Map<string, string>();
function normalize(text: string): string {
  let plain = normalized.get(text);
  if (plain === undefined) {
    plain = text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();
    if (normalized.size > 50_000) normalized.clear();
    normalized.set(text, plain);
  }
  return plain;
}

function sizeOf(entry: Entry): number {
  return entry.kind === "file" ? entry.file.size : entry.folder.size;
}

function dateOf(entry: Entry, key: "date" | "added" = "date"): number | null {
  return entry.kind === "file"
    ? timeOf(key === "added" ? entry.file.added : entry.file.date)
    : null;
}

/** The view's order: Recientes and Cámara keep their own, newest first
 * to start; the folders share one. */
function currentSort(): { key: SortKey; dir: 1 | -1 } {
  const view = currentCrumb().virtual ?? "";
  if (view === "recent") return state.recentSort;
  if (isTimeline(view)) return state.timelineSort;
  return state.sort;
}

/** By the chosen column; unknown dates last; then by name. */
function compareEntries(a: Entry, b: Entry): number {
  const { key, dir } = currentSort();
  if (key === "size") {
    const diff = sizeOf(a) - sizeOf(b);
    if (diff) return diff * dir;
  } else if (key === "date" || key === "added") {
    const ta = dateOf(a, key);
    const tb = dateOf(b, key);
    if (ta !== tb) {
      if (ta == null) return 1;
      if (tb == null) return -1;
      return (ta - tb) * dir;
    }
  }
  return collator.compare(a.name, b.name) * (key === "name" ? dir : 1);
}

function fileKey(file: LogicalFile): string {
  if (file.normal_id != null) return `file:${file.normal_id}`;
  // Search results come from many folders: the same name can be in two.
  const where = file.folder_path != null ? `${file.folder_path}/` : "";
  return `${file.cli_split ? "cli" : "chunked"}:${where}${file.name}`;
}

let entriesCache = {
  listing: null as LogicalListing | null,
  signature: "",
  entries: [] as Entry[],
};

/** Virtual folders in their own order, then folders, then files. */
function visibleEntries(): Entry[] {
  const listing = state.listing;
  if (!listing) return [];
  const sort = currentSort();
  const signature = `${sort.key}:${sort.dir}:${state.filter}:${musicView}`;
  if (entriesCache.listing === listing && entriesCache.signature === signature) {
    return entriesCache.entries;
  }

  const needle = normalize(state.filter.trim());
  const matches = (name: string) => !needle || normalize(name).includes(needle);
  const virtual: VirtualEntry[] = (listing.virtual_folders ?? [])
    .filter((v) => matches(v.name) || (!!v.artist && matches(v.artist)))
    .map((folder): VirtualEntry => ({
      kind: "virtual",
      key: `virtual:${folder.key}`,
      // A folder of Música by its own name; its path is shown beside it.
      name: folder.kind === "music-folder" ? lastSegment(folder.name) : folder.name,
      folder,
    }));
  const folders: Entry[] = listing.folders
    .filter((f) => matches(f.name))
    .map((folder): Entry => ({ kind: "folder", key: `folder:${folder.id}`, name: folder.name, folder }))
    .sort(compareEntries);
  const files: Entry[] = listing.files
    .filter((f) => matches(f.name))
    .map((file): Entry => ({ kind: "file", key: fileKey(file), name: file.name, file }));
  // An album keeps its own order: by track number.
  const view = currentCrumb().virtual ?? "";
  if (!view.startsWith(MUSIC_ALBUM)) files.sort(compareEntries);

  let entries = [...virtual, ...folders, ...files];
  // Música shows its songs, its albums or its folders: one at a time.
  if (view === "media:music") {
    const kind = musicView === "albums" ? "music-album" : "music-folder";
    const noAlbum = (entry: VirtualEntry) => entry.folder.key === NO_ALBUM;
    entries =
      musicView === "songs"
        ? files
        : virtual
            .filter((entry) => entry.folder.kind === kind)
            // «Sin álbum» last, as «Sin fecha» in Cámara.
            .sort((a, b) => Number(noAlbum(a)) - Number(noAlbum(b)) || compareEntries(a, b));
  }
  entriesCache = { listing, signature, entries };
  return entries;
}

function selectableKeys(): string[] {
  return visibleEntries()
    .filter((entry) => entry.kind !== "virtual")
    .map((entry) => entry.key);
}

function selectedEntries(): (FolderEntry | FileEntry)[] {
  return visibleEntries().filter(
    (entry): entry is FolderEntry | FileEntry =>
      entry.kind !== "virtual" && state.selected.has(entry.key),
  );
}

// ---------- File list ----------

const rowByKey = new Map<string, HTMLTableRowElement>();

const SVG_NS = "http://www.w3.org/2000/svg";
const ICON_PATHS = {
  download: "M12 4v11m0 0-4-4m4 4 4-4M5 19h14",
  trash: "M4 7h16M10 11v6m4-6v6M9 7V5h6v2M6 7l1 12h10l1-12",
  play: "M8 5.5v13l10.5-6.5z",
  pencil: "M14.5 5.5l4 4-10 10h-4v-4zM12.5 7.5l4 4",
};

function svgIcon(name: keyof typeof ICON_PATHS): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.8");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(SVG_NS, "path");
  path.setAttribute("d", ICON_PATHS[name]);
  svg.appendChild(path);
  return svg;
}

const VIDEO_NAME = /\.(mov|mp4|m4v|3gp|3g2|avi|mkv|webm|mts|m2ts|mpe?g|wmv|flv)$/i;
const AUDIO_NAME = /\.(mp3|m4a|flac|wav|aac|ogg|opus|aiff?)$/i;
const IMAGE_NAME = /\.(jpe?g|png|heic|heif|gif|webp|tiff?|bmp|dng|raw|cr[23]|nef|arw|avif)$/i;
const PDF_NAME = /\.pdf$/i;

/** A song the player may stream (whole, not in parts). */
function isAudio(file: LogicalFile): boolean {
  return AUDIO_NAME.test(file.name) && !file.chunked;
}

/** The last part of a path: `musica/Queen/Live` → `Live`. */
function lastSegment(path: string): string {
  return path.split("/").filter(Boolean).pop() ?? path;
}

/** The folder `path` is in: `/a/b` → `/a`, `/a` → `/`. */
function parentPath(path: string): string {
  const parts = path.split("/").filter(Boolean);
  return `/${parts.slice(0, -1).join("/")}`;
}

const FILE_ICONS: [RegExp, IconName][] = [
  [IMAGE_NAME, "photo"],
  [VIDEO_NAME, "video"],
  [AUDIO_NAME, "music"],
  [/\.(zip|rar|7z|tar|gz|tgz|bz2|xz|dmg|iso)$/i, "archive"],
];

/** A file's icon by its name. */
function fileIcon(name: string): IconName {
  return FILE_ICONS.find(([pattern]) => pattern.test(name))?.[1] ?? "file";
}

function entryIcon(entry: Entry): IconName {
  if (entry.kind === "virtual") {
    if (entry.folder.kind === "music-album") return "disc";
    if (entry.folder.kind === "music-folder") return "folder";
    return entry.folder.kind === "camera" ? "camera" : entry.folder.kind === "year" ? "calendar" : "folder";
  }
  if (entry.kind === "folder") return "folder";
  if (entry.file.chunked) return "parts";
  return fileIcon(entry.name);
}

function makeAction(
  icon: keyof typeof ICON_PATHS,
  title: string,
  onClick: () => void,
  danger = false,
): HTMLButtonElement {
  const button = document.createElement("button");
  button.className = `row-action${danger ? " danger" : ""}`;
  button.title = title;
  button.setAttribute("aria-label", title);
  button.appendChild(svgIcon(icon));
  button.addEventListener("click", (event) => {
    event.stopPropagation();
    onClick();
  });
  button.addEventListener("dblclick", (event) => event.stopPropagation());
  return button;
}

function cell(className: string): HTMLTableCellElement {
  const td = document.createElement("td");
  td.className = className;
  return td;
}

function renderRow(entry: Entry): HTMLTableRowElement {
  const tr = document.createElement("tr");
  tr.className = `row ${entry.kind}-row${isPerson(entry) ? " person-row" : ""}`;
  tr.dataset.key = entry.key;
  tr.classList.toggle("selected", state.selected.has(entry.key));
  tr.classList.toggle("trashing", state.trashing.has(entry.key));
  tr.addEventListener("click", (event) => onRowClick(event, entry));
  tr.addEventListener("dblclick", () => openEntry(entry));
  tr.addEventListener("contextmenu", (event) => onRowContextMenu(event, entry));

  const check = cell("col-check");
  if (entry.kind !== "virtual") {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = state.selected.has(entry.key);
    box.setAttribute("aria-label", `Seleccionar ${entry.name}`);
    box.addEventListener("click", (event) => {
      event.stopPropagation();
      toggleSelected(entry.key);
      state.anchor = entry.key;
      state.cursor = entry.key;
      updateSelection();
    });
    box.addEventListener("dblclick", (event) => event.stopPropagation());
    check.appendChild(box);
  }

  const nameCell = cell("col-name");
  const wrap = document.createElement("div");
  wrap.className = "name-wrap";
  const glyph = document.createElement("span");
  glyph.className = `row-icon icon-${entryIcon(entry)}`;
  glyph.appendChild(icon(entryIcon(entry)));
  if (entry.kind === "file" && previewable(entry.file)) watchRowThumbnail(tr, glyph, entry.file);
  // A person: its face, as O2's website shows it.
  // A place, a person or a moment: its cover photo, as on the cards, once
  // the row is about to be seen.
  const showCover = (folder: VirtualFolder) => {
    if (!folder.thumbnail) {
      glyph.replaceChildren(icon(entryIcon(entry)));
      glyph.classList.remove("has-thumb");
      return;
    }
    whenVisible(glyph, () => {
      const cover = new Image();
      cover.className = "row-thumb";
      cover.alt = "";
      cover.decoding = "async";
      cover.referrerPolicy = "no-referrer";
      cover.onload = () => {
        glyph.replaceChildren(cover);
        glyph.classList.add("has-thumb");
      };
      cover.src = folder.thumbnail!;
    });
  };
  if (entry.kind === "virtual" && entry.folder.face) {
    // A person: its face, as O2's website shows it; its cover if that fails.
    const folder = entry.folder;
    glyph.replaceChildren(faceThumb(folder.face!, () => showCover(folder)));
    glyph.classList.add("has-thumb");
  } else if (entry.kind === "virtual" && entry.folder.thumbnail) {
    showCover(entry.folder);
  }
  const name = document.createElement("span");
  name.className = "name-text";
  name.textContent = entry.name;
  name.title = entry.kind === "virtual" ? entry.folder.name : entry.name;
  wrap.append(glyph, name);
  const musicFolderRow = entry.kind === "virtual" && entry.folder.kind === "music-folder";
  const musicAlbumRow = entry.kind === "virtual" && entry.folder.kind === "music-album";
  if (musicFolderRow) {
    // «12 canciones · musica/Queen»: where it is, under its own name.
    const meta = document.createElement("span");
    meta.className = "name-meta";
    const parent = entry.folder.name.split("/").slice(0, -1).join("/");
    meta.textContent = plural(entry.folder.files, "canción", "canciones") + (parent ? ` · ${parent}` : "");
    wrap.appendChild(meta);
  } else if (musicAlbumRow) {
    // «12 canciones · Queen»: whose it is.
    const meta = document.createElement("span");
    meta.className = "name-meta";
    const artist = entry.folder.artist;
    meta.textContent = plural(entry.folder.files, "canción", "canciones") + (artist ? ` · ${artist}` : "");
    wrap.appendChild(meta);
  } else if (entry.kind === "folder" && entry.folder.path) {
    // A search result: where it is.
    const meta = document.createElement("span");
    meta.className = "name-meta";
    meta.textContent = parentPath(entry.folder.path);
    wrap.appendChild(meta);
  } else if (entry.kind === "file" && entry.file.folder_path != null) {
    const meta = document.createElement("span");
    meta.className = "name-meta";
    meta.textContent = entry.file.folder_path;
    wrap.appendChild(meta);
  } else if (entry.kind === "virtual" || (entry.kind === "folder" && entry.folder.files > 0)) {
    const meta = document.createElement("span");
    meta.className = "name-meta";
    meta.textContent = plural(entry.folder.files, "archivo", "archivos");
    wrap.appendChild(meta);
  }
  if (entry.kind === "virtual" && !musicFolderRow && !musicAlbumRow) {
    const pill = document.createElement("span");
    pill.className = "pill";
    if (entry.folder.kind.startsWith("label")) {
      pill.textContent = "O2";
      pill.title = "Agrupado por O2 Cloud: las fotos siguen en sus carpetas";
    } else {
      pill.textContent = "virtual";
      pill.title = "Vista de la app: no mueve nada en O2";
    }
    wrap.appendChild(pill);
  }
  if (entry.kind === "file" && entry.file.chunked) {
    const pill = document.createElement("span");
    pill.className = `pill${entry.file.incomplete ? " warning" : ""}`;
    pill.textContent = entry.file.incomplete ? "incompleto" : "trozos";
    pill.title = entry.file.incomplete
      ? "Faltan el manifiesto o algún fragmento"
      : entry.file.cli_split
        ? "Archivo dividido por el CLI en partes .001; la app lo descarga unido"
        : "Archivo dividido automáticamente para superar el límite de 4 GB";
    wrap.appendChild(pill);
  }
  nameCell.appendChild(wrap);

  const sizeCell = cell("col-size");
  sizeCell.textContent = sizeOf(entry) ? formatSize(sizeOf(entry)) : "—";

  const dateCell = cell("col-date");
  dateCell.textContent = entry.kind === "file" ? formatDate(entry.file.date) : "";

  const addedCell = cell("col-added");
  addedCell.textContent = entry.kind === "file" ? formatDate(entry.file.added) : "";

  const actionsCell = cell("col-actions");
  const actions = document.createElement("div");
  actions.className = "row-actions";
  if (musicFolderRow) {
    const folder = entry.folder.key.slice(MUSIC_FOLDER.length);
    actions.appendChild(
      makeAction("play", `Reproducir ${entry.name}`, () =>
        void playSource({ kind: "music-folder", folder }),
      ),
    );
  }
  if (musicAlbumRow) {
    const album = entry.folder.key.slice(MUSIC_ALBUM.length);
    actions.appendChild(
      makeAction("play", `Reproducir ${entry.name}`, () =>
        void playSource({ kind: "music-album", album }),
      ),
    );
  }
  if (entry.kind === "file") {
    if (inMusic() || isAudio(entry.file)) {
      const file = entry.file;
      actions.appendChild(makeAction("play", "Reproducir", () => void playFile(file)));
    }
    actions.appendChild(makeAction("download", "Descargar", () => void downloadFiles([entry.file])));
  }
  if (isPerson(entry)) {
    actions.appendChild(makeAction("pencil", `Ponerle nombre a ${entry.name}`, () => openPersonName(entry)));
  }
  if (entry.kind !== "virtual") {
    actions.appendChild(
      makeAction("trash", "Mover a la papelera", () => void trashEntries([entry]), true),
    );
  }
  actionsCell.appendChild(actions);

  tr.append(check, nameCell, sizeCell, dateCell, addedCell, actionsCell);
  return tr;
}

/** A line above the list: what it says, how much it matters, and what
 * to do about it. */
function notice(
  tone: "info" | "warning" | "error",
  text: string,
  action?: { label: string; run: () => void },
): HTMLElement {
  const line = document.createElement("div");
  line.className = `notice notice-${tone}`;
  line.setAttribute("role", tone === "error" ? "alert" : "status");
  const glyph = document.createElement("span");
  glyph.className = "notice-icon";
  glyph.appendChild(icon(tone === "info" ? "info" : "alert", 16));
  const words = document.createElement("span");
  words.className = "notice-text";
  // The first line only: a CLI error can go on for a while.
  words.textContent = text.split("\n")[0];
  words.title = text;
  line.append(glyph, words);
  if (action) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "notice-action";
    button.textContent = action.label;
    button.addEventListener("click", action.run);
    line.appendChild(button);
  }
  return line;
}

function renderWarnings() {
  const box = $("#warnings");
  const listing = state.listing;
  const lines: HTMLElement[] = [];
  const reload = () => void refresh({ fresh: true });
  if (listing?.error) lines.push(notice("error", listing.error, { label: "Reintentar", run: reload }));
  if (listing?.stale) {
    lines.push(notice("info", "Es el último listado guardado: puede que falte lo más reciente.", {
      label: "Recargar",
      run: reload,
    }));
  }
  for (const warning of listing?.warnings ?? []) lines.push(notice("warning", warning));
  box.replaceChildren(...lines);
  box.classList.toggle("hidden", !lines.length);
}

function describeListing(entries: Entry[], shown: number): string {
  const listing = state.listing;
  if (!listing) return state.loading ? "Cargando…" : "";
  const folders = entries.filter((e) => e.kind !== "file").length;
  const files = entries.length - folders;
  const view = currentCrumb().virtual ?? "";
  const nouns: Record<string, [string, string]> = {
    "labels:moments": ["momento", "momentos"],
    "labels:places": ["lugar", "lugares"],
    "labels:people": ["persona", "personas"],
  };
  const albums = view === "media:music" && musicView === "albums";
  const [one, many] = albums ? ["álbum", "álbumes"] : (nouns[view] ?? ["carpeta", "carpetas"]);
  const parts = [
    folders ? plural(folders, one, many) : "",
    files || !folders ? plural(files, "archivo", "archivos") : "",
  ].filter(Boolean);
  if (state.filter.trim()) {
    const virtual = listing.virtual_folders ?? [];
    // Música shows its songs, its albums or its folders: of those.
    const musicKind = albums ? "music-album" : "music-folder";
    const total =
      view !== "media:music"
        ? virtual.length + listing.folders.length + listing.files.length
        : musicView === "songs"
          ? listing.files.length
          : virtual.filter((f) => f.kind === musicKind).length;
    parts.push(`de ${total.toLocaleString("es-ES")}`);
  }
  if (shown < entries.length) parts.push(`mostrando ${shown.toLocaleString("es-ES")}`);
  if (view && !nouns[view] && !view.startsWith("label") && !view.startsWith("media:")) {
    parts.push("vista virtual");
  }
  return parts.join(" · ");
}

function renderSortHeaders() {
  // Virtual folders keep their own order (years newest first), and an
  // album its songs' (by track number).
  const sortable =
    !!state.listing &&
    (state.listing.folders.length > 0 || state.listing.files.length > 0) &&
    !(currentCrumb().virtual ?? "").startsWith(MUSIC_ALBUM);
  for (const button of document.querySelectorAll<HTMLButtonElement>(".sort")) {
    const sort = currentSort();
    const active = sortable && button.dataset.sort === sort.key;
    button.classList.toggle("asc", active && sort.dir === 1);
    button.classList.toggle("desc", active && sort.dir === -1);
  }
}

function renderListing() {
  const home = currentCrumb().virtual === "home";
  $("#home").classList.toggle("hidden", !home);
  document.querySelector(".content")?.classList.toggle("at-home", home);
  if (home) {
    renderYearScrubber(null);
    $("#load-more-wrap").classList.add("hidden");
    $("#empty-state").classList.add("hidden");
    $("#loading-state").classList.add("hidden");
    $("#refresh-line").classList.toggle("hidden", !(state.loading && home));
    renderLabelViews();
    return;
  }
  const listing = state.listing;
  const tbody = $("#file-list");
  tbody.replaceChildren();
  rowByKey.clear();
  // The rows go: so do their pending thumbnails.
  rowThumbnailObserver?.disconnect();

  $("#loading-state").classList.toggle("hidden", !(state.loading && !listing));
  $("#refresh-line").classList.toggle("hidden", !(state.loading && listing));
  renderSortHeaders();

  const entries = visibleEntries();
  const shown = entries.slice(0, state.visibleLimit);
  const sections = timelineSections(entries);
  for (const [index, entry] of shown.entries()) {
    const section = sections?.starts.get(index);
    if (section) tbody.appendChild(sectionRow(section));
    const tr = renderRow(entry);
    rowByKey.set(entry.key, tr);
    tbody.appendChild(tr);
  }
  renderYearScrubber(sections);
  // Columns no row has anything in (people, places, albums: no dates, no
  // size, nothing to tick) don't take up the table.
  const table = document.querySelector(".file-table");
  const some = entries.length > 0;
  table?.classList.toggle("no-check", some && entries.every((e) => e.kind === "virtual"));
  table?.classList.toggle("no-size", some && entries.every((e) => !sizeOf(e)));
  table?.classList.toggle("no-dates", some && entries.every((e) => e.kind !== "file"));

  const empty = !!listing && !entries.length && !state.loading;
  $("#empty-state").classList.toggle("hidden", !empty);
  if (empty) {
    const filtering = state.filter.trim();
    const view = currentCrumb().virtual ?? "";
    const [title, hint, glyph] = emptyTexts(view);
    $("#empty-icon").replaceChildren(icon(filtering ? "search" : glyph, 28));
    $("#empty-title").textContent = filtering ? `Nada coincide con «${filtering}».` : title;
    $("#empty-hint").textContent = filtering ? "Prueba con otro nombre." : hint;
    // What can be done about it: clear the filter, or upload something.
    const action = $("#empty-action");
    const uploads = !filtering && !$("#upload-btn").classList.contains("hidden") && !view.startsWith(SEARCH);
    action.textContent = filtering ? "Quitar el filtro" : "Subir archivos…";
    action.classList.toggle("hidden", !filtering && !uploads);
  }
  $("#load-more-wrap").classList.toggle("hidden", shown.length >= entries.length);
  $("#folder-subtitle").textContent = describeListing(entries, shown.length);
  updateSelection();
  renderLabelViews();
}

/** What an empty view says: its title, a hint and its icon. */
function emptyTexts(view: string): [string, string, IconName] {
  if (view.startsWith(SEARCH)) {
    return [`Nada en O2 Cloud se llama como «${view.slice(SEARCH.length)}».`, "Prueba con otra parte del nombre.", "search"];
  }
  switch (view) {
    case "labels:moments":
      return ["O2 no ha creado momentos todavía.", "Los crea a partir de las fechas de tus fotos.", "sparkles"];
    case "labels:places":
      return ["Ningún lugar todavía.", "O2 agrupa las fotos que tienen ubicación GPS.", "pin"];
    case "labels:people":
      return ["Ninguna persona.", "O2 las agrupa si activas el reconocimiento facial en su web.", "person"];
    case "media:music":
      return ["No hay música en O2 Cloud.", "Sube canciones: aparecerán aquí en unos segundos.", "music"];
    case "media:documents":
      return ["No hay documentos en O2 Cloud.", "Sube documentos: aparecerán aquí en unos segundos.", "file"];
    case "recent":
      return ["Todavía no hay archivos.", "Los últimos que subas aparecerán aquí.", "clock"];
    default:
      if (view.startsWith(MUSIC_FOLDER)) {
        return ["No hay canciones en esta carpeta.", "Puede que se hayan movido o borrado.", "music"];
      }
      if (view.startsWith(MUSIC_ALBUM)) {
        return ["No hay canciones en este álbum.", "Puede que se hayan borrado o cambiado sus etiquetas.", "disc"];
      }
      return view.startsWith("label:")
        ? ["No hay fotos aquí.", "O2 puede haberlas quitado de este grupo.", "photo"]
        : ["Esta carpeta está vacía.", "Arrastra archivos aquí o súbelos con el botón.", "folder"];
  }
}

/** A list's own state (loading, empty, failed): an icon, a title and a hint. */
function listState(list: HTMLElement, glyph: IconName | "loading", title: string, hint = "") {
  const box = document.createElement("div");
  box.className = "list-state";
  const badge = document.createElement("div");
  if (glyph === "loading") badge.className = "spinner";
  else {
    badge.className = "empty-icon";
    badge.appendChild(icon(glyph, 24));
  }
  const heading = document.createElement("p");
  heading.className = "empty-title";
  heading.textContent = title;
  box.append(badge, heading);
  if (hint) {
    const more = document.createElement("p");
    more.className = "muted";
    more.textContent = hint;
    box.appendChild(more);
  }
  list.replaceChildren(box);
}

// ---------- Previews: thumbnails in the rows, and a viewer ----------

/** What `o2cloud thumbnails` says of a file: signed links to a thumbnail
 * (about 320 px) and a preview (up to 1440 px), or null. */
interface FileThumbnail {
  id: number;
  type: string | null;
  thumbnail: string | null;
  preview: string | null;
}

/** Thumbnails asked for, by file ID (null: O2 has none). The links are
 * signed: kept for the session, asked again when one stops opening. */
const thumbnails = new Map<number, FileThumbnail | null>();
const thumbnailWaiters = new Map<number, ((thumbnail: FileThumbnail | null) => void)[]>();
let thumbnailQueue: number[] = [];
let thumbnailTimer = 0;
let rowThumbnailObserver: IntersectionObserver | null = null;

/** Whether O2 may have a picture of `file`: photos, videos and PDFs, whole. */
function previewable(file: LogicalFile): boolean {
  return (
    !file.chunked &&
    file.normal_id !== null &&
    (IMAGE_NAME.test(file.name) || VIDEO_NAME.test(file.name) || PDF_NAME.test(file.name))
  );
}

/** The thumbnail and preview of file `id`, asked for together with the
 * other rows that come into view at the same moment. */
function fileThumbnail(id: number): Promise<FileThumbnail | null> {
  if (thumbnails.has(id)) return Promise.resolve(thumbnails.get(id) ?? null);
  return new Promise((resolve) => {
    const waiting = thumbnailWaiters.get(id);
    if (waiting) {
      waiting.push(resolve);
      return;
    }
    thumbnailWaiters.set(id, [resolve]);
    thumbnailQueue.push(id);
    if (!thumbnailTimer) thumbnailTimer = window.setTimeout(() => void askThumbnails(), 80);
  });
}

async function askThumbnails() {
  thumbnailTimer = 0;
  const ids = thumbnailQueue.splice(0, 100);
  if (thumbnailQueue.length) thumbnailTimer = window.setTimeout(() => void askThumbnails(), 0);
  let found: FileThumbnail[] | null = null;
  try {
    found = await invoke<FileThumbnail[]>("file_thumbnails", { ids });
  } catch {
    // Offline or the session ended: the icons stay, and they're asked
    // for again when the rows are drawn again.
  }
  const byId = new Map((found ?? []).map((thumbnail) => [thumbnail.id, thumbnail]));
  for (const id of ids) {
    const thumbnail = byId.get(id) ?? null;
    // Left out by O2 (still processing a fresh upload): not remembered.
    if (byId.has(id)) thumbnails.set(id, thumbnail);
    const waiting = thumbnailWaiters.get(id) ?? [];
    thumbnailWaiters.delete(id);
    for (const resolve of waiting) resolve(thumbnail);
  }
}

/** Put the file's thumbnail in place of its icon once the row is in view. */
function watchRowThumbnail(row: HTMLTableRowElement, icon: HTMLElement, file: LogicalFile) {
  const id = file.normal_id!;
  if (thumbnails.has(id)) {
    showRowThumbnail(icon, thumbnails.get(id) ?? null, id);
    return;
  }
  rowThumbnailObserver ??= new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        const target = entry.target as HTMLElement;
        rowThumbnailObserver?.unobserve(target);
        const rowIcon = target.querySelector<HTMLElement>(".row-icon");
        const rowId = Number(target.dataset.thumbnailId);
        if (rowIcon) void fileThumbnail(rowId).then((t) => showRowThumbnail(rowIcon, t, rowId));
      }
    },
    { root: $("#table-wrap"), rootMargin: "300px 0px" },
  );
  row.dataset.thumbnailId = String(id);
  rowThumbnailObserver.observe(row);
}

function showRowThumbnail(icon: HTMLElement, thumbnail: FileThumbnail | null, id: number) {
  // A row being drawn isn't in the page yet: a thumbnail already known goes
  // in now; one that loads after its row is gone is dropped (`onload`).
  if (!thumbnail?.thumbnail) return;
  const image = new Image();
  image.className = "row-thumb";
  image.alt = "";
  image.decoding = "async";
  image.onload = () => {
    if (!icon.isConnected) return;
    icon.replaceChildren(image);
    icon.classList.add("has-thumb");
  };
  // An expired link: asked for again the next time the row is drawn.
  image.onerror = () => thumbnails.delete(id);
  image.src = thumbnail.thumbnail;
}

const viewer = {
  files: [] as LogicalFile[],
  index: 0,
  opener: null as HTMLElement | null,
  /** Bumped on every change: a late answer for another file is ignored. */
  generation: 0,
  retried: false,
  /** The music was playing when a video started: it goes on after. */
  resumePlayer: false,
};

function viewerOpen(): boolean {
  return !$("#viewer").classList.contains("hidden");
}

/** Open the viewer on `file`, going through the photos, videos and PDFs of
 * the list as it is on screen. */
function openViewer(file: LogicalFile) {
  viewer.files = visibleEntries().flatMap((entry) =>
    entry.kind === "file" && previewable(entry.file) ? [entry.file] : [],
  );
  viewer.index = viewer.files.findIndex((f) => f.normal_id === file.normal_id);
  if (viewer.index < 0) {
    viewer.files = [file];
    viewer.index = 0;
  }
  viewer.opener = document.activeElement as HTMLElement | null;
  hideMenu();
  $("#viewer").classList.remove("hidden");
  ($("#viewer-close") as HTMLElement).focus();
  void showViewerFile();
}

function closeViewer() {
  viewer.generation++;
  stopViewerVideo();
  if (viewer.resumePlayer && playerAudio().getAttribute("src")) {
    void playerAudio().play().catch(() => {});
  }
  viewer.resumePlayer = false;
  $("#viewer").classList.add("hidden");
  ($("#viewer-image") as HTMLImageElement).removeAttribute("src");
  const opener = viewer.opener;
  if (opener && document.contains(opener)) opener.focus();
}

async function showViewerFile() {
  const generation = ++viewer.generation;
  const file = viewer.files[viewer.index];
  const id = file.normal_id!;
  const image = $("#viewer-image") as HTMLImageElement;
  const empty = $("#viewer-empty");
  $("#viewer-title").textContent = file.name;
  $("#viewer-count").textContent =
    viewer.files.length > 1 ? `${viewer.index + 1} de ${viewer.files.length}` : "";
  const video = VIDEO_NAME.test(file.name);
  stopViewerVideo();
  // Its link asked for now: ▶ then plays at once.
  if (video && file.normal_id != null) void videoLink(file.normal_id).catch(() => {});
  $("#viewer-play").classList.toggle("hidden", !video);
  $("#viewer-note").textContent = video
    ? "Pulsa ▶ para verlo aquí: se reproduce desde O2 sin descargarlo."
    : PDF_NAME.test(file.name)
      ? "La primera página del PDF. Descárgalo para leerlo entero."
      : "";
  for (const button of ["#viewer-prev", "#viewer-next"]) {
    $(button).classList.toggle("hidden", viewer.files.length < 2);
  }
  image.classList.add("hidden");
  empty.textContent = "Cargando la vista previa…";
  empty.classList.remove("hidden");
  viewer.retried = false;

  const thumbnail = await fileThumbnail(id);
  if (generation !== viewer.generation) return;
  const url = thumbnail?.preview ?? thumbnail?.thumbnail;
  if (!url) {
    empty.textContent = "O2 no tiene vista previa de este archivo (o aún lo está procesando).";
    return;
  }
  image.onload = () => {
    if (generation !== viewer.generation) return;
    empty.classList.add("hidden");
    image.classList.remove("hidden");
  };
  image.onerror = () => {
    if (generation !== viewer.generation) return;
    // The link may have expired: ask for a new one, once.
    thumbnails.delete(id);
    if (!viewer.retried) {
      viewer.retried = true;
      void fileThumbnail(id).then((fresh) => {
        const again = fresh?.preview ?? fresh?.thumbnail;
        if (generation === viewer.generation && again && again !== url) image.src = again;
        else if (generation === viewer.generation) empty.textContent = "No se ha podido cargar la vista previa.";
      });
    } else {
      empty.textContent = "No se ha podido cargar la vista previa.";
    }
  };
  image.alt = file.name;
  image.src = url;
  // The neighbours' links, so the next one opens at once.
  for (const step of [1, -1]) {
    const next = viewer.files[viewer.index + step];
    if (next?.normal_id != null) void fileThumbnail(next.normal_id);
  }
}

/** The videos' links (signed, for a while), asked for once and again when
 * one stops opening. */
let videoLinks: { urls: Map<number, string>; at: number } | null = null;
const VIDEO_LINKS_FOR = 20 * 60 * 1000;

/** The list being asked for: one at a time, shared by whoever waits. */
let videoLinksLoading: Promise<void> | null = null;
/** A list newer than this isn't asked for again for an ID not in it. */
const VIDEO_LINKS_MISS_AFTER = 30 * 1000;

async function videoLink(id: number, fresh = false): Promise<string | null> {
  const age = videoLinks ? Date.now() - videoLinks.at : Infinity;
  const stale = age > VIDEO_LINKS_FOR || (!videoLinks?.urls.has(id) && age > VIDEO_LINKS_MISS_AFTER);
  if (fresh || stale) {
    videoLinksLoading ??= invoke<Record<string, string>>("video_urls")
      .then((urls) => {
        videoLinks = {
          urls: new Map(Object.entries(urls).map(([key, url]) => [Number(key), url])),
          at: Date.now(),
        };
      })
      .finally(() => (videoLinksLoading = null));
    await videoLinksLoading;
  }
  return videoLinks?.urls.get(id) ?? null;
}

/** Play the video on screen in the viewer, streamed from O2: the player
 * asks for the parts it needs, and nothing is written to disk. */
async function playViewerVideo() {
  const generation = viewer.generation;
  const file = viewer.files[viewer.index];
  if (!file?.normal_id) return;
  const id = file.normal_id;
  const play = $("#viewer-play") as HTMLButtonElement;
  const player = $("#viewer-video") as HTMLVideoElement;
  const empty = $("#viewer-empty");
  play.disabled = true;
  play.classList.add("loading");
  // One sound at a time: the music waits for the viewer to close.
  const music = playerAudio();
  if (!music.paused) {
    viewer.resumePlayer = true;
    music.pause();
  }
  let retried = false;
  const fail = (text: string) => {
    if (generation !== viewer.generation) return;
    // An expired session: the login, as anywhere else.
    if (isSessionError(text)) reportError(text);
    stopViewerVideo();
    play.classList.remove("hidden");
    empty.textContent = text;
    empty.classList.remove("hidden");
  };
  const start = async (fresh: boolean) => {
    const url = await videoLink(id, fresh);
    if (generation !== viewer.generation) return;
    if (!url) {
      fail("O2 no tiene este vídeo listo para verlo (puede que aún lo esté procesando).");
      return;
    }
    player.src = url;
    // Refused without an error event (no autoplay, say): the button again.
    void player.play().catch((error: unknown) => {
      if (error instanceof DOMException && error.name === "AbortError") return;
      if (generation !== viewer.generation || !player.paused) return;
      play.classList.remove("loading");
      play.disabled = false;
    });
  };
  player.onplaying = () => {
    if (generation !== viewer.generation) return;
    play.classList.add("hidden");
    play.classList.remove("loading");
    play.disabled = false;
    ($("#viewer-image") as HTMLElement).classList.add("hidden");
    empty.classList.add("hidden");
    player.classList.remove("hidden");
  };
  player.onerror = () => {
    if (generation !== viewer.generation) return;
    // The link may have expired: ask for new ones, once. A format WebKit
    // can't play (some .avi or .mkv) fails again: then it's to download.
    if (!retried) {
      retried = true;
      void start(true).catch((error) => fail(String(error).split("\n")[0]));
    } else {
      fail("Este vídeo no se puede reproducir aquí. Descárgalo para verlo.");
    }
  };
  try {
    await start(false);
  } catch (error) {
    fail(String(error).split("\n")[0]);
  }
}

/** Stop the viewer's video and its download. */
function stopViewerVideo() {
  const player = $("#viewer-video") as HTMLVideoElement;
  player.onplaying = null;
  player.onerror = null;
  player.pause();
  player.removeAttribute("src");
  player.load();
  player.classList.add("hidden");
  const play = $("#viewer-play") as HTMLButtonElement;
  play.disabled = false;
  play.classList.remove("loading");
}

function viewerStep(step: number) {
  if (viewer.files.length < 2) return;
  viewer.index = (viewer.index + step + viewer.files.length) % viewer.files.length;
  void showViewerFile();
}

/** Keys while the viewer is open. */
function viewerKey(event: KeyboardEvent) {
  const player = $("#viewer-video") as HTMLVideoElement;
  const playing = !player.classList.contains("hidden");
  const playable = !$("#viewer-play").classList.contains("hidden");
  switch (event.key) {
    case " ":
      event.preventDefault();
      // A video: space plays and pauses it, as in any player.
      if (playing) {
        if (player.paused) void player.play();
        else player.pause();
      } else if (playable) void playViewerVideo();
      else closeViewer();
      return;
    case "Escape":
      event.preventDefault();
      closeViewer();
      return;
    case "ArrowRight":
      event.preventDefault();
      viewerStep(1);
      return;
    case "ArrowLeft":
      event.preventDefault();
      viewerStep(-1);
      return;
    case "Tab": {
      // Focus stays in the viewer.
      const buttons = [...document.querySelectorAll<HTMLElement>("#viewer button")].filter(
        (button) => !button.classList.contains("hidden"),
      );
      const at = buttons.indexOf(document.activeElement as HTMLElement);
      const next = event.shiftKey
        ? at <= 0
          ? buttons.length - 1
          : at - 1
        : (at + 1) % buttons.length;
      buttons[next]?.focus();
      event.preventDefault();
      return;
    }
    case "Enter":
      // A focused button presses itself.
      return;
    default:
      if (!event.metaKey && !event.ctrlKey) event.preventDefault();
  }
}

function bindViewer() {
  $("#viewer-close").addEventListener("click", closeViewer);
  $("#viewer-play").addEventListener("click", () => void playViewerVideo());
  $("#viewer-prev").addEventListener("click", () => viewerStep(-1));
  $("#viewer-next").addEventListener("click", () => viewerStep(1));
  $("#viewer-download").addEventListener("click", () => {
    const file = viewer.files[viewer.index];
    closeViewer();
    if (file) void downloadFiles([file]);
  });
  // A click on the dark area around the picture closes it.
  $("#viewer-stage").addEventListener("click", (event) => {
    if (event.target === event.currentTarget) closeViewer();
  });
}

// ---------- Moments, places and their slideshow ----------

/** How places are shown: on the map (by default) or as a list; remembered. */
let placesView: "list" | "map" = loadChoice(PLACES_VIEW_STORAGE, ["list", "map"] as const, "map");

const LAYOUT_STORAGE = "o2cloud.layout";
/** Files as a list (rows) or a grid (tiles with their thumbnails). */
let layout: "list" | "grid" = loadChoice(LAYOUT_STORAGE, ["list", "grid"] as const, "list");

function setLayout(next: "list" | "grid") {
  layout = next;
  try {
    localStorage.setItem(LAYOUT_STORAGE, next);
  } catch {
    // Storage unavailable: it lasts the session.
  }
  renderListing();
}

/** Whether the view lists files in rows (where Lista/Cuadrícula applies). */
function hasLayout(view: string): boolean {
  if (view === "home" || view === "labels:moments") return false;
  if (view === "labels:places" && placesView === "map") return false;
  return !(view === "media:music" && musicView !== "songs");
}
/** How Música is shown: every song, its albums or its folders; remembered. */
type MusicView = "songs" | "albums" | "folders";
const MUSIC_VIEWS = ["songs", "albums", "folders"] as const;
let musicView: MusicView = loadChoice(MUSIC_VIEW_STORAGE, MUSIC_VIEWS, "songs");
let map: L.Map | null = null;
let markers: L.LayerGroup | null = null;
let fittedPlaces = "";
let mapHasView = false;

function labelFolders(): VirtualFolder[] {
  return (state.listing?.virtual_folders ?? []).filter((f) => f.kind.startsWith("label-"));
}

/** The cards of moments, the map of places, and the slideshow button. */
function renderLabelViews() {
  const view = currentCrumb().virtual ?? "";
  const moments = view === "labels:moments";
  const places = view === "labels:places";
  const showMap = places && placesView === "map";
  $("#view-toggle").classList.toggle("hidden", !places);
  for (const button of document.querySelectorAll<HTMLButtonElement>("#view-toggle button")) {
    button.setAttribute("aria-pressed", String(button.dataset.view === placesView));
  }
  // The slideshow shows photos: not offered where O2 grouped only videos
  // (a «Un día como hoy» can be just that).
  const files = state.listing?.files ?? [];
  const onlyVideos = files.length > 0 && files.every((f) => VIDEO_NAME.test(f.name));
  $("#slideshow-btn").classList.toggle("hidden", !view.startsWith("label:") || onlyVideos);
  $("#music-toggle").classList.toggle("hidden", view !== "media:music");
  // Años, Meses, Días: Cámara's sections, when in date order.
  $("#photos-group").classList.toggle("hidden", !isTimeline(view) || currentSort().key !== "date");
  for (const button of document.querySelectorAll<HTMLButtonElement>("#photos-group button")) {
    button.setAttribute("aria-pressed", String(button.dataset.group === photosGroup));
  }
  for (const button of document.querySelectorAll<HTMLButtonElement>("#music-toggle button")) {
    button.setAttribute("aria-pressed", String(button.dataset.view === musicView));
  }
  const playable = inMusic()
    ? !!state.listing?.files.length
    : !!state.listing?.files.some(isAudio);
  // Inicio and Recientes are for finding files, not a playlist.
  $("#play-music-btn").classList.toggle("hidden", !playable || view === "home" || view === "recent");
  // Nothing goes into a moment or place (O2 makes them), and none of these
  // views is a folder to create one in. Música and Documentos take uploads:
  // they go to O2 Cloud's root, and O2 files them there by their kind.
  $("#upload-btn").classList.toggle(
    "hidden",
    view.startsWith("label") || view.startsWith(MUSIC_FOLDER) || view.startsWith(MUSIC_ALBUM),
  );
  $("#new-folder-btn").classList.toggle(
    "hidden",
    view.startsWith("label") || view.startsWith("media:") || view === "home" || view === "recent",
  );
  const layoutHere = hasLayout(view);
  $("#layout-toggle").classList.toggle("hidden", !layoutHere);
  for (const button of document.querySelectorAll<HTMLButtonElement>("#layout-toggle button")) {
    button.setAttribute("aria-pressed", String(button.dataset.layout === layout));
  }
  $("#table-wrap").classList.toggle("grid-layout", layoutHere && layout === "grid");
  const special = moments || showMap;
  const filter = normalize(state.filter.trim());
  const shown = labelFolders().filter((f) => !filter || normalize(f.name).includes(filter));
  // Loading, or nothing to show: the table's place says so (its loading
  // and empty states), without the table.
  const statesOnly = special && (!state.listing || shown.length === 0);
  $("#table-wrap").classList.toggle("hidden", (special && !statesOnly) || view === "home");
  document.querySelector(".file-table")?.classList.toggle("hidden", special);
  $("#cards").classList.toggle("hidden", !moments || statesOnly);
  $("#map-wrap").classList.toggle("hidden", !showMap || statesOnly);
  if (special) $("#load-more-wrap").classList.add("hidden");
  if (moments && !statesOnly) renderCards();
  if (showMap && !statesOnly) renderMap();
}

function renderCards() {
  const list = $("#cards");
  const filter = normalize(state.filter.trim());
  const folders = labelFolders().filter((f) => !filter || normalize(f.name).includes(filter));
  list.replaceChildren(
    ...folders.map((folder) => {
      const item = document.createElement("li");
      const button = document.createElement("button");
      button.className = "card";
      button.type = "button";
      const title = folder.name;
      const day = folder.date?.slice(0, 10);
      if (folder.thumbnail) {
        const img = document.createElement("img");
        img.src = folder.thumbnail;
        img.alt = "";
        img.loading = "lazy";
        img.referrerPolicy = "no-referrer";
        button.appendChild(img);
      }
      const text = document.createElement("span");
      text.className = "card-text";
      const strong = document.createElement("strong");
      strong.textContent = title;
      const meta = document.createElement("span");
      const date = day ? new Date(`${day}T12:00:00`).toLocaleDateString("es-ES", { dateStyle: "medium" }) : "";
      meta.textContent = [date, `${folder.files} ${folder.files === 1 ? "foto" : "fotos"}`]
        .filter(Boolean)
        .join(" · ");
      text.append(strong, meta);
      button.appendChild(text);
      button.addEventListener("click", () => openVirtualFolder(folder));
      item.appendChild(button);
      return item;
    }),
  );
}

/** The places on the map now, to group them again at each zoom. */
let mapPlaces: VirtualFolder[] = [];

function renderMap() {
  if (!map) {
    map = L.map("map", { worldCopyJump: true, keyboard: true });
    L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", {
      maxZoom: 19,
      // Darkened in the dark theme (CSS), so it doesn't dazzle.
      className: "map-tiles",
      // Plain text: a link would load the site in the app's own window.
      attribution: "© colaboradores de OpenStreetMap",
    }).addTo(map);
    map.attributionControl.setPrefix(false);
    markers = L.layerGroup().addTo(map);
    map.on("zoomend", drawPlaces);
    addFitAllControl(map);
  }
  // The container was hidden: Leaflet measures it again.
  map.invalidateSize();
  const filter = normalize(state.filter.trim());
  mapPlaces = labelFolders().filter(
    (f) => f.location && (!filter || normalize(f.name).includes(filter)),
  );
  // The map needs a view before its markers get their elements. It is
  // fitted to the places only when they change, so a pan or zoom stays
  // (and going into a place and back finds the map as it was).
  const placesKey = mapPlaces.map((f) => f.key).join(",");
  if (placesKey !== fittedPlaces || !mapHasView) {
    fitAllPlaces();
    fittedPlaces = placesKey;
    mapHasView = true;
  }
  drawPlaces();
}

/** The view with every place on the map, or Spain without any. */
function fitAllPlaces() {
  if (!map) return;
  const points = mapPlaces.map((f) => L.latLng(f.location!.lat, f.location!.lon));
  if (points.length) map.fitBounds(L.latLngBounds(points), { padding: [50, 50], maxZoom: 12 });
  else map.setView([40.4, -3.7], 5);
}

/** «Ver todos», over the map: back to every place after moving around. */
function addFitAllControl(on: L.Map) {
  const FitAll = L.Control.extend({
    onAdd() {
      const button = L.DomUtil.create("button", "map-fit-all");
      button.type = "button";
      button.title = "Ver todos los lugares";
      button.append(icon("pin", 15), "Ver todos");
      L.DomEvent.disableClickPropagation(button);
      L.DomEvent.on(button, "click", () => fitAllPlaces());
      return button;
    },
  });
  new FitAll({ position: "topright" }).addTo(on);
}

/** Places this close on screen (px) are one marker: the sum of them. */
const PLACE_CLUSTER_PX = 54;

/** The places grouped as they look at this zoom: the largest first, and
 * those near it with it. */
function placeClusters(on: L.Map): VirtualFolder[][] {
  const zoom = on.getZoom();
  const clusters: { at: L.Point; places: VirtualFolder[] }[] = [];
  for (const place of [...mapPlaces].sort((a, b) => b.files - a.files)) {
    const at = on.project(L.latLng(place.location!.lat, place.location!.lon), zoom);
    const near = clusters.find((cluster) => cluster.at.distanceTo(at) < PLACE_CLUSTER_PX);
    if (near) near.places.push(place);
    else clusters.push({ at, places: [place] });
  }
  return clusters.map((cluster) => cluster.places);
}

/** The markers: each place, or group of places, with its cover photo. */
function drawPlaces() {
  if (!map || !markers) return;
  markers.clearLayers();
  for (const places of placeClusters(map)) {
    const lead = places[0];
    const files = places.reduce((sum, place) => sum + place.files, 0);
    const group = places.length > 1;
    const label = group
      ? `${plural(places.length, "lugar", "lugares")} cerca de ${lead.name}: ${plural(files, "foto", "fotos")}`
      : `${lead.name}: ${plural(files, "foto", "fotos")}`;
    const count = files > 999 ? "999+" : String(files);
    const html = document.createElement("span");
    html.className = "place-pin";
    const cover = document.createElement("span");
    cover.className = "place-cover";
    if (lead.thumbnail) cover.style.backgroundImage = cssUrl(lead.thumbnail);
    else cover.appendChild(icon("pin", 18));
    const badge = document.createElement("span");
    badge.className = "place-count";
    badge.textContent = count;
    html.append(cover, badge);
    const markerIcon = L.divIcon({
      className: `place-marker${group ? " group" : ""}`,
      html,
      iconSize: [46, 46],
      iconAnchor: [23, 23],
    });
    const at = L.latLng(lead.location!.lat, lead.location!.lon);
    const marker = L.marker(at, { icon: markerIcon, title: label, alt: label, keyboard: true });
    const open = () => (group ? openPlaceGroup(places) : openPlaceCard(marker, lead));
    marker.on("click", open);
    marker.on("keypress", (event: L.LeafletKeyboardEvent) => {
      if (event.originalEvent.key === "Enter" || event.originalEvent.key === " ") open();
    });
    // Names come from O2: as text, never as HTML.
    const tip = document.createElement("span");
    tip.textContent = label;
    marker.bindTooltip(tip, { direction: "top", offset: [0, -24] });
    markers.addLayer(marker);
    const element = marker.getElement();
    element?.setAttribute("role", "button");
    element?.setAttribute("aria-label", group ? `Acercar a ${label}` : `Abrir ${label}`);
  }
}

/** A group: closer, so its places come apart; if they can't (the same
 * spot), a card with each of them. */
function openPlaceGroup(places: VirtualFolder[]) {
  if (!map) return;
  const bounds = L.latLngBounds(places.map((p) => L.latLng(p.location!.lat, p.location!.lon)));
  const zoom = Math.min(map.getBoundsZoom(bounds, false, L.point(80, 80)), map.getMaxZoom());
  if (zoom > map.getZoom()) {
    map.flyToBounds(bounds, { padding: [80, 80], maxZoom: zoom, duration: 0.5 });
    return;
  }
  const list = document.createElement("div");
  list.className = "place-card-list";
  for (const place of places) {
    const item = document.createElement("button");
    item.type = "button";
    item.className = "place-card-item";
    const name = document.createElement("span");
    name.textContent = place.name;
    const count = document.createElement("span");
    count.className = "muted";
    count.textContent = plural(place.files, "foto", "fotos");
    item.append(name, count);
    item.addEventListener("click", () => openVirtualFolder(place));
    list.appendChild(item);
  }
  L.popup({ className: "place-card-popup", closeButton: true, offset: [0, -18] })
    .setLatLng(bounds.getCenter())
    .setContent(list)
    .openOn(map);
}

/** A place's card: its cover, name, photos, and what to do with them. */
function openPlaceCard(marker: L.Marker, place: VirtualFolder) {
  if (!map) return;
  const card = document.createElement("div");
  card.className = "place-card";
  if (place.thumbnail) {
    const cover = new Image();
    cover.className = "place-card-cover";
    cover.alt = "";
    cover.referrerPolicy = "no-referrer";
    cover.onerror = () => cover.remove();
    cover.src = place.thumbnail;
    card.appendChild(cover);
  }
  const name = document.createElement("strong");
  name.className = "place-card-name";
  name.textContent = place.name;
  const count = document.createElement("span");
  count.className = "place-card-count";
  count.textContent = plural(place.files, "foto", "fotos");
  const actions = document.createElement("div");
  actions.className = "place-card-actions";
  const see = document.createElement("button");
  see.type = "button";
  see.className = "primary-btn";
  see.textContent = "Ver fotos";
  see.addEventListener("click", () => {
    map?.closePopup();
    openVirtualFolder(place);
  });
  const show = document.createElement("button");
  show.type = "button";
  show.className = "secondary-btn";
  show.append(icon("play", 13), "Ver como pase");
  show.addEventListener("click", () => {
    map?.closePopup();
    void openSlideshow({ id: labelIdOf(place), name: place.name });
  });
  actions.append(see, show);
  card.append(name, count, actions);
  marker.unbindPopup();
  marker
    .bindPopup(card, { className: "place-card-popup", offset: [0, -18], maxWidth: 320, minWidth: 290 })
    .openPopup();
  see.focus();
}

function setPlacesView(view: "list" | "map") {
  placesView = view;
  saveChoice(PLACES_VIEW_STORAGE, view);
  renderLabelViews();
}

// ---------- Cámara: a timeline ----------

const PHOTOS_GROUP_STORAGE = "o2cloud.photosGroup";
type PhotosGroup = "years" | "months" | "days";
let photosGroup: PhotosGroup = loadChoice(
  PHOTOS_GROUP_STORAGE,
  ["years", "months", "days"] as const,
  "months",
);

/** Cámara's views: all of it, or a year (`camera/2024`). */
function isTimeline(view: string): boolean {
  return view.startsWith("camera/");
}

interface TimelineSection {
  title: string;
  count: number;
  year: string;
}

/** Where each period starts in `entries` (by its index), when Cámara is
 * in date order; null elsewhere. */
function timelineSections(entries: Entry[]): { starts: Map<number, TimelineSection>; years: Map<string, number> } | null {
  if (!isTimeline(currentCrumb().virtual ?? "") || currentSort().key !== "date") return null;
  const starts = new Map<number, TimelineSection>();
  const years = new Map<string, number>();
  let current: TimelineSection | null = null;
  let currentKey: string | null = null;
  for (const [index, entry] of entries.entries()) {
    const time = dateOf(entry);
    const [key, title, year] = periodOf(time);
    if (key !== currentKey) {
      current = { title, count: 0, year };
      currentKey = key;
      starts.set(index, current);
      if (!years.has(year)) years.set(year, index);
    }
    current!.count++;
  }
  return { starts, years };
}

/** A date's period as Cámara groups it: its key, its title and its year. */
function periodOf(time: number | null): [string, string, string] {
  if (time == null) return ["none", "Sin fecha", "Sin fecha"];
  const date = new Date(time);
  const year = String(date.getFullYear());
  if (photosGroup === "years") return [year, year, year];
  if (photosGroup === "months") {
    const month = date.toLocaleDateString("es-ES", { month: "long" });
    return [`${year}-${date.getMonth()}`, `${month[0].toUpperCase()}${month.slice(1)} ${year}`, year];
  }
  const day = date.toLocaleDateString("es-ES", { weekday: "long", day: "numeric", month: "long", year: "numeric" });
  return [`${year}-${date.getMonth()}-${date.getDate()}`, `${day[0].toUpperCase()}${day.slice(1)}`, year];
}

function sectionRow(section: TimelineSection): HTMLTableRowElement {
  const tr = document.createElement("tr");
  tr.className = "section-row";
  tr.dataset.year = section.year;
  const td = document.createElement("td");
  td.colSpan = 6;
  const title = document.createElement("h3");
  title.textContent = section.title;
  const count = document.createElement("span");
  count.textContent = plural(section.count, "elemento", "elementos");
  td.append(title, count);
  tr.appendChild(td);
  return tr;
}

/** The years down the side of Cámara: one goes to its photos. */
function renderYearScrubber(sections: ReturnType<typeof timelineSections>) {
  const nav = $("#year-scrubber");
  const years = sections ? [...sections.years] : [];
  nav.classList.toggle("hidden", years.length < 2);
  document.querySelector(".content")?.classList.toggle("with-scrubber", years.length >= 2);
  requestAnimationFrame(markScrubberYear);
  nav.replaceChildren(
    ...years.map(([year, index]) => {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = year;
      button.addEventListener("click", () => goToYear(year, index));
      return button;
    }),
  );
}

/** Light up the year of the photos at the top of the list. */
function markScrubberYear() {
  const nav = $("#year-scrubber");
  if (nav.classList.contains("hidden")) return;
  const top = $("#table-wrap").getBoundingClientRect().top + 60;
  let year: string | undefined;
  for (const row of document.querySelectorAll<HTMLElement>("#file-list .section-row")) {
    if (row.getBoundingClientRect().top > top) break;
    year = row.dataset.year;
  }
  year ??= document.querySelector<HTMLElement>("#file-list .section-row")?.dataset.year;
  for (const button of nav.querySelectorAll("button")) {
    button.classList.toggle("active", button.textContent === year);
  }
}

function goToYear(year: string, index: number) {
  if (index >= state.visibleLimit) {
    // Not drawn yet: draw up to it, and a page more.
    state.visibleLimit = index + PAGE;
    renderListing();
  }
  const row = document.querySelector<HTMLElement>(`#file-list .section-row[data-year="${CSS.escape(year)}"]`);
  row?.scrollIntoView({ block: "start" });
}

function setPhotosGroup(group: PhotosGroup) {
  photosGroup = group;
  saveChoice(PHOTOS_GROUP_STORAGE, group);
  renderListing();
}

function setMusicView(view: MusicView) {
  musicView = view;
  saveChoice(MUSIC_VIEW_STORAGE, view);
  state.selected.clear();
  renderListing();
}

// The slideshow: the photos, one every few seconds, with music on a loop.
const SLIDE_SECONDS = 5;
const slideshow = {
  slides: [] as Slide[],
  index: 0,
  playing: true,
  timer: 0,
  front: "a" as "a" | "b",
  /** Where focus goes back to when it closes. */
  opener: null as HTMLElement | null,
  /** Bumped on every change of slide and on close: late image events of
   * an older one are ignored. */
  generation: 0,
  /** The label it shows, to ask for fresh links once if they expired. */
  label: "",
  refetched: false,
  /** The music player was playing when it opened: it goes on after. */
  resumePlayer: false,
  opening: false,
  audio: null as AudioContext | null,
  gain: null as GainNode | null,
  muted: false,
};
const musicBuffers = new Map<string, AudioBuffer>();

function reducedMotion(): boolean {
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** The slideshow of the view's place, moment or person; or of `target`
 * (a place on the map). */
async function openSlideshow(target?: { id: string; name: string }) {
  if (slideshow.opening) return;
  const crumb = target ? { ...currentCrumb(), name: target.name } : currentCrumb();
  const here = currentCrumb();
  const id = target?.id ?? crumb.virtual?.replace(/^label:/, "");
  if (!id) return;
  const button = $("#slideshow-btn") as HTMLButtonElement;
  slideshow.opening = true;
  button.disabled = true;
  let slides: Slide[];
  try {
    slides = await invoke<Slide[]>("label_slides", { id });
  } catch (error) {
    toast(String(error), "error");
    return;
  } finally {
    slideshow.opening = false;
    button.disabled = false;
  }
  // Somewhere else meanwhile: not opened over it.
  if (currentCrumb() !== here) return;
  if (!slides.length) {
    toast("No hay fotos que mostrar aquí.", "info");
    return;
  }
  slideshow.slides = slides;
  slideshow.label = id;
  slideshow.refetched = false;
  slideshow.index = 0;
  for (const selector of ["#slide-a", "#slide-b"]) {
    const img = $(selector) as HTMLImageElement;
    img.onload = img.onerror = null;
    img.removeAttribute("src");
    img.classList.remove("shown");
  }
  slideshow.opener = document.activeElement as HTMLElement | null;
  $("#slideshow-title").textContent = crumb.name.split(" · ")[0] || "Pase de fotos";
  // One music at a time; the player goes on after.
  const audio = playerAudio();
  slideshow.resumePlayer = !audio.paused;
  audio.pause();
  $("#slideshow").classList.remove("hidden");
  ($("#slide-play") as HTMLElement).focus();
  // With reduced motion it waits for a press of play rather than moving
  // by itself.
  setSlideshowPlaying(!reducedMotion());
  showSlide(0);
  void startMusic();
}

function showSlide(index: number, announce = false) {
  const { slides } = slideshow;
  slideshow.index = (index + slides.length) % slides.length;
  const slide = slides[slideshow.index];
  const generation = ++slideshow.generation;
  window.clearTimeout(slideshow.timer);
  const next = slideshow.front === "a" ? "b" : "a";
  const incoming = $(`#slide-${next}`) as HTMLImageElement;
  const outgoing = $(`#slide-${slideshow.front}`) as HTMLImageElement;
  outgoing.onload = outgoing.onerror = null;
  incoming.classList.toggle("instant", reducedMotion());
  outgoing.classList.toggle("instant", reducedMotion());
  incoming.onload = () => {
    if (generation !== slideshow.generation) return;
    incoming.classList.add("shown");
    outgoing.classList.remove("shown");
    incoming.removeAttribute("aria-hidden");
    outgoing.setAttribute("aria-hidden", "true");
    // Each photo stays its full time once it's on screen.
    if (slideshow.playing) scheduleSlide(SLIDE_SECONDS);
  };
  incoming.onerror = () => {
    if (generation !== slideshow.generation) return;
    void slideFailed();
  };
  incoming.referrerPolicy = "no-referrer";
  incoming.alt = slide.name;
  incoming.src = slide.preview;
  slideshow.front = next;
  const when = slide.date
    ? new Date(slide.date).toLocaleString("es-ES", { dateStyle: "medium", timeStyle: "short" })
    : "";
  const caption = $("#slide-caption");
  // Read out when moved by hand, not every few seconds while it plays.
  caption.setAttribute("aria-live", announce ? "polite" : "off");
  caption.textContent = `Foto ${slideshow.index + 1} de ${slides.length}${when ? ` · ${when}` : ""}`;
  // The next one is loaded meanwhile.
  const following = slides[(slideshow.index + 1) % slides.length];
  if (following) new Image().src = following.preview;
}

/** A photo didn't load: its link may have expired. Fresh links are asked
 * for once; after that the slideshow stops and says so. */
async function slideFailed() {
  if (!slideshowOpen()) return;
  if (!slideshow.refetched) {
    slideshow.refetched = true;
    try {
      const fresh = await invoke<Slide[]>("label_slides", { id: slideshow.label });
      if (!slideshowOpen()) return;
      if (fresh.length) {
        slideshow.slides = fresh;
        showSlide(Math.min(slideshow.index, fresh.length - 1));
        return;
      }
    } catch {
      // Said below.
    }
  }
  setSlideshowPlaying(false);
  toast("No se pudieron cargar las fotos. Cierra el pase y vuelve a abrirlo.", "error");
}

function scheduleSlide(seconds: number) {
  window.clearTimeout(slideshow.timer);
  slideshow.timer = window.setTimeout(() => showSlide(slideshow.index + 1), seconds * 1000);
}

function setSlideshowPlaying(playing: boolean) {
  slideshow.playing = playing;
  const button = $("#slide-play");
  button.textContent = playing ? "❚❚" : "▶";
  button.setAttribute("aria-label", playing ? "Pausar" : "Seguir");
  if (playing) scheduleSlide(SLIDE_SECONDS);
  else window.clearTimeout(slideshow.timer);
  if (slideshow.audio) void (playing ? slideshow.audio.resume() : slideshow.audio.suspend());
}

/** The chosen track on a gapless loop, faded in. */
async function startMusic() {
  const track = state.settings.slideshow_music;
  if (!track || track === "none") return;
  try {
    const audio = new AudioContext();
    slideshow.audio = audio;
    let buffer = musicBuffers.get(track);
    if (!buffer) {
      const data = await (await fetch(`/music/${track}.mp3`)).arrayBuffer();
      buffer = await audio.decodeAudioData(data);
      musicBuffers.set(track, buffer);
    }
    if (slideshow.audio !== audio) return; // closed meanwhile
    const source = audio.createBufferSource();
    source.buffer = buffer;
    source.loop = true;
    const gain = audio.createGain();
    gain.gain.setValueAtTime(0, audio.currentTime);
    gain.gain.linearRampToValueAtTime(slideshow.muted ? 0 : 0.6, audio.currentTime + 2);
    source.connect(gain).connect(audio.destination);
    source.start();
    slideshow.gain = gain;
    if (!slideshow.playing) await audio.suspend();
  } catch {
    // Without music the slideshow goes on.
  }
}

function setMuted(muted: boolean) {
  slideshow.muted = muted;
  const button = $("#slide-mute");
  button.setAttribute("aria-pressed", String(muted));
  button.setAttribute("aria-label", muted ? "Activar música" : "Silenciar música");
  button.classList.toggle("off", muted);
  const { audio, gain } = slideshow;
  if (audio && gain) {
    // The fade-in may still be ramping: it would undo this.
    gain.gain.cancelScheduledValues(audio.currentTime);
    gain.gain.setTargetAtTime(muted ? 0 : 0.6, audio.currentTime, 0.1);
  }
}

function closeSlideshow() {
  window.clearTimeout(slideshow.timer);
  slideshow.playing = false;
  slideshow.generation++;
  for (const selector of ["#slide-a", "#slide-b"]) {
    const img = $(selector) as HTMLImageElement;
    img.onload = img.onerror = null;
    img.removeAttribute("src");
  }
  const audio = slideshow.audio;
  slideshow.audio = null;
  slideshow.gain = null;
  if (audio) void audio.close();
  $("#slideshow").classList.add("hidden");
  if (slideshow.resumePlayer && playerAudio().getAttribute("src")) {
    void playerAudio().play().catch(() => {});
  }
  slideshow.resumePlayer = false;
  // WebKit doesn't focus a clicked button: back to the one that opens it.
  const opener = slideshow.opener;
  (opener && opener !== document.body && document.contains(opener) ? opener : $("#slideshow-btn")).focus();
}

function slideshowOpen(): boolean {
  return !$("#slideshow").classList.contains("hidden");
}

/** Keys while the slideshow is open; true if it took the key. */
function slideshowKey(event: KeyboardEvent): boolean {
  if (!slideshowOpen()) return false;
  if (event.key === "Tab") {
    const buttons = [...document.querySelectorAll<HTMLElement>(".slideshow-controls button")];
    const at = buttons.indexOf(document.activeElement as HTMLElement);
    const next = event.shiftKey ? (at <= 0 ? buttons.length - 1 : at - 1) : (at + 1) % buttons.length;
    buttons[next].focus();
    event.preventDefault();
    return true;
  }
  switch (event.key) {
    case "Escape":
      closeSlideshow();
      break;
    case "ArrowRight":
      showSlide(slideshow.index + 1, true);
      break;
    case "ArrowLeft":
      showSlide(slideshow.index - 1, true);
      break;
    case " ":
      // A focused button handles its own Space.
      if (event.target instanceof HTMLButtonElement) return false;
      setSlideshowPlaying(!slideshow.playing);
      break;
    case "m":
    case "M":
      setMuted(!slideshow.muted);
      break;
    default:
      return false;
  }
  event.preventDefault();
  return true;
}

// ---------- Music player ----------

/** The songs, in the order they're played; fetched when first needed. */
/** Every song, as the CLI lists them (by name). */
let allTracks: Track[] = [];
/** What the player goes through: every song, or one folder's. */
let tracks: Track[] = [];

/** Where the player's songs come from: every song, one of Música's
 * folders or albums, or the songs of a folder view (by ID, in its order). */
type TrackSource =
  | { kind: "all" }
  | { kind: "music-folder"; folder: string }
  | { kind: "music-album"; album: string }
  | { kind: "ids"; ids: number[] };
let trackSource: TrackSource = { kind: "all" };

/** The folder a song is in, from its path (`/a/b/x.mp3` → `/a/b`). */
function folderOfPath(path: string | null): string {
  const at = (path ?? "").lastIndexOf("/");
  return at <= 0 ? "/" : path!.slice(0, at);
}

function tracksFor(source: TrackSource): Track[] {
  if (source.kind === "all") return allTracks;
  if (source.kind === "music-folder") {
    return allTracks.filter((t) => folderOfPath(t.path) === source.folder);
  }
  if (source.kind === "music-album") {
    // As the album lists them: by track number, then by name (in lower
    // case, as the list), those with no number last.
    const lower = (t: Track) => t.name.toLowerCase();
    return allTracks
      .filter((t) => t.album_key === source.album)
      .sort(
        (a, b) =>
          (a.track ?? Infinity) - (b.track ?? Infinity) ||
          (lower(a) < lower(b) ? -1 : lower(a) > lower(b) ? 1 : 0),
      );
  }
  const byId = new Map(allTracks.map((t) => [t.id, t]));
  return source.ids.flatMap((id) => byId.get(id) ?? []);
}

/** The songs on screen now: all of Música, one of its folders or albums,
 * or those of the folder open. */
function currentTrackSource(): TrackSource {
  const folder = musicFolder();
  if (folder !== null) return { kind: "music-folder", folder };
  const view = currentCrumb().virtual ?? "";
  if (view.startsWith(MUSIC_ALBUM)) return { kind: "music-album", album: view.slice(MUSIC_ALBUM.length) };
  if (inMusic()) return { kind: "all" };
  const ids = visibleEntries().flatMap((entry) =>
    entry.kind === "file" && isAudio(entry.file) && entry.file.normal_id !== null
      ? [entry.file.normal_id]
      : [],
  );
  return { kind: "ids", ids };
}

/** Play a whole source from its first song (a folder of Música's ▶). */
async function playSource(source: TrackSource) {
  trackSource = source;
  tracks = tracksFor(source);
  if (!tracks.length && !(await loadTracks())) return;
  playTrack(0);
}
let trackIndex = -1;
/** The song whose link was asked for again (once per song, until it
 * plays), in case it had expired. */
let retriedTrackId: number | null = null;

function inMusic(): boolean {
  // All the songs, or one of Música's folders or albums.
  return currentCrumb().virtual?.startsWith("media:music") ?? false;
}

/** The folder of Música open now (`/a/b`), or null for all the songs. */
function musicFolder(): string | null {
  const view = currentCrumb().virtual ?? "";
  return view.startsWith(MUSIC_FOLDER) ? view.slice(MUSIC_FOLDER.length) : null;
}

function playerAudio(): HTMLAudioElement {
  return $("#player-audio") as HTMLAudioElement;
}

function formatTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "0:00";
  const s = Math.floor(seconds);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rest = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${rest}` : `${m}:${rest}`;
}

async function loadTracks(): Promise<boolean> {
  try {
    allTracks = await invoke<Track[]>("music_tracks");
  } catch (error) {
    toast(String(error), "error");
    return false;
  }
  tracks = tracksFor(trackSource);
  if (!tracks.length) {
    toast(
      trackSource.kind === "ids"
        ? "O2 no trata estas canciones como música (por ejemplo .flac u .ogg), así que no se pueden escuchar aquí. Descárgalas para oírlas."
        : "No hay música que reproducir.",
      "info",
      8000,
    );
  }
  return tracks.length > 0;
}

/** Play `file` (a row of Música), or the selection, or from the first. */
async function playFile(file?: LogicalFile) {
  // It plays through what's on screen: one folder's songs, or all of them.
  trackSource = currentTrackSource();
  tracks = tracksFor(trackSource);
  const id = file?.normal_id ?? null;
  // A song uploaded since the list was fetched: fetch it again.
  const known = id === null ? tracks.length > 0 : tracks.some((t) => t.id === id);
  if (!known && !(await loadTracks())) return;
  if (id === null && file) {
    toast("Este archivo no se puede reproducir aquí.", "info");
    return;
  }
  const index = id === null ? 0 : tracks.findIndex((t) => t.id === id);
  if (index < 0) {
    toast(
      inMusic()
        ? "Esta canción aún no se puede reproducir. Prueba en unos segundos."
        : "O2 no trata este archivo como música (por ejemplo .flac u .ogg), o lo acabas de subir. Descárgalo para oírlo, o prueba en unos segundos.",
      "info",
      8000,
    );
    return;
  }
  playTrack(index);
}

function playTrack(index: number) {
  if (!tracks.length) return;
  trackIndex = (index + tracks.length) % tracks.length;
  const track = tracks[trackIndex];
  const audio = playerAudio();
  audio.src = track.url;
  ($("#player-seek") as HTMLInputElement).value = "0";
  $("#player-time").textContent = "0:00";
  // The button shows what really happens (playback can be refused).
  void audio.play().catch(() => {}).finally(updatePlayButton);
  $("#player").classList.remove("hidden");
  // «Bohemian Rhapsody · Queen», and its album and file on hover.
  const line = $("#player-title");
  line.textContent = trackTitle(track);
  if (track.artist) {
    const artist = document.createElement("span");
    artist.className = "player-artist";
    artist.textContent = ` · ${track.artist}`;
    line.appendChild(artist);
  }
  line.title = [track.album, track.path ?? track.name].filter(Boolean).join(" · ");
  $("#player-duration").textContent = formatTime(track.duration ?? 0);
  if ("mediaSession" in navigator) {
    navigator.mediaSession.metadata = new MediaMetadata({
      title: trackTitle(track),
      artist: track.artist ?? "",
      album: track.album ?? "O2 Cloud",
    });
  }
}

/** A song's title: its tag, or its file's name without the extension. */
function trackTitle(track: Track): string {
  return track.title ?? track.name.replace(/\.[^.]+$/, "");
}

/** Stop and hide the player (closed, or logged out). */
function stopPlayer() {
  const audio = playerAudio();
  audio.pause();
  audio.removeAttribute("src");
  audio.load();
  trackIndex = -1;
  $("#player").classList.add("hidden");
  if ("mediaSession" in navigator) navigator.mediaSession.metadata = null;
}

function updatePlayButton() {
  const playing = !playerAudio().paused;
  const button = $("#player-toggle");
  button.textContent = playing ? "❚❚" : "▶";
  button.setAttribute("aria-label", playing ? "Pausar" : "Reproducir");
}

function bindPlayer() {
  const audio = playerAudio();
  const seek = $("#player-seek") as HTMLInputElement;
  let seeking = false;
  $("#play-music-btn").addEventListener("click", () => {
    const selected = selectedEntries().find((e): e is FileEntry => e.kind === "file");
    void playFile(selected?.file);
  });
  $("#player-toggle").addEventListener("click", () => {
    if (audio.paused) void audio.play().catch(() => {});
    else audio.pause();
  });
  $("#player-prev").addEventListener("click", () => {
    // Back to the start first, as players do.
    if (audio.currentTime > 3) audio.currentTime = 0;
    else playTrack(trackIndex - 1);
  });
  $("#player-next").addEventListener("click", () => playTrack(trackIndex + 1));
  $("#player-close").addEventListener("click", stopPlayer);
  audio.addEventListener("play", updatePlayButton);
  audio.addEventListener("playing", () => {
    retriedTrackId = null;
  });
  audio.addEventListener("pause", updatePlayButton);
  audio.addEventListener("ended", () => playTrack(trackIndex + 1));
  audio.addEventListener("loadedmetadata", () => {
    // A stream of unknown length can't be moved through.
    const known = Number.isFinite(audio.duration);
    seek.max = String(known ? Math.floor(audio.duration) : 0);
    seek.disabled = !known;
    if (known) $("#player-duration").textContent = formatTime(audio.duration);
  });
  audio.addEventListener("timeupdate", () => {
    if (!seeking) seek.value = String(Math.floor(audio.currentTime));
    $("#player-time").textContent = formatTime(audio.currentTime);
    seek.setAttribute("aria-valuetext", `${formatTime(audio.currentTime)} de ${formatTime(audio.duration)}`);
  });
  audio.addEventListener("error", async () => {
    if (trackIndex < 0 || !audio.getAttribute("src")) return;
    const failed = tracks[trackIndex];
    // Its link may have expired: ask for them again, once per song.
    if (failed && retriedTrackId !== failed.id) {
      retriedTrackId = failed.id;
      if (await loadTracks()) {
        // Another song was chosen meanwhile: leave it.
        if (audio.getAttribute("src") !== failed.url) return;
        const again = tracks.findIndex((t) => t.id === failed.id);
        if (again >= 0) return playTrack(again);
      }
    }
    toast(`No se pudo reproducir «${failed ? trackTitle(failed) : "esta canción"}».`, "error");
    // On with the next one, unless it is the only one.
    if (tracks.length > 1) playTrack(trackIndex + 1);
  });
  seek.addEventListener("input", () => {
    seeking = true;
    $("#player-time").textContent = formatTime(Number(seek.value));
  });
  seek.addEventListener("change", () => {
    audio.currentTime = Number(seek.value);
    seeking = false;
  });
  if ("mediaSession" in navigator) {
    // Media keys act only while there is a song, and not over the slideshow.
    navigator.mediaSession.setActionHandler("play", () => {
      if (audio.getAttribute("src") && !slideshowOpen()) void audio.play().catch(() => {});
    });
    navigator.mediaSession.setActionHandler("pause", () => audio.pause());
    navigator.mediaSession.setActionHandler("previoustrack", () => playTrack(trackIndex - 1));
    navigator.mediaSession.setActionHandler("nexttrack", () => playTrack(trackIndex + 1));
  }
}

function bindLabelViews() {
  bindPlayer();
  bindViewer();
  $("#slideshow-btn").addEventListener("click", () => void openSlideshow());
  for (const button of document.querySelectorAll<HTMLButtonElement>("#view-toggle button")) {
    button.addEventListener("click", () => setPlacesView(button.dataset.view === "map" ? "map" : "list"));
  }
  for (const button of document.querySelectorAll<HTMLButtonElement>("#layout-toggle button")) {
    button.addEventListener("click", () => setLayout(button.dataset.layout === "grid" ? "grid" : "list"));
  }
  for (const button of document.querySelectorAll<HTMLButtonElement>("#photos-group button")) {
    button.addEventListener("click", () => {
      const group = button.dataset.group;
      setPhotosGroup(group === "years" || group === "days" ? group : "months");
    });
  }
  for (const button of document.querySelectorAll<HTMLButtonElement>("#music-toggle button")) {
    button.addEventListener("click", () =>
      setMusicView(MUSIC_VIEWS.find((view) => view === button.dataset.view) ?? "songs"),
    );
  }
  $("#slide-prev").addEventListener("click", () => showSlide(slideshow.index - 1, true));
  $("#slide-next").addEventListener("click", () => showSlide(slideshow.index + 1, true));
  $("#slide-play").addEventListener("click", () => setSlideshowPlaying(!slideshow.playing));
  $("#slide-mute").addEventListener("click", () => setMuted(!slideshow.muted));
  $("#slide-close").addEventListener("click", closeSlideshow);
}

// ---------- Selection ----------

function toggleSelected(key: string) {
  if (state.selected.has(key)) state.selected.delete(key);
  else state.selected.add(key);
}

function selectRange(from: string, to: string, additive: boolean) {
  const keys = selectableKeys();
  const i = keys.indexOf(from);
  const j = keys.indexOf(to);
  if (i < 0 || j < 0) {
    state.selected = new Set([to]);
    return;
  }
  const range = keys.slice(Math.min(i, j), Math.max(i, j) + 1);
  state.selected = additive ? new Set([...state.selected, ...range]) : new Set(range);
}

function selectAll() {
  state.selected = new Set(selectableKeys());
  updateSelection();
}

function clearSelection() {
  state.selected.clear();
  state.anchor = null;
  updateSelection();
}

function onRowClick(event: MouseEvent, entry: Entry) {
  if (entry.kind === "virtual") {
    openEntry(entry);
    return;
  }
  const additive = event.metaKey || event.ctrlKey;
  if (event.shiftKey && state.anchor) {
    selectRange(state.anchor, entry.key, additive);
  } else if (additive) {
    toggleSelected(entry.key);
    state.anchor = entry.key;
  } else {
    state.selected = new Set([entry.key]);
    state.anchor = entry.key;
  }
  state.cursor = entry.key;
  updateSelection();
}

/** Arrow keys: move the selection one row; with Shift, extend it. */
function moveSelection(step: number, extend: boolean) {
  const keys = selectableKeys();
  if (!keys.length) return;
  const from = state.cursor ? keys.indexOf(state.cursor) : -1;
  const next =
    from < 0 ? (step > 0 ? 0 : keys.length - 1) : Math.max(0, Math.min(keys.length - 1, from + step));
  const key = keys[next];
  state.cursor = key;
  if (extend && state.anchor) {
    selectRange(state.anchor, key, false);
  } else {
    state.selected = new Set([key]);
    state.anchor = key;
  }
  if (!rowByKey.has(key)) {
    state.visibleLimit += PAGE;
    renderListing();
  } else {
    updateSelection();
  }
  rowByKey.get(key)?.scrollIntoView({ block: "nearest" });
}

/** Reflect the selection on the rows on screen and in the action bar. */
function updateSelection() {
  for (const [key, tr] of rowByKey) {
    const selected = state.selected.has(key);
    tr.classList.toggle("selected", selected);
    const box = tr.querySelector<HTMLInputElement>(".col-check input");
    if (box) box.checked = selected;
  }

  const all = selectableKeys().length;
  const selectAllBox = $("#select-all") as HTMLInputElement;
  selectAllBox.checked = all > 0 && state.selected.size === all;
  selectAllBox.indeterminate = state.selected.size > 0 && state.selected.size < all;
  selectAllBox.disabled = all === 0;
  // Places, people, moments: nothing to tick, so no box.
  selectAllBox.style.visibility = all === 0 ? "hidden" : "";

  const entries = selectedEntries();
  $("#selection-bar").classList.toggle("hidden", !entries.length);
  // While there is a selection, the bar is the action bar: its actions.
  document.querySelector(".actionbar")?.classList.toggle("selecting", entries.length > 0);
  if (!entries.length) return;
  const size = entries.reduce((sum, entry) => sum + sizeOf(entry), 0);
  $("#selection-text").textContent = `${plural(entries.length, "seleccionado", "seleccionados")} · ${formatSize(size)}`;
  // Folders download with everything in them.
  ($("#selection-download") as HTMLButtonElement).disabled = false;
  // A link is for one file or folder, as in its menu.
  const share = $("#selection-share") as HTMLButtonElement;
  const why = entries.length === 1 ? cantAddress(entries[0]) : "Elige un solo archivo o carpeta para compartirlo.";
  share.disabled = !!why;
  share.title = why ?? "Compartir enlace…";
  // Inside a person: its photos can be someone else, or nobody.
  const person = currentPersonId() != null && entries.some((entry) => entry.kind === "file");
  $("#selection-other-person").classList.toggle("hidden", !person);
  $("#selection-not-person").classList.toggle("hidden", !person);
  // Its actions first, with their words; the rest only as icons.
  $("#selection-bar").classList.toggle("person-mode", person);
}

/** The photos selected inside a person, with the person's label ID. */
function selectedPersonPhotos(): { person: string; files: LogicalFile[] } | null {
  const person = currentPersonId();
  const files = selectedEntries().flatMap((entry) => (entry.kind === "file" ? [entry.file] : []));
  return person && files.length ? { person, files } : null;
}

function openEntry(entry: Entry) {
  if (entry.kind === "virtual") openVirtualFolder(entry.folder);
  else if (entry.kind === "folder") openFolder(entry.folder);
  else if (inMusic() || isAudio(entry.file)) void playFile(entry.file);
  else if (previewable(entry.file)) openViewer(entry.file);
  else void downloadFiles([entry.file]);
}

/** Enter: open a single selected folder, or download the selected files. */
function openSelection() {
  const entries = selectedEntries();
  if (entries.length && entries[0].kind === "file" && (inMusic() || isAudio(entries[0].file))) {
    void playFile(entries[0].file);
    return;
  }
  if (entries.length === 1 && entries[0].kind === "folder") {
    openEntry(entries[0]);
    return;
  }
  if (entries.length === 1 && entries[0].kind === "file" && previewable(entries[0].file)) {
    openViewer(entries[0].file);
    return;
  }
  downloadSelected();
}

function downloadSelected() {
  const entries = selectedEntries();
  const files = entries
    .filter((entry): entry is FileEntry => entry.kind === "file")
    .map((entry) => entry.file);
  const folders = entries
    .filter((entry): entry is FolderEntry => entry.kind === "folder")
    .map((entry) => entry.folder);
  if (folders.length) void downloadFolders(folders, files);
  else if (files.length) void downloadFiles(files);
}

// ---------- Menus ----------

function showMenu(entries: MenuEntry[], x: number, y: number) {
  const menu = $("#menu");
  menu.replaceChildren();
  for (const entry of entries) {
    if (entry === "separator") {
      const separator = document.createElement("div");
      separator.className = "menu-separator";
      menu.appendChild(separator);
      continue;
    }
    const item = document.createElement("button");
    item.className = `menu-item${entry.danger ? " danger" : ""}`;
    item.setAttribute("role", "menuitem");
    item.disabled = !!entry.disabled;
    const label = document.createElement("span");
    label.textContent = entry.label;
    item.appendChild(label);
    if (entry.hint) {
      const hint = document.createElement("span");
      hint.className = "menu-hint";
      hint.textContent = entry.hint;
      item.appendChild(hint);
    }
    item.addEventListener("click", () => {
      hideMenu();
      entry.run();
    });
    menu.appendChild(item);
  }
  menu.classList.remove("hidden");
  // Keep it on screen.
  const rect = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(8, Math.min(x, window.innerWidth - rect.width - 8))}px`;
  menu.style.top = `${Math.max(8, Math.min(y, window.innerHeight - rect.height - 8))}px`;
}

function hideMenu() {
  $("#menu").classList.add("hidden");
}

function menuOpen(): boolean {
  return !$("#menu").classList.contains("hidden");
}

function moveMenuFocus(step: number) {
  const items = [...document.querySelectorAll<HTMLButtonElement>("#menu .menu-item:not(:disabled)")];
  if (!items.length) return;
  const index = items.indexOf(document.activeElement as HTMLButtonElement);
  items[(index + step + items.length) % items.length].focus();
}

function selectionMenu(): MenuEntry[] {
  const entries = selectedEntries();
  const files = entries.filter((entry): entry is FileEntry => entry.kind === "file");
  const items: MenuEntry[] = [];
  if (entries.length === 1 && entries[0].kind === "folder") {
    const folder = entries[0];
    items.push({ label: "Abrir", hint: "↩", run: () => openEntry(folder) });
  }
  if (files.length === 1 && previewable(files[0].file) && !inMusic()) {
    const file = files[0].file;
    items.push({ label: "Vista previa", hint: "Espacio", run: () => openViewer(file) });
  }
  if (files.length === 1 && (inMusic() || isAudio(files[0].file))) {
    items.push({ label: "Reproducir", hint: "↩", run: () => void playFile(files[0].file) });
  }
  const folders = entries.length - files.length;
  if (entries.length) {
    items.push({
      label:
        entries.length === 1
          ? folders
            ? "Descargar carpeta…"
            : "Descargar…"
          : folders
            ? `Descargar ${entries.length} elementos…`
            : `Descargar ${files.length} archivos…`,
      hint: items.length ? undefined : "↩",
      run: downloadSelected,
    });
  }
  if (items.length) items.push("separator");
  // Inside a person: what O2's website offers on its photos.
  const person = currentPersonId();
  if (person && files.length) {
    if (files.length === 1) {
      const file = files[0].file;
      items.push({ label: "Usar como foto principal", run: () => void setPersonCover(person, file) });
    }
    items.push({
      label: "Es otra persona…",
      run: () => openMoveToPerson(person, files.map((entry) => entry.file)),
    });
    items.push({
      label: files.length === 1 ? "No es esta persona" : `No es esta persona (${files.length})`,
      run: () => void removeFromPerson(person, files.map((entry) => entry.file)),
    });
    items.push("separator");
  }
  if (entries.length === 1) {
    const entry = entries[0];
    const why = cantAddress(entry);
    items.push({ label: "Renombrar…", disabled: !!why, run: () => openRename(entry) });
    items.push({ label: "Compartir enlace…", disabled: !!why, run: () => void shareEntry(entry) });
  }
  if (entries.length) {
    items.push({ label: "Mover a…", run: () => void openMove(entries) });
    // `cp` copies files on O2's side; not folders.
    if (!folders) {
      const why = entries.map(cantAddress).find((reason) => reason != null);
      items.push({
        label: "Copiar a…",
        disabled: !!why,
        run: () => void openMove(entries, "copy"),
      });
    }
    items.push("separator");
  }
  items.push({
    label: "Mover a la papelera",
    hint: SHORTCUT.trash,
    danger: true,
    run: () => void trashEntries(entries),
  });
  return items;
}

/** Where O2 groups by itself: "labels" (nothing goes in), "media" (uploads
 * go to the root), or null for folders. */
function groupedView(): "labels" | "media" | null {
  const view = currentCrumb().virtual ?? "";
  // A folder or album of Música only shows songs: nothing is uploaded into it.
  if (view.startsWith("label") || view.startsWith(MUSIC_FOLDER) || view.startsWith(MUSIC_ALBUM)) {
    return "labels";
  }
  // Inicio and Recientes upload to the root, as Música and Documentos.
  if (view.startsWith("media:") || view === "home" || view === "recent") return "media";
  // Search results: nothing goes in.
  if (view.startsWith(SEARCH)) return "labels";
  return null;
}

function backgroundMenu(): MenuEntry[] {
  const refreshItem: MenuEntry = {
    label: "Recargar",
    hint: SHORTCUT.refresh,
    run: () => void refresh({ fresh: true }),
  };
  const grouped = groupedView();
  if (grouped === "labels") return [refreshItem];
  if (grouped === "media") {
    return [{ label: "Subir archivos…", run: () => void chooseFiles(false) }, "separator", refreshItem];
  }
  const items: MenuEntry[] = [
    { label: "Subir archivos…", run: () => void chooseFiles(false) },
    { label: "Subir carpeta…", run: () => void chooseFiles(true) },
    { label: "Subir carpeta como .zip…", run: () => void chooseZipFolders() },
    { label: "Sincronizar carpeta…", run: () => void chooseSyncFolder() },
  ];
  if (state.photos.available) {
    items.push({ label: "Subir desde Fotos…", run: () => void openPhotos() });
  }
  items.push(
    { label: "Nueva carpeta…", hint: SHORTCUT.newFolder, run: () => createFolder() },
    "separator",
    { label: "Recargar", hint: SHORTCUT.refresh, run: () => void refresh({ fresh: true }) },
  );
  return items;
}

function onRowContextMenu(event: MouseEvent, entry: Entry) {
  event.preventDefault();
  event.stopPropagation();
  if (entry.kind === "virtual") {
    const items: MenuEntry[] = [{ label: "Abrir", hint: "↩", run: () => openEntry(entry) }];
    if (isPerson(entry)) {
      items.push({
        label: /^\d+$/.test(entry.name) ? "Ponerle nombre…" : "Cambiar el nombre…",
        run: () => openPersonName(entry),
      });
      items.push({ label: "Es la misma persona que…", run: () => openMergePeople(entry) });
    }
    showMenu(items, event.clientX, event.clientY);
    return;
  }
  if (!state.selected.has(entry.key)) {
    state.selected = new Set([entry.key]);
    state.anchor = entry.key;
    state.cursor = entry.key;
    updateSelection();
  }
  showMenu(selectionMenu(), event.clientX, event.clientY);
}

// ---------- Transfers ----------

interface QueueRow {
  row: HTMLDivElement;
  name: HTMLSpanElement;
  message: HTMLSpanElement;
  fill: HTMLDivElement;
  detail: HTMLDivElement;
  cancel: HTMLButtonElement;
  retry: HTMLButtonElement;
  repair: HTMLButtonElement;
}

// Rows are updated in place, so the bar animates between updates and an
// indeterminate bar doesn't restart on every event.
const queueRows = new Map<string, QueueRow>();

/** Smoothed speed of each running transfer, in bytes per second. */
const transferRates = new Map<string, { bytes: number; time: number; rate: number }>();

function isFinished(item: TransferProgress): boolean {
  return item.phase === "done" || item.phase === "error";
}

function trackRate(item: TransferProgress) {
  if (isFinished(item)) {
    transferRates.delete(item.id);
    return;
  }
  const now = performance.now();
  const last = transferRates.get(item.id);
  if (!last) {
    transferRates.set(item.id, { bytes: item.bytes_done, time: now, rate: 0 });
    return;
  }
  // Back to the start: a failed attempt is being tried again.
  if (item.bytes_done < last.bytes) {
    transferRates.set(item.id, { bytes: item.bytes_done, time: now, rate: 0 });
    return;
  }
  const seconds = (now - last.time) / 1000;
  if (item.bytes_done <= last.bytes || seconds < 0.2) return;
  const instant = (item.bytes_done - last.bytes) / seconds;
  const rate = last.rate ? last.rate * 0.7 + instant * 0.3 : instant;
  transferRates.set(item.id, { bytes: item.bytes_done, time: now, rate });
}

function formatDuration(seconds: number): string {
  if (seconds < 60) return `${Math.max(1, Math.round(seconds))} s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

/** How far along a transfer is, or null while nothing can be measured yet. */
function progressRatio(item: TransferProgress): number | null {
  if (isFinished(item)) return 1;
  if (item.phase === "queued") return 0;
  if (item.bytes_total > 0 && item.bytes_done > 0) {
    return Math.min(1, item.bytes_done / item.bytes_total);
  }
  if (item.total > 0 && item.current > 0) return Math.min(1, item.current / item.total);
  return null;
}

function transferDetail(item: TransferProgress): string {
  if (item.phase === "error" || item.bytes_total <= 0) return "";
  if (item.phase === "done" || item.phase === "queued") return formatSize(item.bytes_total);
  const parts = [`${formatSize(item.bytes_done)} de ${formatSize(item.bytes_total)}`];
  const rate = transferRates.get(item.id)?.rate ?? 0;
  // Nothing left to send (O2 is storing it): a speed would only go stale.
  if (rate > 0 && item.bytes_done < item.bytes_total) {
    parts.push(`${formatSize(rate)}/s`);
    const left = (item.bytes_total - item.bytes_done) / rate;
    if (left >= 1) parts.push(`quedan ${formatDuration(left)}`);
  }
  return parts.join(" · ");
}

function createQueueRow(): QueueRow {
  const row = document.createElement("div");
  const top = document.createElement("div");
  top.className = "queue-item-top";
  const name = document.createElement("span");
  name.className = "queue-name";
  const message = document.createElement("span");
  message.className = "queue-message";
  const retry = document.createElement("button");
  retry.type = "button";
  retry.className = "link-btn queue-retry hidden";
  retry.textContent = "Reintentar";
  retry.addEventListener("click", (event) => {
    event.stopPropagation();
    const id = retry.dataset.id;
    if (!id) return;
    if (retry.dataset.action === "choose") {
      const job = queueJobs.get(id);
      if (job && !askingConflicts.has(id)) answerConflicts([job]);
    } else {
      retryJobs([id]);
    }
  });
  // For a file O2 refused for what's in it: `fix` it on the disk, then again.
  const repair = document.createElement("button");
  repair.type = "button";
  repair.className = "link-btn queue-repair hidden";
  repair.textContent = "Reparar…";
  repair.title = "Comprueba qué tiene el archivo y, si tú quieres, lo repara en tu disco y lo vuelve a subir";
  repair.addEventListener("click", (event) => {
    event.stopPropagation();
    const job = repair.dataset.id ? jobOf(repair.dataset.id) : undefined;
    if (job) void repairJob(job);
  });
  // Cancels a running job, or takes a waiting or failed one out of the queue.
  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.className = "link-btn queue-cancel hidden";
  cancel.addEventListener("click", (event) => {
    event.stopPropagation();
    if (cancel.dataset.id) void removeJob(cancel.dataset.id);
  });
  const actions = document.createElement("span");
  actions.className = "queue-actions";
  actions.append(repair, retry, cancel);
  top.append(name, message, actions);

  const bar = document.createElement("div");
  bar.className = "progress";
  const fill = document.createElement("div");
  fill.className = "progress-fill";
  bar.appendChild(fill);

  const detail = document.createElement("div");
  detail.className = "queue-detail";
  row.append(top, bar, detail);
  return { row, name, message, fill, detail, cancel, retry, repair };
}

function updateQueueRow(view: QueueRow, item: TransferProgress) {
  view.row.className = `queue-item ${item.phase}`;
  const icon =
    item.kind === "download"
      ? "↓"
      : item.kind === "delete"
        ? "⌫"
        : item.kind === "library"
          ? "☁"
          : item.kind === "cli"
            ? "⚙"
            : item.kind === "move"
              ? "→"
              : item.kind === "copy"
                ? "⧉"
                : "↑";
  view.name.textContent = `${icon} ${item.name}`;
  view.name.title = item.name;
  // Errors can be long: the first line is shown, all of it on hover.
  view.message.textContent = item.message.split("\n")[0];
  view.message.title = item.message;

  const ratio = progressRatio(item);
  view.fill.classList.toggle("indeterminate", ratio === null);
  view.fill.classList.toggle("done", item.phase === "done");
  view.fill.classList.toggle("error", item.phase === "error");
  view.fill.style.width = ratio === null ? "" : `${Math.round(ratio * 100)}%`;

  const detail = transferDetail(item);
  view.detail.textContent = detail;
  view.detail.classList.toggle("hidden", !detail);

  // A folder's file retries its folder, once that has finished.
  const canRetry = item.phase === "error" && jobOf(item.id)?.state === "failed";
  // Or, for an upload with files O2 has in another version, what to do.
  const canChoose = !!queueJobs.get(item.id)?.conflicts?.length && !canRetry;
  view.retry.classList.toggle("hidden", !canRetry && !canChoose);
  view.retry.dataset.id = canRetry || canChoose ? item.id : "";
  view.retry.dataset.action = canChoose ? "choose" : "retry";
  view.retry.textContent = canChoose ? "Elegir…" : "Reintentar";
  view.retry.title = canChoose
    ? "Qué hacer con los archivos que O2 tiene en otra versión"
    : canRetry && folderOf(item.id) !== null
      ? "Vuelve a subir la carpeta: lo que ya está en O2 se salta"
      : "";

  const failedJob = canRetry ? jobOf(item.id) : undefined;
  const canRepair =
    failedJob?.spec.kind === "upload_path" && !failedJob.spec.zip && refusedForContent(item.message);
  view.repair.classList.toggle("hidden", !canRepair);
  view.repair.dataset.id = canRepair ? item.id : "";

  const job = queueJobs.get(item.id);
  const canRemove = job !== undefined && (job.state !== "done" || !!job.conflicts?.length);
  view.cancel.classList.toggle("hidden", !canRemove);
  const label = job?.state === "running" ? "Cancelar" : "Quitar";
  if (view.cancel.dataset.id !== (canRemove ? item.id : "") || view.cancel.dataset.label !== label) {
    view.cancel.dataset.id = canRemove ? item.id : "";
    view.cancel.dataset.label = label;
    view.cancel.disabled = false;
    view.cancel.textContent = label;
  }
  view.cancel.title =
    job?.state === "running"
      ? "Para la transferencia y la quita de la cola"
      : canRemove
        ? "La quita de la cola"
        : "";
}

/** The toolbar button: how many files are left, and how far the transfers are overall. */
function renderTransfersButton(filesLeft: number) {
  const active = [...state.queue.values()].filter((item) => !isFinished(item));
  const count = $("#transfers-count");
  count.textContent = String(filesLeft);
  count.classList.toggle("hidden", !filesLeft);
  $("#transfers-btn").classList.toggle("active", filesLeft > 0);

  const measured = active.filter((item) => item.bytes_total > 0);
  const total = measured.reduce((sum, item) => sum + item.bytes_total, 0);
  const done = measured.reduce((sum, item) => sum + Math.min(item.bytes_done, item.bytes_total), 0);
  $("#transfers-progress").classList.toggle("hidden", !total);
  if (total) $("#transfers-progress-fill").style.width = `${Math.round((done / total) * 100)}%`;
  renderTransfersStrip(active, filesLeft, done, total);
}

/** The strip under the list: what is on its way, how fast and how long
 * it has left, with Pausar and Ver (the popover). */
function renderTransfersStrip(active: TransferProgress[], filesLeft: number, done: number, total: number) {
  const strip = $("#transfers-strip");
  const shown = filesLeft > 0 || !!queuePaused;
  strip.classList.toggle("hidden", !shown);
  if (!shown) return;
  const uploads = active.some((item) => item.kind === "upload");
  const downloads = active.some((item) => item.kind === "download");
  const verb = queuePaused
    ? "En pausa"
    : uploads && !downloads
      ? "Subiendo"
      : downloads && !uploads
        ? "Descargando"
        : "Transfiriendo";
  $("#transfers-strip-text").textContent = filesLeft
    ? `${verb} ${plural(filesLeft, "archivo", "archivos")}`
    : verb;
  const rate = queuePaused
    ? 0
    : active.reduce((sum, item) => sum + (transferRates.get(item.id)?.rate ?? 0), 0);
  const parts: string[] = [];
  if (total) parts.push(`${formatSize(done)} de ${formatSize(total)}`);
  if (rate > 0) {
    parts.push(`${formatSize(rate)}/s`);
    const left = (total - done) / rate;
    if (left >= 1) parts.push(`quedan ${formatDuration(left)}`);
  }
  $("#transfers-strip-detail").textContent = parts.join(" · ");
  $("#transfers-strip-fill").style.width = total ? `${Math.round((done / total) * 100)}%` : "0%";
  strip.classList.toggle("paused", !!queuePaused);
  $("#transfers-strip-pause").textContent =
    queuePaused === "session" ? "Iniciar sesión" : queuePaused ? "Reanudar" : "Pausar";
}

/** Finished transfers remembered at most. */
const MAX_FINISHED = 100;
/** Rows the transfers popover shows at once. */
const MAX_TRANSFER_ROWS = 50;
/** Queued transfers listed before the rest are summed up in one line,
 * unless the whole queue is asked for. */
const QUEUED_ROWS = 3;
let showWholeQueue = false;

/**
 * Keep the queue bounded during long uploads by forgetting the oldest
 * finished transfers, those that went well before those that failed.
 * Queued and running ones stay, however many: the toolbar counts them.
 */
function forgetOldTransfers() {
  let finished = [...state.queue.values()].filter(isFinished).length;
  for (const phase of ["done", "error"]) {
    for (const [id, item] of state.queue) {
      if (finished <= MAX_FINISHED) return;
      // The backend keeps the queue's jobs within bounds itself.
      if (item.phase === phase && !queueJobs.has(id)) {
        state.queue.delete(id);
        transferRates.delete(id);
        finished--;
      }
    }
  }
}

/**
 * For a file of a folder upload, the folder's transfer: the backend names
 * those `<folder's ID>/<file's>`.
 */
function folderOf(id: string): string | null {
  const slash = id.indexOf("/");
  return slash < 0 ? null : id.slice(0, slash);
}

/** The transfers to list, and the files of each folder upload, to list under it. */
function groupTransfers(): { top: TransferProgress[]; files: Map<string, TransferProgress[]> } {
  const top: TransferProgress[] = [];
  const files = new Map<string, TransferProgress[]>();
  for (const item of state.queue.values()) {
    const folder = folderOf(item.id);
    if (folder === null || !state.queue.has(folder)) {
      top.push(item);
      continue;
    }
    const siblings = files.get(folder);
    if (siblings) siblings.push(item);
    else files.set(folder, [item]);
  }
  return { top, files };
}

/** Files still to transfer: a folder upload counts those it hasn't finished. */
function countFilesLeft(top: TransferProgress[], files: Map<string, TransferProgress[]>): number {
  return top
    .filter((item) => !isFinished(item))
    .reduce((sum, item) => sum + (files.has(item.id) ? Math.max(1, item.total - item.current) : 1), 0);
}

type QueueLine = { item: TransferProgress; file: boolean } | { queued: number };

/**
 * What the popover lists, top to bottom: the transfers running, each
 * folder upload with the file it is on and those that failed; the next
 * few queued and how many more; then the finished, failed first, newest
 * first. A folder's files that went well aren't listed.
 */
function queueLines(top: TransferProgress[], files: Map<string, TransferProgress[]>): QueueLine[] {
  const lines: QueueLine[] = [];
  const add = (item: TransferProgress) => {
    lines.push({ item, file: false });
    const own = files.get(item.id) ?? [];
    for (const file of own.filter((file) => !isFinished(file))) lines.push({ item: file, file: true });
    for (const file of own.filter((file) => file.phase === "error").reverse()) {
      lines.push({ item: file, file: true });
    }
  };
  const queued = top.filter((item) => item.phase === "queued");
  top.filter((item) => !isFinished(item) && item.phase !== "queued").forEach(add);
  const listed = showWholeQueue ? MAX_TRANSFER_ROWS : QUEUED_ROWS;
  queued.slice(0, listed).forEach(add);
  if (queued.length > QUEUED_ROWS) lines.push({ queued: Math.max(0, queued.length - listed) });
  top.filter((item) => item.phase === "error").reverse().forEach(add);
  top.filter((item) => item.phase === "done").reverse().forEach(add);
  return lines.slice(0, MAX_TRANSFER_ROWS);
}

const queueEmpty = Object.assign(document.createElement("div"), {
  className: "queue-empty",
  textContent: "No hay transferencias ni operaciones.",
});
const queueMore = Object.assign(document.createElement("button"), {
  type: "button",
  className: "queue-more",
});
queueMore.addEventListener("click", (event) => {
  event.stopPropagation();
  showWholeQueue = !showWholeQueue;
  renderQueue();
});

function renderQueue() {
  const list = $("#queue-list");
  const { top, files } = groupTransfers();
  const lines = queueLines(top, files);

  const shown = new Set(lines.flatMap((line) => ("item" in line ? [line.item.id] : [])));
  for (const [id, view] of queueRows) {
    if (!shown.has(id)) {
      view.row.remove();
      queueRows.delete(id);
    }
  }
  ($("#transfers-clear") as HTMLButtonElement).disabled = !lines.some(
    (line) => "item" in line && isFinished(line.item),
  );
  const retryable = [...queueJobs.values()].filter((job) => job.state === "failed").length;
  const retryAll = $("#transfers-retry") as HTMLButtonElement;
  retryAll.classList.toggle("hidden", retryable < 2);
  retryAll.textContent = `Reintentar fallidos (${retryable})`;
  const pause = $("#transfers-pause") as HTMLButtonElement;
  const pending = [...queueJobs.values()].some((job) => jobPending(job) || job.state === "waiting");
  pause.classList.toggle("hidden", !pending && !queuePaused);
  pause.textContent =
    queuePaused === "session" ? "Iniciar sesión" : queuePaused ? "Reanudar" : "Pausar";
  pause.title =
    queuePaused === "session"
      ? "La cola sigue al iniciar sesión"
      : queuePaused
        ? "Sigue con la cola donde se quedó"
        : "Para lo que está en curso; seguirá donde se quedó al reanudar";
  $("#transfers-paused").classList.toggle("hidden", !queuePaused);
  renderTransfersButton(countFilesLeft(top, files));

  const elements = lines.map((line) => {
    if (!("item" in line)) {
      queueMore.textContent = showWholeQueue
        ? line.queued
          ? `Y ${line.queued} más en cola · Ver menos`
          : "Ver menos"
        : `Y ${line.queued} más en cola · Ver todas`;
      return queueMore;
    }
    let view = queueRows.get(line.item.id);
    if (!view) {
      view = createQueueRow();
      queueRows.set(line.item.id, view);
    }
    updateQueueRow(view, line.item);
    view.row.classList.toggle("file", line.file);
    return view.row;
  });
  if (!elements.length) elements.push(queueEmpty);
  // In order, moving only what is out of place.
  elements.forEach((element, index) => {
    if (list.children[index] !== element) list.insertBefore(element, list.children[index] ?? null);
  });
  while (list.children.length > elements.length) list.lastElementChild?.remove();
}

async function clearFinishedTransfers() {
  // Failed uploads cut half-way take what they sent to the trash.
  const halfway = [...queueJobs.values()].filter(
    (job) => job.state === "failed" && job.partials?.length,
  ).length;
  if (
    halfway &&
    !(await confirm(
      halfway === 1
        ? "Una subida fallida dejó partes de un archivo en O2. Al limpiarla irán a la papelera de O2; «Reintentar» seguiría desde ellas."
        : `${halfway} subidas fallidas dejaron partes de archivos en O2. Al limpiarlas irán a la papelera de O2; «Reintentar» seguiría desde ellas.`,
      { title: "Limpiar terminadas", kind: "warning", okLabel: "Limpiar", cancelLabel: "Cancelar" },
    ))
  ) {
    return;
  }
  for (const [id, item] of state.queue) {
    // Those with a conflict to answer stay.
    if (isFinished(item) && !jobOf(id)?.conflicts?.length) {
      state.queue.delete(id);
      transferRates.delete(id);
    }
  }
  renderQueue();
  try {
    const cleanup = await invoke<Cleanup>("queue_clear_finished");
    if (halfway) reportCleanup(cleanup);
  } catch (error) {
    reportError(error);
  }
}

// ---------- The transfer queue ----------
//
// The backend keeps the queue, saved to disk so it outlives the app, and
// runs it: uploads one at a time and downloads one at a time, each in the
// order they were added. Here every job is a row of the transfers list.

type JobSpec =
  | {
      kind: "upload_path";
      path: string;
      folder_id: number | null;
      folder_path: string;
      on_conflict?: "overwrite" | null;
      known_sha256?: string | null;
      /** A folder sent as one .zip (`o2cloud upload-zip`). */
      zip?: boolean;
      /** «Sincronizar carpeta»: the CLI's `upload-dir --update`, and
       * `--delete` (up to `delete_max` items) if so. */
      sync?: { delete: boolean; delete_max: number | null } | null;
    }
  | { kind: "upload_photo"; asset_id: string; folder_id: number | null; folder_path: string }
  | { kind: "download"; args: Record<string, unknown> }
  | { kind: "download_folder"; id: number; name: string; dest: string };

interface QueueJob {
  id: string;
  spec: JobSpec;
  name: string;
  size: number;
  state: "queued" | "running" | "waiting" | "done" | "failed";
  message: string;
  /** Files in parts it began to send and didn't finish: their parts go
   * to the trash if it's removed. */
  partials?: { name: string }[];
  /** Files O2 has in another version, until the user says what to do. */
  conflicts?: UploadConflict[];
}

interface QueueState {
  jobs: QueueJob[];
  paused: "user" | "session" | null;
}

interface JobFinished {
  id: string;
  spec: JobSpec;
  ok: boolean;
  message: string;
  session_expired: boolean;
  missing: boolean;
  /** An upload's summary, or a folder download's. */
  detail: unknown;
}

/** The queue's jobs by ID (their rows' IDs), as the backend last said. */
const queueJobs = new Map<string, QueueJob>();
let queuePaused: QueueState["paused"] = null;
/** The view each job added here was asked from, to refresh it when done. */
const jobViews = new Map<string, string>();
/** Set before restarting for an update, to carry on with the queue after it. */
const RESUME_AFTER_UPDATE = "o2cloud.resumeQueueAfterUpdate";

function isUploadSpec(spec: JobSpec): spec is Extract<JobSpec, { folder_path: string }> {
  return spec.kind === "upload_path" || spec.kind === "upload_photo";
}

function jobPending(job: QueueJob): boolean {
  return job.state === "queued" || job.state === "running";
}

/** The job a row belongs to: its own, or for a file of a folder upload, the folder's. */
function jobOf(rowId: string): QueueJob | undefined {
  return queueJobs.get(rowId) ?? queueJobs.get(folderOf(rowId) ?? "");
}

/** A job's row, from what the backend says of it and what its transfer showed. */
function jobRow(job: QueueJob, row?: TransferProgress): TransferProgress {
  const base: TransferProgress = {
    id: job.id,
    kind: isUploadSpec(job.spec) ? "upload" : "download",
    name: job.name,
    phase: "queued",
    current: 0,
    total: 0,
    bytes_done: 0,
    bytes_total: job.size,
    message: "",
  };
  switch (job.state) {
    case "running":
      // Its transfer says how it goes; until it does, it is starting.
      return row && row.phase !== "queued" ? row : { ...base, phase: "starting", message: "Empezando…" };
    case "queued":
    case "waiting":
      return { ...base, message: job.message || (queuePaused ? "En pausa" : "En cola") };
    case "done":
      // One with conflicts says so, and asks (see askPendingConflicts).
      if (job.conflicts?.length) return { ...(row ?? base), phase: "done", message: job.message };
      return row && isFinished(row)
        ? { ...row, phase: "done" }
        : { ...base, phase: "done", bytes_done: job.size, message: job.message || "Hecho" };
    case "failed":
      return row && isFinished(row)
        ? { ...row, phase: "error" }
        : { ...base, phase: "error", message: job.message || "No se ha podido" };
  }
}

/** Jobs taken out of the queue lately: what their transfer still says
 * (a Photos export finishing, say) is dropped. */
const goneJobs = new Set<string>();

function forgetJob(id: string) {
  goneJobs.add(id);
  if (goneJobs.size > 500) goneJobs.delete(goneJobs.values().next().value!);
  jobViews.delete(id);
}

/** Show the queue as the backend has it now. */
function applyQueueView(view: QueueState) {
  const wasSession = queuePaused === "session";
  queuePaused = view.paused ?? null;
  const now = new Map(view.jobs.map((job) => [job.id, job]));
  let pendingGone = false;
  for (const [id, job] of queueJobs) {
    if (now.has(id)) continue;
    forgetJob(id);
    pendingGone ||= jobPending(job) || job.state === "waiting";
  }
  // Waiting again (paused, retried, back from a login): what its files
  // showed is over, and a retry goes to the end of the list, as of the queue.
  const restarted = new Set(
    view.jobs.filter((job) => job.state === "queued" || job.state === "waiting").map((job) => job.id),
  );
  for (const id of [...state.queue.keys()]) {
    const owner = folderOf(id) ?? id;
    const gone = queueJobs.has(owner) && !now.has(owner);
    if (gone || (owner !== id && restarted.has(owner))) {
      state.queue.delete(id);
      transferRates.delete(id);
    }
  }
  queueJobs.clear();
  for (const job of view.jobs) {
    queueJobs.set(job.id, job);
    const row = state.queue.get(job.id);
    if (restarted.has(job.id)) {
      transferRates.delete(job.id);
      if (row && isFinished(row)) state.queue.delete(job.id);
    }
    const next = jobRow(job, row);
    if (next !== row) state.queue.set(job.id, next);
  }
  renderQueue();
  // The last job of a lane taken out: what the others did is told now.
  if (pendingGone) reportTallies();
  askPendingConflicts();
  if (queuePaused === "session" && !wasSession) {
    // Not a status check: the CLI may say the session is fine while the
    // transfers are refused, and that would go round and round.
    showLoginModal();
    setLoginStatus("La sesión de O2 ha terminado: inicia sesión y la cola seguirá donde estaba.");
  }
}

/** After logging in, the queue goes on if it stopped for the session. */
function resumeQueueAfterLogin() {
  if (queuePaused === "session" && !updatingApp) void invoke("queue_resume").catch(reportError);
}

/** Add jobs at the end of the queue; their rows show at once. */
async function addJobs(list: { spec: JobSpec; name: string; size?: number }[], view?: string) {
  if (!list.length) return;
  const jobs = list.map((item) => ({
    // randomUUID only exists in secure contexts.
    id: crypto.randomUUID?.() ?? `t-${Date.now()}-${Math.random().toString(36).slice(2)}`,
    spec: item.spec,
    name: item.name,
    size: item.size ?? 0,
  }));
  for (const job of jobs) {
    state.queue.set(job.id, jobRow({ ...job, state: "queued", message: "" }));
    if (view) jobViews.set(job.id, view);
  }
  renderQueue();
  openTransfers();
  try {
    await invoke("queue_add", { jobs });
  } catch (error) {
    for (const job of jobs) {
      const row = state.queue.get(job.id);
      if (row) state.queue.set(job.id, { ...row, phase: "error", message: String(error) });
    }
    renderQueue();
    reportError(error);
  }
}

/** Retry the jobs of these rows (a folder's file retries its folder): at the end of the queue. */
function retryJobs(rowIds: string[]) {
  const ids = [
    ...new Set(
      rowIds.map((id) => jobOf(id)).filter((job) => job?.state === "failed").map((job) => job!.id),
    ),
  ];
  if (ids.length) void invoke("queue_retry", { ids }).catch(reportError);
}

function retryAllFailed() {
  retryJobs([...queueJobs.values()].filter((job) => job.state === "failed").map((job) => job.id));
}

/** Take a job out of the queue, stopping it if it runs. An upload in parts
 * cut half-way takes the parts it sent to O2's trash. */
async function removeJob(id: string) {
  const job = queueJobs.get(id);
  if (!job) return;
  const partials = (job.partials ?? []).map((partial) => partial.name);
  const names = partials.map((name) => `«${name}»`).join(", ");
  const running = job.state === "running";
  let question = "";
  if (partials.length && !(partials.length === 1 && partials[0] === job.name)) {
    question = `¿${running ? "Cancelar" : "Quitar"} «${job.name}»? Lo que ya se ha subido entero se queda en O2; las partes ya subidas de ${names} irán a la papelera de O2.`;
  } else if (partials.length) {
    question = `¿${running ? "Cancelar" : "Quitar"} la subida de «${job.name}»? Las partes que ya ha subido irán a la papelera de O2.`;
  } else if (running) {
    question = isUploadSpec(job.spec)
      ? `¿Cancelar la subida de «${job.name}»? Lo que ya se ha subido entero se queda en O2.`
      : job.spec.kind === "download"
        ? `¿Cancelar la descarga de «${job.name}»? Lo que se ha recibido se borra.`
        : `¿Cancelar la descarga de «${job.name}»? Lo que ya se ha descargado entero se queda.`;
  }
  if (
    question &&
    !(await confirm(question, {
      title: running ? "Cancelar transferencia" : "Quitar de la cola",
      kind: "warning",
      okLabel: running ? "Cancelar transferencia" : "Quitar",
      cancelLabel: running ? "Seguir" : "Dejarla",
    }))
  ) {
    return;
  }
  const button = queueRows.get(id)?.cancel;
  if (button) {
    button.disabled = true;
    button.textContent = job.state === "running" ? "Cancelando…" : "Quitando…";
  }
  try {
    const cleanup = await invoke<Cleanup>("queue_remove", { id });
    if (partials.length) {
      reportCleanup(cleanup, partials.length === 1 ? partials[0] : undefined);
      if (isUploadSpec(job.spec)) refreshUploadFolder(job.id, job.spec);
    }
  } catch (error) {
    reportError(error);
    if (button) {
      button.disabled = false;
      button.textContent = job.state === "running" ? "Cancelar" : "Quitar";
    }
  }
}

/** What taking uploads out of the queue did with the parts they had sent. */
interface Cleanup {
  trashed: number;
  /** Uploads whose parts stay: another job of the queue carries on from them. */
  kept: number;
}

function reportCleanup(cleanup: Cleanup, name?: string) {
  const of = name ? ` de «${name}»` : "";
  if (cleanup.kept && !cleanup.trashed) {
    toast(
      `Las partes ya subidas${of} se quedan en O2: otra subida de la cola sigue desde ellas.`,
      "info",
      8000,
    );
  } else if (cleanup.trashed) {
    toast(
      `${cleanup.trashed} parte${cleanup.trashed === 1 ? "" : "s"}${of} en la papelera de O2.`,
      "success",
    );
  } else if (name) {
    toast(`No quedaban partes${of} que llevar a la papelera.`, "info");
  }
}

/** While the app installs an update, the queue stays paused: it carries
 * on after the restart. */
let updatingApp = false;

function toggleQueuePause() {
  if (updatingApp) {
    toast("Se está actualizando la app: la cola seguirá después del reinicio.", "info");
    return;
  }
  if (queuePaused === "session") {
    showLoginModal();
    return;
  }
  void invoke(queuePaused ? "queue_resume" : "queue_pause").catch(reportError);
}

/** Refresh the list if it shows where an upload went: now (every 10 s at
 * most while more go there), and once more a little later with what O2
 * adds (a song's length…). */
let laterRefresh = 0;
let lastUploadRefresh = 0;
function refreshUploadFolder(jobId: string, spec: Extract<JobSpec, { folder_path: string }>) {
  const view = jobViews.get(jobId);
  const shows = () => {
    const crumb = currentCrumb();
    return view ? crumbKey(crumb) === view : !crumb.virtual && crumb.id === spec.folder_id;
  };
  if (!shows()) return;
  const more = [...queueJobs.values()].some(
    (job) =>
      job.id !== jobId &&
      jobPending(job) &&
      isUploadSpec(job.spec) &&
      job.spec.folder_id === spec.folder_id,
  );
  if (!more || Date.now() - lastUploadRefresh > 10000) {
    lastUploadRefresh = Date.now();
    void refresh({ fresh: true });
  }
  window.clearTimeout(laterRefresh);
  laterRefresh = window.setTimeout(() => {
    if (shows()) void refresh({ fresh: true });
  }, 20000);
}

/** What the uploads finished since the upload lane was last idle add up to, told in one notice. */
let uploadTally: UploadSummary = { uploaded: 0, skipped: 0, failed: [] };
/** Same for downloads. */
let downloadTally = { done: 0, failed: 0, incomplete: 0, folders: 0, first: "", error: "" };

/** Questions about upload conflicts wait for the one before. */
let conflictQueue: Promise<void> = Promise.resolve();
/** Jobs whose conflicts are being asked about. */
const askingConflicts = new Set<string>();

function laneBusy(upload: boolean, except: string): boolean {
  return [...queueJobs.values()].some(
    (job) => job.id !== except && isUploadSpec(job.spec) === upload && jobPending(job),
  );
}

/** Tell what the uploads and downloads finished add up to, once their lane has nothing more to do. */
function reportTallies(except = "") {
  const told =
    uploadTally.uploaded +
    uploadTally.skipped +
    (uploadTally.left_out ?? 0) +
    uploadTally.failed.length +
    (uploadTally.conflicts?.length ?? 0);
  if (told && !laneBusy(true, except)) {
    reportUploadSummary(uploadTally);
    uploadTally = { uploaded: 0, skipped: 0, failed: [] };
  }
  if (!laneBusy(false, except)) {
    reportDownloads(downloadTally);
    downloadTally = { done: 0, failed: 0, incomplete: 0, folders: 0, first: "", error: "" };
  }
}

/** Ask about the conflicts of finished uploads once nothing else is
 * queued for the same folder: one question per folder, as they were sent. */
function askPendingConflicts() {
  const busy = new Set<string>();
  for (const job of queueJobs.values()) {
    if (jobPending(job) && isUploadSpec(job.spec)) busy.add(`${job.spec.folder_id ?? ""}|${job.spec.folder_path}`);
  }
  const groups = new Map<string, QueueJob[]>();
  for (const job of queueJobs.values()) {
    if (!job.conflicts?.length || askingConflicts.has(job.id) || !isUploadSpec(job.spec)) continue;
    const key = `${job.spec.folder_id ?? ""}|${job.spec.folder_path}`;
    if (busy.has(key)) continue;
    groups.set(key, [...(groups.get(key) ?? []), job]);
  }
  for (const jobs of groups.values()) answerConflicts(jobs);
}

/** Ask what to do with these jobs' conflicts (one question at a time),
 * then upload the ones to overwrite: the old copies go to O2's trash. */
function answerConflicts(jobs: QueueJob[]) {
  const spec = jobs[0].spec;
  if (!isUploadSpec(spec)) return;
  for (const job of jobs) askingConflicts.add(job.id);
  conflictQueue = conflictQueue.then(async () => {
    try {
      const conflicts = jobs.flatMap((job) => job.conflicts ?? []);
      const overwrite = await askUploadConflicts(conflicts, spec.folder_path);
      // A folder that went as a .zip goes again as one.
      const zips = new Set(conflicts.filter((conflict) => conflict.zip).map((conflict) => conflict.local));
      if (overwrite.length) {
        await addJobs(
          overwrite.map((path) => ({
            spec: {
              kind: "upload_path" as const,
              path,
              folder_id: spec.folder_id,
              folder_path: spec.folder_path,
              on_conflict: "overwrite" as const,
              zip: zips.has(path) || undefined,
            },
            name: zips.has(path)
              ? `${path.split(/[\\/]/).filter(Boolean).pop() || path}.zip`
              : path.split(/[\\/]/).pop() || path,
          })),
        );
      }
      await Promise.all(jobs.map((job) => invoke("queue_conflicts_answered", { id: job.id })));
    } catch (error) {
      reportError(error);
    } finally {
      for (const job of jobs) askingConflicts.delete(job.id);
    }
  });
}

function jobFinished(event: JobFinished) {
  // Back in the queue, waiting for a login or its disk: not over.
  if (event.session_expired || event.missing) return;
  const spec = event.spec;
  if (spec.kind === "upload_path" && spec.sync) {
    // Its detail is a sync's outcome, said on its own.
    toast(`«${spec.path.split(/[\\/]/).filter(Boolean).pop()}»: ${event.message}`, event.ok ? "success" : "error", 10000);
    refreshUploadFolder(event.id, spec);
    reportTallies(event.id);
    return;
  }
  if (isUploadSpec(spec)) {
    const summary = event.detail as UploadSummary | null;
    if (summary) {
      uploadTally.uploaded += summary.uploaded;
      uploadTally.skipped += summary.skipped;
      uploadTally.left_out = (uploadTally.left_out ?? 0) + (summary.left_out ?? 0);
      uploadTally.failed.push(...summary.failed);
      uploadTally.library_warning ??= summary.library_warning;
      if (summary.conflicts?.length) {
        uploadTally.conflicts = [...(uploadTally.conflicts ?? []), ...summary.conflicts];
      }
    } else if (!event.ok) {
      uploadTally.failed.push(event.message);
    }
    refreshUploadFolder(event.id, spec);
    reportTallies(event.id);
    return;
  }
  const folder = spec.kind === "download_folder";
  const incomplete = folder && !event.ok && ((event.detail as FolderDownload | null)?.downloaded ?? 0) > 0;
  if (event.ok) downloadTally.done++;
  else if (incomplete) downloadTally.incomplete++;
  else downloadTally.failed++;
  if (folder) downloadTally.folders++;
  downloadTally.first ||= spec.kind === "download" ? String(spec.args.name ?? "") : spec.name;
  if (!event.ok) downloadTally.error ||= event.message;
  reportTallies(event.id);
}

function reportDownloads(tally: typeof downloadTally) {
  const count = tally.done + tally.failed + tally.incomplete;
  if (!count) return;
  if (count === 1) {
    if (tally.done) {
      toast(tally.folders ? `Carpeta descargada: ${tally.first}` : `Descarga completada: ${tally.first}`, "success");
    } else if (tally.incomplete) {
      toast(
        `«${tally.first}» no se ha descargado entera: «Reintentar», en Transferencias, sigue donde se quedó.`,
        "error",
        12000,
      );
    } else {
      toast(`No se ha descargado «${tally.first}»: ${tally.error.split("\n")[0]}`, "error", 10000);
    }
    return;
  }
  if (tally.failed || tally.incomplete) {
    toast(
      `Descargados ${tally.done} de ${count}. Los errores están en Transferencias; «Reintentar» sigue donde se quedaron.`,
      "error",
      12000,
    );
  } else {
    toast(
      tally.folders === count
        ? `${count} carpetas descargadas`
        : tally.folders
          ? `Descargados ${count} elementos`
          : `Descargados ${count} archivos`,
      "success",
    );
  }
}

/** On start: the queue carries on by itself; say so. */
async function restoreQueue() {
  try {
    applyQueueView(await invoke<QueueState>("queue_view"));
  } catch {
    return;
  }
  if (localStorage.getItem(RESUME_AFTER_UPDATE)) {
    localStorage.removeItem(RESUME_AFTER_UPDATE);
    if (queuePaused === "user") await invoke("queue_resume").catch(reportError);
  }
  const pending = [...queueJobs.values()].filter((job) => jobPending(job) || job.state === "waiting").length;
  if (!pending) return;
  const what = `${pending} transferencia${pending === 1 ? "" : "s"} pendiente${pending === 1 ? "" : "s"}`;
  toast(
    queuePaused === "user" ? `La cola está en pausa: ${what}.` : `Retomando la cola: ${what}.`,
    "info",
    8000,
    { label: "Ver", run: openTransfers },
  );
}

/** Upload these Photos items to `crumb`, already checked for duplicates
 * (what the Photos view chose). */
async function sendPhotos(
  items: { assetId: string; name: string; size: number }[],
  crumb: Crumb,
) {
  if (!state.session?.logged_in) {
    showLoginModal();
    return;
  }
  await addJobs(
    items.map((item) => ({
      spec: {
        kind: "upload_photo" as const,
        asset_id: item.assetId,
        folder_id: crumb.id,
        folder_path: crumb.path,
      },
      name: item.name,
      size: item.size,
    })),
    crumbKey(crumb),
  );
}

/**
 * A long operation that is not a file transfer (delete, library sync, CLI
 * update). It shares the queue popover so every pending action is visible.
 */
function queueOperation(
  kind: "delete" | "library" | "cli" | "move" | "copy",
  name: string,
  message: string,
  open = false,
): string {
  const id = crypto.randomUUID?.() ?? `op-${Date.now()}-${Math.random().toString(36).slice(2)}`;
  state.queue.set(id, {
    id,
    kind,
    name,
    phase: "running",
    current: 0,
    total: 0,
    bytes_done: 0,
    bytes_total: 0,
    message,
  });
  renderQueue();
  if (open) openTransfers();
  return id;
}

function finishOperation(id: string, message: string, failed = false) {
  const item = state.queue.get(id);
  if (!item) return;
  state.queue.set(id, {
    ...item,
    phase: failed ? "error" : "done",
    message,
  });
  renderQueue();
}

function transfersOpen(): boolean {
  return !$("#transfers-popover").classList.contains("hidden");
}

function openTransfers() {
  const popover = $("#transfers-popover");
  const button = $("#transfers-btn");
  const rect = button.getBoundingClientRect();
  popover.style.top = `${rect.bottom + 8}px`;
  popover.style.right = `${Math.max(12, window.innerWidth - rect.right)}px`;
  popover.classList.remove("hidden");
  button.setAttribute("aria-expanded", "true");
}

function closeTransfers() {
  $("#transfers-popover").classList.add("hidden");
  $("#transfers-btn").setAttribute("aria-expanded", "false");
}

// ---------- Loading ----------

// A listing can take several seconds; only the latest one may be shown.
let refreshSeq = 0;
/** The view `state.listing` belongs to. */
let listingView = "";

// ---------- Mutations and cached state ----------

/** How long a local change is trusted while O2's listing catches up. */
const MUTATION_GRACE_MS = 60_000;
/** A delete can wait for several whole-account CLI listings. */
const REMOVAL_GRACE_MS = 5 * 60_000;

/** Folders created here but not yet present in O2's listing, by view. */
const pendingFolderAdds = new Map<
  string,
  Map<number, { folder: RemoteFolder; until: number }>
>();
/** Entries deleted here but possibly still present in O2's listing, by view. */
const pendingRemovals = new Map<string, { keys: Set<string>; until: number }>();

function rememberFolderAdd(view: string, folder: RemoteFolder) {
  let folders = pendingFolderAdds.get(view);
  if (!folders) {
    folders = new Map();
    pendingFolderAdds.set(view, folders);
  }
  folders.set(folder.id, {
    folder,
    until: Date.now() + MUTATION_GRACE_MS,
  });
}

function rememberRemovals(view: string, keys: Set<string>) {
  let pending = pendingRemovals.get(view);
  if (!pending) {
    pending = { keys: new Set(), until: 0 };
    pendingRemovals.set(view, pending);
  }
  for (const key of keys) pending.keys.add(key);
  pending.until = Date.now() + REMOVAL_GRACE_MS;
}

/** Undo an optimistic removal when O2 rejects the delete. */
function forgetRemovals(view: string, keys: Set<string>) {
  const pending = pendingRemovals.get(view);
  if (!pending) return;
  for (const key of keys) pending.keys.delete(key);
  if (pending.keys.size === 0) pendingRemovals.delete(view);
}

/**
 * O2 lists writes and deletes with a delay, and a refresh can overlap with a
 * mutation. Keep showing what the user just did until the server agrees.
 */
function applyPendingMutations(view: string, listing: LogicalListing): LogicalListing {
  const now = Date.now();

  const adds = pendingFolderAdds.get(view);
  if (adds) {
    for (const [id, pending] of adds) {
      if (pending.until <= now) {
        adds.delete(id);
        continue;
      }
      if (listing.folders.some((folder) => folder.id === id)) {
        // The server listing already reflects the creation.
        adds.delete(id);
      } else {
        listing.folders.push(pending.folder);
      }
    }
    if (adds.size === 0) pendingFolderAdds.delete(view);
  }

  const removals = pendingRemovals.get(view);
  if (removals) {
    if (removals.until <= now) {
      pendingRemovals.delete(view);
    } else {
      listing.folders = listing.folders.filter(
        (folder) => !removals.keys.has(`folder:${folder.id}`),
      );
      listing.files = listing.files.filter(
        (file) => !removals.keys.has(fileKey(file)),
      );
    }
  }

  return listing;
}

/** Remove deleted rows from the current view without waiting for O2. */
function removeEntriesFromView(view: string, keys: Set<string>) {
  if (listingView !== view || !state.listing) return;
  state.listing.folders = state.listing.folders.filter(
    (folder) => !keys.has(`folder:${folder.id}`),
  );
  state.listing.files = state.listing.files.filter(
    (file) => !keys.has(fileKey(file)),
  );
  entriesCache.listing = null;
  if (atRoot()) {
    state.rootFolders = state.listing.folders;
  }
  renderListing();
  renderPlaces();
}

/** A listing must never leave the window on “Cargando…” forever. */
const LISTING_TIMEOUT_MS = 100_000;

function withTimeout<T>(promise: Promise<T>, message: string): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = window.setTimeout(() => reject(new Error(message)), LISTING_TIMEOUT_MS);
    promise.then(
      (value) => {
        window.clearTimeout(timer);
        resolve(value);
      },
      (error) => {
        window.clearTimeout(timer);
        reject(error);
      },
    );
  });
}

/** One `ls` per view at a time; rapid refreshes collapse into one follow-up. */
const listingsInFlight = new Set<string>();
const pendingListings = new Map<string, boolean>();

/** What a view shows: a folder or O2's groupings (`list_dir`), or a
 * search of the whole account. */
async function loadListing(crumb: Crumb, fresh: boolean): Promise<LogicalListing> {
  const view = crumb.virtual ?? "";
  if (view === "recent") {
    const files = await invoke<LogicalFile[]>("recent_account_files", { fresh });
    return { path: "/", folders: [], files, warnings: [], virtual_folders: [], stale: false };
  }
  if (!view.startsWith(SEARCH)) {
    return invoke<LogicalListing>("list_dir", {
      folderId: crumb.id,
      path: crumb.path,
      virtualPath: crumb.virtual ?? null,
      fresh,
    });
  }
  const result = await invoke<SearchResult>("search_account", { query: view.slice(SEARCH.length) });
  return {
    path: "/",
    folders: result.folders.map((folder) => ({ ...folder, files: 0, size: 0 })),
    files: result.files,
    warnings: result.truncated
      ? ["Hay más resultados de los que se muestran: afina la búsqueda con más letras."]
      : [],
    virtual_folders: [],
    stale: false,
  };
}

// ---------- Inicio ----------

interface HomeOverview {
  recent: LogicalFile[];
  kinds: { kind: "photos" | "videos" | "music" | "documents" | "other"; bytes: number; files: number }[];
  folders: { used: number; max: number; trash: number | null; at_least: boolean } | null;
}

const KIND_LABELS: Record<HomeOverview["kinds"][number]["kind"], [string, IconName]> = {
  photos: ["Fotos", "photo"],
  videos: ["Vídeos", "video"],
  music: ["Música", "music"],
  documents: ["Documentos", "file"],
  other: ["Otros", "archive"],
};

let home: HomeOverview | null = null;
let homeError: string | null = null;
let homeSeq = 0;

/** Load what Inicio shows: the overview, the space and the root's folders
 * (for the sidebar, as the root's listing would). */
async function refreshHome(fresh: boolean) {
  const seq = ++homeSeq;
  homeError = null;
  state.loading = !home;
  renderPathbar();
  renderPlaces();
  renderListing();
  renderHome();
  void refreshQuota();
  void invoke<LogicalListing>("list_dir", { folderId: null, path: "/", virtualPath: null, fresh })
    .then((listing) => {
      state.rootFolders = listing.folders;
      renderPlaces();
    })
    .catch(() => {});
  try {
    const overview = await withTimeout(
      invoke<HomeOverview>("home_overview", { fresh }),
      "O2 está tardando demasiado en listar la cuenta. Vuelve a intentarlo.",
    );
    if (seq !== homeSeq) return;
    home = overview;
  } catch (error) {
    if (seq !== homeSeq) return;
    homeError = String(error);
    reportError(error, 9000);
  } finally {
    if (seq === homeSeq) {
      state.loading = false;
      if (!state.session?.logged_in) void refreshSession(false);
      if (currentCrumb().virtual === "home") renderHome();
    }
  }
}

/** Inicio is loading with nothing to show yet: its shape, without data. */
function homeLoading(): boolean {
  return state.loading && !home && !homeError;
}

/** Grey bars where the data will go, `widths` in percent. */
function skeletonRow(widths: number[]): HTMLTableRowElement {
  const tr = document.createElement("tr");
  tr.className = "skeleton-row";
  tr.setAttribute("aria-hidden", "true");
  for (const width of widths) {
    const td = document.createElement("td");
    const bar = document.createElement("span");
    bar.className = "skeleton";
    bar.style.width = `${width}%`;
    td.appendChild(bar);
    tr.appendChild(td);
  }
  return tr;
}

function renderHome() {
  const loading = homeLoading();
  $("#home").classList.toggle("loading", loading);
  $("#home").setAttribute("aria-busy", String(loading));
  renderHomeSpace();
  $("#home-loading").classList.add("hidden");
  $("#folder-subtitle").textContent = loading ? "Leyendo la cuenta…" : "";

  const folders = home?.folders;
  // While loading the cards stay empty: they show a grey bar (CSS).
  $("#home-folders").textContent = folders
    ? `${folders.used.toLocaleString("es-ES")} de ${folders.max.toLocaleString("es-ES")}`
    : loading
      ? ""
      : "—";
  $("#home-folders-note").textContent = folders
    ? folders.trash
      ? `${folders.at_least ? "Al menos " : ""}${plural(folders.trash, "en la papelera", "en la papelera")}`
      : "O2 permite hasta 10.000"
    : "";

  const body = $("#home-recent");
  body.replaceChildren();
  for (const file of home?.recent ?? []) body.appendChild(homeRecentRow(file));
  if (loading) {
    for (const widths of [[70, 45, 50, 60], [55, 35, 40, 60], [80, 50, 45, 60], [60, 40, 55, 60], [65, 30, 40, 60]]) {
      body.appendChild(skeletonRow(widths));
    }
  }
  $("#home-recent-empty").classList.toggle("hidden", !home || home.recent.length > 0);
  if (homeError && !home) $("#home-recent-empty").textContent = homeError;

  const kinds = $("#home-kinds");
  kinds.replaceChildren();
  const total = (home?.kinds ?? []).reduce((sum, kind) => sum + kind.bytes, 0);
  if (loading) {
    for (const width of [70, 45, 30, 20]) {
      const li = document.createElement("li");
      li.className = "home-kind skeleton-kind";
      li.setAttribute("aria-hidden", "true");
      const name = document.createElement("span");
      name.className = "skeleton";
      name.style.width = `${width + 10}%`;
      const bar = document.createElement("span");
      bar.className = "skeleton skeleton-bar";
      bar.style.width = `${width}%`;
      li.append(name, bar);
      kinds.appendChild(li);
    }
  }
  for (const kind of home?.kinds ?? []) {
    const [label, glyph] = KIND_LABELS[kind.kind];
    const li = document.createElement("li");
    li.className = `home-kind kind-${kind.kind}`;
    const head = document.createElement("div");
    head.className = "home-kind-head";
    const name = document.createElement("span");
    name.className = "home-kind-name";
    name.append(icon(glyph, 16), label);
    const size = document.createElement("span");
    size.className = "home-kind-size";
    size.textContent = formatSize(kind.bytes);
    head.append(name, size);
    const bar = document.createElement("span");
    bar.className = "home-kind-bar";
    const fill = document.createElement("span");
    fill.style.width = `${total ? Math.max(1, (kind.bytes / total) * 100) : 0}%`;
    bar.appendChild(fill);
    const count = document.createElement("span");
    count.className = "home-kind-count";
    count.textContent = plural(kind.files, "archivo", "archivos");
    li.append(head, bar, count);
    kinds.appendChild(li);
  }
}

/** The space card: used of the quota, and the ring. */
function renderHomeSpace() {
  const quota = lastQuota;
  const loading = homeLoading();
  $("#home-space").textContent = quota ? formatSize(quota.used) : loading ? "" : "—";
  $("#home-space-note").textContent = quota && !quota.nolimit ? `de ${formatSize(quota.quota)}` : "";
  const percent = quota ? usedPercent(quota) : null;
  const ring = $("#home-ring");
  ring.style.setProperty("--used", `${percent ?? 0}`);
  ring.classList.toggle("hidden", percent == null);
  $("#home-ring-text").textContent = percent == null ? "" : formatPercent(percent);
  ring.setAttribute("aria-label", percent == null ? "" : `${formatPercent(percent)} usado`);
  $("#home-trash").textContent = quota
    ? quota.softdeleted
      ? formatSize(quota.softdeleted)
      : "Vacía"
    : loading
      ? ""
      : "—";
}

function homeRecentRow(file: LogicalFile): HTMLTableRowElement {
  const tr = document.createElement("tr");
  const nameCell = document.createElement("td");
  const wrap = document.createElement("div");
  wrap.className = "name-wrap";
  const glyph = document.createElement("span");
  glyph.className = `row-icon icon-${fileIcon(file.name)}`;
  glyph.appendChild(icon(file.chunked ? "parts" : fileIcon(file.name)));
  if (previewable(file)) {
    const id = file.normal_id!;
    void fileThumbnail(id).then((thumbnail) => showRowThumbnail(glyph, thumbnail, id));
  }
  const name = document.createElement("span");
  name.className = "name-text";
  name.textContent = file.name;
  name.title = file.name;
  wrap.append(glyph, name);
  nameCell.appendChild(wrap);
  const folder = document.createElement("td");
  folder.className = "muted home-folder";
  folder.textContent = file.folder_path === "/" ? "O2 Cloud" : lastSegment(file.folder_path ?? "/");
  folder.title = file.folder_path ?? "/";
  const size = document.createElement("td");
  size.className = "num muted";
  size.textContent = formatSize(file.size);
  const added = document.createElement("td");
  added.className = "muted";
  added.textContent = formatAgo(timeOf(file.added ?? null));
  added.title = formatDate(file.added ?? null);
  tr.append(nameCell, folder, size, added);
  // Opens the folder it is in.
  tr.addEventListener("dblclick", () => void openFolderPath(file.folder_path ?? "/"));
  tr.title = "Doble clic: abrir su carpeta";
  return tr;
}

/** Search the whole account for names with `text` (`o2cloud find`). */
function searchAccount(text: string) {
  const query = text.trim();
  if (query.length < 2) {
    toast("Escribe al menos 2 letras para buscar en toda la cuenta.", "error");
    return;
  }
  navigate([ROOT, { id: null, name: `Buscar «${query}»`, path: "/", virtual: `${SEARCH}${query}` }]);
}

/** List the current folder. `fresh` skips the backend's listing cache. */
async function refresh(options: { fresh?: boolean } = {}) {
  const crumb = currentCrumb();
  if (crumb.virtual === "home") {
    await refreshHome(options.fresh ?? false);
    return;
  }
  const view = crumbKey(crumb);
  if (listingsInFlight.has(view)) {
    // Back to a view whose listing is on its way: show that it's loading,
    // and use that listing when it comes (only a forced reload asks again).
    if (options.fresh) pendingListings.set(view, true);
    if (view !== listingView) state.listing = null;
    state.loading = true;
    renderPathbar();
    renderPlaces();
    renderListing();
    return;
  }
  ++refreshSeq;
  // A listing is only shown in the view it is for (fast clicks between
  // views leave several on their way).
  const stillHere = () => crumbKey(currentCrumb()) === view;

  // A folder created in this session is empty. Show it at once instead of
  // paying for another `ls` just to confirm what we already know. The marker
  // expires so an externally modified folder is not hidden for long.
  if (options.fresh && crumb.id != null) {
    knownEmptyFolders.delete(crumb.id);
  }
  const emptyUntil = crumb.id != null ? knownEmptyFolders.get(crumb.id) : undefined;
  if (emptyUntil != null && emptyUntil <= Date.now()) {
    knownEmptyFolders.delete(crumb.id!);
  }
  if (
    !options.fresh &&
    crumb.id != null &&
    !crumb.virtual &&
    (knownEmptyFolders.get(crumb.id) ?? 0) > Date.now()
  ) {
    state.listing = {
      path: crumb.path,
      folders: [],
      files: [],
      warnings: [],
      virtual_folders: [],
      stale: false,
    };
    listingView = view;
    state.loading = false;
    state.visibleLimit = PAGE;
    $("#table-wrap").scrollTop = 0;
    renderPathbar();
    renderPlaces();
    renderListing();
    return;
  }

  if (view !== listingView) {
    // Another folder: don't show the previous one's files meanwhile.
    state.listing = null;
    state.visibleLimit = PAGE;
    $("#table-wrap").scrollTop = 0;
  }
  listingsInFlight.add(view);
  state.loading = true;
  renderPathbar();
  renderPlaces();
  renderListing();
  try {
    const listing = await withTimeout(
      loadListing(crumb, options.fresh ?? false),
      "O2 está tardando demasiado en listar la carpeta. Vuelve a intentarlo.",
    );
    if (!stillHere()) return;
    state.listing = applyPendingMutations(view, listing);
    listingView = view;
    if (listing.path && listing.path !== crumb.path && listing.path !== "/") {
      crumb.path = listing.path;
    }
    if (atRoot()) state.rootFolders = listing.folders;
    // Forget selected rows that are gone.
    const keys = new Set(visibleEntries().map((entry) => entry.key));
    state.selected = new Set([...state.selected].filter((key) => keys.has(key)));
    renderWarnings();
    renderPlaces();
    // A cached listing can load without touching O2; check the session so
    // the badge and the login prompt stay accurate.
    if (!state.session?.logged_in) void refreshSession(false);
    if (options.fresh) void refreshQuota();
  } catch (error) {
    if (!stillHere()) return;
    reportError(error, 9000);
    if (listingView === view && state.listing) {
      // A failed refresh must not throw away the rows already on screen.
      state.listing = { ...state.listing, stale: false, error: String(error) };
    } else {
      state.listing = {
        path: crumb.path,
        folders: [],
        files: [],
        warnings: [],
        virtual_folders: [],
        stale: false,
        error: String(error),
      };
      listingView = view;
    }
    renderWarnings();
  } finally {
    listingsInFlight.delete(view);
    const pending = pendingListings.get(view);
    if (pending !== undefined) {
      pendingListings.delete(view);
      if (crumbKey(currentCrumb()) === view) void refresh({ fresh: pending });
    }
    if (stillHere()) {
      state.loading = false;
      renderListing();
    }
  }
}

/** Check the O2 session. Close the login window if it's active; open it if not, unless `prompt` is false. */
async function refreshSession(prompt = true) {
  try {
    state.session = await invoke<SessionStatus>("get_session_status");
  } catch (error) {
    state.session = {
      logged_in: false,
      raw: String(error),
      phone: null,
      since: null,
      session: null,
      renews_silently: false,
      storage: null,
    };
  }
  renderSession();
  if (state.session.logged_in) {
    hideLoginModal();
  } else if (prompt) {
    showLoginModal();
    setLoginStatus("Inicia sesión para acceder a tus archivos.");
  }
}

// ---------- Actions ----------

function reportUploadSummary(summary: UploadSummary) {
  const conflicts = summary.conflicts?.length ?? 0;
  const leftOut = summary.left_out ?? 0;
  const skipped =
    (summary.skipped
      ? ` ${summary.skipped} ya estaba${summary.skipped === 1 ? "" : "n"} en O2.`
      : "") +
    (leftOut
      ? ` ${leftOut} omitido${leftOut === 1 ? "" : "s"}: O2 no acepta temporales .tmp ni metadatos de FrontPage (_vti_cnf).`
      : "") +
    (conflicts ? ` ${conflicts} con otra versión en O2: elige qué hacer.` : "");
  if (summary.failed.length) {
    toast(
      `Subidos ${summary.uploaded}. Fallaron ${summary.failed.length}.${skipped} ${summary.failed[0]}`,
      "error",
      10000,
    );
    console.error(summary.failed);
  } else {
    toast(
      `Subidos ${summary.uploaded} archivo${summary.uploaded === 1 ? "" : "s"}.${skipped} O2 puede tardar unos segundos en mostrarlos.`,
      "success",
    );
  }
  if (summary.library_warning) {
    toast(summary.library_warning, "error", 12000);
  }
}

/** Add these local files and folders to the upload queue, to `target` or
 * the folder shown. */
async function uploadPaths(
  paths: string[],
  knownHashes?: (string | null)[],
  onConflict?: "overwrite",
  target?: Crumb,
) {
  if (!paths.length) return;
  if (!state.session?.logged_in) {
    showLoginModal();
    return;
  }
  const crumb = target ?? currentCrumb();
  if (crumb.id != null) knownEmptyFolders.delete(crumb.id);
  await addJobs(
    paths.map((path, index) => ({
      spec: {
        kind: "upload_path" as const,
        path,
        folder_id: crumb.id,
        folder_path: crumb.path,
        on_conflict: onConflict ?? null,
        known_sha256: knownHashes?.[index] ?? null,
      },
      name: path.split(/[\\/]/).pop() || path,
    })),
    crumbKey(crumb),
  );
}

/** Whether an upload's error is O2 refusing a file for what's in it, or for
 * an extension that isn't what it is: what `o2cloud fix` may repair. */
function refusedForContent(error: string): boolean {
  return /MED-1000|MED-1050|O2 no acepta|O2 no lo acepta|O2 no ha podido leer|perfil de color/.test(error);
}

/** «Reparar…» on a failed upload: what `fix` finds in its file or folder,
 * repaired on the disk if the user says so, then uploaded again (with its
 * new name, if a file chosen on its own was renamed). */
async function repairJob(job: QueueJob) {
  if (job.spec.kind !== "upload_path") return;
  const spec = job.spec;
  let problems: LocalProblem[];
  try {
    problems = await invoke<LocalProblem[]>("check_local_files", { paths: [spec.path], apply: false });
  } catch (error) {
    reportError(error);
    return;
  }
  const repairable = problems.filter((p) => canRepair(p, [spec.path]));
  if (!repairable.length) {
    await message(
      problems.length
        ? describeLocalProblems(problems, [spec.path])
        : "No hay nada que se pueda reparar: la extensión es la correcta y el perfil de color se lee bien. O2 lo rechaza por otra causa (vacío, dañado o incompleto).",
      { title: "Reparar", kind: "info" },
    );
    return;
  }
  const choice = await message(
    `${describeLocalProblems(problems, [spec.path])}\n\n«Reparar y reintentar» cambia esos archivos en tu disco (renombra o corrige el perfil de color, sin tocar su contenido ni su fecha) y vuelve a subir.`,
    { title: "Reparar", kind: "warning", buttons: { ok: "Reparar y reintentar", cancel: "Cancelar" } },
  );
  if (!(choice === "Ok" || choice === "Reparar y reintentar")) return;
  try {
    const done = await invoke<LocalProblem[]>("check_local_files", { paths: [spec.path], apply: true });
    const fixed = done.filter((p) => p.fixed);
    const failed = done.filter((p) => p.error);
    toast(
      `Reparados ${fixed.length} de ${repairable.length}.` +
        (failed.length ? ` No se pudo con ${failed.length}: ${baseName(failed[0].path)}: ${failed[0].error}` : ""),
      failed.length ? "error" : "success",
      10000,
    );
    const renamed = fixed.find((p) => p.path === spec.path && p.rename_to)?.rename_to;
    if (renamed) {
      // The job's file has another name now: a new job for it.
      await invoke("queue_remove", { id: job.id });
      await addJobs([{ spec: { ...spec, path: renamed }, name: baseName(renamed) }]);
    } else {
      retryJobs([job.id]);
    }
  } catch (error) {
    reportError(error);
  }
}

/** A local file `o2cloud fix` finds O2 would refuse or rename. */
interface LocalProblem {
  path: string;
  problem: "extension" | "mislabelled" | "damaged" | "name" | string;
  fixed: boolean;
  rename_to: string | null;
  named_as: string | null;
  is: string | null;
  error: string | null;
}

/** The last step of a path, for messages. */
function baseName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() || path;
}

/** Whether `fix --apply` can repair it: not a damaged colour profile, and
 * not the name of a file or folder chosen itself (`fix` never renames what
 * it's given). */
function canRepair(problem: LocalProblem, chosen: string[]): boolean {
  return problem.problem !== "damaged" && !(problem.problem === "name" && chosen.includes(problem.path));
}

/** What `fix` found, said in Spanish: one line per kind, with an example. */
function describeLocalProblems(problems: LocalProblem[], chosen: string[] = []): string {
  const manual = problems.filter((p) => p.problem === "name" && chosen.includes(p.path));
  problems = problems.filter((p) => !manual.includes(p));
  const of = (kind: string) => problems.filter((p) => p.problem === kind);
  const lines: string[] = [];
  const extension = of("extension");
  if (extension.length) {
    const e = extension[0];
    lines.push(
      `• ${plural(extension.length, "archivo", "archivos")} con la extensión equivocada (p. ej. ${baseName(e.path)} es ${e.is ?? "otra cosa"}${e.rename_to ? `: pasaría a ${baseName(e.rename_to)}` : ""}). O2 puede rechazarlos.`,
    );
  }
  const mislabelled = of("mislabelled");
  if (mislabelled.length) {
    lines.push(
      `• ${plural(mislabelled.length, "JPEG", "JPEG")} con un perfil de color que O2 no lee (MED-1000; p. ej. ${baseName(mislabelled[0].path)}). Se corrige el perfil sin tocar la imagen.`,
    );
  }
  const name = of("name");
  if (name.length) {
    lines.push(
      `• ${plural(name.length, "nombre", "nombres")} que O2 cambia (comillas alrededor, un punto al final; p. ej. ${baseName(name[0].path)}): no los volvería a encontrar y los subiría cada vez.`,
    );
  }
  const damaged = of("damaged");
  if (damaged.length) {
    lines.push(
      `• ${plural(damaged.length, "JPEG", "JPEG")} con el perfil de color dañado (p. ej. ${baseName(damaged[0].path)}): no se puede reparar sin riesgo; guárdalos de nuevo desde un editor de fotos. O2 los rechazará.`,
    );
  }
  for (const p of manual) {
    lines.push(
      `• ${baseName(p.path)}: O2 lo guardaría con otro nombre${p.rename_to ? `; renómbralo tú a ${baseName(p.rename_to)}` : ""} (lo que eliges no se renombra solo).`,
    );
  }
  return lines.join("\n");
}

/** Before an upload, look for what O2 would refuse or rename (`o2cloud
 * fix`, which only reads) and offer to repair it on the disk: the user's
 * choice (2026-12-03), nothing changes without it. The paths to upload,
 * with any renamed one's new name, or null to upload nothing. */
async function offerLocalRepairs(paths: string[]): Promise<string[] | null> {
  const checkId = queueOperation("library", "Comprobando qué rechazará O2", "Leyendo los archivos…", false);
  let problems: LocalProblem[];
  try {
    problems = await invoke<LocalProblem[]>("check_local_files", { paths, apply: false });
    finishOperation(checkId, problems.length ? `${problems.length} por reparar` : "Nada que reparar");
  } catch (error) {
    // The upload goes as before; O2 says what it refuses.
    finishOperation(checkId, "No se pudo comprobar", true);
    console.error(error);
    return paths;
  }
  const repairable = problems.filter((p) => canRepair(p, paths));
  if (!problems.length) return paths;
  const text =
    `En lo que vas a subir hay archivos que O2 rechazará o guardará con otro nombre:\n\n${describeLocalProblems(problems, paths)}` +
    (repairable.length
      ? "\n\n«Reparar y subir» cambia esos archivos en tu disco (renombra o corrige el perfil de color, sin tocar su contenido ni su fecha) y luego sube."
      : "");
  const choice = repairable.length
    ? await message(text, {
        title: "Antes de subir",
        kind: "warning",
        buttons: { yes: "Reparar y subir", no: "Subir sin reparar", cancel: "Cancelar" },
      })
    : await message(text, {
        title: "Antes de subir",
        kind: "warning",
        buttons: { ok: "Subir igualmente", cancel: "Cancelar" },
      });
  if (choice === "Cancel" || choice === "Cancelar") return null;
  if (!(choice === "Yes" || choice === "Reparar y subir")) return paths;
  try {
    const done = await invoke<LocalProblem[]>("check_local_files", { paths, apply: true });
    const fixed = done.filter((p) => p.fixed);
    const failed = done.filter((p) => p.error);
    toast(
      `Reparados ${fixed.length} de ${repairable.length}.` +
        (failed.length ? ` No se pudo con ${failed.length}: ${baseName(failed[0].path)}: ${failed[0].error}` : ""),
      failed.length ? "error" : "success",
      10000,
    );
    // A file chosen on its own may now have another name.
    const renamed = new Map(fixed.filter((p) => p.rename_to).map((p) => [p.path, p.rename_to as string]));
    return paths.map((path) => renamed.get(path) ?? path);
  } catch (error) {
    reportError(error);
    return null;
  }
}

/**
 * Hash local photos/videos and ask about files already anywhere in O2 before
 * opening the upload queue. Folders are checked by the normal target-folder
 * rule only.
 */
async function prepareUploadPaths(paths: string[]) {
  if (!paths.length) return;
  if (!state.session?.logged_in) {
    showLoginModal();
    return;
  }
  const repaired = await offerLocalRepairs(paths);
  if (!repaired) return;
  paths = repaired;
  const crumb = currentCrumb();
  // The check hashes files before the upload queue starts, which can take a
  // while on a slow disk. Show it as an operation with live progress instead
  // of a toast that disappears.
  const checkId = queueOperation(
    "library",
    "Comprobando duplicados",
    "Buscando en O2…",
    true,
  );
  let checks: PathCheck[] | null = null;
  try {
    checks = await invoke<PathCheck[]>("library_check_paths", {
      paths,
      folderId: crumb.id,
      folderPath: crumb.path,
      progressId: checkId,
    });
    finishOperation(checkId, "Comprobación terminada");
  } catch (error) {
    finishOperation(checkId, "No se pudo comprobar", true);
    console.error(error);
  }
  if (!checks || checks.length !== paths.length) {
    await uploadPaths(paths, undefined, undefined, crumb);
    return;
  }

  const duplicateIndexes = new Set<number>();
  const duplicates: ConflictItem[] = [];
  checks.forEach((check, index) => {
    if (check.is_file && check.copies.length && !check.in_target) {
      duplicateIndexes.add(index);
      duplicates.push({
        id: String(index),
        name: check.path.split(/[\\/]/).pop() || check.path,
        copies: check.copies,
      });
    }
  });

  let uploadDuplicates = new Set<string>();
  if (duplicates.length) {
    const choice = await askLibraryConflict(
      duplicates,
      crumb.virtual ? "/" : crumb.path,
      paths.length - duplicates.length,
    );
    if (choice.kind === "cancel") return;
    uploadDuplicates = choice.upload;
  }

  const remaining: string[] = [];
  const hashes: (string | null)[] = [];
  let onlyFiles = true;
  paths.forEach((path, index) => {
    if (duplicateIndexes.has(index) && !uploadDuplicates.has(String(index))) return;
    remaining.push(path);
    hashes.push(checks?.[index]?.sha256 ?? null);
    if (!checks?.[index]?.is_file) onlyFiles = false;
  });
  if (!remaining.length) {
    toast("No hay nada que subir: ya estaba todo en O2.", "success");
    return;
  }
  // The transfers button then counts only what goes up: say so, with
  // what was left out.
  const skipped = duplicates.length - uploadDuplicates.size;
  if (skipped) {
    toast(
      (onlyFiles
        ? plural(remaining.length, "archivo", "archivos")
        : plural(remaining.length, "elemento", "elementos")) +
        " a la cola; " +
        `${plural(skipped, "saltado porque ya estaba", "saltados porque ya estaban")} en O2.`,
      "info",
      8000,
    );
  }
  await uploadPaths(remaining, hashes, undefined, crumb);
}

async function chooseFiles(folder: boolean) {
  const selected = await open({
    multiple: true,
    directory: folder,
    title: folder ? "Elige carpetas para subir" : "Elige archivos para subir",
  });
  if (!selected) return;
  const paths = Array.isArray(selected) ? selected : [selected];
  await prepareUploadPaths(paths);
}

/** What «Sincronizar carpeta» would do (the CLI's dry run). */
interface SyncPlan {
  upload: number;
  update: number;
  resume: number;
  unchanged: number;
  older: number;
  new_folders: number;
  delete_files: number;
  delete_folders: number;
  delete_items: number;
  delete_examples: string[];
  beyond_limits: number;
  /** Extra identical copies of a file that `--delete` also trashes. */
  duplicates: number;
  /** Why `--delete` can't be used here, if it can't (the CLI's words). */
  delete_refused: string | null;
  warnings: string[];
}

/** «Sincronizar carpeta…»: a local folder into the folder shown, as the
 * CLI's `upload-dir --update` does it (the user's choice, 2026-12-03): new
 * and changed files go up, the old copies to O2's trash; and, if the user
 * says so after seeing the list, what the disk no longer has goes to the
 * trash too (`--delete`, at most what was shown). A dry run first. */
async function chooseSyncFolder() {
  if (!state.session?.logged_in) {
    showLoginModal();
    return;
  }
  const crumb = currentCrumb();
  if (crumb.virtual) {
    toast("Abre la carpeta de O2 en la que sincronizar (o la raíz).", "info");
    return;
  }
  const selected = await open({ directory: true, multiple: false, title: "Elige la carpeta que sincronizar" });
  if (!selected || Array.isArray(selected)) return;
  const repaired = await offerLocalRepairs([selected]);
  if (!repaired) return;
  const path = repaired[0];
  const name = baseName(path);
  const where = crumb.path === "/" ? "O2 Cloud" : crumb.path;
  const target = joinPath(crumb.path, name);
  const checkId = queueOperation("cli", `Sincronizar ${name}`, "Comparando con O2 (ensayo: no cambia nada)…", true);
  let plan: SyncPlan;
  try {
    plan = await invoke<SyncPlan>("sync_plan", { path, folderId: crumb.id, delete: true });
    finishOperation(checkId, "Comparada");
  } catch (error) {
    finishOperation(checkId, String(error), true);
    reportError(error);
    return;
  }
  const deletions = plan.delete_items;
  const toSend = plan.upload + plan.update + plan.resume;
  if (plan.delete_refused && !toSend) {
    toast(`«${name}» ya está al día en ${target}.`, "success");
    return;
  }
  if (!toSend && !deletions) {
    toast(`«${name}» ya está al día en ${target}.`, "success");
    return;
  }
  const lines = [
    `Sincronizar «${name}» con ${target}:`,
    "",
    `• ${plural(plan.upload, "archivo nuevo", "archivos nuevos")} que subir${plan.new_folders ? ` (${plural(plan.new_folders, "carpeta nueva", "carpetas nuevas")})` : ""}.`,
  ];
  if (plan.update) {
    lines.push(`• ${plural(plan.update, "archivo cambiado", "archivos cambiados")} que actualizar: la versión de O2 va a la papelera.`);
  }
  if (plan.resume) lines.push(`• ${plural(plan.resume, "archivo", "archivos")} a medias que terminar.`);
  if (plan.unchanged) lines.push(`• ${plural(plan.unchanged, "archivo igual", "archivos iguales")}: no se tocan.`);
  if (plan.older) lines.push(`• ${plural(plan.older, "archivo más nuevo", "archivos más nuevos")} en O2 que en el disco: no se tocan.`);
  if (plan.beyond_limits) lines.push(`• ${plural(plan.beyond_limits, "archivo", "archivos")} por encima de los límites de O2: no se suben.`);
  if (deletions) {
    const examples = plan.delete_examples.join(", ");
    lines.push(
      "",
      `Y en O2 hay ${plural(plan.delete_files, "archivo", "archivos")} y ${plural(plan.delete_folders, "carpeta", "carpetas")} que ya no están en el disco (p. ej. ${examples}). «Sincronizar y quitar lo borrado» los manda a la papelera de O2 (60 días); «Sincronizar sin quitar nada» los deja.`,
    );
    if (plan.duplicates) {
      lines.push(
        `Con eso también irían a la papelera ${plural(plan.duplicates, "copia repetida", "copias repetidas")} (iguales) de archivos que están más de una vez con su nombre.`,
      );
    }
    if (plan.warnings.some((w) => w.includes("more than half"))) {
      lines.push("Ojo: es más de la mitad de lo que hay en esa carpeta de O2. ¿Seguro que es la carpeta correcta?");
    }
  }
  if (plan.delete_refused) {
    lines.push("", `No se puede quitar de O2 lo que ya no esté en el disco: ${plan.delete_refused}`);
  }
  lines.push("", "Se añade a la cola de transferencias.");
  const choice = deletions
    ? await message(lines.join("\n"), {
        title: "Sincronizar carpeta",
        kind: "warning",
        buttons: { yes: "Sincronizar y quitar lo borrado", no: "Sincronizar sin quitar nada", cancel: "Cancelar" },
      })
    : await message(lines.join("\n"), {
        title: "Sincronizar carpeta",
        kind: "info",
        buttons: { ok: "Sincronizar", cancel: "Cancelar" },
      });
  if (choice === "Cancel" || choice === "Cancelar") return;
  const withDelete = deletions > 0 && (choice === "Yes" || choice === "Sincronizar y quitar lo borrado");
  if (!toSend && !withDelete) return;
  await addJobs(
    [
      {
        spec: {
          kind: "upload_path" as const,
          path,
          folder_id: crumb.id,
          folder_path: crumb.path,
          sync: { delete: withDelete, delete_max: withDelete ? deletions : null },
        },
        name,
      },
    ],
    crumbKey(crumb),
  );
  toast(`«${name}» se sincronizará con ${where}.`, "info");
}

/** Choose local folders and send each as one .zip to the folder shown. */
async function chooseZipFolders() {
  const selected = await open({
    multiple: true,
    directory: true,
    title: "Elige carpetas para subir como .zip",
  });
  if (!selected) return;
  await uploadZips(Array.isArray(selected) ? selected : [selected]);
}

/** Add these local folders to the upload queue, each to go as one .zip
 * into `target` or the folder shown. A .zip takes no folders from O2's
 * limit of about 10,000; the CLI makes it on the Mac's disk first. */
async function uploadZips(paths: string[], onConflict?: "overwrite", target?: Crumb) {
  if (!paths.length) return;
  if (!state.session?.logged_in) {
    showLoginModal();
    return;
  }
  const crumb = target ?? currentCrumb();
  await addJobs(
    paths.map((path) => ({
      spec: {
        kind: "upload_path" as const,
        path,
        folder_id: crumb.id,
        folder_path: crumb.path,
        on_conflict: onConflict ?? null,
        zip: true,
      },
      name: `${path.split(/[\\/]/).filter(Boolean).pop() || path}.zip`,
    })),
    crumbKey(crumb),
  );
}

// ---------- Photos (macOS) ----------

function photoDateMs(value: string, endOfDay: boolean): number | null {
  if (!value) return null;
  const date = new Date(`${value}T${endOfDay ? "23:59:59.999" : "00:00:00"}`);
  return Number.isNaN(date.getTime()) ? null : date.getTime();
}

function photoIsoDate(date: Date): string {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

/** Default range for the date filter: from one month ago through today. */
function photoDefaultDateRange(): { start: string; end: string } {
  const end = new Date();
  const start = new Date(end.getFullYear(), end.getMonth() - 1, end.getDate());
  if (start.getDate() !== end.getDate()) {
    // The previous month is shorter, so clamp to its last day.
    start.setDate(0);
  }
  return { start: photoIsoDate(start), end: photoIsoDate(end) };
}

function photoListArgs(offset: number) {
  return {
    mediaType: state.photos.mediaType,
    minSize: 0,
    albumId: state.photos.albumId || null,
    favoritesOnly: state.photos.favoritesOnly,
    startMs: state.photos.dateFilter ? photoDateMs(state.photos.startDate, false) : null,
    endMs: state.photos.dateFilter ? photoDateMs(state.photos.endDate, true) : null,
    offset,
    limit: PHOTO_PAGE,
  };
}

function photoNoun(): { one: string; many: string } {
  if (state.photos.mediaType === "photo") return { one: "foto", many: "fotos" };
  if (state.photos.mediaType === "all") return { one: "elemento", many: "elementos" };
  return { one: "vídeo", many: "vídeos" };
}

function formatClipDuration(seconds: number): string {
  const total = Math.max(0, Math.round(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = total % 60;
  const mm = String(minutes).padStart(2, "0");
  const ss = String(rest).padStart(2, "0");
  return hours ? `${hours}:${mm}:${ss}` : `${minutes}:${ss}`;
}

function photoKey(asset: PhotoAsset): string {
  return `${asset.name}\u0000${asset.size}`;
}

/** Names and sizes already complete in the folder being browsed (chunks included). */
function existingPhotoKeys(): Set<string> {
  return new Set(
    (state.listing?.files ?? [])
      .filter((file) => !file.incomplete)
      .map((file) => `${file.name}\u0000${file.size}`),
  );
}

function photoIsHere(asset: PhotoAsset, existing: Set<string>): boolean {
  return asset.size > 0 && existing.has(photoKey(asset));
}

function photoMatch(asset: PhotoAsset): PhotoLibraryMatch | undefined {
  return state.photos.matches.get(asset.id);
}

function photoInTarget(asset: PhotoAsset, existing: Set<string>): boolean {
  return photoIsHere(asset, existing) || photoMatch(asset)?.in_target === true;
}

function visiblePhotos(existing: Set<string>): PhotoAsset[] {
  const needle = state.photos.filter.trim().toLowerCase();
  return state.photos.assets.filter((asset) => {
    if (needle && !asset.name.toLowerCase().includes(needle)) return false;
    if (state.photos.onlyLarge && asset.size < LARGE_FILE) return false;
    if (
      state.photos.hideExisting &&
      (photoInTarget(asset, existing) || (photoMatch(asset)?.copies.length ?? 0) > 0)
    ) {
      return false;
    }
    return true;
  });
}

function updatePhotosSelection() {
  const selected = state.photos.assets.filter((asset) => state.photos.selected.has(asset.id));
  const bytes = selected.reduce((sum, asset) => sum + asset.size, 0);
  $("#photos-selection").textContent = selected.length
    ? `${plural(selected.length, "seleccionado", "seleccionados")} · ${formatSize(bytes)}`
    : "Ninguno seleccionado";
  // Checking the shared library can take a while; it must not block choosing
  // an upload. `uploadPhotos` waits for the check before looking for
  // duplicates in other folders.
  ($("#photos-upload") as HTMLButtonElement).disabled =
    !selected.length || state.photos.loading || state.photos.uploading;
}

const photoThumbnails = new Map<string, string>();
let photoThumbnailObserver: IntersectionObserver | null = null;

async function loadPhotoThumbnail(assetId: string, image: HTMLImageElement) {
  const show = (source: string) => {
    image.src = source;
    image.classList.add("loaded");
    image
      .closest(".photos-row")
      ?.querySelector<HTMLElement>(".photos-icon")
      ?.classList.add("hidden");
  };
  const cached = photoThumbnails.get(assetId);
  if (cached) {
    show(cached);
    return;
  }
  try {
    const thumbnail = await invoke<PhotoThumbnail>("photos_thumbnail", {
      assetId,
      size: 64,
    });
    const source = `data:image/jpeg;base64,${thumbnail.data}`;
    photoThumbnails.set(assetId, source);
    show(source);
  } catch {
    image.remove();
  }
}

function observePhotoThumbnail(assetId: string, image: HTMLImageElement) {
  if (!photoThumbnailObserver) {
    photoThumbnailObserver = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          const target = entry.target as HTMLImageElement;
          photoThumbnailObserver?.unobserve(target);
          void loadPhotoThumbnail(target.dataset.assetId ?? "", target);
        }
      },
      { root: $("#photos-list") },
    );
  }
  image.dataset.assetId = assetId;
  photoThumbnailObserver.observe(image);
}

function createPhotoRow(
  asset: PhotoAsset,
  here: boolean,
  match?: PhotoLibraryMatch,
): HTMLLabelElement {
  const row = document.createElement("label");
  row.className = "photos-row";
  const copyPaths = [...new Set((match?.copies ?? []).map((copy) => copy.folder_path))];
  row.title = copyPaths.length ? `${asset.name} — ${copyPaths.join(", ")}` : asset.name;

  const check = document.createElement("input");
  check.type = "checkbox";
  check.checked = state.photos.selected.has(asset.id);
  check.addEventListener("change", () => {
    if (check.checked) state.photos.selected.add(asset.id);
    else state.photos.selected.delete(asset.id);
    updatePhotosSelection();
  });

  const thumbnail = document.createElement("img");
  thumbnail.className = "photos-thumb";
  thumbnail.alt = "";

  const glyph = document.createElement("span");
  glyph.className = "photos-icon";
  glyph.appendChild(icon(asset.media_type === "video" ? "video" : "photo", 16));

  const name = document.createElement("span");
  name.className = "photos-name";
  name.textContent = asset.name;

  const meta = document.createElement("span");
  meta.className = "photos-meta";
  const details: string[] = [];
  if (asset.date) details.push(formatDate(asset.date));
  if (asset.media_type === "video" && asset.duration > 0) {
    details.push(formatClipDuration(asset.duration));
  }
  meta.textContent = details.join(" · ");

  const size = document.createElement("span");
  size.className = "photos-size";
  size.textContent = asset.size ? formatSize(asset.size) : "—";

  const badge = document.createElement("span");
  badge.className = "photos-badge";
  if (here) {
    badge.textContent = "Ya aquí";
  } else if (match?.copies.length) {
    badge.textContent = "Ya en O2";
    badge.classList.add("elsewhere");
  } else {
    badge.classList.add("hidden");
  }
  badge.title = copyPaths.join("\n");

  row.append(check, thumbnail, glyph, name, meta, size, badge);
  if (photoThumbnails.has(asset.id)) void loadPhotoThumbnail(asset.id, thumbnail);
  else observePhotoThumbnail(asset.id, thumbnail);
  return row;
}

function renderPhotos() {
  const existing = existingPhotoKeys();
  const visible = visiblePhotos(existing);
  const noun = photoNoun();
  const totalBytes = visible.reduce((sum, asset) => sum + asset.size, 0);
  const onO2 = visible.filter(
    (asset) => photoInTarget(asset, existing) || (photoMatch(asset)?.copies.length ?? 0) > 0,
  ).length;

  $("#photos-loading").classList.toggle("hidden", !state.photos.loading);
  $("#photos-empty").classList.toggle("hidden", state.photos.loading || visible.length > 0);

  const library = state.photos.syncingLibrary
    ? " · sincronizando biblioteca…"
    : state.libraryStats
      ? ` · biblioteca: ${plural(state.libraryStats.files, "archivo", "archivos")}`
      : "";
  $("#photos-summary").textContent = state.photos.loading
    ? "Leyendo Fotos…"
    : `${plural(visible.length, noun.one, noun.many)} · ${formatSize(totalBytes)}${
        onO2 ? ` · ${onO2} ya en O2` : ""
      }${state.photos.truncated ? ` · ${state.photos.assets.length} de ${state.photos.total}` : ""}${library}`;

  const shown = visible.slice(0, state.photos.visibleLimit);
  $("#photos-list").replaceChildren(
    ...shown.map((asset) =>
      createPhotoRow(asset, photoInTarget(asset, existing), photoMatch(asset)),
    ),
  );
  $("#photos-more-wrap").classList.toggle(
    "hidden",
    !state.photos.truncated && visible.length <= shown.length,
  );
  $("#photos-dates-clear").classList.toggle("hidden", !state.photos.dateFilter);
  const pending = visible.filter(
    (asset) => !photoInTarget(asset, existing) && !(photoMatch(asset)?.copies.length ?? 0),
  ).length;
  ($("#photos-select-pending") as HTMLButtonElement).disabled =
    pending === 0 || state.photos.syncingLibrary;
  ($("#photos-select-all") as HTMLButtonElement).disabled = visible.length === 0;
  ($("#photos-select-none") as HTMLButtonElement).disabled = state.photos.selected.size === 0;
  updatePhotosSelection();

  if (!state.photos.loading && visible.length === 0) {
    $("#photos-empty-title").textContent =
      state.photos.assets.length === 0
        ? "No hay elementos en Fotos."
        : "No hay elementos que coincidan con el filtro.";
  }
}

function hidePhotos() {
  $("#photos-modal").classList.add("hidden");
}

interface ConflictItem {
  id: string;
  name: string;
  copies: LibraryCopy[];
}

type ConflictChoice =
  | { kind: "cancel" }
  | { kind: "continue"; upload: Set<string> };

let conflictResolve: ((choice: ConflictChoice) => void) | null = null;

/** A conflict dialog's checkboxes (not «Marcar todos»). */
function conflictBoxes(listId: string, checkedOnly = false): HTMLInputElement[] {
  return [
    ...$(listId).querySelectorAll<HTMLInputElement>(
      checkedOnly ? 'input[type="checkbox"]:checked' : 'input[type="checkbox"]',
    ),
  ];
}

/**
 * Keep a conflict dialog's buttons in step with its checkboxes: with none
 * ticked the main button skips them all, with some it does `act` with those
 * (and skips the rest); «Marcar todos» shows whether all, some or none are.
 */
function syncConflictDialog(prefix: "library" | "upload", skip: [string, string], act: string) {
  const boxes = conflictBoxes(`#${prefix}-conflict-list`);
  const ticked = boxes.filter((box) => box.checked).length;
  const all = $(`#${prefix}-conflict-all`) as HTMLInputElement;
  all.checked = ticked > 0 && ticked === boxes.length;
  all.indeterminate = ticked > 0 && ticked < boxes.length;
  all.parentElement?.classList.toggle("hidden", boxes.length < 2);
  $(`#${prefix}-conflict-continue`).textContent = !ticked
    ? skip[boxes.length === 1 ? 0 : 1]
    : `${act} ${ticked === 1 ? "el marcado" : `los ${ticked.toLocaleString("es-ES")} marcados`}`;
}

function syncLibraryConflict() {
  syncConflictDialog("library", ["Saltar", "Saltar todos"], "Subir");
}

function syncUploadConflicts() {
  syncConflictDialog("upload", ["Ignorar", "Ignorar todos"], "Sobrescribir");
}

/** Ask, file by file, which duplicates to upload again. `others`: how many
 * of the chosen go to the queue in any case. */
function askLibraryConflict(
  items: ConflictItem[],
  destination: string,
  others = 0,
): Promise<ConflictChoice> {
  if (conflictResolve) conflictResolve({ kind: "cancel" });
  const where = destination === "/" ? "la raíz de O2 Cloud" : destination;
  const rest = others
    ? ` ${others === 1 ? "El otro elemento va" : `Los otros ${others.toLocaleString("es-ES")} van`} a la cola igualmente.`
    : "";
  $("#library-conflict-text").textContent =
    (items.length === 1
      ? `«${items[0].name}» ya está en O2 en otra carpeta. Sáltalo o sube otra copia a ${where}.`
      : `${items.length.toLocaleString("es-ES")} archivos ya están en O2 en otras carpetas. Sáltalos, súbelos todos de nuevo a ${where} o marca solo los que quieras subir.`) +
    rest;
  $("#library-conflict-upload").textContent = items.length === 1 ? "Subir otra copia" : "Subir todos";

  const list = $("#library-conflict-list");
  list.replaceChildren();
  for (const item of items) {
    const row = document.createElement("label");
    row.className = "conflict-item";

    const check = document.createElement("input");
    check.type = "checkbox";
    check.dataset.id = item.id;
    check.checked = false;

    const copy = document.createElement("div");
    copy.className = "conflict-copy";
    const name = document.createElement("strong");
    name.textContent = item.name;
    const paths = document.createElement("span");
    paths.textContent = [...new Set(item.copies.map((item) => item.folder_path))].join(", ");
    copy.append(name, paths);

    row.append(check, copy);
    list.appendChild(row);
  }
  syncLibraryConflict();

  $("#library-conflict-modal").classList.remove("hidden");
  return new Promise((resolve) => {
    conflictResolve = resolve;
  });
}

let uploadConflictResolve: ((overwrite: string[]) => void) | null = null;

/**
 * Ask which files to overwrite, of those O2 already has with the same name and
 * another size. Resolves with their local paths (none: all skipped).
 */
function askUploadConflicts(conflicts: UploadConflict[], destination: string): Promise<string[]> {
  if (uploadConflictResolve) uploadConflictResolve([]);
  const where = destination === "/" ? "la raíz de O2 Cloud" : destination;
  $("#upload-conflict-text").textContent =
    conflicts.length === 1
      ? `«${conflicts[0].name}» ya está en ${where} con otro tamaño. Ignóralo o sobrescríbelo (la versión de O2 irá a la papelera).`
      : `${conflicts.length.toLocaleString("es-ES")} archivos ya están en ${where} con otro tamaño. Ignóralos, sobrescríbelos todos (las versiones de O2 irán a la papelera) o marca solo los que quieras sobrescribir.`;
  $("#upload-conflict-overwrite").textContent = conflicts.length === 1 ? "Sobrescribir" : "Sobrescribir todos";
  const list = $("#upload-conflict-list");
  list.replaceChildren();
  for (const conflict of conflicts) {
    const row = document.createElement("label");
    row.className = "conflict-item";
    const check = document.createElement("input");
    check.type = "checkbox";
    check.dataset.local = conflict.local;
    check.checked = false;
    const copy = document.createElement("div");
    copy.className = "conflict-copy";
    const name = document.createElement("strong");
    name.textContent = conflict.name;
    const sizes = document.createElement("span");
    sizes.textContent =
      `Aquí: ${formatSize(conflict.size)}, ${formatDate(conflict.modified ?? null)} · ` +
      `En O2: ${formatSize(conflict.cloud.size)}, ${formatDate(conflict.cloud.modified ?? null)}`;
    copy.append(name, sizes);
    row.append(check, copy);
    list.appendChild(row);
  }
  syncUploadConflicts();
  $("#upload-conflict-modal").classList.remove("hidden");
  return new Promise((resolve) => {
    uploadConflictResolve = resolve;
  });
}

/** Close the «Otra versión en O2» dialog overwriting all, or those ticked
 * (none: all ignored). */
function finishUploadConflicts(all = false) {
  const overwrite = conflictBoxes("#upload-conflict-list", !all)
    .map((box) => box.dataset.local)
    .filter((local): local is string => !!local);
  $("#upload-conflict-modal").classList.add("hidden");
  const resolve = uploadConflictResolve;
  uploadConflictResolve = null;
  resolve?.(overwrite);
}

/** Close the «Ya está en O2» dialog: cancelled, uploading all again, or
 * those ticked (none: all skipped). */
function finishLibraryConflict(kind: "cancel" | "all" | "ticked") {
  const upload = new Set<string>();
  if (kind !== "cancel") {
    for (const box of conflictBoxes("#library-conflict-list", kind === "ticked")) {
      if (box.dataset.id) upload.add(box.dataset.id);
    }
  }
  $("#library-conflict-modal").classList.add("hidden");
  const resolve = conflictResolve;
  conflictResolve = null;
  resolve?.(kind === "cancel" ? { kind: "cancel" } : { kind: "continue", upload });
}

function showPhotosBrowser() {
  $("#photos-permission").classList.add("hidden");
  $("#photos-browser").classList.remove("hidden");
  if (!state.photos.albums.length) void loadPhotoAlbums();
}

async function loadPhotoAlbums() {
  try {
    const result = await invoke<PhotoAlbums>("photos_albums");
    state.photos.albums = result.albums;
    const select = $("#photos-album") as HTMLSelectElement;
    select.replaceChildren();
    const all = document.createElement("option");
    all.value = "";
    all.textContent = "Todos los álbumes";
    select.appendChild(all);
    for (const album of result.albums) {
      const option = document.createElement("option");
      option.value = album.id;
      option.textContent = album.title;
      select.appendChild(option);
    }
    select.value = state.photos.albumId;
  } catch (error) {
    console.error(error);
  }
}

function showPhotosPermission(status: string) {
  state.photos.status = status;
  $("#photos-browser").classList.add("hidden");
  $("#photos-permission").classList.remove("hidden");
  const text = $("#photos-permission-text");
  const button = $("#photos-grant") as HTMLButtonElement;
  button.disabled = false;

  if (status === "not_determined") {
    text.textContent =
      "O2 Cloud necesita permiso para leer tu biblioteca y subir los originales, también los que solo están en iCloud.";
    button.textContent = "Permitir acceso a Fotos";
    button.classList.remove("hidden");
  } else if (status === "denied") {
    text.textContent =
      "Has denegado el acceso a Fotos. Actívalo en Ajustes del Sistema › Privacidad y seguridad › Fotos y vuelve a comprobarlo.";
    button.textContent = "Volver a comprobar";
    button.classList.remove("hidden");
  } else if (status === "restricted") {
    text.textContent =
      "El acceso a Fotos está restringido en este Mac (por ejemplo, por gestión de dispositivos).";
    button.classList.add("hidden");
  } else {
    text.textContent =
      "No se ha podido comprobar el acceso a Fotos. Si acabas de cambiarlo en Ajustes del Sistema, vuelve a comprobarlo.";
    button.textContent = "Volver a comprobar";
    button.classList.remove("hidden");
  }
}

// Changing the media type can start a second listing; only the latest may
// replace the rows.
let photosSeq = 0;

async function loadPhotos() {
  const seq = ++photosSeq;
  state.photos.loading = true;
  state.photos.syncingLibrary = true;
  state.photos.matchPromise = null;
  state.photos.assets = [];
  state.photos.matches.clear();
  state.photos.visibleLimit = PHOTO_PAGE;
  renderPhotos();

  const libraryPromise = invoke<LibraryStats>("library_sync", { force: false })
    .then((stats) => {
      state.libraryStats = stats;
    })
    .catch((error) => {
      console.error(error);
    });

  const listPromise = (async () => {
    try {
      const list = await invoke<PhotoList>("photos_list", photoListArgs(0));
      if (seq !== photosSeq) return;
      state.photos.assets = list.assets;
      state.photos.total = list.total;
      state.photos.truncated = list.truncated;
      state.photos.visibleLimit = list.assets.length;
    } catch (error) {
      if (seq !== photosSeq) return;
      state.photos.assets = [];
      state.photos.total = 0;
      state.photos.truncated = false;
      reportError(error);
    } finally {
      if (seq === photosSeq) {
        state.photos.loading = false;
        renderPhotos();
      }
    }
  })();

  // This runs in the background: the list is usable as soon as the assets
  // arrive, and the upload button only waits for it when it is pressed.
  const matchPromise = (async () => {
    await Promise.all([libraryPromise, listPromise]);
    if (seq !== photosSeq) return;
    try {
      const crumb = PHOTOS_TARGET;
      const matches = await invoke<PhotoLibraryMatch[]>("library_match_photos", {
        assets: state.photos.assets,
        folderId: crumb.id,
        folderPath: crumb.path,
      });
      if (seq !== photosSeq) return;
      state.photos.matches = new Map(matches.map((match) => [match.asset_id, match]));
    } catch (error) {
      if (seq !== photosSeq) return;
      console.error(error);
    } finally {
      if (seq === photosSeq) {
        state.photos.syncingLibrary = false;
        renderPhotos();
      }
    }
  })();

  state.photos.matchPromise = matchPromise;
  await matchPromise;
}

function matchPhotoAssets(assets: PhotoAsset[]) {
  if (!assets.length) return;
  const crumb = PHOTOS_TARGET;
  void invoke<PhotoLibraryMatch[]>("library_match_photos", {
    assets,
    folderId: crumb.id,
    folderPath: crumb.path,
  })
    .then((matches) => {
      for (const match of matches) state.photos.matches.set(match.asset_id, match);
      renderPhotos();
    })
    .catch((error) => console.error(error));
}

async function loadMorePhotos() {
  if (state.photos.loading || !state.photos.truncated) return;
  state.photos.loading = true;
  renderPhotos();
  try {
    const list = await invoke<PhotoList>("photos_list", photoListArgs(state.photos.assets.length));
    state.photos.assets.push(...list.assets);
    state.photos.total = list.total;
    state.photos.truncated = list.truncated;
    state.photos.visibleLimit = state.photos.assets.length;
    state.photos.loading = false;
    renderPhotos();
    matchPhotoAssets(list.assets);
  } catch (error) {
    state.photos.loading = false;
    renderPhotos();
    reportError(error);
  }
}

async function openPhotos() {
  if (!state.photos.available) {
    toast("Subir desde Fotos solo está disponible en macOS.", "info");
    return;
  }
  if (!state.session?.logged_in) {
    showLoginModal();
    return;
  }

  $("#photos-where").textContent =
    "Se subirán a la raíz de O2 Cloud, con la Cámara: todo lo que llega de Fotos y del móvil va junto.";
  state.photos.assets = [];
  state.photos.total = 0;
  state.photos.truncated = false;
  state.photos.selected.clear();
  state.photos.matchPromise = null;
  state.photos.filter = "";
  state.photos.onlyLarge = false;
  state.photos.hideExisting = false;
  state.photos.albumId = "";
  state.photos.favoritesOnly = false;
  state.photos.dateFilter = false;
  const dates = photoDefaultDateRange();
  state.photos.startDate = dates.start;
  state.photos.endDate = dates.end;
  state.photos.visibleLimit = PHOTO_PAGE;
  ($("#photos-search") as HTMLInputElement).value = "";
  ($("#photos-only-large") as HTMLInputElement).checked = false;
  ($("#photos-hide-existing") as HTMLInputElement).checked = false;
  ($("#photos-album") as HTMLSelectElement).value = "";
  ($("#photos-favorites") as HTMLInputElement).checked = false;
  ($("#photos-date-filter") as HTMLInputElement).checked = false;
  ($("#photos-start") as HTMLInputElement).value = dates.start;
  ($("#photos-end") as HTMLInputElement).value = dates.end;
  ($("#photos-media") as HTMLSelectElement).value = state.photos.mediaType;

  $("#photos-modal").classList.remove("hidden");
  $("#photos-permission").classList.add("hidden");
  $("#photos-browser").classList.add("hidden");

  try {
    const access = await invoke<PhotosAccess>("photos_access_status");
    state.photos.available = access.available;
    state.photos.status = access.status;
    if (!access.available) {
      hidePhotos();
      toast("Subir desde Fotos solo está disponible en macOS.", "info");
      return;
    }
    if (access.status === "authorized" || access.status === "limited") {
      if (access.status === "limited") {
        $("#photos-where").textContent +=
          " Acceso limitado: solo los elementos elegidos en Ajustes del Sistema.";
      }
      showPhotosBrowser();
      await loadPhotos();
    } else {
      showPhotosPermission(access.status);
    }
  } catch (error) {
    hidePhotos();
    reportError(error);
  }
}

async function handlePhotosPermission() {
  const button = $("#photos-grant") as HTMLButtonElement;
  const previous = button.textContent;
  button.disabled = true;
  button.textContent = "Comprobando…";
  try {
    const access =
      state.photos.status === "not_determined"
        ? await invoke<PhotosAccess>("photos_request_access")
        : await invoke<PhotosAccess>("photos_access_status");
    state.photos.available = access.available;
    state.photos.status = access.status;
    if (access.status === "authorized" || access.status === "limited") {
      showPhotosBrowser();
      await loadPhotos();
    } else {
      showPhotosPermission(access.status);
    }
  } catch (error) {
    reportError(error);
    showPhotosPermission(state.photos.status);
  } finally {
    button.disabled = false;
    if (button.textContent === "Comprobando…") button.textContent = previous;
  }
}

function selectPendingPhotos() {
  const existing = existingPhotoKeys();
  state.photos.selected.clear();
  for (const asset of visiblePhotos(existing)) {
    if (!photoInTarget(asset, existing) && !photoMatch(asset)?.copies.length) {
      state.photos.selected.add(asset.id);
    }
  }
  renderPhotos();
}

function selectAllPhotos() {
  state.photos.selected.clear();
  for (const asset of visiblePhotos(existingPhotoKeys())) {
    state.photos.selected.add(asset.id);
  }
  renderPhotos();
}

function clearPhotoSelection() {
  state.photos.selected.clear();
  renderPhotos();
}

function photosUploadSelected() {
  const assets = state.photos.assets.filter((asset) => state.photos.selected.has(asset.id));
  if (assets.length) void uploadPhotos(assets);
}

async function uploadPhotos(assets: PhotoAsset[]) {
  if (!assets.length || state.photos.uploading) return;
  if (!state.session?.logged_in) {
    hidePhotos();
    showLoginModal();
    return;
  }

  const uploadButton = $("#photos-upload") as HTMLButtonElement;
  const uploadLabel = uploadButton.textContent || "Subir seleccionados";
  state.photos.uploading = true;
  updatePhotosSelection();

  try {
    // The library check runs in the background; wait for it so the
    // "already in O2" question is based on the latest shared snapshots.
    if (state.photos.syncingLibrary) {
      uploadButton.textContent = "Comprobando duplicados…";
      if (state.photos.matchPromise) await state.photos.matchPromise;
      uploadButton.textContent = uploadLabel;
    }

    const crumb = PHOTOS_TARGET;
    const destination = crumb.path;
    const duplicates = assets.filter((asset) => {
      const match = photoMatch(asset);
      return match && !match.in_target && match.copies.length > 0;
    });
    const duplicateIds = new Set(duplicates.map((asset) => asset.id));
    let toUpload = assets;
    if (duplicates.length) {
      const choice = await askLibraryConflict(
        duplicates.map((asset) => ({
          id: asset.id,
          name: asset.name,
          copies: photoMatch(asset)?.copies ?? [],
        })),
        destination,
      );
      if (choice.kind === "cancel") return;
      toUpload = assets.filter(
        (asset) => !duplicateIds.has(asset.id) || choice.upload.has(asset.id),
      );
    }
    if (!toUpload.length) {
      hidePhotos();
      toast("No hay nada que subir: ya estaba todo en O2.", "success");
      return;
    }

    hidePhotos();
    await sendPhotos(
      toUpload.map((asset) => ({ assetId: asset.id, name: asset.name, size: asset.size })),
      crumb,
    );
  } finally {
    state.photos.uploading = false;
    uploadButton.textContent = uploadLabel;
    if (!$("#photos-modal").classList.contains("hidden")) updatePhotosSelection();
  }
}

/** The CLI's report for a bug report (`o2cloud debug-report`), saved where
 * the user says. Names are replaced and keys left out; nothing is sent. */
async function saveDebugReport() {
  const day = new Date().toISOString().slice(0, 10);
  const dest = await save({
    title: "Guardar informe de fallo",
    defaultPath: `o2cloud-informe-${day}.zip`,
    filters: [{ name: "Zip", extensions: ["zip"] }],
  });
  if (!dest) return;
  try {
    const saved = await invoke<string>("cli_debug_report", { dest });
    toast(`Informe guardado en ${saved}. Revísalo antes de adjuntarlo a un issue.`, "success", 10000);
  } catch (error) {
    reportError(error);
  }
}

/** One file: ask where to save it. Several: ask for a folder; nothing in it is replaced. */
async function downloadFiles(files: LogicalFile[], into?: string) {
  if (!files.length) return;
  let jobs: { file: LogicalFile; dest: string; overwrite: boolean }[];
  if (files.length === 1 && !into) {
    const dest = await save({
      title: "Guardar archivo",
      defaultPath: safeDownloadName(files[0].name),
    });
    if (!dest) return;
    jobs = [{ file: files[0], dest, overwrite: true }];
  } else {
    const dir =
      into ??
      (await open({
        directory: true,
        title: `Elige dónde guardar ${files.length} archivos`,
      }));
    if (!dir || Array.isArray(dir)) return;
    jobs = await Promise.all(
      files.map(async (file) => ({
        file,
        dest: await join(dir, safeDownloadName(file.name)),
        overwrite: false,
      })),
    );
  }

  const folderId = currentCrumb().id;
  const folderPath = currentCrumb().path;
  await addJobs(
    jobs.map((job) => ({
      spec: {
        kind: "download" as const,
        args: {
          id: job.file.normal_id ?? 0,
          name: job.file.name,
          dest: job.dest,
          chunked: job.file.chunked,
          cliSplit: job.file.cli_split,
          manifestId: job.file.manifest_id,
          parts: job.file.parts,
          size: job.file.size,
          // A search result is in its own folder, not the one shown.
          folderId: job.file.folder_path != null ? null : folderId,
          folderPath: job.file.folder_path ?? folderPath,
          overwrite: job.overwrite,
        },
      },
      name: job.file.name,
      size: job.file.size,
    })),
  );
}

interface FolderDownload {
  files: number;
  downloaded: number;
  skipped: number;
  joined: number;
  failed: string[];
}

/**
 * Download folders, with everything in them, and any files selected with
 * them, into a local folder chosen once. Each folder lands as a folder of
 * its name; files already there with the same size are skipped and cut
 * downloads resumed, so downloading again (or «Reintentar») carries on.
 */
async function downloadFolders(folders: RemoteFolder[], files: LogicalFile[] = []) {
  const count = folders.length + files.length;
  const dir = await open({
    directory: true,
    title: count === 1 ? `Elige dónde guardar «${folders[0].name}»` : `Elige dónde guardar ${count} elementos`,
  });
  if (!dir || Array.isArray(dir)) return;

  await addJobs(
    folders.map((folder) => ({
      spec: { kind: "download_folder" as const, id: folder.id, name: folder.name, dest: dir },
      name: folder.name,
      size: folder.size,
    })),
  );
  if (files.length) await downloadFiles(files, dir);
}

async function trashEntries(entries: (FolderEntry | FileEntry)[]) {
  if (!entries.length) return;
  const files = entries.filter((entry): entry is FileEntry => entry.kind === "file");
  const folders = entries.filter((entry): entry is FolderEntry => entry.kind === "folder");
  const what = entries.length === 1 ? `«${entries[0].name}»` : `${entries.length} elementos`;
  const note = folders.length
    ? folders.length === 1
      ? " La carpeta se mueve con todo su contenido."
      : " Las carpetas se mueven con todo su contenido."
    : groupedView()
      ? " Se borra el archivo de O2 Cloud, no solo de esta vista."
      : "";
  const ok = await confirm(`¿Mover ${what} a la papelera de O2?${note}`, {
    title: "Mover a la papelera",
    kind: "warning",
  });
  if (!ok) return;

  const crumb = currentCrumb();
  const view = crumbKey(crumb);
  const keys = new Set(entries.map((entry) => entry.key));
  let deleted = false;

  // Each CLI delete lists the whole account first, so hiding the rows now
  // is the difference between "nothing happens" and an obvious action.
  rememberRemovals(view, keys);
  if (crumb.virtual) rememberRemovals(crumbKey(ROOT), keys);
  for (const entry of entries) state.trashing.add(entry.key);
  removeEntriesFromView(view, keys);
  state.selected.clear();
  const operation = queueOperation("delete", what, "Eliminando…", true);

  try {
    await invoke("delete_entries", {
      // Field names inside the structs stay as in Rust.
      files: files.map(({ file }) =>
        file.chunked
          ? { ids: file.parts.map((part) => part.id), manifest_id: file.manifest_id }
          : { ids: file.normal_id != null ? [file.normal_id] : [], manifest_id: null },
      ),
      folders: folders.map(({ folder }) => folder.id),
    });
    deleted = true;
    finishOperation(
      operation,
      entries.length === 1 ? "Movido a la papelera" : "Movidos a la papelera",
    );
    toast(
      entries.length === 1 ? `${what} movido a la papelera` : `${what} movidos a la papelera`,
      "success",
    );
  } catch (error) {
    finishOperation(operation, String(error), true);
    reportError(error);
    forgetRemovals(view, keys);
    if (crumb.virtual) forgetRemovals(crumbKey(ROOT), keys);
  } finally {
    for (const entry of entries) state.trashing.delete(entry.key);
    // Only these: what was selected meanwhile stays selected.
    for (const key of keys) state.selected.delete(key);
    updateSelection();
    if (!deleted) {
      // O2 rejected the delete (or only part of it): restore the real rows.
      void refresh({ fresh: true });
    }
  }
}

// ---------- Rename, move and share ----------

/** The folder a file is in, when it's known: the folder shown, or where a
 * search found it (not in O2's groupings, which mix folders). */
function folderPathOf(file: LogicalFile): string | null {
  if (file.folder_path != null) return file.folder_path;
  return currentCrumb().virtual ? null : currentCrumb().path;
}

/** Why an entry can't be renamed or shared, if it can't. */
function cantAddress(entry: FolderEntry | FileEntry): string | null {
  if (entry.kind === "folder") return null;
  const file = entry.file;
  if (file.incomplete) return "Le faltan partes";
  // Its manifest holds the names of its parts.
  if (file.chunked && !file.cli_split) return "Está en partes con el formato antiguo de la app";
  if (file.cli_split && folderPathOf(file) == null) return "Ábrelo desde su carpeta";
  return null;
}

/** What the CLI takes for an entry: its ID, or a file in parts by its path
 * (the CLI then acts on every part). */
function addressOf(entry: FolderEntry | FileEntry): { id: number; splitPath: string | null } {
  if (entry.kind === "folder") return { id: entry.folder.id, splitPath: null };
  const file = entry.file;
  if (file.cli_split) {
    return { id: file.parts[0]?.id ?? 0, splitPath: joinPath(folderPathOf(file) ?? "/", file.name) };
  }
  return { id: file.normal_id ?? 0, splitPath: null };
}

/** The IDs a file goes by, as `delete_entries` and `move_entries` take them. */
function fileIds(file: LogicalFile) {
  return file.chunked
    ? { ids: file.parts.map((part) => part.id), manifest_id: file.manifest_id }
    : { ids: file.normal_id != null ? [file.normal_id] : [], manifest_id: null };
}

let renaming: FolderEntry | FileEntry | VirtualEntry | null = null;

/** A person O2 grouped faces into: a name kept on this computer (O2's
 * API can't save one). */
function isPerson(entry: Entry): entry is VirtualEntry {
  return entry.kind === "virtual" && entry.folder.kind === "label-people";
}

/** The O2 label ID of a person, place or moment. */
function labelIdOf(folder: VirtualFolder): string {
  return folder.key.slice("label:".length);
}

/** The person being looked at (its label ID), inside Personas. */
function currentPersonId(): string | null {
  const crumb = currentCrumb();
  const parent = state.stack[state.stack.length - 2];
  if (!crumb.virtual?.startsWith("label:")) return null;
  // Opened from Personas, or a person wherever it was opened from.
  if (crumb.kind !== "label-people" && parent?.virtual !== "labels:people") return null;
  return crumb.virtual.slice("label:".length);
}

/** Run `start` once `element` is close to being seen (its pictures wait). */
const visibleStarts = new WeakMap<Element, () => void>();
let visibleObserver: IntersectionObserver | null = null;
function whenVisible(element: HTMLElement, start: () => void) {
  visibleObserver ??= new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        visibleObserver?.unobserve(entry.target);
        visibleStarts.get(entry.target)?.();
        visibleStarts.delete(entry.target);
      }
    },
    { rootMargin: "300px 0px" },
  );
  visibleStarts.set(element, start);
  visibleObserver.observe(element);
}

/** Each face picture's size, once loaded (null: it didn't load): drawing
 * the list again doesn't load and decode them all again. */
const facePictures = new Map<string, { width: number; height: number } | null>();

/** A person's face cut out of its large cover, as O2's website shows it:
 * a square around the face, larger than it, inside the picture. Loaded
 * once it's about to be seen; if it doesn't load, `fallback`. */
function faceThumb(face: Face, fallback?: () => void): HTMLElement {
  const box = document.createElement("span");
  box.className = "row-thumb face-thumb";
  const show = (size: { width: number; height: number }) => {
    const { x, y, w, h } = faceSquare(face, size.width, size.height);
    box.style.backgroundImage = cssUrl(face.image);
    box.style.backgroundSize = `${100 / w}% auto`;
    box.style.backgroundPosition = `${w < 1 ? (x / (1 - w)) * 100 : 50}% ${h < 1 ? (y / (1 - h)) * 100 : 50}%`;
    box.classList.add("loaded");
  };
  const known = facePictures.get(face.image);
  if (known) show(known);
  else if (known === null) queueMicrotask(() => fallback?.());
  else {
    whenVisible(box, () => {
      const picture = new Image();
      picture.decoding = "async";
      picture.referrerPolicy = "no-referrer";
      picture.onload = () => {
        const size = { width: picture.naturalWidth, height: picture.naturalHeight };
        facePictures.set(face.image, size);
        show(size);
      };
      picture.onerror = () => {
        facePictures.set(face.image, null);
        fallback?.();
      };
      picture.src = face.image;
    });
  }
  return box;
}

/** The people picker: «Es la misma persona que…» and «Es otra persona…». */
interface PersonPick {
  title: string;
  what: string;
  ok: string;
  working: string;
  /** What the choice will do, once made. */
  warning: (other: VirtualEntry) => string;
  run: (other: VirtualEntry) => Promise<void>;
}
let picking: PersonPick | null = null;
let picked: VirtualEntry | null = null;
/** While the choice is being carried out: nothing else can be picked. */
let pickBusy = false;

/** Open the picker: `people` are listed, or loaded when it's a promise. */
async function openPersonPicker(pick: PersonPick, people: VirtualEntry[] | Promise<VirtualEntry[]>) {
  picking = pick;
  picked = null;
  $("#merge-title").textContent = pick.title;
  $("#merge-what").textContent = pick.what;
  $("#merge-ok").textContent = pick.ok;
  $("#merge-warning").textContent = "";
  $("#merge-error").textContent = "";
  ($("#merge-ok") as HTMLButtonElement).disabled = true;
  const list = $("#merge-list");
  listState(list, "loading", "Leyendo las personas…");
  $("#merge-modal").classList.remove("hidden");
  let others: VirtualEntry[];
  try {
    others = await people;
  } catch (error) {
    if (picking !== pick) return;
    listState(list, "alert", "No se pudieron leer las personas.");
    $("#merge-error").textContent = String(error).split("\n")[0];
    return;
  }
  if (picking !== pick) return;
  list.replaceChildren();
  if (!others.length) listState(list, "person", "No hay otras personas.");
  for (const other of others) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "merge-person";
    button.setAttribute("aria-pressed", "false");
    const coverOf = (box: HTMLElement) => {
      if (other.folder.thumbnail) whenVisible(box, () => (box.style.backgroundImage = cssUrl(other.folder.thumbnail!)));
    };
    const picture: HTMLElement = other.folder.face
      ? faceThumb(other.folder.face, () => coverOf(picture))
      : document.createElement("span");
    if (!other.folder.face) {
      picture.className = "row-thumb face-thumb";
      coverOf(picture);
    }
    const name = document.createElement("span");
    name.className = "merge-name";
    name.textContent = other.name;
    const count = document.createElement("span");
    count.className = "merge-count";
    count.textContent = plural(other.folder.files, "foto", "fotos");
    button.append(picture, name, count);
    button.addEventListener("click", () => {
      if (pickBusy) return;
      picked = other;
      for (const b of list.querySelectorAll("button")) b.setAttribute("aria-pressed", String(b === button));
      $("#merge-warning").textContent = pick.warning(other);
      ($("#merge-ok") as HTMLButtonElement).disabled = false;
    });
    list.appendChild(button);
  }
}

function hideMergePeople() {
  // Leaving while it runs would let it be started again.
  if (pickBusy) return;
  $("#merge-modal").classList.add("hidden");
  picking = picked = null;
}

async function submitMergePeople() {
  if (!picking || !picked || pickBusy) return;
  const [pick, other] = [picking, picked];
  const button = $("#merge-ok") as HTMLButtonElement;
  pickBusy = true;
  $("#merge-list").classList.add("busy");
  ($("#merge-cancel") as HTMLButtonElement).disabled = true;
  button.disabled = true;
  const spinner = document.createElement("span");
  spinner.className = "btn-spinner";
  button.replaceChildren(spinner, pick.working);
  button.classList.add("working");
  let done = false;
  try {
    await pick.run(other);
    done = true;
  } catch (err) {
    $("#merge-error").textContent = String(err).split("\n")[0];
    button.disabled = false;
  } finally {
    pickBusy = false;
    $("#merge-list").classList.remove("busy");
    ($("#merge-cancel") as HTMLButtonElement).disabled = false;
    button.classList.remove("working");
    button.textContent = pick.ok;
  }
  if (done) {
    hideMergePeople();
    await refresh({ fresh: true });
  }
}

/** «Es la misma persona que…»: pick the other one. */
function openMergePeople(entry: VirtualEntry) {
  const others = visibleEntries().filter(
    (other): other is VirtualEntry => isPerson(other) && other.key !== entry.key,
  );
  void openPersonPicker(
    {
      title: "Es la misma persona",
      what: `¿Quién es «${entry.name}»? Sus fotos pasarán a la persona que elijas.`,
      ok: "Fusionar",
      working: "Fusionando…",
      warning: (other) =>
        `Las ${plural(entry.folder.files, "foto", "fotos")} de «${entry.name}» pasarán a «${other.name}». O2 no permite deshacerlo.`,
      run: async (other) => {
        await invoke("merge_people", { ids: [labelIdOf(entry.folder)], into: labelIdOf(other.folder) });
        toast(`«${entry.name}» y «${other.name}» ya son la misma persona`, "success");
      },
    },
    others,
  );
}

/** Inside a person: these photos are someone else. */
function openMoveToPerson(person: string, files: LogicalFile[]) {
  const ids = files.map((file) => file.normal_id).filter((id): id is number => id != null);
  const photos = ids.length === 1 ? "esta foto" : `estas ${ids.length} fotos`;
  // The people, from Personas' own list (kept, or asked for).
  const people = invoke<LogicalListing>("list_dir", {
    folderId: null,
    path: "/",
    virtualPath: PEOPLE.virtual,
    fresh: false,
  }).then((listing) =>
    (listing.virtual_folders ?? [])
      .filter((folder) => folder.kind === "label-people" && labelIdOf(folder) !== person)
      .sort((a, b) => b.files - a.files)
      .map((folder): VirtualEntry => ({ kind: "virtual", key: `virtual:${folder.key}`, name: folder.name, folder })),
  );
  void openPersonPicker(
    {
      title: "Es otra persona",
      what: `¿Quién sale en ${photos}? Pasarán a la persona que elijas y saldrán de esta.`,
      ok: "Mover",
      working: "Moviendo…",
      warning: (other) => `${ids.length === 1 ? "La foto pasará" : `Las ${ids.length} fotos pasarán`} a «${other.name}».`,
      run: async (other) => {
        await invoke("move_to_person", { from: person, to: labelIdOf(other.folder), files: ids });
        toast(
          ids.length === 1 ? `Movida a «${other.name}»` : `${ids.length} fotos movidas a «${other.name}»`,
          "success",
        );
      },
    },
    people,
  );
}

/** Inside a person: these photos aren't them. */
async function removeFromPerson(person: string, files: LogicalFile[]) {
  const ids = files.map((file) => file.normal_id).filter((id): id is number => id != null);
  try {
    await invoke("remove_from_label", { id: person, files: ids });
    toast(
      ids.length === 1 ? "Quitada de esta persona" : `${ids.length} fotos quitadas de esta persona`,
      "success",
    );
    await refresh({ fresh: true });
  } catch (err) {
    reportError(err);
  }
}

async function setPersonCover(person: string, file: LogicalFile) {
  if (file.normal_id == null) return;
  try {
    await invoke("set_label_cover", { id: person, file: file.normal_id });
    toast("Es su foto principal ahora", "success");
  } catch (err) {
    reportError(err);
  }
}

function openPersonName(entry: VirtualEntry) {
  renaming = entry;
  const unnamed = /^\d+$/.test(entry.name);
  $("#rename-title").textContent = unnamed ? "Ponerle nombre" : "Cambiar el nombre";
  $("#rename-where").textContent = "Se guarda en O2 Cloud. Vacío, se queda sin nombre.";
  const input = $("#rename-name") as HTMLInputElement;
  // A person O2 didn't name goes by its ID: nothing to keep.
  input.value = unnamed ? "" : entry.name;
  $("#rename-error").textContent = "";
  $("#rename-ok").textContent = "Guardar";
  $("#rename-modal").classList.remove("hidden");
  input.focus();
  input.select();
}

async function submitPersonName(entry: VirtualEntry, name: string) {
  const error = $("#rename-error");
  try {
    await invoke("rename_person", { id: labelIdOf(entry.folder), name });
    hideRename();
    toast(name ? `Ahora se llama «${name}»` : "Ya no tiene nombre", "success");
    await refresh({ fresh: true });
  } catch (err) {
    error.textContent = String(err).split("\n")[0];
  }
}

function openRename(entry: FolderEntry | FileEntry) {
  if (cantAddress(entry)) return;
  renaming = entry;
  $("#rename-title").textContent = entry.kind === "folder" ? "Renombrar carpeta" : "Renombrar archivo";
  $("#rename-ok").textContent = "Renombrar";
  $("#rename-where").textContent = `«${entry.name}»`;
  const input = $("#rename-name") as HTMLInputElement;
  input.value = entry.name;
  $("#rename-error").textContent = "";
  $("#rename-modal").classList.remove("hidden");
  input.focus();
  // The name without its extension, ready to type over.
  const dot = entry.kind === "file" ? entry.name.lastIndexOf(".") : -1;
  input.setSelectionRange(0, dot > 0 ? dot : entry.name.length);
}

function hideRename() {
  $("#rename-modal").classList.add("hidden");
  renaming = null;
}

async function submitRename(event: SubmitEvent) {
  event.preventDefault();
  const entry = renaming;
  if (!entry) return;
  const name = ($("#rename-name") as HTMLInputElement).value.trim();
  if (entry.kind === "virtual") {
    await submitPersonName(entry, name);
    return;
  }
  const error = $("#rename-error");
  if (name === entry.name) {
    hideRename();
    return;
  }
  if (!name) {
    error.textContent = "Escribe un nombre.";
    return;
  }
  if (name.includes("/")) {
    error.textContent = "El nombre no puede llevar «/».";
    return;
  }
  const button = $("#rename-ok") as HTMLButtonElement;
  button.disabled = true;
  button.textContent = "Renombrando…";
  error.textContent = "";
  try {
    const { id, splitPath } = addressOf(entry);
    await invoke("rename_entry", { id, splitPath, newName: name });
    hideRename();
    renameInView(entry, name);
    toast(`«${entry.name}» ahora se llama «${name}»`, "success");
  } catch (err) {
    const message = String(err);
    if (isSessionError(message)) {
      hideRename();
      reportError(err);
    } else {
      error.textContent = message.split("\n")[0];
      error.title = message;
    }
  } finally {
    button.disabled = false;
    button.textContent = "Renombrar";
  }
}

/** Show the new name at once: O2 lists it a little later. */
function renameInView(entry: FolderEntry | FileEntry, name: string) {
  if (!state.listing) return;
  if (entry.kind === "folder") {
    for (const folder of [...state.listing.folders, ...state.rootFolders]) {
      if (folder.id !== entry.folder.id) continue;
      folder.name = name;
      if (folder.path) folder.path = joinPath(parentPath(folder.path), name);
    }
  } else {
    const file = state.listing.files.find((item) => fileKey(item) === entry.key);
    if (file) file.name = name;
  }
  state.selected.clear();
  entriesCache.listing = null;
  renderListing();
  renderPlaces();
}

/** «Mover a…» and «Copiar a…»: what goes, the folder being looked at (from
 * the root), and the folders that go (nothing can go into them). */
let moving: {
  mode: "move" | "copy";
  entries: (FolderEntry | FileEntry)[];
  stack: Crumb[];
  blocked: string[];
  seq: number;
} | null = null;

function openMove(entries: (FolderEntry | FileEntry)[], mode: "move" | "copy" = "move") {
  if (!entries.length) return;
  const here = currentCrumb();
  const blocked = entries
    .filter((entry): entry is FolderEntry => entry.kind === "folder")
    .map((entry) => entry.folder.path ?? (here.virtual ? null : joinPath(here.path, entry.folder.name)))
    .filter((path): path is string => path != null);
  moving = { mode, entries, stack: [ROOT], blocked: mode === "move" ? blocked : [], seq: 0 };
  $("#move-title").textContent = mode === "move" ? "Mover a…" : "Copiar a…";
  $("#move-what").textContent =
    entries.length === 1 ? `«${entries[0].name}»` : `${entries.length} elementos`;
  $("#move-error").textContent = "";
  $("#move-modal").classList.remove("hidden");
  ($("#move-ok") as HTMLButtonElement).focus();
  void renderMoveTarget();
}

function hideMove() {
  $("#move-modal").classList.add("hidden");
  moving = null;
}

/** Whether `path` is a folder that goes, or inside one. */
function insideMoved(path: string): boolean {
  return !!moving?.blocked.some((blocked) => path === blocked || path.startsWith(`${blocked}/`));
}

async function renderMoveTarget() {
  if (!moving) return;
  const seq = ++moving.seq;
  const stack = moving.stack;
  const crumb = stack[stack.length - 1];
  const nav = $("#move-path");
  nav.replaceChildren();
  stack.forEach((item, index) => {
    if (index) {
      const sep = document.createElement("span");
      sep.className = "crumb-sep";
      sep.textContent = "›";
      nav.appendChild(sep);
    }
    const button = document.createElement("button");
    button.type = "button";
    button.className = `crumb${index === stack.length - 1 ? " current" : ""}`;
    button.textContent = item.name;
    button.addEventListener("click", () => {
      if (!moving) return;
      moving.stack = stack.slice(0, index + 1);
      void renderMoveTarget();
    });
    nav.appendChild(button);
  });
  const ok = $("#move-ok") as HTMLButtonElement;
  ok.disabled = insideMoved(crumb.path);
  const verb = moving.mode === "move" ? "Mover" : "Copiar";
  ok.textContent = crumb.id == null ? `${verb} a O2 Cloud` : `${verb} a «${crumb.name}»`;
  const list = $("#move-list");
  list.replaceChildren();
  list.dataset.empty = "Cargando carpetas…";
  try {
    const listing = await invoke<LogicalListing>("list_dir", {
      folderId: crumb.id,
      path: crumb.path,
      virtualPath: null,
      fresh: false,
    });
    if (!moving || seq !== moving.seq) return;
    list.dataset.empty = "No hay subcarpetas aquí.";
    const folders = listing.folders
      .filter((folder) => !folder.name.startsWith("."))
      .sort((a, b) => a.name.localeCompare(b.name, "es", { numeric: true }));
    for (const folder of folders) {
      const path = joinPath(crumb.path, folder.name);
      const button = document.createElement("button");
      button.type = "button";
      button.className = "move-item";
      button.textContent = `📁 ${folder.name}`;
      button.disabled = insideMoved(path);
      if (button.disabled) button.title = "Es lo que se mueve";
      button.addEventListener("click", () => {
        if (!moving) return;
        moving.stack = [...moving.stack, { id: folder.id, name: folder.name, path }];
        void renderMoveTarget();
      });
      list.appendChild(button);
    }
  } catch (err) {
    if (!moving || seq !== moving.seq) return;
    list.dataset.empty = "";
    $("#move-error").textContent = String(err).split("\n")[0];
  }
}

async function submitMove() {
  if (!moving) return;
  const { entries, stack } = moving;
  const target = stack[stack.length - 1];
  if (insideMoved(target.path)) return;
  if (moving.mode === "copy") {
    hideMove();
    await submitCopy(entries, target);
    return;
  }
  hideMove();
  const files = entries.filter((entry): entry is FileEntry => entry.kind === "file");
  const folders = entries.filter((entry): entry is FolderEntry => entry.kind === "folder");
  const what = entries.length === 1 ? `«${entries[0].name}»` : `${entries.length} elementos`;
  const crumb = currentCrumb();
  const view = crumbKey(crumb);
  const keys = new Set(entries.map((entry) => entry.key));
  // Like a delete: the rows go at once, and come back if O2 says no.
  rememberRemovals(view, keys);
  removeEntriesFromView(view, keys);
  state.selected.clear();
  const where = target.id == null ? "O2 Cloud" : target.path;
  const operation = queueOperation("move", `${what} → ${where}`, "Moviendo…", true);
  try {
    await invoke("move_entries", {
      files: files.map(({ file }) => fileIds(file)),
      folders: folders.map(({ folder }) => folder.id),
      to: target.id,
    });
    finishOperation(operation, entries.length === 1 ? "Movido" : "Movidos");
    toast(`${what} ${entries.length === 1 ? "movido" : "movidos"} a ${where}`, "success");
    // The sidebar lists the root's folders.
    if (folders.length && (target.id == null || atRoot())) void refresh({ fresh: true });
  } catch (error) {
    finishOperation(operation, String(error), true);
    reportError(error);
    forgetRemovals(view, keys);
    void refresh({ fresh: true });
  }
}

/** Copy files into `target` on O2's side (`o2cloud cp`). One copied into
 * its own folder is named «nombre (copia)». */
async function submitCopy(entries: (FolderEntry | FileEntry)[], target: Crumb) {
  const files = entries.filter((entry): entry is FileEntry => entry.kind === "file");
  if (!files.length) return;
  const what = files.length === 1 ? `«${files[0].name}»` : `${files.length} archivos`;
  const where = target.id == null ? "O2 Cloud" : target.path;
  const operation = queueOperation("copy", `${what} → ${where}`, "Copiando…", true);
  try {
    await invoke("copy_entries", {
      files: files.map((entry) => {
        const { id, splitPath } = addressOf(entry);
        return {
          id,
          split_path: splitPath,
          name: entry.file.name,
          same_folder: folderPathOf(entry.file) === target.path,
        };
      }),
      to: target.id,
    });
    finishOperation(operation, files.length === 1 ? "Copiado" : "Copiados");
    toast(`${what} ${files.length === 1 ? "copiado" : "copiados"} a ${where}`, "success");
    // The copy shows in the folder being looked at.
    if (!currentCrumb().virtual && currentCrumb().path === target.path) void refresh({ fresh: true });
  } catch (error) {
    finishOperation(operation, String(error), true);
    reportError(error);
  }
}

/** The folder link on show in «Enlace para compartir», to remove it. */
let sharedFolderLink: number | null = null;

async function shareEntry(entry: FolderEntry | FileEntry) {
  if (cantAddress(entry)) return;
  const { id, splitPath } = addressOf(entry);
  const operation = queueOperation("cli", entry.name, "Creando el enlace…");
  try {
    const link = await invoke<SharedLink>("share_entry", { id, splitPath });
    finishOperation(operation, "Enlace creado");
    sharedFolderLink = link.folder ? link.id : null;
    $("#share-what").textContent = `«${entry.name}»`;
    ($("#share-url") as HTMLInputElement).value = link.url;
    $("#share-error").textContent = "";
    $("#share-remove").classList.toggle("hidden", !link.folder);
    $("#share-modal").classList.remove("hidden");
    ($("#share-url") as HTMLInputElement).select();
  } catch (error) {
    finishOperation(operation, String(error), true);
    reportError(error);
  }
}

function hideShare() {
  $("#share-modal").classList.add("hidden");
  sharedFolderLink = null;
}

/** Copy the text of `input`, or leave it selected to copy by hand. */
async function copyFrom(input: HTMLInputElement) {
  input.select();
  try {
    await navigator.clipboard.writeText(input.value);
    toast("Enlace copiado", "success");
  } catch {
    toast("Pulsa ⌘C para copiar el enlace seleccionado.", "error");
  }
}

async function removeSharedLink(linkId: number): Promise<boolean> {
  try {
    await invoke("unshare_link", { linkId });
    toast("El enlace ya no funciona", "success");
    return true;
  } catch (error) {
    reportError(error);
    return false;
  }
}

/** «Enlaces compartidos»: the folders and files with a public link. */
/** The links listed, the ones still there, and the ones ticked. */
const shares = {
  links: [] as FolderLink[],
  remaining: new Set<number>(),
  selected: new Set<number>(),
  busy: false,
};

async function openShares() {
  const list = $("#shares-list");
  listState(list, "loading", "Leyendo los enlaces…");
  $("#shares-error").textContent = "";
  $("#shares-tools").classList.add("hidden");
  $("#shares-modal").classList.remove("hidden");
  shares.links = [];
  shares.remaining.clear();
  shares.selected.clear();
  let links: FolderLink[];
  try {
    links = await invoke<FolderLink[]>("list_shares");
  } catch (error) {
    listState(list, "alert", "No se pudieron leer los enlaces.", "Vuelve a abrir esta ventana en un momento.");
    $("#shares-error").textContent = String(error).split("\n")[0];
    return;
  }
  shares.links = links;
  shares.remaining = new Set(links.map((link) => link.id));
  list.replaceChildren();
  for (const link of links) list.appendChild(shareRow(link, () => {
    shares.remaining.delete(link.id);
    shares.selected.delete(link.id);
    summarizeShares();
  }));
  summarizeShares();
}

/** What is shared now, the tools for the ticked links, or the empty state. */
function summarizeShares() {
  const shown = shares.links.filter((link) => shares.remaining.has(link.id));
  const files = shown.filter((link) => link.target_kind === "file").length;
  const parts = [
    shown.length - files ? plural(shown.length - files, "carpeta", "carpetas") : "",
    files ? `${files} de archivos` : "",
  ].filter(Boolean);
  $("#shares-summary").textContent = shown.length
    ? `${plural(shown.length, "enlace", "enlaces")}: ${parts.join(" y ")}. Quien tenga un enlace puede ver lo que hay en él.`
    : "Carpetas y archivos con un enlace público: quien lo tenga puede verlos.";
  $("#shares-tools").classList.toggle("hidden", !shown.length);
  if (!shown.length) {
    listState($("#shares-list"), "link", "No hay nada compartido.", "Selecciona una carpeta o unas fotos y pulsa «Compartir».");
  }
  renderSharesTools();
}

function renderSharesTools() {
  const count = shares.selected.size;
  const copy = $("#shares-copy") as HTMLButtonElement;
  const remove = $("#shares-remove") as HTMLButtonElement;
  copy.disabled = shares.busy || !count;
  copy.textContent = count > 1 ? `Copiar ${count} enlaces` : "Copiar enlace";
  if (!remove.classList.contains("working")) {
    remove.disabled = shares.busy || !count;
    remove.textContent = count > 1 ? `Dejar de compartir ${count}` : "Dejar de compartir";
  }
  const all = $("#shares-all") as HTMLInputElement;
  all.disabled = shares.busy || !shares.remaining.size;
  all.checked = !!shares.remaining.size && count === shares.remaining.size;
  all.indeterminate = count > 0 && count < shares.remaining.size;
  for (const row of document.querySelectorAll<HTMLElement>("#shares-list .share-item")) {
    const box = row.querySelector<HTMLInputElement>(".share-check");
    const ticked = shares.selected.has(Number(row.dataset.id));
    row.classList.toggle("selected", ticked);
    if (box) {
      box.checked = ticked;
      box.disabled = shares.busy;
    }
  }
}

function selectAllShares(on: boolean) {
  shares.selected = on ? new Set(shares.remaining) : new Set();
  renderSharesTools();
}

/** The ticked links' URLs, one a line, to paste anywhere. */
async function copySelectedShares() {
  const urls = shares.links.filter((link) => shares.selected.has(link.id)).map((link) => link.url);
  if (!urls.length) return;
  try {
    await navigator.clipboard.writeText(urls.join("\n"));
    toast(urls.length === 1 ? "Enlace copiado" : `${urls.length} enlaces copiados`, "success");
  } catch {
    $("#shares-error").textContent = "No se han podido copiar los enlaces.";
  }
}

/** Remove the ticked links, one after another; each row goes as it's done. */
async function removeSelectedShares() {
  const ids = [...shares.selected];
  if (!ids.length || shares.busy) return;
  const ok = await confirm(
    ids.length === 1
      ? "¿Dejar de compartir este enlace? Quien lo tenga ya no podrá abrirlo, y el mismo enlace no se puede recuperar."
      : `¿Dejar de compartir ${ids.length} enlaces? Quien los tenga ya no podrá abrirlos, y no se pueden recuperar.`,
    { title: "Dejar de compartir", kind: "warning" },
  );
  if (!ok) return;
  shares.busy = true;
  const button = $("#shares-remove") as HTMLButtonElement;
  const spinner = document.createElement("span");
  spinner.className = "btn-spinner";
  button.replaceChildren(spinner, "Quitando…");
  button.classList.add("working");
  button.disabled = true;
  $("#shares-error").textContent = "";
  renderSharesTools();
  const rowOf = (id: number) => document.querySelector<HTMLElement>(`#shares-list .share-item[data-id="${id}"]`);
  for (const id of ids) rowOf(id)?.classList.add("working");
  let removed = 0;
  const errors: string[] = [];
  for (const id of ids) {
    const row = rowOf(id);
    try {
      await invoke("unshare_link", { linkId: id });
      removed++;
      shares.remaining.delete(id);
      shares.selected.delete(id);
      row?.classList.add("gone");
      setTimeout(() => row?.remove(), 260);
    } catch (error) {
      row?.classList.remove("working");
      errors.push(String(error).split("\n")[0]);
      if (isSessionError(String(error))) {
        reportError(error);
        break;
      }
    }
  }
  for (const id of ids) rowOf(id)?.classList.remove("working");
  shares.busy = false;
  button.classList.remove("working");
  if (removed) toast(removed === 1 ? "El enlace ya no funciona" : `${removed} enlaces ya no funcionan`, "success");
  if (errors.length) $("#shares-error").textContent = `${plural(errors.length, "enlace no se ha quitado", "enlaces no se han quitado")}: ${errors[0]}`;
  setTimeout(summarizeShares, 270);
  renderSharesTools();
}

/** One link: what it shows, and buttons to copy or remove it. */
function shareRow(link: FolderLink, removed: () => void): HTMLElement {
  const row = document.createElement("div");
  row.className = "share-item";
  row.dataset.id = String(link.id);
  const box = document.createElement("input");
  box.type = "checkbox";
  box.className = "share-check";
  const toggle = () => {
    if (shares.busy) return;
    if (shares.selected.has(link.id)) shares.selected.delete(link.id);
    else shares.selected.add(link.id);
    renderSharesTools();
  };
  box.addEventListener("change", toggle);
  // A click on the row ticks it too, not on its buttons.
  row.addEventListener("click", (event) => {
    if ((event.target as HTMLElement).closest("button, input")) return;
    toggle();
  });
  const files = link.target_kind === "file";
  const count = link.count ?? 1;
  const picture = document.createElement("span");
  picture.className = `share-thumb${files ? " kind-photos" : ""}`;
  picture.appendChild(icon(files ? "photo" : "folder", 20));
  if (files && link.thumbnail) {
    const image = new Image();
    image.alt = "";
    image.decoding = "async";
    image.referrerPolicy = "no-referrer";
    // Only once it opens: a link O2 no longer signs leaves the icon.
    image.onload = () => {
      picture.querySelector("svg")?.replaceWith(image);
      picture.classList.add("has-image");
    };
    image.src = link.thumbnail;
  }
  if (files && count > 1) {
    const more = document.createElement("span");
    more.className = "share-count";
    more.textContent = `${count}`;
    more.title = plural(count, "archivo", "archivos");
    picture.appendChild(more);
  }
  const text = document.createElement("span");
  text.className = "share-text";
  const name = document.createElement("span");
  name.className = "share-path";
  const detail = document.createElement("span");
  detail.className = "share-detail";
  if (files) {
    name.textContent = link.foldername
      ? count > 1 ? `${link.foldername} y ${plural(count - 1, "más", "más")}` : link.foldername
      : plural(count, "archivo", "archivos");
    const day = link.created ? new Date(link.created) : null;
    detail.textContent = [
      plural(count, "archivo", "archivos"),
      day && !Number.isNaN(day.getTime())
        ? `compartido el ${day.toLocaleDateString("es-ES", { dateStyle: "medium" })}`
        : "",
    ].filter(Boolean).join(" · ");
  } else {
    name.textContent = link.path ?? link.foldername ?? link.url;
    detail.textContent = ["Carpeta", link.uses != null ? plural(link.uses, "visita", "visitas") : ""]
      .filter(Boolean).join(" · ");
  }
  name.title = name.textContent ?? "";
  const url = document.createElement("span");
  url.className = "share-url";
  url.textContent = link.url.replace(/^https?:\/\//, "");
  url.title = link.url;
  text.append(name, detail, url);

  const actions = document.createElement("span");
  actions.className = "share-actions";
  const copy = document.createElement("button");
  copy.type = "button";
  copy.className = "icon-btn";
  copy.title = "Copiar el enlace";
  copy.setAttribute("aria-label", `Copiar el enlace de ${name.textContent}`);
  copy.appendChild(icon("copy", 17));
  copy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(link.url);
      copy.replaceChildren(icon("check", 17));
      copy.classList.add("done");
      setTimeout(() => {
        copy.replaceChildren(icon("copy", 17));
        copy.classList.remove("done");
      }, 1500);
    } catch {
      toast(link.url, "success", 10000);
    }
  });
  const remove = document.createElement("button");
  remove.type = "button";
  remove.className = "icon-btn danger";
  remove.title = "Dejar de compartir";
  remove.setAttribute("aria-label", `Dejar de compartir ${name.textContent}`);
  remove.appendChild(icon("unlink", 17));
  remove.addEventListener("click", async () => {
    if (shares.busy) return;
    const ok = await confirm(
      "¿Dejar de compartir este enlace? Quien lo tenga ya no podrá abrirlo, y el mismo enlace no se puede recuperar.",
      { title: "Dejar de compartir", kind: "warning" },
    );
    if (!ok) return;
    remove.disabled = true;
    row.classList.add("busy");
    if (await removeSharedLink(link.id)) {
      row.remove();
      removed();
    } else {
      remove.disabled = false;
      row.classList.remove("busy");
    }
  });
  actions.append(copy, remove);
  box.setAttribute("aria-label", `Seleccionar ${name.textContent}`);
  row.append(box, picture, text, actions);
  return row;
}

function hideShares() {
  $("#shares-modal").classList.add("hidden");
}

// ---------- Papelera ----------

/** What the trash has, and what is ticked (`kind:id`). */
let trash: {
  items: TrashItem[];
  selected: Set<string>;
  busy: boolean;
  /** The button whose action is running, and what it says meanwhile. */
  working?: { button: string; label: string };
} = {
  items: [],
  selected: new Set(),
  busy: false,
};

/** How many days O2 keeps what is in the trash, if it says. */
let trashDays: number | null = null;

const trashKey = (item: TrashItem) => `${item.kind}:${item.id}`;

async function openTrash() {
  $("#trash-modal").classList.remove("hidden");
  await loadTrash();
}

function hideTrash() {
  $("#trash-modal").classList.add("hidden");
}

async function loadTrash(quiet = false) {
  const list = $("#trash-list");
  // After an action the rows left stay until the new list replaces them.
  if (!quiet) listState(list, "loading", "Leyendo la papelera…");
  $("#trash-summary").textContent = "";
  // After an action, its error (if any) stays, and so does what is still
  // ticked and still there.
  const kept = quiet ? trash.selected : new Set<string>();
  if (!quiet) $("#trash-error").textContent = "";
  trash = { items: [], selected: new Set(), busy: false };
  renderTrashTools();
  try {
    const listing = await invoke<TrashListing>("trash_list");
    trash.items = listing.items.sort((a, b) => (b.deleted ?? "").localeCompare(a.deleted ?? ""));
    trash.selected = new Set(trash.items.map(trashKey).filter((key) => kept.has(key)));
    const days = listing.trash_expiry_minutes ? Math.round(listing.trash_expiry_minutes / 1440) : null;
    $("#trash-summary").textContent =
      (listing.items.length
        ? `${plural(listing.items.length, "elemento", "elementos")} · ${formatSize(listing.trash_size)}.`
        : "La papelera está vacía.") +
      (days ? ` O2 borra para siempre lo que lleva ${days} días aquí.` : "") +
      " Las carpetas de la papelera cuentan para el límite de unas 10.000 carpetas." +
      (listing.truncated ? " La lista no está completa." : "");
    trashDays = days;
    renderTrashList();
  } catch (error) {
    listState(list, "alert", "No se pudo leer la papelera.", "Vuelve a abrirla en un momento.");
    $("#trash-error").textContent = String(error).split("\n")[0];
  }
}

function renderTrashList() {
  const list = $("#trash-list");
  list.replaceChildren();
  if (!trash.items.length) {
    listState(
      list,
      "trash",
      "La papelera está vacía.",
      trashDays
        ? `Lo que borres se queda aquí ${trashDays} días: hasta entonces puedes restaurarlo.`
        : "Lo que borres se queda aquí un tiempo: hasta entonces puedes restaurarlo.",
    );
  }
  for (const item of trash.items) {
    const row = document.createElement("label");
    row.className = "share-item trash-item";
    row.dataset.key = trashKey(item);
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = trash.selected.has(trashKey(item));
    box.disabled = trash.busy;
    box.setAttribute("aria-label", `Seleccionar ${item.name || item.id}`);
    box.addEventListener("change", () => {
      if (box.checked) trash.selected.add(trashKey(item));
      else trash.selected.delete(trashKey(item));
      renderTrashTools();
    });
    const [glyph, tone]: [IconName, string] =
      item.kind === "folder"
        ? ["folder", ""]
        : item.mediatype === "picture"
          ? ["photo", "kind-photos"]
          : item.mediatype === "video"
            ? ["video", "kind-videos"]
            : item.mediatype === "audio"
              ? ["music", "kind-music"]
              : ["file", "kind-other"];
    const picture = document.createElement("span");
    picture.className = `share-thumb ${tone}`.trim();
    picture.appendChild(icon(glyph, 18));
    const text = document.createElement("span");
    text.className = "share-text";
    const name = document.createElement("span");
    name.className = "share-path";
    name.textContent = item.name || String(item.id);
    name.title = name.textContent;
    const detail = document.createElement("span");
    detail.className = "share-detail";
    const parts = [item.kind === "folder" ? "Carpeta, con todo lo que tenía" : ""];
    if (item.size != null) parts.push(formatSize(item.size));
    if (item.deleted) parts.push(`borrado ${formatDate(item.deleted)}`);
    detail.textContent = parts.filter(Boolean).join(" · ");
    text.append(name, detail);
    row.append(box, picture, text);
    // How long it has left before O2 deletes it for good.
    const left = item.expires ? Math.ceil((Date.parse(item.expires) - Date.now()) / 86_400_000) : NaN;
    if (Number.isFinite(left)) {
      const chip = document.createElement("span");
      chip.className = `trash-left${left <= 3 ? " soon" : ""}`;
      chip.textContent = left <= 0 ? "hoy" : left === 1 ? "1 día" : `${left} días`;
      chip.title = `O2 lo borra para siempre el ${formatDate(item.expires!)}`;
      row.appendChild(chip);
    }
    list.appendChild(row);
  }
  renderTrashTools();
}

function renderTrashTools() {
  const count = trash.selected.size;
  const restore = $("#trash-restore") as HTMLButtonElement;
  const remove = $("#trash-delete") as HTMLButtonElement;
  restore.disabled = trash.busy || !count;
  remove.disabled = trash.busy || !count;
  restore.textContent = count > 1 ? `Restaurar ${count}` : "Restaurar";
  remove.textContent = count > 1 ? `Borrar ${count} para siempre` : "Borrar para siempre";
  $("#trash-empty").textContent = "Vaciar papelera";
  for (const button of [restore, remove, $("#trash-empty")]) button.classList.remove("working");
  if (trash.busy && trash.working) {
    const button = $(trash.working.button);
    const spinner = document.createElement("span");
    spinner.className = "btn-spinner";
    button.replaceChildren(spinner, trash.working.label);
    button.classList.add("working");
  }
  ($("#trash-empty") as HTMLButtonElement).disabled = trash.busy || !trash.items.length;
  const all = $("#trash-all") as HTMLInputElement;
  all.disabled = trash.busy || !trash.items.length;
  all.checked = !!trash.items.length && count === trash.items.length;
}

function selectedTrash(): { id: number; kind: string }[] {
  return trash.items
    .filter((item) => trash.selected.has(trashKey(item)))
    .map((item) => ({ id: item.id, kind: item.kind }));
}

/** Run a trash action with the buttons off and the rows it is about
 * pulsing; they fold away when it is done, then the list is read again. */
async function trashAction(
  /** Its work; what failed, as `kind:id`, stays in the list. */
  work: () => Promise<string[] | void>,
  working: { button: string; label: string },
  keys: string[],
) {
  trash.busy = true;
  trash.working = working;
  renderTrashTools();
  $("#trash-error").textContent = "";
  const rows = [...document.querySelectorAll<HTMLElement>("#trash-list .trash-item")];
  const wanted = new Set(keys);
  const affected = rows.filter((row) => wanted.has(row.dataset.key ?? ""));
  for (const row of rows) {
    row.querySelector("input")!.disabled = true;
    row.classList.toggle("working", wanted.has(row.dataset.key ?? ""));
  }
  let done = false;
  let failed = new Set<string>();
  try {
    failed = new Set((await work()) ?? []);
    done = true;
  } catch (error) {
    if (isSessionError(String(error))) {
      trash.busy = false;
      trash.working = undefined;
      hideTrash();
      reportError(error);
      return;
    }
    $("#trash-error").textContent = String(error).split("\n")[0];
  } finally {
    trash.busy = false;
    trash.working = undefined;
    void refreshQuota();
  }
  const gone = affected.filter((row) => !failed.has(row.dataset.key ?? ""));
  if (done && gone.length) {
    for (const row of gone) row.classList.add("gone");
    await new Promise((resolve) => setTimeout(resolve, 260));
  }
  // Only what went is unticked: what failed stays ticked, to try again.
  if (done) for (const key of wanted) if (!failed.has(key)) trash.selected.delete(key);
  for (const row of rows) row.classList.remove("working");
  await loadTrash(true);
}

/** What failed of an action, as `kind:id`. */
const failedTrash = (outcome: TrashOutcome) =>
  outcome.failed.flatMap((item) => (item.kind && item.id != null ? [`${item.kind}:${item.id}`] : []));

function reportTrashOutcome(outcome: TrashOutcome, did: string) {
  const failed = outcome.failed.length;
  toast(
    `${plural(outcome.done.length, "elemento", "elementos")} ${did}` +
      (failed ? `; ${failed} no: ${outcome.failed[0]?.error ?? ""}` : "") +
      (outcome.warnings.length ? `. ${outcome.warnings[0]}` : ""),
    failed ? "error" : "success",
    failed || outcome.warnings.length ? 10000 : undefined,
  );
}

async function restoreTrash() {
  const items = selectedTrash();
  if (!items.length) return;
  await trashAction(
    async () => {
      const outcome = await invoke<TrashOutcome>("trash_restore", { items });
      reportTrashOutcome(outcome, outcome.done.length === 1 ? "restaurado" : "restaurados");
      // They're back in their folders.
      void refresh({ fresh: true });
      return failedTrash(outcome);
    },
    { button: "#trash-restore", label: "Restaurando…" },
    [...trash.selected],
  );
}

async function deleteTrash() {
  const items = selectedTrash();
  if (!items.length) return;
  const ok = await confirm(
    `¿Borrar para siempre ${plural(items.length, "elemento", "elementos")} de la papelera? No se puede deshacer.`,
    { title: "Borrar para siempre", kind: "warning" },
  );
  if (!ok) return;
  await trashAction(
    async () => {
      const outcome = await invoke<TrashOutcome>("trash_delete", { items });
      reportTrashOutcome(outcome, "borrados para siempre");
      return failedTrash(outcome);
    },
    { button: "#trash-delete", label: "Borrando…" },
    [...trash.selected],
  );
}

async function emptyTrash() {
  const ok = await confirm(
    "¿Vaciar la papelera? Todo lo que hay en ella se borra para siempre y no se puede deshacer. Así se libera también el hueco de sus carpetas.",
    { title: "Vaciar papelera", kind: "warning" },
  );
  if (!ok) return;
  await trashAction(
    async () => {
      const emptied = await invoke<TrashEmptied>("trash_empty");
      const stuck = emptied.not_deleted;
      const first = stuck[0];
      toast(
        `Papelera vacía: ${plural(emptied.folders, "carpeta", "carpetas")} y ${plural(emptied.files, "archivo", "archivos")}` +
          (emptied.freed != null ? `, ${formatSize(emptied.freed)}` : "") +
          (first
            ? `. ${stuck.length === 1 ? "Queda 1 que O2 no ha borrado" : `Quedan ${stuck.length} que O2 no ha borrado`} (${first.name}: ${first.error}).`
            : "."),
        first ? "error" : "success",
        10000,
      );
    },
    { button: "#trash-empty", label: "Vaciando…" },
    trash.items.map(trashKey),
  );
}

function createFolder() {
  // Moments, places, music and documents aren't folders.
  if (groupedView()) return;
  // Virtual views create in the root, like their uploads.
  const where = currentCrumb().virtual ? [ROOT] : state.stack;
  $("#folder-where").textContent = `En ${where.map((crumb) => crumb.name).join(" › ")}`;
  const input = $("#folder-name") as HTMLInputElement;
  input.value = "";
  $("#folder-error").textContent = "";
  $("#folder-modal").classList.remove("hidden");
  input.focus();
}

function hideFolderModal() {
  $("#folder-modal").classList.add("hidden");
}

async function submitFolder(event: SubmitEvent) {
  event.preventDefault();
  const crumb = currentCrumb();
  const name = ($("#folder-name") as HTMLInputElement).value.trim();
  const error = $("#folder-error");
  if (!name) {
    error.textContent = "Escribe un nombre.";
    return;
  }
  if (name.includes("/")) {
    error.textContent = "El nombre no puede llevar «/».";
    return;
  }
  const here = crumb.virtual ? state.rootFolders : (state.listing?.folders ?? []);
  if (here.some((folder) => folder.name === name)) {
    error.textContent = "Ya hay una carpeta con ese nombre aquí.";
    return;
  }

  const button = $("#folder-create") as HTMLButtonElement;
  button.disabled = true;
  button.textContent = "Creando…";
  error.textContent = "";
  try {
    const created = await invoke<CreatedFolder>("create_folder", {
      parentId: crumb.id,
      parentPath: crumb.path,
      name,
    });
    const folder = created.folder;
    if (created.created) {
      knownEmptyFolders.set(folder.id, Date.now() + EMPTY_FOLDER_GRACE_MS);
    }
    hideFolderModal();
    toast(`Carpeta «${name}» creada`, "success");
    // Virtual views create at the root, so that is the view to remember.
    const view = crumb.virtual ? crumbKey(ROOT) : crumbKey(crumb);
    rememberFolderAdd(view, folder);
    // A new folder only changes this view. Inserting it avoids the full
    // `ls` (up to a minute on a large account) the old refresh triggered.
    if (crumb.virtual) {
      if (!state.rootFolders.some((item) => item.id === folder.id)) {
        state.rootFolders.push(folder);
      }
    } else if (listingView === view && state.listing) {
      if (!state.listing.folders.some((item) => item.id === folder.id)) {
        state.listing.folders.push(folder);
      }
      if (atRoot() && !state.rootFolders.some((item) => item.id === folder.id)) {
        state.rootFolders.push(folder);
      }
    } else if (!state.listing && crumbKey(currentCrumb()) === view) {
      // The first listing is still loading (it can take a minute on a large
      // account). Show the folder that was just created instead of a spinner.
      state.listing = {
        path: crumb.path,
        folders: [folder],
        files: [],
        warnings: [],
        virtual_folders: [],
        stale: false,
      };
      if (atRoot() && !state.rootFolders.some((item) => item.id === folder.id)) {
        state.rootFolders.push(folder);
      }
    }
    // The table keeps its own sorted view of the listing; invalidate it so
    // the folder appears now, not after the next refresh.
    entriesCache.listing = null;
    renderPlaces();
    renderListing();
  } catch (err) {
    const message = String(err);
    if (isSessionError(message)) {
      hideFolderModal();
      reportError(err);
    } else {
      error.textContent = message;
    }
  } finally {
    button.disabled = false;
    button.textContent = "Crear";
  }
}

async function startLogin() {
  $("#login-btn").setAttribute("disabled", "true");
  setLoginStatus("Abriendo la ventana de login de O2…");
  try {
    const status = await invoke<SessionStatus>("login");
    state.session = status;
    renderSession();
    if (!status.logged_in) {
      setLoginStatus(
        "El CLI no ha confirmado la sesión. Vuelve a intentarlo.",
        "error",
      );
      return;
    }
    hideLoginModal();
    // Maybe another account: what was kept of the last one goes.
    home = null;
    lastQuota = null;
    thumbnails.clear();
    videoLinks = null;
    toast("Sesión iniciada", "success");
    resumeQueueAfterLogin();
    await refresh({ fresh: true });
  } catch (error) {
    setLoginStatus(String(error), "error");
  } finally {
    $("#login-btn").removeAttribute("disabled");
  }
}

// ---------- Settings ----------

/** What the app keeps on disk, in bytes (`local_cache.rs`). */
interface CacheUsage {
  listings: number;
  temporary: number;
  manifests: number;
  webview: number;
}

function showCacheUsage(usage: CacheUsage) {
  const total = usage.listings + usage.temporary + usage.manifests + usage.webview;
  fillDetails($("#settings-cache-info"), [
    ["Listados de carpetas", formatSize(usage.listings)],
    ["Transferencias a medias", formatSize(usage.temporary)],
    ["Manifiestos de la biblioteca", formatSize(usage.manifests)],
    ["Miniaturas (del sistema)", formatSize(usage.webview)],
    ["Total", formatSize(total)],
  ]);
}

async function refreshCacheUsage() {
  try {
    showCacheUsage(await invoke<CacheUsage>("cache_usage"));
  } catch (error) {
    fillDetails($("#settings-cache-info"), [`No se pudo medir: ${String(error)}`]);
  }
}

async function clearCache() {
  const button = $("#settings-clear-cache") as HTMLButtonElement;
  button.disabled = true;
  try {
    showCacheUsage(await invoke<CacheUsage>("clear_cache"));
    toast("Caché vaciada", "success");
  } catch (error) {
    toast(`No se pudo vaciar la caché: ${String(error)}`, "error");
  } finally {
    button.disabled = false;
  }
}

function populateSettings() {
  void refreshCacheUsage();
  ($("#group-camera") as HTMLInputElement).checked = state.settings.group_camera;
  ($("#slideshow-music") as HTMLSelectElement).value = state.settings.slideshow_music || "forget-me-not";
  ($("#theme") as HTMLSelectElement).value = state.settings.theme || "auto";
  showMusicPreview();
  ($("#hash-non-media") as HTMLInputElement).checked = state.settings.hash_non_media;
  ($("#skip-empty-folders") as HTMLInputElement).checked = state.settings.skip_empty_folders ?? true;
  ($("#upload-limit") as HTMLInputElement).value = formatSpeedLimit(state.settings.upload_limit);
  ($("#download-limit") as HTMLInputElement).value = formatSpeedLimit(state.settings.download_limit);

  fillDetails($("#settings-app-info"), appVersion ? [["Versión", appVersion]] : []);

  const cliDetails = $("#settings-cli-info");
  if (state.cli?.available) {
    fillDetails(cliDetails, [
      ["Versión", `${state.cli.version} (mínima ${state.cli.minimum_version})`],
      ["Origen", CLI_SOURCES[state.cli.source] ?? state.cli.source],
      ["Ruta", state.cli.path, true],
      state.cli.supported
        ? ""
        : "El CLI es demasiado antiguo. Pulsa «Buscar actualización» para actualizarlo.",
    ]);
  } else {
    cliDetails.textContent =
      "CLI no instalado. Pulsa «Buscar actualización» para descargar la última versión.";
  }

  const stats = state.libraryStats;
  fillDetails(
    $("#settings-library"),
    stats
      ? [
          ["Archivos", `${plural(stats.files, "archivo", "archivos")} · ${formatSize(stats.bytes)}`],
          ["En O2", `${plural(stats.copies, "copia", "copias")} · ${plural(stats.devices, "dispositivo", "dispositivos")}`],
          ["Última sincronización", formatAgo(stats.last_sync)],
          stats.pending_snapshot ? "Hay cambios pendientes de subir a O2." : "",
        ]
      : ["Sin sincronizar todavía."],
  );

  const sessionDetails = $("#settings-session");
  if (state.session?.logged_in) {
    fillDetails(sessionDetails, [
      ["Estado", "Sesión activa"],
      state.session.phone ? ["Teléfono", state.session.phone] : "",
      state.session.storage ? ["Almacenamiento", storageLabel(state.session.storage)] : "",
      sessionStoredLabel(state.session.stored),
    ]);
  } else {
    sessionDetails.textContent = "No hay sesión iniciada.";
  }
  // One or the other: logging in again over an open session makes no sense.
  const loggedIn = !!state.session?.logged_in;
  $("#settings-login").classList.toggle("hidden", loggedIn);
  $("#settings-logout").classList.toggle("hidden", !loggedIn);
}

/** Where the session is kept, as Settings says it. */
function sessionStoredLabel(stored?: string | null): string {
  if (stored === "keychain") {
    const platform = navigator.userAgent;
    const keychain = /Mac/.test(platform)
      ? "el Llavero de macOS"
      : /Windows/.test(platform)
        ? "el Administrador de credenciales de Windows"
        : "el llavero del sistema";
    return `Guardada en ${keychain}`;
  }
  if (stored === "file") return "Guardada en un archivo de la configuración del CLI (auth.json)";
  return "";
}

/** A speed limit (bytes a second) as Settings shows it, in MB/s. */
function formatSpeedLimit(limit?: number | null): string {
  if (!limit) return "";
  return (limit / 1e6).toLocaleString("es-ES", { maximumFractionDigits: 2, useGrouping: false });
}

/** Keep a speed input to `cleanSpeedText`, the caret where it was. */
function numericSpeedInput(input: HTMLInputElement) {
  input.addEventListener("input", () => {
    const clean = cleanSpeedText(input.value);
    if (clean === input.value) return;
    const caret = input.selectionStart ?? clean.length;
    const removed = input.value.length - clean.length;
    input.value = clean;
    const at = Math.max(0, Math.min(clean.length, caret - removed));
    input.setSelectionRange(at, at);
  });
}

/** A speed limit typed in MB/s ("2,5" or "2.5"), in bytes a second; null
 * for none. Throws if it isn't one. */
function parseSpeedLimit(text: string, what: string): number | null {
  const value = text.trim().replace(",", ".");
  if (!value) return null;
  const mb = Number(value);
  if (!Number.isFinite(mb) || mb < 0) throw new Error(`El límite de ${what} no es un número de MB/s.`);
  if (mb === 0) return null;
  if (mb < 0.02) throw new Error(`El límite de ${what} más bajo es 0,02 MB/s.`);
  return Math.round(mb * 1e6);
}

async function saveSettings() {
  const groupCamera = ($("#group-camera") as HTMLInputElement).checked;
  const hashNonMedia = ($("#hash-non-media") as HTMLInputElement).checked;
  const skipEmptyFolders = ($("#skip-empty-folders") as HTMLInputElement).checked;
  const slideshowMusic = ($("#slideshow-music") as HTMLSelectElement).value;
  try {
    const uploadLimit = parseSpeedLimit(($("#upload-limit") as HTMLInputElement).value, "subida");
    const downloadLimit = parseSpeedLimit(($("#download-limit") as HTMLInputElement).value, "descarga");
    state.settings = await invoke<Settings>("save_settings", {
      settings: {
        group_camera: groupCamera,
        hash_non_media: hashNonMedia,
        skip_empty_folders: skipEmptyFolders,
        slideshow_music: slideshowMusic,
        theme: state.settings.theme ?? "auto",
        upload_limit: uploadLimit,
        download_limit: downloadLimit,
      },
    });
    ($("#upload-limit") as HTMLInputElement).value = formatSpeedLimit(state.settings.upload_limit);
    ($("#download-limit") as HTMLInputElement).value = formatSpeedLimit(state.settings.download_limit);
    toast("Ajustes guardados", "success");
    // The root view changes as soon as grouping is toggled. If we are inside
    // a virtual view and grouping is turned off, go back to the root.
    const inCamera = state.stack.some((c) => c.virtual?.startsWith("camera"));
    if (inCamera && !state.settings.group_camera) {
      navigate([ROOT]);
    } else if (state.stack.length === 1) {
      await refresh();
    } else {
      renderPlaces();
    }
  } catch (error) {
    toast(error instanceof Error ? error.message : String(error), "error");
  }
}

async function syncUploadLibrary(reconcile: boolean) {
  const syncButton = $("#settings-library-sync") as HTMLButtonElement;
  const reconcileButton = $("#settings-library-reconcile") as HTMLButtonElement;
  const forgetButton = $("#settings-library-forget") as HTMLButtonElement;
  const indexButton = $("#settings-library-index") as HTMLButtonElement;
  syncButton.disabled = true;
  reconcileButton.disabled = true;
  forgetButton.disabled = true;
  indexButton.disabled = true;
  const details = $("#settings-library");
  details.textContent = reconcile ? "Reconciliando con O2…" : "Sincronizando biblioteca…";
  const operation = queueOperation(
    "library",
    reconcile ? "Reconciliar biblioteca" : "Sincronizar biblioteca",
    reconcile ? "Reconciliando con O2…" : "Sincronizando biblioteca…",
  );
  try {
    const stats = reconcile
      ? await invoke<LibraryStats>("library_reconcile")
      : await invoke<LibraryStats>("library_sync", { force: true });
    state.libraryStats = stats;
    finishOperation(operation, "Biblioteca actualizada");
    toast(
      reconcile
        ? "Biblioteca reconciliada con O2"
        : `Biblioteca sincronizada: ${plural(stats.files, "archivo", "archivos")}`,
      "success",
    );
  } catch (error) {
    finishOperation(operation, String(error), true);
    reportError(error);
  } finally {
    syncButton.disabled = false;
    reconcileButton.disabled = false;
    forgetButton.disabled = false;
    indexButton.disabled = false;
    populateSettings();
  }
}

async function forgetUploadLibrary() {
  const syncButton = $("#settings-library-sync") as HTMLButtonElement;
  const reconcileButton = $("#settings-library-reconcile") as HTMLButtonElement;
  const forgetButton = $("#settings-library-forget") as HTMLButtonElement;
  const indexButton = $("#settings-library-index") as HTMLButtonElement;
  const ok = await confirm(
    "Se borrarán los hashes y los snapshots de este equipo en O2. Los snapshots de otros equipos se conservarán y se volverán a sincronizar. ¿Olvidar la biblioteca de este equipo?",
    {
      title: "Olvidar biblioteca",
      kind: "warning",
    },
  );
  if (!ok) return;

  syncButton.disabled = true;
  reconcileButton.disabled = true;
  forgetButton.disabled = true;
  indexButton.disabled = true;
  const details = $("#settings-library");
  details.textContent = "Olvidando la biblioteca de este equipo…";
  const operation = queueOperation(
    "library",
    "Olvidar biblioteca",
    "Borrando snapshots de este equipo…",
  );
  try {
    const stats = await invoke<LibraryStats>("library_forget");
    state.libraryStats = stats;
    finishOperation(operation, "Biblioteca olvidada");
    toast("Biblioteca olvidada en este equipo", "success");
  } catch (error) {
    finishOperation(operation, String(error), true);
    reportError(error);
  } finally {
    syncButton.disabled = false;
    reconcileButton.disabled = false;
    forgetButton.disabled = false;
    indexButton.disabled = false;
    populateSettings();
  }
}

async function indexLibraryManifests() {
  const syncButton = $("#settings-library-sync") as HTMLButtonElement;
  const reconcileButton = $("#settings-library-reconcile") as HTMLButtonElement;
  const forgetButton = $("#settings-library-forget") as HTMLButtonElement;
  const indexButton = $("#settings-library-index") as HTMLButtonElement;
  syncButton.disabled = true;
  reconcileButton.disabled = true;
  forgetButton.disabled = true;
  indexButton.disabled = true;
  const details = $("#settings-library");
  details.textContent = "Indexando manifiestos…";
  const before = state.libraryStats?.files ?? 0;
  const operation = queueOperation(
    "library",
    "Indexar manifiestos",
    "Leyendo manifiestos…",
  );
  try {
    const stats = await invoke<LibraryStats>("library_index_manifests");
    state.libraryStats = stats;
    finishOperation(operation, "Manifiestos indexados");
    const added = stats.files - before;
    toast(
      added > 0
        ? `Biblioteca ampliada con ${plural(added, "archivo", "archivos")} de manifiestos.`
        : "No hay manifiestos nuevos que indexar.",
      "success",
    );
  } catch (error) {
    finishOperation(operation, String(error), true);
    reportError(error);
  } finally {
    syncButton.disabled = false;
    reconcileButton.disabled = false;
    forgetButton.disabled = false;
    indexButton.disabled = false;
    populateSettings();
  }
}

/** Show a CLI release found on GitHub in Settings and, if it's newer, the
 * button to install it. */
function showCliRelease(release: CliRelease) {
  const result = $("#cli-update-result");
  const install = $("#settings-install-update");
  state.pendingRelease = release;
  if (release.update_available && release.latest && release.asset_url) {
    result.textContent = `Hay una versión nueva: ${release.latest} (actual: ${release.current}).`;
    install.textContent = `Actualizar CLI a ${release.latest}`;
    install.classList.remove("hidden");
  } else {
    result.textContent = release.latest
      ? `Estás al día (${release.current}). Última publicada: ${release.latest}.`
      : "No se pudo determinar la última versión.";
    install.classList.add("hidden");
  }
}

async function checkCliUpdate() {
  const result = $("#cli-update-result");
  result.textContent = "Consultando GitHub…";
  $("#settings-install-update").classList.add("hidden");
  try {
    showCliRelease(await invoke<CliRelease>("check_cli_update"));
  } catch (error) {
    result.textContent = String(error);
  }
}

/** Closes the notification of a new CLI, if it's showing. */
let dismissCliUpdateNotice: (() => void) | null = null;

/**
 * On startup, ask GitHub whether there's a newer CLI and, if there is, say
 * so with a button that opens Settings at «Actualizar CLI». Offline or
 * without an answer it says nothing. Not with `O2CLOUD_CLI`: that CLI was
 * chosen by hand, and one installed from Settings wouldn't replace it.
 */
async function notifyCliUpdate() {
  if (state.cli?.source === "env") return;
  let release: CliRelease;
  try {
    release = await invoke<CliRelease>("check_cli_update");
  } catch {
    return;
  }
  showCliRelease(release);
  if (!release.update_available || !release.latest || !release.asset_url) return;
  // Settings is already open (no CLI yet, or too old) with the button ready.
  if (!$("#settings-modal").classList.contains("hidden")) return;
  const current = state.cli?.available ? ` (tienes la ${release.current})` : "";
  dismissCliUpdateNotice = toast(
    `Hay una versión nueva del CLI de O2 Cloud: ${release.latest}${current}.`,
    "info",
    0,
    {
      label: "Abrir Ajustes para actualizar",
      run: () => openSettingsAt("#settings-install-update"),
    },
  );
}

/** Open Settings with focus on one of its controls. */
function openSettingsAt(selector: string) {
  const pane = $(selector).closest<HTMLElement>(".settings-section")?.dataset.pane;
  showSettings(pane != null ? Number(pane) : undefined);
  // Runs before the dialog's own focus handling, which then leaves it.
  window.setTimeout(() => {
    const target = $(selector);
    target.scrollIntoView({ block: "center" });
    target.focus();
  }, 0);
}

// ---------- Updates of the app itself ----------

/** The app's version, shown in Settings. */
let appVersion = "";
/** A newer version found by the last check, ready to install. */
let pendingAppUpdate: Update | null = null;
/** Closes the notification of a new app version, if it's showing. */
let dismissAppUpdateNotice: (() => void) | null = null;

/** Whether an operation that isn't a queued transfer (a delete, a library
 * sync, a CLI update) is still going on. */
function operationsRunning(): boolean {
  return [...state.queue.entries()].some(([id, item]) => !jobOf(id) && !isFinished(item));
}

/** Show the result of a check in Settings and, if there's a newer version,
 * the button to install it. */
function showAppUpdate(update: Update | null) {
  const result = $("#app-update-result");
  const install = $("#settings-install-app-update");
  pendingAppUpdate = update;
  if (update) {
    result.textContent = `Hay una versión nueva: ${update.version} (actual: ${update.currentVersion}).`;
    install.textContent = `Actualizar a ${update.version} y reiniciar`;
    install.classList.remove("hidden");
  } else {
    result.textContent = `Estás al día (${appVersion}).`;
    install.classList.add("hidden");
  }
}

async function checkAppUpdate() {
  const result = $("#app-update-result");
  result.textContent = "Consultando GitHub…";
  $("#settings-install-app-update").classList.add("hidden");
  try {
    showAppUpdate(await check());
  } catch (error) {
    result.textContent = `No se pudo comprobar: ${String(error)}`;
  }
}

/**
 * On startup, ask the latest release on GitHub whether there's a newer app
 * and, if there is, say so with a button that opens Settings at
 * «Actualizar y reiniciar». Offline or without an answer it says nothing.
 */
async function notifyAppUpdate() {
  let update: Update | null;
  try {
    update = await check();
  } catch {
    return;
  }
  showAppUpdate(update);
  if (!update) return;
  dismissAppUpdateNotice = toast(
    `Hay una versión nueva de O2 Cloud: ${update.version} (tienes la ${update.currentVersion}).`,
    "info",
    0,
    {
      label: "Abrir Ajustes para actualizar",
      run: () => openSettingsAt("#settings-install-app-update"),
    },
  );
}

/**
 * Download the new version, check its signature, install it and restart.
 * The transfer queue pauses first, since the restart (and on Windows the
 * installer) would cut what runs, and carries on after it. Not while
 * another operation runs.
 */
async function installAppUpdate() {
  const update = pendingAppUpdate;
  if (!update) return;
  const result = $("#app-update-result");
  if (operationsRunning()) {
    result.textContent =
      "Hay operaciones en curso (borrar, la biblioteca o el CLI). Cuando terminen, vuelve a pulsar «Actualizar».";
    return;
  }
  // Paused even if empty, and kept so, so nothing starts meanwhile (on
  // Windows the installer ends the app without a word to the CLI).
  const paused = queuePaused === null;
  updatingApp = true;
  const resumeQueue = () => {
    updatingApp = false;
    if (!paused) return;
    localStorage.removeItem(RESUME_AFTER_UPDATE);
    void invoke("queue_resume").catch(reportError);
  };
  if (paused) {
    localStorage.setItem(RESUME_AFTER_UPDATE, "1");
    try {
      await invoke("queue_pause");
    } catch (error) {
      updatingApp = false;
      localStorage.removeItem(RESUME_AFTER_UPDATE);
      result.textContent = `No se pudo pausar la cola: ${String(error)}`;
      return;
    }
    // Let the stopped CLI exit.
    await new Promise((resolve) => window.setTimeout(resolve, 1000));
  }
  const button = $("#settings-install-app-update") as HTMLButtonElement;
  button.disabled = true;
  dismissAppUpdateNotice?.();
  let total = 0;
  let received = 0;
  result.textContent = `Descargando ${update.version}…`;
  try {
    await update.downloadAndInstall((event) => {
      if (event.event === "Started") {
        total = event.data.contentLength ?? 0;
      } else if (event.event === "Progress") {
        received += event.data.chunkLength;
        result.textContent = total
          ? `Descargando ${update.version}… ${Math.min(100, Math.round((received * 100) / total))} %`
          : `Descargando ${update.version}… ${formatSize(received)}`;
      } else if (event.event === "Finished") {
        result.textContent = `Instalando ${update.version}…`;
      }
    });
  } catch (error) {
    result.textContent = `No se pudo actualizar: ${String(error)}`;
    button.disabled = false;
    resumeQueue();
    return;
  }
  // Installed. An operation started meanwhile goes on; the new version
  // starts with the next launch.
  if (operationsRunning()) {
    resumeQueue();
    result.textContent = `${update.version} instalada. Se usará al volver a abrir O2 Cloud.`;
    button.classList.add("hidden");
    button.disabled = false;
    pendingAppUpdate = null;
    return;
  }
  result.textContent = "Reiniciando…";
  await relaunch();
}

async function installCliUpdate() {
  const release = state.pendingRelease;
  if (!release?.latest || !release.asset_url) return;
  const result = $("#cli-update-result");
  result.textContent = `Descargando ${release.latest}…`;
  $("#settings-install-update").setAttribute("disabled", "true");
  const operation = queueOperation(
    "cli",
    `Actualizar CLI a ${release.latest}`,
    `Descargando ${release.latest}…`,
  );
  try {
    const info = await invoke<CliInfo>("install_cli_update", {
      version: release.latest,
      url: release.asset_url,
    });
    state.cli = info;
    // Installed: nothing left to update until the next check finds more.
    state.pendingRelease = null;
    $("#settings-install-update").classList.add("hidden");
    dismissCliUpdateNotice?.();
    populateSettings();
    result.textContent = `CLI actualizado a ${info.version}.`;
    finishOperation(operation, "CLI actualizado");
    toast("CLI actualizado", "success");
    if (!state.session?.logged_in) {
      hideSettings();
      showLoginModal();
      setLoginStatus("CLI instalado. Inicia sesión para continuar.");
    }
  } catch (error) {
    finishOperation(operation, String(error), true);
    result.textContent = String(error);
    toast(String(error), "error", 10000);
  } finally {
    $("#settings-install-update").removeAttribute("disabled");
  }
}

/** Nothing of an account stays on screen or in memory once it is gone:
 * its listing, its folders, Inicio, its quota, its links. */
function forgetAccountView() {
  state.listing = null;
  state.rootFolders = [];
  state.selected.clear();
  state.anchor = null;
  state.cursor = null;
  state.stack = [HOME];
  home = null;
  lastQuota = null;
  thumbnails.clear();
  videoLinks = null;
  rowByKey.clear();
  renderPlaces();
  renderPathbar();
  renderListing();
  renderHome();
}

async function logout() {
  try {
    await invoke("logout");
    // Signed links play without a session: nothing goes on after logout.
    if (slideshowOpen()) closeSlideshow();
    stopPlayer();
    tracks = [];
    allTracks = [];
    forgetAccountView();
    state.session = {
      logged_in: false,
      raw: "",
      phone: null,
      since: null,
      session: null,
      renews_silently: false,
      storage: null,
    };
    renderSession();
    populateSettings();
    toast("Sesión cerrada", "success");
    showLoginModal();
  } catch (error) {
    toast(String(error), "error");
  }
}

// ---------- Keyboard ----------

function isTyping(target: EventTarget | null): boolean {
  return (
    (target instanceof HTMLInputElement && target.type !== "checkbox") ||
    target instanceof HTMLTextAreaElement
  );
}

function onKeyDown(event: KeyboardEvent) {
  const mod = event.metaKey || event.ctrlKey;
  const key = event.key;
  const search = $("#search") as HTMLInputElement;
  // The slideshow and the viewer cover the window: no shortcut reaches
  // what's behind.
  if (slideshowOpen()) {
    slideshowKey(event);
    return;
  }
  if (viewerOpen()) {
    viewerKey(event);
    return;
  }
  // Enter on a button, link or map marker presses it, as everywhere.
  const target = event.target as HTMLElement | null;
  if (
    key === "Enter" &&
    target?.closest("button, a[href], [role=button], .leaflet-marker-icon, select")
  ) {
    return;
  }

  if (key === "Escape") {
    // What is on top first: a dialog covers the transfers popover (the
    // duplicate check opens it right before asking).
    if (menuOpen()) hideMenu();
    else if (anyModalOpen()) {
      if (conflictResolve) {
        // Cancel the duplicate prompt but leave the Photos view open.
        finishLibraryConflict("cancel");
      } else if (uploadConflictResolve) {
        // Escape ignores them all, ticked or not.
        for (const box of conflictBoxes("#upload-conflict-list")) box.checked = false;
        finishUploadConflicts();
      } else {
        hideSettings();
        hideFolderModal();
        hideRename();
        hideMergePeople();
        hideMove();
        hideShare();
        hideShares();
        hideTrash();
        hidePhotos();
        if (state.session?.logged_in) hideLoginModal();
      }
    } else if (transfersOpen()) closeTransfers();
    else if (event.target === search && search.value) {
      search.value = "";
      state.filter = "";
      renderListing();
    } else if (event.target === search) search.blur();
    else if (state.selected.size) clearSelection();
    return;
  }
  if (anyModalOpen()) return;
  if (menuOpen() && (key === "ArrowDown" || key === "ArrowUp")) {
    event.preventDefault();
    moveMenuFocus(key === "ArrowDown" ? 1 : -1);
    return;
  }
  if (mod && key.toLowerCase() === "r") {
    event.preventDefault();
    void refresh({ fresh: true });
    return;
  }
  if (mod && key.toLowerCase() === "f") {
    event.preventDefault();
    search.focus();
    search.select();
    return;
  }
  if (isTyping(event.target)) return;

  if (mod && event.shiftKey && key.toLowerCase() === "n") {
    event.preventDefault();
    createFolder();
  } else if (mod && key.toLowerCase() === "a") {
    event.preventDefault();
    selectAll();
  } else if (mod && (key === "ArrowUp" || key === "[")) {
    event.preventDefault();
    goUp();
  } else if (key === "Enter" || (mod && key === "ArrowDown")) {
    event.preventDefault();
    openSelection();
  } else if (key === "Delete" || (mod && key === "Backspace")) {
    event.preventDefault();
    void trashEntries(selectedEntries());
  } else if (!mod && (key === "ArrowDown" || key === "ArrowUp")) {
    event.preventDefault();
    moveSelection(key === "ArrowDown" ? 1 : -1, event.shiftKey);
  } else if (!mod && key === " ") {
    // Space: a preview, as Quick Look.
    const files = selectedEntries().filter((e): e is FileEntry => e.kind === "file");
    if (files.length === 1 && previewable(files[0].file)) {
      event.preventDefault();
      openViewer(files[0].file);
    }
  }
}

// ---------- Start ----------

/** Replace the macOS-only symbols in tooltips and the shortcuts panel. */
function applyPlatformLabels() {
  if (IS_MAC) return;
  const titles: Record<string, string> = {
    "back-btn": `Carpeta superior (${SHORTCUT.up})`,
    "refresh-btn": `Recargar (${SHORTCUT.refresh})`,
    "search-label": `Buscar en esta carpeta (${SHORTCUT.search}); Intro busca en toda la cuenta`,
    "new-folder-btn": `Nueva carpeta (${SHORTCUT.newFolder})`,
  };
  for (const [id, title] of Object.entries(titles)) {
    const element = document.getElementById(id);
    if (element) element.title = title;
  }
  const shortcuts: Record<string, string> = {
    refresh: SHORTCUT.refresh,
    search: SHORTCUT.search,
    up: SHORTCUT.up,
    selectAll: SHORTCUT.selectAll,
    trash: SHORTCUT.trash,
    newFolder: SHORTCUT.newFolder,
    open: SHORTCUT.open,
  };
  for (const element of document.querySelectorAll<HTMLElement>("[data-shortcut]")) {
    const key = element.dataset.shortcut;
    if (key && shortcuts[key]) element.textContent = shortcuts[key];
  }
  const arrows = document.querySelector<HTMLElement>("[data-shortcut-help='arrows']");
  if (arrows) arrows.textContent = "Moverse por la lista (con Mayús, ampliar la selección)";
}

async function bootstrap() {
  applyPlatformLabels();
  renderPathbar();
  renderPlaces();
  renderQueue();

  try {
    state.cli = await invoke<CliInfo>("get_cli_info");
  } catch (error) {
    toast(String(error), "error", 10000);
  }

  try {
    appVersion = await getVersion();
  } catch {
    // Settings just doesn't show it.
  }

  try {
    state.settings = await invoke<Settings>("get_settings");
    applyTheme();
    renderPlaces();
  } catch {
    // defaults
  }

  try {
    const access = await invoke<PhotosAccess>("photos_access_status");
    state.photos.available = access.available;
    state.photos.status = access.status;
  } catch {
    // Not macOS, or an older build without the Photos bridge.
    state.photos.available = false;
  }

  try {
    state.libraryStats = await invoke<LibraryStats>("library_status");
  } catch {
    // The library is optional; uploads still work without it.
  }

  await listen<TransferProgress>("transfer-progress", (event) => {
    const item = event.payload;
    // A late word from a job that was paused or removed meanwhile.
    if (goneJobs.has(item.id) || goneJobs.has(folderOf(item.id) ?? "")) return;
    const job = jobOf(item.id);
    if (job && job.state !== "running") return;
    trackRate(item);
    state.queue.set(item.id, item);
    forgetOldTransfers();
    renderQueue();
  });

  await listen<QueueState>("queue-changed", (event) => applyQueueView(event.payload));
  await listen<JobFinished>("queue-job-finished", (event) => jobFinished(event.payload));
  await restoreQueue();

  await listen<string>("library-warning", (event) => toast(event.payload, "error", 12000));
  await listen<{ stream: string; line: string }>("cli-log", (event) => {
    console.log(`[o2cloud:${event.payload.stream}] ${event.payload.line}`);
  });

  const webview = getCurrentWebview();
  await webview.onDragDropEvent((event) => {
    const payload = event.payload;
    const overlay = $("#drop-overlay");
    if (payload.type === "enter" || payload.type === "over") {
      overlay.classList.remove("hidden");
    } else if (payload.type === "drop") {
      overlay.classList.add("hidden");
      if (groupedView() === "labels") {
        toast("Aquí no se puede subir: suelta los archivos en una carpeta, en Música o en Documentos.", "info");
        return;
      }
      void prepareUploadPaths(payload.paths);
    } else {
      overlay.classList.add("hidden");
    }
  });

  // Toolbar and list
  $("#back-btn").addEventListener("click", goUp);
  $("#loading-retry").addEventListener("click", () => window.location.reload());
  $("#refresh-btn").addEventListener("click", () => void refresh({ fresh: true }));
  $("#empty-action").addEventListener("click", () => {
    if (state.filter.trim()) {
      ($("#search") as HTMLInputElement).value = "";
      state.filter = "";
      renderListing();
    } else void chooseFiles(false);
  });
  // The list is drawn again once typing pauses, not on every key.
  let filterTimer = 0;
  $("#search").addEventListener("input", (event) => {
    const value = (event.target as HTMLInputElement).value;
    window.clearTimeout(filterTimer);
    filterTimer = window.setTimeout(() => {
      // What the box says now (Esc may have emptied it meanwhile).
      const now = ($("#search") as HTMLInputElement).value;
      if (now === state.filter) return;
      state.filter = now;
      state.visibleLimit = PAGE;
      state.selected.clear();
      renderListing();
    }, value ? 120 : 0);
  });
  $("#upload-btn").addEventListener("click", (event) => {
    event.stopPropagation();
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const items: MenuEntry[] = [
      { label: "Archivos…", run: () => void chooseFiles(false) },
      { label: "Carpeta…", run: () => void chooseFiles(true) },
      { label: "Carpeta como .zip…", run: () => void chooseZipFolders() },
      { label: "Sincronizar carpeta…", run: () => void chooseSyncFolder() },
    ];
    if (state.photos.available) {
      items.push("separator", { label: "Desde Fotos…", run: () => void openPhotos() });
    }
    showMenu(items, rect.left, rect.bottom + 4);
  });
  $("#new-folder-btn").addEventListener("click", createFolder);
  $("#selection-download").addEventListener("click", downloadSelected);
  $("#selection-other-person").addEventListener("click", () => {
    const chosen = selectedPersonPhotos();
    if (chosen) openMoveToPerson(chosen.person, chosen.files);
  });
  $("#selection-not-person").addEventListener("click", () => {
    const chosen = selectedPersonPhotos();
    if (chosen) void removeFromPerson(chosen.person, chosen.files);
  });
  $("#selection-trash").addEventListener("click", () => void trashEntries(selectedEntries()));
  $("#selection-move").addEventListener("click", () => void openMove(selectedEntries()));
  $("#selection-share").addEventListener("click", () => {
    const entries = selectedEntries();
    if (entries.length === 1) void shareEntry(entries[0]);
  });
  $("#selection-clear").addEventListener("click", clearSelection);
  for (const slot of document.querySelectorAll<HTMLElement>("[data-icon]")) {
    slot.appendChild(icon(slot.dataset.icon as IconName, Number(slot.dataset.size ?? 18)));
  }
  const showSpace = () => {
    const scroll = () => $("#home-space-panel").scrollIntoView({ behavior: "smooth", block: "start" });
    if (currentCrumb().virtual === "home") scroll();
    else {
      navigate([HOME]);
      requestAnimationFrame(scroll);
    }
  };
  $("#quota").addEventListener("click", showSpace);
  $("#home-trash-open").addEventListener("click", () => void openTrash());
  $("#home-recent-all").addEventListener("click", () => navigate([RECENT]));
  $("#select-all").addEventListener("change", (event) => {
    if ((event.target as HTMLInputElement).checked) selectAll();
    else clearSelection();
  });
  for (const button of document.querySelectorAll<HTMLButtonElement>(".sort")) {
    button.addEventListener("click", () => {
      const key = button.dataset.sort as SortKey;
      // Names A→Z first; sizes and dates largest/newest first.
      const sort = currentSort();
      const next: typeof sort =
        sort.key === key ? { key, dir: sort.dir === 1 ? -1 : 1 } : { key, dir: key === "name" ? 1 : -1 };
      const view = currentCrumb().virtual ?? "";
      if (view === "recent") {
        state.recentSort = next;
      } else if (isTimeline(view)) {
        state.timelineSort = next;
      } else {
        state.sort = next;
        saveSort();
      }
      renderListing();
    });
  }
  $("#load-more").addEventListener("click", () => {
    state.visibleLimit += PAGE;
    renderListing();
  });
  const tableWrap = $("#table-wrap");
  tableWrap.addEventListener("scroll", markScrubberYear, { passive: true });
  tableWrap.addEventListener("click", (event) => {
    if (!(event.target as HTMLElement).closest("tr")) clearSelection();
  });
  tableWrap.addEventListener("contextmenu", (event) => {
    if ((event.target as HTMLElement).closest("thead")) return;
    event.preventDefault();
    clearSelection();
    showMenu(backgroundMenu(), event.clientX, event.clientY);
  });
  tableWrap.addEventListener("scroll", hideMenu, { passive: true });

  // Top bar
  $("#transfers-btn").addEventListener("click", (event) => {
    event.stopPropagation();
    if (transfersOpen()) closeTransfers();
    else openTransfers();
  });
  $("#transfers-clear").addEventListener("click", () => void clearFinishedTransfers());
  $("#transfers-retry").addEventListener("click", retryAllFailed);
  $("#transfers-pause").addEventListener("click", toggleQueuePause);
  $("#transfers-strip-pause").addEventListener("click", toggleQueuePause);
  $("#transfers-strip-open").addEventListener("click", (event) => {
    event.stopPropagation();
    if (transfersOpen()) closeTransfers();
    else openTransfers();
  });
  $("#settings-btn").addEventListener("click", () => showSettings());
  $("#session-badge").addEventListener("click", () => {
    if (state.session?.logged_in) showSettings(SESSION_PANE);
    else showLoginModal();
  });

  // Modals
  buildSettingsNav();
  $("#settings-close").addEventListener("click", hideSettings);
  $("#login-btn").addEventListener("click", () => void startLogin());
  $("#login-cancel").addEventListener("click", hideLoginModal);
  $("#folder-form").addEventListener("submit", (event) => void submitFolder(event as SubmitEvent));
  $("#folder-cancel").addEventListener("click", hideFolderModal);
  $("#rename-form").addEventListener("submit", (event) => void submitRename(event as SubmitEvent));
  $("#rename-cancel").addEventListener("click", hideRename);
  $("#move-cancel").addEventListener("click", hideMove);
  $("#move-ok").addEventListener("click", () => void submitMove());
  $("#share-copy").addEventListener("click", () => void copyFrom($("#share-url") as HTMLInputElement));
  $("#share-close").addEventListener("click", hideShare);
  $("#share-remove").addEventListener("click", async () => {
    if (sharedFolderLink != null && (await removeSharedLink(sharedFolderLink))) hideShare();
  });
  $("#shares-close").addEventListener("click", hideShares);
  $("#shares-all").addEventListener("change", (event) =>
    selectAllShares((event.target as HTMLInputElement).checked),
  );
  $("#shares-copy").addEventListener("click", () => void copySelectedShares());
  $("#shares-remove").addEventListener("click", () => void removeSelectedShares());
  $("#trash-close").addEventListener("click", hideTrash);
  $("#trash-restore").addEventListener("click", () => void restoreTrash());
  $("#trash-delete").addEventListener("click", () => void deleteTrash());
  $("#trash-empty").addEventListener("click", () => void emptyTrash());
  $("#trash-all").addEventListener("change", (event) => {
    const all = (event.target as HTMLInputElement).checked;
    trash.selected = all ? new Set(trash.items.map(trashKey)) : new Set();
    renderTrashList();
  });
  // Intro searches the whole account; typing filters the folder shown.
  $("#search").addEventListener("keydown", (event) => {
    const key = (event as KeyboardEvent).key;
    if (key !== "Enter" || (event as KeyboardEvent).isComposing) return;
    event.preventDefault();
    searchAccount(($("#search") as HTMLInputElement).value);
  });
  $("#save-settings").addEventListener("click", () => void saveSettings());
  $("#save-speed").addEventListener("click", () => void saveSettings());
  $("#settings-library-sync").addEventListener("click", () => void syncUploadLibrary(false));
  $("#settings-library-reconcile").addEventListener("click", () =>
    void syncUploadLibrary(true),
  );
  $("#settings-library-forget").addEventListener("click", () => void forgetUploadLibrary());
  $("#settings-library-index").addEventListener("click", () => void indexLibraryManifests());
  $("#settings-clear-cache").addEventListener("click", () => void clearCache());
  $("#theme").addEventListener("change", (event) => void changeTheme((event.target as HTMLSelectElement).value));
  systemLight.addEventListener("change", applyTheme);
  $("#slideshow-music-preview").addEventListener("click", toggleMusicPreview);
  $("#slideshow-music").addEventListener("change", changeMusicPreview);
  numericSpeedInput($("#upload-limit") as HTMLInputElement);
  numericSpeedInput($("#download-limit") as HTMLInputElement);
  $("#merge-cancel").addEventListener("click", hideMergePeople);
  $("#merge-ok").addEventListener("click", () => void submitMergePeople());
  $("#settings-check-app-update").addEventListener("click", () => void checkAppUpdate());
  $("#settings-install-app-update").addEventListener("click", () => void installAppUpdate());
  $("#settings-check-update").addEventListener("click", () => void checkCliUpdate());
  $("#settings-debug-report").addEventListener("click", () => void saveDebugReport());
  $("#settings-install-update").addEventListener("click", () => void installCliUpdate());
  $("#settings-login").addEventListener("click", () => {
    hideSettings();
    showLoginModal();
  });
  $("#settings-logout").addEventListener("click", () => void logout());

  // Photos
  $("#photos-close").addEventListener("click", hidePhotos);
  $("#photos-cancel").addEventListener("click", hidePhotos);
  $("#photos-grant").addEventListener("click", () => void handlePhotosPermission());
  $("#photos-search").addEventListener("input", (event) => {
    state.photos.filter = (event.target as HTMLInputElement).value;
    state.photos.visibleLimit = PHOTO_PAGE;
    renderPhotos();
  });
  $("#photos-media").addEventListener("change", (event) => {
    state.photos.mediaType = (event.target as HTMLSelectElement).value;
    state.photos.selected.clear();
    state.photos.visibleLimit = PHOTO_PAGE;
    void loadPhotos();
  });
  $("#photos-only-large").addEventListener("change", (event) => {
    state.photos.onlyLarge = (event.target as HTMLInputElement).checked;
    state.photos.visibleLimit = PHOTO_PAGE;
    renderPhotos();
  });
  $("#photos-hide-existing").addEventListener("change", (event) => {
    state.photos.hideExisting = (event.target as HTMLInputElement).checked;
    state.photos.visibleLimit = PHOTO_PAGE;
    renderPhotos();
  });
  $("#photos-album").addEventListener("change", (event) => {
    state.photos.albumId = (event.target as HTMLSelectElement).value;
    state.photos.selected.clear();
    state.photos.visibleLimit = PHOTO_PAGE;
    void loadPhotos();
  });
  $("#photos-favorites").addEventListener("change", (event) => {
    state.photos.favoritesOnly = (event.target as HTMLInputElement).checked;
    state.photos.selected.clear();
    state.photos.visibleLimit = PHOTO_PAGE;
    void loadPhotos();
  });
  $("#photos-date-filter").addEventListener("change", (event) => {
    state.photos.dateFilter = (event.target as HTMLInputElement).checked;
    if (state.photos.dateFilter && !state.photos.startDate && !state.photos.endDate) {
      const dates = photoDefaultDateRange();
      state.photos.startDate = dates.start;
      state.photos.endDate = dates.end;
      ($("#photos-start") as HTMLInputElement).value = dates.start;
      ($("#photos-end") as HTMLInputElement).value = dates.end;
    }
    state.photos.selected.clear();
    state.photos.visibleLimit = PHOTO_PAGE;
    void loadPhotos();
  });
  for (const input of ["photos-start", "photos-end"]) {
    const element = $(`#${input}`) as HTMLInputElement;
    element.addEventListener("change", () => {
      // Read both: one field may have been cleared while the other remains.
      state.photos.startDate = ($("#photos-start") as HTMLInputElement).value;
      state.photos.endDate = ($("#photos-end") as HTMLInputElement).value;
      state.photos.dateFilter = Boolean(
        state.photos.startDate || state.photos.endDate,
      );
      ($("#photos-date-filter") as HTMLInputElement).checked =
        state.photos.dateFilter;
      state.photos.selected.clear();
      state.photos.visibleLimit = PHOTO_PAGE;
      void loadPhotos();
    });
  }
  $("#photos-dates-clear").addEventListener("click", () => {
    state.photos.startDate = "";
    state.photos.endDate = "";
    state.photos.dateFilter = false;
    ($("#photos-date-filter") as HTMLInputElement).checked = false;
    ($("#photos-start") as HTMLInputElement).value = "";
    ($("#photos-end") as HTMLInputElement).value = "";
    state.photos.selected.clear();
    state.photos.visibleLimit = PHOTO_PAGE;
    void loadPhotos();
  });
  $("#photos-select-pending").addEventListener("click", selectPendingPhotos);
  $("#photos-select-all").addEventListener("click", selectAllPhotos);
  $("#photos-select-none").addEventListener("click", clearPhotoSelection);
  $("#photos-more").addEventListener("click", () => void loadMorePhotos());
  $("#photos-upload").addEventListener("click", photosUploadSelected);

  // Upload-library conflicts
  // «Saltar todos» / «Subir todos» (and «Ignorar todos» / «Sobrescribir
  // todos») do it at once; ticking some turns the main button into doing
  // it with those.
  $("#library-conflict-cancel").addEventListener("click", () => finishLibraryConflict("cancel"));
  $("#library-conflict-upload").addEventListener("click", () => finishLibraryConflict("all"));
  $("#library-conflict-continue").addEventListener("click", () => finishLibraryConflict("ticked"));
  $("#library-conflict-list").addEventListener("change", syncLibraryConflict);
  $("#library-conflict-all").addEventListener("change", (event) => {
    const checked = (event.target as HTMLInputElement).checked;
    for (const box of conflictBoxes("#library-conflict-list")) box.checked = checked;
    syncLibraryConflict();
  });
  $("#upload-conflict-overwrite").addEventListener("click", () => finishUploadConflicts(true));
  $("#upload-conflict-continue").addEventListener("click", () => finishUploadConflicts());
  $("#upload-conflict-list").addEventListener("change", syncUploadConflicts);
  $("#upload-conflict-all").addEventListener("change", (event) => {
    const checked = (event.target as HTMLInputElement).checked;
    for (const box of conflictBoxes("#upload-conflict-list")) box.checked = checked;
    syncUploadConflicts();
  });

  // Close menus and the transfers popover when clicking elsewhere.
  document.addEventListener("mousedown", (event) => {
    const target = event.target as HTMLElement;
    if (menuOpen() && !target.closest("#menu")) hideMenu();
    if (transfersOpen() && !target.closest("#transfers-popover, #transfers-btn")) closeTransfers();
  });
  window.addEventListener("blur", hideMenu);
  window.addEventListener("resize", () => {
    hideMenu();
    if (transfersOpen()) openTransfers();
  });
  // No browser menu ("Reload", "Inspect"); ours is shown where it applies.
  window.addEventListener("contextmenu", (event) => {
    if (!isTyping(event.target)) event.preventDefault();
  });
  window.addEventListener("keydown", onKeyDown);

  // Alongside loading the account: GitHub may answer slowly or not at all.
  void notifyAppUpdate();
  void notifyCliUpdate();

  // Only now load the account: a listing can take ~50 s on a large account,
  // and the window must stay usable (creating a folder, opening Photos,…)
  // while it runs.
  if (state.cli?.available && state.cli.supported) {
    await refreshSession();
    // Ask for a fresh listing on startup. The CLI 0.12 cache makes this fast,
    // and it avoids a second large IPC response right after showing a stale
    // saved listing, which WKWebView can drop. Listing without a session
    // would open the CLI's login window on top of ours.
    if (state.session?.logged_in) await refresh({ fresh: true });
  } else if (state.cli?.available) {
    showSettings(CLI_PANE);
    toast(
      `El CLI instalado (${state.cli.version}) es anterior al mínimo (${state.cli.minimum_version}). Actualízalo desde Ajustes.`,
      "error",
      9000,
    );
  } else {
    showSettings(CLI_PANE);
    toast("Instala el CLI de O2 Cloud desde Ajustes para empezar.", "info", 9000);
  }
}

window.addEventListener("DOMContentLoaded", () => {
  manageDialogFocus();
  bindLabelViews();
  void bootstrap();
});
