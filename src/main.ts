import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { join } from "@tauri-apps/api/path";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import * as L from "leaflet";
// Leaflet's CSS is imported by src/styles/index.css, in the "vendor" layer: imported
// here it would be unlayered and win over all of the app's CSS.
// Not `confirm` and `message`: dialogs.ts, which gives them Spanish buttons.
import { open, save } from "@tauri-apps/plugin-dialog";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { getVersion } from "@tauri-apps/api/app";
import { icon, type IconName } from "./icons";
import { cleanSpeedCaret, cleanSpeedText } from "./speed";
import {
  chosenTypes,
  jobTypes,
  nothingToDownload,
  onlyTypes,
  syncNoMatches,
  syncUpToDate,
  typesHint,
  typesName,
  typesNote,
  type TypeChoice,
} from "./file-types";
import { safeDownloadName } from "./download-name";
import { noticeText, noticeTimeout, noticesToClose } from "./notices";
import { viewerSpace, type SpaceTarget } from "./viewer-keys";
import {
  afterFailure,
  mergeOrder,
  moveItem,
  nextRepeat,
  parsePlayback,
  parsePrefs,
  preloadDue,
  resumeAt,
  shuffled,
  spaceToggles,
  stepBack,
  stepForward,
  type PlayerPrefs,
  type Repeat,
  type SavedPlayback,
  type SavedSource,
  type Step,
} from "./player";
import {
  PLAYLISTS_STORAGE,
  addTracksToPlaylist,
  createPlaylist,
  deletePlaylist,
  movePlaylistTrack,
  parseM3u,
  parsePlaylistStore,
  playlistNameError,
  playlistNameFromPath,
  playlistTrackFromTrack,
  playlistTrackTitle,
  removePlaylistTrack,
  renamePlaylist,
  resolveM3u,
  serializePlaylistStore,
  toM3u,
  uniquePlaylistName,
  type Playlist,
  type PlaylistTrack,
} from "./playlists";
import { parseTrackQuality, qualityLabel, qualitySummary, type TrackQuality } from "./audio-quality";
import { AudioGraph, WinampView, currentSlotKey, parseWinampPrefs, playlistSlots, type SlotSong, type WinampEngine } from "./winamp";
import { listSpace, type ListSpaceTarget } from "./list-keys";
import { choose, confirmAction, inform } from "./dialogs";
import { agree, plural } from "./counts";
import { transferVerb } from "./activity";
import { LaneRate } from "./lane-rate";
import { cleanupNotices, type Cleanup } from "./cleanup";
import { cliReleaseText, installable } from "./cli-release";
import { shareKey, trashKey } from "./row-keys";
import { revealStep } from "./reveal";
import {
  canKeepBoth,
  conflictButtons,
  conflictChoice,
  conflictFolder,
  conflictQuestion,
  groupConflicts,
  type ConflictAction,
  type ConflictGroup,
  type UploadConflict,
} from "./upload-conflicts";
import { formatClipTime, playedLength } from "./clip-time";
import { VideoLengths, type VideoLength } from "./video-lengths";
import { PDF_WAIT_MS, PdfsRead, pdfNote, pdfPlan, pdfSupported } from "./viewer-pdf";
import {
  SAVED_LISTING_FAILED,
  SAVED_LISTING_NOTICE,
  SAVED_LISTING_WAIT_MS,
  SavedRefreshes,
  isSavedNotice,
} from "./saved-listing";
import { forgetMoved, forgetRemoved, forgetRestored, partialMoveMessage, rememberRemoved, removedNow, type Removals } from "./removals";
import { canGoTo, insideMoved, type MoveSource } from "./move-target";
import { isSessionError, statusErrors, statusFailure } from "./session";
import {
  checkAppCredentials,
  loginRequest,
  redactSecret,
  type AppCredentials,
  type LoginMethod,
} from "./app-login";
import { PhotoGrid, type GridGroup, type GridLayout, type PhotoGridHost } from "./photo-grid";
import {
  listenedAt,
  listenNowPlaying,
  listenStart,
  listenSubmit,
  listenTrack,
  type ListenPlayState,
  type ListenTrack,
} from "./listenbrainz";

/** WebView2 on Windows reports "Windows"; WKWebView on macOS reports "Mac". */
const IS_MAC = /Mac/i.test(navigator.userAgent);
const IS_WINDOWS = /Windows/i.test(navigator.userAgent);
/** The window's chrome: on macOS the toolbar is the title bar, with the
 * window's buttons over the sidebar's top (titleBarStyle Overlay in
 * tauri.conf.json); Windows and Linux keep their own title bar. */
const PLATFORM: "mac" | "windows" | "linux" = IS_MAC ? "mac" : IS_WINDOWS ? "windows" : "linux";

const SHORTCUT = {
  refresh: IS_MAC ? "⌘R" : "Ctrl+R",
  search: IS_MAC ? "⌘F" : "Ctrl+F",
  up: IS_MAC ? "⌘↑" : "Ctrl+↑",
  selectAll: IS_MAC ? "⌘A" : "Ctrl+A",
  trash: IS_MAC ? "⌘⌫" : "Supr",
  newFolder: IS_MAC ? "⇧⌘N" : "Ctrl+Shift+N",
  open: IS_MAC ? "↩" : "Intro",
  activity: IS_MAC ? "⌥⌘L" : "Ctrl+Alt+L",
  back: IS_MAC ? "⌘[ ⌘]" : "Alt+← Alt+→",
  settings: IS_MAC ? "⌘," : "Ctrl+,",
  menu: IS_MAC ? "⇧F10" : "Mayús+F10",
  zoom: IS_MAC ? "⌘+ ⌘− ⌘0" : "Ctrl++ Ctrl+− Ctrl+0",
};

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

/** What `search_account` gives: everything whose name has the text and
 * matches the filters. */
interface SearchResult {
  folders: { id: number; name: string; path: string }[];
  files: LogicalFile[];
  truncated: boolean;
}

/** What the CLI's `find` takes besides the text: each filter is optional;
 * a filter alone searches too. */
interface SearchFilters {
  query: string;
  name: string;
  types: string[];
  min_size: string;
  max_size: string;
  after: string;
  before: string;
  added_after: string;
  added_before: string;
  within: string;
  sort: "name" | "size" | "date" | "added";
  reverse: boolean;
}

const EMPTY_SEARCH_FILTERS: SearchFilters = {
  query: "",
  name: "",
  types: [],
  min_size: "",
  max_size: "",
  after: "",
  before: "",
  added_after: "",
  added_before: "",
  within: "",
  sort: "name",
  reverse: false,
};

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

/** What `trash restore`, `trash rm` and `trash empty` couldn't do, with
 * why (`TrashFailed`). */
interface TrashFailed {
  id: number | null;
  kind: string;
  name: string;
  error: string;
}

interface TrashOutcome {
  done: { id: number | null; kind: string; name: string }[];
  failed: TrashFailed[];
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
  not_deleted: TrashFailed[];
}

/** A public link (`o2cloud shares`): a folder's, or (CLI 2.2) one to files. */
interface ListedLink {
  id: number;
  url: string;
  folder: boolean;
  /** The folder's, or the first file's (a file in parts, its own: `parts`). */
  name: string | null;
  /** A folder's: how many times it was opened, and the folder. */
  uses: number | null;
  folderid: number | null;
  path: string | null;
  /** One to files: how many, when it was made, and its first's picture. */
  count: number | null;
  created: string | null;
  thumbnail: string | null;
  parts: boolean;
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
  /** An artist's albums in Música's «Artistas». */
  albums?: number;
  /** A genre's artists in Música's «Géneros». */
  artists?: number;
  /** Where a person's face is in `preview`, as fractions of its width and
   * height (CLI 2.1). */
  face?: FaceBox;
  /** A label's cover, large (about 1440 px; signed O2 URL). */
  preview?: string;
}

interface FaceBox {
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
  /** Its cover, if O2 has one (signed O2 URL). */
  thumbnail?: string | null;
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
  /** Papelera's view: what O2's trash has (front only). */
  trash?: TrashListing;
  /** Enlaces compartidos' view: the public links (front only). */
  shares?: ListedLink[];
  /** Música's songs with their tags (its table's columns, and the player). */
  tracks?: Track[];
  /** Inicio's view: the files added last and what takes the space (front only). */
  home?: HomeOverview;
}

/** What takes the space, by kind, as the CLI's `find --type` tells them
 * (home.rs): «Documentos» is everything else, as its view. */
type HomeKind = "photos" | "videos" | "music" | "documents";

/** Inicio's files (`home_overview`, home.rs). */
interface HomeOverview {
  recent: LogicalFile[];
  kinds: { kind: HomeKind; bytes: number; files: number }[];
}

/** How many folders the account has of the most O2 allows, the trash's
 * too (`home_folders`, `du`'s `folder_limit`). */
interface FolderLimit {
  used: number;
  max: number;
  account: number | null;
  /** None: the trash couldn't be listed. */
  trash: number | null;
  /** The trash's folders hold others that count too: at least `used`. */
  at_least: boolean;
}

/** A folder in `du`'s breakdown (`home_du`, home.rs). */
interface FolderSize {
  id: number;
  name: string;
  path: string;
  folderid: number | null;
  size: number;
  files: number;
  folders: number;
  depth: number;
}

/** Inicio's folders by size: what each top-level folder holds. */
interface FolderUsage {
  path: string;
  bytes: number;
  files: number;
  folders: number;
  rows: FolderSize[];
}

interface CliInfo {
  path: string;
  version: string;
  source: string;
  available: boolean;
  supported: boolean;
  minimum_version: string;
  /** False on macOS: the CLI is updated with the app, signed with its
   * certificate, so the keychain doesn't ask for the password each time. */
  managed_updates: boolean;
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
  /** The service the stored session is for (CLI 2.3); null logged out. */
  service?: ServiceId | null;
  /** The services the CLI can log in to: Movistar Cloud too with CLI 2.3. */
  services?: ServiceId[];
  /** Whether the CLI can do the app login (the session that renews itself
   * without SMS). */
  app_login: boolean;
}

/** Face recognition (`FacesState`, types.rs; `o2cloud faces --json`): `on`,
 * `off`, `turning_on`, `not_offered`, or the service's own word. */
interface FacesState {
  state: string;
  status: string;
  changed: boolean | null;
}

/** A folder pinned to the sidebar (`PinnedFolder`, types.rs): its ID, and
 * the name and path it had when last seen. */
interface PinnedFolder {
  id: number;
  name: string;
  path: string;
  /** The service of its account (folder IDs are each account's); none for
   * O2 Cloud's, as every pin from before 1.1. */
  service?: ServiceId;
}

interface Settings {
  group_camera: boolean;
  hash_non_media: boolean;
  /** Folder uploads don't create folders with nothing to upload. */
  skip_empty_folders?: boolean;
  slideshow_music: string;
  /** Bytes a second; null or 0, no limit. */
  upload_limit?: number | null;
  download_limit?: number | null;
  /** The sidebar's pinned folders, in their order (none before 1.0). */
  pinned_folders?: PinnedFolder[];
  /** "auto" (the system's), "light" or "dark"; none from an older backend. */
  theme?: Theme;
}

type Theme = "auto" | "light" | "dark";

/** ListenBrainz as `listenbrainz.rs`'s `ListenBrainzStatus` tells it. */
interface ListenBrainzStatus {
  connected: boolean;
  username: string | null;
  pending: number;
  error: string | null;
}

/** What the app keeps on disk, in bytes (local_cache::CacheUsage). */
interface CacheUsage {
  listings: number;
  transfers: number;
  photos: number;
  zips: number;
  library: number;
  /** Of the transfers, photos and zips, what the queue's jobs need. */
  pending: number;
  webview: number;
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
  /** Symbolic links in folders (or their .zip), not followed. */
  links?: number;
  failed: string[];
  /** Files O2 already has with the same name and another size. */
  conflicts?: UploadConflict[];
  library_warning?: string | null;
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

/** Where this copy of the app runs from (`rename.rs`; only macOS says
 * anything): the app was «O2 Cloud» up to 0.5.6. */
interface AppCopy {
  /** This launch follows the rename of «O2 Cloud.app» to «Cúmulo.app». */
  renamed: boolean;
  /** It still runs from «O2 Cloud.app»: it couldn't rename itself. */
  old_name: boolean;
  /** Another copy of the app next to this one, if there's one. */
  other_copy: string | null;
}

interface Crumb {
  id: number | null;
  name: string;
  path: string;
  virtual?: string;
  /** What a virtual folder opened is (`VirtualFolder.kind`: «label-people»,
   * «year»…): its Lista/Galería is remembered by that. */
  group?: string;
  /** A whole-account search's filters (`find`): kept in the crumb so a
   * history step brings them back and each search has its own view key. */
  filters?: SearchFilters;
  /** A virtual folder's own name before its title added a moment's date. */
  sourceName?: string;
}

type SortKey = "name" | "size" | "date" | "added" | "artist" | "album" | "genre" | "duration";

/** A row of the file list. */
type VirtualEntry = { kind: "virtual"; key: string; name: string; folder: VirtualFolder };
type FolderEntry = { kind: "folder"; key: string; name: string; folder: RemoteFolder };
type FileEntry = { kind: "file"; key: string; name: string; file: LogicalFile };
/** Something in the trash, in Papelera's view. */
type TrashEntry = { kind: "trash"; key: string; name: string; item: TrashItem };
/** A public link, in Enlaces compartidos' view. */
type ShareEntry = { kind: "share"; key: string; name: string; link: ListedLink };
type Entry = VirtualEntry | FolderEntry | FileEntry | TrashEntry | ShareEntry;

type MenuEntry =
  | {
      label: string;
      /** Its icon, in a column of its own (decoration: the label says it). */
      icon?: IconName;
      hint?: string;
      danger?: boolean;
      disabled?: boolean;
      /** Also a button of the status bar: left out of its ⋯ menu. */
      inBar?: boolean;
      run: () => void;
    }
  | "separator";

const ROOT: Crumb = { id: null, name: "O2 Cloud", path: "/" };
/** Where uploads from Photos go, whatever folder is open: the root, with
 * what the phone app syncs, so Cámara has all that comes from a photo sync
 * (the user's rule, 2026-12-02). */
const PHOTOS_TARGET = ROOT;
const CAMERA: Crumb = { id: null, name: "Cámara", path: "/", virtual: "camera" };
/** What O2 groups photos into by itself (the CLI's `labels`). */
const MOMENTS: Crumb = { id: null, name: "Momentos", path: "/", virtual: "labels:moments" };
const PLACES: Crumb = { id: null, name: "Lugares", path: "/", virtual: "labels:places" };
const PEOPLE: Crumb = { id: null, name: "Personas", path: "/", virtual: "labels:people" };
/** What O2 files as music or documents, wherever it is. */
const MUSIC: Crumb = { id: null, name: "Música", path: "/", virtual: "media:music" };
const DOCUMENTS: Crumb = { id: null, name: "Documentos", path: "/", virtual: "media:documents" };
/** Papelera and Enlaces compartidos: views of their own, with the file list's table. */
const TRASH_VIEW = "trash";
const SHARES_VIEW = "shares";
const TRASH: Crumb = { id: null, name: "Papelera", path: "/", virtual: TRASH_VIEW };
const SHARES: Crumb = { id: null, name: "Enlaces compartidos", path: "/", virtual: SHARES_VIEW };
/** Recientes: the files added to the account last, newest first, wherever
 * they are (the whole account's listing, as Cámara's). */
const RECENT: Crumb = { id: null, name: "Recientes", path: "/", virtual: "recent" };
/** Inicio: the account at a glance (its space, its folders, the trash, what
 * came last and what takes the space). */
const HOME: Crumb = { id: null, name: "Inicio", path: "/", virtual: "home" };

// ---------- The service: O2 Cloud, or Movistar Cloud (experimental) ----------
//
// CLI 2.3 logs in to either. The session remembers which, and `status` says
// it; the login dialog chooses one. Every text that names the service
// follows it; the app's own name (Cúmulo) and the CLI's («CLI de O2 Cloud»,
// o2cloud) don't.

type ServiceId = "o2" | "movistar";
const SERVICES: readonly ServiceId[] = ["o2", "movistar"];
const SERVICE_NAMES: Record<ServiceId, string> = { o2: "O2 Cloud", movistar: "Movistar Cloud" };
/** The last service logged in to, or chosen to log in to. */
const SERVICE_STORAGE = "o2cloud.service";
/** The service the texts name: the session's; logged out, the last one used
 * or chosen (O2 Cloud the first time). */
let currentService: ServiceId = loadChoice(SERVICE_STORAGE, SERVICES, "o2");
ROOT.name = serviceName();

function serviceName(service: ServiceId = currentService): string {
  return SERVICE_NAMES[service];
}

/** How the shorter texts name it («ya está en O2»): O2, as always, for O2
 * Cloud; Movistar Cloud by its whole name («Movistar» alone is the company). */
function serviceShort(service: ServiceId = currentService): string {
  return service === "o2" ? "O2" : serviceName(service);
}

/** Its name where it is chosen or described: Movistar Cloud is experimental. */
function serviceLabel(service: ServiceId = currentService): string {
  return service === "movistar" ? "Movistar Cloud (experimental)" : serviceName(service);
}

/** A message of the backend or the CLI, which say O2 Cloud's name («O2 no
 * acepta…»), as the session's service. Names of files and folders, in «»,
 * stay as they are; so does a text that names the services itself
 * (`namesServices`). */
function forService(text: string): string {
  if (currentService === "o2" || !text.includes("O2") || namesServices(text)) return text;
  const name = serviceName();
  return text
    .split(/(«[^»]*»)/)
    .map((part, index) => (index % 2 ? part : part.replace(/\bO2 Cloud\b/g, name).replace(/\bO2\b/g, name)))
    .join("");
}

/** Whether `text` names a service on purpose, not as O2's words for the
 * session's: one that says Movistar Cloud was written knowing which (the
 * backend's own, 1.1.0's «Es de O2 Cloud, y la sesión es de Movistar
 * Cloud»), and so is the CLI's refusal of the other service's session
 * («the session is for O2 Cloud, and this run is for Movistar Cloud»).
 * Rewritten, «O2 Cloud» there would become the other's name. */
function namesServices(text: string): boolean {
  return /Movistar|the session is for /.test(text);
}

/** Whether something of the account has been asked for or shown since the
 * window loaded (a listing on its way counts: it is that account's): a
 * session of another service then loads it again (`noteService`). */
let accountShown = false;

/** The phone of the account shown (as the session said when its things
 * were first asked for): a login to another account of the same service
 * loads the window again too (`startLogin`). */
let shownPhone: string | null = null;

/** What to say once the window has loaded again (`reloadSaying`). */
const AFTER_RELOAD_STORAGE = "o2cloud.afterReload";

/** Load the window again, with nothing of the account it had (listings,
 * thumbnails, songs, what was selected or searched), and say `notice`
 * once it has. */
function reloadSaying(notice: string) {
  try {
    sessionStorage.setItem(AFTER_RELOAD_STORAGE, notice);
  } catch {
    // Not said this time.
  }
  window.location.reload();
}

/** What `reloadSaying` left to say, said once. */
function noticeAfterReload() {
  try {
    const notice = sessionStorage.getItem(AFTER_RELOAD_STORAGE);
    sessionStorage.removeItem(AFTER_RELOAD_STORAGE);
    if (notice) toast(notice, "success");
  } catch {
    // Storage unavailable: nothing to say.
  }
}

/** The texts name `service` from now on. */
function setService(service: ServiceId) {
  saveChoice(SERVICE_STORAGE, service);
  if (service === currentService) return;
  currentService = service;
  applyServiceTexts();
}

/** What a status says of the service. Another account's than the one on
 * screen (a login to the other service, here or in a terminal) loads the
 * window again: nothing listed, no thumbnail, no pin of the first stays,
 * and nothing is done by path in the other account. True when it does. */
function noteService(status: SessionStatus | null): boolean {
  const service = status?.service;
  if (!service || !SERVICES.includes(service)) return false;
  if (service !== currentService && accountShown) {
    reloadForService(service);
    return true;
  }
  setService(service);
  return false;
}

/** Load the window again for `service`'s account (named so from the start). */
function reloadForService(service: ServiceId) {
  saveChoice(SERVICE_STORAGE, service);
  window.location.reload();
}

/** The words index.html has in each text node that names the service. */
const serviceOriginals = new WeakMap<Text, string>();

/** The window's texts that name the service, after it changes (and once at
 * the start, for the one remembered). */
function applyServiceTexts() {
  ROOT.name = serviceName();
  document.documentElement.dataset.service = currentService;
  // index.html's texts that name O2 (`data-service-names`), as written
  // there for O2 Cloud and in the other service's words otherwise. Their
  // text stays whole (no element per name): the same rendering as ever.
  for (const el of document.querySelectorAll<HTMLElement>("[data-service-names]")) {
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode() as Text | null; node; node = walker.nextNode() as Text | null) {
      const original = serviceOriginals.get(node) ?? node.data;
      serviceOriginals.set(node, original);
      const text = forService(original);
      if (node.data !== text) node.data = text;
    }
  }
  const name = serviceName();
  const search = $("#search") as HTMLInputElement;
  search.placeholder = `Buscar en ${name}`;
  search.setAttribute("aria-label", `Buscar en ${name}`);
  // Windows and Linux say «toda la cuenta» (applyPlatformLabels).
  if (IS_MAC) $("#search-label").title = `Buscar en esta carpeta (⌘F); Intro busca en todo ${name}`;
  renderPlaces();
  renderPathbar();
}

const PAGE = 500;
const PHOTO_PAGE = 300;
/** O2's per-file limit; the Photos view can filter to the files that hit it. */
const LARGE_FILE = 4 * 1024 ** 3;
const SORT_STORAGE = "o2cloud.sort";
/** Música's songs: by artist (then album and track), as Music's. */
const MUSIC_SORT_STORAGE = "o2cloud.musicSort";
const PLACES_VIEW_STORAGE = "o2cloud.placesView";
const MUSIC_VIEW_STORAGE = "o2cloud.musicView";
/** Lista or Galería, per kind of photo view (`layoutKey`). */
const LAYOUT_STORAGE = "o2cloud.layout";
/** Cámara's grid by years, months or days. */
const CAMERA_GROUPING_STORAGE = "o2cloud.cameraGrouping";
/** The photo grid's cell size (the status bar's slider). */
const GRID_SIZE_STORAGE = "o2cloud.gridSize";
/** Música's folders open as `media:music-folder:<folder>`. */
const MUSIC_FOLDER = "media:music-folder:";
/** Música's albums open as `media:music-album:<key>`. */
const MUSIC_ALBUM = "media:music-album:";
/** Música's artists open as `media:music-artist:<key>`. */
const MUSIC_ARTIST = "media:music-artist:";
/** Música's genres open as `media:music-genre:<key>`. */
const MUSIC_GENRE = "media:music-genre:";
/** A search of the whole account: `search:<text>`. */
const SEARCH = "search:";
/** Música's songs with no album, artist or genre tag. */
const NO_ALBUM = `${MUSIC_ALBUM}\u001f`;
const NO_ARTIST = MUSIC_ARTIST;
const NO_GENRE = MUSIC_GENRE;
/** Folders created in this session that are known to be empty, with expiry. */
const knownEmptyFolders = new Map<number, number>();
const EMPTY_FOLDER_GRACE_MS = 2 * 60_000;

/** The view the window opens with: Inicio (as in PR #4), under the
 * account's root. `[ROOT]` opens the root instead. */
const START_VIEW: Crumb[] = [ROOT, HOME];

const state = {
  stack: [...START_VIEW],
  listing: null as LogicalListing | null,
  /** Folders at the root: the way to a pinned folder, and where a grouping
   * view creates one. */
  rootFolders: [] as RemoteFolder[],
  cli: null as CliInfo | null,
  session: null as SessionStatus | null,
  settings: {
    group_camera: true,
    slideshow_music: "forget-me-not",
    hash_non_media: false,
  } as Settings,
  queue: new Map<string, TransferProgress>(),
  pendingRelease: null as CliRelease | null,
  loading: false,
  visibleLimit: PAGE,
  sort: loadSort(),
  filter: "",
  selected: new Set<string>(),
  /** Where a Shift range starts, and the row the arrow keys move from. */
  anchor: null as string | null,
  cursor: null as string | null,
  /** Rows being moved to the trash. */
  trashing: new Set<string>(),
  /** Rows of Papelera or Enlaces an action is working on, with what it
   * says meanwhile («Restaurando…»), and the ones it couldn't do, with why
   * (kept over the reload that follows). */
  working: new Map<string, string>(),
  rowErrors: new Map<string, string>(),
  libraryStats: null as LibraryStats | null,
  listenbrainz: null as ListenBrainzStatus | null,
  photos: {
    available: false,
    status: "unknown",
    assets: [] as PhotoAsset[],
    total: 0,
    truncated: false,
    selected: new Set<string>(),
    matches: new Map<string, PhotoLibraryMatch>(),
    loading: false,
    /** The rest of the library is being read, a batch at a time, after
     * the first page (`readRestOfPhotos`). */
    reading: false,
    /** Where the next batch starts in PhotoKit's list. */
    nextOffset: 0,
    syncingLibrary: false,
    /** Library matches of read batches still to come back. */
    matching: 0,
    /** Resolves when the matches asked for so far are in; uploads wait for it. */
    matchPromise: null as Promise<void> | null,
    /** «Seleccionar pendientes» or «Todo» pressed before everything was
     * read and matched: done as soon as it is. */
    selectWhenRead: null as "pending" | "all" | null,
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

function crumbKey(crumb: Crumb): string {
  const filters = crumb.filters ? `|${JSON.stringify(crumb.filters)}` : "";
  return `${crumb.id ?? ""}|${crumb.path}|${crumb.virtual ?? ""}${filters}`;
}

function joinPath(parent: string, name: string): string {
  return parent === "/" ? `/${name}` : `${parent.replace(/\/+$/, "")}/${name}`;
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
  return `hace ${plural(Math.round(seconds / 86400), "día", "días")}`;
}

interface ToastAction {
  label: string;
  run: () => void;
}

/** What `toast` can do with a notice on screen. */
const shownToasts = new WeakMap<
  HTMLElement,
  { dismiss: () => void; restart: () => void; stays: () => boolean }
>();
let toastsMade = 0;

/**
 * Show a notification, with a button to close it (and `action`'s, if
 * given). `timeout` 0 keeps it until it's closed: one with a button mustn't
 * vanish before it can be reached, nor one that may come while a system
 * dialog covers the window. Any other stays at least 10 s, an error 20 s
 * (`noticeTimeout`); F6 reaches the notices (`cycleRegions`).
 *
 * From PR #4: a bar shows the time it has left; a long error shows its
 * first line and the rest behind «Ver detalles» (`noticeText`); the same
 * notice again starts the one shown over; and past `NOTICES_SHOWN` the
 * oldest goes, but never one with a button, one kept until closed, nor
 * one being read (`noticesToClose`).
 */
function toast(
  message: string,
  type: "info" | "success" | "error" = "info",
  timeout = 5000,
  action?: ToastAction,
): () => void {
  // Long enough to be read (accesibilidad.md M7).
  timeout = noticeTimeout(type, timeout);
  // An error is often the backend's or the CLI's, which name O2.
  if (type === "error") message = forService(message);
  const container = $("#toast-container");
  if (!action) {
    const same = [...container.querySelectorAll<HTMLElement>(".toast:not(.leaving):not(.actionable)")].find(
      (shown) => shown.classList.contains(type) && shown.dataset.message === message,
    );
    const again = same && shownToasts.get(same);
    if (again) {
      again.restart();
      return again.dismiss;
    }
  }
  const el = document.createElement("div");
  el.className = `toast ${type}`;
  el.dataset.message = message;
  // The kind, as an icon in its colour (decoration: the message says it,
  // and errors are alerts).
  const glyph = icon(type === "error" ? "circle-alert" : type === "success" ? "circle-check" : "info", "md");
  glyph.classList.add("toast-icon");
  el.appendChild(glyph);
  // Errors interrupt a screen reader; the rest wait their turn (the
  // container is a polite live region).
  if (type === "error") el.setAttribute("role", "alert");
  let leaving = false;
  let timer: number | undefined;
  const dismiss = () => {
    if (leaving) return;
    leaving = true;
    window.clearTimeout(timer);
    el.classList.add("leaving");
    // Closed with the focus in it (its ✕, its button, F6): the focus goes
    // back to the view, not lost to the page.
    if (el.contains(document.activeElement)) {
      (document.activeElement as HTMLElement).blur();
      if (!anyModalOpen()) focusView();
    }
    window.setTimeout(() => el.remove(), 250);
  };
  const body = document.createElement("div");
  body.className = "toast-body";
  const { summary, details } = type === "error" ? noticeText(message) : { summary: message, details: null };
  const text = document.createElement("div");
  text.className = "toast-text";
  text.textContent = summary;
  body.appendChild(text);
  // Open, the details keep the notice on screen until they are closed.
  let reading = false;
  if (details) {
    const more = document.createElement("pre");
    more.id = `toast-details-${++toastsMade}`;
    more.className = "toast-details";
    more.textContent = details;
    more.hidden = true;
    const toggle = document.createElement("button");
    toggle.type = "button";
    toggle.className = "link-btn toast-more";
    toggle.textContent = "Ver detalles";
    toggle.setAttribute("aria-expanded", "false");
    toggle.setAttribute("aria-controls", more.id);
    toggle.addEventListener("click", () => {
      reading = !reading;
      more.hidden = !reading;
      toggle.textContent = reading ? "Ocultar detalles" : "Ver detalles";
      toggle.setAttribute("aria-expanded", String(reading));
      if (reading) hold();
      else release();
    });
    body.append(toggle, more);
  }
  if (action) {
    el.classList.add("actionable");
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
  el.appendChild(body);
  // Every notification can be closed, not only those with a button.
  const close = document.createElement("button");
  close.type = "button";
  close.className = "icon-btn toast-close";
  close.setAttribute("aria-label", "Cerrar aviso");
  close.appendChild(icon("x"));
  close.addEventListener("click", dismiss);
  el.appendChild(close);
  // The time it has left, as a bar that empties (decoration: it goes on
  // its own, and stays while it's pointed at, focused or read).
  if (timeout > 0) {
    const bar = document.createElement("div");
    bar.className = "toast-timer";
    bar.setAttribute("aria-hidden", "true");
    bar.style.animationDuration = `${timeout}ms`;
    el.appendChild(bar);
  }
  // It doesn't go while the pointer or the focus is on it, nor while its
  // details are open: it starts over when they leave.
  const held = () => reading || el.matches(":hover") || el.contains(document.activeElement);
  function hold() {
    window.clearTimeout(timer);
    el.classList.add("held");
  }
  function release() {
    if (leaving || held()) return;
    restart();
  }
  function restart() {
    window.clearTimeout(timer);
    el.classList.remove("held");
    if (timeout <= 0) return;
    // The bar fills again (its animation starts over).
    const bar = el.querySelector<HTMLElement>(".toast-timer");
    if (bar) {
      bar.style.animationName = "none";
      void bar.offsetWidth;
      bar.style.animationName = "";
    }
    timer = window.setTimeout(dismiss, timeout);
  }
  shownToasts.set(el, {
    dismiss,
    restart: () => (held() ? hold() : restart()),
    stays: () => !!action || timeout <= 0 || held(),
  });
  container.appendChild(el);
  if (timeout > 0) timer = window.setTimeout(dismiss, timeout);
  el.addEventListener("pointerenter", hold);
  el.addEventListener("focusin", hold);
  el.addEventListener("pointerleave", release);
  el.addEventListener("focusout", () => window.setTimeout(release));
  // Too many: the oldest that needn't stay go.
  const shown = [...container.querySelectorAll<HTMLElement>(".toast:not(.leaving)")];
  const stay = shown.map((notice) => shownToasts.get(notice)?.stays() ?? true);
  for (const index of noticesToClose(stay)) shownToasts.get(shown[index])?.dismiss();
  return dismiss;
}

/** Show an error; if it says the O2 session is gone, ask for a new login. */
function reportError(error: unknown, timeout = 10000) {
  const message = String(error);
  toast(message, "error", timeout);
  if (isSessionError(message)) void refreshSession();
}

function loadSort(
  storage = SORT_STORAGE,
  keys: readonly SortKey[] = ["name", "size", "date", "added"],
  fallback: { key: SortKey; dir: 1 | -1 } = { key: "name", dir: 1 },
): { key: SortKey; dir: 1 | -1 } {
  try {
    const saved = JSON.parse(localStorage.getItem(storage) ?? "null");
    if (saved && keys.includes(saved.key) && (saved.dir === 1 || saved.dir === -1)) {
      return saved;
    }
  } catch {
    // Storage unavailable: use the default.
  }
  return fallback;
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

/** The theme last applied, for public/theme.js to apply it before the
 * page first paints at the next start. */
const THEME_STORAGE = "o2cloud.theme";
const THEMES = ["auto", "light", "dark"] as const;

/** The page as `theme` (semantic.css's `data-theme`); the backend does
 * the window (commands::apply_theme). */
function applyTheme(theme: string | undefined) {
  const chosen = THEMES.find((known) => known === theme) ?? "auto";
  const root = document.documentElement;
  if (chosen === "auto") delete root.dataset.theme;
  else root.dataset.theme = chosen;
  saveChoice(THEME_STORAGE, chosen);
}

/** A theme chosen in Ajustes: shown and kept at once, with no «Guardar». */
async function changeTheme(theme: Theme) {
  const before = state.settings.theme ?? "auto";
  applyTheme(theme);
  try {
    state.settings = await invoke<Settings>("save_settings", {
      settings: { ...state.settings, theme, pinned_folders: allPins() },
    });
  } catch (error) {
    applyTheme(before);
    ($("#theme") as HTMLSelectElement).value = before;
    reportError(error);
  }
}

function saveSort(storage = SORT_STORAGE, sort = state.sort) {
  try {
    localStorage.setItem(storage, JSON.stringify(sort));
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

/** The service chosen in the login dialog. */
function loginChoice(): ServiceId {
  const checked = document.querySelector<HTMLInputElement>('input[name="login-service"]:checked');
  const value = checked?.value as ServiceId | undefined;
  return value && SERVICES.includes(value) && !$("#login-service").classList.contains("hidden") ? value : "o2";
}

/** The form of login chosen in the login dialog: the service's web page
 * (phone and SMS, kept alive while the app is open) or the CLI's app login
 * (the session that renews itself without SMS, with the user's OAuth
 * client). */
function loginMethod(): LoginMethod {
  const fieldset = $("#login-method");
  if (fieldset.classList.contains("hidden")) return "web";
  const checked = fieldset.querySelector<HTMLInputElement>('input[name="login-method"]:checked');
  return checked?.value === "app" ? "app" : "web";
}

/** The login dialog's help, for the service and form chosen. The web login
 * makes a session the service ends after a while unused; the backend keeps
 * it alive while the app is open (keep_alive.rs). The app login opens the
 * CLI's window once (phone and SMS) and then renews itself for about 60
 * days; the user supplies the OAuth client, which the app doesn't carry
 * and doesn't say where to get. */
function loginHelp(service: ServiceId, method: LoginMethod): string {
  if (method === "app") {
    const experimental =
      service === "movistar"
        ? " Movistar Cloud es experimental en Cúmulo: el autor del CLI lo ha probado con una cuenta real, pero con esta app aún no se ha probado."
        : "";
    return (
      `Se abrirá la ventana de inicio de sesión de app de ${serviceName(service)} para que introduzcas tu número de teléfono y el código SMS una vez. ` +
      "Después la sesión se renueva sola unos 60 días sin volver a pedir SMS. " +
      "Necesita el client id y el client secret que escribas tú: Cúmulo no trae ninguno. " +
      `El CLI los guarda con la sesión en el llavero del sistema.${experimental}`
    );
  }
  return service === "movistar"
    ? "Se abrirá la página de inicio de sesión de Movistar: entra como en su web. Movistar cierra la sesión si pasa un rato sin usarse; mientras Cúmulo está abierto, la mantiene activa. Movistar Cloud es experimental en Cúmulo: el autor del CLI lo ha probado con una cuenta real, pero con esta app aún no se ha probado."
    : "Se abrirá una ventana de O2 para que introduzcas tu número de teléfono y el código SMS. O2 cierra la sesión si pasa un rato sin usarse; mientras Cúmulo está abierto, la mantiene activa.";
}

function renderLoginMethod() {
  const method = loginMethod();
  $("#login-app-fields").classList.toggle("hidden", method !== "app");
  $("#login-btn").textContent = method === "app" ? "Iniciar sesión de app" : "Iniciar sesión";
  $("#login-help").textContent = loginHelp(loginChoice(), method);
}

function renderLoginChoice() {
  const service = loginChoice();
  setText($("#login-service-name"), serviceName(service));
  renderLoginMethod();
}

function clearLoginAppFields() {
  ($("#login-client-id") as HTMLInputElement).value = "";
  ($("#login-client-secret") as HTMLInputElement).value = "";
}

function clearSettingsAppFields() {
  ($("#settings-app-client-id") as HTMLInputElement).value = "";
  ($("#settings-app-client-secret") as HTMLInputElement).value = "";
}

function showLoginModal() {
  const modal = $("#login-modal");
  if (modal.classList.contains("hidden")) {
    // Movistar Cloud only with a CLI that has it. Chosen: the service of the
    // session that ended, or the one used or chosen last (O2 Cloud at first).
    const offered = state.session?.services?.includes("movistar") ?? false;
    $("#login-service").classList.toggle("hidden", !offered);
    const chosen: ServiceId = offered
      ? (state.session?.service ?? loadChoice(SERVICE_STORAGE, SERVICES, currentService))
      : "o2";
    for (const radio of document.querySelectorAll<HTMLInputElement>('input[name="login-service"]')) {
      radio.checked = radio.value === chosen;
    }
    // The app login only with a CLI that has it (`login_app` in its
    // capabilities). Web is the default; the user chooses app on purpose.
    const appOffered = state.session?.app_login === true;
    $("#login-method").classList.toggle("hidden", !appOffered);
    for (const radio of document.querySelectorAll<HTMLInputElement>('input[name="login-method"]')) {
      radio.checked = radio.value === "web";
    }
    renderLoginChoice();
  }
  modal.classList.remove("hidden");
  setLoginStatus("");
}

function hideLoginModal() {
  $("#login-modal").classList.add("hidden");
  clearLoginAppFields();
}

function setSettingsAppStatus(message: string, type: "info" | "error" = "info") {
  const el = $("#settings-app-status");
  el.textContent = message;
  el.className = `login-status ${type === "error" ? "error" : ""}`;
}

function showSettings() {
  listenBrainzError = null;
  setListenBrainzError("");
  populateSettings();
  $("#settings-modal").classList.remove("hidden");
  // Face recognition as it is now: it may have changed on the website.
  void loadFaces();
  void loadCacheUsage();
  void loadListenBrainzStatus();
}

// ---------- Ajustes: the cache ----------

/** The cache's figures shown last (what «Vaciar caché» frees is told from
 * them), and which measuring is the latest. */
let cacheUsage: CacheUsage | null = null;
let cacheAsked = 0;

/** Measure the cache again (each time Ajustes opens). */
async function loadCacheUsage() {
  const asked = ++cacheAsked;
  const box = $("#settings-cache");
  if (!cacheUsage) box.textContent = "Midiendo…";
  try {
    const usage = await invoke<CacheUsage>("cache_usage");
    if (asked === cacheAsked) renderCacheUsage(usage);
  } catch (error) {
    if (asked === cacheAsked) box.textContent = `No se ha podido medir: ${error}`;
  }
}

/** Ajustes › Caché: what the app keeps, by kind. */
function renderCacheUsage(usage: CacheUsage) {
  cacheUsage = usage;
  const lines = [
    `Listados de carpetas: ${formatSize(usage.listings)}`,
    `Fragmentos de subidas y descargas: ${formatSize(usage.transfers)}`,
    // Photos' items are only uploaded on macOS.
    IS_MAC || usage.photos ? `Fotos exportadas para subir: ${formatSize(usage.photos)}` : "",
    `Carpetas comprimidas para subir: ${formatSize(usage.zips)}`,
    `Biblioteca de subidas (temporal): ${formatSize(usage.library)}`,
    `Miniaturas y vistas previas (del sistema): ${formatSize(usage.webview)}`,
    usage.pending ? `Lo necesita la cola y se queda: ${formatSize(usage.pending)}` : "",
  ].filter(Boolean);
  $("#settings-cache").replaceChildren(
    ...lines.map((line) => {
      const div = document.createElement("div");
      div.textContent = line;
      return div;
    }),
  );
}

/** The app's own part of the cache, which «Vaciar caché» can free. */
function cacheOwnBytes(usage: CacheUsage): number {
  return usage.listings + usage.transfers + usage.photos + usage.zips + usage.library;
}

/** «Vaciar caché»: what the queue needs stays (local_cache::clear_cache). */
async function clearCache() {
  const button = $("#settings-clear-cache") as HTMLButtonElement;
  const before = cacheUsage;
  button.disabled = true;
  cacheAsked++;
  try {
    const left = await invoke<CacheUsage>("clear_cache");
    renderCacheUsage(left);
    const freed = before ? cacheOwnBytes(before) - cacheOwnBytes(left) : 0;
    toast(freed > 0 ? `Caché vaciada: ${formatSize(freed)} liberados` : "Caché vaciada", "success");
  } catch (error) {
    reportError(error);
  } finally {
    button.disabled = false;
  }
}

function hideSettings() {
  $("#settings-modal").classList.add("hidden");
  stopMusicPreview();
  clearSettingsAppFields();
  setSettingsAppStatus("");
  clearListenBrainzToken();
}

// ---------- Ajustes: listening to the slideshow's music ----------

/** The slideshow's music, played from Ajustes to choose it (from PR #4). */
let musicPreview: HTMLAudioElement | null = null;
/** The preview paused Música's player: it goes on when the preview stops. */
let previewPausedPlayer = false;

function musicPreviewPlaying(): boolean {
  return !!musicPreview && !musicPreview.paused;
}

/** The preview's button: «Escuchar» or «Pausar», and off with no music. */
function renderMusicPreview() {
  const button = $("#slideshow-music-preview") as HTMLButtonElement;
  const none = ($("#slideshow-music") as HTMLSelectElement).value === "none";
  const playing = musicPreviewPlaying();
  const glyph = playing ? "pause" : "play";
  button.disabled = none;
  if (button.dataset.icon !== glyph) {
    button.dataset.icon = glyph;
    button.replaceChildren(icon(glyph));
  }
  const label = none ? "Sin música" : playing ? "Pausar la música" : "Escuchar la música";
  button.setAttribute("aria-label", label);
  button.title = label;
}

/** Play the chosen music from its start, or stop it. */
function toggleMusicPreview() {
  const track = ($("#slideshow-music") as HTMLSelectElement).value;
  if (musicPreviewPlaying() || track === "none") {
    stopMusicPreview();
    return;
  }
  stopMusicPreview(false);
  // One music at a time: Música's song waits (as in the slideshow).
  const player = playerAudio();
  if (!player.paused) {
    player.pause();
    previewPausedPlayer = true;
  }
  const audio = new Audio(`/music/${track}.mp3`);
  // As loud as the slideshow plays it.
  audio.volume = 0.6;
  audio.addEventListener("play", renderMusicPreview);
  audio.addEventListener("pause", renderMusicPreview);
  audio.addEventListener("ended", () => {
    if (musicPreview === audio) stopMusicPreview();
  });
  musicPreview = audio;
  audio.play().catch(() => {
    if (musicPreview === audio) stopMusicPreview();
  });
  renderMusicPreview();
}

/** Another music chosen: it plays instead, if one was playing. */
function changeMusicPreview() {
  if (!musicPreviewPlaying()) {
    renderMusicPreview();
    return;
  }
  stopMusicPreview(false);
  toggleMusicPreview();
}

/** Stop the preview (Ajustes closed, the button, its end), and let the
 * song it paused go on (unless another music plays instead). */
function stopMusicPreview(resumePlayer = true) {
  const audio = musicPreview;
  musicPreview = null;
  if (audio) {
    audio.pause();
    audio.removeAttribute("src");
    audio.load();
  }
  if (resumePlayer && previewPausedPlayer) {
    previewPausedPlayer = false;
    const player = playerAudio();
    if (player.getAttribute("src")) void player.play().catch(() => updatePlayButton());
  }
  renderMusicPreview();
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
  // What had the focus before a dialog: the code that opens one may already
  // have put it in its field when this hears of it (accesibilidad.md A2).
  let outside: HTMLElement | null = null;
  document.addEventListener("focusin", (event) => {
    const target = event.target as HTMLElement;
    // Not a menu's item: the menu is gone by then.
    if (!target.closest?.(".modal, #menu")) outside = target;
  });
  const observer = new MutationObserver((records) => {
    for (const record of records) {
      const modal = record.target as HTMLElement;
      const open = !modal.classList.contains("hidden");
      if (open && !returnTo.has(modal)) {
        const active = document.activeElement as HTMLElement | null;
        returnTo.set(modal, active && modal.contains(active) ? outside : active);
        // After the code that opened it has filled it in.
        window.setTimeout(() => {
          if (modal.contains(document.activeElement)) return;
          const dialog =
            modal.getAttribute("role") === "dialog"
              ? modal
              : (modal.querySelector<HTMLElement>("[role=dialog]") ?? modal);
          // What it says to start on (Ajustes, long: its heading); else its
          // first control, past the head's ✕. Not the first text field
          // wherever it is: in Ajustes that was a speed limit, far down.
          const marked = [...dialog.querySelectorAll<HTMLElement>("[data-initial-focus]")].find(
            (el) => el.offsetParent !== null,
          );
          const controls = visibleFocusables(dialog);
          const first = marked ?? controls.find((el) => !el.closest(".modal-head")) ?? controls[0];
          first?.focus();
          // Nothing to focus yet (still loading, or hidden): the dialog.
          if (!dialog.contains(document.activeElement)) dialog.focus();
        }, 0);
      } else if (!open && returnTo.has(modal)) {
        const previous = returnTo.get(modal);
        returnTo.delete(modal);
        // Back where it was; if that is gone (or hidden), to the list.
        if (previous && document.contains(previous) && previous !== document.body && previous.offsetParent !== null) previous.focus();
        else if (!anyModalOpen()) focusView();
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

// ---------- Session ----------

/** No chip for the session any more (critica.md §3): connected is the normal
 * state. Without one, the sidebar's footer says so and logs in
 * (renderActivitySummary), and so does the content; who is connected is in
 * Ajustes › Sesión and in the space used's tooltip. */
function renderSession() {
  document.body.dataset.session = state.session?.logged_in ? "in" : "out";
  // The space used and Papelera's count were the session's: they go with
  // it, and a login asks for them again.
  if (!state.session?.logged_in) {
    $("#quota").classList.add("hidden");
    if (trashCount !== null) {
      trashCount = null;
      renderPlaces();
    }
  }
  // The content's empty state and the footer say it.
  renderListing();
  renderQueue();
  // And Ajustes, if open: the session may change behind it (keep_alive.rs).
  // Its switch for Personas is off without one.
  if (!$("#settings-modal").classList.contains("hidden")) {
    renderSettingsSession();
    renderFaces();
  }
}

function storageLabel(storage: StorageSpace): string {
  return storage.nolimit
    ? `${formatSize(storage.used)} usados`
    : `${formatSize(storage.used)} de ${formatSize(storage.quota)}`;
}

async function refreshQuota() {
  const box = $("#quota");
  const text = $("#quota-text");
  const bar = $("#quota-bar");
  try {
    const quota = await invoke<StorageSpace>("get_quota");
    homeState.quota = quota;
    if (currentCrumb().virtual === HOME.virtual) renderHome();
    text.textContent = storageLabel(quota);
    box.classList.remove("hidden");
    const limited = !quota.nolimit && quota.quota > 0;
    bar.classList.toggle("hidden", !limited);
    if (limited) {
      const percent = Math.min(100, (quota.used / quota.quota) * 100);
      $("#quota-fill").style.width = `${percent}%`;
      bar.setAttribute("aria-valuenow", String(Math.round(percent)));
      bar.setAttribute("aria-valuetext", storageLabel(quota));
    }
    box.title = [
      state.session?.phone ? `Sesión de ${state.session.phone}` : "",
      quota.free ? `Libre: ${formatSize(quota.free)}` : "",
      quota.softdeleted ? `En la papelera: ${formatSize(quota.softdeleted)}` : "",
    ]
      .filter(Boolean)
      .join(" · ");
  } catch {
    box.classList.add("hidden");
    // Inicio's cards say so, unless they have what it said before.
    if (!homeState.quota) {
      homeState.quota = null;
      if (currentCrumb().virtual === HOME.virtual) renderHome();
    }
  }
}

// ---------- Sidebar and path bar ----------
//
// The sidebar goes by what you do (critica.md §3): Archivos (the account's
// root and the folders you pin), Fotos, Biblioteca, then Enlaces compartidos
// and Papelera, always in the same place; and a footer with the transfers
// and the space used. For the keyboard it is one Tab stop: the arrows go
// from place to place, Enter or Space opens one (accesibilidad.md §3.3).

/** An entry of the sidebar. Its `key` stays the same when the sidebar is
 * drawn again, so the keyboard focus can go back to it. */
interface Place {
  key: string;
  icon: IconName;
  label: string;
  stack: Crumb[];
  /** A pinned folder's pin (its context menu unpins it). */
  pin?: PinnedFolder;
  /** A pinned folder no longer where it was. */
  missing?: boolean;
  /** Items in it, when known (Papelera). */
  count?: number | null;
}

interface PlaceSection {
  id: string;
  title?: string;
  places: Place[];
  hint?: string;
}

const sidebar = {
  /** The place with the Tab stop: where the arrows were last, or where you are. */
  focusKey: null as string | null,
  /** The place you were in when it was last drawn. */
  current: null as string | null,
};

/** Pinned folders that a listing no longer shows where they were. */
const missingPins = new Set<number>();
/** The settings are loaded: until then, no hint about pinning. */
let settingsLoaded = false;
/** What Papelera has, for its count in the sidebar (null: not known yet). */
let trashCount: number | null = null;

/** The pinned folders of the session's service: folder IDs are each
 * account's (a pin from before 1.1 is O2 Cloud's). */
function pinnedFolders(): PinnedFolder[] {
  return (state.settings.pinned_folders ?? []).filter((pin) => (pin.service ?? "o2") === currentService);
}

/** Every pin, of every service: what Settings keeps. */
function allPins(): PinnedFolder[] {
  return state.settings.pinned_folders ?? [];
}

/** `pins` (the session's service's) with the other services' kept. O2
 * Cloud's say no service, as before 1.1. */
function withOtherPins(pins: PinnedFolder[]): PinnedFolder[] {
  const service = currentService === "o2" ? undefined : currentService;
  const others = allPins().filter((pin) => (pin.service ?? "o2") !== currentService);
  const mine = pins.map((pin): PinnedFolder => {
    const copy: PinnedFolder = { id: pin.id, name: pin.name, path: pin.path };
    if (service) copy.service = service;
    return copy;
  });
  return [...others, ...mine];
}

function pinOf(id: number | null | undefined): PinnedFolder | undefined {
  return id == null ? undefined : pinnedFolders().find((pin) => pin.id === id);
}

/** The way to a folder from the root, by its path: the folders on the way
 * open by their path; the folder itself by its ID. */
function stackForPath(path: string, id: number | null): Crumb[] {
  const parts = path.split("/").filter(Boolean);
  const stack: Crumb[] = [ROOT];
  parts.forEach((name, index) => {
    const last = index === parts.length - 1;
    const known = index === 0 && !last ? state.rootFolders.find((folder) => folder.name === name) : undefined;
    stack.push({ id: last ? id : (known?.id ?? null), name, path: `/${parts.slice(0, index + 1).join("/")}` });
  });
  return stack;
}

function sidebarSections(): PlaceSection[] {
  const files: Place[] = [{ key: "root", icon: "cloud", label: ROOT.name, stack: [ROOT] }];
  for (const pin of pinnedFolders()) {
    files.push({
      key: `pin:${pin.id}`,
      icon: "folder",
      label: pin.name,
      stack: stackForPath(pin.path, pin.id),
      pin,
      missing: missingPins.has(pin.id),
    });
  }
  const photos: Place[] = [];
  if (state.settings.group_camera) {
    photos.push({ key: "camera", icon: "camera", label: CAMERA.name, stack: [ROOT, CAMERA] });
  }
  photos.push(
    { key: "moments", icon: "sparkles", label: MOMENTS.name, stack: [ROOT, MOMENTS] },
    { key: "places", icon: "map-pin", label: PLACES.name, stack: [ROOT, PLACES] },
    { key: "people", icon: "users-round", label: PEOPLE.name, stack: [ROOT, PEOPLE] },
  );
  return [
    // The account at a glance and what came last, before its folders (as
    // Finder's Recientes).
    {
      id: "home",
      places: [
        { key: "home", icon: "house", label: HOME.name, stack: [ROOT, HOME] },
        { key: "recent", icon: "clock", label: RECENT.name, stack: [ROOT, RECENT] },
      ],
    },
    {
      id: "files",
      title: "Archivos",
      places: files,
      // No pins are made for you: until you pin one, how to.
      hint:
        settingsLoaded && !pinnedFolders().length
          ? "Fija carpetas aquí con clic derecho › Añadir a la barra lateral"
          : undefined,
    },
    { id: "photos", title: "Fotos", places: photos },
    {
      id: "library",
      title: "Biblioteca",
      places: [
        { key: "music", icon: "music", label: MUSIC.name, stack: [ROOT, MUSIC] },
        { key: "documents", icon: "file-text", label: DOCUMENTS.name, stack: [ROOT, DOCUMENTS] },
      ],
    },
    {
      id: "more",
      places: [
        { key: "shares", icon: "link", label: SHARES.name, stack: [ROOT, SHARES] },
        { key: "trash", icon: "trash-2", label: TRASH.name, stack: [ROOT, TRASH], count: trashCount },
      ],
    },
  ];
}

/** The sidebar's place you are in: the section of a grouping, the deepest
 * pinned folder you are in, or the root; none for a search. */
function currentPlaceKey(): string | null {
  const section = state.stack[1]?.virtual ?? "";
  const sections: Record<string, string> = {
    [TRASH_VIEW]: "trash",
    [SHARES_VIEW]: "shares",
    home: "home",
    recent: "recent",
    camera: "camera",
    "labels:moments": "moments",
    "labels:places": "places",
    "labels:people": "people",
    "media:music": "music",
    "media:documents": "documents",
  };
  if (sections[section]) return sections[section];
  for (let index = state.stack.length - 1; index >= 1; index--) {
    const crumb = state.stack[index];
    if (crumb.virtual) break;
    const pin = pinnedFolders().find((item) =>
      crumb.id != null ? item.id === crumb.id : item.path === crumb.path,
    );
    if (pin) return `pin:${pin.id}`;
  }
  return state.stack.some((crumb) => crumb.virtual?.startsWith(SEARCH)) ? null : "root";
}

function placeButton(place: Place, current: boolean): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "place";
  button.dataset.key = place.key;
  button.tabIndex = -1;
  if (current) {
    button.classList.add("active");
    button.setAttribute("aria-current", "page");
  }
  button.title = place.missing
    ? `${place.label}: no se encuentra en ${parentPath(place.pin!.path)}; puede que se haya borrado o movido`
    : (place.pin?.path ?? place.label);
  if (place.missing) button.classList.add("missing");
  const label = document.createElement("span");
  label.className = "place-label";
  label.textContent = place.label;
  button.append(icon(place.icon), label);
  if (place.missing) {
    const note = document.createElement("span");
    note.className = "sr-only";
    note.textContent = ", no se encuentra";
    button.appendChild(note);
  }
  if (place.count) {
    // The number for the eye; for a screen reader, what it counts.
    const count = document.createElement("span");
    count.className = "place-count";
    count.setAttribute("aria-hidden", "true");
    count.textContent = place.count.toLocaleString("es-ES");
    const spoken = document.createElement("span");
    spoken.className = "sr-only";
    spoken.textContent = `, ${plural(place.count, "elemento", "elementos")}`;
    button.append(count, spoken);
  }
  // A click from the keyboard (Intro, Espacio) has no mouse clicks counted.
  button.addEventListener("click", (event) => openPlace(place, event.detail === 0));
  button.addEventListener("contextmenu", (event) => {
    event.preventDefault();
    event.stopPropagation();
    showPlaceMenu(place, event.clientX, event.clientY);
  });
  return button;
}

/** Draw the sidebar. The keyboard focus, if it was in it, stays on its place. */
function renderPlaces() {
  const nav = $("#sidebar-nav");
  const focused = nav.contains(document.activeElement)
    ? ((document.activeElement as HTMLElement).dataset.key ?? null)
    : null;
  const current = currentPlaceKey();
  // Somewhere else now: the Tab stop goes with you.
  if (current !== sidebar.current) {
    sidebar.current = current;
    sidebar.focusKey = current;
  }
  const sections = sidebarSections();
  const buttons: HTMLButtonElement[] = [];
  nav.replaceChildren(
    ...sections.map((section) => {
      const group = document.createElement("div");
      group.className = `sidebar-section${section.title ? "" : " sidebar-section-fixed"}`;
      group.id = `nav-${section.id}`;
      const list = document.createElement("ul");
      list.className = "places";
      list.setAttribute("role", "list");
      if (section.title) {
        const heading = document.createElement("h2");
        heading.className = "sidebar-label";
        heading.id = `nav-${section.id}-title`;
        heading.textContent = section.title;
        list.setAttribute("aria-labelledby", heading.id);
        group.appendChild(heading);
      }
      for (const place of section.places) {
        const item = document.createElement("li");
        const button = placeButton(place, place.key === current);
        buttons.push(button);
        item.appendChild(button);
        list.appendChild(item);
      }
      group.appendChild(list);
      if (section.hint) {
        const hint = document.createElement("p");
        hint.className = "sidebar-hint";
        hint.textContent = section.hint;
        group.appendChild(hint);
      }
      return group;
    }),
  );
  const keyed = (key: string | null) => buttons.find((button) => button.dataset.key === key);
  const stop = keyed(focused) ?? keyed(sidebar.focusKey) ?? keyed(current) ?? buttons[0];
  stop.tabIndex = 0;
  if (focused) stop.focus();
}

/** Move the sidebar's Tab stop to `button`, and the focus with it. */
function focusPlace(button: HTMLButtonElement) {
  for (const other of document.querySelectorAll<HTMLButtonElement>("#sidebar-nav .place")) other.tabIndex = -1;
  button.tabIndex = 0;
  sidebar.focusKey = button.dataset.key ?? null;
  button.focus();
}

/** Open a place, and take the keyboard to what it shows (its list), as the
 * arrow keys then move through it. Opened with the keyboard, a ring shows
 * where the focus went (a click focuses the list too, without it). */
function openPlace(place: Place, keyboard = false) {
  sidebar.focusKey = place.key;
  // A drawer gives way to what it opened.
  if (drawerOpen()) closeDrawer({ restoreFocus: false });
  navigate(place.stack);
  // Moments and Inicio are cards and Lugares a map: the content as a whole.
  const tableShown =
    !["moments", "places", "home"].includes(place.key) && !$("#table-wrap").classList.contains("hidden");
  const target = tableShown ? $("#table-wrap") : $("#content");
  target.focus({ preventScroll: true });
  if (keyboard && document.activeElement === target) {
    target.classList.add("focus-ring");
    target.addEventListener("blur", () => target.classList.remove("focus-ring"), { once: true });
  }
}

/** The sidebar's keys: ↑ ↓ Inicio Fin move between places; Intro and
 * Espacio open one (the button's own); Mayús+F10 or the menu key, its menu.
 * None reaches the list's shortcuts. */
function onSidebarKey(event: KeyboardEvent) {
  const button = (event.target as HTMLElement).closest<HTMLButtonElement>(".place");
  if (!button) return;
  const buttons = [...document.querySelectorAll<HTMLButtonElement>("#sidebar-nav .place")];
  const index = buttons.indexOf(button);
  const mod = event.metaKey || event.ctrlKey || event.altKey;
  let next = -1;
  if (event.key === "ArrowDown" && !mod) next = Math.min(buttons.length - 1, index + 1);
  else if (event.key === "ArrowUp" && !mod) next = Math.max(0, index - 1);
  else if (event.key === "Home") next = 0;
  else if (event.key === "End") next = buttons.length - 1;
  else if (event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey)) {
    event.preventDefault();
    event.stopPropagation();
    const place = sidebarSections()
      .flatMap((section) => section.places)
      .find((item) => item.key === button.dataset.key);
    const rect = button.getBoundingClientRect();
    if (place) showPlaceMenu(place, rect.left + 24, rect.bottom, button);
    return;
  } else if ([" ", "Enter", "Delete", "Backspace"].includes(event.key) && !event.metaKey && !event.ctrlKey) {
    // The button's own (Intro, Espacio); not the list's (preview, trash).
    event.stopPropagation();
    return;
  } else {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  focusPlace(buttons[next]);
}

/** A place's context menu: a pinned folder's (open, order, unpin). */
function showPlaceMenu(place: Place, x: number, y: number, returnFocus?: HTMLElement) {
  const pin = place.pin;
  if (!pin) return;
  const pins = pinnedFolders();
  const index = pins.findIndex((item) => item.id === pin.id);
  showMenu(
    [
      { label: "Abrir", icon: "folder-open", hint: "↩", run: () => openPlace(place) },
      "separator",
      { label: "Subir en la lista", icon: "arrow-up", disabled: index <= 0, run: () => movePin(pin.id, -1) },
      { label: "Bajar en la lista", icon: "arrow-down", disabled: index >= pins.length - 1, run: () => movePin(pin.id, 1) },
      "separator",
      { label: "Quitar de la barra lateral", icon: "pin-off", run: () => unpinFolder(pin.id) },
    ],
    x,
    y,
    returnFocus,
  );
}

/** Save the pinned folders (with the rest of the settings as they are),
 * and show them at once. */
async function savePins(pins: PinnedFolder[]) {
  const before = allPins();
  state.settings = { ...state.settings, pinned_folders: withOtherPins(pins) };
  renderPlaces();
  updatePinButtons();
  try {
    const saved = await invoke<Settings>("save_settings", { settings: state.settings });
    // A backend from before 1.0 doesn't keep them: until it restarts, ours.
    state.settings = { ...saved, pinned_folders: saved.pinned_folders ?? allPins() };
  } catch (error) {
    state.settings = { ...state.settings, pinned_folders: before };
    renderPlaces();
    updatePinButtons();
    reportError(error);
  }
}

function pinFolder(folder: PinnedFolder) {
  if (pinOf(folder.id)) return;
  missingPins.delete(folder.id);
  void savePins([...pinnedFolders(), folder]);
  announce(`«${folder.name}» está ahora en la barra lateral.`);
}

function unpinFolder(id: number) {
  const pin = pinOf(id);
  if (!pin) return;
  missingPins.delete(id);
  void savePins(pinnedFolders().filter((item) => item.id !== id));
  announce(`«${pin.name}» ya no está en la barra lateral.`);
}

function movePin(id: number, step: number) {
  const pins = [...pinnedFolders()];
  const from = pins.findIndex((pin) => pin.id === id);
  const to = from + step;
  if (from < 0 || to < 0 || to >= pins.length) return;
  [pins[from], pins[to]] = [pins[to], pins[from]];
  void savePins(pins);
}

/** A folder of the list as a pin: its path is only known where folders are. */
function folderPin(entry: FolderEntry): PinnedFolder | null {
  const crumb = currentCrumb();
  const path = entry.folder.path ?? (crumb.virtual ? null : joinPath(crumb.path, entry.folder.name));
  return path ? { id: entry.folder.id, name: entry.folder.name, path } : null;
}

/** The folder on show as a pin, if it's one that can be pinned. */
function currentFolderPin(): PinnedFolder | null {
  const crumb = currentCrumb();
  if (crumb.virtual || crumb.id == null || state.stack.length < 2) return null;
  return { id: crumb.id, name: crumb.name, path: crumb.path };
}

/** The pin button of each folder row, as the pins are now. */
function updatePinButtons() {
  for (const [key, row] of rowByKey) {
    const button = row.querySelector<HTMLButtonElement>(".row-action.pin-action");
    if (!button || !key.startsWith("folder:")) continue;
    const entry = visibleEntries().find((item) => item.key === key);
    if (entry?.kind === "folder") setPinButton(button, entry);
  }
}

function setPinButton(button: HTMLButtonElement, entry: FolderEntry) {
  const pinned = !!pinOf(entry.folder.id);
  const label = pinned
    ? `Quitar ${entry.name} de la barra lateral`
    : `Añadir ${entry.name} a la barra lateral`;
  button.title = label;
  button.setAttribute("aria-label", label);
  button.classList.toggle("pinned", pinned);
  button.replaceChildren(icon(pinned ? "pin-off" : "pin"));
}

/**
 * What a listing says of the pinned folders: a new name or path (renamed or
 * moved elsewhere, found by its ID), or gone from the folder it was in.
 */
function reconcilePins(crumb: Crumb, listing: LogicalListing) {
  const pins = pinnedFolders();
  const view = crumb.virtual ?? "";
  const searching = view.startsWith(SEARCH);
  if (!pins.length || (view && !searching)) return;
  let changed = false;
  const next = pins.map((pin) => {
    const found = listing.folders.find((folder) => folder.id === pin.id);
    if (!found) return pin;
    missingPins.delete(pin.id);
    const path = found.path ?? joinPath(crumb.path, found.name);
    if (found.name === pin.name && path === pin.path) return pin;
    changed = true;
    return { id: pin.id, name: found.name, path };
  });
  // A saved listing may be old: only a fresh one says a folder is gone.
  if (!searching && !listing.stale) {
    for (const pin of next) {
      const here = parentPath(pin.path) === normalPath(crumb.path);
      if (here && !listing.folders.some((folder) => folder.id === pin.id)) missingPins.add(pin.id);
    }
  }
  if (changed) void savePins(next);
}

/** Pins at `from` or inside it now live at `to` (a folder renamed or moved
 * here); with `to` null, they go (a folder moved to the trash). */
function repathPins(id: number, from: string | null, to: string | null) {
  const inside = (path: string) => from != null && (path === from || path.startsWith(`${from}/`));
  const pins = pinnedFolders();
  if (!pins.some((pin) => pin.id === id || inside(pin.path))) return;
  const next: PinnedFolder[] = [];
  for (const pin of pins) {
    if (pin.id !== id && !inside(pin.path)) {
      next.push(pin);
      continue;
    }
    if (to == null) continue;
    const path = pin.id === id || from == null ? to : `${to}${pin.path.slice(from.length)}`;
    next.push({ ...pin, path, name: pin.id === id ? lastSegment(to) : pin.name });
  }
  void savePins(next);
}

/** Tell a screen reader something that changed out of its sight. */
function announce(text: string) {
  const region = $("#announcer");
  region.textContent = "";
  window.setTimeout(() => (region.textContent = text), 50);
}

/** How many items Papelera has, for the sidebar and Inicio's card. */
let trashCountSeq = 0;
async function refreshTrashCount() {
  if (!state.session?.logged_in) return;
  const seq = ++trashCountSeq;
  try {
    const listing = await invoke<TrashListing>("trash_list");
    if (seq !== trashCountSeq) return;
    trashCount = listing.items.length;
    renderPlaces();
    if (currentCrumb().virtual === HOME.virtual) renderHomeCards();
  } catch {
    // The sidebar shows no count.
  }
}

function renderPathbar() {
  const nav = $("#breadcrumbs");
  nav.replaceChildren();
  // Inicio, Recientes, Fotos, Biblioteca, Papelera and Enlaces are sections
  // of their own, not folders of O2 Cloud: their path starts with them.
  const section = state.stack[1]?.virtual ?? "";
  const first =
    section.startsWith("labels:") ||
    section.startsWith("media:") ||
    section === TRASH_VIEW ||
    section === SHARES_VIEW ||
    section === RECENT.virtual ||
    section === HOME.virtual
      ? 1
      : 0;
  state.stack.forEach((crumb, index) => {
    if (index < first) return;
    if (index > first) {
      const sep = icon("chevron-right", "xs");
      sep.classList.add("crumb-sep");
      nav.appendChild(sep);
    }
    // Where you are: the view's title, and the page's heading.
    if (index === state.stack.length - 1) {
      const title = document.createElement("h1");
      title.className = "crumb current";
      title.textContent = crumb.name;
      title.title = crumb.name;
      title.setAttribute("aria-current", "location");
      nav.appendChild(title);
      return;
    }
    const button = document.createElement("button");
    button.type = "button";
    button.className = "crumb";
    button.textContent = crumb.name;
    button.title = crumb.name;
    button.addEventListener("click", () => {
      navigate(state.stack.slice(0, index + 1));
      // The crumbs are drawn again: the focus goes to what they open.
      focusView();
    });
    nav.appendChild(button);
  });
  renderHistoryButtons();
  fitPathbar();
  const crumb = currentCrumb();
  document.title = `${crumb.name} — Cúmulo`;
  $(".file-table").setAttribute("aria-label", crumb.name);
  renderSearchScope();
  const kinds: Record<string, string> = { "media:music": "Música", "media:documents": "Documentos", recent: "Recientes" };
  $("#drop-text").textContent = kinds[crumb.virtual ?? ""]
    ? `Suelta para subir a ${serviceName()}: aparecerá en ${kinds[crumb.virtual!]}`
    : groupedView() === "labels"
      ? "Aquí no se puede subir"
      : `Suelta para subir a ${crumb.virtual ? serviceName() : crumb.name}`;
}

/** Where you have been, for ‹ and › (⌘[ and ⌘]), as in Finder; the up
 * arrow (⌘↑) and the path go to the folders above. */
const visits = { back: [] as Crumb[][], forward: [] as Crumb[][] };
const VISITS_KEPT = 50;

/** Show `stack`. A visit goes into the history (unless it is where you
 * already are); going back or forward through it doesn't. */
/** The path when it doesn't fit (a deep folder, a narrow window, Actividad
 * docked): the folders above go, from the first, into a «…» with a menu,
 * so the title keeps its room and every folder above is still a click (or
 * ⌘↑) away; if the title still doesn't fit, the view's switch beside it
 * (Lista/Iconos, Lista/Galería) keeps one button. Measured again when the
 * toolbar changes width, or the switches beside the path come or go. */
function fitPathbar() {
  const nav = $("#breadcrumbs");
  const toolbar = $(".toolbar");
  // The «…» and its chevron, from the last time.
  for (const old of nav.querySelectorAll(".crumb-more, .crumb-more-sep")) old.remove();
  toolbar.classList.remove("path-cramped");
  const crumbs = [...nav.querySelectorAll<HTMLButtonElement>("button.crumb")];
  for (const crumb of crumbs) {
    crumb.hidden = false;
    (crumb.nextElementSibling as HTMLElement | null)?.removeAttribute("hidden");
  }
  // Too narrow: the path overflows, or the title is cut short (it gives way
  // first, down to a few letters).
  const title = nav.querySelector<HTMLElement>(".crumb.current");
  const cramped = () => nav.scrollWidth > nav.clientWidth + 1 || (!!title && title.scrollWidth > title.clientWidth + 1);
  if (!cramped()) return;
  if (crumbs.length) foldPathbar(nav, crumbs, cramped);
  if (cramped()) toolbar.classList.add("path-cramped");
}

/** The folders above into «…», from the first, while the path is cramped. */
function foldPathbar(nav: HTMLElement, crumbs: HTMLButtonElement[], cramped: () => boolean) {
  const more = document.createElement("button");
  more.type = "button";
  more.className = "crumb crumb-more";
  more.setAttribute("aria-haspopup", "menu");
  more.setAttribute("aria-expanded", "false");
  more.setAttribute("aria-label", "Carpetas de más arriba");
  more.title = "Carpetas de más arriba";
  more.appendChild(icon("ellipsis"));
  const sep = icon("chevron-right", "xs");
  sep.classList.add("crumb-sep", "crumb-more-sep");
  nav.prepend(more, sep);
  const hidden: HTMLButtonElement[] = [];
  for (const crumb of crumbs) {
    if (!cramped()) break;
    crumb.hidden = true;
    (crumb.nextElementSibling as HTMLElement | null)?.setAttribute("hidden", "");
    hidden.push(crumb);
  }
  more.addEventListener("click", (event) => {
    event.stopPropagation();
    if (menuButton === more && menuOpen()) {
      hideMenu();
      return;
    }
    showMenuFrom(
      more,
      hidden.map((crumb) => ({ label: crumb.textContent ?? "", icon: "folder", run: () => crumb.click() })),
      "start",
      event.detail === 0,
    );
  });
}

function navigate(stack: Crumb[], how: "visit" | "history" = "visit") {
  if (how === "visit" && crumbKey(currentCrumb()) !== crumbKey(stack[stack.length - 1])) {
    visits.back.push(state.stack);
    if (visits.back.length > VISITS_KEPT) visits.back.shift();
    visits.forward = [];
  }
  // What an action in Papelera or Enlaces couldn't do is said until you
  // leave the view.
  if (crumbKey(currentCrumb()) !== crumbKey(stack[stack.length - 1])) {
    state.rowErrors.clear();
    trashNotice = null;
  }
  state.stack = stack;
  state.selected.clear();
  state.anchor = null;
  state.cursor = null;
  cancelFilter();
  state.filter = "";
  ($("#search") as HTMLInputElement).value = "";
  hideMenu();
  void refresh();
  renderSearchScope();
}

function goUp() {
  if (state.stack.length > 1) navigate(state.stack.slice(0, -1));
}

function goBack() {
  const previous = visits.back.pop();
  if (!previous) return;
  visits.forward.push(state.stack);
  navigate(previous, "history");
}

function goForward() {
  const next = visits.forward.pop();
  if (!next) return;
  visits.back.push(state.stack);
  navigate(next, "history");
}

function renderHistoryButtons() {
  const back = $("#back-btn") as HTMLButtonElement;
  const forward = $("#forward-btn") as HTMLButtonElement;
  // A disabled button can't keep the focus: it goes to the list.
  const lost = (back === document.activeElement && !visits.back.length) || (forward === document.activeElement && !visits.forward.length);
  back.disabled = !visits.back.length;
  forward.disabled = !visits.forward.length;
  if (lost) focusView();
}

/** The focus to what the view shows: its list, or the content as a whole
 * (Momentos' cards, Lugares' map). */
function focusView() {
  const list = $("#table-wrap");
  const target = !list.classList.contains("hidden") && list.offsetParent !== null ? list : $("#content");
  target.focus({ preventScroll: true });
}

function openFolder(folder: RemoteFolder) {
  const crumb = currentCrumb();
  navigate([
    ...state.stack,
    { id: folder.id, name: folder.name, path: folder.path ?? joinPath(crumb.path, folder.name) },
  ]);
}

function openVirtualFolder(folder: VirtualFolder) {
  navigate([
    ...state.stack,
    {
      id: null,
      name: folderTitle(folder),
      path: currentCrumb().path,
      virtual: folder.key,
      group: folder.kind,
      sourceName: folder.name,
    },
  ]);
}

/** A moment's name with its day as people read it ("… · 26 nov 2026"). */
function folderTitle(folder: VirtualFolder): string {
  if (folder.kind === "music-folder") return lastSegment(folder.name);
  // Two «Greatest Hits» apart in the path too.
  if (folder.kind === "music-album") return folder.artist ? `${folder.name} · ${folder.artist}` : folder.name;
  if (folder.kind === "music-artist" || folder.kind === "music-genre") return folder.name;
  const day = folder.date?.slice(0, 10);
  if (!day || !/^\d{4}-\d{2}-\d{2}$/.test(day)) return folder.name;
  return `${folder.name} · ${new Date(`${day}T12:00:00`).toLocaleDateString("es-ES", { dateStyle: "medium" })}`;
}

// ---------- Entries: sorting and filtering ----------

const collator = new Intl.Collator("es", { numeric: true, sensitivity: "base" });

function normalize(text: string): string {
  return text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();
}

function sizeOf(entry: Entry): number {
  switch (entry.kind) {
    case "file":
      return entry.file.size;
    case "trash":
      return entry.item.size ?? 0;
    case "share":
      // Enlaces' «Usos» column sorts as the others' sizes.
      return entry.link.uses ?? 0;
    default:
      return entry.folder.size;
  }
}

/** Its date for a column: a file's date or when it was added; in Papelera,
 * when it was deleted and when O2 deletes it for good; in Enlaces, when a
 * link to files was made (O2 doesn't say it of a folder's). */
function dateOf(entry: Entry, key: "date" | "added" = "date"): number | null {
  if (entry.kind === "file") return timeOf(key === "added" ? entry.file.added : entry.file.date);
  if (entry.kind === "trash") return timeOf(key === "added" ? entry.item.expires : entry.item.deleted);
  if (entry.kind === "share") return key === "date" ? timeOf(entry.link.created) : null;
  return null;
}

/** Which table a view shows: files and folders, Papelera's or Enlaces'. */
function viewKind(crumb: Crumb = currentCrumb()): "files" | "trash" | "shares" {
  if (crumb.virtual === TRASH_VIEW) return "trash";
  if (crumb.virtual === SHARES_VIEW) return "shares";
  return "files";
}

/** The columns a view's table has: a folder's, Papelera's, Enlaces', the
 * songs of Música (by their tags: # · Título · Artista · Álbum · Género ·
 * Duración), an album's (without the album or genre), Documentos' (with
 * «Ubicación») and Recientes' (the same, in its own order). */
type TableKind = "files" | "trash" | "shares" | "music" | "album" | "documents" | "recent";

function tableKind(crumb: Crumb = currentCrumb()): TableKind {
  const kind = viewKind(crumb);
  if (kind !== "files") return kind;
  const view = crumb.virtual ?? "";
  if (view.startsWith(MUSIC_ALBUM)) return "album";
  if (
    view.startsWith(MUSIC_FOLDER) ||
    view.startsWith(MUSIC_ARTIST) ||
    view.startsWith(MUSIC_GENRE) ||
    (view === MUSIC.virtual && musicView === "songs")
  ) {
    return "music";
  }
  if (view === DOCUMENTS.virtual) return "documents";
  if (view === RECENT.virtual) return "recent";
  return "files";
}

/** Each table's order. Folders remember theirs (SORT_STORAGE), and Música
 * its own; Papelera starts with what was deleted last, Enlaces by name, and
 * Recientes with what was added last (its reason to be). */
const viewSorts: Record<"trash" | "shares" | "music" | "recent", { key: SortKey; dir: 1 | -1 }> = {
  trash: { key: "date", dir: -1 },
  shares: { key: "name", dir: 1 },
  music: loadSort(MUSIC_SORT_STORAGE, ["name", "artist", "album", "genre", "duration"], { key: "artist", dir: 1 }),
  recent: { key: "added", dir: -1 },
};

function activeSort(): { key: SortKey; dir: 1 | -1 } {
  const kind = tableKind();
  return kind === "trash" || kind === "shares" || kind === "music" || kind === "recent" ? viewSorts[kind] : state.sort;
}

function setActiveSort(sort: { key: SortKey; dir: 1 | -1 }) {
  const kind = tableKind();
  // An album keeps its songs' order (by track number): its headers sort
  // nothing, and the folders' order isn't theirs to change.
  if (kind === "album") return;
  if (kind === "music") {
    viewSorts.music = sort;
    saveSort(MUSIC_SORT_STORAGE, sort);
  } else if (kind === "trash" || kind === "shares" || kind === "recent") {
    viewSorts[kind] = sort;
  } else {
    state.sort = sort;
    saveSort();
  }
}

/** The songs of the listing on screen, by file ID (their tags). */
let songsCache = { listing: null as LogicalListing | null, byId: new Map<number, Track>() };

function songOf(entry: Entry): Track | undefined {
  if (entry.kind !== "file" || entry.file.normal_id == null) return undefined;
  const listing = state.listing;
  if (songsCache.listing !== listing) {
    songsCache = { listing, byId: new Map((listing?.tracks ?? []).map((track) => [track.id, track])) };
  }
  return songsCache.byId.get(entry.file.normal_id);
}

/** A tag to sort by: the unknown ones last whichever the direction. */
function compareTags(a: string | null | undefined, b: string | null | undefined, dir: number): number {
  if (!a !== !b) return a ? -1 : 1;
  return a && b ? collator.compare(a, b) * dir : 0;
}

/** A song's title as its row shows it. */
function songTitle(entry: Entry): string {
  const song = songOf(entry);
  return song ? trackTitle(song) : entry.name.replace(/\.[^.]+$/, "");
}

/** By the chosen column; unknown dates last; then by name. Songs by their
 * tags: an artist's by album and track, as Music does. */
function compareEntries(a: Entry, b: Entry): number {
  const { key, dir } = activeSort();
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
  } else if (key === "artist" || key === "album" || key === "genre" || key === "duration") {
    const sa = songOf(a);
    const sb = songOf(b);
    if (key === "duration") {
      const da = sa?.duration ?? null;
      const db = sb?.duration ?? null;
      if (da !== db) {
        if (da == null) return 1;
        if (db == null) return -1;
        return (da - db) * dir;
      }
    } else {
      const order =
        (key === "genre"
          ? compareTags(sa?.genre, sb?.genre, dir) || compareTags(sa?.artist, sb?.artist, 1)
          : 0) ||
        (key === "artist" ? compareTags(sa?.artist, sb?.artist, dir) : 0) ||
        compareTags(sa?.album, sb?.album, key === "album" ? dir : 1) ||
        (sa?.track ?? Infinity) - (sb?.track ?? Infinity);
      if (order) return order;
    }
    return collator.compare(songTitle(a), songTitle(b));
  } else if (tableKind() === "music") {
    // Título: the tag, or the file's name.
    const order = collator.compare(songTitle(a), songTitle(b));
    if (order) return order * dir;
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

/** Photos and videos as the grid shows them: newest first, «Sin fecha» at
 * the end; the same day, by name. */
function sortPhotos(files: FileEntry[]): FileEntry[] {
  const times = new Map<FileEntry, number>();
  for (const entry of files) times.set(entry, timeOf(entry.file.date) ?? -Infinity);
  return files.sort((a, b) => times.get(b)! - times.get(a)! || collator.compare(a.name, b.name));
}

/** Virtual folders in their own order, then folders, then files. In a
 * photo grid, the photos by date (and Cámara's years only in its list). */
function visibleEntries(): Entry[] {
  const listing = state.listing;
  if (!listing) return [];
  const sort = activeSort();
  const grid = gridKind();
  const signature = `${sort.key}:${sort.dir}:${state.filter}:${musicView}:${grid}`;
  if (entriesCache.listing === listing && entriesCache.signature === signature) {
    return entriesCache.entries;
  }

  const needle = normalize(state.filter.trim());
  const matches = (name: string) => !needle || normalize(name).includes(needle);
  const view = currentCrumb().virtual ?? "";
  if (grid === "photos") {
    // Cámara's listing has its years too: in the grid, the rail.
    const photos = listing.files
      .filter((f) => matches(f.name))
      .map((file): FileEntry => ({ kind: "file", key: fileKey(file), name: file.name, file }));
    const entries = sortPhotos(photos);
    entriesCache = { listing, signature, entries };
    return entries;
  }
  // A song is found by its title, artist, album and genre too.
  const songMatches = (file: LogicalFile) => {
    if (matches(file.name)) return true;
    const song = songOf({ kind: "file", key: "", name: file.name, file });
    return !!song && [song.title, song.artist, song.album, song.genre].some((tag) => !!tag && matches(tag));
  };
  // Papelera and Enlaces have their own rows.
  if (listing.trash) {
    const entries = listing.trash.items
      .filter((item) => matches(item.name))
      .map((item): Entry => ({ kind: "trash", key: trashKey(item), name: item.name || String(item.id), item }))
      .sort(compareEntries);
    entriesCache = { listing, signature, entries };
    return entries;
  }
  if (listing.shares) {
    const entries = listing.shares
      .filter((link) => matches(shareName(link)) || matches(link.path ?? ""))
      .map((link): Entry => ({ kind: "share", key: shareKey(link), name: shareName(link), link }))
      .sort(compareEntries);
    entriesCache = { listing, signature, entries };
    return entries;
  }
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
  const fileMatches = listing.tracks?.length ? songMatches : (file: LogicalFile) => matches(file.name);
  const files: Entry[] = listing.files
    .filter(fileMatches)
    .map((file): Entry => ({ kind: "file", key: fileKey(file), name: file.name, file }));
  // An album keeps its own order: by track number.
  if (!view.startsWith(MUSIC_ALBUM)) files.sort(compareEntries);

  // Cámara's list: its years (its photos are the grid's).
  let entries = view === CAMERA.virtual ? virtual : [...virtual, ...folders, ...files];
  // Música shows its songs, artists, albums, genres or folders: one at a time.
  if (view === "media:music") {
    const kind = musicViewKind(musicView);
    const unknown = (entry: VirtualEntry) =>
      entry.folder.key === NO_ALBUM || entry.folder.key === NO_ARTIST || entry.folder.key === NO_GENRE;
    entries =
      musicView === "songs"
        ? files
        : virtual
            .filter((entry) => entry.folder.kind === kind)
            // «Sin álbum», «Sin artista» and «Sin género» last, as «Sin fecha» in Cámara.
            .sort((a, b) => Number(unknown(a)) - Number(unknown(b)) || compareEntries(a, b));
  }
  entriesCache = { listing, signature, entries };
  return entries;
}

/** The keys of what can be selected, worked out once per list (a grid can
 * have tens of thousands, and the arrow keys ask on every press). */
let selectableCache = { entries: null as Entry[] | null, keys: [] as string[] };

function selectableKeys(): string[] {
  const entries = visibleEntries();
  if (selectableCache.entries !== entries) {
    selectableCache = {
      entries,
      keys: entries.filter((entry) => entry.kind !== "virtual").map((entry) => entry.key),
    };
  }
  return selectableCache.keys;
}

/** Every row the arrow keys go through: the virtual ones too (Cámara's
 * years, albums, people, places), which open but aren't selected. */
function cursorKeys(): string[] {
  return visibleEntries().map((entry) => entry.key);
}

function entryOf(key: string | null): Entry | undefined {
  return key == null ? undefined : visibleEntries().find((entry) => entry.key === key);
}

/** The folders and files selected (none in Papelera or Enlaces). */
function selectedEntries(): (FolderEntry | FileEntry)[] {
  return visibleEntries().filter(
    (entry): entry is FolderEntry | FileEntry =>
      (entry.kind === "folder" || entry.kind === "file") && state.selected.has(entry.key),
  );
}

/** What is selected in Papelera. */
function selectedTrash(): TrashEntry[] {
  return visibleEntries().filter(
    (entry): entry is TrashEntry => entry.kind === "trash" && state.selected.has(entry.key),
  );
}

/** What is selected in Enlaces compartidos. */
function selectedShares(): ShareEntry[] {
  return visibleEntries().filter(
    (entry): entry is ShareEntry => entry.kind === "share" && state.selected.has(entry.key),
  );
}

/** A link's name: its folder's (or the last part of its path), or its
 * first file's. */
function shareName(link: ListedLink): string {
  if (link.name) return link.name;
  if (link.path) return lastSegment(link.path);
  return link.folder ? link.url : plural(link.count ?? 1, "archivo", "archivos");
}

// ---------- File list ----------

const rowByKey = new Map<string, HTMLTableRowElement>();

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

/** A path as the app writes them: `/a/b`, `/` for the root. */
function normalPath(path: string): string {
  return `/${path.split("/").filter(Boolean).join("/")}`;
}

/** The folder `path` is in: `/a/b` → `/a`, `/a` → `/`. */
function parentPath(path: string): string {
  const parts = path.split("/").filter(Boolean);
  return `/${parts.slice(0, -1).join("/")}`;
}

/** A file's kind, by its name: the icon of its row (grey; folders are the
 * accent's) and the word a screen reader says after its name. */
const FILE_KINDS: [RegExp, IconName, string][] = [
  [IMAGE_NAME, "file-image", "foto"],
  [VIDEO_NAME, "file-video-camera", "vídeo"],
  [AUDIO_NAME, "file-music", "audio"],
  [/\.(dmg|iso|img|vhdx?|vmdk|sparseimage)$/i, "hard-drive", "imagen de disco"],
  [/\.(zip|rar|7z|tar|gz|tgz|bz2|xz)$/i, "file-archive", "archivo comprimido"],
  [PDF_NAME, "file-text", "PDF"],
  [/\.(txt|md|rtf|docx?|odt|pages|epub|csv|xlsx?|ods|numbers|pptx?|odp|key)$/i, "file-text", "documento"],
];

/** The kinds of O2's trash items that have no name to go by. */
const TRASH_KINDS: Record<string, [IconName, string]> = {
  picture: ["file-image", "foto"],
  video: ["file-video-camera", "vídeo"],
  audio: ["file-music", "audio"],
};

function fileKind(name: string): [IconName, string] {
  const found = FILE_KINDS.find(([pattern]) => pattern.test(name));
  return found ? [found[1], found[2]] : ["file", "archivo"];
}

/** The icon of a row, and its kind in words: «carpeta», «foto», «álbum»… */
function entryKind(entry: Entry): { icon: IconName; kind: string; folder: boolean } {
  const folder = (icon: IconName = "folder", kind = "carpeta") => ({ icon, kind, folder: true });
  if (entry.kind === "trash") {
    if (entry.item.kind === "folder") return folder();
    const [glyph, kind] = TRASH_KINDS[entry.item.mediatype ?? ""] ?? fileKind(entry.name);
    return { icon: glyph, kind, folder: false };
  }
  if (entry.kind === "share") {
    const link = entry.link;
    if (link.folder) return folder("folder", "enlace a una carpeta");
    // A file in parts is one file.
    if ((link.count ?? 1) > 1 && !link.parts) return { icon: "images", kind: "enlace a archivos", folder: false };
    return { icon: fileKind(entry.name)[0], kind: "enlace a un archivo", folder: false };
  }
  if (entry.kind === "virtual") {
    const kinds: Record<string, [IconName, string]> = {
      camera: ["camera", "vista de fotos"],
      year: ["calendar", "año"],
      "music-album": ["disc-3", "álbum"],
      "music-artist": ["user-round", "artista"],
      "music-genre": ["music", "género"],
      "music-folder": ["folder", "carpeta de música"],
      "label-moments": ["sparkles", "momento"],
      "label-places": ["map-pin", "lugar"],
      "label-people": ["user-round", "persona"],
    };
    const [glyph, kind] = kinds[entry.folder.kind] ?? ["folder", "grupo"];
    return folder(glyph, kind);
  }
  if (entry.kind === "folder") return folder();
  const [glyph, kind] = fileKind(entry.name);
  return { icon: glyph, kind, folder: false };
}

function makeAction(glyph: IconName, title: string, onClick: () => void, danger = false): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = `row-action${danger ? " danger" : ""}`;
  button.title = title;
  button.setAttribute("aria-label", title);
  // Not a Tab stop: the row is (with its menu, Mayús+F10, and the status bar).
  button.tabIndex = -1;
  button.appendChild(icon(glyph));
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

/** How many days of the calendar until O2 deletes something in the trash
 * for good (tomorrow at 9 is 1, not 0). */
function daysLeft(value: string | null): number | null {
  const time = timeOf(value);
  if (time == null) return null;
  const midnight = (at: number) => new Date(at).setHours(0, 0, 0, 0);
  // Rounded: a day with a change of time has 23 or 25 hours.
  return Math.round((midnight(time) - midnight(Date.now())) / 86_400_000);
}

/** «en 54 días», «mañana», «hoy». */
function expiresIn(value: string | null): string {
  const days = daysLeft(value);
  if (days == null) return "—";
  if (days <= 0) return "hoy";
  return days === 1 ? "mañana" : `en ${days} días`;
}

/** A row of Papelera: name, size (or «Carpeta»), deleted, deleted for good. */
function renderTrashCells(tr: HTMLTableRowElement, entry: TrashEntry, nameCell: HTMLTableCellElement) {
  const item = entry.item;
  nameCell.title = item.kind === "folder" ? `${entry.name}: vuelve con todo lo que tenía` : entry.name;
  const size = cell("col-size");
  size.textContent = item.kind === "folder" ? "Carpeta" : formatSize(item.size);
  const deleted = cell("col-date");
  deleted.textContent = formatDate(item.deleted);
  const expires = cell("col-added");
  expires.textContent = expiresIn(item.expires);
  if (item.expires) expires.title = `${serviceShort()} lo borra para siempre el ${formatDate(item.expires)}`;
  // Three days or less: in amber, to restore it while there's time.
  expires.classList.toggle("soon", (daysLeft(item.expires) ?? Infinity) <= 3);
  const actions = cell("col-actions");
  const box = document.createElement("div");
  box.className = "row-actions";
  box.appendChild(makeAction("rotate-ccw", `Restaurar ${entry.name}`, () => void restoreTrash([entry])));
  actions.appendChild(box);
  tr.append(size, deleted, expires, actions);
}

/** A row of Enlaces compartidos: what it shares, where a folder is and its
 * visits, when a link to files was made, and copying or removing it. */
function renderShareCells(tr: HTMLTableRowElement, entry: ShareEntry) {
  const link = entry.link;
  const path = cell("col-path");
  path.textContent = link.path ?? "—";
  path.title = link.url;
  const uses = cell("col-size");
  uses.textContent = link.uses == null ? "—" : link.uses.toLocaleString("es-ES");
  const created = cell("col-date");
  created.textContent = formatDate(link.created);
  const actions = cell("col-actions");
  const box = document.createElement("div");
  box.className = "row-actions";
  box.append(
    makeAction("copy", `Copiar el enlace de ${entry.name}`, () => void copyLinks([entry])),
    makeAction("link-2-off", `Dejar de compartir ${entry.name}`, () => void unshareEntries([entry]), true),
  );
  actions.appendChild(box);
  tr.append(path, uses, created, actions);
}

/** A link to files' picture, once it loads: a link O2 no longer signs
 * leaves the icon. */
function showLinkThumbnail(glyph: HTMLElement, url: string) {
  const image = new Image();
  image.className = "row-thumb";
  image.alt = "";
  image.decoding = "async";
  image.onload = () => {
    if (!glyph.isConnected) return;
    glyph.replaceChildren(image);
    glyph.classList.add("has-thumb");
  };
  image.src = url;
}

/** What a row says after its name while an action works on it
 * («Quitando…»), or why the last one couldn't (Papelera, Enlaces). */
function rowStatePill(key: string): HTMLElement | null {
  const working = state.working.get(key);
  const failed = working ? undefined : state.rowErrors.get(key);
  if (!working && !failed) return null;
  const pill = document.createElement("span");
  pill.className = `pill ${working ? "working" : "warning"}`;
  const text = working ?? failed!.split("\n")[0];
  pill.append(icon(working ? "loader-circle" : "circle-alert", "xs"), text);
  if (failed) pill.title = failed;
  return pill;
}

function renderRow(entry: Entry): HTMLTableRowElement {
  const tr = document.createElement("tr");
  tr.className = `row ${entry.kind}-row`;
  tr.dataset.key = entry.key;
  // The list is one Tab stop: the cursor's row (updateSelection); the arrow
  // keys move the focus from row to row (moveSelection).
  tr.tabIndex = -1;
  tr.classList.toggle("selected", state.selected.has(entry.key));
  tr.setAttribute("aria-selected", String(state.selected.has(entry.key)));
  tr.classList.toggle("trashing", state.trashing.has(entry.key));
  tr.addEventListener("click", (event) => onRowClick(event, entry));
  tr.addEventListener("dblclick", () => openEntry(entry));
  tr.addEventListener("contextmenu", (event) => onRowContextMenu(event, entry));

  const check = cell("col-check");
  if (entry.kind !== "virtual") {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.tabIndex = -1;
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
  const table = tableKind();
  // A song goes by its title (its tag) and its number, not its file's icon.
  const song = (table === "music" || table === "album") && entry.kind === "file";
  const kind = entryKind(entry);
  const glyph = document.createElement("span");
  glyph.className = `row-icon${kind.folder ? " is-folder" : ""}`;
  glyph.appendChild(icon(kind.icon));
  if (entry.kind === "file" && previewable(entry.file)) watchRowThumbnail(tr, glyph, entry.file);
  // A moment, a place or a person: its cover, as on Momentos' cards (from
  // danielperez9430's PR #4).
  if (entry.kind === "virtual" && entry.folder.kind.startsWith("label-") && entry.folder.thumbnail) {
    showRowImage(glyph, entry.folder.thumbnail, { cover: true });
  }
  if (entry.kind === "share" && entry.link.thumbnail) showLinkThumbnail(glyph, entry.link.thumbnail);
  const name = document.createElement("span");
  name.className = "name-text";
  name.textContent = song ? songTitle(entry) : entry.name;
  name.title = entry.kind === "virtual" ? entry.folder.name : entry.name;
  // What it is, for a screen reader (the icon is decoration).
  const spoken = document.createElement("span");
  spoken.className = "sr-only";
  spoken.textContent = `, ${song ? "canción" : kind.kind}`;
  if (song) wrap.append(name, spoken);
  else wrap.append(glyph, name, spoken);
  const musicFolderRow = entry.kind === "virtual" && entry.folder.kind === "music-folder";
  const musicAlbumRow = entry.kind === "virtual" && entry.folder.kind === "music-album";
  const musicArtistRow = entry.kind === "virtual" && entry.folder.kind === "music-artist";
  const musicGenreRow = entry.kind === "virtual" && entry.folder.kind === "music-genre";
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
  } else if (musicArtistRow) {
    // «12 canciones · 2 álbumes».
    const meta = document.createElement("span");
    meta.className = "name-meta";
    const albums = entry.folder.albums ?? 0;
    meta.textContent = [
      plural(entry.folder.files, "canción", "canciones"),
      albums ? plural(albums, "álbum", "álbumes") : "",
    ]
      .filter(Boolean)
      .join(" · ");
    wrap.appendChild(meta);
  } else if (musicGenreRow) {
    // «12 canciones · 3 artistas».
    const meta = document.createElement("span");
    meta.className = "name-meta";
    const artists = entry.folder.artists ?? 0;
    meta.textContent = [
      plural(entry.folder.files, "canción", "canciones"),
      artists ? plural(artists, "artista", "artistas") : "",
    ]
      .filter(Boolean)
      .join(" · ");
    wrap.appendChild(meta);
  } else if (entry.kind === "folder" && entry.folder.path) {
    // A search result: where it is.
    const meta = document.createElement("span");
    meta.className = "name-meta";
    meta.textContent = parentPath(entry.folder.path);
    wrap.appendChild(meta);
  } else if (entry.kind === "file" && entry.file.folder_path != null && table !== "documents" && table !== "recent") {
    // A search result: where it is (Documentos and Recientes have a column for it).
    const meta = document.createElement("span");
    meta.className = "name-meta";
    meta.textContent = entry.file.folder_path;
    wrap.appendChild(meta);
  } else if (entry.kind === "virtual" || (entry.kind === "folder" && entry.folder.files > 0)) {
    const meta = document.createElement("span");
    meta.className = "name-meta";
    meta.textContent = plural(entry.folder.files, "archivo", "archivos");
    wrap.appendChild(meta);
  } else if (entry.kind === "share" && !entry.link.folder && !entry.link.parts && (entry.link.count ?? 1) > 1) {
    // A link to several files goes by its first: how many it has.
    const meta = document.createElement("span");
    meta.className = "name-meta";
    meta.textContent = `y ${plural((entry.link.count ?? 1) - 1, "archivo más", "archivos más")}`;
    wrap.appendChild(meta);
  }
  if (entry.kind === "share" && entry.link.parts) {
    const pill = document.createElement("span");
    pill.className = "pill";
    pill.append(icon("puzzle", "xs"), "En partes");
    pill.title = "Archivo dividido por el CLI en partes .001: el enlace las tiene todas";
    wrap.appendChild(pill);
  }
  if (entry.kind === "file" && entry.file.chunked) {
    // In parts: said in words, with an icon; amber when one is missing.
    const pill = document.createElement("span");
    pill.className = `pill${entry.file.incomplete ? " warning" : ""}`;
    pill.append(icon(entry.file.incomplete ? "triangle-alert" : "puzzle", "xs"), entry.file.incomplete ? "Incompleto" : "En partes");
    pill.title = entry.file.incomplete
      ? "Faltan el manifiesto o algún fragmento"
      : entry.file.cli_split
        ? "Archivo dividido por el CLI en partes .001; la app lo descarga unido"
        : "Archivo dividido automáticamente para superar el límite de 4 GB";
    wrap.appendChild(pill);
  }
  if (entry.kind === "trash" || entry.kind === "share") {
    const pill = rowStatePill(entry.key);
    if (pill) wrap.appendChild(pill);
    tr.classList.toggle("working", state.working.has(entry.key));
  }
  nameCell.appendChild(wrap);
  if (entry.kind === "trash") {
    tr.append(check, nameCell);
    renderTrashCells(tr, entry, nameCell);
    return tr;
  }
  if (entry.kind === "share") {
    tr.append(check, nameCell);
    renderShareCells(tr, entry);
    return tr;
  }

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
  if (musicArtistRow) {
    const artist = entry.folder.key.slice(MUSIC_ARTIST.length);
    actions.appendChild(
      makeAction("play", `Reproducir ${entry.name}`, () =>
        void playSource({ kind: "music-artist", artist }),
      ),
    );
  }
  if (musicGenreRow) {
    const genre = entry.folder.key.slice(MUSIC_GENRE.length);
    actions.appendChild(
      makeAction("play", `Reproducir ${entry.name}`, () =>
        void playSource({ kind: "music-genre", genre }),
      ),
    );
  }
  if (entry.kind === "file") {
    if (inMusic() || isAudio(entry.file)) {
      const file = entry.file;
      actions.appendChild(makeAction("play", `Reproducir ${entry.name}`, () => void playFile(file)));
    }
    actions.appendChild(makeAction("download", `Descargar ${entry.name}`, () => void downloadFiles([entry.file])));
  }
  if (entry.kind === "folder" && folderPin(entry)) {
    const pin = makeAction("pin", "", () => {
      const target = folderPin(entry);
      if (pinOf(entry.folder.id)) unpinFolder(entry.folder.id);
      else if (target) pinFolder(target);
    });
    pin.classList.add("pin-action");
    setPinButton(pin, entry);
    actions.appendChild(pin);
  }
  if (entry.kind === "folder" || entry.kind === "file") {
    actions.appendChild(
      makeAction("trash-2", `Mover ${entry.name} a la papelera`, () => void trashEntries([entry]), true),
    );
  }
  actionsCell.appendChild(actions);

  if (table === "music" || table === "album") {
    // # · Título · Artista · Álbum · Género · Duración, from the tags (critica.md R4).
    const tags = songOf(entry);
    const number = cell("col-track");
    const artist = cell("col-artist");
    artist.textContent = tags?.artist ?? "—";
    const album = cell("col-album");
    album.textContent = tags?.album ?? "—";
    const genre = cell("col-genre");
    genre.textContent = tags?.genre ?? "—";
    const duration = cell("col-duration");
    duration.textContent = tags?.duration ? formatTime(tags.duration) : "—";
    tr.dataset.song = String(tags?.id ?? "");
    tr.append(check, number, nameCell, artist);
    if (table === "music") tr.append(album, genre);
    tr.append(duration, actionsCell);
    markPlaying(tr, tags?.track ?? null);
    return tr;
  }
  if (table === "documents" || table === "recent") {
    // «Ubicación»: the folder it is in, as a search's results say it.
    const where = cell("col-path");
    const folder = entry.kind === "file" ? (entry.file.folder_path ?? null) : null;
    where.textContent = folder == null ? "—" : folder === "/" ? serviceName() : folder.replace(/^\//, "");
    where.title = folder ?? "";
    tr.append(check, nameCell, where, sizeCell, dateCell, addedCell, actionsCell);
    return tr;
  }
  tr.append(check, nameCell, sizeCell, dateCell, addedCell, actionsCell);
  return tr;
}

/** The song playing now (its row marked, a speaker in place of its number). */
function playingSongId(): number | null {
  return currentTrack && playerAudio().getAttribute("src") ? currentTrack.id : null;
}

/** A song's row: its number, or the speaker when it is the one playing. */
function markPlaying(tr: HTMLTableRowElement, number: number | null = null) {
  const cell = tr.querySelector<HTMLElement>(".col-track");
  if (!cell) return;
  const playing = tr.dataset.song !== "" && String(playingSongId()) === tr.dataset.song;
  if (playing) tr.dataset.playing = "";
  else delete tr.dataset.playing;
  if (playing) {
    if (!cell.querySelector(".icon")) {
      const speaker = icon("volume-2");
      cell.replaceChildren(speaker);
      const spoken = document.createElement("span");
      spoken.className = "sr-only";
      spoken.textContent = "Sonando";
      cell.appendChild(spoken);
    }
  } else if (cell.querySelector(".icon") || number != null) {
    const track = number ?? (tr.dataset.number ? Number(tr.dataset.number) : null);
    cell.textContent = track != null ? String(track) : "";
  }
  if (number != null) tr.dataset.number = String(number);
}

/** The rows of the songs on screen, after the player moves to another song. */
function markPlayingRows() {
  for (const tr of rowByKey.values()) if (tr.dataset.song != null) markPlaying(tr);
}

function renderWarnings() {
  // Personas says why it may be empty: face recognition off, or on its way.
  if (currentCrumb().virtual === PEOPLE.virtual && faces == null && !facesError) void loadFaces();
  renderFacesNotice();
  const box = $("#warnings");
  const warnings = (state.listing?.warnings ?? []).map(forService);
  box.replaceChildren();
  box.classList.toggle("hidden", !warnings.length);
  if (!warnings.length) return;
  const title = document.createElement("strong");
  title.textContent = "Avisos";
  const ul = document.createElement("ul");
  for (const warning of warnings) {
    const li = document.createElement("li");
    li.textContent = warning;
    ul.appendChild(li);
  }
  box.append(title, ul);
}

function describeListing(entries: Entry[]): string {
  const listing = state.listing;
  if (!listing) return state.loading ? "Cargando…" : "";
  const filtered = state.filter.trim();
  if (listing.trash) {
    const total = listing.trash.items.length;
    if (!total) return "";
    return [
      plural(entries.length, "elemento", "elementos"),
      filtered ? `de ${total.toLocaleString("es-ES")}` : formatSize(listing.trash.trash_size),
    ].join(" · ");
  }
  if (listing.home) {
    // «12.345 archivos · 201 GB»: what the account has.
    const files = listing.home.kinds.reduce((sum, kind) => sum + kind.files, 0);
    const bytes = listing.home.kinds.reduce((sum, kind) => sum + kind.bytes, 0);
    return files ? `${plural(files, "archivo", "archivos")} · ${formatSize(bytes)}` : "";
  }
  if (listing.shares) {
    const total = listing.shares.length;
    if (!total) return "";
    return [
      plural(entries.length, "enlace", "enlaces"),
      filtered ? `de ${total.toLocaleString("es-ES")}` : "",
    ]
      .filter(Boolean)
      .join(" · ");
  }
  const view = currentCrumb().virtual ?? "";
  if (gridKind() === "photos") {
    // «557 fotos y vídeos», as the grid's months say it.
    const videos = entries.filter((entry) => VIDEO_NAME.test(entry.name)).length;
    const parts = [photosText(entries.length, videos)];
    if (state.filter.trim()) parts.push(`de ${listing.files.length.toLocaleString("es-ES")}`);
    return parts.join(" · ");
  }
  if (view === PEOPLE.virtual && entries.length && !state.filter.trim()) {
    // «6 personas · 469 fotos».
    const photos = entries.reduce((sum, entry) => sum + (entry.kind === "virtual" ? entry.folder.files : 0), 0);
    return `${plural(entries.length, "persona", "personas")} · ${plural(photos, "foto", "fotos")}`;
  }
  if (tableKind() === "music" || tableKind() === "album") {
    // «34 canciones · 2 h 6 min».
    const seconds = entries.reduce((sum, entry) => sum + (songOf(entry)?.duration ?? 0), 0);
    const parts = [plural(entries.length, "canción", "canciones")];
    if (seconds >= 60) parts.push(formatDuration(seconds));
    if (state.filter.trim()) parts.push(`de ${listing.files.length.toLocaleString("es-ES")}`);
    return parts.join(" · ");
  }
  const folders = entries.filter((e) => e.kind !== "file").length;
  const files = entries.length - folders;
  const nouns: Record<string, [string, string]> = {
    "labels:moments": ["momento", "momentos"],
    "labels:places": ["lugar", "lugares"],
    "labels:people": ["persona", "personas"],
  };
  const musicKind = view === "media:music" && musicView !== "songs" ? musicViewKind(musicView) : null;
  const [one, many] =
    musicKind === "music-album"
      ? ["álbum", "álbumes"]
      : musicKind === "music-artist"
        ? ["artista", "artistas"]
        : musicKind === "music-genre"
          ? ["género", "géneros"]
          : (nouns[view] ?? ["carpeta", "carpetas"]);
  // Momentos, Lugares, Personas and Música's artists, albums, genres and
  // folders hold only those: they're what is counted, none too when a filter
  // leaves none. With none at all, the empty state says so (as Papelera's).
  const grouped = view in nouns || view === "media:music";
  if (grouped && !entries.length && !state.filter.trim()) return "";
  const parts = [
    folders || grouped ? plural(folders, one, many) : "",
    files || (!folders && !grouped) ? plural(files, "archivo", "archivos") : "",
  ].filter(Boolean);
  if (state.filter.trim()) {
    const virtual = listing.virtual_folders ?? [];
    // Música shows its songs, artists, albums, genres or folders: of those.
    const total =
      view !== "media:music"
        ? virtual.length + listing.folders.length + listing.files.length
        : musicView === "songs"
          ? listing.files.length
          : virtual.filter((f) => f.kind === musicKind).length;
    parts.push(`de ${total.toLocaleString("es-ES")}`);
  }
  if (view && !nouns[view] && !view.startsWith("label") && !view.startsWith("media:") && view !== RECENT.virtual) {
    parts.push("vista virtual");
  }
  return parts.join(" · ");
}

/** The table's columns, named as each view needs: Papelera's dates are when
 * it was deleted and when O2 deletes it for good; Enlaces has a folder's
 * path and how many times its link was used, and when a link to files was
 * made. */
const NO_COLUMNS = { track: "", artist: "", album: "", genre: "", duration: "" } as const;
const TABLE_HEADS: Record<TableKind, Record<"track" | "name" | "artist" | "album" | "genre" | "path" | "size" | "date" | "added" | "duration", string>> = {
  files: { ...NO_COLUMNS, name: "Nombre", path: "", size: "Tamaño", date: "Fecha", added: "Añadido" },
  trash: { ...NO_COLUMNS, name: "Nombre", path: "", size: "Tamaño", date: "Borrado", added: "Se borra" },
  shares: { ...NO_COLUMNS, name: "Nombre", path: "Ruta", size: "Usos", date: "Creado", added: "" },
  // Música by the songs' tags (critica.md R4); an album without its own name.
  music: { track: "#", name: "Título", artist: "Artista", album: "Álbum", genre: "Género", duration: "Duración", path: "", size: "", date: "", added: "" },
  album: { track: "#", name: "Título", artist: "Artista", album: "", genre: "", duration: "Duración", path: "", size: "", date: "", added: "" },
  // Where each document is, as a search says it (critica.md R6).
  documents: { ...NO_COLUMNS, name: "Nombre", path: "Ubicación", size: "Tamaño", date: "Fecha", added: "Añadido" },
  recent: { ...NO_COLUMNS, name: "Nombre", path: "Ubicación", size: "Tamaño", date: "Fecha", added: "Añadido" },
};
const COLUMN_TITLES: Record<string, string> = {
  "files:added": "Cuándo se añadió a la cuenta; un cambio de nombre o de carpeta no lo cambia",
  "documents:added": "Cuándo se añadió a la cuenta; un cambio de nombre o de carpeta no lo cambia",
  "recent:added": "Cuándo se añadió a la cuenta; un cambio de nombre o de carpeta no lo cambia",
  "trash:added": "Cuándo lo borra O2 para siempre",
  "shares:size": "Veces que se ha abierto el enlace de una carpeta",
  "shares:date": "Cuándo se creó el enlace a archivos (O2 no lo dice de las carpetas)",
  "music:track": "Número de pista en su álbum",
  "music:genre": "Género de la canción",
  "album:track": "Número de pista en su álbum",
};

/** All the header cells, as index.html has them; each view puts in the row
 * only its own (a hidden one would still be a column with no cells). */
let headCells: HTMLElement[] | null = null;

function renderTableHead() {
  const kind = tableKind();
  const heads = TABLE_HEADS[kind];
  $(".file-table").dataset.kind = kind;
  const row = document.querySelector<HTMLTableRowElement>(".file-table thead tr")!;
  headCells ??= [...row.children] as HTMLElement[];
  const cells = headCells.filter((th) => {
    const column = th.dataset.col as keyof typeof heads | undefined;
    if (!column) return true;
    const label = heads[column];
    th.classList.remove("hidden");
    const sort = th.querySelector<HTMLButtonElement>(".sort");
    const target = sort ?? th;
    if (target.textContent !== label) target.textContent = label;
    if (sort) sort.title = forService(COLUMN_TITLES[`${kind}:${column}`] ?? "");
    return !!label;
  });
  if (cells.length !== row.children.length || cells.some((th, index) => row.children[index] !== th)) {
    row.replaceChildren(...cells);
  }
  if (kind === "music" || kind === "album") {
    $("#select-all").setAttribute("aria-label", "Seleccionar todas las canciones");
    return;
  }
  $("#select-all").setAttribute(
    "aria-label",
    kind === "trash" ? "Seleccionar todo lo de la papelera" : kind === "shares" ? "Seleccionar todos los enlaces" : "Seleccionar todo",
  );
}

function renderSortHeaders() {
  renderTableHead();
  // Virtual folders keep their own order (years newest first), and an
  // album its songs' (by track number).
  const listing = state.listing;
  const sortable =
    !!listing &&
    (listing.folders.length > 0 ||
      listing.files.length > 0 ||
      !!listing.trash?.items.length ||
      !!listing.shares?.length) &&
    !(currentCrumb().virtual ?? "").startsWith(MUSIC_ALBUM);
  const sort = activeSort();
  for (const button of document.querySelectorAll<HTMLButtonElement>(".sort")) {
    const active = sortable && button.dataset.sort === sort.key;
    button.classList.toggle("asc", active && sort.dir === 1);
    button.classList.toggle("desc", active && sort.dir === -1);
    // The order, for a screen reader, on the column's header.
    const th = button.closest("th");
    if (active) th?.setAttribute("aria-sort", sort.dir === 1 ? "ascending" : "descending");
    else th?.removeAttribute("aria-sort");
  }
  syncSortStop();
}

/** The header's sort buttons on show (a view's own, not hidden by the
 * width or by having nothing to say), left to right. */
function shownSortButtons(): HTMLButtonElement[] {
  return [...document.querySelectorAll<HTMLButtonElement>(".file-table thead .sort")].filter(
    (button) => button.getClientRects().length > 0,
  );
}

/** The header is one Tab stop, as the list (accesibilidad.md §3.3): the
 * focused sort button while the focus is in it; else the sorted column's,
 * or Nombre's (always shown). ← → go from one to the next (onKeyDown). */
function syncSortStop() {
  const all = [...document.querySelectorAll<HTMLButtonElement>(".file-table thead .sort")];
  const shown = shownSortButtons();
  const focused = document.activeElement instanceof HTMLButtonElement ? document.activeElement : null;
  const sorted = all.find((button) => button.classList.contains("asc") || button.classList.contains("desc"));
  const name = all.find((button) => button.dataset.sort === "name");
  const stop =
    (focused && shown.includes(focused) ? focused : null) ??
    (sorted && shown.includes(sorted) ? sorted : null) ??
    (name && (shown.includes(name) || !shown.length) ? name : null) ??
    shown[0] ??
    null;
  for (const button of all) button.tabIndex = button === stop ? 0 : -1;
}

/** ← → on a sort button: the next one on show (no wrapping round). */
function moveSortFocus(from: HTMLButtonElement, step: number) {
  const shown = shownSortButtons();
  const next = shown[shown.indexOf(from) + step];
  if (!next) return;
  next.focus();
  syncSortStop();
}

/** The columns that may have nothing to say in a view: the name, the
 * checkbox, the track (where the song playing is marked) and the actions
 * always stay. */
const OPTIONAL_COLUMNS = ["path", "size", "date", "added", "artist", "album", "genre", "duration"] as const;

/** Hide, with their headers, the columns no row on show uses (all blank
 * or «—»; from PR #4): Cámara's years or Música's folders have no dates.
 * With no rows, all of them show. */
function markEmptyColumns(rows: readonly HTMLTableRowElement[]) {
  const table = $(".file-table");
  // Of the view's own columns (renderTableHead).
  const heads = new Set([...table.querySelectorAll<HTMLElement>("thead th[data-col]")].map((th) => th.dataset.col));
  const unused = (cell: Element | null) => !cell || (!cell.children.length && ["", "—"].includes(cell.textContent?.trim() ?? ""));
  const empty = rows.length
    ? OPTIONAL_COLUMNS.filter(
        (column) => heads.has(column) && rows.every((row) => unused(row.querySelector(`.col-${column}`))),
      )
    : [];
  const value = empty.join(" ");
  if ((table.dataset.empty ?? "") === value) return;
  if (value) table.dataset.empty = value;
  else delete table.dataset.empty;
}

/** Without a session and nothing to show: how to start, in the content. */
function signedOutShown(entries: number): boolean {
  return !!state.session && !state.session.logged_in && !state.loading && !entries;
}

/** The list was scrolled near its end: the next page of its rows, after
 * the ones on show (a list is drawn a page at a time; a grid draws only
 * what is in view). */
function showMoreListingRows() {
  if (gridKind()) return;
  const entries = visibleEntries();
  const shown = rowByKey.size;
  if (shown >= entries.length) return;
  const more = entries.slice(shown, shown + PAGE);
  state.visibleLimit = shown + more.length;
  const tbody = $("#file-list") as HTMLTableSectionElement;
  const rows = more.map((entry) => {
    const tr = renderRow(entry);
    rowByKey.set(entry.key, tr);
    return tr;
  });
  tbody.append(...rows);
  markEmptyColumns([...tbody.rows]);
  syncSortStop();
  updateSelection();
}

function renderListing() {
  const listing = state.listing;
  const tbody = $("#file-list");
  tbody.replaceChildren();
  rowByKey.clear();
  // The rows go: so do their pending thumbnails.
  rowThumbnailObserver?.disconnect();

  // Inicio says it with its own grey shapes.
  const home = currentCrumb().virtual === HOME.virtual;
  $("#loading-state").classList.toggle("hidden", !(state.loading && !listing) || home);
  $("#refresh-line").classList.toggle("hidden", !(state.loading && listing) || home);
  renderSortHeaders();

  const entries = visibleEntries();
  // A grid has them all (it draws only those in view); a list, a page at a time.
  const grid = gridKind();
  const shown = grid ? entries : entries.slice(0, state.visibleLimit);
  if (!grid) {
    for (const entry of shown) {
      const tr = renderRow(entry);
      rowByKey.set(entry.key, tr);
      tbody.appendChild(tr);
    }
  }
  markEmptyColumns(grid ? [] : [...(tbody as HTMLTableSectionElement).rows]);
  // Hiding empty columns may hide the header's Tab stop.
  syncSortStop();
  renderGrid(listing ? grid : null, entries);
  document.querySelector(".file-table")?.classList.toggle("in-grid", !!grid);
  renderAlbumHeader(entries);

  const signedOut = signedOutShown(entries.length);
  $("#signed-out-state").classList.toggle("hidden", !signedOut);
  document.querySelector(".file-table")?.classList.toggle("signed-out", signedOut);
  const empty = !!listing && !entries.length && !state.loading && !signedOut && !gridShown;
  $("#empty-state").classList.toggle("hidden", !empty);
  if (empty) {
    const filtering = state.filter.trim();
    const view = currentCrumb().virtual ?? "";
    const [title, hint, viewIcon] = emptyTexts(view);
    $("#empty-title").textContent = filtering ? `Nada coincide con «${filtering}».` : title;
    $("#empty-hint").textContent = filtering ? "Prueba con otro nombre." : hint;
    // Each view says it with its own icon; a filter, with a magnifier.
    const glyph = $("#empty-icon");
    const own: IconName = filtering ? "search" : viewIcon;
    if (glyph.dataset.icon !== own) {
      glyph.dataset.icon = own;
      glyph.replaceChildren(icon(own, "lg"));
    }
  }
  renderEmptyAction(empty);
  status.listing = describeListing(entries);
  // Papelera's rules, above its list.
  const days = listing?.trash?.trash_expiry_minutes ? Math.round(listing.trash.trash_expiry_minutes / 1440) : null;
  const rules = $("#viewbar-text");
  setText(rules, listing?.trash?.items.length && days ? `${serviceShort()} borra para siempre lo que lleva ${days} días en la papelera.` : "");
  rules.title = listing?.trash ? "Sus carpetas cuentan para el límite de unas 10.000 carpetas por cuenta." : "";
  updateSelection();
  renderLabelViews();
}

/** An album's or an artist's own header, over its songs: its cover, artist or
 * albums and length. */
function renderAlbumHeader(entries: Entry[]) {
  const header = $("#album-header");
  const view = currentCrumb().virtual ?? "";
  const albumView = tableKind() === "album";
  const artistView = view.startsWith(MUSIC_ARTIST);
  const songs = albumView || artistView ? (state.listing?.tracks ?? []) : [];
  header.classList.toggle("hidden", !songs.length);
  if (!songs.length) return;
  const cover = songs.find((song) => song.thumbnail)?.thumbnail;
  const seconds = songs.reduce((sum, song) => sum + (song.duration ?? 0), 0);
  const genres = [...new Set(songs.map((song) => song.genre).filter(Boolean))];
  if (artistView) {
    const artist = currentCrumb().sourceName ?? currentCrumb().name;
    const albums = new Set(songs.filter((song) => song.album).map((song) => song.album_key)).size;
    $("#album-header-cover").replaceChildren(albumCover(artist, view, cover));
    setText($("#album-header-title"), artist);
    setText($("#album-header-artist"), albums ? plural(albums, "álbum", "álbumes") : "");
    setText(
      $("#album-header-meta"),
      [plural(entries.length, "canción", "canciones"), seconds >= 60 ? formatDuration(seconds) : "", genres.join(" · ")]
        .filter(Boolean)
        .join(" · "),
    );
    return;
  }
  const album = songs.find((song) => song.album)?.album ?? "Sin álbum";
  const artists = new Set(songs.map((song) => song.artist).filter(Boolean));
  const artist = artists.size > 1 ? "Varios artistas" : ([...artists][0] ?? "");
  $("#album-header-cover").replaceChildren(albumCover(album, view || album, cover));
  setText($("#album-header-title"), album);
  setText($("#album-header-artist"), artist);
  setText(
    $("#album-header-meta"),
    [plural(entries.length, "canción", "canciones"), seconds >= 60 ? formatDuration(seconds) : "", genres.length === 1 ? genres[0]! : ""]
      .filter(Boolean)
      .join(" · "),
  );
}

/** What an empty view says: its title, a hint and its icon. */
function emptyTexts(view: string): [string, string, IconName] {
  if (view.startsWith(SEARCH)) {
    const query = view.slice(SEARCH.length);
    const active = hasActiveSearchFilters(searchFiltersOf(currentCrumb()));
    if (active) {
      return [
        query
          ? `Nada en ${serviceName()} coincide con «${query}» y esos filtros.`
          : `Nada en ${serviceName()} coincide con esos filtros.`,
        "Prueba con otras palabras o quita algún filtro.",
        "search",
      ];
    }
    return [`Nada en ${serviceName()} se llama como «${query}».`, "Prueba con otra parte del nombre.", "search"];
  }
  // Cámara gathers what a photo sync uploads (the phone app's, and Fotos'
  // from a Mac), not every photo of the root.
  if (view === CAMERA.virtual || view.startsWith("camera/")) {
    return [
      "No hay fotos en Cámara.",
      state.photos.available
        ? "Aquí se juntan las fotos y los vídeos que sincroniza la app del móvil y los que subas desde Fotos."
        : "Aquí se juntan las fotos y los vídeos que sincroniza la app del móvil.",
      "camera",
    ];
  }
  switch (view) {
    case TRASH_VIEW:
      return [
        "La papelera está vacía.",
        `Lo que muevas a la papelera se queda aquí hasta que ${serviceShort()} lo borre para siempre.`,
        "trash-2",
      ];
    case SHARES_VIEW:
      return [
        "No hay enlaces compartidos.",
        "Comparte una carpeta o un archivo con clic derecho › Compartir enlace…",
        "link",
      ];
    case "labels:moments":
      return [`${serviceShort()} no ha creado momentos todavía.`, "Los crea a partir de las fechas de tus fotos.", "sparkles"];
    case "labels:places":
      return ["Ningún lugar todavía.", `${serviceShort()} agrupa las fotos que tienen ubicación GPS.`, "map-pin"];
    case "labels:people":
      return faces?.state === "off"
        ? ["Ninguna persona.", "El reconocimiento de caras está desactivado.", "users-round"]
        : faces?.state === "turning_on"
          ? ["Ninguna persona todavía.", `${serviceShort()} está buscando caras en tus fotos.`, "users-round"]
          : ["Ninguna persona.", `${serviceShort()} las agrupa con el reconocimiento de caras (Ajustes › Personas).`, "users-round"];
    case "media:music":
      return [`No hay música en ${serviceName()}.`, "Sube canciones: aparecerán aquí en unos segundos.", "music"];
    case "media:documents":
      return [`No hay documentos en ${serviceName()}.`, "Sube documentos: aparecerán aquí en unos segundos.", "file-text"];
    case RECENT.virtual:
      return [`Todavía no hay archivos en ${serviceName()}.`, "Lo que subas aparecerá aquí, lo último primero.", "clock"];
    default:
      if (view.startsWith(MUSIC_FOLDER)) {
        return ["No hay canciones en esta carpeta.", "Puede que se hayan movido o borrado.", "music"];
      }
      if (view.startsWith(MUSIC_ALBUM)) {
        return ["No hay canciones en este álbum.", "Puede que se hayan borrado o cambiado sus etiquetas.", "disc-3"];
      }
      if (view.startsWith(MUSIC_ARTIST)) {
        return ["No hay canciones de este artista.", "Puede que se hayan borrado o cambiado sus etiquetas.", "user-round"];
      }
      if (view.startsWith(MUSIC_GENRE)) {
        return ["No hay canciones de este género.", "Puede que se hayan borrado o cambiado sus etiquetas.", "music"];
      }
      if (view.startsWith("label:")) {
        return ["No hay fotos aquí.", `${serviceShort()} puede haberlas quitado de este grupo.`, "images"];
      }
      // The account's root: the cloud; a folder, open.
      return state.stack.length === 1
        ? [`${serviceName()} está vacío.`, "Arrastra archivos aquí o súbelos con el botón.", "cloud"]
        : ["Esta carpeta está vacía.", "Arrastra archivos aquí o súbelos con el botón.", "folder-open"];
  }
}

/** What the empty view's button does now, if it has one. */
let emptyActionRun: (() => void) | null = null;

/** What can be done about an empty view: with a filter, take it away;
 * where uploads go, upload; in Cámara, from Fotos on a Mac (other uploads
 * stay in the root, not in Cámara); nothing where nothing goes in
 * (Papelera, Enlaces, what O2 groups, a search). */
function renderEmptyAction(empty: boolean) {
  const button = $("#empty-action");
  const view = currentCrumb().virtual ?? "";
  let action: { label: string; glyph: IconName; run: () => void } | null = null;
  if (!empty) action = null;
  else if (state.filter.trim()) action = { label: "Quitar el filtro", glyph: "x", run: clearFilter };
  else if (view.startsWith(SEARCH) && hasActiveSearchFilters(searchFiltersOf(currentCrumb()))) {
    action = { label: "Quitar filtros", glyph: "x", run: stripSearchFilters };
  } else if (groupedView() === "labels" || view === HOME.virtual) action = null;
  else if (view === CAMERA.virtual || view.startsWith("camera/")) {
    action = state.photos.available ? { label: "Subir desde Fotos…", glyph: "image", run: () => void openPhotos() } : null;
  } else action = { label: "Subir archivos…", glyph: "file-up", run: () => void chooseFiles(false) };
  emptyActionRun = action?.run ?? null;
  button.classList.toggle("hidden", !action);
  if (action && button.textContent !== action.label) button.replaceChildren(icon(action.glyph), action.label);
}

/** The search box empty again, and the view whole. */
function clearFilter() {
  ($("#search") as HTMLInputElement).value = "";
  state.filter = "";
  state.visibleLimit = PAGE;
  renderListing();
  renderSearchScope();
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
type ThumbnailWaiter = (thumbnail: FileThumbnail | null) => void;
const thumbnailWaiters = new Map<number, ThumbnailWaiter[]>();
/** Asked for and not sent yet, in the order asked; a cell that leaves the
 * page before its batch goes takes its ID out (`requestThumbnail`'s cancel). */
const thumbnailQueue = new Set<number>();
/** Sent, waiting for the CLI. */
const thumbnailsSent = new Set<number>();
let thumbnailTimer = 0;
let thumbnailFirstAsk = 0;
let thumbnailCalls = 0;
/** IDs in one `thumbnails` call (the backend takes up to 200). */
const THUMBNAIL_BATCH = 100;
/** What comes into view together goes together… */
const THUMBNAIL_WAIT_MS = 80;
/** …but a long scroll doesn't hold the first batch back for long. */
const THUMBNAIL_MAX_WAIT_MS = 250;
/** CLI runs for thumbnails at once; the rest wait their turn, and what
 * scrolls away meanwhile is never asked for. */
const THUMBNAIL_CALLS = 2;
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
  return new Promise((resolve) => void requestThumbnail(id, resolve));
}

/**
 * Ask for file `id`'s thumbnail, in a batch with those asked for at about
 * the same time; `done` gets it (null if O2 has none). The function it
 * returns takes the ask back (a grid cell scrolled out of view): if no one
 * else wants it and its batch hasn't gone, it is never sent.
 */
function requestThumbnail(id: number, done: ThumbnailWaiter): () => void {
  if (thumbnails.has(id)) {
    done(thumbnails.get(id) ?? null);
    return () => {};
  }
  let waiting = thumbnailWaiters.get(id);
  if (!waiting) {
    waiting = [];
    thumbnailWaiters.set(id, waiting);
  }
  waiting.push(done);
  if (!thumbnailsSent.has(id) && !thumbnailQueue.has(id)) {
    thumbnailQueue.add(id);
    scheduleThumbnails();
  }
  return () => {
    const list = thumbnailWaiters.get(id);
    if (!list) return;
    const at = list.indexOf(done);
    if (at >= 0) list.splice(at, 1);
    if (list.length) return;
    thumbnailWaiters.delete(id);
    thumbnailQueue.delete(id);
  };
}

function scheduleThumbnails() {
  const now = performance.now();
  if (!thumbnailFirstAsk) thumbnailFirstAsk = now;
  window.clearTimeout(thumbnailTimer);
  const wait = Math.max(0, Math.min(THUMBNAIL_WAIT_MS, thumbnailFirstAsk + THUMBNAIL_MAX_WAIT_MS - now));
  thumbnailTimer = window.setTimeout(sendThumbnails, wait);
}

/** What is still wanted, in batches, while there are free CLI runs. */
function sendThumbnails() {
  thumbnailTimer = 0;
  thumbnailFirstAsk = 0;
  while (thumbnailQueue.size && thumbnailCalls < THUMBNAIL_CALLS) {
    const ids: number[] = [];
    for (const id of thumbnailQueue) {
      ids.push(id);
      if (ids.length === THUMBNAIL_BATCH) break;
    }
    for (const id of ids) {
      thumbnailQueue.delete(id);
      thumbnailsSent.add(id);
    }
    void askThumbnails(ids);
  }
}

async function askThumbnails(ids: number[]) {
  thumbnailCalls++;
  let found: FileThumbnail[] | null = null;
  try {
    found = await invoke<FileThumbnail[]>("file_thumbnails", { ids });
  } catch {
    // Offline or the session ended: the icons stay, and they're asked
    // for again when the rows are drawn again.
  } finally {
    thumbnailCalls--;
  }
  const byId = new Map((found ?? []).map((thumbnail) => [thumbnail.id, thumbnail]));
  for (const id of ids) {
    thumbnailsSent.delete(id);
    const thumbnail = byId.get(id) ?? null;
    // Left out by O2 (still processing a fresh upload): not remembered.
    if (byId.has(id)) thumbnails.set(id, thumbnail);
    const waiting = thumbnailWaiters.get(id) ?? [];
    thumbnailWaiters.delete(id);
    for (const resolve of waiting) resolve(thumbnail);
  }
  // What waited for a free run.
  if (thumbnailQueue.size && !thumbnailTimer) sendThumbnails();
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
  if (!thumbnail?.thumbnail) return;
  // An expired link: asked for again the next time the row is drawn.
  showRowImage(icon, thumbnail.thumbnail, { onError: () => thumbnails.delete(id) });
}

/** A row's picture in place of its icon, once it loads (the icon stays if
 * it doesn't). A label's `cover` is asked for as the cards ask for theirs. */
function showRowImage(icon: HTMLElement, url: string, { onError, cover = false }: { onError?: () => void; cover?: boolean }) {
  // One known already (the grid, or the list drawn again) comes while its row
  // is being made, not yet on the page: whether it still is, once it loads.
  const image = new Image();
  image.className = "row-thumb";
  image.alt = "";
  image.decoding = "async";
  if (cover) image.referrerPolicy = "no-referrer";
  image.onload = () => {
    if (!icon.isConnected) return;
    icon.replaceChildren(image);
    icon.classList.add("has-thumb");
  };
  if (onError) image.onerror = onError;
  image.src = url;
}

const viewer = {
  files: [] as LogicalFile[],
  index: 0,
  opener: null as HTMLElement | null,
  /** Bumped on every change: a late answer for another file is ignored. */
  generation: 0,
  retried: false,
  /** The music was playing when a video started: it goes on once the
   * viewer closes. */
  resumePlayer: false,
  /** The focus is where the user put it (Tab, a click where that
   * focuses), not on Cerrar, where opening puts it: Space presses a
   * button then (`viewerSpace`). */
  focusChosen: false,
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
  // Put there, not chosen (its `focusin` has just said otherwise).
  viewer.focusChosen = false;
  void showViewerFile();
}

function closeViewer() {
  viewer.generation++;
  stopViewerVideo();
  stopViewerPdf();
  pdfsRead.clear((url) => URL.revokeObjectURL(url));
  if (viewer.resumePlayer && playerAudio().getAttribute("src")) {
    void playerAudio().play().catch(() => {});
  }
  viewer.resumePlayer = false;
  $("#viewer").classList.add("hidden");
  ($("#viewer-image") as HTMLImageElement).removeAttribute("src");
  // Back where it was; if that is gone (the list was drawn again while it
  // was open) or hidden, to the list, as from a dialog. Else WebKit leaves
  // the focus on Cerrar, hidden, then on nothing: ↑ ↓ did nothing until a
  // click.
  const opener = viewer.opener;
  if (opener && opener !== document.body && document.contains(opener) && opener.offsetParent !== null) opener.focus();
  else focusView();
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
  const pdf = PDF_NAME.test(file.name);
  stopViewerVideo();
  stopViewerPdf();
  $("#viewer-play").classList.toggle("hidden", !video);
  $("#viewer-note").textContent = video
    ? `Pulsa Espacio para verlo aquí${lengthNote(videoLengths.length(id))}: se reproduce desde ${serviceShort()}, sin descargarlo.`
    : pdf
      ? pdfNote(pdfPlan(pdfSupported(navigator.pdfViewerEnabled, PLATFORM), file.size), file.size)
      : "";
  for (const button of ["#viewer-prev", "#viewer-next"]) {
    $(button).classList.toggle("hidden", viewer.files.length < 2);
  }
  image.classList.add("hidden");
  empty.textContent = "Cargando la vista previa…";
  empty.classList.remove("hidden");
  viewer.retried = false;

  // A PDF is read whole while its first page shows.
  if (pdf) void showViewerPdf(generation, file);

  const thumbnail = await fileThumbnail(id);
  if (generation !== viewer.generation) return;
  const url = thumbnail?.preview ?? thumbnail?.thumbnail;
  if (!url) {
    empty.textContent = `${serviceShort()} no tiene vista previa de este archivo (o aún lo está procesando).`;
    return;
  }
  image.onload = () => {
    if (generation !== viewer.generation) return;
    // The whole PDF came first: its page isn't shown over it.
    if (viewerPdfFrame()) return;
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

/** What the viewer says of a video's length: « (dura 0:07)», or nothing
 * when it isn't known. */
function lengthNote(seconds: number | null | undefined): string {
  return seconds != null && seconds > 0 ? ` (dura ${formatClipTime(seconds)})` : "";
}

// ---------- A PDF, whole ----------

/** The PDFs read (the page's blob URLs), the last few while the viewer is open. */
const pdfsRead = new PdfsRead<string>();

function viewerPdfFrame(): HTMLIFrameElement | null {
  return document.querySelector<HTMLIFrameElement>("#viewer-pdf");
}

/** Take the PDF off the stage, if one is on it. */
function stopViewerPdf() {
  viewerPdfFrame()?.remove();
}

/** The PDF `id` as the page can show it: the bytes the backend downloaded
 * and read, as a `Blob` URL (a frame of the web view's PDF reader; the CSP's
 * `frame-src` allows `blob:` only). */
async function viewerPdfUrl(id: number, size: number | null): Promise<string> {
  const kept = pdfsRead.get(id);
  if (kept) return kept;
  const bytes = await invoke<ArrayBuffer>("viewer_pdf", { id, size });
  const url = URL.createObjectURL(new Blob([bytes], { type: "application/pdf" }));
  pdfsRead.set(id, url, (old) => URL.revokeObjectURL(old));
  return url;
}

/** Show the PDF `file` whole in the viewer, in place of its first page,
 * when it has come; its note says where things are meanwhile. A PDF the
 * viewer only passes through isn't asked for (`PDF_WAIT_MS`). */
async function showViewerPdf(generation: number, file: LogicalFile) {
  const note = $("#viewer-note");
  const plan = pdfPlan(pdfSupported(navigator.pdfViewerEnabled, PLATFORM), file.size);
  if (plan !== "read") return;
  const id = file.normal_id!;
  note.textContent = pdfNote("loading");
  if (!pdfsRead.get(id)) await new Promise((resolve) => window.setTimeout(resolve, PDF_WAIT_MS));
  if (generation !== viewer.generation) return;
  try {
    const url = await viewerPdfUrl(id, file.size);
    if (generation !== viewer.generation) return;
    stopViewerPdf();
    const frame = document.createElement("iframe");
    frame.id = "viewer-pdf";
    frame.className = "viewer-pdf";
    frame.title = `${file.name}, PDF entero`;
    frame.referrerPolicy = "no-referrer";
    frame.src = url;
    $("#viewer-stage").insertBefore(frame, $("#viewer-empty"));
    $("#viewer-image").classList.add("hidden");
    $("#viewer-empty").classList.add("hidden");
    note.textContent = pdfNote("shown");
  } catch (error) {
    if (generation !== viewer.generation) return;
    const message = String(error);
    note.textContent = pdfNote("failed", 0, message.split("\n")[0].replace(/\.$/, ""));
    // An ended session: the login, as anywhere else.
    if (isSessionError(message)) reportError(message);
  }
}

/** The videos' links (`video_links`: signed for a while, of the
 * session's service), asked for when a video is played, and again once
 * they may have expired, or for a video newer than them. */
let videoLinks: { urls: Map<number, string>; at: number; service: ServiceId } | null = null;
let videoLinksLoading: Promise<void> | null = null;
const VIDEO_LINKS_FOR = 20 * 60 * 1000;
/** A list newer than this isn't asked for again for a video not in it. */
const VIDEO_LINKS_MISS_AFTER = 30 * 1000;

async function videoLink(id: number, fresh = false): Promise<string | null> {
  const age = videoLinks ? Date.now() - videoLinks.at : Infinity;
  const stale =
    videoLinks?.service !== currentService ||
    age > VIDEO_LINKS_FOR ||
    (!videoLinks.urls.has(id) && age > VIDEO_LINKS_MISS_AFTER);
  if (fresh || stale) {
    const service = currentService;
    videoLinksLoading ??= invoke<{ id: number; url: string }[]>("video_links", { fresh })
      .then((links) => {
        videoLinks = { urls: new Map(links.map((link) => [link.id, link.url])), at: Date.now(), service };
      })
      .finally(() => (videoLinksLoading = null));
    await videoLinksLoading;
  }
  return videoLinks?.service === currentService ? (videoLinks.urls.get(id) ?? null) : null;
}

/** Play the video on show in the viewer, streamed from its link: the
 * player asks for the parts it needs, and nothing is written to disk. The
 * music waits until the viewer closes. */
async function playViewerVideo() {
  const generation = viewer.generation;
  const file = viewer.files[viewer.index];
  if (file?.normal_id == null) return;
  const id = file.normal_id;
  const play = $("#viewer-play") as HTMLButtonElement;
  const player = $("#viewer-video") as HTMLVideoElement;
  const image = $("#viewer-image") as HTMLImageElement;
  const empty = $("#viewer-empty");
  play.disabled = true;
  play.classList.add("loading");
  play.replaceChildren(icon("loader-circle", "lg"));
  play.setAttribute("aria-label", "Cargando el vídeo…");
  // One sound at a time.
  const music = playerAudio();
  if (!music.paused) {
    viewer.resumePlayer = true;
    music.pause();
  }
  let retried = false;
  const fail = (text: string) => {
    if (generation !== viewer.generation) return;
    // An ended session: the login, as anywhere else.
    if (isSessionError(text)) reportError(text);
    stopViewerVideo();
    play.classList.add("hidden");
    image.classList.add("hidden");
    empty.textContent = text;
    empty.classList.remove("hidden");
    $("#viewer-note").textContent = "";
  };
  const start = async (fresh: boolean) => {
    const url = await videoLink(id, fresh);
    if (generation !== viewer.generation) return;
    if (!url) {
      fail(`${serviceShort()} no tiene este vídeo listo para verlo (puede que aún lo esté procesando). Descárgalo para verlo.`);
      return;
    }
    // Its frame (once shown) until the video's own does.
    if (!image.classList.contains("hidden")) player.poster = image.src;
    player.src = url;
    player.setAttribute("aria-label", file.name);
    // Refused without an error (no autoplay, say): ▶ again.
    void player.play().catch((error: unknown) => {
      if (error instanceof DOMException && error.name === "AbortError") return;
      if (generation !== viewer.generation || !player.paused) return;
      resetPlayButton();
    });
  };
  player.onplaying = () => {
    if (generation !== viewer.generation) return;
    play.classList.add("hidden");
    resetPlayButton();
    image.classList.add("hidden");
    empty.classList.add("hidden");
    player.classList.remove("hidden");
    $("#viewer-note").textContent = playingNote();
    // The focus on ▶, gone: on the video, whose controls take the keys.
    if (document.activeElement === play || document.activeElement === document.body) player.focus();
  };
  // A length the player learns after it starts (or never: a stream may not say).
  player.ondurationchange = () => {
    if (generation === viewer.generation && !player.classList.contains("hidden")) $("#viewer-note").textContent = playingNote();
  };
  player.onerror = () => {
    if (generation !== viewer.generation) return;
    // Its link may have expired: new ones, once. A format the system can't
    // play (some .avi or .mkv) fails again: then it's to download.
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

/** What the viewer's note says while a video plays: its length, the
 * player's own or else the service's. */
function playingNote(): string {
  const player = $("#viewer-video") as HTMLVideoElement;
  const id = viewer.files[viewer.index]?.normal_id;
  const length = playedLength(player.duration, id != null ? videoLengths.length(id) : undefined);
  return `Se reproduce desde ${serviceShort()}, sin descargarlo${lengthNote(length)}. Espacio lo pausa.`;
}

/** ▶ as it is when nothing is loading. */
function resetPlayButton() {
  const play = $("#viewer-play") as HTMLButtonElement;
  play.disabled = false;
  if (play.classList.contains("loading")) {
    play.classList.remove("loading");
    play.replaceChildren(icon("play", "lg"));
  }
  play.setAttribute("aria-label", "Reproducir el vídeo");
}

/** Stop the viewer's video, and its download. */
function stopViewerVideo() {
  const player = $("#viewer-video") as HTMLVideoElement;
  player.onplaying = null;
  player.ondurationchange = null;
  player.onerror = null;
  player.pause();
  if (player.getAttribute("src")) {
    player.removeAttribute("src");
    player.load();
  }
  player.removeAttribute("poster");
  player.classList.add("hidden");
  resetPlayButton();
}

/** Whether the viewer is showing a video being played. */
function viewerVideoShown(): boolean {
  return viewerOpen() && !$("#viewer-video").classList.contains("hidden");
}

function viewerStep(step: number) {
  if (viewer.files.length < 2) return;
  viewer.index = (viewer.index + step + viewer.files.length) % viewer.files.length;
  void showViewerFile();
}

/** Keys while the viewer is open. */
function viewerKey(event: KeyboardEvent) {
  const player = $("#viewer-video") as HTMLVideoElement;
  switch (event.key) {
    case " ": {
      // A control the user focused first: the video's own controls take
      // it, and a button presses (Descargar, Cerrar, ◀, ▶), but the
      // video's ▶.
      const target = event.target as HTMLElement | null;
      const on: SpaceTarget =
        target === player
          ? "video"
          : target?.closest("#viewer-play")
            ? "play"
            : target?.closest("button")
              ? "button"
              : "other";
      const offered = !$("#viewer-play").classList.contains("hidden");
      const action = viewerSpace(on, viewer.focusChosen, viewerVideoShown(), offered);
      if (action === "own") return;
      event.preventDefault();
      if (action === "toggle") {
        // A video: Space plays and pauses it, as in any player.
        if (player.paused) void player.play().catch(() => {});
        else player.pause();
      } else if (action === "start") {
        void playViewerVideo();
      } else {
        // Elsewhere it closes, as Quick Look's.
        closeViewer();
      }
      return;
    }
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
      // Focus stays in the viewer (its buttons, and a video playing).
      const buttons = [...document.querySelectorAll<HTMLElement>("#viewer button, #viewer video, #viewer iframe")].filter(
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
      // The video's keys (arrows to move through it…) are its own.
      if (event.target === player) return;
      if (!event.metaKey && !event.ctrlKey) event.preventDefault();
  }
}

function bindViewer() {
  // Moved from another control (Tab, a click where that focuses), not
  // given back with the window.
  $("#viewer").addEventListener("focusin", (event) => {
    if (event.relatedTarget) viewer.focusChosen = true;
  });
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

// ---------- The photo grid ----------
//
// Cámara, a moment, a place and a person as a grid of photos by month
// (design/fase4/README.md; Lista/Galería in the toolbar, remembered for each
// kind of view), Personas as faces, Música's albums as covers and a folder
// as icons (Lista/Iconos, as Finder's): one `PhotoGrid` (photo-grid.ts) in
// the list's place, with the list's selection, menus, keys and status bar. Only the rows in view are on the
// page, and only their cells ask for thumbnails (requestThumbnail, in
// batches; one that scrolls away before its batch goes is never asked for).

type Layout = "list" | "grid";
type GridKind = "photos" | "people" | "albums" | "artists" | "genres" | "files";

/** Lista or Galería, per kind of photo view (Cámara and its years, a
 * moment, a place, a person): Galería unless chosen otherwise; and Lista or
 * Iconos for the account's folders: Lista unless chosen otherwise. */
const layouts: Record<string, Layout> = (() => {
  try {
    const saved = JSON.parse(localStorage.getItem(LAYOUT_STORAGE) ?? "{}") as Record<string, unknown>;
    return Object.fromEntries(
      Object.entries(saved ?? {}).filter(([, value]) => value === "list" || value === "grid"),
    ) as Record<string, Layout>;
  } catch {
    return {};
  }
})();

/** Which remembered Lista/Galería a view goes by, or null where there is no choice. */
function layoutKey(crumb: Crumb = currentCrumb()): string | null {
  const view = crumb.virtual ?? "";
  if (view === CAMERA.virtual || view.startsWith("camera/")) return "camera";
  if (view.startsWith("label:")) return crumb.group ?? "label";
  // A folder of the account (the root too): one choice for all of them.
  if (!view) return "files";
  return null;
}

function layoutOf(crumb: Crumb = currentCrumb()): Layout | null {
  const key = layoutKey(crumb);
  return key ? (layouts[key] ?? (key === "files" ? "list" : "grid")) : null;
}

function setLayout(layout: Layout) {
  const key = layoutKey();
  if (!key || layoutOf() === layout) return;
  layouts[key] = layout;
  saveChoice(LAYOUT_STORAGE, JSON.stringify(layouts));
  $("#table-wrap").scrollTop = 0;
  renderListing();
}

/** What the view shows in a grid, if anything. */
function gridKind(crumb: Crumb = currentCrumb()): GridKind | null {
  const view = crumb.virtual ?? "";
  if (view === PEOPLE.virtual) return "people";
  if (view === MUSIC.virtual && musicView === "albums") return "albums";
  if (view === MUSIC.virtual && musicView === "artists") return "artists";
  if (view === MUSIC.virtual && musicView === "genres") return "genres";
  if (layoutOf(crumb) !== "grid") return null;
  return layoutKey(crumb) === "files" ? "files" : "photos";
}

/** An upload on its way to Cámara (a photo or video to the root). */
interface UploadCell {
  key: string;
  job: QueueJob;
}

type GridItem = { entry: Entry; upload?: undefined } | { entry?: undefined; upload: UploadCell };

let photoGrid: PhotoGrid | null = null;
/** What the grid shows now: the uploads first, then the view's entries. */
let gridItems: GridItem[] = [];
let gridKeys = new Map<string, number>();
/** The grid on screen, or null. */
let gridShown: GridKind | null = null;
/** The uploads it shows, to know when they change. */
let gridUploadKeys = "";
/** What a cell asked for (its thumbnail), taken back when it leaves the page. */
const gridCancels = new WeakMap<HTMLElement, () => void>();

const GRID_SIZES = { min: 72, max: 240, fallback: 112 };
let gridSize = (() => {
  let saved = NaN;
  try {
    saved = Number(localStorage.getItem(GRID_SIZE_STORAGE) ?? "");
  } catch {
    // Storage unavailable: the default.
  }
  return saved >= GRID_SIZES.min && saved <= GRID_SIZES.max ? saved : GRID_SIZES.fallback;
})();

function gridLayout(kind: GridKind): GridLayout {
  if (kind === "people") return { size: 132, height: 120, gap: 16, caption: 44, stretch: true, grouped: false, selectable: false };
  if (kind === "albums" || kind === "artists" || kind === "genres") return { size: 160, gap: 20, caption: 48, stretch: true, grouped: false, selectable: false };
  // A folder's icons: the slider's size, with the name and size under each.
  if (kind === "files") return { size: gridSize, gap: 8, caption: 40, stretch: true, grouped: false, selectable: true };
  return { size: gridSize, gap: 2, caption: 0, stretch: true, grouped: true, selectable: true };
}

/** Cámara's uploads on their way (a photo or video to O2 Cloud's root),
 * shown first with how far they are; with a filter, those that match. */
function uploadCells(): UploadCell[] {
  const view = currentCrumb().virtual ?? "";
  if (view !== CAMERA.virtual && view !== "camera/all") return [];
  const needle = normalize(state.filter.trim());
  const cells: UploadCell[] = [];
  for (const job of queueJobs.values()) {
    if (!isUploadSpec(job.spec) || !(jobPending(job) || job.state === "waiting")) continue;
    if (normalPath(job.spec.folder_path) !== "/") continue;
    if (job.spec.kind === "upload_path" && (job.spec.zip || job.spec.sync)) continue;
    if (!IMAGE_NAME.test(job.name) && !VIDEO_NAME.test(job.name)) continue;
    if (needle && !normalize(job.name).includes(needle)) continue;
    cells.push({ key: `upload:${job.id}`, job });
  }
  return cells;
}

const MONTHS = Array.from({ length: 12 }, (_, month) => {
  const name = new Date(2026, month, 15).toLocaleDateString("es-ES", { month: "long" });
  return name.charAt(0).toUpperCase() + name.slice(1);
});

/** «9 fotos y vídeos», «3 vídeos», «1 foto». */
function photosText(total: number, videos: number): string {
  if (!videos) return plural(total, "foto", "fotos");
  if (videos === total) return plural(total, "vídeo", "vídeos");
  return `${total.toLocaleString("es-ES")} fotos y vídeos`;
}

/** How Cámara's grid groups its photos: by year, month (as a moment's, a
 * place's or a person's) or day; remembered. */
type PhotoGrouping = "years" | "months" | "days";
const PHOTO_GROUPINGS = ["years", "months", "days"] as const;
let cameraGrouping: PhotoGrouping = loadChoice(CAMERA_GROUPING_STORAGE, PHOTO_GROUPINGS, "months");

/** A photo's group in the grid: its year, its month or its day. */
function periodKey(date: Date, grouping: PhotoGrouping): string {
  const year = date.getFullYear();
  if (grouping === "years") return String(year);
  if (grouping === "months") return `${year}-${date.getMonth()}`;
  return `${year}-${date.getMonth()}-${date.getDate()}`;
}

/** «2026», «Noviembre de 2026», «Martes, 3 de noviembre de 2026». */
function periodLabel(date: Date, grouping: PhotoGrouping): string {
  const year = String(date.getFullYear());
  if (grouping === "years") return year;
  if (grouping === "months") return `${MONTHS[date.getMonth()]} de ${year}`;
  const day = date.toLocaleDateString("es-ES", { weekday: "long", day: "numeric", month: "long", year: "numeric" });
  return day.charAt(0).toUpperCase() + day.slice(1);
}

/** Años, Meses or Días in Cámara: the photos at the top stay in view. */
function setCameraGrouping(grouping: PhotoGrouping) {
  if (grouping === cameraGrouping) return;
  const shown = photoGrid?.inView() ?? [];
  const first = shown.length ? Math.min(...shown) : -1;
  cameraGrouping = grouping;
  saveChoice(CAMERA_GROUPING_STORAGE, grouping);
  renderListing();
  if (first > 0 && gridShown === "photos") {
    // From below it, `reveal` puts it at the top, under its header.
    const wrap = $("#table-wrap");
    wrap.scrollTop = wrap.scrollHeight;
    photoGrid?.reveal(first);
  }
}

/** The grid's groups, newest first and «Sin fecha» last (the entries come
 * in that order): Cámara's by the chosen period, the rest by month; the
 * first group of each year starts it on the rail. */
function photoGroups(uploads: UploadCell[], entries: Entry[]): GridGroup[] {
  const groups: GridGroup[] = [];
  if (uploads.length) {
    const videos = uploads.filter((cell) => VIDEO_NAME.test(cell.job.name)).length;
    groups.push({ key: "uploads", label: `Subiendo a ${serviceName()}`, meta: photosText(uploads.length, videos), rail: "", count: uploads.length });
  }
  const grouping = layoutKey() === "camera" ? cameraGrouping : "months";
  const months: { group: GridGroup; videos: number }[] = [];
  let lastYear = "";
  for (const entry of entries) {
    const time = entry.kind === "file" ? timeOf(entry.file.date) : null;
    const date = time == null ? null : new Date(time);
    const key = date ? periodKey(date, grouping) : "none";
    let current = months[months.length - 1];
    if (current?.group.key !== key) {
      const year = date ? String(date.getFullYear()) : "Sin fecha";
      current = {
        group: {
          key,
          label: date ? periodLabel(date, grouping) : "Sin fecha",
          meta: "",
          rail: year !== lastYear ? year : "",
          count: 0,
        },
        videos: 0,
      };
      lastYear = year;
      months.push(current);
    }
    current.group.count++;
    if (VIDEO_NAME.test(entry.name)) current.videos++;
  }
  for (const { group, videos } of months) {
    group.meta = photosText(group.count, videos);
    groups.push(group);
  }
  return groups;
}

/** The grid's name for a screen reader: the view's, as the list's. */
function gridLabel(kind: GridKind): string {
  if (kind === "albums") return "Álbumes";
  if (kind === "artists") return "Artistas";
  if (kind === "genres") return "Géneros";
  return currentCrumb().name;
}

/** Show `entries` in the grid (`kind`), or put the grid away (null). */
function renderGrid(kind: GridKind | null, entries: Entry[]) {
  const root = $("#photo-grid");
  const uploads = kind === "photos" ? uploadCells() : [];
  const shown = !!kind && (entries.length > 0 || uploads.length > 0);
  root.classList.toggle("hidden", !shown);
  root.dataset.kind = kind ?? "";
  gridShown = shown ? kind : null;
  gridUploadKeys = uploads.map((cell) => cell.key).join("|");
  // The keyboard's cell keeps the focus through a redraw.
  const focusedKey = photoGrid ? gridItemKey(photoGrid.indexOf(document.activeElement)) : null;
  gridItems = [...uploads.map((upload): GridItem => ({ upload })), ...entries.map((entry): GridItem => ({ entry }))];
  gridKeys = new Map(gridItems.map((item, index) => [item.upload?.key ?? item.entry!.key, index]));
  const layout = gridLayout(kind ?? "photos");
  photoGrid ??= new PhotoGrid(root, $("#table-wrap"), gridHost, layout);
  if (!shown) {
    photoGrid.set(0, [], "", layout);
    return;
  }
  const groups = kind === "photos" ? photoGroups(uploads, entries) : [];
  photoGrid.set(gridItems.length, groups, gridLabel(kind!), layout);
  if (focusedKey != null && gridKeys.has(focusedKey)) photoGrid.cellOf(gridKeys.get(focusedKey)!)?.focus({ preventScroll: true });
  if (kind === "photos") void loadVideoDurations(entries);
}

function gridItemKey(index: number): string | null {
  const item = gridItems[index];
  return item ? (item.upload?.key ?? item.entry!.key) : null;
}

const gridHost: PhotoGridHost = {
  renderCell(index, cell) {
    const item = gridItems[index];
    if (!item) return;
    if (item.upload) renderUploadCell(cell, item.upload);
    else if (gridShown === "people" && item.entry.kind === "virtual") renderPersonCell(cell, item.entry);
    else if (
      (gridShown === "albums" || gridShown === "artists" || gridShown === "genres") &&
      item.entry.kind === "virtual"
    ) {
      renderMusicCardCell(cell, item.entry);
    }
    else if (gridShown === "files") renderFileCell(cell, item.entry);
    else if (item.entry.kind === "file") renderPhotoCell(cell, item.entry);
  },
  releaseCell(_index, cell) {
    gridCancels.get(cell)?.();
    gridCancels.delete(cell);
  },
  isSelected(index) {
    const entry = gridItems[index]?.entry;
    return !!entry && state.selected.has(entry.key);
  },
  cursor() {
    return state.cursor != null ? (gridKeys.get(state.cursor) ?? -1) : -1;
  },
  click: onGridClick,
  open(index) {
    const entry = gridItems[index]?.entry;
    if (entry) openEntry(entry);
  },
  menu(index, event) {
    const entry = gridItems[index]?.entry;
    if (!entry) return;
    showMenu(rowMenu(entry), event.clientX, event.clientY);
    photoGrid?.refreshSelection();
  },
};

/** A click in the grid: as on a row of the list (⌘ adds, ⇧ a range). A
 * face or an album opens, as their rows did. */
function onGridClick(index: number, event: MouseEvent) {
  const item = gridItems[index];
  if (!item) return;
  photoGrid?.cellOf(index)?.focus({ preventScroll: true });
  if (item.entry?.kind === "virtual") {
    openEntry(item.entry);
    return;
  }
  if (!item.entry) {
    // An upload on its way: the keyboard's cell, nothing to select.
    state.cursor = item.upload.key;
    state.selected.clear();
    state.anchor = null;
    updateSelection();
    return;
  }
  onRowClick(event, item.entry);
}

/** The arrows, Inicio, Fin, Re Pág and Av Pág in the grid: the cursor to
 * another cell, and the selection with it (with ⇧, from the anchor). */
function moveGridCursor(key: string, extend: boolean) {
  if (!photoGrid || !gridItems.length) return;
  const from = gridHost.cursor();
  const index = photoGrid.target(from, key);
  const item = gridItems[index];
  if (!item) return;
  const itemKey = item.upload?.key ?? item.entry!.key;
  state.cursor = itemKey;
  if (!item.entry) {
    state.selected.clear();
    state.anchor = null;
  } else if (extend && state.anchor && item.entry.kind !== "virtual") {
    selectRange(state.anchor, itemKey, false);
  } else {
    state.selected = new Set([itemKey]);
    state.anchor = item.entry.kind === "virtual" ? null : itemKey;
  }
  updateSelection();
  photoGrid.focus(index);
}

/** Whether a key pressed at `target` is the grid's: in it, or with the focus nowhere in particular. */
function gridHasKeys(target: HTMLElement | null): boolean {
  if (!gridShown || !photoGrid) return false;
  if (target?.closest(".photo-grid__rail")) return false;
  // As the list's: also from the toolbar's and the status bar's buttons.
  return (
    !target ||
    target === document.body ||
    target.id === "table-wrap" ||
    target.id === "content" ||
    !!target.closest(".photo-grid__canvas, .toolbar, .statusbar")
  );
}

/** How long each video lasts: its badge says it. The backend keeps them
 * from the last time (also from an earlier launch), so the badges come at
 * once; `media videos`, the whole account's, is asked for only when a video
 * on show isn't among those it told of (`video-lengths.ts`). */
const videoLengths = new VideoLengths();

async function loadVideoDurations(entries: Entry[]) {
  const ids: number[] = [];
  for (const entry of entries) {
    if (entry.kind === "file" && entry.file.normal_id != null && VIDEO_NAME.test(entry.name)) ids.push(entry.file.normal_id);
  }
  if (!ids.length) return;
  const step = videoLengths.step(ids, Date.now());
  if (step === "none") return;
  const redraw = (found: VideoLength[]) => {
    if (videoLengths.add(found) && gridShown === "photos") photoGrid?.redraw();
  };
  if (step === "kept") {
    videoLengths.askKept();
    try {
      redraw(await invoke<VideoLength[]>("video_durations", { cachedOnly: true }));
    } catch {
      // Nothing kept: the service is asked below.
    }
    videoLengths.keptAnswered();
    // What the grid shows meanwhile may have changed: ask again.
    return void loadVideoDurations(currentVideoEntries());
  }
  videoLengths.ask(Date.now());
  try {
    redraw(await invoke<VideoLength[]>("video_durations", { cachedOnly: false }));
    videoLengths.answered();
  } catch {
    // An older CLI, or no session: the badges keep their play icon only,
    // and it is asked for again a while later (not on every redraw).
    videoLengths.fail();
  }
}

/** The entries the grid shows now. */
function currentVideoEntries(): Entry[] {
  return gridItems.flatMap((item) => (item.entry ? [item.entry] : []));
}

/** «14 jun 2024», for a cell's name. */
function photoDay(value: string | number | null): string {
  const time = timeOf(value);
  return time == null ? "sin fecha" : new Date(time).toLocaleDateString("es-ES", { dateStyle: "medium" });
}

function photoBadge(video: boolean, duration: number | undefined): HTMLElement | null {
  if (!video) return null;
  const badge = document.createElement("span");
  badge.className = "photo-cell__badge";
  badge.setAttribute("aria-hidden", "true");
  badge.appendChild(icon("play", "xs"));
  if (duration) badge.append(formatClipTime(duration));
  return badge;
}

/** A grid cell's words, as a child for screen readers (`.sr-only`), not
 * only in aria-label: VoiceOver reads a table cell's content when moving
 * with VO+arrows, and a gridcell with no text of its own is announced as
 * «vacío» there. The visible caption, if any, is decoration for the eye:
 * this is the one spoken name. */
function setCellSpeech(cell: HTMLElement, text: string) {
  let spoken = cell.querySelector<HTMLElement>(":scope > .sr-only");
  if (!spoken) {
    spoken = document.createElement("span");
    spoken.className = "sr-only";
    cell.appendChild(spoken);
  }
  spoken.textContent = text;
}

function renderPhotoCell(cell: HTMLElement, entry: FileEntry) {
  const file = entry.file;
  const video = VIDEO_NAME.test(file.name);
  const [glyph, kind] = fileKind(file.name);
  const duration = video && file.normal_id != null ? videoLengths.length(file.normal_id) : undefined;
  cell.classList.add("photo-cell");
  cell.classList.toggle("is-video", video);
  const spokenDuration = duration ? ` de ${formatClipTime(duration)}` : "";
  setCellSpeech(cell, `${file.name}, ${kind}${spokenDuration}, ${photoDay(file.date)}`);
  const placeholder = document.createElement("span");
  placeholder.className = "photo-cell__icon";
  placeholder.appendChild(icon(glyph, "lg"));
  cell.appendChild(placeholder);
  if (previewable(file)) {
    const id = file.normal_id!;
    // Which thumbnail the cell shows (the harness checks only those in view are asked for).
    cell.dataset.thumbnailId = String(id);
    const image = document.createElement("img");
    image.className = "photo-cell__image";
    image.alt = "";
    image.decoding = "async";
    image.draggable = false;
    let retried = false;
    const show = (thumbnail: FileThumbnail | null) => {
      const url = thumbnail?.thumbnail;
      if (!url) return;
      image.onload = () => cell.classList.add("has-image");
      // The signed link expired: a fresh one, once.
      image.onerror = () => {
        thumbnails.delete(id);
        if (retried || !image.isConnected) return;
        retried = true;
        gridCancels.set(cell, requestThumbnail(id, show));
      };
      image.src = url;
    };
    cell.appendChild(image);
    gridCancels.set(cell, requestThumbnail(id, show));
  }
  const badge = photoBadge(video, duration);
  if (badge) cell.appendChild(badge);
  const check = document.createElement("span");
  check.className = "photo-cell__check";
  cell.appendChild(check);
}

/** A folder's item as an icon (Lista/Iconos): its thumbnail, or its kind's
 * icon, large, with its name and size under it, as Finder's. */
function renderFileCell(cell: HTMLElement, entry: Entry) {
  const kind = entryKind(entry);
  cell.classList.add("file-cell");
  cell.classList.toggle("is-folder", kind.folder);
  const meta =
    entry.kind === "virtual"
      ? plural(entry.folder.files, "elemento", "elementos")
      : sizeOf(entry)
        ? formatSize(sizeOf(entry))
        : "";
  setCellSpeech(cell, [entry.name, kind.kind, meta].filter(Boolean).join(", "));
  const tile = document.createElement("span");
  tile.className = "file-cell__tile";
  tile.setAttribute("aria-hidden", "true");
  tile.appendChild(icon(kind.icon, "lg"));
  if (entry.kind === "file" && previewable(entry.file)) {
    const id = entry.file.normal_id!;
    cell.dataset.thumbnailId = String(id);
    const image = document.createElement("img");
    image.className = "file-cell__image";
    image.alt = "";
    image.decoding = "async";
    image.draggable = false;
    let retried = false;
    const show = (thumbnail: FileThumbnail | null) => {
      const url = thumbnail?.thumbnail;
      if (!url) return;
      image.onload = () => tile.classList.add("has-image");
      // The signed link expired: a fresh one, once.
      image.onerror = () => {
        thumbnails.delete(id);
        if (retried || !image.isConnected) return;
        retried = true;
        gridCancels.set(cell, requestThumbnail(id, show));
      };
      image.src = url;
    };
    tile.appendChild(image);
    gridCancels.set(cell, requestThumbnail(id, show));
  }
  const title = document.createElement("strong");
  title.className = "grid-caption__title";
  title.textContent = entry.name;
  title.title = entry.name;
  title.setAttribute("aria-hidden", "true");
  const size = document.createElement("span");
  size.className = "grid-caption__meta";
  size.textContent = meta;
  size.setAttribute("aria-hidden", "true");
  cell.append(tile, title, size);
}

/** «Subiendo… 60 %», «En cola», «Esperando»: an upload's cell. */
function uploadState(job: QueueJob): { text: string; ratio: number | null } {
  const row = state.queue.get(job.id);
  if (job.state === "waiting") return { text: "Esperando", ratio: null };
  if (job.state !== "running") return { text: queuePaused ? "En pausa" : "En cola", ratio: null };
  const ratio = row ? progressRatio(row) : null;
  return { text: ratio == null ? "Subiendo…" : `Subiendo… ${Math.round(ratio * 100)} %`, ratio };
}

const uploadPictures = new Map<string, string>();

function renderUploadCell(cell: HTMLElement, upload: UploadCell) {
  const job = upload.job;
  const video = VIDEO_NAME.test(job.name);
  const [glyph, kind] = fileKind(job.name);
  cell.classList.add("photo-cell", "is-uploading");
  cell.classList.toggle("is-video", video);
  const placeholder = document.createElement("span");
  placeholder.className = "photo-cell__icon";
  placeholder.appendChild(icon(glyph, "lg"));
  cell.appendChild(placeholder);
  // From Fotos: its own picture, as the Mac has it.
  if (job.spec.kind === "upload_photo") {
    const asset = job.spec.asset_id;
    const image = document.createElement("img");
    image.className = "photo-cell__image";
    image.alt = "";
    image.draggable = false;
    image.onload = () => cell.classList.add("has-image");
    const show = (source: string) => {
      if (image.isConnected) image.src = source;
    };
    cell.appendChild(image);
    const known = uploadPictures.get(asset);
    if (known) show(known);
    else
      void invoke<PhotoThumbnail>("photos_thumbnail", { assetId: asset, size: 256 })
        .then((thumbnail) => {
          const source = `data:image/jpeg;base64,${thumbnail.data}`;
          uploadPictures.set(asset, source);
          show(source);
        })
        .catch(() => image.remove());
  }
  const overlay = document.createElement("span");
  overlay.className = "photo-cell__upload";
  overlay.setAttribute("aria-hidden", "true");
  const text = document.createElement("span");
  const track = document.createElement("span");
  track.className = "photo-cell__progress";
  const fill = document.createElement("span");
  track.appendChild(fill);
  overlay.append(text, track);
  cell.appendChild(overlay);
  updateUploadCell(cell, job, kind);
}

function updateUploadCell(cell: HTMLElement, job: QueueJob, kind = fileKind(job.name)[1]) {
  const { text, ratio } = uploadState(job);
  setCellSpeech(cell, `${job.name}, ${kind}, ${text.replace("…", "").toLowerCase()}`);
  const overlay = cell.querySelector(".photo-cell__upload");
  const label = overlay?.firstElementChild as HTMLElement | null;
  if (label && label.textContent !== text) label.textContent = text;
  const track = overlay?.querySelector<HTMLElement>(".photo-cell__progress");
  track?.classList.toggle("hidden", ratio == null);
  const fill = track?.firstElementChild as HTMLElement | null;
  if (fill) fill.style.transform = `scaleX(${ratio ?? 0})`;
}

/** The queue changed or moved on: Cámara's uploads, as they are now. */
function syncGridUploads() {
  const view = currentCrumb().virtual ?? "";
  if ((view !== CAMERA.virtual && view !== "camera/all") || layoutOf() !== "grid" || !state.listing) return;
  if (uploadCells().map((cell) => cell.key).join("|") !== gridUploadKeys) {
    renderListing();
    return;
  }
  gridItems.forEach((item, index) => {
    if (!item.upload) return;
    const cell = photoGrid?.cellOf(index);
    if (cell) updateUploadCell(cell, item.upload.job);
  });
}

/** A person without a name goes by its ID: «Sin nombre». */
function personName(folder: VirtualFolder): string {
  return personUnnamed(folder) ? "Sin nombre" : folder.name;
}

/**
 * Cut the face out of a person's large cover: the picture scaled and moved
 * so the face, with room for the hair and chin, fills the circle. `box`
 * is where the face is, as fractions of the picture (`labels --json`).
 */
function cutFace(image: HTMLImageElement, box: FaceBox) {
  const width = image.naturalWidth;
  const height = image.naturalHeight;
  if (!width || !height) return;
  const side = Math.min(width, height, Math.max(box.w * width, box.h * height) * 1.8);
  const clamp = (value: number, max: number) => Math.max(0, Math.min(value, max));
  const left = clamp((box.x + box.w / 2) * width - side / 2, width - side);
  const top = clamp((box.y + box.h / 2) * height - side / 2, height - side);
  image.style.width = `${(width / side) * 100}%`;
  image.style.height = `${(height / side) * 100}%`;
  image.style.left = `${(-left / side) * 100}%`;
  image.style.top = `${(-top / side) * 100}%`;
  image.classList.add("is-cut");
}

/** A person's round picture: the face cut out of the large cover; without
 * one, the cover as it is. One that doesn't load (an expired link) falls
 * back to the cover, whole, and that to the icon. */
function personFace(folder: VirtualFolder, className: string, size: "md" | "lg" | null = "lg"): HTMLElement {
  const face = document.createElement("span");
  face.className = className;
  face.appendChild(icon("user-round", size ?? undefined));
  const cut = !!(folder.face && folder.preview);
  const url = cut ? folder.preview : folder.thumbnail;
  if (url) {
    const image = new Image();
    image.alt = "";
    image.decoding = "async";
    image.draggable = false;
    image.referrerPolicy = "no-referrer";
    image.onload = () => {
      if (cut && image.src === folder.preview) cutFace(image, folder.face!);
      face.classList.add("has-image");
    };
    image.onerror = () => {
      // The large one didn't open (an expired link): the small one, whole.
      if (cut && image.src === folder.preview && folder.thumbnail) image.src = folder.thumbnail;
      else image.remove();
    };
    image.src = url;
    face.appendChild(image);
  }
  return face;
}

function renderPersonCell(cell: HTMLElement, entry: VirtualEntry) {
  const folder = entry.folder;
  const name = personName(folder);
  cell.classList.add("person-cell");
  setCellSpeech(cell, `${name}, ${plural(folder.files, "foto", "fotos")}`);
  const face = personFace(folder, "person-cell__face");
  const title = document.createElement("strong");
  title.className = "grid-caption__title";
  title.textContent = name;
  title.setAttribute("aria-hidden", "true");
  const meta = document.createElement("span");
  meta.className = "grid-caption__meta";
  meta.textContent = plural(folder.files, "foto", "fotos");
  meta.setAttribute("aria-hidden", "true");
  cell.append(face, title, meta);
}

/** A number from a text, for a generated cover's tint. */
function tintOf(text: string): number {
  let hash = 0;
  for (const char of text) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return hash % 6;
}

/** An album's cover: O2's picture if it has one, else one made of its name
 * on a tint (the same album, the same tint). */
function albumCover(name: string, seed: string, url?: string | null): HTMLElement {
  const cover = document.createElement("span");
  cover.className = "album-cover";
  cover.dataset.tint = String(tintOf(seed));
  cover.setAttribute("aria-hidden", "true");
  const title = document.createElement("span");
  title.className = "album-cover__title";
  title.textContent = name;
  cover.appendChild(title);
  if (url) {
    const image = new Image();
    image.alt = "";
    image.decoding = "async";
    image.draggable = false;
    image.referrerPolicy = "no-referrer";
    image.onload = () => cover.classList.add("has-image");
    image.onerror = () => image.remove();
    image.src = url;
    cover.appendChild(image);
  }
  return cover;
}

function renderMusicCardCell(cell: HTMLElement, entry: VirtualEntry) {
  const folder = entry.folder;
  const songs = plural(folder.files, "canción", "canciones");
  const musicArtist = folder.kind === "music-artist";
  const musicGenre = folder.kind === "music-genre";
  const albums = folder.albums ?? 0;
  const artists = folder.artists ?? 0;
  const detail = musicArtist
    ? [songs, albums ? plural(albums, "álbum", "álbumes") : ""].filter(Boolean).join(" · ")
    : musicGenre
      ? [songs, artists ? plural(artists, "artista", "artistas") : ""].filter(Boolean).join(" · ")
      : (folder.artist ?? songs);
  cell.classList.add("album-cell");
  setCellSpeech(
    cell,
    musicArtist || musicGenre
      ? [folder.name, detail].filter(Boolean).join(", ")
      : [folder.name, folder.artist, songs].filter(Boolean).join(", "),
  );
  const title = document.createElement("strong");
  title.className = "grid-caption__title";
  title.textContent = folder.name;
  title.setAttribute("aria-hidden", "true");
  const meta = document.createElement("span");
  meta.className = "grid-caption__meta";
  meta.textContent = detail;
  meta.setAttribute("aria-hidden", "true");
  cell.append(albumCover(folder.name, folder.key, folder.thumbnail), title, meta);
}

/** The status bar's slider: the photos' size, remembered. */
function bindGridSize() {
  const input = $("#grid-size-input") as HTMLInputElement;
  input.min = String(GRID_SIZES.min);
  input.max = String(GRID_SIZES.max);
  input.value = String(gridSize);
  const paint = () => input.style.setProperty("--slider-value", String((gridSize - GRID_SIZES.min) / (GRID_SIZES.max - GRID_SIZES.min)));
  paint();
  input.addEventListener("input", () => {
    gridSize = Number(input.value);
    paint();
    if (gridShown === "photos" || gridShown === "files") photoGrid?.setSize(gridSize);
  });
  input.addEventListener("change", () => saveChoice(GRID_SIZE_STORAGE, String(gridSize)));
}

// ---------- Moments, places and their slideshow ----------

/** How places are shown: on the map (by default) or as a list; remembered. */
let placesView: "list" | "map" = loadChoice(PLACES_VIEW_STORAGE, ["list", "map"] as const, "map");
/** How Música is shown: every song, its artists, albums, genres or folders; remembered. */
type MusicView = "songs" | "artists" | "albums" | "genres" | "folders";
const MUSIC_VIEWS = ["songs", "artists", "albums", "genres", "folders"] as const;
let musicView: MusicView = loadChoice(MUSIC_VIEW_STORAGE, MUSIC_VIEWS, "songs");

/** The virtual folder kind of one of Música's tabs. */
function musicViewKind(view: MusicView): string {
  if (view === "albums") return "music-album";
  if (view === "artists") return "music-artist";
  if (view === "genres") return "music-genre";
  return "music-folder";
}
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
  // The path's room changes with the switches beside it: fold it again.
  const switches = `${$("#view-toggle").className} ${$("#layout-toggle").className}`;
  $("#view-toggle").classList.toggle("hidden", !places);
  for (const button of document.querySelectorAll<HTMLButtonElement>("#view-toggle button")) {
    button.setAttribute("aria-pressed", String(button.dataset.view === placesView));
  }
  // Lista/Galería where there are photos to see; the size of the photos,
  // in the status bar, while they are a grid.
  const layout = layoutOf();
  $("#layout-toggle").classList.toggle("hidden", !layout);
  for (const button of document.querySelectorAll<HTMLButtonElement>("#layout-toggle button")) {
    button.setAttribute("aria-pressed", String(button.dataset.layout === layout));
  }
  if (`${$("#view-toggle").className} ${$("#layout-toggle").className}` !== switches) fitPathbar();
  // Photos are Galería; a folder's items, Iconos (Finder's word).
  const gridName = layoutKey() === "files" ? "Iconos" : "Galería";
  const gridButton = $('#layout-toggle button[data-layout="grid"]');
  if (gridButton.title !== gridName) {
    gridButton.title = gridName;
    gridButton.setAttribute("aria-label", gridName);
  }
  $("#grid-size").classList.toggle("hidden", gridShown !== "photos" && gridShown !== "files");
  // The slideshow shows photos: not offered where O2 grouped only videos
  // (a «Un día como hoy» can be just that).
  const files = state.listing?.files ?? [];
  const onlyVideos = files.length > 0 && files.every((f) => VIDEO_NAME.test(f.name));
  const labelView = view.startsWith("label:");
  $("#slideshow-btn").classList.toggle("hidden", !labelView || onlyVideos);
  const downloadLabel = $("#download-label-btn") as HTMLButtonElement;
  downloadLabel.classList.toggle("hidden", !labelView);
  downloadLabel.disabled = !state.listing || files.length === 0;
  // The filters of a whole-account search stay reachable in its view.
  $("#search-filters-btn").classList.toggle("hidden", !view.startsWith(SEARCH));
  $("#music-toggle").classList.toggle("hidden", view !== "media:music");
  for (const button of document.querySelectorAll<HTMLButtonElement>("#music-toggle button")) {
    button.setAttribute("aria-pressed", String(button.dataset.view === musicView));
  }
  // Años, Meses, Días: Cámara's grid.
  $("#camera-grouping").classList.toggle("hidden", !(gridShown === "photos" && layoutKey() === "camera"));
  for (const button of document.querySelectorAll<HTMLButtonElement>("#camera-grouping button")) {
    button.setAttribute("aria-pressed", String(button.dataset.grouping === cameraGrouping));
  }
  const music = inMusic();
  // Recientes is for finding what came last, not a playlist.
  const playable = music ? !!state.listing?.files.length : view !== RECENT.virtual && !!state.listing?.files.some(isAudio);
  $("#play-music-btn").classList.toggle("hidden", !playable);
  // One main button per view, and none in the toolbar (as Finder's):
  // «Reproducir» is the main one in Música; in a folder with a song in it, a
  // normal button.
  $("#play-music-btn").classList.toggle("primary-btn", music);
  $("#play-music-btn").classList.toggle("secondary-btn", !music);
  // Nothing goes into a moment or place (O2 makes them). Música and
  // Documentos take uploads: they go to O2 Cloud's root, and O2 files them
  // there by their kind. Nor does anything go into Papelera or Enlaces:
  // Papelera can be emptied. Nor into a search's results, which are no
  // folder: «Subir» there would send to the root.
  const ownTable = view === TRASH_VIEW || view === SHARES_VIEW;
  $("#upload-btn").classList.toggle(
    "hidden",
    view.startsWith("label") ||
      view.startsWith(MUSIC_FOLDER) ||
      view.startsWith(MUSIC_ALBUM) ||
      view.startsWith(MUSIC_ARTIST) ||
      view.startsWith(MUSIC_GENRE) ||
      view.startsWith(SEARCH) ||
      ownTable,
  );
  const emptyTrash = $("#empty-trash-btn") as HTMLButtonElement;
  emptyTrash.classList.toggle("hidden", view !== TRASH_VIEW);
  emptyTrash.disabled = trash.busy || !state.listing?.trash?.items.length;
  renderTrashButtons();
  // The bar under the toolbar, with what only some views have.
  const viewbar = $("#viewbar");
  const anyShown = [...viewbar.querySelectorAll<HTMLElement>(":scope > :is(button, .segmented)")].some(
    (element) => !element.classList.contains("hidden"),
  );
  viewbar.classList.toggle("hidden", !anyShown && !$("#viewbar-text").textContent);
  // Inicio: its cards, loading or not (their own grey shapes); without a
  // session, how to start, as any view.
  const home = view === HOME.virtual && !signedOutShown(0);
  const special = moments || showMap || home;
  const filter = normalize(state.filter.trim());
  const shown = labelFolders().filter((f) => !filter || normalize(f.name).includes(filter));
  // Loading, or nothing to show: the table's place says so (its loading
  // and empty states), without the table.
  const statesOnly = (moments || showMap) && (!state.listing || shown.length === 0);
  $("#table-wrap").classList.toggle("hidden", special && !statesOnly);
  document.querySelector(".file-table")?.classList.toggle("hidden", special);
  $("#cards").classList.toggle("hidden", !moments || statesOnly);
  $("#map-wrap").classList.toggle("hidden", !showMap || statesOnly);
  // A place's card doesn't wait, open, for the map to come back.
  if (!showMap || statesOnly) closePlaceCard();
  $("#home").classList.toggle("hidden", !home);
  if (moments && !statesOnly) renderCards();
  if (showMap && !statesOnly) renderMap();
  if (home) renderHome();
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

// ---------- Inicio ----------
//
// The account at a glance (from PR #4, by the CLI's author): its space, its
// folders of the most O2 allows (FOL-1035: the trash's count until it's
// emptied), the trash, the files added last and what takes the space. A
// card opens what it tells of; until its data comes, grey shapes stand in
// its place.

const homeState = {
  /** The space, as `get_quota` said it last (Espacio and Papelera):
   * undefined until it does; null if it couldn't. */
  quota: undefined as StorageSpace | null | undefined,
  /** What `du` said of the folders: undefined until it does; null if it
   * couldn't (`foldersError`). */
  folders: undefined as FolderLimit | null | undefined,
  foldersError: "",
  foldersSeq: 0,
  /** What `du` said of each top-level folder's size: undefined until it
   * does; null if it couldn't (`sizesError`). */
  sizes: undefined as FolderUsage | null | undefined,
  sizesError: "",
  sizesSeq: 0,
};

/** Each kind's name and icon. */
const HOME_KINDS: Record<HomeKind, [string, IconName]> = {
  photos: ["Fotos", "image"],
  videos: ["Vídeos", "film"],
  music: ["Música", "music"],
  documents: ["Documentos", "file-text"],
};

/** Where a kind's files are seen: Música, Documentos; photos and videos,
 * Cámara, where the root gathers them (if it does). */
function homeKindStack(kind: HomeKind): Crumb[] | null {
  if (kind === "music") return [ROOT, MUSIC];
  if (kind === "documents") return [ROOT, DOCUMENTS];
  return state.settings.group_camera ? [ROOT, CAMERA] : null;
}

/** Ask how many folders the account has (`du`), for Inicio's card. */
async function refreshHomeFolders() {
  const seq = ++homeState.foldersSeq;
  try {
    const folders = await invoke<FolderLimit | null>("home_folders");
    if (seq !== homeState.foldersSeq) return;
    homeState.folders = folders;
    homeState.foldersError = "";
  } catch (error) {
    if (seq !== homeState.foldersSeq) return;
    homeState.folders = null;
    homeState.foldersError = String(error);
  }
  if (currentCrumb().virtual === HOME.virtual) renderHome();
}

/** Ask `du` for what each top-level folder holds, for Inicio's panel. */
async function refreshHomeSizes() {
  const seq = ++homeState.sizesSeq;
  try {
    const sizes = await invoke<FolderUsage>("home_du");
    if (seq !== homeState.sizesSeq) return;
    homeState.sizes = sizes;
    homeState.sizesError = "";
  } catch (error) {
    if (seq !== homeState.sizesSeq) return;
    homeState.sizes = null;
    homeState.sizesError = String(error);
  }
  if (currentCrumb().virtual === HOME.virtual) renderHome();
}

function renderHome() {
  const overview = state.listing?.home ?? null;
  // Its files are on their way: grey shapes in their place.
  const waiting = !overview && state.loading;
  $("#home").setAttribute("aria-busy", String(state.loading));
  // Reloading what's on show: the list's line.
  $("#home-refresh").classList.toggle("hidden", !(state.loading && overview));
  renderHomeCards();
  renderHomeRecent(overview, waiting);
  renderHomeKinds(overview, waiting);
  renderHomeSizes();
}

/** A card's value, note and bar (in percent; none: no bar). Without a
 * value yet, its grey shapes. */
function setHomeCard(id: string, value: string | null, note = "", meter: number | null = null, full = false) {
  const card = $(`#home-${id}`);
  card.classList.toggle("is-loading", value == null);
  setText($(`#home-${id}-value`), value ?? "");
  setText($(`#home-${id}-note`), note);
  const bar = card.querySelector<HTMLElement>(".home-card-meter");
  if (!bar) return;
  bar.classList.toggle("hidden", meter == null);
  bar.classList.toggle("is-full", full);
  bar.querySelector<HTMLElement>(".progress-fill")!.style.width = `${Math.min(100, Math.max(0, meter ?? 0))}%`;
}

function renderHomeCards() {
  const count = (value: number) => value.toLocaleString("es-ES");
  const quota = homeState.quota;
  const limited = !!quota && !quota.nolimit && quota.quota > 0;
  const percent = quota && limited ? (quota.used / quota.quota) * 100 : null;
  setHomeCard(
    "space",
    quota === undefined ? null : quota ? formatSize(quota.used) : "—",
    !quota
      ? quota === null
        ? "No se ha podido leer."
        : ""
      : limited
        ? `de ${formatSize(quota.quota)} · ${Math.round(percent!)} % usado`
        : "Sin límite de espacio",
    percent,
  );

  const folders = homeState.folders;
  setHomeCard(
    "folders",
    folders === undefined ? null : folders ? `${count(folders.used)} de ${count(folders.max)}` : "—",
    !folders
      ? folders === null
        ? "No se han podido contar."
        : ""
      : folders.trash == null
        ? "Sin las de la papelera, que no se ha podido leer"
        : folders.trash > 0
          ? `${count(folders.trash)} en la papelera: cuentan hasta vaciarla`
          : `${serviceShort()} no deja pasar de ${count(folders.max)}`,
    folders ? (folders.used / folders.max) * 100 : null,
    // Near the limit: a folder upload may not fit.
    !!folders && folders.used >= folders.max * 0.9,
  );
  $("#home-folders").title = [
    `Abrir ${serviceName()}`,
    folders?.at_least ? "Puede haber alguna más: las carpetas de la papelera cuentan con las que tengan dentro." : "",
    homeState.foldersError,
  ]
    .filter(Boolean)
    .join("\n");

  const items = trashCount;
  const trashed = quota?.softdeleted ?? 0;
  // The space couldn't be read: Papelera says what its count does or,
  // without that either, that it couldn't.
  const unread = quota === null && items == null;
  const known = quota !== undefined && !unread;
  setHomeCard(
    "trash",
    known ? (trashed ? formatSize(trashed) : items ? plural(items, "elemento", "elementos") : "Vacía") : unread ? "—" : null,
    known
      ? trashed && items
        ? plural(items, "elemento", "elementos")
        : trashed || items
          ? ""
          : "Nada que vaciar"
      : unread
        ? "No se ha podido leer."
        : "",
  );
}

/** When a file was added: «hace 3 h» the last week, then its day. */
function formatAdded(value: string | number | null): string {
  const time = timeOf(value);
  if (time == null) return "";
  if (Date.now() - time < 7 * 86_400_000) return formatAgo(time);
  const date = new Date(time);
  const sameYear = date.getFullYear() === new Date().getFullYear();
  return date.toLocaleDateString("es-ES", { day: "numeric", month: "short", year: sameYear ? undefined : "numeric" });
}

/** Grey rows where a list's rows will be. */
function homeSkeletons(count: number): HTMLLIElement[] {
  return Array.from({ length: count }, (_, index) => {
    const item = document.createElement("li");
    item.className = "home-row is-skeleton";
    item.setAttribute("aria-hidden", "true");
    const glyph = document.createElement("span");
    glyph.className = "skeleton skeleton-icon";
    const line = document.createElement("span");
    line.className = "skeleton";
    line.style.width = `${[62, 45, 70, 52, 38][index % 5]}%`;
    item.append(glyph, line);
    return item;
  });
}

function renderHomeRecent(overview: HomeOverview | null, waiting: boolean) {
  const files = overview?.recent ?? [];
  $("#home-recent").replaceChildren(...(waiting ? homeSkeletons(5) : files.map(homeFileRow)));
  $("#home-recent-all").classList.toggle("hidden", !files.length);
  const empty = !waiting && !files.length;
  $("#home-recent-empty").classList.toggle("hidden", !empty);
  if (!empty) return;
  // Nothing yet: what to do; the account not read: say so (its error is
  // in the warnings above).
  setText(
    $("#home-recent-empty-text"),
    overview ? `Todavía no hay archivos en ${serviceName()}. Lo que subas aparecerá aquí.` : "No se ha podido leer la cuenta.",
  );
  $("#home-upload").classList.toggle("hidden", !overview);
}

/** A file added last: its folder opens with it chosen. */
function homeFileRow(file: LogicalFile): HTMLLIElement {
  const item = document.createElement("li");
  const button = document.createElement("button");
  button.type = "button";
  button.className = "home-row";
  const [glyphName, kind] = fileKind(file.name);
  const glyph = document.createElement("span");
  glyph.className = "row-icon";
  glyph.appendChild(icon(glyphName));
  if (previewable(file)) {
    const id = file.normal_id!;
    void fileThumbnail(id).then((thumbnail) => showRowThumbnail(glyph, thumbnail, id));
  }
  const text = document.createElement("span");
  text.className = "home-row-text";
  const name = document.createElement("span");
  name.className = "home-row-name";
  name.textContent = file.name;
  const folder = file.folder_path ?? "/";
  const meta = document.createElement("span");
  meta.className = "home-row-meta";
  meta.textContent = [folder === "/" ? serviceName() : lastSegment(folder), formatAdded(file.added)].filter(Boolean).join(" · ");
  const spoken = document.createElement("span");
  spoken.className = "sr-only";
  spoken.textContent = `, ${kind}`;
  text.append(name, spoken, meta);
  const size = document.createElement("span");
  size.className = "home-row-size";
  size.textContent = formatSize(file.size);
  button.append(glyph, text, size);
  button.title = `Mostrar en ${folder === "/" ? serviceName() : folder.replace(/^\//, "")}`;
  button.addEventListener("click", () => showInFolder(file));
  item.appendChild(button);
  return item;
}

function renderHomeKinds(overview: HomeOverview | null, waiting: boolean) {
  const kinds = overview?.kinds ?? [];
  const total = kinds.reduce((sum, kind) => sum + kind.bytes, 0);
  $("#home-kinds").replaceChildren(...(waiting ? homeSkeletons(4) : kinds.map((kind) => homeKindRow(kind, total))));
  const empty = $("#home-kinds-empty");
  empty.classList.toggle("hidden", waiting || kinds.length > 0);
  setText(empty, overview ? "Nada todavía." : "");
}

/** A kind's space, with a bar of its share; its view opens from it. */
function homeKindRow(kind: HomeOverview["kinds"][number], total: number): HTMLLIElement {
  const item = document.createElement("li");
  const [label, glyphName] = HOME_KINDS[kind.kind];
  const stack = homeKindStack(kind.kind);
  const row = document.createElement(stack ? "button" : "div");
  row.className = "home-row home-kind";
  const glyph = document.createElement("span");
  glyph.className = "row-icon";
  glyph.appendChild(icon(glyphName));
  const text = document.createElement("span");
  text.className = "home-row-text";
  const name = document.createElement("span");
  name.className = "home-row-name";
  name.textContent = label;
  const meta = document.createElement("span");
  meta.className = "home-row-meta";
  meta.textContent = plural(kind.files, "archivo", "archivos");
  text.append(name, meta);
  const size = document.createElement("span");
  size.className = "home-row-size";
  size.textContent = formatSize(kind.bytes);
  // Its share of what the account's files take (in words: the size).
  const bar = document.createElement("span");
  bar.className = "progress home-kind-bar";
  bar.setAttribute("aria-hidden", "true");
  const fill = document.createElement("span");
  fill.className = "progress-fill";
  fill.style.width = `${total ? Math.max(1, (kind.bytes / total) * 100) : 0}%`;
  bar.appendChild(fill);
  row.append(glyph, text, size, bar);
  if (stack && row instanceof HTMLButtonElement) {
    row.type = "button";
    row.title = `Abrir ${stack[stack.length - 1].name}`;
    row.addEventListener("click", () => navigate(stack));
  }
  item.appendChild(row);
  return item;
}
/** What each top-level folder holds, from `du` (`home_du`), biggest first:
 * its size, its files and subfolders, and its share of the account. */
function renderHomeSizes() {
  const usage = homeState.sizes;
  const rows = usage?.rows ?? [];
  const loading = usage === undefined;
  $("#home-sizes").replaceChildren(...(loading ? homeSkeletons(4) : rows.map((row) => homeSizeRow(row, usage!))));
  const empty = $("#home-sizes-empty");
  const message =
    usage === null
      ? "No se han podido leer los tamaños de las carpetas."
      : usage && !rows.length
        ? "No hay carpetas."
        : "";
  empty.classList.toggle("hidden", loading || !message);
  setText(empty, message);
  empty.title = homeState.sizesError;
}

function homeSizeRow(folder: FolderSize, usage: FolderUsage): HTMLLIElement {
  const item = document.createElement("li");
  const button = document.createElement("button");
  button.type = "button";
  button.className = "home-row home-size-row";
  button.title = `Abrir ${folder.path}`;
  const glyph = document.createElement("span");
  glyph.className = "row-icon";
  glyph.appendChild(icon("folder"));
  const text = document.createElement("span");
  text.className = "home-row-text";
  const name = document.createElement("span");
  name.className = "home-row-name";
  name.textContent = folder.name;
  const meta = document.createElement("span");
  meta.className = "home-row-meta";
  meta.textContent = [
    plural(folder.files, "archivo", "archivos"),
    folder.folders ? plural(folder.folders, "subcarpeta", "subcarpetas") : "",
  ]
    .filter(Boolean)
    .join(" · ");
  text.append(name, meta);
  const size = document.createElement("span");
  size.className = "home-row-size";
  size.textContent = formatSize(folder.size);
  const bar = document.createElement("span");
  bar.className = "progress home-kind-bar";
  bar.setAttribute("aria-hidden", "true");
  const fill = document.createElement("span");
  fill.className = "progress-fill";
  const total = usage.bytes || usage.rows.reduce((sum, row) => sum + row.size, 0);
  fill.style.width = `${total ? Math.max(folder.size ? 1 : 0, (folder.size / total) * 100) : 0}%`;
  bar.appendChild(fill);
  button.append(glyph, text, size, bar);
  button.addEventListener("click", () => navigate(stackForPath(folder.path, folder.id)));
  item.appendChild(button);
  return item;
}

// The map of places (from danielperez9430's PR #4, on main's markers):
// places close together on screen are one marker, with the cover of the one
// with most photos and the photos of all; a place opens a card with «Ver
// fotos» and «Ver como pase»; «Ver todos» brings every place back in view.

/** A marker's size (--ui-map-marker-size, components/map-marker.css). */
const PLACE_MARKER_PX = 44;
/** Places this close on screen (px) are one marker. */
const PLACE_CLUSTER_PX = 54;
/** A place's card (--ui-place-card-width, patterns/places.css). */
const PLACE_CARD_PX = 264;

/** The places on the map now: grouped again at each zoom. */
let mapPlaces: VirtualFolder[] = [];
/** What the markers show (the zoom and its groups): drawn again only when
 * it changes, so a card stays open while the window does other things. */
let drawnPlaces = "";
/** The card open over the map, and the place whose marker it came from. */
let placeCard: { popup: L.Popup; lead: string } | null = null;

const latLngOf = (place: VirtualFolder) => L.latLng(place.location!.lat, place.location!.lon);

function renderMap() {
  if (!map) {
    map = L.map("map", { worldCopyJump: true, keyboard: true });
    L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", {
      maxZoom: 19,
      // Darkened in the dark theme (patterns/places.css): OpenStreetMap's are
      // made for a light page.
      className: "map-tiles",
      // Plain text: a link would load the site in the app's own window.
      attribution: "© colaboradores de OpenStreetMap",
    }).addTo(map);
    map.attributionControl.setPrefix(false);
    markers = L.layerGroup().addTo(map);
    map.on("zoomend", drawPlaces);
    map.on("popupclose", (event: L.PopupEvent) => {
      if (placeCard?.popup === event.popup) placeCard = null;
    });
    addFitAllControl(map);
    // Actividad docked or closed changes the map's width, not the window's
    // (which is all Leaflet follows by itself).
    const box = $("#map");
    new ResizeObserver(() => {
      if (box.offsetWidth > 0) map?.invalidateSize();
    }).observe(box);
  }
  // The container was hidden: Leaflet measures it again.
  map.invalidateSize();
  const filter = normalize(state.filter.trim());
  mapPlaces = labelFolders().filter((f) => f.location && (!filter || normalize(f.name).includes(filter)));
  // The map needs a view before its markers get their elements. It is
  // fitted to the places only when they change, so a pan or zoom stays.
  const placesKey = mapPlaces.map((f) => f.key).join(",");
  if (placesKey !== fittedPlaces || !mapHasView) {
    fitAllPlaces(false);
    fittedPlaces = placesKey;
    mapHasView = true;
  }
  drawPlaces();
}

/** Every place in view, or Spain without any. */
function fitAllPlaces(animate: boolean) {
  if (!map) return;
  const points = mapPlaces.map(latLngOf);
  if (points.length) map.fitBounds(L.latLngBounds(points), { padding: [40, 40], maxZoom: 12, animate });
  else map.setView([40.4, -3.7], 5, { animate });
}

/** «Ver todos», over the map: every place in view again after moving around. */
function addFitAllControl(on: L.Map) {
  const FitAll = L.Control.extend({
    onAdd() {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "secondary-btn map-fit-all";
      button.title = "Ver todos los lugares en el mapa";
      button.append(icon("scan"), "Ver todos");
      L.DomEvent.disableClickPropagation(button);
      button.addEventListener("click", () => fitAllPlaces(!reducedMotion()));
      return button;
    },
  });
  new FitAll({ position: "topright" }).addTo(on);
}

/** The places as they look at this zoom: the one with most photos first,
 * and those near it on screen with it. */
function placeClusters(on: L.Map): VirtualFolder[][] {
  const zoom = on.getZoom();
  const clusters: { at: L.Point; places: VirtualFolder[] }[] = [];
  for (const place of [...mapPlaces].sort((a, b) => b.files - a.files)) {
    const at = on.project(latLngOf(place), zoom);
    const near = clusters.find((cluster) => cluster.at.distanceTo(at) < PLACE_CLUSTER_PX);
    if (near) near.places.push(place);
    else clusters.push({ at, places: [place] });
  }
  return clusters.map((cluster) => cluster.places);
}

/** How close the map must come for a group's places to come apart, or
 * null if they never do (the same spot, or almost). */
function groupZoom(on: L.Map, places: VirtualFolder[]): number | null {
  const max = on.getMaxZoom();
  const lead = on.project(latLngOf(places[0]), max);
  if (places.every((place) => on.project(latLngOf(place), max).distanceTo(lead) < PLACE_CLUSTER_PX)) return null;
  const bounds = L.latLngBounds(places.map(latLngOf));
  const room = L.point(PLACE_CLUSTER_PX * 2, PLACE_CLUSTER_PX * 2);
  return Math.max(on.getZoom() + 1, Math.min(on.getBoundsZoom(bounds, false, room), max));
}

/** The markers: each place, or places together, with its cover. */
function drawPlaces() {
  if (!map || !markers) return;
  const clusters = placeClusters(map);
  const key = JSON.stringify([
    map.getZoom(),
    clusters.map((places) => places.map((place) => [place.key, place.name, place.files, place.thumbnail ?? ""])),
  ]);
  if (key === drawnPlaces && markers.getLayers().length) return;
  drawnPlaces = key;
  // A marker with the focus (a group just opened by the keyboard) comes
  // back as the marker of its place at this zoom.
  const focused = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("#map .place-marker");
  const keep = focused?.dataset.places?.split(" ")[0];
  markers.clearLayers();
  for (const places of clusters) markers.addLayer(placeMarker(map, places));
  if (keep) placeMarkerOf(keep)?.focus({ preventScroll: true });
}

function placeMarker(on: L.Map, places: VirtualFolder[]): L.Marker {
  const lead = places[0];
  const files = places.reduce((sum, place) => sum + place.files, 0);
  const group = places.length > 1;
  const photos = plural(files, "foto", "fotos");
  const label = group ? `${places.length} lugares cerca de ${lead.name}: ${photos}` : `${lead.name}: ${photos}`;
  const zoom = group ? groupZoom(on, places) : null;
  // Its cover, round (the pin under it, if there's none or it doesn't
  // load), and how many photos.
  const pin = document.createElement("span");
  pin.className = "place-marker__pin";
  const cover = document.createElement("span");
  cover.className = "place-marker__cover";
  cover.append(icon("map-pin"));
  if (lead.thumbnail) {
    const image = new Image();
    image.alt = "";
    image.decoding = "async";
    image.referrerPolicy = "no-referrer";
    image.onerror = () => image.remove();
    image.src = lead.thumbnail;
    cover.append(image);
  }
  const count = document.createElement("span");
  count.className = "place-marker__count";
  count.textContent = files > 999 ? "999+" : String(files);
  pin.append(cover, count);
  const markerIcon = L.divIcon({
    className: group ? "place-marker is-group" : "place-marker",
    html: pin,
    iconSize: [PLACE_MARKER_PX, PLACE_MARKER_PX],
    iconAnchor: [PLACE_MARKER_PX / 2, PLACE_MARKER_PX / 2],
  });
  const marker = L.marker(latLngOf(lead), { icon: markerIcon, keyboard: true, riseOnHover: true });
  const open = () => {
    if (!group) openPlaceCard(lead);
    else if (zoom == null) openPlaceList(places);
    else zoomTo(places, zoom);
  };
  marker.on("click", open);
  marker.on("keypress", (event: L.LeafletKeyboardEvent) => {
    if (event.originalEvent.key !== "Enter" && event.originalEvent.key !== " ") return;
    event.originalEvent.preventDefault();
    open();
  });
  // Names come from O2: as text, never as HTML.
  const tip = document.createElement("span");
  tip.textContent = label;
  marker.bindTooltip(tip, { direction: "top", offset: [0, -PLACE_MARKER_PX / 2] });
  marker.on("add", () => {
    // Leaflet's marker is a focusable element: a button, named by its place.
    const element = marker.getElement();
    if (!element) return;
    element.dataset.places = places.map((place) => place.key).join(" ");
    element.setAttribute("role", "button");
    element.setAttribute("aria-label", zoom == null ? label : `Acercar a ${label}`);
    if (zoom == null) element.setAttribute("aria-haspopup", "dialog");
  });
  return marker;
}

function placeMarkerOf(key: string): HTMLElement | null {
  return document.querySelector<HTMLElement>(`#map .place-marker[data-places~="${CSS.escape(key)}"]`);
}

/** A group's places, closer: they come apart. */
function zoomTo(places: VirtualFolder[], zoom: number) {
  if (!map) return;
  const bounds = L.latLngBounds(places.map(latLngOf));
  const options = { padding: L.point(PLACE_CLUSTER_PX, PLACE_CLUSTER_PX), maxZoom: zoom };
  if (reducedMotion()) map.fitBounds(bounds, { ...options, animate: false });
  else map.flyToBounds(bounds, { ...options, duration: 0.5 });
}

/** A place's card: its cover, its name and photos, and what to do with them. */
function openPlaceCard(place: VirtualFolder) {
  const card = document.createElement("div");
  card.className = "place-card";
  if (place.thumbnail) {
    const cover = new Image();
    cover.className = "place-card__cover";
    cover.alt = "";
    cover.referrerPolicy = "no-referrer";
    cover.onerror = () => cover.remove();
    cover.src = place.thumbnail;
    card.append(cover);
  }
  const name = document.createElement("strong");
  name.className = "place-card__name";
  name.textContent = place.name;
  const count = document.createElement("span");
  count.className = "place-card__count";
  count.textContent = plural(place.files, "foto", "fotos");
  const actions = document.createElement("div");
  actions.className = "place-card__actions";
  const see = document.createElement("button");
  see.type = "button";
  see.className = "primary-btn";
  see.textContent = "Ver fotos";
  see.addEventListener("click", () => {
    closePlaceCard();
    openVirtualFolder(place);
  });
  const show = document.createElement("button");
  show.type = "button";
  show.className = "secondary-btn";
  show.title = "Pase de fotos con música";
  show.append(icon("images"), "Ver como pase");
  show.addEventListener("click", () => {
    // The slideshow gives the focus back to the marker when it closes.
    closePlaceCard(true);
    void openSlideshow({ id: labelIdOf(place), name: place.name });
  });
  actions.append(see, show);
  card.append(name, count, actions);
  showPlaceCard(card, place.name, latLngOf(place), place.key);
  see.focus({ preventScroll: true });
}

/** Places in the same spot: each, to open its card. */
function openPlaceList(places: VirtualFolder[]) {
  const card = document.createElement("div");
  card.className = "place-card is-list";
  const title = `${places.length} lugares aquí`;
  const name = document.createElement("strong");
  name.className = "place-card__name";
  name.textContent = title;
  const list = document.createElement("ul");
  list.className = "place-card__list";
  for (const place of places) {
    const item = document.createElement("li");
    const button = document.createElement("button");
    button.type = "button";
    button.className = "place-card__item";
    const placeName = document.createElement("span");
    placeName.className = "place-card__item-name";
    placeName.textContent = place.name;
    const placeCount = document.createElement("span");
    placeCount.className = "place-card__count";
    placeCount.textContent = plural(place.files, "foto", "fotos");
    button.append(placeName, placeCount);
    button.addEventListener("click", () => openPlaceCard(place));
    item.append(button);
    list.append(item);
  }
  card.append(name, list);
  showPlaceCard(card, title, latLngOf(places[0]), places[0].key);
  list.querySelector("button")?.focus({ preventScroll: true });
}

/** `content` over the map, above the marker of `lead`, with a way to close
 * it (its button, Esc, or a click on the map). */
function showPlaceCard(content: HTMLElement, name: string, at: L.LatLng, lead: string) {
  if (!map) return;
  content.setAttribute("role", "dialog");
  content.setAttribute("aria-label", name);
  const close = document.createElement("button");
  close.type = "button";
  close.className = "icon-btn place-card__close";
  close.title = "Cerrar (Esc)";
  close.setAttribute("aria-label", "Cerrar");
  close.append(icon("x"));
  close.addEventListener("click", () => closePlaceCard(true));
  content.append(close);
  content.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    closePlaceCard(true);
  });
  const popup = L.popup({
    className: "place-card-popup",
    closeButton: false,
    minWidth: PLACE_CARD_PX,
    maxWidth: PLACE_CARD_PX,
    offset: [0, -PLACE_MARKER_PX / 2],
    autoPanPadding: [PLACE_CLUSTER_PX, PLACE_CLUSTER_PX],
  })
    .setLatLng(at)
    .setContent(content);
  // Set first: the card it replaces, if any, closes as this one opens.
  placeCard = { popup, lead };
  popup.openOn(map);
}

/** Close the card; `refocus`, the focus back to its marker. */
function closePlaceCard(refocus = false) {
  const card = placeCard;
  if (!card) return;
  placeCard = null;
  map?.closePopup(card.popup);
  if (refocus) (placeMarkerOf(card.lead) ?? $("#map")).focus({ preventScroll: true });
}

function setPlacesView(view: "list" | "map") {
  placesView = view;
  saveChoice(PLACES_VIEW_STORAGE, view);
  renderLabelViews();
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

/** The slideshow of the label open, or of `label` (a place on the map). */
async function openSlideshow(label?: { id: string; name: string }) {
  if (slideshow.opening) return;
  const crumb = currentCrumb();
  const id = label?.id ?? crumb.virtual?.replace(/^label:/, "");
  if (!id) return;
  const button = $("#slideshow-btn") as HTMLButtonElement;
  slideshow.opening = true;
  button.disabled = true;
  let slides: Slide[];
  try {
    slides = await invoke<Slide[]>("label_slides", { id });
  } catch (error) {
    reportError(error);
    return;
  } finally {
    slideshow.opening = false;
    button.disabled = false;
  }
  // Somewhere else meanwhile: not opened over it.
  if (currentCrumb() !== crumb) return;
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
  $("#slideshow-title").textContent = label?.name ?? (crumb.name.split(" · ")[0] || "Pase de fotos");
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
  button.replaceChildren(icon(playing ? "pause" : "play", "md"));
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
  button.replaceChildren(icon(muted ? "volume-x" : "volume-2", "md"));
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
//
// What plays: a list (every song, one of Música's albums or folders, or the
// songs of a folder view), in its own order or shuffled, and «A
// continuación», the songs added to play next: they go before the rest of
// the list, in their order, and stay when other music is chosen (as other
// players' queues). Repeat: no (the list ends back at its first song,
// paused), the list, or the song playing. Two audio elements: the one that
// plays (#player-audio) and the next song, loaded ahead in the last 30
// seconds (#player-audio-next); when it is that one's turn they swap. What
// plays and by where is kept (localStorage) and shown paused at the next
// start; the volume, shuffle and repeat are kept for every account. What
// it decides is in `player.ts`.

/** Every song, as the CLI lists them (by name). */
let allTracks: Track[] = [];
/** The list it goes through, in the source's own order. */
let naturalTracks: Track[] = [];
/** The list, in the order it plays: the source's, or shuffled. */
let tracks: Track[] = [];

/** Where the player's songs come from: every song, one of Música's
 * folders, albums, artists or genres, or the songs of a folder view (by ID,
 * in its order). */
type TrackSource = SavedSource;
let trackSource: TrackSource = { kind: "all" };
/** How «A continuación» names it: «Música», «el álbum «Mareas»». */
let trackSourceName = "";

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
  if (source.kind === "music-artist") {
    // As the artist lists them: by album (none last), track and name.
    const field = (text: string | null | undefined) => (text ?? "").toLowerCase();
    const byAlbum = (a: Track, b: Track) => {
      const [aa, bb] = [field(a.album), field(b.album)];
      return Number(!aa) - Number(!bb) || (aa < bb ? -1 : aa > bb ? 1 : 0);
    };
    return allTracks
      .filter((t) => field(t.artist) === source.artist)
      .sort(
        (a, b) =>
          byAlbum(a, b) ||
          (a.track ?? Infinity) - (b.track ?? Infinity) ||
          (field(a.name) < field(b.name) ? -1 : field(a.name) > field(b.name) ? 1 : 0),
      );
  }
  if (source.kind === "music-genre") {
    // As the genre lists them: by artist (none last), album, track and name.
    const field = (text: string | null | undefined) => (text ?? "").toLowerCase();
    const optional = (a: string, b: string) => Number(!a) - Number(!b) || (a < b ? -1 : a > b ? 1 : 0);
    return allTracks
      .filter((t) => field(t.genre) === source.genre)
      .sort(
        (a, b) =>
          optional(field(a.artist), field(b.artist)) ||
          optional(field(a.album), field(b.album)) ||
          (a.track ?? Infinity) - (b.track ?? Infinity) ||
          (field(a.name) < field(b.name) ? -1 : field(a.name) > field(b.name) ? 1 : 0),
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
  if (view.startsWith(MUSIC_ARTIST)) return { kind: "music-artist", artist: view.slice(MUSIC_ARTIST.length) };
  if (view.startsWith(MUSIC_GENRE)) return { kind: "music-genre", genre: view.slice(MUSIC_GENRE.length) };
  if (inMusic()) return { kind: "all" };
  const ids = visibleEntries().flatMap((entry) =>
    entry.kind === "file" && isAudio(entry.file) && entry.file.normal_id !== null
      ? [entry.file.normal_id]
      : [],
  );
  return { kind: "ids", ids };
}

/** How «A continuación» names a list: «Música», «el álbum «Mareas»», «la
 * carpeta «Norte»», or the folder view's name. */
function sourceName(source: TrackSource, found: Track[]): string {
  if (source.kind === "all") return "Música";
  if (source.kind === "music-album") return `el álbum «${found[0]?.album ?? "Sin álbum"}»`;
  if (source.kind === "music-folder") return `la carpeta «${source.folder === "/" ? serviceName() : lastSegment(source.folder)}»`;
  if (source.kind === "music-artist") return `el artista «${found[0]?.artist ?? "Sin artista"}»`;
  if (source.kind === "music-genre") return `el género «${found[0]?.genre ?? "Sin género"}»`;
  return `«${currentCrumb().name}»`;
}

/** Play a whole source from its first song (a folder or album's ▶), or
 * from a song chosen at random with shuffle on. */
async function playSource(source: TrackSource) {
  // What plays now stays as it is until this is known to have a song.
  const found = await tracksOf(source);
  if (!found.length) return;
  startList(source, found, null);
}

/** The list's song that played last (an index of `tracks`; -1 for none
 * yet); a song of the queue may be playing after it. */
let trackIndex = -1;
/** The song in the player, the list's or the queue's; null when closed. */
let currentTrack: Track | null = null;
/** It came from «A continuación». */
let currentFromQueue = false;
/** «A continuación»: the songs added to play next, in order. A key each,
 * as one song can be added twice. */
let upNext: { key: number; track: Track }[] = [];
let upNextKey = 0;
/** The song whose link was asked for again (once per song, until it
 * plays), in case it had expired. */
let retriedTrackId: number | null = null;
/** How many songs have failed one after another, none playing in between
 * (`afterFailure`). */
let failedInARow = 0;
/** Each song put in the player (or started over) has its number: `ended`
 * and errors move on once per number, never twice. */
let playToken = 0;
let advancedToken = -1;
/** A song whose loading ahead failed: not tried ahead again (it is tried
 * when its turn comes, with the links asked for again if need be). */
let preloadFailedId: number | null = null;
/** It should be playing: what to do with a song whose link is asked for
 * again (one shown paused at the start stays paused). */
let playIntent = false;
/** ListenBrainz: what has been sent for the song playing (`playToken`). */
let listenPlay: ListenPlayState | null = null;
/** What each song's headers said, by service and file ID; null when it
 * couldn't be read (not asked again in this window). */
const qualityCache = new Map<string, TrackQuality | null>();
let qualityRequest = 0;

/** The player's settings (volume, muted, shuffle, repeat), for every account. */
const PLAYER_PREFS_STORAGE = "o2cloud.player";
/** What was playing and by where, for the account it was in. */
const PLAYBACK_STORAGE = "o2cloud.playback";
let playerPrefs: PlayerPrefs = (() => {
  try {
    return parsePrefs(localStorage.getItem(PLAYER_PREFS_STORAGE));
  } catch {
    return parsePrefs(null);
  }
})();

function savePlayerPrefs() {
  saveChoice(PLAYER_PREFS_STORAGE, JSON.stringify(playerPrefs));
}

function inMusic(): boolean {
  // All the songs, or one of Música's folders, albums, artists or genres.
  return currentCrumb().virtual?.startsWith("media:music") ?? false;
}

/** The folder of Música open now (`/a/b`), or null for all the songs. */
function musicFolder(): string | null {
  const view = currentCrumb().virtual ?? "";
  return view.startsWith(MUSIC_FOLDER) ? view.slice(MUSIC_FOLDER.length) : null;
}

/** The audio element that plays (the other loads the next song ahead). */
function playerAudio(): HTMLAudioElement {
  return $("#player-audio") as HTMLAudioElement;
}

function spareAudio(): HTMLAudioElement {
  return $("#player-audio-next") as HTMLAudioElement;
}

/** An audio element with nothing in it. */
function emptyAudio(audio: HTMLAudioElement) {
  audio.pause();
  delete audio.dataset.track;
  if (audio.getAttribute("src")) {
    audio.removeAttribute("src");
    audio.load();
  }
}

/** A song in the player: there is one, and it shows. */
function playerHasSong(): boolean {
  return !!currentTrack && !!playerAudio().getAttribute("src") && !$("#player").classList.contains("hidden");
}

function formatTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "0:00";
  const s = Math.floor(seconds);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rest = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${rest}` : `${m}:${rest}`;
}

/** Ask for every song again (their links, fresh): the player's list, queue
 * and song take the fresh links, and the list the songs uploaded since.
 * False if they couldn't be fetched (as it has said). */
async function fetchTracks(): Promise<boolean> {
  try {
    allTracks = await invoke<Track[]>("music_tracks");
  } catch (error) {
    reportError(error);
    return false;
  }
  relist();
  return true;
}

/** The player's songs, after they were asked for again: the list in the
 * order it had (shuffled or not) without the songs gone and with the new
 * ones last, and the fresh links everywhere. */
function relist() {
  const byId = new Map(allTracks.map((t) => [t.id, t]));
  const fresh = (t: Track) => byId.get(t.id) ?? t;
  const last = tracks[trackIndex]?.id;
  naturalTracks = tracksFor(trackSource);
  const listed = new Map(naturalTracks.map((t) => [t.id, t]));
  tracks = mergeOrder(
    tracks.map((t) => t.id),
    naturalTracks.map((t) => t.id),
  ).map((id) => listed.get(id)!);
  trackIndex = last == null ? -1 : tracks.findIndex((t) => t.id === last);
  upNext = upNext.map((item) => ({ ...item, track: fresh(item.track) }));
  if (currentTrack) currentTrack = fresh(currentTrack);
}

/** Ask for every song again and give `source`'s: none if they couldn't be
 * fetched or it has none, as it says. What the player goes through is the
 * caller's to change. */
async function loadTracks(source: TrackSource): Promise<Track[]> {
  if (!(await fetchTracks())) return [];
  const found = tracksFor(source);
  if (!found.length) {
    toast(
      source.kind === "ids"
        ? `${serviceShort()} no trata estas canciones como música (por ejemplo .flac u .ogg), así que no se pueden escuchar aquí. Descárgalas para oírlas.`
        : "No hay música que reproducir.",
      "info",
      8000,
    );
  }
  return found;
}

/** `source`'s songs: those known, or asked for if there are none (or not
 * all of a folder view's). */
async function tracksOf(source: TrackSource): Promise<Track[]> {
  const found = tracksFor(source);
  const whole = source.kind === "ids" ? found.length === source.ids.length : found.length > 0;
  return whole ? found : loadTracks(source);
}

/** Play `file` (a row of Música), or the selection, or from the first
 * (from one chosen at random with shuffle on). */
async function playFile(file?: LogicalFile) {
  // It plays through what's on screen: one folder's songs, or all of them.
  // What plays now stays as it is until the song is known to be one of
  // them: a file that can't be played here leaves it alone.
  const source = currentTrackSource();
  let found = tracksFor(source);
  const id = file?.normal_id ?? null;
  // A song uploaded since the list was fetched: fetch it again.
  const known = id === null ? found.length > 0 : found.some((t) => t.id === id);
  if (!known) {
    found = await loadTracks(source);
    if (!found.length) return;
  }
  if (id === null && file) {
    toast("Este archivo no se puede reproducir aquí.", "info");
    return;
  }
  const index = id === null ? null : found.findIndex((t) => t.id === id);
  if (index != null && index < 0) {
    toast(
      inMusic()
        ? "Esta canción aún no se puede reproducir. Prueba en unos segundos."
        : `${serviceShort()} no trata este archivo como música (por ejemplo .flac u .ogg), o lo acabas de subir. Descárgalo para oírlo, o prueba en unos segundos.`,
      "info",
      8000,
    );
    return;
  }
  startList(source, found, index);
}

/** Play through `found` (`source`'s songs), from the one at `index`; with
 * none, from its first, or one at random with shuffle on. «A continuación»
 * stays: it goes on after this song. */
function startList(source: TrackSource, found: Track[], index: number | null, name?: string) {
  trackSource = source;
  trackSourceName = name ?? sourceName(source, found);
  naturalTracks = found;
  tracks = playerPrefs.shuffle ? shuffled(found, index) : found;
  playListAt(playerPrefs.shuffle ? 0 : (index ?? 0));
}

/** The list's song at `index`, playing (or paused at its start). */
function playListAt(index: number, play = true) {
  const track = tracks[index];
  if (!track) return;
  trackIndex = index;
  currentFromQueue = false;
  loadTrack(track, { play });
}

/** The first song of «A continuación», out of it and playing. */
function playQueued() {
  const item = upNext.shift();
  if (!item) return;
  currentFromQueue = true;
  loadTrack(item.track, { play: true });
}

/** Put `track` in the player, playing (or paused, `play` false) from `at`
 * seconds: from the element that loaded it ahead, if one did. */
function loadTrack(track: Track, { play = true, at = 0 }: { play?: boolean; at?: number } = {}) {
  playToken += 1;
  const token = playToken;
  listenPlay = listenStart(token);
  currentTrack = track;
  playIntent = play;
  let audio = playerAudio();
  const spare = spareAudio();
  const ahead = spare.dataset.track === String(track.id) && spare.getAttribute("src") === mediaUrl(track) && !spare.error;
  if (ahead) {
    // Its turn: the one loaded ahead plays, the other waits for the next.
    emptyAudio(audio);
    audio.id = "player-audio-next";
    spare.id = "player-audio";
    audio.preload = "none";
    audio = spare;
    audio.preload = "metadata";
    audio.currentTime = at;
  } else {
    // What was loaded ahead isn't next any more (another song was chosen).
    if (spare.dataset.track) emptyAudio(spare);
    audio.src = mediaUrl(track);
    audio.dataset.track = String(track.id);
    if (at > 0) {
      audio.addEventListener("loadedmetadata", () => {
        if (token === playToken) audio.currentTime = at;
      }, { once: true });
    }
  }
  applyVolume();
  const seek = $("#player-seek") as HTMLInputElement;
  seek.value = String(Math.floor(at));
  $("#player-time").textContent = formatTime(at);
  showDuration(audio, track);
  if (play) {
    // The button shows what really happens (playback can be refused).
    void audio
      .play()
      .catch((error: unknown) => {
        // The one loaded ahead refused (a webview that wants a click for
        // each element): the song goes to the one that was playing.
        if (ahead && token === playToken && error instanceof DOMException && error.name === "NotAllowedError") {
          const other = spareAudio();
          emptyAudio(audio);
          audio.id = "player-audio-next";
          other.id = "player-audio";
          other.src = mediaUrl(track);
          other.dataset.track = String(track.id);
          other.currentTime = at;
          void other.play().catch(() => {}).finally(updatePlayButton);
        }
      })
      .finally(updatePlayButton);
  } else {
    updatePlayButton();
  }
  $("#player").classList.remove("hidden");
  // «Azotea», and under it «Banda Sintética — Luces de ciudad», beside its
  // cover (O2's, or one made of the album's name); the file on hover.
  const line = $("#player-title");
  line.textContent = trackTitle(track);
  line.title = track.path ?? track.name;
  setText($("#player-subtitle"), [track.artist, track.album].filter(Boolean).join(" — "));
  $("#player-art").replaceChildren(albumCover(track.album ?? trackTitle(track), `${MUSIC_ALBUM}${track.album_key}`, track.thumbnail));
  showTrackQuality(track);
  markPlayingRows();
  renderUpNext();
  savePlayback();
  if ("mediaSession" in navigator) {
    navigator.mediaSession.metadata = new MediaMetadata({
      title: trackTitle(track),
      artist: track.artist ?? "",
      album: track.album ?? serviceName(),
    });
  }
}

/** Its length: the audio's once known, the tags' until then. */
function showDuration(audio: HTMLAudioElement, track: Track | null) {
  const seek = $("#player-seek") as HTMLInputElement;
  const known = audio.readyState >= 1 && Number.isFinite(audio.duration);
  if (known) {
    seek.max = String(Math.floor(audio.duration));
    seek.disabled = false;
    $("#player-duration").textContent = formatTime(audio.duration);
  } else {
    $("#player-duration").textContent = formatTime(track?.duration ?? 0);
  }
}

/** The song playing, from its start (repeat one, or «Anterior» past its
 * first seconds): playing if `play`, as it was otherwise. */
function restartCurrent(play: boolean) {
  const audio = playerAudio();
  playToken += 1;
  listenPlay = listenStart(playToken);
  audio.currentTime = 0;
  if (play) {
    playIntent = true;
    void audio.play().catch(() => {}).finally(updatePlayButton);
  }
}

/** Where `step` says (`player.ts`). */
function goTo(step: Step, playSame: boolean) {
  if (step.to === "same") restartCurrent(playSame);
  else if (step.to === "queue") playQueued();
  else if (step.to === "list") playListAt(step.index, step.play);
}

/** On to what follows: the song ended (`ended`), or «Siguiente». */
function advance(ended: boolean) {
  const step = stepForward({ index: trackIndex, length: tracks.length, queued: upNext.length, repeat: playerPrefs.repeat, ended });
  goTo(step, true);
}

/** «Anterior». */
function playPrevious() {
  const audio = playerAudio();
  const step = stepBack({
    index: trackIndex,
    length: tracks.length,
    repeat: playerPrefs.repeat,
    fromQueue: currentFromQueue,
    elapsed: audio.currentTime,
  });
  goTo(step, false);
}

/** The song that would follow this one when it ends (to load it ahead). */
function upcomingTrack(): Track | null {
  const step = stepForward({ index: trackIndex, length: tracks.length, queued: upNext.length, repeat: playerPrefs.repeat, ended: true });
  if (step.to === "queue") return upNext[0]?.track ?? null;
  if (step.to === "list" && step.play) return tracks[step.index] ?? null;
  return null;
}

/** In its last 30 seconds, the next song starts loading in the other
 * element, so that none waits for its link when this one ends. What follows
 * may change meanwhile (the queue, shuffle, repeat): it loads that one. */
function preloadNext() {
  const audio = playerAudio();
  if (audio.paused || !preloadDue(audio.currentTime, audio.duration)) return;
  const next = upcomingTrack();
  if (!next || next.id === currentTrack?.id || next.id === preloadFailedId) return;
  const spare = spareAudio();
  if (spare.dataset.track === String(next.id) && spare.getAttribute("src") === mediaUrl(next)) return;
  spare.preload = "auto";
  spare.dataset.track = String(next.id);
  spare.src = mediaUrl(next);
  spare.load();
}

/** A song's title: its tag, or its file's name without the extension. */
function trackTitle(track: Track): string {
  return track.title ?? track.name.replace(/\.[^.]+$/, "");
}

/** What ListenBrainz needs of a song of the player, or null when it has no
 * artist or title to submit it with. The audio's duration, once known, wins
 * over the tag's. */
function listenInfoFor(track: Track, audioDuration?: number | null): ListenTrack | null {
  return listenTrack(
    {
      name: track.name,
      title: track.title,
      artist: track.artist,
      album: track.album,
      track: track.track,
      duration: track.duration,
    },
    audioDuration,
  );
}

/** Now, in Unix seconds (ListenBrainz's times). */
function unixNow(): number {
  return Math.floor(Date.now() / 1000);
}

/** What the backend read of the song's headers, under its title: format,
 * codec, bit depth, sampling rate and bitrate. It is asked asynchronously
 * from the signed link; while it arrives the line says so, and if it can't
 * be read it says that rather than guessing from the file name. */
function showTrackQuality(track: Track | null) {
  const line = $("#player-quality");
  qualityRequest += 1;
  const request = qualityRequest;
  const showQuality = (quality: TrackQuality | null) => {
    line.textContent = qualitySummary(quality);
    line.title = qualityLabel(quality);
    winamp?.sync();
  };
  if (!track) {
    line.textContent = "";
    line.removeAttribute("title");
    return;
  }
  const key = `${currentService}:${track.id}`;
  if (qualityCache.has(key)) {
    showQuality(qualityCache.get(key) ?? null);
    return;
  }
  line.textContent = "Calidad: leyendo…";
  line.title = "Leyendo la calidad del archivo";
  void invoke<unknown>("track_quality", { url: track.url, duration: track.duration ?? null })
    .then((raw) => {
      const quality = parseTrackQuality(raw);
      qualityCache.set(key, quality);
      if (request === qualityRequest && currentTrack?.id === track.id) showQuality(quality);
    })
    .catch(() => {
      // Not kept: the next time this song plays it asks again (the network
      // may be back). A header we did read and couldn't understand is kept.
      if (request === qualityRequest && currentTrack?.id === track.id) showQuality(null);
    });
}

/** Stop and hide the player (closed, or logged out): nothing plays, «A
 * continuación» empties, and nothing is shown at the next start. */
function stopPlayer() {
  emptyAudio(playerAudio());
  emptyAudio(spareAudio());
  playToken += 1;
  listenPlay = null;
  // Nothing of it goes on: not the list either (a song added to «A
  // continuación» then plays alone).
  trackSource = { kind: "ids", ids: [] };
  trackSourceName = "";
  naturalTracks = [];
  tracks = [];
  trackIndex = -1;
  currentTrack = null;
  currentFromQueue = false;
  upNext = [];
  playIntent = false;
  closeUpNext(false);
  showTrackQuality(null);
  $("#player").classList.add("hidden");
  if ("mediaSession" in navigator) navigator.mediaSession.metadata = null;
  markPlayingRows();
  renderUpNext();
  forgetPlayback();
}

/** Play or pause (the round button, Space, the media keys). */
function togglePlayback() {
  const audio = playerAudio();
  if (!audio.getAttribute("src")) return;
  if (audio.paused) {
    playIntent = true;
    audioGraph?.resume();
    void audio.play().catch(() => {});
  } else {
    playIntent = false;
    audio.pause();
  }
}

function updatePlayButton() {
  const playing = !playerAudio().paused;
  const button = $("#player-toggle");
  const glyph = playing ? "pause" : "play";
  if (button.dataset.icon !== glyph) {
    button.dataset.icon = glyph;
    button.replaceChildren(icon(glyph));
  }
  button.setAttribute("aria-label", playing ? "Pausar" : "Reproducir");
}

// ---------- The player's modes and volume ----------

/** The volume and muted on both elements, and on their controls. */
function applyVolume() {
  const { volume, muted } = playerPrefs;
  // With the songs through Web Audio (the Winamp view), the graph sets the
  // volume: the elements play at full.
  for (const audio of [playerAudio(), spareAudio()]) {
    audio.volume = audioGraph ? 1 : volume;
    audio.muted = audioGraph ? false : muted;
  }
  audioGraph?.setVolume(muted ? 0 : volume);
  winamp?.sync();
  const slider = $("#player-volume") as HTMLInputElement;
  const percent = Math.round(volume * 100);
  if (slider.value !== String(percent)) slider.value = String(percent);
  slider.setAttribute("aria-valuetext", muted ? `${percent} %, silenciado` : `${percent} %`);
  const button = $("#player-mute");
  const glyph: IconName = muted || volume === 0 ? "volume-x" : volume < 0.5 ? "volume-1" : "volume-2";
  if (button.dataset.icon !== glyph) {
    button.dataset.icon = glyph;
    button.replaceChildren(icon(glyph));
  }
  button.setAttribute("aria-pressed", String(muted));
  button.title = muted ? "Activar el sonido" : "Silenciar";
}

const REPEAT_LABELS: Record<Repeat, { label: string; title: string }> = {
  off: { label: "Repetir: no", title: "Repetir: no. Pulsa para repetir la lista" },
  all: { label: "Repetir: la lista", title: "Repetir: la lista, al acabar vuelve a empezar. Pulsa para repetir esta canción" },
  one: { label: "Repetir: esta canción", title: "Repetir: esta canción, una y otra vez. Pulsa para no repetir" },
};

/** Shuffle and repeat, as they are: icon, pressed and their words. */
function renderPlayerModes() {
  const shuffleButton = $("#player-shuffle");
  shuffleButton.setAttribute("aria-pressed", String(playerPrefs.shuffle));
  shuffleButton.title = playerPrefs.shuffle
    ? "Aleatorio: sí, la lista suena en otro orden. Pulsa para volver al suyo"
    : "Aleatorio: no, la lista suena en su orden. Pulsa para mezclarla";
  const repeat = $("#player-repeat");
  const glyph: IconName = playerPrefs.repeat === "one" ? "repeat-1" : "repeat";
  if (repeat.dataset.icon !== glyph) {
    repeat.dataset.icon = glyph;
    repeat.replaceChildren(icon(glyph));
  }
  repeat.setAttribute("aria-pressed", String(playerPrefs.repeat !== "off"));
  repeat.setAttribute("aria-label", REPEAT_LABELS[playerPrefs.repeat].label);
  repeat.title = REPEAT_LABELS[playerPrefs.repeat].title;
  winamp?.sync();
}

/** Shuffle on or off. On, the rest of the list in a random order after the
 * song playing; off, back to the list's own order, from where it is. */
function setShuffle(on: boolean) {
  playerPrefs.shuffle = on;
  savePlayerPrefs();
  const last = tracks[trackIndex];
  if (on) {
    const at = last ? naturalTracks.findIndex((t) => t.id === last.id) : -1;
    tracks = shuffled(naturalTracks, at >= 0 ? at : null);
    trackIndex = at >= 0 ? 0 : -1;
  } else {
    tracks = naturalTracks;
    trackIndex = last ? naturalTracks.findIndex((t) => t.id === last.id) : -1;
  }
  renderPlayerModes();
  renderUpNext();
  savePlayback();
  announce(on ? "Aleatorio activado" : "Aleatorio desactivado");
}

function cycleRepeat() {
  playerPrefs.repeat = nextRepeat(playerPrefs.repeat);
  savePlayerPrefs();
  renderPlayerModes();
  renderUpNext();
  announce(REPEAT_LABELS[playerPrefs.repeat].label);
}

// ---------- «A continuación» ----------

function upNextOpen(): boolean {
  return !$("#player-queue").classList.contains("hidden");
}

function openUpNext() {
  $("#player-queue").classList.remove("hidden");
  $("#player-queue-btn").setAttribute("aria-expanded", "true");
  renderUpNext();
}

/** Hide «A continuación»; the focus, if it was in it, back on its button. */
function closeUpNext(restoreFocus = true) {
  const panel = $("#player-queue");
  if (panel.classList.contains("hidden")) return;
  const inside = panel.contains(document.activeElement);
  panel.classList.add("hidden");
  $("#player-queue-btn").setAttribute("aria-expanded", "false");
  if (inside && restoreFocus) $("#player-queue-btn").focus();
}

/** Add songs to «A continuación»: after the others (`end`), or before them
 * (`next`, «Reproducir a continuación»). With nothing in the player, the
 * first of them plays at once. */
function addUpNext(found: Track[], where: "next" | "end") {
  if (!found.length) return;
  const items = found.map((track) => ({ key: ++upNextKey, track }));
  upNext = where === "next" ? [...items, ...upNext] : [...upNext, ...items];
  const what = found.length === 1 ? `«${trackTitle(found[0])}»` : plural(found.length, "canción", "canciones");
  if (!currentTrack) {
    playQueued();
    toast(found.length === 1 ? `Suena ${what}.` : `Suena «${trackTitle(found[0])}»; ${plural(found.length - 1, "canción más", "canciones más")} en «A continuación».`, "success");
  } else {
    toast(where === "next" ? `${what} sonará${found.length === 1 ? "" : "n"} a continuación.` : `${what} en «A continuación».`, "success");
  }
  renderUpNext();
  savePlayback();
}

/** The songs of selected files (in their order on screen), into «A
 * continuación». Those that can't be played here are said. */
async function queueFiles(files: FileEntry[], where: "next" | "end") {
  const ids = files.flatMap((entry) => (entry.file.normal_id !== null ? [entry.file.normal_id] : []));
  const found = await tracksOf({ kind: "ids", ids });
  // None: `loadTracks` has said why.
  if (!found.length) return;
  if (found.length < files.length) {
    toast(
      `${plural(files.length - found.length, "archivo no se puede", "archivos no se pueden")} reproducir aquí (por ejemplo .flac u .ogg).`,
      "info",
      8000,
    );
  }
  addUpNext(found, where);
}

/** An album or a folder of Música (its row or cell), into «A continuación». */
async function queueSource(source: TrackSource, where: "next" | "end") {
  addUpNext(await tracksOf(source), where);
}

/** The album, artist, genre or folder of Música a virtual row stands for, if it is one. */
function musicRowSource(entry: Entry): TrackSource | null {
  if (entry.kind !== "virtual") return null;
  const key = entry.folder.key;
  if (entry.folder.kind === "music-album") return { kind: "music-album", album: key.slice(MUSIC_ALBUM.length) };
  if (entry.folder.kind === "music-artist") return { kind: "music-artist", artist: key.slice(MUSIC_ARTIST.length) };
  if (entry.folder.kind === "music-genre") return { kind: "music-genre", genre: key.slice(MUSIC_GENRE.length) };
  if (entry.folder.kind === "music-folder") return { kind: "music-folder", folder: key.slice(MUSIC_FOLDER.length) };
  return null;
}

/** «Reproducir a continuación» and «Añadir a «A continuación»» for what
 * `queue` adds. */
function upNextMenu(queue: (where: "next" | "end") => void): MenuEntry[] {
  return [
    { label: "Reproducir a continuación", icon: "list-start", run: () => queue("next") },
    { label: "Añadir a «A continuación»", icon: "list-plus", run: () => queue("end") },
  ];
}

/** How many songs of the list are shown after «A continuación». */
const UP_NEXT_AFTER = 8;

/** One song of the panel: its title, and its artist and album under it. */
function upNextSong(track: Track): HTMLElement {
  const song = document.createElement("span");
  song.className = "player-queue-song";
  const title = document.createElement("span");
  title.textContent = trackTitle(track);
  title.title = track.path ?? track.name;
  song.append(title);
  const more = [track.artist, track.album].filter(Boolean).join(" — ");
  if (more) {
    const under = document.createElement("span");
    under.textContent = more;
    song.append(under);
  }
  return song;
}

/** «A continuación»'s button (how many wait) and, open, its panel: the
 * queue with its buttons, and the list's songs that follow. */
function renderUpNext() {
  const count = upNext.length;
  const button = $("#player-queue-btn");
  button.setAttribute("aria-label", count ? `A continuación: ${plural(count, "canción", "canciones")}` : "A continuación");
  button.title = count ? `A continuación (${count})` : "A continuación";
  let badge = button.querySelector<HTMLElement>(".count-badge");
  if (count && !badge) {
    badge = document.createElement("span");
    badge.className = "count-badge";
    badge.setAttribute("aria-hidden", "true");
    button.append(badge);
  }
  if (badge) {
    if (count) badge.textContent = count > 99 ? "99+" : String(count);
    else badge.remove();
  }
  // Webamp follows (its playlist, the song, shown or hidden), the panel
  // open or not.
  followWinamp();
  if (!upNextOpen()) return;

  const list = $("#player-queue-list");
  // The focus stays on the same button of the same song, or the nearest.
  const focused = list.contains(document.activeElement) ? (document.activeElement as HTMLElement) : null;
  const focusKey = focused?.closest<HTMLElement>("[data-key]")?.dataset.key;
  const focusAction = focused?.dataset.action;
  const focusIndex = focusKey ? upNext.findIndex((item) => String(item.key) === focusKey) : -1;
  const oldIndex = focused ? [...list.children].indexOf(focused.closest("li") as Element) : -1;

  list.replaceChildren(
    ...upNext.map((item, index) => {
      const li = document.createElement("li");
      li.className = "player-queue-item";
      li.dataset.key = String(item.key);
      const name = trackTitle(item.track);
      const action = (glyph: IconName, label: string, act: string, disabled: boolean, run: () => void) => {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "icon-btn";
        b.dataset.action = act;
        b.setAttribute("aria-label", `${label} «${name}»`);
        b.title = label;
        b.disabled = disabled;
        b.append(icon(glyph));
        b.addEventListener("click", run);
        return b;
      };
      li.append(
        upNextSong(item.track),
        action("arrow-up", "Subir", "up", index === 0, () => moveUpNext(index, index - 1)),
        action("arrow-down", "Bajar", "down", index === upNext.length - 1, () => moveUpNext(index, index + 1)),
        action("x", "Quitar", "remove", false, () => removeUpNext(item.key)),
      );
      return li;
    }),
  );
  show($("#player-queue-empty"), !count);
  show(list, count > 0);
  ($("#player-queue-clear") as HTMLButtonElement).disabled = !count;

  // Then the list's songs, as they would come (repeating it, round).
  const after: Track[] = [];
  if (playerPrefs.repeat !== "one") {
    for (let step = 1; step <= tracks.length && after.length < UP_NEXT_AFTER + 1; step++) {
      const index = trackIndex + step;
      if (index >= tracks.length && playerPrefs.repeat !== "all") break;
      const track = tracks[index % tracks.length];
      if (track && !(index % tracks.length === trackIndex && !currentFromQueue)) after.push(track);
    }
  }
  const then = $("#player-queue-then");
  const afterList = $("#player-queue-after");
  const shown = after.slice(0, UP_NEXT_AFTER);
  const left =
    playerPrefs.repeat === "all" ? 0 : Math.max(0, tracks.length - 1 - trackIndex - shown.length);
  if (playerPrefs.repeat === "one" && currentTrack) {
    then.textContent = `Después, «${trackTitle(currentTrack)}» otra vez (Repetir: esta canción)`;
  } else if (shown.length) {
    then.textContent = `Después, de ${trackSourceName || "la lista"}${playerPrefs.shuffle ? " (aleatorio)" : ""}`;
  } else if (!tracks.length) {
    then.textContent = "";
  } else if (playerPrefs.repeat === "all") {
    then.textContent = "Después, la lista vuelve a empezar (Repetir: la lista)";
  } else {
    then.textContent = "Después, la lista vuelve a su primera canción, en pausa";
  }
  show(then, !!then.textContent);
  afterList.replaceChildren(
    ...shown.map((track) => {
      const li = document.createElement("li");
      li.className = "player-queue-item";
      li.append(upNextSong(track));
      return li;
    }),
  );
  if (left > 0) {
    const li = document.createElement("li");
    li.className = "player-queue-item player-queue-more";
    li.textContent = `y ${plural(left, "canción más", "canciones más")}`;
    afterList.append(li);
  }
  show(afterList, afterList.childElementCount > 0);

  if (focused && !document.contains(focused)) {
    const rows = [...list.querySelectorAll<HTMLElement>("li")];
    const row = focusIndex >= 0 ? rows[focusIndex] : rows[Math.min(Math.max(oldIndex, 0), rows.length - 1)];
    const target =
      row?.querySelector<HTMLButtonElement>(`[data-action="${focusAction}"]:not(:disabled)`) ??
      row?.querySelector<HTMLButtonElement>("button:not(:disabled)") ??
      ($("#player-queue-close") as HTMLButtonElement);
    target.focus();
  }
}

function moveUpNext(from: number, to: number) {
  upNext = moveItem(upNext, from, to);
  const moved = upNext[Math.max(0, Math.min(to, upNext.length - 1))];
  renderUpNext();
  savePlayback();
  if (moved) announce(`«${trackTitle(moved.track)}», ${Math.max(0, Math.min(to, upNext.length - 1)) + 1} de ${upNext.length}`);
}

function removeUpNext(key: number) {
  const item = upNext.find((entry) => entry.key === key);
  upNext = upNext.filter((entry) => entry.key !== key);
  renderUpNext();
  savePlayback();
  if (item) announce(`«${trackTitle(item.track)}» quitada de «A continuación»`);
}

function clearUpNext() {
  upNext = [];
  renderUpNext();
  savePlayback();
  announce("«A continuación» vacía");
  ($("#player-queue-close") as HTMLButtonElement).focus();
}

// ---------- What is kept between runs ----------

/** What plays and by where, for this account: shown paused there at the
 * next start. */
function savePlayback() {
  if (!currentTrack) return;
  const saved: SavedPlayback = {
    service: currentService,
    phone: state.session?.phone ?? null,
    source: trackSource,
    name: trackSourceName,
    // The source's own order is the source's: only a shuffled one is kept.
    order: playerPrefs.shuffle ? tracks.map((t) => t.id) : [],
    last: tracks[trackIndex]?.id ?? null,
    current: currentTrack.id,
    fromQueue: currentFromQueue,
    time: playerAudio().currentTime || 0,
    queue: upNext.map((item) => item.track.id),
  };
  saveChoice(PLAYBACK_STORAGE, JSON.stringify(saved));
}

function forgetPlayback() {
  try {
    localStorage.removeItem(PLAYBACK_STORAGE);
  } catch {
    // Nothing kept.
  }
}

/** At the start, what was playing when the app closed, paused where it
 * was, with its queue: its songs asked for again (their links expire).
 * Another account's, or songs gone, are forgotten. Something chosen
 * meanwhile wins. */
async function restorePlayback() {
  let saved: SavedPlayback | null = null;
  try {
    saved = parsePlayback(localStorage.getItem(PLAYBACK_STORAGE));
  } catch {
    return;
  }
  if (!saved || currentTrack) return;
  if (saved.service !== currentService || saved.phone !== (state.session?.phone ?? null)) {
    forgetPlayback();
    return;
  }
  try {
    allTracks = await invoke<Track[]>("music_tracks");
  } catch {
    // Without the songs nothing is shown; it is tried at the next start.
    return;
  }
  if (currentTrack) return;
  const byId = new Map(allTracks.map((t) => [t.id, t]));
  const current = byId.get(saved.current);
  if (!current) {
    forgetPlayback();
    return;
  }
  trackSource = saved.source;
  trackSourceName = saved.name;
  naturalTracks = tracksFor(saved.source);
  const listed = new Map(naturalTracks.map((t) => [t.id, t]));
  if (playerPrefs.shuffle) {
    const order = saved.order.length ? saved.order : shuffled(naturalTracks.map((t) => t.id));
    tracks = mergeOrder(order, naturalTracks.map((t) => t.id)).map((id) => listed.get(id)!);
  } else {
    tracks = naturalTracks;
  }
  trackIndex = saved.last == null ? -1 : tracks.findIndex((t) => t.id === saved.last);
  upNext = saved.queue.flatMap((id) => {
    const track = byId.get(id);
    return track ? [{ key: ++upNextKey, track }] : [];
  });
  currentFromQueue = saved.fromQueue;
  loadTrack(current, { play: false, at: resumeAt(saved.time, current.duration) });
}

// ---------- Binding ----------

function bindPlayer() {
  const seek = $("#player-seek") as HTMLInputElement;
  let seeking = false;
  /** Every few seconds while it plays, where it goes (for the next start). */
  let savedAt = 0;
  const elements = [playerAudio(), spareAudio()];
  /** A listener of the element that plays (they swap). */
  const onPlaying = (type: string, listener: (audio: HTMLAudioElement) => void) => {
    for (const element of elements) {
      element.addEventListener(type, () => {
        if (element === playerAudio()) listener(element);
      });
    }
  };
  applyVolume();
  renderPlayerModes();
  renderUpNext();
  applyPlayerView();
  $("#player-playlists-btn").addEventListener("click", () => showPlaylistsModal());
  $("#player-winamp-btn").addEventListener("click", togglePlayerView);
  $("#player-skin-btn").addEventListener("click", (event) => {
    showMenuFrom(event.currentTarget as HTMLElement, skinMenu(), "end", event.detail === 0);
  });
  bindWinamp();
  $("#play-music-btn").addEventListener("click", () => {
    const selected = selectedEntries().find((e): e is FileEntry => e.kind === "file");
    void playFile(selected?.file);
  });
  $("#player-toggle").addEventListener("click", togglePlayback);
  $("#player-prev").addEventListener("click", playPrevious);
  $("#player-next").addEventListener("click", () => advance(false));
  $("#player-close").addEventListener("click", stopPlayer);
  $("#player-shuffle").addEventListener("click", () => setShuffle(!playerPrefs.shuffle));
  $("#player-repeat").addEventListener("click", cycleRepeat);
  $("#player-queue-btn").addEventListener("click", () => (upNextOpen() ? closeUpNext() : openUpNext()));
  $("#player-queue-close").addEventListener("click", () => closeUpNext());
  $("#player-queue-clear").addEventListener("click", clearUpNext);
  $("#player-mute").addEventListener("click", () => {
    playerPrefs.muted = !playerPrefs.muted;
    // Unmuted at no volume: something to hear.
    if (!playerPrefs.muted && playerPrefs.volume === 0) playerPrefs.volume = 0.5;
    applyVolume();
    savePlayerPrefs();
  });
  const volume = $("#player-volume") as HTMLInputElement;
  volume.addEventListener("input", () => {
    playerPrefs.volume = Number(volume.value) / 100;
    if (playerPrefs.volume > 0) playerPrefs.muted = false;
    applyVolume();
  });
  volume.addEventListener("change", savePlayerPrefs);

  onPlaying("play", updatePlayButton);
  onPlaying("playing", () => {
    retriedTrackId = null;
    failedInARow = 0;
    // «Escuchando ahora»: once when the song really starts playing (not
    // when paused or restored paused); the backend sends it in the
    // background and playback never waits for it.
    if (currentTrack) {
      const next = listenNowPlaying(listenPlay, playToken, unixNow());
      if (next) {
        listenPlay = next;
        const info = listenInfoFor(currentTrack, playerAudio().duration);
        if (info) void invoke("listenbrainz_now_playing", { track: info }).catch(() => {});
      }
    }
  });
  onPlaying("pause", () => {
    updatePlayButton();
    savePlayback();
  });
  onPlaying("ended", () => {
    // Once per song: `ended` and an error never both move on.
    if (advancedToken === playToken) return;
    advancedToken = playToken;
    advance(true);
  });
  onPlaying("loadedmetadata", (audio) => {
    // A stream of unknown length can't be moved through.
    const known = Number.isFinite(audio.duration);
    seek.max = String(known ? Math.floor(audio.duration) : 0);
    seek.disabled = !known;
    if (known) $("#player-duration").textContent = formatTime(audio.duration);
  });
  onPlaying("timeupdate", (audio) => {
    if (!seeking) seek.value = String(Math.floor(audio.currentTime));
    $("#player-time").textContent = formatTime(audio.currentTime);
    seek.setAttribute("aria-valuetext", `${formatTime(audio.currentTime)} de ${formatTime(audio.duration)}`);
    preloadNext();
    // A ListenBrainz listen once, when the song passes half its duration
    // or 4 minutes (4 minutes if its length is unknown): queued and sent in
    // the background by the backend, with when this play started.
    if (currentTrack) {
      const duration =
        Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : (currentTrack.duration ?? null);
      const next = listenSubmit(listenPlay, playToken, audio.currentTime, duration);
      if (next) {
        listenPlay = next;
        const info = listenInfoFor(currentTrack, duration);
        const at = listenedAt(next, audio.currentTime, unixNow());
        if (info) void invoke("listenbrainz_listen", { track: info, listenedAt: at }).catch(() => {});
      }
    }
    const now = Date.now();
    if (now - savedAt > 5000) {
      savedAt = now;
      savePlayback();
    }
  });
  onPlaying("error", async (audio) => {
    const failed = currentTrack;
    if (!failed || !audio.getAttribute("src")) return;
    const token = playToken;
    const at = audio.currentTime || 0;
    const play = playIntent;
    // Its link may have expired: ask for them again, once per song, and
    // go on from where it was.
    if (retriedTrackId !== failed.id) {
      retriedTrackId = failed.id;
      const fetched = await fetchTracks();
      // Another song was chosen meanwhile: leave it.
      if (token !== playToken) return;
      if (!fetched) {
        // No links to be had (no network, the session ended), as it has
        // just said: the next song would fail the same. It stops here, and
        // asks again the next time.
        retriedTrackId = null;
        return;
      }
      const again = allTracks.find((t) => t.id === failed.id);
      if (again) return loadTrack(again, { play, at });
    }
    if (advancedToken === token) return;
    advancedToken = token;
    failedInARow += 1;
    const after = afterFailure(failedInARow, tracks.length + upNext.length);
    toast(
      after === "none"
        ? "No se pudo reproducir ninguna canción."
        : `No se pudo reproducir «${trackTitle(failed)}».`,
      "error",
    );
    // On with the next one, until they have all failed in turn (or it is
    // the only one): it stops there, and the next try asks for the links
    // again.
    if (after === "next") advance(false);
    else retriedTrackId = null;
  });
  // The song loaded ahead failed: it isn't used (its turn loads it again).
  for (const element of elements) {
    element.addEventListener("error", () => {
      if (element === playerAudio() || !element.dataset.track) return;
      preloadFailedId = Number(element.dataset.track);
      emptyAudio(element);
    });
  }
  seek.addEventListener("input", () => {
    seeking = true;
    $("#player-time").textContent = formatTime(Number(seek.value));
  });
  seek.addEventListener("change", () => {
    playerAudio().currentTime = Number(seek.value);
    seeking = false;
    savePlayback();
  });
  // The app may close at any moment: where it was goes with it.
  window.addEventListener("pagehide", savePlayback);
  if ("mediaSession" in navigator) {
    // Media keys act only while there is a song, and not over the slideshow
    // or a video: previous and next would start one too (after the player
    // was closed, from the songs it had).
    const keysAct = () => playerHasSong() && !slideshowOpen() && !viewerVideoShown();
    navigator.mediaSession.setActionHandler("play", () => {
      if (keysAct() && playerAudio().paused) togglePlayback();
    });
    navigator.mediaSession.setActionHandler("pause", () => {
      if (!playerAudio().paused) togglePlayback();
    });
    navigator.mediaSession.setActionHandler("previoustrack", () => {
      if (keysAct()) playPrevious();
    });
    navigator.mediaSession.setActionHandler("nexttrack", () => {
      if (keysAct()) advance(false);
    });
  }
}

// ---------- Reproductor: vista Winamp ----------
//
// Las ventanas de Webamp (Winamp 2.9 en HTML5, `src/winamp.ts`) flotan sobre
// la app con el reproductor de Cúmulo detrás: la misma lista, «A
// continuación», Aleatorio, Repetir, Espacio, precarga, scrobbles y
// restauración. La barra se queda en una tira con la canción, «A
// continuación», las listas, la skin y el botón para volver. Para el
// ecualizador, el balance y el espectro, las canciones pasan por Web Audio
// desde que la vista se muestra por primera vez (y el resto de la sesión),
// servidas por la propia app con cabeceras CORS (`cumulo-media://`,
// media_proxy.rs).

const PLAYER_VIEW_STORAGE = "o2cloud.playerView";
/** The Winamp view's equalizer, balance and double size. */
const WINAMP_PREFS_STORAGE = "o2cloud.winamp";
/** The normal player (the default) or Winamp's windows; kept between runs. */
let playerWinamp = loadChoice(PLAYER_VIEW_STORAGE, ["modern", "winamp"] as const, "modern") === "winamp";
/** The songs through Web Audio: from the first time the Winamp view shows,
 * for the rest of the run (an element can't leave the graph). */
let audioGraph: AudioGraph | null = null;
let winamp: WinampView | null = null;
let winampShowing: Promise<void> | null = null;
/** The skin chosen (a blob URL of its bytes) or null for Webamp's own;
 * asked for once. */
let winampSkin: { url: string | null } | null = null;

/** What an audio element plays for `track`: its signed link, or the same
 * through the app once the songs go through Web Audio. */
function mediaUrl(track: Track): string {
  return audioGraph ? convertFileSrc(track.url, "cumulo-media") : track.url;
}

function slotSong(track: Track): SlotSong {
  return { id: track.id, title: trackTitle(track), artist: track.artist, album: track.album, duration: track.duration };
}

/** «Anterior»/«Siguiente» and the rest, from Webamp: as the bar's buttons. */
const winampEngine: WinampEngine = {
  audio: playerAudio,
  slots: () =>
    playlistSlots({ list: tracks, index: trackIndex, current: currentTrack, fromQueue: currentFromQueue, queue: upNext }).map(
      (slot) => ({ key: slot.key, track: slotSong(slot.track) }),
    ),
  currentKey: () => currentSlotKey({ list: tracks, index: trackIndex, current: currentTrack, fromQueue: currentFromQueue }),
  playing: () => !playerAudio().paused,
  quality: () => (currentTrack ? (qualityCache.get(`${currentService}:${currentTrack.id}`) ?? null) : null),
  volume: () => (playerPrefs.muted ? 0 : playerPrefs.volume * 100),
  shuffle: () => playerPrefs.shuffle,
  repeat: () => playerPrefs.repeat,
  play: () => {
    if (playerHasSong() && playerAudio().paused) togglePlayback();
  },
  pause: () => {
    if (!playerAudio().paused) togglePlayback();
  },
  stop: () => {
    const audio = playerAudio();
    if (!audio.paused) togglePlayback();
    if (audio.getAttribute("src")) audio.currentTime = 0;
    savePlayback();
  },
  next: () => {
    if (playerHasSong()) advance(false);
  },
  previous: () => {
    if (playerHasSong()) playPrevious();
  },
  playKey: playWinampRow,
  seek: (seconds) => {
    playerAudio().currentTime = seconds;
    savePlayback();
  },
  setVolume: (percent) => {
    playerPrefs.volume = Math.min(1, Math.max(0, percent / 100));
    if (playerPrefs.volume > 0) playerPrefs.muted = false;
    applyVolume();
    savePlayerPrefs();
  },
  toggleShuffle: () => setShuffle(!playerPrefs.shuffle),
  cycleRepeat,
  openLists: () => showPlaylistsModal(),
  leave: () => {
    if (playerWinamp) togglePlayerView();
  },
  notify: (message) => toast(message, "info"),
  savePrefs: (prefs) => saveChoice(WINAMP_PREFS_STORAGE, JSON.stringify(prefs)),
};

/** A row of Webamp's playlist, double-clicked (or chosen while stopped): the
 * list's song at its place, or one of «A continuación» (out of it, as when
 * its turn comes); the song playing, from its start. */
function playWinampRow(key: string, play: boolean) {
  if (key === winampEngine.currentKey()) {
    restartCurrent(play);
    return;
  }
  const listed = /^l(\d+)-(\d+)$/.exec(key);
  if (listed) {
    const index = Number(listed[1]);
    if (tracks[index]?.id === Number(listed[2])) playListAt(index, play);
    return;
  }
  const queued = /^q(\d+)$/.exec(key);
  const item = queued ? upNext.find((entry) => entry.key === Number(queued[1])) : undefined;
  if (!item) return;
  upNext = upNext.filter((entry) => entry !== item);
  currentFromQueue = true;
  loadTrack(item.track, { play });
}

/** Both audio elements into Web Audio (once): the song playing goes on
 * through the app, from where it was and as it was. */
function ensureAudioGraph(): AudioGraph {
  if (audioGraph) return audioGraph;
  const graph = new AudioGraph();
  const audio = playerAudio();
  const spare = spareAudio();
  const at = audio.currentTime;
  const wasPlaying = !audio.paused;
  for (const element of [audio, spare]) {
    element.crossOrigin = "anonymous";
    graph.attach(element);
  }
  audioGraph = graph;
  // What was loaded ahead came by its signed link: it loads again in time.
  if (spare.dataset.track) emptyAudio(spare);
  if (currentTrack && audio.getAttribute("src")) {
    const token = playToken;
    audio.src = mediaUrl(currentTrack);
    audio.addEventListener(
      "loadedmetadata",
      () => {
        if (token !== playToken) return;
        audio.currentTime = at;
        if (wasPlaying) void audio.play().catch(() => {}).finally(updatePlayButton);
      },
      { once: true },
    );
  }
  applyVolume();
  return graph;
}

/** The skin kept in Ajustes' folder, as a blob URL (asked for once). */
async function winampSkinUrl(): Promise<string | null> {
  if (!winampSkin) {
    let url: string | null = null;
    try {
      const bytes = await invoke<ArrayBuffer>("winamp_skin_get");
      if (bytes.byteLength) url = URL.createObjectURL(new Blob([bytes], { type: "application/zip" }));
    } catch {
      // Webamp's own skin.
    }
    winampSkin = { url };
  }
  return winampSkin.url;
}

function winampWanted(): boolean {
  return playerWinamp && !$("#player").classList.contains("hidden");
}

/** Webamp's windows while the Winamp view is on and the player has a song;
 * hidden otherwise. And what the player does, into them. */
function followWinamp() {
  if (winampWanted()) {
    if (!winamp?.shown) void showWinamp();
  } else if (winamp?.shown) {
    winamp.hide();
  }
  winamp?.sync();
}

function showWinamp(): Promise<void> {
  winampShowing ??= (async () => {
    try {
      const graph = ensureAudioGraph();
      graph.resume();
      winamp ??= new WinampView(winampEngine, graph, parseWinampPrefs(localStorage.getItem(WINAMP_PREFS_STORAGE)));
      await winamp.show($("#winamp-anchor"), await winampSkinUrl());
      // Turned off, or the player closed, meanwhile.
      if (!winampWanted()) winamp.hide();
    } catch (error) {
      playerWinamp = false;
      saveChoice(PLAYER_VIEW_STORAGE, "modern");
      applyPlayerView();
      toast(`No se pudo abrir la vista Winamp: ${error instanceof Error ? error.message : String(error)}`, "error");
    } finally {
      winampShowing = null;
    }
  })();
  return winampShowing;
}

function applyPlayerView() {
  $("#player").classList.toggle("player-winamp", playerWinamp);
  const button = $("#player-winamp-btn");
  button.setAttribute("aria-pressed", String(playerWinamp));
  button.title = playerWinamp ? "Vista Winamp: pulsa para volver al reproductor normal" : "Vista Winamp";
  $("#player-skin-btn").classList.toggle("hidden", !playerWinamp);
  followWinamp();
}

/** The normal player, or Winamp's windows. Both play the same. */
function togglePlayerView() {
  playerWinamp = !playerWinamp;
  saveChoice(PLAYER_VIEW_STORAGE, playerWinamp ? "winamp" : "modern");
  applyPlayerView();
  announce(playerWinamp ? "Vista Winamp activada" : "Reproductor normal");
}

/** The skin button's menu (Winamp view). */
function skinMenu(): MenuEntry[] {
  return [
    { label: "Elegir skin (.wsz)…", run: () => void chooseWinampSkin() },
    { label: "Skin original de Webamp", disabled: !winampSkin?.url, run: () => void clearWinampSkin() },
    "separator",
    { label: winamp?.doubled ? "Tamaño normal" : "Tamaño doble", run: () => winamp?.toggleDoubled() },
  ];
}

async function chooseWinampSkin() {
  const picked = await open({
    multiple: false,
    directory: false,
    title: "Elegir una skin de Winamp",
    filters: [{ name: "Skins de Winamp", extensions: ["wsz", "zip"] }],
  });
  if (typeof picked !== "string") return;
  try {
    const bytes = await invoke<ArrayBuffer>("winamp_skin_set", { path: picked });
    const url = URL.createObjectURL(new Blob([bytes], { type: "application/zip" }));
    const old = winampSkin?.url;
    winampSkin = { url };
    winamp?.setSkin(url);
    if (old) URL.revokeObjectURL(old);
    toast("Skin cambiada.", "success");
  } catch (error) {
    toast(error instanceof Error ? error.message : String(error), "error");
  }
}

async function clearWinampSkin() {
  try {
    await invoke("winamp_skin_clear");
  } catch (error) {
    toast(error instanceof Error ? error.message : String(error), "error");
    return;
  }
  const old = winampSkin?.url;
  winampSkin = { url: null };
  winamp?.setSkin(null);
  if (old) URL.revokeObjectURL(old);
  toast("Vuelve la skin original de Webamp.", "success");
}

/** What Webamp's media hears of the element playing (they swap). */
function bindWinamp() {
  for (const element of [playerAudio(), spareAudio()]) {
    const playing = () => element === playerAudio();
    element.addEventListener("timeupdate", () => {
      if (playing()) winamp?.emit("timeupdate");
    });
    element.addEventListener("waiting", () => {
      if (playing()) winamp?.emit("waiting");
    });
    element.addEventListener("playing", () => {
      if (!playing()) return;
      winamp?.emit("stopWaiting");
      winamp?.emit("playing");
      winamp?.sync();
    });
    for (const type of ["pause", "loadedmetadata", "durationchange", "seeked"]) {
      element.addEventListener(type, () => {
        if (playing()) winamp?.sync();
      });
    }
  }
  // Web Audio may start suspended until a click or a key.
  const wake = () => audioGraph?.resume();
  document.addEventListener("pointerdown", wake, true);
  document.addEventListener("keydown", wake, true);
}

// ---------- Listas de reproducción propias ----------
//
// Se guardan en este equipo (localStorage, `src/playlists.ts`) por cuenta y
// servicio, y se borran al cerrar sesión. Exportar e importar M3U/M3U8 es la
// vía para llevarlas a otro equipo o cuenta; los archivos se leen y escriben
// en el backend (`playlist_read_file` / `playlist_write_file`). Reproducir
// una lista usa el mismo reproductor: es una lista por IDs, así que Aleatorio,
// Repetir, Espacio, precarga, ListenBrainz y «A continuación» siguen igual.

let playlists: Playlist[] = [];
let playlistsLoadedFor: string | null = null;
let selectedPlaylistId: string | null = null;
let playlistRenaming = false;
let playlistAddOpen = false;
let playlistAddQuery = "";
let playlistAddLoading = false;
let playlistPickTracks: PlaylistTrack[] = [];

function playlistsAccount(): { service: string; phone: string | null } {
  return { service: currentService, phone: state.session?.phone ?? null };
}

function playlistsAccountKey(account: { service: string; phone: string | null }): string {
  return `${account.service}\u0000${account.phone ?? ""}`;
}

function ensurePlaylistsLoaded() {
  const account = playlistsAccount();
  const key = playlistsAccountKey(account);
  if (playlistsLoadedFor === key) return;
  playlistsLoadedFor = key;
  try {
    const raw = localStorage.getItem(PLAYLISTS_STORAGE);
    if (!raw) {
      playlists = [];
      return;
    }
    const stored = parsePlaylistStore(raw);
    if (stored && stored.account.service === account.service && stored.account.phone === account.phone) {
      playlists = stored.playlists;
    } else {
      // Another account's (or unreadable): never show it to this session.
      playlists = [];
      localStorage.removeItem(PLAYLISTS_STORAGE);
    }
  } catch {
    playlists = [];
  }
}

function savePlaylists() {
  try {
    localStorage.setItem(PLAYLISTS_STORAGE, serializePlaylistStore(playlists, playlistsAccount()));
  } catch {
    toast("No se pudieron guardar las listas en este equipo.", "error");
  }
}

/** Called on logout: the lists are the account's data and don't stay. */
function clearPlaylistsOnLogout() {
  playlists = [];
  playlistsLoadedFor = null;
  selectedPlaylistId = null;
  playlistPickTracks = [];
  playlistRenaming = false;
  playlistAddOpen = false;
  try {
    localStorage.removeItem(PLAYLISTS_STORAGE);
  } catch {
    // Nothing kept.
  }
  hidePlaylistsModal();
  hidePlaylistPickModal();
}

function selectedPlaylist(): Playlist | null {
  return playlists.find((playlist) => playlist.id === selectedPlaylistId) ?? null;
}

function playlistTrackMeta(track: PlaylistTrack): string {
  return [track.artist, track.album].filter(Boolean).join(" — ");
}

function playlistTrackControl(
  label: string,
  glyph: IconName,
  action: string,
  focusKey: string,
  disabled: boolean,
  run: () => void,
): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "icon-btn";
  button.dataset.action = action;
  button.dataset.focusKey = focusKey;
  button.setAttribute("aria-label", label);
  button.title = label;
  button.disabled = disabled;
  button.append(icon(glyph));
  button.addEventListener("click", run);
  return button;
}

/** Keep the focus on the same control after redrawing the modal, or the
 * nearest usable one (fallbackKey) when it disappeared (a removed row). */
function restorePlaylistFocus(previous: HTMLElement | null, key: string | null, fallbackKey: string | null = null) {
  if (previous && document.contains(previous)) return;
  const controls = [...document.querySelectorAll<HTMLElement>("#playlists-modal [data-focus-key], #playlists-modal button, #playlists-modal input")];
  const usable = (el: HTMLElement) => !(el as HTMLButtonElement).disabled && el.offsetParent !== null;
  for (const candidate of [key, fallbackKey]) {
    if (!candidate) continue;
    const byKey = controls.find((el) => el.dataset.focusKey === candidate && usable(el));
    if (byKey) {
      byKey.focus();
      return;
    }
    const byId = document.getElementById(candidate);
    if (byId && usable(byId)) {
      byId.focus();
      return;
    }
  }
  const playlist = selectedPlaylist();
  const trackButtons = controls.filter((el) => el.dataset.action && usable(el));
  if (playlist && trackButtons.length) {
    trackButtons[0].focus();
    return;
  }
  const pick = selectedPlaylistId
    ? controls.find((el) => el.dataset.focusKey === `playlist:${selectedPlaylistId}` && usable(el))
    : undefined;
  (pick ?? $("#playlists-close")).focus();
}

function showPlaylistsModal() {
  ensurePlaylistsLoaded();
  if (!selectedPlaylistId || !playlists.some((playlist) => playlist.id === selectedPlaylistId)) {
    selectedPlaylistId = playlists[0]?.id ?? null;
  }
  playlistRenaming = false;
  playlistAddOpen = false;
  playlistAddQuery = "";
  playlistAddLoading = false;
  ($("#playlist-new-name") as HTMLInputElement).value = "";
  $("#playlist-new-error").textContent = "";
  $("#playlist-rename-error").textContent = "";
  $("#playlist-detail-status").textContent = "";
  $("#playlists-modal").classList.remove("hidden");
  renderPlaylistsModal();
  // Its title, as the dialog's focus manager would do: the list may have
  // tracks and restorePlaylistFocus would otherwise land on a row button.
  ($("#playlists-title") as HTMLElement).focus();
}

function hidePlaylistsModal() {
  $("#playlists-modal").classList.add("hidden");
}

function renderPlaylistsModal(options: { focusKey?: string | null; fallbackKey?: string | null } = {}) {
  ensurePlaylistsLoaded();
  if (!selectedPlaylistId || !playlists.some((playlist) => playlist.id === selectedPlaylistId)) {
    selectedPlaylistId = playlists[0]?.id ?? null;
  }
  const active = document.activeElement as HTMLElement | null;
  const previous = active && $("#playlists-modal").contains(active) ? active : null;
  const previousKey = previous?.dataset.focusKey ?? previous?.id ?? null;

  const list = $("#playlist-list");
  list.replaceChildren(
    ...playlists.map((playlist) => {
      const li = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.className = "playlist-pick";
      button.dataset.playlistId = playlist.id;
      button.dataset.focusKey = `playlist:${playlist.id}`;
      if (playlist.id === selectedPlaylistId) button.setAttribute("aria-current", "true");
      const name = document.createElement("span");
      name.textContent = playlist.name;
      const count = document.createElement("span");
      count.className = "playlist-pick-count";
      count.textContent = plural(playlist.tracks.length, "canción", "canciones");
      button.append(name, count);
      button.addEventListener("click", () => {
        selectedPlaylistId = playlist.id;
        playlistRenaming = false;
        playlistAddOpen = false;
        playlistAddQuery = "";
        document.getElementById("playlist-rename-error")!.textContent = "";
        renderPlaylistsModal();
      });
      li.append(button);
      return li;
    }),
  );
  show($("#playlist-list-empty"), playlists.length === 0);

  const playlist = selectedPlaylist();
  show($("#playlist-detail-empty"), !playlist);
  show($("#playlist-detail-body"), !!playlist);
  if (playlist) renderPlaylistDetail(playlist);
  restorePlaylistFocus(previous, options.focusKey ?? previousKey, options.fallbackKey ?? null);
}

function renderPlaylistDetail(playlist: Playlist) {
  $("#playlist-detail-title").textContent = playlist.name;
  $("#playlist-detail-count").textContent = plural(playlist.tracks.length, "canción", "canciones");
  const play = $("#playlist-play") as HTMLButtonElement;
  play.disabled = playlist.tracks.length === 0;
  play.title = playlist.tracks.length ? `Reproducir «${playlist.name}»` : "La lista no tiene canciones";
  const exportButton = $("#playlist-export-btn") as HTMLButtonElement;
  exportButton.disabled = playlist.tracks.length === 0;
  exportButton.title = playlist.tracks.length
    ? `Exportar «${playlist.name}» como M3U`
    : "La lista no tiene canciones que exportar";
  const add = $("#playlist-add-btn");
  add.setAttribute("aria-expanded", String(playlistAddOpen));
  show($("#playlist-add-panel"), playlistAddOpen);
  show($("#playlist-rename-form"), playlistRenaming);
  if (playlistRenaming) {
    const input = $("#playlist-rename-name") as HTMLInputElement;
    if (document.activeElement !== input) input.value = playlist.name;
  }
  if (playlistAddOpen) renderPlaylistAddList();

  const knownIds = allTracks.length ? new Set(allTracks.map((track) => track.id)) : null;
  const list = $("#playlist-tracks");
  list.replaceChildren(
    ...playlist.tracks.map((track, index) => {
      const li = document.createElement("li");
      li.className = "playlist-track-item";
      const name = playlistTrackTitle(track);
      const missing = !!knownIds && !knownIds.has(track.id);
      const song = document.createElement("span");
      song.className = "playlist-track-song";
      const title = document.createElement("span");
      title.textContent = name;
      title.title = track.path ?? track.name;
      song.append(title);
      const metaText = [playlistTrackMeta(track), missing ? `No disponible en ${serviceName()}` : ""].filter(Boolean).join(" — ");
      if (metaText) {
        const meta = document.createElement("span");
        meta.textContent = metaText;
        if (missing) meta.className = "playlist-track-missing";
        song.append(meta);
      }
      const key = (action: string) => `track:${index}:${action}`;
      li.append(
        song,
        playlistTrackControl(`Reproducir «${name}» en la lista`, "play", "play", key("play"), missing, () => {
          if (!missing) void playPlaylist(playlist, index);
        }),
        playlistTrackControl(`Subir «${name}» en la lista`, "arrow-up", "up", key("up"), index === 0, () =>
          movePlaylistTrackInList(playlist.id, index, -1),
        ),
        playlistTrackControl(`Bajar «${name}» en la lista`, "arrow-down", "down", key("down"), index === playlist.tracks.length - 1, () =>
          movePlaylistTrackInList(playlist.id, index, 1),
        ),
        playlistTrackControl(`Quitar «${name}» de la lista`, "x", "remove", key("remove"), false, () =>
          removeTrackFromList(playlist.id, index),
        ),
      );
      return li;
    }),
  );
  show($("#playlist-tracks-empty"), playlist.tracks.length === 0);
}

function renderPlaylistAddList() {
  const list = $("#playlist-add-list");
  const status = $("#playlist-add-status");
  if (playlistAddLoading) {
    status.textContent = "Cargando canciones…";
    list.replaceChildren();
    return;
  }
  if (!allTracks.length) {
    status.textContent = "No hay canciones en la cuenta.";
    list.replaceChildren();
    return;
  }
  const query = playlistAddQuery.trim().toLocaleLowerCase("es");
  const matched = allTracks.filter((track) => {
    if (!query) return true;
    return [playlistTrackTitle(track), track.name, track.artist, track.album, track.genre].some((value) =>
      (value ?? "").toLocaleLowerCase("es").includes(query),
    );
  });
  const shown = matched.slice(0, 80);
  status.textContent =
    matched.length === 0
      ? "Ninguna canción coincide."
      : matched.length > shown.length
        ? `Mostrando 80 de ${plural(matched.length, "canción", "canciones")}. Filtra para encontrar más.`
        : plural(matched.length, "canción", "canciones");
  list.replaceChildren(
    ...shown.map((track) => {
      const li = document.createElement("li");
      li.className = "playlist-add-item";
      const name = playlistTrackTitle(track);
      const song = document.createElement("span");
      song.className = "playlist-add-song";
      const title = document.createElement("span");
      title.textContent = name;
      song.append(title);
      const metaText = [track.artist, track.album].filter(Boolean).join(" — ");
      if (metaText) {
        const meta = document.createElement("span");
        meta.textContent = metaText;
        song.append(meta);
      }
      const add = document.createElement("button");
      add.type = "button";
      add.className = "secondary-btn";
      add.dataset.focusKey = `add:${track.id}`;
      add.dataset.action = "add";
      add.setAttribute("aria-label", `Añadir «${name}» a la lista`);
      add.textContent = "Añadir";
      add.addEventListener("click", () => addTrackToListFromPanel(track, add.dataset.focusKey!));
      li.append(song, add);
      return li;
    }),
  );
}

function submitPlaylistCreate(event: SubmitEvent) {
  event.preventDefault();
  ensurePlaylistsLoaded();
  const input = $("#playlist-new-name") as HTMLInputElement;
  const error = $("#playlist-new-error");
  const name = input.value.trim();
  const message = playlistNameError(name, playlists);
  if (message) {
    error.textContent = message;
    input.focus();
    return;
  }
  const created = createPlaylist(playlists, name);
  playlists = created.playlists;
  savePlaylists();
  selectedPlaylistId = created.playlist.id;
  playlistRenaming = false;
  playlistAddOpen = false;
  input.value = "";
  error.textContent = "";
  renderPlaylistsModal({ focusKey: `playlist:${created.playlist.id}` });
  toast(`Lista «${created.playlist.name}» creada`, "success");
  announce(`Lista «${created.playlist.name}» creada`);
}

function startPlaylistRename() {
  const playlist = selectedPlaylist();
  if (!playlist) return;
  playlistRenaming = true;
  $("#playlist-rename-error").textContent = "";
  renderPlaylistsModal();
  const input = $("#playlist-rename-name") as HTMLInputElement;
  input.value = playlist.name;
  input.focus();
  input.setSelectionRange(0, input.value.length);
}

function cancelPlaylistRename() {
  playlistRenaming = false;
  $("#playlist-rename-error").textContent = "";
  renderPlaylistsModal({ focusKey: "playlist-rename-btn" });
}

function submitPlaylistRename(event: SubmitEvent) {
  event.preventDefault();
  const playlist = selectedPlaylist();
  if (!playlist) return;
  const input = $("#playlist-rename-name") as HTMLInputElement;
  const error = $("#playlist-rename-error");
  const name = input.value.trim();
  const message = playlistNameError(name, playlists, playlist.id);
  if (message) {
    error.textContent = message;
    input.focus();
    return;
  }
  if (name !== playlist.name) {
    playlists = renamePlaylist(playlists, playlist.id, name);
    savePlaylists();
    toast(`Lista renombrada a «${name}»`, "success");
    announce(`Lista renombrada a «${name}»`);
  }
  playlistRenaming = false;
  error.textContent = "";
  renderPlaylistsModal({ focusKey: "playlist-rename-btn" });
}

async function deleteSelectedPlaylist() {
  const playlist = selectedPlaylist();
  if (!playlist) return;
  const ok = await confirmAction(
    `¿Borrar la lista «${playlist.name}»? Se quitará de este equipo; las canciones siguen en ${serviceName()}.`,
    { title: "Borrar lista de reproducción", ok: "Borrar lista" },
  );
  if (!ok) return;
  const index = playlists.findIndex((item) => item.id === playlist.id);
  playlists = deletePlaylist(playlists, playlist.id);
  savePlaylists();
  selectedPlaylistId = playlists[Math.min(Math.max(index, 0), playlists.length - 1)]?.id ?? null;
  playlistRenaming = false;
  playlistAddOpen = false;
  renderPlaylistsModal();
  toast(`Lista «${playlist.name}» borrada`, "success");
  announce(`Lista «${playlist.name}» borrada`);
}

function movePlaylistTrackInList(playlistId: string, index: number, delta: number) {
  const playlist = playlists.find((item) => item.id === playlistId);
  if (!playlist) return;
  const to = index + delta;
  if (to < 0 || to >= playlist.tracks.length) return;
  const moved = playlist.tracks[index];
  playlists = movePlaylistTrack(playlists, playlistId, index, to);
  savePlaylists();
  const action = delta < 0 ? "up" : "down";
  // The moved button may be disabled at the new edge: fall back to the other
  // direction, then to play.
  renderPlaylistsModal({
    focusKey: `track:${to}:${action}`,
    fallbackKey: `track:${to}:${delta < 0 ? "down" : "up"}`,
  });
  if (moved) announce(`«${playlistTrackTitle(moved)}», ${to + 1} de ${playlist.tracks.length}`);
}

function removeTrackFromList(playlistId: string, index: number) {
  const playlist = playlists.find((item) => item.id === playlistId);
  if (!playlist) return;
  const removed = playlist.tracks[index];
  if (!removed) return;
  playlists = removePlaylistTrack(playlists, playlistId, index);
  savePlaylists();
  const remaining = playlists.find((item) => item.id === playlistId)?.tracks.length ?? 0;
  const nextIndex = Math.min(index, Math.max(0, remaining - 1));
  renderPlaylistsModal({
    focusKey: remaining > 0 ? `track:${nextIndex}:remove` : "playlist-add-btn",
  });
  announce(`«${playlistTrackTitle(removed)}» quitada de la lista`);
}

function addTrackToListFromPanel(track: Track, focusKey: string) {
  const playlist = selectedPlaylist();
  if (!playlist) return;
  ensurePlaylistsLoaded();
  if (playlist.tracks.some((item) => item.id === track.id)) {
    toast(`«${playlistTrackTitle(track)}» ya está en «${playlist.name}».`, "info");
    renderPlaylistsModal({ focusKey });
    return;
  }
  playlists = addTracksToPlaylist(playlists, playlist.id, [playlistTrackFromTrack(track)]);
  savePlaylists();
  renderPlaylistsModal({ focusKey });
  announce(`«${playlistTrackTitle(track)}» añadida a «${playlist.name}»`);
}

function togglePlaylistAddPanel() {
  const playlist = selectedPlaylist();
  if (!playlist) return;
  playlistAddOpen = !playlistAddOpen;
  playlistAddQuery = "";
  const search = $("#playlist-add-search") as HTMLInputElement;
  search.value = "";
  renderPlaylistsModal();
  if (playlistAddOpen) {
    search.focus();
    if (!allTracks.length && !playlistAddLoading) {
      playlistAddLoading = true;
      renderPlaylistsModal();
      void fetchTracks().finally(() => {
        playlistAddLoading = false;
        if (!$("#playlists-modal").classList.contains("hidden")) renderPlaylistsModal();
      });
    }
  } else {
    $("#playlist-add-btn").focus();
  }
}

/** Play a playlist through the normal player, from `startIndex` (its position
 * in the playlist, duplicates included). */
async function playPlaylist(playlist: Playlist, startIndex = 0) {
  const ids = playlist.tracks.map((track) => track.id);
  if (!ids.length) return;
  const found = await tracksOf({ kind: "ids", ids });
  if (!found.length) return;
  const safeIndex = Math.max(0, Math.min(startIndex, playlist.tracks.length - 1));
  const startTrack = playlist.tracks[safeIndex];
  const before = playlist.tracks.slice(0, safeIndex).filter((track) => track.id === startTrack.id).length;
  let seen = -1;
  let foundIndex = -1;
  found.forEach((track, index) => {
    if (track.id === startTrack.id) {
      seen += 1;
      if (seen === before) foundIndex = index;
    }
  });
  if (foundIndex < 0) foundIndex = 0;
  startList({ kind: "ids", ids }, found, foundIndex, `la lista «${playlist.name}»`);
  if (!$("#playlists-modal").classList.contains("hidden")) hidePlaylistsModal();
  announce(`Reproduciendo la lista «${playlist.name}»`);
}

async function exportPlaylist(playlist: Playlist) {
  if (!playlist.tracks.length) return;
  const base = playlist.name.replace(/[\\/:*?"<>|]/g, "_").trim() || "lista";
  const dest = await save({
    title: "Exportar lista como M3U",
    defaultPath: `${base}.m3u8`,
    filters: [{ name: "Lista M3U8", extensions: ["m3u8"] }],
  });
  if (!dest) return;
  try {
    const savedTo = await invoke<string>("playlist_write_file", { path: dest, contents: toM3u(playlist) });
    toast(`Lista exportada en ${savedTo || dest}.`, "success", 8000);
  } catch (error) {
    reportError(error);
  }
}

async function importPlaylist() {
  ensurePlaylistsLoaded();
  const picked = await open({
    title: "Importar lista M3U",
    multiple: false,
    filters: [{ name: "Listas M3U/M3U8", extensions: ["m3u", "m3u8", "M3U", "M3U8"] }],
  });
  if (!picked || Array.isArray(picked)) return;
  let text: string;
  try {
    text = await invoke<string>("playlist_read_file", { path: picked });
  } catch (error) {
    reportError(error);
    return;
  }
  const parsed = parseM3u(text);
  if (!parsed.entries.length) {
    toast("El archivo no tiene canciones M3U que importar.", "error", 8000);
    return;
  }
  if (!allTracks.length) {
    const ok = await fetchTracks();
    if (!ok) return;
  }
  const resolved = resolveM3u(parsed.entries, allTracks);
  if (!resolved.tracks.length) {
    toast(`No se encontró ninguna canción de esa lista en ${serviceName()}.`, "error", 9000);
    return;
  }
  const name = uniquePlaylistName(playlists, playlistNameFromPath(picked));
  const created = createPlaylist(playlists, name);
  playlists = addTracksToPlaylist(created.playlists, created.playlist.id, resolved.tracks);
  savePlaylists();
  selectedPlaylistId = created.playlist.id;
  playlistRenaming = false;
  playlistAddOpen = false;
  playlistAddLoading = false;
  renderPlaylistsModal({ focusKey: `playlist:${created.playlist.id}` });
  const skipped = resolved.unmatched.length + parsed.ignored;
  const done = `${plural(resolved.tracks.length, "canción añadida", "canciones añadidas")} a «${name}».`;
  const rest = skipped
    ? ` ${plural(skipped, "entrada omitida", "entradas omitidas")}: no están en ${serviceName()} o no se pudieron leer.`
    : "";
  toast(`${done}${rest}`, skipped ? "info" : "success", skipped ? 9000 : 6000);
  announce(`${done}${rest}`);
}

function renderPlaylistPicker() {
  const list = $("#playlist-pick-list");
  list.replaceChildren(
    ...playlists.map((playlist) => {
      const li = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.className = "playlist-pick";
      button.dataset.focusKey = `pick:${playlist.id}`;
      const name = document.createElement("span");
      name.textContent = playlist.name;
      const count = document.createElement("span");
      count.className = "playlist-pick-count";
      count.textContent = plural(playlist.tracks.length, "canción", "canciones");
      button.append(name, count);
      button.addEventListener("click", () => addPickedToPlaylist(playlist.id));
      li.append(button);
      return li;
    }),
  );
  show($("#playlist-pick-empty"), playlists.length === 0);
}

function openPlaylistPicker(tracks: (Track | PlaylistTrack)[]) {
  ensurePlaylistsLoaded();
  playlistPickTracks = tracks.map((track) => playlistTrackFromTrack(track));
  if (!playlistPickTracks.length) return;
  const count = playlistPickTracks.length;
  $("#playlist-pick-what").textContent =
    count === 1
      ? `¿A qué lista añadir «${playlistTrackTitle(playlistPickTracks[0])}»?`
      : `¿A qué lista añadir ${plural(count, "canción", "canciones")}?`;
  ($("#playlist-pick-new") as HTMLInputElement).value = "";
  $("#playlist-pick-error").textContent = "";
  renderPlaylistPicker();
  $("#playlist-pick-modal").classList.remove("hidden");
}

function hidePlaylistPickModal() {
  $("#playlist-pick-modal").classList.add("hidden");
  playlistPickTracks = [];
  $("#playlist-pick-error").textContent = "";
}

function addPickedToPlaylist(playlistId: string) {
  const playlist = playlists.find((item) => item.id === playlistId);
  if (!playlist || !playlistPickTracks.length) return;
  const tracks = playlistPickTracks;
  const before = playlist.tracks.length;
  const name = playlist.name;
  playlists = addTracksToPlaylist(playlists, playlistId, tracks);
  savePlaylists();
  hidePlaylistPickModal();
  const added = (playlists.find((item) => item.id === playlistId)?.tracks.length ?? before) - before;
  const what =
    added === 0
      ? `Ya estaba${tracks.length === 1 ? "" : "n"} en «${name}»`
      : added === 1
        ? `«${playlistTrackTitle(tracks.find((track) => !playlist.tracks.some((have) => have.id === track.id)) ?? tracks[0])}» añadida a «${name}»`
        : `${plural(added, "canción añadida", "canciones añadidas")} a «${name}»`;
  toast(`${what}.`, "success");
  announce(what);
  if (!$("#playlists-modal").classList.contains("hidden")) renderPlaylistsModal();
}

function submitPlaylistPick(event: SubmitEvent) {
  event.preventDefault();
  if (!playlistPickTracks.length) return;
  const input = $("#playlist-pick-new") as HTMLInputElement;
  const error = $("#playlist-pick-error");
  const name = input.value.trim();
  const message = playlistNameError(name, playlists);
  if (message) {
    error.textContent = message;
    input.focus();
    return;
  }
  const tracks = playlistPickTracks;
  const count = tracks.length;
  const created = createPlaylist(playlists, name);
  playlists = addTracksToPlaylist(created.playlists, created.playlist.id, tracks);
  savePlaylists();
  hidePlaylistPickModal();
  const what = count === 1 ? `«${playlistTrackTitle(tracks[0])}» añadida` : `${plural(count, "canción añadida", "canciones añadidas")}`;
  toast(`${what} a «${created.playlist.name}».`, "success");
  announce(`${what} a «${created.playlist.name}»`);
}

/** From selected songs (in their order on screen) to the playlist picker. */
async function pickPlaylistForFiles(files: FileEntry[]) {
  const ids = files.flatMap((entry) => (entry.file.normal_id !== null ? [entry.file.normal_id] : []));
  const found = await tracksOf({ kind: "ids", ids });
  if (!found.length) return;
  if (found.length < files.length) {
    toast(
      `${plural(files.length - found.length, "archivo no se puede", "archivos no se pueden")} reproducir aquí (por ejemplo .flac u .ogg).`,
      "info",
      8000,
    );
  }
  openPlaylistPicker(found);
}

async function pickPlaylistForSource(source: TrackSource) {
  const found = await tracksOf(source);
  if (found.length) openPlaylistPicker(found);
}

function bindPlaylists() {
  $("#playlists-close").addEventListener("click", hidePlaylistsModal);
  $("#playlist-create-form").addEventListener("submit", submitPlaylistCreate);
  $("#playlist-import-btn").addEventListener("click", () => void importPlaylist());
  $("#playlist-play").addEventListener("click", () => {
    const playlist = selectedPlaylist();
    if (playlist) void playPlaylist(playlist, 0);
  });
  $("#playlist-add-btn").addEventListener("click", togglePlaylistAddPanel);
  $("#playlist-add-search").addEventListener("input", (event) => {
    playlistAddQuery = (event.target as HTMLInputElement).value;
    renderPlaylistAddList();
  });
  $("#playlist-rename-btn").addEventListener("click", startPlaylistRename);
  $("#playlist-rename-cancel").addEventListener("click", cancelPlaylistRename);
  $("#playlist-rename-form").addEventListener("submit", submitPlaylistRename);
  $("#playlist-export-btn").addEventListener("click", () => {
    const playlist = selectedPlaylist();
    if (playlist) void exportPlaylist(playlist);
  });
  $("#playlist-delete-btn").addEventListener("click", () => void deleteSelectedPlaylist());
  $("#playlist-pick-cancel").addEventListener("click", hidePlaylistPickModal);
  $("#playlist-pick-form").addEventListener("submit", submitPlaylistPick);
}

function bindLabelViews() {
  bindPlayer();
  bindPlaylists();
  bindViewer();
  bindGridSize();
  for (const button of document.querySelectorAll<HTMLButtonElement>("#layout-toggle button")) {
    button.addEventListener("click", () => setLayout(button.dataset.layout === "list" ? "list" : "grid"));
  }
  $("#slideshow-btn").addEventListener("click", () => void openSlideshow());
  for (const button of document.querySelectorAll<HTMLButtonElement>("#view-toggle button")) {
    button.addEventListener("click", () => setPlacesView(button.dataset.view === "map" ? "map" : "list"));
  }
  for (const button of document.querySelectorAll<HTMLButtonElement>("#music-toggle button")) {
    button.addEventListener("click", () =>
      setMusicView(MUSIC_VIEWS.find((view) => view === button.dataset.view) ?? "songs"),
    );
  }
  for (const button of document.querySelectorAll<HTMLButtonElement>("#camera-grouping button")) {
    button.addEventListener("click", () =>
      setCameraGrouping(PHOTO_GROUPINGS.find((grouping) => grouping === button.dataset.grouping) ?? "months"),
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
  // The list has the focus (its selection in the accent), on this row.
  const row = rowByKey.get(entry.key);
  if (row && !row.contains(document.activeElement)) row.focus({ preventScroll: true });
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

/** Arrow keys: move the selection and the focus one row (`step` ±1), or to
 * the first or last (±Infinity); with Shift, extend the selection. A
 * virtual row (a year, an album) takes the cursor, not the selection. */
function moveSelection(step: number, extend: boolean) {
  const keys = cursorKeys();
  if (!keys.length) return;
  const from = state.cursor ? keys.indexOf(state.cursor) : -1;
  // From nowhere, ↓ goes to the first row and ↑ to the last.
  const base = from < 0 ? (step > 0 ? -1 : keys.length) : from;
  const next = Math.max(0, Math.min(keys.length - 1, base + step));
  const key = keys[next];
  const virtual = entryOf(key)?.kind === "virtual";
  state.cursor = key;
  if (extend && state.anchor && !virtual) {
    selectRange(state.anchor, key, false);
  } else {
    state.selected = new Set([key]);
    state.anchor = virtual ? null : key;
  }
  if (!rowByKey.has(key)) {
    state.visibleLimit = Math.max(state.visibleLimit + PAGE, next + 1);
    renderListing();
  } else {
    updateSelection();
  }
  const row = rowByKey.get(key);
  row?.scrollIntoView({ block: "nearest" });
  row?.focus({ preventScroll: true });
}

/** What the status bar says with nothing selected: what the view has. */
const status = { listing: "" };

/** Reflect the selection on the rows on screen and in the status bar. */
function updateSelection() {
  // The list's one Tab stop: the cursor's row, or the first.
  const stop = (state.cursor && rowByKey.get(state.cursor)) || rowByKey.values().next().value;
  for (const [key, tr] of rowByKey) {
    const selected = state.selected.has(key);
    tr.classList.toggle("selected", selected);
    tr.setAttribute("aria-selected", String(selected));
    tr.tabIndex = tr === stop ? 0 : -1;
    const box = tr.querySelector<HTMLInputElement>(".col-check input");
    if (box) box.checked = selected;
  }
  if (gridShown) photoGrid?.refreshSelection();

  const selectable = selectableKeys();
  const chosen = selectable.filter((key) => state.selected.has(key)).length;
  const selectAllBox = $("#select-all") as HTMLInputElement;
  selectAllBox.checked = selectable.length > 0 && chosen === selectable.length;
  selectAllBox.indeterminate = chosen > 0 && chosen < selectable.length;
  selectAllBox.disabled = selectable.length === 0;

  const kind = viewKind();
  const entries: Entry[] =
    kind === "trash" ? selectedTrash() : kind === "shares" ? selectedShares() : selectedEntries();
  // The buttons that had the focus may go: it stays in the status bar's
  // place, on the list.
  const bar = $("#selection-bar");
  const hadFocus = bar.contains(document.activeElement);
  bar.classList.toggle("hidden", !entries.length);
  const show = (id: string, shown: boolean) => $(id).classList.toggle("hidden", !shown);
  for (const id of ["#selection-download", "#selection-move", "#selection-trash"]) show(id, kind === "files");
  // Inside a person, with photos selected: «Es otra persona…», «No es esta persona».
  const person = kind === "files" && !!personShown() && entries.length > 0 && entries.every((entry) => entry.kind === "file");
  for (const id of ["#selection-other-person", "#selection-not-person"]) {
    show(id, person);
    ($(id) as HTMLButtonElement).disabled = peopleBusy;
  }
  // ⋯ only when it has something (several folders: nothing beyond the bar's).
  show("#selection-more", kind === "files" && entries.length > 0 && selectionMoreMenu().length > 0);
  show("#selection-restore", kind === "trash");
  show("#selection-delete", kind === "trash");
  show("#selection-copy-link", kind === "shares");
  show("#selection-unshare", kind === "shares");
  if (hadFocus && !entries.length) focusView();
  renderStatus(entries);
  if (!entries.length) return;
  // Folders download with everything in them.
  ($("#selection-download") as HTMLButtonElement).disabled = false;
  for (const id of ["#selection-restore", "#selection-delete"]) {
    ($(id) as HTMLButtonElement).disabled = trash.busy;
  }
  renderTrashButtons();
  ($("#selection-unshare") as HTMLButtonElement).disabled = links.busy;
  setText($("#selection-copy-link-text"), entries.length > 1 ? "Copiar enlaces" : "Copiar enlace");
}

/** The status bar's text: «4 seleccionados de 64 · 1,21 GB», or what the
 * view has («3 carpetas · 61 archivos») when nothing is selected. */
function renderStatus(entries: Entry[]) {
  const text = $("#status-text");
  // Nothing to say (no session, no listing): no bar.
  $("#statusbar").classList.toggle("hidden", !entries.length && !status.listing);
  if (!entries.length) {
    if (text.textContent !== status.listing || text.childElementCount) text.textContent = status.listing;
    return;
  }
  const kind = viewKind();
  const count = document.createElement("strong");
  count.textContent = plural(entries.length, "seleccionado", "seleccionados");
  const parts = [` de ${selectableKeys().length.toLocaleString("es-ES")}`];
  if (kind !== "shares") parts.push(` · ${formatSize(entries.reduce((sum, entry) => sum + sizeOf(entry), 0))}`);
  text.replaceChildren(count, parts.join(""));
}

function openEntry(entry: Entry) {
  if (entry.kind === "trash") return;
  if (entry.kind === "share") {
    openSharedFolder(entry.link);
    return;
  }
  if (entry.kind === "virtual") openVirtualFolder(entry.folder);
  else if (entry.kind === "folder") openFolder(entry.folder);
  else if (inMusic() || isAudio(entry.file)) void playFile(entry.file);
  else if (previewable(entry.file)) openViewer(entry.file);
  else void downloadFiles([entry.file]);
}

/** Enter: open a single selected folder, or download the selected files;
 * on a virtual row (a year, an album, a person), open it. */
function openSelection() {
  const cursor = entryOf(state.cursor);
  if (cursor?.kind === "virtual" && state.selected.has(cursor.key)) {
    openEntry(cursor);
    return;
  }
  const shares = selectedShares();
  if (shares.length === 1) {
    openSharedFolder(shares[0].link);
    return;
  }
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

/** Where the focus goes back when a menu opened with the keyboard closes. */
let menuReturnFocus: HTMLElement | null = null;
/** The button that opened the menu: `aria-expanded` while it is open. */
let menuButton: HTMLElement | null = null;

/** Show a menu at x, y. With `returnFocus` (opened with the keyboard), the
 * focus goes into it, and back there when it closes. */
function showMenu(entries: MenuEntry[], x: number, y: number, returnFocus?: HTMLElement) {
  const menu = $("#menu");
  if (menuButton) menuButton.setAttribute("aria-expanded", "false");
  menuButton = null;
  menuReturnFocus = returnFocus ?? null;
  menu.replaceChildren();
  // A column for the icons only when some item has one.
  const icons = entries.some((entry) => entry !== "separator" && entry.icon);
  menu.classList.toggle("with-icons", icons);
  for (const entry of entries) {
    if (entry === "separator") {
      const separator = document.createElement("div");
      separator.className = "menu-separator";
      separator.setAttribute("role", "separator");
      menu.appendChild(separator);
      continue;
    }
    const item = document.createElement("button");
    item.type = "button";
    item.className = `menu-item${entry.danger ? " danger" : ""}`;
    item.setAttribute("role", "menuitem");
    item.tabIndex = -1;
    item.disabled = !!entry.disabled;
    if (icons) {
      const slot = document.createElement("span");
      slot.className = "menu-icon";
      if (entry.icon) slot.appendChild(icon(entry.icon));
      item.appendChild(slot);
    }
    const label = document.createElement("span");
    label.className = "menu-label";
    label.textContent = entry.label;
    item.appendChild(label);
    if (entry.hint) {
      // The shortcut for the eye; a screen reader has it apart from the name.
      const hint = document.createElement("span");
      hint.className = "menu-hint";
      hint.setAttribute("aria-hidden", "true");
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
  if (returnFocus) menu.querySelector<HTMLButtonElement>(".menu-item:not(:disabled)")?.focus();
}

/** A menu button's menu: under it (over it if it doesn't fit, as the status
 * bar's), lined up with its left or right edge. The focus goes into it when
 * it was opened with the keyboard, and always back to the button. */
function showMenuFrom(button: HTMLElement, entries: MenuEntry[], align: "start" | "end", keyboard: boolean) {
  showMenu(entries, 0, 0, button);
  const menu = $("#menu");
  const anchor = button.getBoundingClientRect();
  const rect = menu.getBoundingClientRect();
  const below = anchor.bottom + 4 + rect.height <= window.innerHeight - 8;
  const x = align === "start" ? anchor.left : anchor.right - rect.width;
  menu.style.left = `${Math.max(8, Math.min(x, window.innerWidth - rect.width - 8))}px`;
  menu.style.top = `${Math.max(8, below ? anchor.bottom + 4 : anchor.top - 4 - rect.height)}px`;
  menuButton = button;
  button.setAttribute("aria-expanded", "true");
  // Opened with the mouse, the focus stays on the button (↓ goes in).
  if (!keyboard) button.focus({ preventScroll: true });
}

function hideMenu() {
  const menu = $("#menu");
  menu.classList.add("hidden");
  menuButton?.setAttribute("aria-expanded", "false");
  menuButton = null;
  const back = menuReturnFocus;
  menuReturnFocus = null;
  // Back where it was, unless the focus went somewhere on purpose.
  if (back && document.contains(back) && (menu.contains(document.activeElement) || document.activeElement === document.body)) {
    back.focus();
  }
}

function menuOpen(): boolean {
  return !$("#menu").classList.contains("hidden");
}

/** ↓ ↑ (round), Inicio and Fin in a menu. From outside it, ↓ goes to the
 * first item and ↑ to the last. */
function moveMenuFocus(step: number) {
  const items = [...document.querySelectorAll<HTMLButtonElement>("#menu .menu-item:not(:disabled)")];
  if (!items.length) return;
  const index = items.indexOf(document.activeElement as HTMLButtonElement);
  if (Math.abs(step) === Infinity) items[step > 0 ? items.length - 1 : 0].focus();
  else if (index < 0) items[step > 0 ? 0 : items.length - 1].focus();
  else items[(index + step + items.length) % items.length].focus();
}

function selectionMenu(): MenuEntry[] {
  const entries = selectedEntries();
  const files = entries.filter((entry): entry is FileEntry => entry.kind === "file");
  const items: MenuEntry[] = [];
  if (entries.length === 1 && entries[0].kind === "folder") {
    const folder = entries[0];
    items.push({ label: "Abrir", icon: "folder-open", hint: "↩", run: () => openEntry(folder) });
  }
  if (files.length === 1 && previewable(files[0].file) && !inMusic()) {
    const file = files[0].file;
    items.push({ label: "Vista previa", icon: "eye", hint: "Espacio", run: () => openViewer(file) });
  }
  if (files.length === 1 && (inMusic() || isAudio(files[0].file))) {
    items.push({ label: "Reproducir", icon: "play", hint: "↩", run: () => void playFile(files[0].file) });
  }
  // Songs only (one or several): to «A continuación».
  const songFiles =
    files.length && files.length === entries.length && files.every((entry) => inMusic() || isAudio(entry.file));
  if (songFiles) {
    items.push(...upNextMenu((where) => void queueFiles(files, where)));
    items.push({
      label: "Añadir a lista de reproducción…",
      icon: "list-plus",
      run: () => void pickPlaylistForFiles(files),
    });
  }
  // A file of a view that gathers them (Recientes, Documentos, a search): its folder.
  if (entries.length === 1 && files.length === 1 && files[0].file.folder_path != null) {
    const file = files[0].file;
    items.push({ label: "Mostrar en su carpeta", icon: "folder-open", run: () => showInFolder(file) });
  }
  const folders = entries.length - files.length;
  if (entries.length) {
    items.push({
      icon: "download",
      inBar: true,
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
  // Inside a person: its photos are someone else, or nobody it knows.
  if (personShown() && files.length && files.length === entries.length) {
    items.push(...personPhotosMenu(files), "separator");
  }
  if (entries.length === 1) {
    const entry = entries[0];
    const why = cantAddress(entry);
    const whyRename = cantRename(entry);
    items.push({ label: "Renombrar…", icon: "pencil", disabled: !!whyRename, run: () => openRename(entry) });
    items.push({ label: "Compartir enlace…", icon: "link", disabled: !!why, run: () => void shareEntry(entry) });
    const pin = entry.kind === "folder" ? folderPin(entry) : null;
    if (pin) {
      items.push(
        pinOf(pin.id)
          ? { label: "Quitar de la barra lateral", icon: "pin-off", run: () => unpinFolder(pin.id) }
          : { label: "Añadir a la barra lateral", icon: "pin", run: () => pinFolder(pin) },
      );
    }
  }
  if (entries.length) {
    items.push({ label: "Mover a…", icon: "folder-input", inBar: true, run: () => void openMove(entries) });
    // Files and folders copy on O2's side (`cp`, `cp -r` for a folder).
    const why = entries.map(cantAddress).find((reason) => reason != null);
    items.push({
      label: "Copiar a…",
      icon: "copy",
      disabled: !!why,
      run: () => void openMove(entries, "copy"),
    });
    items.push("separator");
  }
  items.push({
    label: "Mover a la papelera",
    icon: "trash-2",
    hint: SHORTCUT.trash,
    danger: true,
    inBar: true,
    run: () => void trashEntries(entries),
  });
  return items;
}

/** The status bar's ⋯: the selection's menu without what the bar already
 * has (Descargar, Mover a…, the trash). */
function selectionMoreMenu(): MenuEntry[] {
  const items = selectionMenu().filter((entry) => entry === "separator" || !entry.inBar);
  // No separators at the ends, nor two in a row.
  return items.filter(
    (entry, index) =>
      entry !== "separator" || (index > 0 && index < items.length - 1 && items[index + 1] !== "separator"),
  );
}

/** Where O2 groups by itself: "labels" (nothing goes in), "media" (uploads
 * go to the root), or null for folders. */
function groupedView(): "labels" | "media" | null {
  const view = currentCrumb().virtual ?? "";
  // Papelera and Enlaces: nothing goes in either.
  if (view === TRASH_VIEW || view === SHARES_VIEW) return "labels";
  // A folder, album, artist or genre of Música only shows songs: nothing is uploaded into it.
  if (
    view.startsWith("label") ||
    view.startsWith(MUSIC_FOLDER) ||
    view.startsWith(MUSIC_ALBUM) ||
    view.startsWith(MUSIC_ARTIST) ||
    view.startsWith(MUSIC_GENRE)
  ) {
    return "labels";
  }
  // Recientes and Inicio too: uploads go to the root, and come out first in
  // what came last.
  if (view.startsWith("media:") || view === RECENT.virtual || view === HOME.virtual) return "media";
  // Search results: nothing goes in.
  if (view.startsWith(SEARCH)) return "labels";
  return null;
}

/** What «Subir» offers here (also the list's background menu): files,
 * folders, Fotos, and a new folder where folders can be made. The same
 * everywhere «Subir» shows: in a view that is no folder (Inicio, Recientes,
 * Música, Documentos, Cámara) it all goes to the root, as files do. */
function uploadMenu(): MenuEntry[] {
  const items: MenuEntry[] = [
    { label: "Archivos…", icon: "file-up", run: () => void chooseFiles(false) },
    { label: "Carpeta…", icon: "folder-up", run: () => void chooseFiles(true) },
    { label: "Carpeta como .zip…", icon: "file-archive", run: () => void chooseZipFolders() },
    { label: "Sincronizar carpeta…", icon: "folder-sync", run: () => void chooseSyncFolder() },
  ];
  if (state.photos.available) items.push("separator", { label: "Desde Fotos…", icon: "image", run: () => void openPhotos() });
  if (!groupedView()) {
    items.push("separator", { label: "Nueva carpeta…", icon: "folder-plus", hint: SHORTCUT.newFolder, run: () => createFolder() });
  }
  return items;
}

function backgroundMenu(): MenuEntry[] {
  const refreshItem: MenuEntry = {
    label: "Recargar",
    icon: "rotate-cw",
    hint: SHORTCUT.refresh,
    run: () => void refresh({ fresh: true }),
  };
  if (viewKind() === "trash") {
    return [
      { label: "Vaciar papelera…", icon: "trash-2", danger: true, disabled: !state.listing?.trash?.items.length, run: () => void emptyTrash() },
      "separator",
      refreshItem,
    ];
  }
  const grouped = groupedView();
  if (grouped === "labels") return [refreshItem];
  // The uploads of «Subir» (to the root where the view is no folder).
  const items: MenuEntry[] = [
    { label: "Subir archivos…", icon: "file-up", run: () => void chooseFiles(false) },
    { label: "Subir carpeta…", icon: "folder-up", run: () => void chooseFiles(true) },
    { label: "Subir carpeta como .zip…", icon: "file-archive", run: () => void chooseZipFolders() },
    { label: "Sincronizar carpeta…", icon: "folder-sync", run: () => void chooseSyncFolder() },
  ];
  if (state.photos.available) {
    items.push({ label: "Subir desde Fotos…", icon: "image", run: () => void openPhotos() });
  }
  if (!grouped) {
    items.push({ label: "Nueva carpeta…", icon: "folder-plus", hint: SHORTCUT.newFolder, run: () => createFolder() });
    // The folder on show, to the sidebar (or out of it).
    const here = currentFolderPin();
    if (here) {
      items.push(
        "separator",
        pinOf(here.id)
          ? { label: "Quitar de la barra lateral", icon: "pin-off", run: () => unpinFolder(here.id) }
          : { label: "Añadir a la barra lateral", icon: "pin", run: () => pinFolder(here) },
      );
    }
  }
  items.push("separator", refreshItem);
  return items;
}

/** The menu of what is selected, by the kind of view. */
function viewSelectionMenu(): MenuEntry[] {
  const kind = viewKind();
  return kind === "trash" ? trashMenu() : kind === "shares" ? sharesMenu() : selectionMenu();
}

/** A row's menu: a virtual row's (open it), or the selection's, with the
 * row in it (it alone, if it wasn't). */
function rowMenu(entry: Entry): MenuEntry[] {
  if (entry.kind === "virtual") {
    if (isPerson(entry)) return personMenu(entry);
    const open: MenuEntry = { label: "Abrir", icon: "folder-open", hint: "↩", run: () => openEntry(entry) };
    // An album or a folder of Música: played, or to «A continuación».
    const source = musicRowSource(entry);
    if (!source) return [open];
    return [
      open,
      "separator",
      { label: "Reproducir", icon: "play", run: () => void playSource(source) },
      ...upNextMenu((where) => void queueSource(source, where)),
      {
        label: "Añadir a lista de reproducción…",
        icon: "list-plus",
        run: () => void pickPlaylistForSource(source),
      },
    ];
  }
  if (!state.selected.has(entry.key)) {
    state.selected = new Set([entry.key]);
    state.anchor = entry.key;
    state.cursor = entry.key;
    updateSelection();
  }
  return viewSelectionMenu();
}

function onRowContextMenu(event: MouseEvent, entry: Entry) {
  event.preventDefault();
  event.stopPropagation();
  showMenu(rowMenu(entry), event.clientX, event.clientY);
}

/** Mayús+F10 or the menu key on a row: its menu, under its name, with the
 * focus in it (and back on the row when it closes). */
function openRowMenu(row: HTMLTableRowElement) {
  const entry = entryOf(row.dataset.key ?? null);
  if (!entry) return;
  state.cursor = entry.key;
  const items = rowMenu(entry);
  const name = row.querySelector(".name-text")?.getBoundingClientRect() ?? row.getBoundingClientRect();
  showMenu(items, name.left, name.bottom + 2, row);
}

/** Mayús+F10 on a cell of the grid: its menu, over its lower part, with the
 * focus in it (and back on the cell when it closes). */
function openCellMenu(index: number) {
  const entry = gridItems[index]?.entry;
  if (!entry || !photoGrid) return;
  state.cursor = entry.key;
  const items = rowMenu(entry);
  photoGrid.focus(index);
  const cell = photoGrid.cellOf(index);
  const rect = cell?.getBoundingClientRect();
  showMenu(items, (rect?.left ?? 0) + 12, (rect?.top ?? 0) + Math.min(rect?.height ?? 0, 48), cell ?? undefined);
}

/** The entry of the focused row or cell, if the focus is on one. */
function focusedEntry(target: HTMLElement | null): Entry | undefined {
  const row = target?.closest<HTMLTableRowElement>("#file-list tr.row");
  if (row) return entryOf(row.dataset.key ?? null);
  const index = photoGrid?.indexOf(target) ?? -1;
  return index >= 0 ? gridItems[index]?.entry : undefined;
}

/** Papelera's menu for what is selected. */
function trashMenu(): MenuEntry[] {
  const entries = selectedTrash();
  const many = entries.length > 1 ? ` ${entries.length}` : "";
  return [
    { label: `Restaurar${many}`, icon: "rotate-ccw", disabled: trash.busy, run: () => void restoreTrash(entries) },
    "separator",
    { label: `Borrar${many} para siempre…`, icon: "trash-2", danger: true, disabled: trash.busy, run: () => void deleteTrash(entries) },
  ];
}

/** Enlaces compartidos' menu for what is selected. */
function sharesMenu(): MenuEntry[] {
  const entries = selectedShares();
  const items: MenuEntry[] = [];
  if (entries.length === 1 && entries[0].link.folder) {
    items.push({ label: "Abrir la carpeta", icon: "folder-open", hint: "↩", run: () => openSharedFolder(entries[0].link) }, "separator");
  }
  items.push(
    { label: entries.length > 1 ? "Copiar enlaces" : "Copiar enlace", icon: "copy", run: () => void copyLinks(entries) },
    "separator",
    { label: "Dejar de compartir…", icon: "link-2-off", danger: true, disabled: links.busy, run: () => void unshareEntries(entries) },
  );
  return items;
}

// ---------- Actividad ----------
//
// The panel on the right (critica.md §2.3 and §3, design/prototipo/
// actividad.html): what needs a decision first (a conflict to choose, a
// file O2 refused, one waiting for its disk, one that failed), each with
// its whole message and one action; then what runs, the queue in short and
// what finished. The toolbar's button and the sidebar's footer say the same
// in a few words, so the state is seen with the panel closed too. Docked
// beside the content from 1100 px, over it below that
// (patterns/activity.css). Rows are kept and updated in place: progress
// comes several times a second, and a row's button may have the focus.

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

/** The speed of all the uploads together, while files come and go. */
const uploadsRate = new LaneRate();

function trackUploads(item: TransferProgress) {
  if (item.kind !== "upload") return;
  const now = performance.now();
  if (sending(item)) uploadsRate.note(item.id, item.bytes_done, now);
  // One O2 already had says its whole size, none of it sent.
  else if (item.phase === "done") uploadsRate.end(item.id, /^Ya estaba/.test(item.message) ? 0 : item.bytes_done, now);
  else if (item.phase === "error") uploadsRate.end(item.id, 0, now);
}

function formatDuration(seconds: number): string {
  if (seconds < 60) return `${Math.max(1, Math.round(seconds))} s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

/** The same, in words, for a screen reader. */
function spokenDuration(seconds: number): string {
  if (seconds < 60) return plural(Math.max(1, Math.round(seconds)), "segundo", "segundos");
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return plural(minutes, "minuto", "minutos");
  const hours = plural(Math.floor(minutes / 60), "hora", "horas");
  return minutes % 60 ? `${hours} y ${plural(minutes % 60, "minuto", "minutos")}` : hours;
}

/** «Unos 11 min», the header's estimate. */
function aboutDuration(seconds: number): string {
  if (seconds < 60) return "Menos de un minuto";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `Unos ${minutes} min`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60 ? ` y ${minutes % 60} min` : "";
  return hours === 1 ? `Una hora${rest}` : `Unas ${hours} h${rest}`;
}

/** «4,3 de 9,6 GB»; «500 MB de 9,6 GB» when the units differ. */
function amountOf(done: number, total: number): string {
  const whole = formatSize(total);
  const part = formatSize(done);
  const unit = whole.slice(whole.lastIndexOf(" "));
  return part.endsWith(unit) ? `${part.slice(0, -unit.length)} de ${whole}` : `${part} de ${whole}`;
}

/** How far along a running transfer is, or null while nothing can be
 * measured: then it has no bar (a bar is only ever real progress). */
function progressRatio(item: TransferProgress): number | null {
  if (item.bytes_total > 0 && item.bytes_done > 0) return Math.min(1, item.bytes_done / item.bytes_total);
  if (item.bytes_total <= 0 && item.total > 0 && item.current > 0) return Math.min(1, item.current / item.total);
  return null;
}

/** An upload sent whole, waiting for O2 to say it has it: that can take
 * minutes with a big file. */
function confirmingWithO2(item: TransferProgress): boolean {
  return (
    item.kind === "upload" &&
    item.phase === "upload" &&
    item.bytes_total > 0 &&
    item.bytes_done >= item.bytes_total
  );
}

/** Data on its way (not hashing, splitting or listing first). */
function sending(item: TransferProgress): boolean {
  return item.phase === "upload" || item.phase === "download";
}

/** Finished transfers remembered at most. */
const MAX_FINISHED = 100;
/** Rows a section lists at most; the rest are counted. */
const MAX_SECTION_ROWS = 50;
/** «En cola» opens by itself up to this many. */
const QUEUED_ROWS = 3;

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

/** The queue as Actividad shows it, in its four sections. */
interface ActivityView {
  files: Map<string, TransferProgress[]>;
  /** Conflicts to choose, failed (newest first), waiting for a disk. */
  attention: TransferProgress[];
  running: TransferProgress[];
  queued: TransferProgress[];
  /** Newest first. */
  done: TransferProgress[];
  /** Files still to transfer (what «pendientes» counts). */
  left: number;
  /** Something failed, not only waiting or asking. */
  failed: boolean;
}

function activityView(): ActivityView {
  const { top, files } = groupTransfers();
  const conflicts: TransferProgress[] = [];
  const failed: TransferProgress[] = [];
  const waiting: TransferProgress[] = [];
  const running: TransferProgress[] = [];
  const queued: TransferProgress[] = [];
  const done: TransferProgress[] = [];
  for (const item of top) {
    const job = queueJobs.get(item.id);
    if (job?.conflicts?.length) conflicts.push(item);
    else if (job?.state === "waiting") waiting.push(item);
    else if (item.phase === "error") failed.push(item);
    else if (item.phase === "done") done.push(item);
    else if (item.phase === "queued") queued.push(item);
    else running.push(item);
  }
  return {
    files,
    attention: [...conflicts, ...failed.reverse(), ...waiting],
    running,
    queued,
    done: done.reverse(),
    left: countFilesLeft(top, files),
    failed: failed.length > 0,
  };
}

/** What the header's bar measures: the transfers pending since the queue
 * was last idle, so it doesn't jump back as each one finishes. */
const batch = { sizes: new Map<string, number>(), done: 0 };

function batchProgress(view: ActivityView): { done: number; total: number } | null {
  if (!view.left) {
    batch.sizes.clear();
    batch.done = 0;
    return null;
  }
  for (const [id, size] of batch.sizes) {
    const row = state.queue.get(id);
    if (row?.phase === "done") batch.done += size;
    if (!row || isFinished(row)) batch.sizes.delete(id);
  }
  for (const item of [...view.running, ...view.queued]) {
    if (item.bytes_total > 0) batch.sizes.set(item.id, item.bytes_total);
  }
  let total = batch.done;
  let done = batch.done;
  for (const [id, size] of batch.sizes) {
    const row = state.queue.get(id);
    total += size;
    if (row && sending(row)) done += Math.min(row.bytes_done, size);
  }
  return total > 0 ? { done, total } : null;
}

/** Bytes left and speed of each lane (uploads and downloads go at once). */
function laneTotals(view: ActivityView) {
  const lanes = { upload: { left: 0, rate: 0 }, download: { left: 0, rate: 0 } };
  const lane = (item: TransferProgress) =>
    item.kind === "upload" ? lanes.upload : item.kind === "download" ? lanes.download : null;
  const runningFiles = view.running.flatMap((item) =>
    (view.files.get(item.id) ?? []).filter((file) => !isFinished(file) && file.phase !== "queued"),
  );
  for (const item of [...view.running, ...view.queued, ...runningFiles]) {
    const own = lane(item);
    if (!own || item.bytes_total <= 0) continue;
    own.left += item.bytes_total - (sending(item) ? Math.min(item.bytes_done, item.bytes_total) : 0);
    // A zip being made or a hash worked out has its speed, but not the line's.
    const rate = sending(item) ? (transferRates.get(item.id)?.rate ?? 0) : 0;
    if (rate > 0 && item.bytes_done < item.bytes_total) own.rate += rate;
  }
  // Files that come and go: what all of them have sent lately.
  lanes.upload.rate = uploadsRate.rate(performance.now()) || lanes.upload.rate;
  // The longest lane, if each one with something left has a speed.
  const times = Object.values(lanes)
    .filter((each) => each.left > 0)
    .map((each) => (each.rate > 0 ? each.left / each.rate : Infinity));
  const seconds = times.length && times.every(Number.isFinite) ? Math.max(...times) : 0;
  return { left: lanes.upload.left + lanes.download.left, up: lanes.upload.rate, down: lanes.download.rate, seconds };
}

// ---- Rows ----

interface ActivityAction {
  /** What the button says; none for an icon button. */
  label: string;
  /** Its accessible name, with the file it acts on («Quitar IMG_4131.MOV»). */
  name: string;
  title?: string;
  icon?: IconName;
  /** Working on it (cancelling…): disabled. */
  busy?: boolean;
  run: () => void;
}

interface ActivityItem {
  key: string;
  icon: IconName;
  tone: "active" | "quiet" | "warning" | "danger";
  spin?: boolean;
  name: string;
  /** Said before the name to a screen reader («Subida:»), when nothing
   * else on the row says what it is. */
  spoken?: string;
  /** At the end of the first line: time left, size, «Subido · 10:42». */
  aside?: string;
  /** What the aside is, for a screen reader («, quedan»). */
  asideSpoken?: string;
  bar?: { ratio: number; label: string; text: string } | null;
  /** What the job was asked to take, if not everything («Solo fotos y
   * vídeos»). */
  note?: string;
  /** One line: «Subiendo · 4,3 de 9,6 GB · 11,6 MB/s». */
  meta?: string;
  /** The whole message: two lines, and all of it with «Detalles». */
  msg?: string;
  /** What «Detalles» adds: paths, sizes, names. */
  details?: string;
  /** Its texts name a service on purpose (a job's own, whatever the
   * session's): not rewritten for the session's (`forService`). */
  named?: boolean;
  action?: ActivityAction | null;
  links?: ActivityAction[];
  compact?: boolean;
  /** A file of a folder upload, under it. */
  sub?: boolean;
}

interface ItemView {
  li: HTMLLIElement;
  icon: HTMLSpanElement;
  spoken: HTMLSpanElement;
  name: HTMLSpanElement;
  aside: HTMLSpanElement;
  actionBox: HTMLDivElement;
  action: HTMLButtonElement;
  bar: HTMLDivElement;
  fill: HTMLDivElement;
  note: HTMLParagraphElement;
  meta: HTMLParagraphElement;
  msg: HTMLParagraphElement;
  links: HTMLDivElement;
  more: HTMLButtonElement;
  details: HTMLParagraphElement;
  /** What the buttons do now (the model is made again on every render). */
  runs: { action: () => void; links: (() => void)[] };
  key: string;
}

const itemViews = new Map<string, ItemView>();
/** Rows whose «Detalles» are open. */
const expandedItems = new Set<string>();
/** Jobs being cancelled or taken out (their button waits). */
const removingJobs = new Set<string>();
/** When rows finished, seen from here: «Subido · 10:42». */
const finishedAt = new Map<string, number>();
const lastPhase = new Map<string, string>();
let itemSerial = 0;

function setText(element: HTMLElement, text: string) {
  if (element.textContent !== text) element.textContent = text;
}

function show(element: Element, visible: boolean) {
  element.classList.toggle("hidden", !visible);
}

function createItemView(key: string): ItemView {
  const serial = ++itemSerial;
  const li = document.createElement("li");
  const iconSlot = document.createElement("span");
  iconSlot.className = "activity-item-icon";
  const title = document.createElement("div");
  title.className = "activity-item-title";
  const spoken = document.createElement("span");
  spoken.className = "sr-only";
  const name = document.createElement("span");
  name.className = "activity-name";
  const aside = document.createElement("span");
  aside.className = "activity-eta";
  title.append(spoken, name, aside);
  const actionBox = document.createElement("div");
  actionBox.className = "activity-action";
  const action = document.createElement("button");
  action.type = "button";
  actionBox.appendChild(action);
  const bar = document.createElement("div");
  bar.className = "progress";
  bar.setAttribute("role", "progressbar");
  bar.setAttribute("aria-valuemin", "0");
  bar.setAttribute("aria-valuemax", "100");
  const fill = document.createElement("div");
  fill.className = "progress-fill";
  bar.appendChild(fill);
  const note = document.createElement("p");
  note.className = "activity-meta";
  const meta = document.createElement("p");
  meta.className = "activity-meta";
  const msg = document.createElement("p");
  msg.className = "activity-msg";
  msg.id = `activity-msg-${serial}`;
  const links = document.createElement("div");
  links.className = "activity-links";
  const more = document.createElement("button");
  more.type = "button";
  more.className = "link-btn activity-link";
  links.appendChild(more);
  const details = document.createElement("p");
  details.className = "activity-details";
  details.id = `activity-details-${serial}`;
  more.setAttribute("aria-controls", `${msg.id} ${details.id}`);
  li.append(iconSlot, title, actionBox, bar, note, meta, msg, links, details);
  const view: ItemView = {
    li,
    icon: iconSlot,
    spoken,
    name,
    aside,
    actionBox,
    action,
    bar,
    fill,
    note,
    meta,
    msg,
    links,
    more,
    details,
    runs: { action: () => {}, links: [] },
    key,
  };
  // Busy buttons are aria-disabled, not disabled: a disabled button loses
  // the keyboard focus.
  action.addEventListener("click", (event) => {
    event.stopPropagation();
    if (action.getAttribute("aria-disabled") !== "true") view.runs.action();
  });
  more.addEventListener("click", (event) => {
    event.stopPropagation();
    if (expandedItems.has(view.key)) expandedItems.delete(view.key);
    else expandedItems.add(view.key);
    renderQueue();
  });
  return view;
}

function updateItemView(view: ItemView, model: ActivityItem) {
  const action = model.action ?? null;
  view.li.className = [
    "activity-item",
    model.compact ? "compact" : "",
    model.sub ? "sub" : "",
    action ? "has-action" : "",
  ]
    .filter(Boolean)
    .join(" ");
  view.li.dataset.tone = model.tone;
  const glyph = `${model.icon}${model.spin ? " spin" : ""}`;
  if (view.icon.dataset.icon !== glyph) {
    view.icon.dataset.icon = glyph;
    const svg = icon(model.icon);
    if (model.spin) svg.classList.add("activity-spin");
    view.icon.replaceChildren(svg);
  }
  setText(view.spoken, model.spoken ?? "");
  setText(view.name, model.name);
  view.name.title = model.name;
  // «8 min» for the eye; «, quedan 8 min» for a screen reader.
  const aside = `${model.asideSpoken ?? ""}|${model.aside ?? ""}`;
  if (view.aside.dataset.text !== aside) {
    view.aside.dataset.text = aside;
    view.aside.replaceChildren();
    if (model.asideSpoken && model.aside) {
      const sr = document.createElement("span");
      sr.className = "sr-only";
      sr.textContent = model.asideSpoken;
      view.aside.append(sr);
    }
    if (model.aside) view.aside.append(model.aside);
  }
  show(view.aside, !!model.aside);

  show(view.actionBox, !!action);
  if (action) {
    view.runs.action = action.run;
    const look = `${action.icon ?? ""}|${action.label}`;
    if (view.action.dataset.look !== look) {
      view.action.dataset.look = look;
      view.action.className = action.icon ? "icon-btn activity-row-icon" : "secondary-btn activity-row-btn";
      view.action.replaceChildren(action.icon ? icon(action.icon) : document.createTextNode(action.label));
    }
    if (view.action.getAttribute("aria-label") !== action.name) view.action.setAttribute("aria-label", action.name);
    view.action.title = action.title ?? (action.icon ? action.label : "");
    view.action.setAttribute("aria-disabled", String(!!action.busy));
  }

  const bar = model.bar ?? null;
  show(view.bar, !!bar);
  if (bar) {
    const percent = Math.round(bar.ratio * 100);
    view.fill.style.width = `${percent}%`;
    view.bar.setAttribute("aria-valuenow", String(percent));
    if (view.bar.getAttribute("aria-valuetext") !== bar.text) view.bar.setAttribute("aria-valuetext", bar.text);
    if (view.bar.getAttribute("aria-label") !== bar.label) view.bar.setAttribute("aria-label", bar.label);
  }
  // The backend's and the CLI's words name O2: said as the session's
  // service, unless the row names one on purpose.
  const say = model.named ? (text: string) => text : forService;
  setText(view.note, model.note ?? "");
  show(view.note, !!model.note);
  setText(view.meta, say(model.meta ?? ""));
  show(view.meta, !!model.meta);

  const expanded = expandedItems.has(model.key);
  setText(view.msg, say(model.msg ?? ""));
  show(view.msg, !!model.msg);
  view.msg.classList.toggle("expanded", expanded);
  setText(view.details, say(model.details ?? ""));
  show(view.details, expanded && !!model.details);

  // «Detalles» when there is more than the two lines show; open, the rest
  // and the row's other actions («Quitar»). Without details, those at once.
  const more = !!model.details || (model.msg?.length ?? 0) > 90 || !!model.msg?.includes("\n");
  const links = !more || expanded ? (model.links ?? []) : [];
  show(view.links, more || links.length > 0);
  show(view.more, more);
  if (more) {
    setText(view.more, expanded ? "Ocultar detalles" : "Detalles");
    view.more.setAttribute("aria-label", `Detalles de ${model.name}`);
    view.more.setAttribute("aria-expanded", String(expanded));
  }
  const buttons = [...view.links.querySelectorAll<HTMLButtonElement>(".activity-link-action")];
  view.runs.links = links.map((link) => link.run);
  links.forEach((link, index) => {
    let button = buttons[index];
    if (!button) {
      button = document.createElement("button");
      button.type = "button";
      button.className = "link-btn activity-link activity-link-action";
      button.addEventListener("click", (event) => {
        event.stopPropagation();
        if (button.getAttribute("aria-disabled") !== "true") view.runs.links[index]?.();
      });
      view.links.appendChild(button);
    }
    setText(button, link.label);
    if (button.getAttribute("aria-label") !== link.name) button.setAttribute("aria-label", link.name);
    button.title = link.title ?? "";
    button.setAttribute("aria-disabled", String(!!link.busy));
  });
  for (const extra of buttons.slice(links.length)) extra.remove();
}

/** «Quitar X»: a job out of the queue (stopping it if it runs). */
function removeAction(job: QueueJob, label = "Quitar"): ActivityAction {
  const busy = removingJobs.has(job.id);
  return {
    label: busy ? "Quitando…" : label,
    name: busy ? `Quitando ${job.name}…` : `Quitar ${job.name}`,
    title: "La quita de la cola",
    busy,
    run: () => void removeJob(job.id),
  };
}

/** What a job does and where, for «Detalles». */
function jobDetails(job: QueueJob | undefined): string {
  if (!job) return "";
  const spec = job.spec;
  const where =
    spec.kind === "upload_path"
      ? `${spec.path} → ${spec.folder_path || "/"}`
      : spec.kind === "upload_photo"
        ? `Fotos → ${spec.folder_path || "/"}`
        : spec.kind === "download"
          ? `${job.name} → ${String(spec.args.dest ?? "")}`
          : spec.kind === "move_folder"
            ? `${spec.path} → ${spec.to_path}`
            : `${spec.name} → ${spec.dest}`;
  return job.size > 0 ? `${where} · ${formatSize(job.size)}` : where;
}

function itemIcon(item: TransferProgress): IconName {
  switch (item.kind) {
    case "upload":
      return "arrow-up";
    case "download":
      return "arrow-down";
    case "delete":
      return "trash-2";
    case "move":
      return "folder-input";
    case "copy":
      return "copy";
    default:
      return "loader-circle";
  }
}

/** «Solo fotos y vídeos», for a row of a job of only some types: in every
 * section, so it is known later that it didn't take everything. */
function typesOfRow(id: string): string {
  return onlyTypes(jobTypes(queueJobs.get(id)?.spec));
}

/** A row of «En curso». */
function runningItem(item: TransferProgress, sub = false): ActivityItem {
  const job = sub ? undefined : queueJobs.get(item.id);
  const up = item.kind === "upload";
  const down = item.kind === "download";
  const rate = transferRates.get(item.id)?.rate ?? 0;
  const left = item.bytes_total - item.bytes_done;
  const seconds = rate > 0 && left > 0 ? left / rate : 0;
  const busy = !!job && removingJobs.has(job.id);
  const what = up ? "la subida" : down ? "la descarga" : item.kind === "move" ? "el movimiento" : "";
  const cancel: ActivityAction | null =
    job && job.state !== "done"
      ? {
          label: "Cancelar",
          name: busy ? `Cancelando ${what} de ${item.name}…` : `Cancelar ${what} de ${item.name}`,
          icon: "x",
          busy,
          run: () => void removeJob(job.id),
        }
      : null;
  const glyph = itemIcon(item);
  const base: ActivityItem = {
    key: item.id,
    icon: glyph,
    // A long operation with nothing to measure (a sync, the library): it goes round.
    spin: glyph === "loader-circle",
    tone: "active",
    name: item.name,
    note: sub ? "" : typesOfRow(item.id),
    sub,
    action: cancel,
  };
  // O2 still saying something it waits for (a copy it is checking, a part
  // it hasn't answered for): said in full.
  const o2Says = /^O2 /.test(item.message) ? item.message : "";
  if (confirmingWithO2(item)) {
    // A small one is confirmed in about a second: nothing to explain.
    const slow = item.bytes_total >= 100 * 1024 * 1024 ? "O2 tarda unos minutos en confirmar los archivos grandes." : "";
    return {
      ...base,
      icon: "loader-circle",
      spin: true,
      meta: `Confirmando con ${serviceShort()}`,
      msg: `Enviado entero (${formatSize(item.bytes_total)}). ${o2Says || slow}`.trim(),
    };
  }
  const ratio = progressRatio(item);
  if (item.kind === "move") {
    // «Moviendo «Viaje» a «Destino» · 340 de 1.160», from the backend: the
    // count goes to the end of the first line, where the panel always has
    // room for it. A wait (a retry, uploads into the folder) has its reason
    // below.
    const [line, ...more] = item.message.split("\n");
    const count = item.total > 0 ? `${thousands(item.current)} de ${thousands(item.total)}` : "";
    const meta = count && line.endsWith(` · ${count}`) ? line.slice(0, -` · ${count}`.length) : line;
    return {
      ...base,
      aside: count,
      asideSpoken: "Movidos ",
      bar: ratio === null ? null : { ratio, label: `Movimiento de ${item.name}`, text: `${count} elementos` },
      meta: meta || "Moviendo…",
      msg: more.join("\n"),
    };
  }
  const bytes = item.bytes_total > 0;
  const amount = bytes ? amountOf(item.bytes_done, item.bytes_total) : `${item.current} de ${plural(item.total, "archivo", "archivos")}`;
  // Counted in files, a transfer says which it is; the duplicate check
  // counts them too, and says what it is looking at (its message).
  const verb = transferVerb(item.kind);
  let meta: string;
  if (sending(item) && bytes) {
    meta = [up ? "Subiendo" : "Descargando", amount, rate > 0 && left > 0 ? `${formatSize(rate)}/s` : ""]
      .filter(Boolean)
      .join(" · ");
  } else if (verb && !bytes && item.total > 0 && item.phase !== "scan") {
    meta = `${verb} · ${amount}`;
  } else if (item.phase === "starting") {
    meta = "Empezando…";
  } else {
    meta = item.message + (bytes && item.bytes_done > 0 ? ` · ${amount}` : "");
  }
  return {
    ...base,
    compact: sub && ratio === null,
    aside: seconds >= 1 ? formatDuration(seconds) : "",
    asideSpoken: "Quedan ",
    bar:
      ratio === null
        ? null
        : {
            ratio,
            label: up ? `Subida de ${item.name}` : down ? `Descarga de ${item.name}` : `Progreso de ${item.name}`,
            text: seconds >= 1 ? `${amount}, quedan ${spokenDuration(seconds)}` : amount,
          },
    meta,
    msg: o2Says && o2Says !== meta ? o2Says : "",
  };
}

/** A row of «En cola». */
function queuedItem(item: TransferProgress): ActivityItem {
  const job = queueJobs.get(item.id);
  const up = item.kind === "upload";
  const busy = !!job && removingJobs.has(job.id);
  return {
    key: item.id,
    icon: itemIcon(item),
    tone: "quiet",
    compact: true,
    name: item.name,
    note: typesOfRow(item.id),
    spoken: up ? "Subida: " : item.kind === "download" ? "Descarga: " : item.kind === "move" ? "Movimiento: " : "",
    aside: item.bytes_total > 0 ? formatSize(item.bytes_total) : "",
    action: job
      ? {
          label: "Quitar",
          name: busy ? `Quitando ${item.name}…` : `Quitar ${item.name} de la cola`,
          icon: "x",
          busy,
          run: () => void removeJob(job.id),
        }
      : null,
  };
}

/** «Esperando al disco «Externo»…» from the backend's message with the path. */
function waitingMessage(job: QueueJob): string {
  // Its own service's name, whatever the session's (never `forService`).
  if (job.waits_for) return `Espera a una sesión de ${serviceName(job.waits_for)}: seguirá sola al iniciarla.`;
  const path = /^Esperando: no se encuentra (.+?) \(/.exec(job.message)?.[1];
  const disk = path && /^\/Volumes\/([^/]+)/.exec(path)?.[1];
  if (disk) return `Esperando al disco «${disk}». Seguirá sola al conectarlo.`;
  return job.message || "Esperando.";
}

/** A row of «Necesita tu atención»: what to choose, what failed, what waits. */
function attentionItem(item: TransferProgress, view: ActivityView): ActivityItem {
  return { ...attentionRow(item, view), note: typesOfRow(item.id) };
}

function attentionRow(item: TransferProgress, view: ActivityView): ActivityItem {
  const job = queueJobs.get(item.id);
  const name = item.name;
  if (job?.conflicts?.length) {
    const count = job.conflicts.length;
    return {
      key: item.id,
      icon: "copy",
      tone: "warning",
      name,
      msg: job.message || `${plural(count, "archivo tiene", "archivos tienen")} otra versión en ${serviceShort()}: elige qué hacer.`,
      details: job.conflicts.map((conflict) => conflict.name).join(", "),
      action: {
        label: "Elegir…",
        name: `Elegir qué hacer con ${plural(count, "archivo", "archivos")} de ${name}`,
        title: `Qué hacer con los archivos que ${serviceShort()} tiene en otra versión`,
        busy: askingConflicts.has(job.id),
        run: () => {
          if (askingConflicts.has(job.id)) return;
          // Its account is the other service's (askPendingConflicts).
          if (jobService(job) !== currentService) {
            toast(
              `«${name}» es de ${serviceName(jobService(job))}, y la sesión es de ${serviceName()}: podrás elegir con una sesión de ${serviceName(jobService(job))}.`,
              "info",
              8000,
            );
            return;
          }
          answerConflicts([job]);
          // Answered, the row moves to «Terminadas»: when the dialog gives
          // the focus back to «Elegir…», it is no longer there.
          void conflictQueue.then(() => window.setTimeout(keepFocusInActivity, 50));
        },
      },
      links: [removeAction(job)],
    };
  }
  if (job?.state === "waiting" && job.waits_for) {
    // Its service's session: nothing to retry, it goes on by itself. The
    // text names that service, not the session's.
    return {
      key: item.id,
      icon: "cloud",
      tone: "warning",
      name,
      msg: waitingMessage(job),
      named: true,
      links: [removeAction(job)],
    };
  }
  if (job?.state === "waiting") {
    return {
      key: item.id,
      icon: "hard-drive",
      tone: "warning",
      name,
      msg: waitingMessage(job),
      details: job.message !== waitingMessage(job) ? job.message : "",
      links: [removeAction(job)],
    };
  }
  const failedJob = job?.state === "failed" ? job : undefined;
  const repairable =
    failedJob?.spec.kind === "upload_path" && !failedJob.spec.zip && refusedForContent(item.message);
  const what = item.kind === "download" ? "la descarga" : item.kind === "move" ? "el movimiento" : "la subida";
  let action: ActivityAction | null = null;
  if (failedJob && repairable) {
    action = {
      label: "Reparar…",
      name: `Reparar ${name}`,
      title: "Comprueba qué tiene el archivo y, si tú quieres, lo repara en tu disco y lo vuelve a subir",
      run: () => void repairJob(failedJob),
    };
  } else if (failedJob) {
    action = {
      label: "Reintentar",
      name: `Reintentar ${what} de ${name}`,
      title:
        failedJob.spec.kind === "upload_path" && view.files.has(item.id)
          ? `Vuelve a subir la carpeta: lo que ya está en ${serviceShort()} se salta`
          : failedJob.spec.kind === "move_folder"
            ? "Sigue moviendo lo que quede en la carpeta"
            : "",
      run: () => retryJobs([item.id]),
    };
  }
  return {
    key: item.id,
    icon: "circle-alert",
    tone: "danger",
    name,
    msg: item.message || "No se ha podido.",
    details: jobDetails(job),
    action,
    // An operation (a move, a delete…) can't be retried from here: it is
    // only taken off the list.
    links: job
      ? [removeAction(job)]
      : [
          {
            label: "Quitar",
            name: `Quitar ${name} de la lista`,
            run: () => {
              state.queue.delete(item.id);
              renderQueue();
            },
          },
        ],
  };
}

/** A file of a folder upload, under the folder: running, or failed. */
function fileItems(view: ActivityView, folder: TransferProgress): ActivityItem[] {
  const own = view.files.get(folder.id) ?? [];
  const running = own.filter((file) => !isFinished(file) && file.phase !== "queued").map((file) => runningItem(file, true));
  const failed = own
    .filter((file) => file.phase === "error")
    .reverse()
    .map(
      (file): ActivityItem => ({
        key: file.id,
        icon: "circle-alert",
        tone: "danger",
        name: file.name,
        msg: file.message || "No se ha podido.",
        sub: true,
      }),
    );
  return [...running, ...failed];
}

function doneVerb(item: TransferProgress): string {
  const spec = queueJobs.get(item.id)?.spec;
  if (!spec) return "";
  if (spec.kind === "download_folder") return "Descargada";
  if (spec.kind === "download_label") return "Descargado";
  if (spec.kind === "move_folder") return "Movida";
  return isUploadSpec(spec) ? "Subido" : "Descargado";
}

/** A row of «Terminadas». */
function doneItem(item: TransferProgress): ActivityItem {
  const verb = doneVerb(item);
  const at = finishedAt.get(item.id);
  const time = at ? new Date(at).toLocaleTimeString("es-ES", { hour: "numeric", minute: "2-digit" }) : "";
  const message = item.message.trim();
  return {
    key: item.id,
    icon: "check",
    tone: "quiet",
    compact: true,
    name: item.name,
    note: typesOfRow(item.id),
    aside: [verb, time].filter(Boolean).join(" · "),
    // What it says beyond «Subido» («Subidos 14; 2 ya estaban en O2»).
    msg: message && message !== verb && message !== "Hecho" ? message : "",
  };
}

// ---- Sections ----

type SectionKey = "attention" | "running" | "queued" | "done";

const SECTION_LABELS: Record<SectionKey, string> = {
  attention: "Necesita tu atención",
  running: "En curso",
  queued: "En cola",
  done: "Terminadas",
};

/** Sections opened or closed by hand; null: by what they have. */
const sectionChoice: Record<SectionKey, boolean | null> = {
  attention: null,
  running: null,
  queued: null,
  done: null,
};

function sectionOpen(key: SectionKey, view: ActivityView): boolean {
  const chosen = sectionChoice[key];
  if (chosen !== null) return chosen;
  if (key === "queued") return view.queued.length <= QUEUED_ROWS;
  // What finished shows by itself when there is nothing else.
  if (key === "done") return !view.attention.length && !view.running.length && !view.queued.length;
  return true;
}

interface SectionView {
  root: HTMLElement;
  toggle: HTMLButtonElement;
  count: HTMLSpanElement;
  aside: HTMLSpanElement;
  link: HTMLButtonElement;
  note: HTMLParagraphElement;
  list: HTMLUListElement;
  /** The «Y 12 más» line under a long list. */
  more: HTMLLIElement;
}

let activityDom: { empty: HTMLDivElement; sections: Record<SectionKey, SectionView> } | null = null;

function buildActivityBody() {
  const body = $("#activity-body");
  const empty = document.createElement("div");
  empty.className = "activity-empty hidden";
  const title = document.createElement("strong");
  title.textContent = "Todo al día";
  const text = document.createElement("span");
  text.textContent = "Nada pendiente de subir ni de bajar.";
  empty.append(icon("cloud-check", "lg"), title, text);
  body.appendChild(empty);

  const build = (key: SectionKey): SectionView => {
    const root = document.createElement("section");
    root.className = "activity-section hidden";
    root.dataset.section = key;
    const head = document.createElement("div");
    head.className = "activity-section-head";
    const heading = document.createElement("h3");
    heading.className = "activity-section-heading";
    const toggle = document.createElement("button");
    toggle.type = "button";
    toggle.className = "activity-section-toggle";
    toggle.setAttribute("aria-controls", `activity-list-${key}`);
    const count = document.createElement("span");
    count.className = "activity-count";
    toggle.append(icon("chevron-right", "xs"), `${SECTION_LABELS[key]} `, count);
    heading.appendChild(toggle);
    const aside = document.createElement("span");
    aside.className = "activity-section-aside hidden";
    const link = document.createElement("button");
    link.type = "button";
    link.className = "link-btn activity-section-link hidden";
    head.append(heading, aside, link);
    const note = document.createElement("p");
    note.className = "activity-note hidden";
    const list = document.createElement("ul");
    list.className = "activity-list";
    list.id = `activity-list-${key}`;
    list.setAttribute("role", "list");
    const more = document.createElement("li");
    more.className = "activity-list-more";
    root.append(head, note, list);
    body.appendChild(root);
    toggle.addEventListener("click", (event) => {
      event.stopPropagation();
      sectionChoice[key] = toggle.getAttribute("aria-expanded") !== "true";
      renderQueue();
    });
    return { root, toggle, count, aside, link, note, list, more };
  };
  const sections = {
    attention: build("attention"),
    running: build("running"),
    queued: build("queued"),
    done: build("done"),
  };
  // «Ver todo»: the queue, open; the focus stays on the section.
  sections.queued.link.textContent = "Ver todo";
  sections.queued.link.setAttribute("aria-label", "Ver toda la cola");
  sections.queued.link.addEventListener("click", (event) => {
    event.stopPropagation();
    sectionChoice.queued = true;
    renderQueue();
    sections.queued.toggle.focus();
  });
  sections.done.link.textContent = "Limpiar";
  sections.done.link.setAttribute("aria-label", "Limpiar terminadas");
  sections.done.link.title = "Quita de la lista lo que ha terminado bien";
  sections.done.link.addEventListener("click", (event) => {
    event.stopPropagation();
    // The section goes: the focus, to the panel.
    $("#activity-title").focus();
    void clearFinishedTransfers();
  });
  activityDom = { empty, sections };
  return activityDom;
}

/** Put a section's rows in its list, in order, moving only what is out of place. */
function fillList(section: SectionView, items: ActivityItem[], hidden: number, used: Set<string>) {
  const elements: HTMLElement[] = items.map((model) => {
    let view = itemViews.get(model.key);
    if (!view) {
      view = createItemView(model.key);
      itemViews.set(model.key, view);
    }
    used.add(model.key);
    updateItemView(view, model);
    return view.li;
  });
  if (hidden > 0) {
    setText(section.more, `Y ${hidden.toLocaleString("es-ES")} más.`);
    elements.push(section.more);
  }
  const list = section.list;
  elements.forEach((element, index) => {
    if (list.children[index] !== element) list.insertBefore(element, list.children[index] ?? null);
  });
  while (list.children.length > elements.length) list.lastElementChild?.remove();
}

function renderActivityBody(view: ActivityView) {
  const dom = activityDom ?? buildActivityBody();
  const { sections } = dom;
  const nothing = !view.left && !view.attention.length && !view.running.length && !queuePaused;
  show(dom.empty, nothing);

  const counts: Record<SectionKey, number> = {
    attention: view.attention.length,
    running: view.running.length,
    queued: view.queued.length,
    done: view.done.length,
  };
  const rows: Record<SectionKey, ActivityItem[]> = { attention: [], running: [], queued: [], done: [] };
  const hidden: Record<SectionKey, number> = { attention: 0, running: 0, queued: 0, done: 0 };
  const open = {} as Record<SectionKey, boolean>;
  for (const key of Object.keys(sections) as SectionKey[]) open[key] = sectionOpen(key, view);
  if (open.attention) {
    for (const item of view.attention) rows.attention.push(attentionItem(item, view), ...fileItems(view, item));
  }
  if (open.running) {
    for (const item of view.running) rows.running.push(runningItem(item), ...fileItems(view, item));
  }
  if (open.queued) {
    rows.queued = view.queued.slice(0, MAX_SECTION_ROWS).map(queuedItem);
    hidden.queued = view.queued.length - rows.queued.length;
  }
  if (open.done) {
    rows.done = view.done.slice(0, MAX_SECTION_ROWS).map(doneItem);
    hidden.done = view.done.length - rows.done.length;
  }

  const used = new Set<string>();
  for (const key of Object.keys(sections) as SectionKey[]) {
    const section = sections[key];
    show(section.root, counts[key] > 0);
    section.toggle.setAttribute("aria-expanded", String(open[key]));
    setText(section.count, counts[key].toLocaleString("es-ES"));
    show(section.list, open[key]);
    fillList(section, rows[key], hidden[key], used);
  }

  // «En cola», closed: how many, how much and the next; open: how much.
  const queuedBytes = view.queued.reduce((sum, item) => sum + Math.max(0, item.bytes_total), 0);
  const queued = sections.queued;
  show(queued.link, !open.queued);
  setText(queued.aside, queuedBytes > 0 ? formatSize(queuedBytes) : "");
  show(queued.aside, open.queued && queuedBytes > 0);
  show(queued.note, !open.queued && view.queued.length > 0);
  if (!open.queued && view.queued.length) {
    const ups = view.queued.filter((item) => item.kind === "upload").length;
    const moves = view.queued.filter((item) => item.kind === "move").length;
    const downs = view.queued.length - ups - moves;
    const what = [
      ups ? plural(ups, "subida", "subidas") : "",
      downs ? plural(downs, "descarga", "descargas") : "",
      moves ? plural(moves, "movimiento", "movimientos") : "",
    ]
      .filter(Boolean)
      .join(" y ");
    const text = `${what}${queuedBytes > 0 ? ` · ${formatSize(queuedBytes)}` : ""}. La siguiente: `;
    const next = view.queued[0].name;
    if (queued.note.dataset.text !== text + next) {
      queued.note.dataset.text = text + next;
      const strong = document.createElement("strong");
      strong.textContent = next;
      queued.note.replaceChildren(text, strong);
    }
  }
  show(sections.done.link, view.done.length > 0);

  for (const [key, item] of itemViews) {
    if (!used.has(key)) {
      item.li.remove();
      itemViews.delete(key);
    }
  }
  for (const key of expandedItems) if (!state.queue.has(key)) expandedItems.delete(key);
}

// ---- Header ----

let totalsDom: { main: HTMLParagraphElement; sub: HTMLParagraphElement; bar: HTMLDivElement; fill: HTMLDivElement } | null = null;

function buildTotals() {
  const box = $("#activity-totals");
  const main = document.createElement("p");
  main.className = "activity-totals-main";
  const sub = document.createElement("p");
  sub.className = "activity-totals-sub";
  const bar = document.createElement("div");
  bar.className = "progress";
  bar.setAttribute("role", "progressbar");
  bar.setAttribute("aria-label", "Progreso de la cola");
  bar.setAttribute("aria-valuemin", "0");
  bar.setAttribute("aria-valuemax", "100");
  const fill = document.createElement("div");
  fill.className = "progress-fill";
  bar.appendChild(fill);
  box.append(main, sub, bar);
  totalsDom = { main, sub, bar, fill };
  return totalsDom;
}

/** Set a paragraph's content only when it says something else. */
function setParts(element: HTMLElement, parts: (string | Node)[]) {
  const text = parts.map((part) => (typeof part === "string" ? part : part.textContent)).join("");
  if (element.dataset.text === text) return;
  element.dataset.text = text;
  element.replaceChildren(...parts);
}

function strong(text: string): HTMLElement {
  const element = document.createElement("strong");
  element.textContent = text;
  return element;
}

/** «↑ 11,6 MB/s»: the arrow for the eye, the word for a screen reader. */
function speed(arrow: string, word: string, rate: number): (string | Node)[] {
  const glyph = document.createElement("span");
  glyph.setAttribute("aria-hidden", "true");
  glyph.textContent = `${arrow} `;
  const sr = document.createElement("span");
  sr.className = "sr-only";
  sr.textContent = `${word} `;
  return [glyph, sr, `${formatSize(rate)}/s`];
}

/** The header's summary: what is left, how long and how fast; or the
 * pause, or the session, said once here (the rows don't repeat it). */
function renderActivityTotals(view: ActivityView) {
  const dom = totalsDom ?? buildTotals();
  const box = $("#activity-totals");
  const lanes = laneTotals(view);
  const pending = view.left ? plural(view.left, "pendiente", "pendientes") : "";
  const bytes = lanes.left > 0 ? formatSize(lanes.left) : "";
  const showing = !!view.left || !!queuePaused;
  show(box, showing);
  box.dataset.state = queuePaused ?? "";
  if (!showing) return;
  let progress: { done: number; total: number } | null = null;
  if (queuePaused === "session") {
    const key = document.createElement("span");
    key.className = "activity-totals-icon";
    key.appendChild(icon("key-round"));
    setParts(dom.main, [key, strong("Esperando a que inicies sesión")]);
    const what = [pending, bytes].filter(Boolean).join(", ");
    setParts(dom.sub, [
      `La sesión de ${serviceShort()} ha caducado. ${what ? `La cola (${what}) seguirá sola al volver a entrar.` : "Inicia sesión para seguir."}`,
    ]);
  } else if (queuePaused === "session_unreadable") {
    const key = document.createElement("span");
    key.className = "activity-totals-icon";
    key.appendChild(icon("key-round"));
    const what = [pending, bytes].filter(Boolean).join(", ");
    setParts(dom.main, [key, strong("En pausa: no se puede leer la sesión")]);
    setParts(dom.sub, [
      `${unreadableReason()} ${what ? `La cola (${what}) sigue donde estaba al reanudarla o al volver a entrar.` : ""}`.trim(),
    ]);
    dom.sub.title = queuePauseReason;
  } else if (queuePaused) {
    setParts(dom.main, [strong("En pausa"), pending ? ` · ${[pending, bytes].filter(Boolean).join(", ")}` : ""]);
    setParts(dom.sub, [
      view.left ? "No se sube ni se descarga nada hasta que la reanudes." : "No hay nada pendiente.",
    ]);
  } else {
    setParts(dom.main, [strong(pending), bytes ? ` · quedan ${bytes}` : ""]);
    const sub: (string | Node)[] = [];
    const add = (...parts: (string | Node)[]) => {
      if (sub.length) sub.push(" · ");
      sub.push(...parts);
    };
    if (lanes.seconds >= 1) add(aboutDuration(lanes.seconds));
    if (lanes.up > 0) add(...speed("↑", "subida", lanes.up));
    if (lanes.down > 0) add(...speed("↓", "bajada", lanes.down));
    if (!sub.length) {
      add(
        view.running.some(confirmingWithO2)
          ? `Esperando a que ${serviceShort()} confirme lo enviado`
          : view.running.some((item) => item.bytes_total > 0)
            ? "Calculando…"
            : view.running.length
              ? "En curso"
              : view.queued.length
                ? "En cola"
                : "Esperando",
      );
    }
    setParts(dom.sub, sub);
    progress = batchProgress(view);
  }
  if (queuePaused !== "session_unreadable") dom.sub.removeAttribute("title");
  show(dom.bar, !!progress);
  if (progress) {
    const percent = Math.round((progress.done / progress.total) * 100);
    dom.fill.style.width = `${percent}%`;
    dom.bar.setAttribute("aria-valuenow", String(percent));
    dom.bar.setAttribute("aria-valuetext", amountOf(progress.done, progress.total));
  }
}

/** The ⋯ menu: what is done to many at once. */
function activityMenu(view: ActivityView): MenuEntry[] {
  const retryable = retryableJobs().length;
  const failed = failedItems(view).length;
  return [
    {
      label: retryable ? `Reintentar las fallidas (${retryable})` : "Reintentar las fallidas",
      icon: "rotate-ccw",
      disabled: !retryable,
      run: retryAllFailed,
    },
    {
      label: failed ? `Quitar las fallidas (${failed})` : "Quitar las fallidas",
      icon: "x",
      disabled: !failed,
      run: () => void clearFailedTransfers(),
    },
    "separator",
    { label: "Limpiar terminadas", icon: "check", disabled: !view.done.length, run: () => void clearFinishedTransfers() },
  ];
}

/** What failed, of «Necesita tu atención» (not what waits or asks). */
function failedItems(view: ActivityView): TransferProgress[] {
  return view.attention.filter((item) => {
    const job = queueJobs.get(item.id);
    return item.phase === "error" && !job?.conflicts?.length && job?.state !== "waiting";
  });
}

function renderActivityHeader(view: ActivityView) {
  const pause = $("#activity-pause") as HTMLButtonElement;
  const visible = !!view.left || !!queuePaused;
  const mode = queuePaused === "session" ? "login" : queuePaused ? "resume" : "pause";
  if (pause.dataset.mode !== mode) {
    pause.dataset.mode = mode;
    // «Reanudar» and «Iniciar sesión…» are the panel's one main button.
    pause.classList.toggle("ghost-btn", mode === "pause");
    pause.classList.toggle("primary-btn", mode !== "pause");
    const glyph: IconName | null = mode === "pause" ? "pause" : mode === "resume" ? "play" : null;
    const label = mode === "login" ? "Iniciar sesión…" : mode === "resume" ? "Reanudar" : "Pausar";
    pause.replaceChildren(...(glyph ? [icon(glyph)] : []), label);
  }
  const title =
    mode === "login"
      ? "La cola sigue al iniciar sesión"
      : queuePaused === "session_unreadable"
        ? "Vuelve a intentar leer la sesión y sigue con la cola donde se quedó"
        : mode === "resume"
          ? "Sigue con la cola donde se quedó"
          : "Para lo que está en curso; seguirá donde se quedó al reanudar";
  if (pause.title !== title) pause.title = title;
  show(pause, visible);
  const any = activityMenu(view).some((entry) => entry !== "separator" && !entry.disabled);
  show($("#activity-more"), any);
}

// ---- The toolbar's button and the sidebar's footer ----

/** The toolbar's button: the queue's state in its icon, how many are
 * left, and a dot when something needs you; all of it in its name. */
function renderActivityButton(view: ActivityView) {
  const button = $("#activity-btn");
  const forSession = queuePaused === "session" || queuePaused === "session_unreadable";
  const glyph: IconName = forSession ? "key-round" : queuePaused ? "pause" : "arrow-down-up";
  const slot = $("#activity-btn-icon");
  if (slot.dataset.icon !== glyph) {
    slot.dataset.icon = glyph;
    slot.replaceChildren(icon(glyph, "md"));
  }
  const count = $("#activity-count");
  setText(count, view.left.toLocaleString("es-ES"));
  show(count, view.left > 0);
  count.classList.toggle("quiet", !!queuePaused);
  const tone = view.failed ? "danger" : view.attention.length || forSession ? "warning" : "";
  const dot = $("#activity-dot");
  dot.dataset.tone = tone;
  show(dot, !!tone);
  button.classList.toggle("active", view.left > 0 && !queuePaused);
  const parts: string[] = [];
  if (queuePaused === "session") parts.push("sesión caducada");
  else if (queuePaused === "session_unreadable") parts.push("en pausa, no se puede leer la sesión");
  else if (queuePaused) parts.push("en pausa");
  if (view.left) parts.push(plural(view.left, "pendiente", "pendientes"));
  if (view.attention.length) {
    parts.push(`${view.attention.length.toLocaleString("es-ES")} ${view.attention.length === 1 ? "necesita" : "necesitan"} tu atención`);
  }
  if (!parts.length) parts.push("todo al día");
  const name = `Actividad: ${parts.join(", ")}`;
  if (button.getAttribute("aria-label") !== name) button.setAttribute("aria-label", name);
}

/** The sidebar footer's two lines: how the queue goes, and what needs you.
 * Built once and updated in place: progress events come several times a
 * second, and one of them may have the keyboard focus. */
const activityLines = {
  status: null as HTMLButtonElement | null,
  attention: null as HTMLButtonElement | null,
};

function activityLine(kind: "status" | "attention"): HTMLButtonElement {
  const existing = activityLines[kind];
  if (existing) return existing;
  const button = document.createElement("button");
  button.type = "button";
  button.className = "activity-line";
  button.dataset.line = kind;
  button.setAttribute("aria-controls", "activity");
  button.setAttribute("aria-expanded", String(activityOpen()));
  const text = document.createElement("span");
  text.className = "activity-text";
  const aside = document.createElement("span");
  aside.className = "activity-aside";
  button.append(icon("cloud-check"), text, aside);
  button.addEventListener("click", (event) => {
    event.stopPropagation();
    if (button.dataset.action === "login") showLoginModal();
    else toggleActivity(button);
  });
  activityLines[kind] = button;
  $("#activity-summary").appendChild(button);
  return button;
}

function setActivityLine(
  kind: "status" | "attention",
  glyph: IconName | null,
  tone: "" | "quiet" | "warning" | "danger",
  text: string,
  aside = "",
  title = "",
) {
  const button = activityLine(kind);
  button.classList.toggle("hidden", !glyph);
  if (!glyph) return;
  if (button.dataset.icon !== glyph) {
    button.dataset.icon = glyph;
    button.firstElementChild?.replaceWith(icon(glyph));
  }
  button.dataset.tone = tone;
  const [textEl, asideEl] = [button.children[1], button.children[2]] as HTMLElement[];
  if (textEl.textContent !== text) textEl.textContent = text;
  // «8 min» for the eye; «, quedan 8 min» for a screen reader.
  const spoken = aside ? `, quedan ${aside}` : "";
  if (asideEl.dataset.spoken !== spoken) {
    asideEl.dataset.spoken = spoken;
    asideEl.replaceChildren();
    if (aside) {
      const sr = document.createElement("span");
      sr.className = "sr-only";
      sr.textContent = ", quedan ";
      asideEl.append(sr, aside);
    }
  }
  button.title = title || "Mostrar u ocultar Actividad";
}

/** «↑ 2 en curso · 8 min», «‖ En pausa · 3 pendientes», «! 3 necesitan
 * algo»: the queue at a glance, from what Actividad lists. */
function renderActivitySummary(view: ActivityView) {
  const pending = view.left;
  const running = view.running;
  const signedOut = !!state.session && !state.session.logged_in;
  const status = activityLine("status");
  status.dataset.action = signedOut && !pending && !queuePaused ? "login" : "";
  // That one logs in; the others show Actividad.
  if (status.dataset.action) {
    status.removeAttribute("aria-controls");
    status.removeAttribute("aria-expanded");
  } else if (!status.hasAttribute("aria-controls")) {
    status.setAttribute("aria-controls", "activity");
    status.setAttribute("aria-expanded", String(activityOpen()));
  }
  if (queuePaused === "session") {
    setActivityLine("status", "key-round", "warning", "Sesión caducada", "", "La cola espera: inicia sesión y seguirá donde estaba");
  } else if (queuePaused === "session_unreadable") {
    setActivityLine("status", "key-round", "warning", "Sesión inaccesible", "", `La cola espera. ${unreadableReason()}`);
  } else if (status.dataset.action) {
    setActivityLine("status", "key-round", "warning", "Sin sesión", "", `Inicia sesión en ${serviceName()}`);
  } else if (queuePaused) {
    setActivityLine("status", "pause", "quiet", pending ? `En pausa · ${plural(pending, "pendiente", "pendientes")}` : "En pausa");
  } else if (running.length) {
    const ups = running.every((item) => item.kind === "upload");
    const downs = running.every((item) => item.kind === "download");
    const moves = running.every((item) => item.kind === "move");
    // The longest of what's running (uploads and downloads go at once);
    // the header of Actividad says how long the whole queue takes. Several
    // uploads count as one, at the speed of them all, and only while it is
    // worth saying: with small files it would come and go.
    const uploads = running.filter((item) => item.kind === "upload");
    const several = uploads.length > 1;
    const left = (item: TransferProgress) => Math.max(0, item.bytes_total - (sending(item) ? item.bytes_done : 0));
    const up = several ? laneTotals(view).up : 0;
    const together = up > 0 ? uploads.reduce((sum, item) => sum + left(item), 0) / up : 0;
    const seconds = Math.max(
      together >= 5 ? together : 0,
      ...running.map((item) => {
        if (several && item.kind === "upload") return 0;
        const rate = transferRates.get(item.id)?.rate ?? 0;
        return rate > 0 && item.bytes_total > item.bytes_done ? (item.bytes_total - item.bytes_done) / rate : 0;
      }),
    );
    setActivityLine(
      "status",
      ups ? "arrow-up" : downs ? "arrow-down" : moves ? "folder-input" : "arrow-down-up",
      "",
      `${running.length.toLocaleString("es-ES")} en curso`,
      seconds >= 1 ? formatDuration(seconds) : "",
    );
  } else if (view.queued.length) {
    setActivityLine("status", "arrow-down-up", "quiet", `${view.queued.length.toLocaleString("es-ES")} en cola`);
  } else {
    setActivityLine("status", "cloud-check", "quiet", "Todo al día", "", "No hay transferencias pendientes");
  }
  const attention = view.attention.length;
  setActivityLine(
    "attention",
    attention ? "circle-alert" : null,
    view.failed ? "danger" : "warning",
    `${attention.toLocaleString("es-ES")} ${attention === 1 ? "necesita" : "necesitan"} algo`,
    "",
    "Lo que falló, espera o pide que elijas",
  );
}

/** When each row finished, as seen from here. */
function noteFinished() {
  for (const [id, item] of state.queue) {
    const before = lastPhase.get(id);
    if (before !== undefined && before !== item.phase && isFinished(item) && !finishedAt.has(id)) {
      finishedAt.set(id, Date.now());
    }
    if (!isFinished(item)) finishedAt.delete(id);
    lastPhase.set(id, item.phase);
  }
  for (const id of lastPhase.keys()) {
    if (!state.queue.has(id)) {
      lastPhase.delete(id);
      finishedAt.delete(id);
    }
  }
}

/** Draw Actividad, its button and the sidebar's footer from the queue. */
function renderQueue() {
  const panel = $("#activity");
  const hadFocus = panel.contains(document.activeElement);
  noteFinished();
  const view = activityView();
  renderActivityButton(view);
  renderActivitySummary(view);
  renderActivityHeader(view);
  renderActivityTotals(view);
  renderActivityBody(view);
  // The row (or the button) that had the focus went (taken out, retried,
  // finished): the focus stays in the panel, not lost on the page.
  if (hadFocus) keepFocusInActivity();
  // Cámara's cells of what is on its way there.
  syncGridUploads();
}

function keepFocusInActivity() {
  const active = document.activeElement as HTMLElement | null;
  const lost = !active || active === document.body || active.offsetParent === null;
  if (lost && activityOpen()) $("#activity-title").focus();
}

/** «Limpiar terminadas»: what went well, off the list (those with a
 * conflict to answer stay, and what failed waits in «Necesita tu atención»). */
async function clearFinishedTransfers() {
  const done = activityView().done;
  const jobs = done.map((item) => queueJobs.get(item.id)).filter((job): job is QueueJob => job?.state === "done");
  for (const item of done) {
    state.queue.delete(item.id);
    transferRates.delete(item.id);
  }
  renderQueue();
  if (!jobs.length) return;
  try {
    // The backend takes only what went well: one that failed just now stays.
    await invoke<Cleanup>("queue_clear_finished");
  } catch (error) {
    reportError(error);
  }
}

/** «Quitar las fallidas»: what failed, off the queue. Uploads cut half-way
 * take what they sent to the trash. */
async function clearFailedTransfers() {
  const failed = failedItems(activityView());
  const jobs = failed.map((item) => queueJobs.get(item.id)).filter((job): job is QueueJob => job?.state === "failed");
  const halfway = jobs.filter((job) => job.partials?.length);
  // Those of the session's service go to its trash; another service's stay
  // in that account (no session there to reach them).
  const here = halfway.filter((job) => jobService(job) === currentService).length;
  const elsewhere = halfway.filter((job) => jobService(job) !== currentService);
  const others = [...new Set(elsewhere.map((job) => serviceName(jobService(job))))].join(" y ");
  const stay = elsewhere.length
    ? ` ${elsewhere.length === 1 ? "Las de una subida" : `Las de ${elsewhere.length} subidas`} de ${others} se quedan allí: la sesión es de ${serviceName()}.`
    : "";
  const question = here
    ? (here === 1
        ? `Una subida fallida dejó partes de un archivo en ${serviceShort()}. Al quitarla irán a la papelera de ${serviceShort()}; «Reintentar» seguiría desde ellas.`
        : `${here} subidas fallidas dejaron partes de archivos en ${serviceShort()}. Al quitarlas irán a la papelera de ${serviceShort()}; «Reintentar» seguiría desde ellas.`) +
      stay
    : stay.trim();
  if (
    halfway.length &&
    !(await confirmAction(question, { title: "Quitar las fallidas", ok: "Quitar" }))
  ) {
    return;
  }
  for (const item of failed) {
    if (!queueJobs.has(item.id)) state.queue.delete(item.id);
  }
  renderQueue();
  const results = await Promise.allSettled(jobs.map((job) => invoke<Cleanup>("queue_remove", { id: job.id })));
  const cleanup: Cleanup = { trashed: 0, kept: 0 };
  for (const result of results) {
    if (result.status === "fulfilled") {
      cleanup.trashed += result.value.trashed;
      cleanup.kept += result.value.kept;
      cleanup.pending = (cleanup.pending ?? 0) + (result.value.pending ?? 0);
      cleanup.kept_in ??= result.value.kept_in;
      if (result.value.left?.length) cleanup.left = [...(cleanup.left ?? []), ...result.value.left];
    }
  }
  const error = results.find((result) => result.status === "rejected");
  if (error) reportError((error as PromiseRejectedResult).reason);
  if (halfway.length) reportCleanup(cleanup);
}

// ---- Milestones, for a screen reader ----

/** What happened to the queue since it was last said: told politely, at
 * most once every 10 s, never its progress (accesibilidad.md §3.6). */
const milestones = { done: [] as string[], failed: [] as string[], attention: [] as string[], state: "" };
let milestoneTimer = 0;
let lastMilestoneAt = 0;
const MILESTONE_GAP_MS = 10_000;

function sayMilestones() {
  milestoneTimer = 0;
  const parts: string[] = [];
  const { done, failed, attention } = milestones;
  if (done.length === 1) parts.push(`Terminada: ${done[0]}.`);
  else if (done.length) parts.push(`${done.length} transferencias terminadas.`);
  if (failed.length === 1) parts.push(`No se ha podido: ${failed[0]}.`);
  else if (failed.length) parts.push(`${failed.length} transferencias han fallado.`);
  if (attention.length === 1) parts.push(`${attention[0]} necesita tu atención.`);
  else if (attention.length) parts.push(`${attention.length} transferencias necesitan tu atención.`);
  if (milestones.state) parts.push(milestones.state);
  milestones.done = [];
  milestones.failed = [];
  milestones.attention = [];
  milestones.state = "";
  if (!parts.length) return;
  lastMilestoneAt = Date.now();
  const region = $("#activity-announcer");
  region.textContent = "";
  window.setTimeout(() => (region.textContent = parts.join(" ")), 50);
}

function scheduleMilestones() {
  if (milestoneTimer) return;
  // A moment, so what comes together is said together.
  const wait = Math.max(400, lastMilestoneAt + MILESTONE_GAP_MS - Date.now());
  milestoneTimer = window.setTimeout(sayMilestones, wait);
}

/** Compare the queue with how it was: what finished, failed or waits now. */
function noteMilestones(
  before: Map<string, { state: QueueJob["state"]; conflicts: number }>,
  wasPaused: QueueState["paused"],
  hadPending: boolean,
) {
  let any = false;
  for (const job of queueJobs.values()) {
    const was = before.get(job.id);
    const conflicts = job.conflicts?.length ?? 0;
    if (!was || (was.state === job.state && was.conflicts === conflicts)) continue;
    if (conflicts && !was.conflicts) milestones.attention.push(job.name);
    else if (job.state === "done" && was.state !== "done") milestones.done.push(job.name);
    else if (job.state === "failed" && was.state !== "failed") milestones.failed.push(job.name);
    else if (job.state === "waiting" && was.state !== "waiting") milestones.attention.push(job.name);
    else continue;
    any = true;
  }
  const pending = [...queueJobs.values()].some((job) => jobPending(job) || job.state === "waiting");
  let said = "";
  if (queuePaused !== wasPaused) {
    said =
      queuePaused === "session"
        ? `La sesión de ${serviceShort()} ha caducado: la cola espera a que inicies sesión.`
        : queuePaused === "session_unreadable"
          ? `Cola en pausa. ${unreadableReason()}`
          : queuePaused
            ? "Cola en pausa."
            : "Cola reanudada.";
  } else if (hadPending && !pending) said = "Ya no queda nada pendiente.";
  else if (!hadPending && pending) said = "Empieza la cola.";
  if (said) milestones.state = said;
  if (any || said) scheduleMilestones();
}

// ---- Showing and hiding the panel ----

const ACTIVITY_STORAGE = "o2cloud.activity";
/** Below this width the panel goes over the content (patterns/activity.css). */
const activityOverlayQuery = window.matchMedia("(max-width: 1099px)");
/** Where the focus goes back when the panel closes. */
let activityReturnFocus: HTMLElement | null = null;

function activityOpen(): boolean {
  return !$("#activity").classList.contains("hidden");
}

function activityOverlays(): boolean {
  return activityOverlayQuery.matches;
}

function syncActivityOpeners() {
  const open = String(activityOpen());
  for (const opener of document.querySelectorAll<HTMLElement>('[aria-controls="activity"]')) {
    opener.setAttribute("aria-expanded", open);
  }
  document.documentElement.classList.toggle("activity-open", activityOpen());
  syncViewMenu();
}

/** Show the panel; asked for by the user, the focus goes to it (and comes
 * back to `opener` when it closes). Opened by the app (an upload added),
 * the focus stays where it is. */
function openActivity({ focus = false, opener }: { focus?: boolean; opener?: HTMLElement | null } = {}) {
  const panel = $("#activity");
  if (!activityOpen()) {
    panel.classList.remove("hidden");
    saveChoice(ACTIVITY_STORAGE, "open");
    syncActivityOpeners();
  }
  if (focus) {
    const from = opener ?? (document.activeElement as HTMLElement | null);
    if (from && !panel.contains(from)) activityReturnFocus = from;
    $("#activity-title").focus();
  }
}

function closeActivity({ restoreFocus = true }: { restoreFocus?: boolean } = {}) {
  if (!activityOpen()) return;
  const panel = $("#activity");
  const hadFocus = panel.contains(document.activeElement);
  panel.classList.add("hidden");
  saveChoice(ACTIVITY_STORAGE, "closed");
  syncActivityOpeners();
  if (restoreFocus && hadFocus) activityOpener().focus();
  activityReturnFocus = null;
}

/** What opened the panel, if it is still there to take the focus; else its button. */
function activityOpener(): HTMLElement {
  const back = activityReturnFocus;
  if (back && document.contains(back) && back.offsetParent !== null) return back;
  return $("#activity-btn");
}

function toggleActivity(opener: HTMLElement | null) {
  if (activityOpen()) closeActivity();
  else openActivity({ focus: true, opener });
}

/** Esc in Actividad: over the content, it closes; docked, the focus goes
 * back to where it came from and the panel stays. */
function leaveActivity() {
  if (activityOverlays()) closeActivity();
  else activityOpener().focus();
}

/** F6 / Shift+F6: from the sidebar to the content to Actividad to the
 * notices, and round (accesibilidad.md §3.3). */
function cycleRegions(back: boolean) {
  const regions: { root: HTMLElement; focus: () => void }[] = [];
  // A closed drawer is no region: its button, in the toolbar, opens it.
  if (!sidebarIsDrawer() || drawerOpen()) {
    regions.push({
      root: $(".sidebar"),
      focus: () => document.querySelector<HTMLElement>('#sidebar-nav .place[tabindex="0"]')?.focus(),
    });
  }
  regions.push(
    {
      root: $("#content"),
      focus: () => {
        // The list's own stop (its cursor's row), or the list, or the content.
        const row = $("#file-list").querySelector<HTMLElement>('tr[tabindex="0"]');
        const list = $("#table-wrap");
        (row && list.offsetParent !== null ? row : list.offsetParent !== null ? list : $("#content")).focus();
      },
    },
  );
  if (activityOpen()) regions.push({ root: $("#activity"), focus: () => $("#activity-title").focus() });
  // The notices on screen, last: the newest with a button to answer it,
  // else the newest (its ✕ or «Ver detalles»). Focused, it doesn't go.
  const notices = [...document.querySelectorAll<HTMLElement>("#toast-container .toast:not(.leaving)")];
  if (notices.length) {
    regions.push({
      root: $("#toast-container"),
      focus: () => {
        const answer = notices.filter((notice) => notice.classList.contains("actionable")).pop();
        const notice = answer ?? notices[notices.length - 1];
        const button =
          notice.querySelector<HTMLElement>(".toast-body .secondary-btn") ?? notice.querySelector<HTMLElement>("button");
        button?.focus();
      },
    });
  }
  const at = regions.findIndex((region) => region.root.contains(document.activeElement));
  const next =
    at < 0 ? (back ? regions.length - 1 : 0) : (at + (back ? regions.length - 1 : 1)) % regions.length;
  regions[next].focus();
}

// ---------- The transfer queue ----------
//
// The backend keeps the queue, saved to disk so it outlives the app, and
// runs it: uploads one at a time (photos and loose files, two) and
// downloads one at a time, started in the order they were added. Here every
// job is a row of Actividad.

type JobSpec =
  | {
      kind: "upload_path";
      path: string;
      folder_id: number | null;
      folder_path: string;
      on_conflict?: "overwrite" | "duplicate" | null;
      known_sha256?: string | null;
      /** A folder sent as a .zip (several, if large), made by the app. */
      zip?: boolean;
      /** «Sincronizar carpeta»: the CLI's `upload-dir --update`, and
       * `--delete` (up to `delete_max` items) if so. */
      /** `ext`: only those files (`--ext`), and then never `delete`. */
      sync?: { delete: boolean; delete_max: number | null; ext?: string[] } | null;
    }
  | { kind: "upload_photo"; asset_id: string; folder_id: number | null; folder_path: string }
  | { kind: "download"; args: Record<string, unknown> }
  | {
      kind: "download_folder";
      id: number;
      name: string;
      dest: string;
      /** `--update`: replace what changed in O2. */
      update?: boolean;
      /** `--delete` (with `update`): move local extras aside. */
      delete?: boolean;
      /** Only those files (`--ext`), and then never `delete`. */
      ext?: string[];
    }
  | { kind: "download_label"; label: string; name: string; dest: string }
  /** A folder O2 won't move whole (more than 1.000 items), moved in parts
   * by the backend (`move_parts.rs`); `to_id` null is the root. */
  | { kind: "move_folder"; id: number; name: string; path: string; to_id: number | null; to_path: string };

/** A folder a move in parts made for one it moved (new ID and path). */
interface MadeFolder {
  from: number;
  to: number;
  path: string;
}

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
  /** What a move in parts has done: the folders it made, for the pins. */
  move_state?: { made?: MadeFolder[] };
  /** The service whose account it is (none: O2 Cloud's, from before 1.1). */
  service?: ServiceId;
  /** Waiting for a session of its service (its own): the session is the
   * other's. It goes on by itself once there is one. */
  waits_for?: ServiceId;
}

/** The service whose account a job is. */
function jobService(job: QueueJob): ServiceId {
  return job.service ?? "o2";
}

/** How a move in parts ended (`detail` of its `queue-job-finished`). */
interface FolderMoved {
  from_id: number;
  from_path: string;
  to_id: number | null;
  to_path: string | null;
  made: MadeFolder[];
  moved: number;
  removed: boolean;
}

interface QueueState {
  jobs: QueueJob[];
  /** «session»: the session ended, it goes on after a login.
   * «session_unreadable»: the CLI couldn't read it (the keychain refused
   * it, its file is damaged): it goes on after «Reanudar», a login or a
   * logout, and `pause_reason` says why. */
  paused: "user" | "session" | "session_unreadable" | null;
  pause_reason?: string | null;
}

interface JobFinished {
  id: string;
  spec: JobSpec;
  ok: boolean;
  message: string;
  session_expired: boolean;
  /** The CLI couldn't read the session: back at its place, the queue paused. */
  session_unreadable?: boolean;
  /** The session is another service's: it waits for one of its own. */
  other_service?: boolean;
  missing: boolean;
  /** An upload's summary, or a folder download's. */
  detail: unknown;
}

/** The queue's jobs by ID (their rows' IDs), as the backend last said. */
const queueJobs = new Map<string, QueueJob>();
let queuePaused: QueueState["paused"] = null;
/** Why the queue paused itself (`QueueState.pause_reason`). */
let queuePauseReason = "";

/** Why the CLI couldn't read the session, as the queue was told: its first
 * line, in Spanish (the CLI's own words, after it, go on hover). */
function unreadableReason(): string {
  return queuePauseReason.split("\n")[0];
}
/** The view each job added here was asked from, to refresh it when done. */
const jobViews = new Map<string, string>();
/** Set before restarting for an update, to carry on with the queue after it. */
const RESUME_AFTER_UPDATE = "o2cloud.resumeQueueAfterUpdate";

function isUploadSpec(spec: JobSpec): spec is Extract<JobSpec, { folder_path: string }> {
  return spec.kind === "upload_path" || spec.kind === "upload_photo";
}

/** The kind of a job's row: what it does, as Actividad tells them apart. */
function jobKind(spec: JobSpec): "upload" | "download" | "move" {
  return isUploadSpec(spec) ? "upload" : spec.kind === "move_folder" ? "move" : "download";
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
    kind: jobKind(job.spec),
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
      if (job.waits_for) return { ...base, message: waitingMessage(job) };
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
/** Whether the queue was shown once: what changes after that is told. */
let queueSeen = false;

function applyQueueView(view: QueueState) {
  const wasPaused = queuePaused;
  const before = new Map(
    [...queueJobs].map(([id, job]) => [id, { state: job.state, conflicts: job.conflicts?.length ?? 0 }]),
  );
  const hadPending = [...queueJobs.values()].some((job) => jobPending(job) || job.state === "waiting");
  queuePaused = view.paused ?? null;
  queuePauseReason = view.pause_reason ?? "";
  if (queuePaused) uploadsRate.clear();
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
  for (const id of removingJobs) if (!queueJobs.has(id)) removingJobs.delete(id);
  renderQueue();
  if (queueSeen) noteMilestones(before, wasPaused, hadPending);
  queueSeen = true;
  // The last job of a lane taken out: what the others did is told now.
  if (pendingGone) reportTallies();
  askPendingConflicts();
  // The queue stopped for the session: said once, in Actividad (its
  // header, «Iniciar sesión…»), the toolbar's button and the sidebar's
  // footer; the login dialog waits for the user to ask (critica.md E2).
  // Not a status check either: the CLI may say the session is fine while
  // the transfers are refused, and that would go round and round.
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
  openActivity();
  try {
    // Of the account on screen, whose folder IDs they carry: with a session
    // of the other service by now, they wait for theirs.
    await invoke("queue_add", { jobs, service: currentService });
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

/** What «Reintentar las fallidas» retries, and counts: not an upload that
 * asks what to do with another version (its answer uploads it again). */
function retryableJobs(): QueueJob[] {
  return [...queueJobs.values()].filter((job) => job.state === "failed" && !job.conflicts?.length);
}

function retryAllFailed() {
  retryJobs(retryableJobs().map((job) => job.id));
}

/** Take a job out of the queue, stopping it if it runs. An upload in parts
 * cut half-way takes the parts it sent to O2's trash. */
async function removeJob(id: string) {
  const job = queueJobs.get(id);
  if (!job) return;
  const partials = (job.partials ?? []).map((partial) => partial.name);
  const names = partials.map((name) => `«${name}»`).join(", ");
  const running = job.state === "running";
  const isMove = job.spec.kind === "move_folder";
  // Its account's service, whatever the session's: its parts are there.
  const where = serviceShort(jobService(job));
  const elsewhere = jobService(job) !== currentService;
  let question = "";
  if (job.spec.kind === "move_folder" && (running || (job.move_state && job.state !== "done"))) {
    // Begun: what it moved stays moved; nothing goes back by itself.
    const into = joinPath(job.spec.to_path, job.spec.name);
    question = `¿${running ? "Cancelar" : "Quitar"} el movimiento de «${job.name}»? Lo ya movido se queda en «${into}»; lo demás sigue en «${job.spec.path}».`;
  } else if (partials.length && elsewhere) {
    // The session is the other service's: its parts can't go to the trash
    // of its account from here, so they stay (the backend keeps them).
    const of = partials.length === 1 && partials[0] === job.name ? "" : ` de ${names}`;
    question = `¿Quitar «${job.name}»? Es de ${serviceName(jobService(job))}, y la sesión es de ${serviceName()}: las partes ya subidas${of} se quedan en ${where}; solo con una sesión allí se pueden llevar a su papelera.`;
  } else if (partials.length && !(partials.length === 1 && partials[0] === job.name)) {
    question = `¿${running ? "Cancelar" : "Quitar"} «${job.name}»? Lo que ya se ha subido entero se queda en ${where}; las partes ya subidas de ${names} irán a la papelera de ${where}.`;
  } else if (partials.length) {
    question = `¿${running ? "Cancelar" : "Quitar"} la subida de «${job.name}»? Las partes que ya ha subido irán a la papelera de ${where}.`;
  } else if (running) {
    question = isUploadSpec(job.spec)
      ? `¿Cancelar la subida de «${job.name}»? Lo que ya se ha subido entero se queda en ${where}.`
      : job.spec.kind === "download"
        ? `¿Cancelar la descarga de «${job.name}»? Lo que se ha recibido se borra.`
        : `¿Cancelar la descarga de «${job.name}»? Lo que ya se ha descargado entero se queda.`;
  }
  if (
    question &&
    !(await confirmAction(question, {
      title: running ? (isMove ? "Cancelar movimiento" : "Cancelar transferencia") : "Quitar de la cola",
      ok: running ? (isMove ? "Cancelar movimiento" : "Cancelar transferencia") : "Quitar",
      cancel: running ? "Seguir" : isMove ? "Dejarlo" : "Dejarla",
    }))
  ) {
    return;
  }
  removingJobs.add(id);
  renderQueue();
  try {
    const cleanup = await invoke<Cleanup>("queue_remove", { id });
    if (partials.length) {
      reportCleanup(cleanup, partials.length === 1 ? partials[0] : undefined);
      // Its folder is listed again only in the account on screen.
      if (isUploadSpec(job.spec) && !elsewhere) refreshUploadFolder(job.id, job.spec);
    }
  } catch (error) {
    reportError(error);
    removingJobs.delete(id);
    renderQueue();
  }
}

/** Say what taking uploads out of the queue did with the parts they had
 * sent (`cleanupNotices`). */
function reportCleanup(cleanup: Cleanup, name?: string) {
  const where = { here: serviceShort(), keptIn: cleanup.kept_in && serviceName(cleanup.kept_in) };
  for (const notice of cleanupNotices(cleanup, where, name)) toast(notice.message, notice.type, notice.timeout);
  if (cleanup.left?.length) reportError(cleanup.left.join("\n"));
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
    // Recientes and Inicio show what was added last, wherever it went.
    if (crumb.virtual === RECENT.virtual || crumb.virtual === HOME.virtual) return true;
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
    (job) => job.id !== except && jobKind(job.spec) === (upload ? "upload" : "download") && jobPending(job),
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
    // Another service's account: asked with a session there. What is
    // uploaded again goes to the account on screen (addJobs), and its
    // folder's ID is of the other one.
    if (jobService(job) !== currentService) continue;
    const key = `${job.spec.folder_id ?? ""}|${job.spec.folder_path}`;
    if (busy.has(key)) continue;
    groups.set(key, [...(groups.get(key) ?? []), job]);
  }
  for (const jobs of groups.values()) answerConflicts(jobs);
}

/** Ask what to do with these jobs' conflicts (one question at a time),
 * then upload those to overwrite (the old copies go to O2's trash) or to
 * keep next to the old ones. */
function answerConflicts(jobs: QueueJob[]) {
  const spec = jobs[0].spec;
  if (!isUploadSpec(spec)) return;
  for (const job of jobs) askingConflicts.add(job.id);
  conflictQueue = conflictQueue.then(async () => {
    try {
      // A file inside an uploaded folder goes back to its own subfolder.
      const found = jobs.flatMap((job) =>
        (job.conflicts ?? []).map((conflict) => ({
          conflict,
          folder: job.spec.kind === "upload_path" ? conflictFolder(conflict, job.spec) : null,
        })),
      );
      const conflicts = found.filter((one) => one.folder).map((one) => one.conflict);
      const folders = new Map(found.map((one) => [one.conflict.local, one.folder]));
      const unknown = found.length - conflicts.length;
      if (unknown) {
        toast(
          `No se sabe en qué subcarpeta ${unknown === 1 ? "estaba 1 archivo" : `estaban ${unknown.toLocaleString("es-ES")} archivos`} con otra versión, y no se sube. Vuelve a subir la carpeta para elegir.`,
          "info",
          12000,
        );
      }
      const paths = new Set(found.flatMap((one) => (one.folder ? [one.folder.folder_path] : [])));
      const { action, chosen } = conflicts.length
        ? await askUploadConflicts(conflicts, paths.size === 1 ? [...paths][0] : null)
        : ignoreAll;
      // The session turned out to be the other service's meanwhile (the
      // first status, after a login there from outside): they are asked
      // again with a session of theirs.
      if (jobs.some((job) => jobService(job) !== currentService)) return;
      // Once each, even if two jobs sent it: keeping it twice would.
      const unique = [...new Map(chosen.map((group) => [group.local, group])).values()];
      if (unique.length) {
        await addJobs(
          unique.map((group) => {
            const base = group.local.split(/[\\/]/).filter(Boolean).pop() || group.local;
            return {
              spec: {
                kind: "upload_path" as const,
                path: group.local,
                ...folders.get(group.local)!,
                on_conflict: action === "keep" ? ("duplicate" as const) : ("overwrite" as const),
                // A folder that went as a .zip goes again as one.
                zip: group.zip || undefined,
              },
              name: group.zip ? `${base}.zip` : base,
            };
          }),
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
  // Back in the queue, waiting for a login, the session, its service or its
  // disk: not over.
  if (event.session_expired || event.session_unreadable || event.other_service || event.missing) return;
  const spec = event.spec;
  if (spec.kind === "move_folder") {
    folderMoved(event, spec);
    return;
  }
  if (spec.kind === "upload_path" && spec.sync) {
    // Its detail is a sync's outcome, said on its own.
    const only = onlyTypes(jobTypes(spec));
    toast(
      `«${spec.path.split(/[\\/]/).filter(Boolean).pop()}»${only ? ` (${only.toLowerCase()})` : ""}: ${event.message}`,
      event.ok ? "success" : "error",
      10000,
    );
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
      uploadTally.links = (uploadTally.links ?? 0) + (summary.links ?? 0);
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
  const label = spec.kind === "download_label";
  const incomplete =
    (folder || label) && !event.ok && ((event.detail as FolderDownload | null)?.downloaded ?? 0) > 0;
  if (event.ok) downloadTally.done++;
  else if (incomplete) downloadTally.incomplete++;
  else downloadTally.failed++;
  if (folder || label) downloadTally.folders++;
  downloadTally.first ||= spec.kind === "download" ? String(spec.args.name ?? "") : spec.name;
  if (!event.ok) downloadTally.error ||= event.message;
  reportTallies(event.id);
}

/** A folder moved in parts is over: said, its pins pointed to where it went
 * (its copy has a new ID), and the folders involved shown again. */
function folderMoved(event: JobFinished, spec: Extract<JobSpec, { kind: "move_folder" }>) {
  const detail = event.detail as FolderMoved | null;
  const to = detail?.to_path ?? joinPath(spec.to_path, spec.name);
  if (event.ok) {
    toast(`«${spec.name}» movida a ${spec.to_id == null ? serviceName() : spec.to_path}`, "success");
  } else {
    toast(`«${spec.name}» no se ha movido entera: ${event.message.split("\n")[0]}`, "error", 12000, {
      label: "Ver",
      run: () => openActivity({ focus: true }),
    });
  }
  if (detail?.removed) remapMovedPins(detail.made, spec.path, to);
  const crumb = currentCrumb();
  if (crumb.virtual) return;
  const here = normalPath(crumb.path);
  const source = normalPath(spec.path);
  if (detail?.removed && (here === source || here.startsWith(`${source}/`))) {
    // In the folder that went (or in one in it): to the same place in its
    // copy. The copy has a new ID; a folder in it opens by its path.
    navigate(stackForPath(`${to}${here.slice(source.length)}`, here === source ? detail.to_id : null));
    return;
  }
  // Where it was, where it went, or the root (the sidebar's folders).
  const involved = [parentPath(spec.path), spec.to_path, spec.path, to].map(normalPath);
  if (involved.includes(here) || state.stack.length === 1) void refresh({ fresh: true });
}

/** Pins of a folder moved in parts (`from`), or inside it, point into its
 * copy (`to`): the folders made for it have new IDs (`made`); the others,
 * moved whole, keep theirs at a new path. With no paths, only the IDs. */
function remapMovedPins(made: MadeFolder[], from?: string, to?: string) {
  const ids = new Map(made.map((folder) => [folder.from, folder]));
  const inside = (path: string) => from != null && (path === from || path.startsWith(`${from}/`));
  const pins = pinnedFolders();
  if (!pins.some((pin) => ids.has(pin.id) || inside(pin.path))) return;
  const next = pins.map((pin) => {
    const copy = ids.get(pin.id);
    if (copy) {
      missingPins.delete(pin.id);
      return { id: copy.to, name: pin.name, path: copy.path };
    }
    if (inside(pin.path) && from != null && to != null) return { ...pin, path: `${to}${pin.path.slice(from.length)}` };
    return pin;
  });
  void savePins(next);
}

/** «1.160»: thousands with a dot, as the backend writes them. */
function thousands(count: number): string {
  return String(count).replace(/\B(?=(\d{3})+(?!\d))/g, ".");
}

function reportDownloads(tally: typeof downloadTally) {
  const count = tally.done + tally.failed + tally.incomplete;
  if (!count) return;
  if (count === 1) {
    if (tally.done) {
      toast(tally.folders ? `Descargado: ${tally.first}` : `Descarga completada: ${tally.first}`, "success");
    } else if (tally.incomplete) {
      toast(
        `«${tally.first}» no se ha descargado entera: «Reintentar», en Actividad, sigue donde se quedó.`,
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
      `Descargados ${tally.done} de ${count}. Los errores están en Actividad; «Reintentar» sigue donde se quedaron.`,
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
  // A folder moved in parts that ended with the window closed: pins to it
  // (gone) point to its copy; those inside it find their paths in a listing.
  for (const job of queueJobs.values()) {
    if (job.spec.kind === "move_folder" && job.state === "done" && job.move_state?.made?.length) {
      remapMovedPins(job.move_state.made);
    }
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
    { label: "Ver", run: () => openActivity({ focus: true }) },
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
 * update). It is listed in Actividad too, so every pending action is visible.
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
  if (open) openActivity();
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

// ---------- Loading ----------

// A listing can take several seconds; only the latest one may be shown.
let refreshSeq = 0;
/** The view `state.listing` belongs to. */
let listingView = "";

// ---------- Mutations and cached state ----------

/** How long a local change is trusted while O2's listing catches up. */
const MUTATION_GRACE_MS = 60_000;

/** Folders created here but not yet present in O2's listing, by view. */
const pendingFolderAdds = new Map<
  string,
  Map<number, { folder: RemoteFolder; until: number }>
>();
/** Entries deleted here but possibly still present in O2's listing, by
 * view, each for its own grace time (removals.ts). */
const pendingRemovals: Removals = new Map();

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
  rememberRemoved(pendingRemovals, view, keys, Date.now());
}

/** Undo an optimistic removal when O2 rejects the delete. */
function forgetRemovals(view: string, keys: Set<string>) {
  forgetRemoved(pendingRemovals, view, keys);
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

  const removed = removedNow(pendingRemovals, view, now);
  if (removed.size) {
    listing.folders = listing.folders.filter(
      (folder) => !removed.has(`folder:${folder.id}`),
    );
    listing.files = listing.files.filter(
      (file) => !removed.has(fileKey(file)),
    );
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
  if (state.stack.length === 1 && !currentCrumb().virtual) {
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
/** A saved listing on show is asked for again on its own, once it has
 * stayed on show a moment: those views, with their timers, and when each
 * was last asked for (`saved-listing.ts`). */
const savedTimers = new Map<string, number>();
const savedRefreshes = new SavedRefreshes();

/** Stop waiting to ask for `view`'s saved listing again (it is asked for
 * now, or the view was left). */
function cancelSavedRefresh(view: string) {
  const timer = savedTimers.get(view);
  if (timer == null) return;
  window.clearTimeout(timer);
  savedTimers.delete(view);
}

/** Ask for `view`'s listing again, in the background, if it is still the
 * one on show a moment later: a view left meanwhile keeps its saved
 * listing (and is asked for again when it is opened). */
function scheduleSavedRefresh(view: string) {
  cancelSavedRefresh(view);
  savedTimers.set(
    view,
    window.setTimeout(() => {
      savedTimers.delete(view);
      if (crumbKey(currentCrumb()) !== view) return;
      savedRefreshes.ask(view, Date.now());
      void refresh({ fresh: true, saved: true });
    }, SAVED_LISTING_WAIT_MS),
  );
}

/** What a view shows: a folder or O2's groupings (`list_dir`), or a
 * search of the whole account. */
async function loadListing(crumb: Crumb, fresh: boolean): Promise<LogicalListing> {
  const view = crumb.virtual ?? "";
  const own = { path: "/", folders: [], files: [], warnings: [], virtual_folders: [], stale: false };
  if (view === TRASH_VIEW) {
    const trash = await invoke<TrashListing>("trash_list");
    trashCount = trash.items.length;
    // Why something couldn't be done stays only on what is still there.
    const present = new Set(trash.items.map(trashKey));
    for (const key of [...state.rowErrors.keys()]) {
      if (key.startsWith("trash:") && !present.has(key)) state.rowErrors.delete(key);
    }
    return {
      ...own,
      trash,
      warnings: [
        ...(trashNotice ? [trashNotice] : []),
        ...(trash.truncated ? [`${serviceShort()} no ha dado la papelera entera: aquí no está todo lo que tiene.`] : []),
      ],
    };
  }
  if (view === SHARES_VIEW) {
    return { ...own, shares: await invoke<ListedLink[]>("list_shares") };
  }
  if (view === HOME.virtual) {
    // The space and the trash, for their cards, meanwhile.
    void refreshQuota();
    const home = await invoke<HomeOverview>("home_overview", { fresh });
    // `du` lists the whole account too: once `ls -a` has, with the CLI's
    // own cache of it fresh.
    void refreshHomeFolders();
    void refreshHomeSizes();
    return { ...own, home };
  }
  if (!view.startsWith(SEARCH)) {
    return invoke<LogicalListing>("list_dir", {
      folderId: crumb.id,
      path: crumb.path,
      virtualPath: crumb.virtual ?? null,
      fresh,
    });
  }
  const result = await invoke<SearchResult>("search_account", { filters: searchFiltersOf(crumb) });
  return {
    path: "/",
    folders: result.folders.map((folder) => ({ ...folder, files: 0, size: 0 })),
    files: result.files,
    warnings: result.truncated
      ? ["Hay más resultados de los que se muestran: afina la búsqueda o los filtros."]
      : [],
    virtual_folders: [],
    stale: false,
  };
}

/**
 * The search box says what it searches: typing filters the view on show
 * («Buscar en Viajes»), and Intro searches the whole account, which the
 * option under the box says while you type (critica.md N6).
 */
function renderSearchScope() {
  const input = $("#search") as HTMLInputElement;
  const crumb = currentCrumb();
  const label = `Buscar en ${
    crumb.virtual?.startsWith(SEARCH) ? "los resultados" : crumb.virtual === HOME.virtual ? serviceName() : crumb.name
  }`;
  if (input.placeholder !== label) {
    input.placeholder = label;
    input.setAttribute("aria-label", label);
  }
  const text = input.value.trim();
  const show = !!text && document.activeElement === input;
  $("#search-scope").classList.toggle("hidden", !show);
  if (!show) return;
  const option = $("#search-everywhere");
  const short = text.length < 2;
  option.classList.toggle("is-hint", short);
  option.setAttribute("aria-disabled", String(short));
  $("#search-everywhere-text").textContent = short
    ? `Escribe 2 letras para buscar en todo ${serviceName()}`
    : `Buscar «${text}» en todo ${serviceName()}`;
}

/** How long typing pauses before the view is filtered (from PR #4): a
 * big folder isn't filtered again for every letter. Emptying the box
 * shows everything at once. */
const FILTER_PAUSE = 150;
let filterTimer: number | undefined;

/** Filter the view by what the search box says, now. */
function applyFilter() {
  cancelFilter();
  const value = ($("#search") as HTMLInputElement).value;
  if (value === state.filter) return;
  state.filter = value;
  state.visibleLimit = PAGE;
  state.selected.clear();
  renderListing();
}

/** Forget a filter waiting for typing to pause (the box was emptied, or
 * the view changed, which empties it). */
function cancelFilter() {
  window.clearTimeout(filterTimer);
  filterTimer = undefined;
}

/** Whether `filters` has anything besides the text (and its order):
 * a property of the files or a folder to search under. */
function hasActiveSearchFilters(filters: SearchFilters): boolean {
  return (
    !!filters.name.trim() ||
    filters.types.length > 0 ||
    !!filters.min_size.trim() ||
    !!filters.max_size.trim() ||
    !!filters.after.trim() ||
    !!filters.before.trim() ||
    !!filters.added_after.trim() ||
    !!filters.added_before.trim() ||
    !!filters.within.trim()
  );
}

/** The filters of a search view: kept in its crumb, or (before filters
 * existed) just the text in `search:<text>`. */
function searchFiltersOf(crumb: Crumb): SearchFilters {
  if (crumb.filters) return { ...EMPTY_SEARCH_FILTERS, ...crumb.filters };
  const query = (crumb.virtual ?? "").startsWith(SEARCH)
    ? (crumb.virtual ?? "").slice(SEARCH.length)
    : "";
  return { ...EMPTY_SEARCH_FILTERS, query };
}

/** The crumb of a whole-account search with these filters: its text in
 * `search:<text>`, so the view's own texts still know it, and the filters
 * in `filters` (its key includes them). */
function searchCrumb(filters: SearchFilters): Crumb {
  const query = filters.query.trim();
  return {
    id: null,
    name: query ? `Buscar «${query}»` : "Buscar con filtros",
    path: "/",
    virtual: `${SEARCH}${query}`,
    filters: { ...filters, query },
  };
}

/** Search the whole account for names with `text` (`o2cloud find`). */
function searchAccount(text: string) {
  const query = text.trim();
  if (query.length < 2) {
    toast("Escribe al menos 2 letras para buscar en toda la cuenta.", "error");
    return;
  }
  navigate([ROOT, searchCrumb({ ...EMPTY_SEARCH_FILTERS, query })]);
}

/** Open the filters of the search on show in their dialog. */
function openSearchFilters() {
  const crumb = currentCrumb();
  if (!(crumb.virtual ?? "").startsWith(SEARCH)) return;
  const filters = searchFiltersOf(crumb);
  ($("#search-filter-query") as HTMLInputElement).value = filters.query;
  ($("#search-filter-name") as HTMLInputElement).value = filters.name;
  ($("#search-filter-type") as HTMLSelectElement).value = filters.types[0] ?? "";
  ($("#search-filter-min-size") as HTMLInputElement).value = filters.min_size;
  ($("#search-filter-max-size") as HTMLInputElement).value = filters.max_size;
  ($("#search-filter-after") as HTMLInputElement).value = filters.after;
  ($("#search-filter-before") as HTMLInputElement).value = filters.before;
  ($("#search-filter-added-after") as HTMLInputElement).value = filters.added_after;
  ($("#search-filter-added-before") as HTMLInputElement).value = filters.added_before;
  ($("#search-filter-within") as HTMLInputElement).value = filters.within;
  $("#search-filters-what").textContent = filters.query.trim()
    ? `Búsqueda de «${filters.query.trim()}» en todo ${serviceName()}: afina con lo que quieras.`
    : `Sin texto: se buscarán todos los archivos y carpetas de ${serviceName()} que cumplan los filtros.`;
  $("#search-filters-error").textContent = "";
  $("#search-filters-modal").classList.remove("hidden");
}

function hideSearchFilters() {
  $("#search-filters-modal").classList.add("hidden");
}

const SIZE_FILTER_INPUT = /^\d+(?:\.\d+)?\s*(?:[kmgt]i?b?|b)?$/i;
const DATE_FILTER_INPUT = /^\d{4}(?:-(?:0[1-9]|1[0-2])(?:-(?:0[1-9]|[12]\d|3[01]))?)?$/;

async function submitSearchFilters(event: SubmitEvent) {
  event.preventDefault();
  const field = (id: string) => ($(id) as HTMLInputElement).value.trim();
  const error = $("#search-filters-error");
  const query = field("#search-filter-query");
  const filters: SearchFilters = {
    query,
    name: field("#search-filter-name"),
    types: (($("#search-filter-type") as HTMLSelectElement).value || "")
      .split(",")
      .filter(Boolean),
    min_size: field("#search-filter-min-size"),
    max_size: field("#search-filter-max-size"),
    after: field("#search-filter-after"),
    before: field("#search-filter-before"),
    added_after: field("#search-filter-added-after"),
    added_before: field("#search-filter-added-before"),
    within: field("#search-filter-within"),
    sort: "name",
    reverse: false,
  };
  const active = hasActiveSearchFilters(filters);
  if (!query && !active) {
    error.textContent = "Escribe un nombre o elige algún filtro para buscar.";
    return;
  }
  if (query && query.length < 2 && !active) {
    error.textContent = "Escribe al menos 2 letras para buscar, o elige algún filtro.";
    return;
  }
  for (const [label, value] of [
    ["mínimo", filters.min_size],
    ["máximo", filters.max_size],
  ]) {
    if (value && !SIZE_FILTER_INPUT.test(value)) {
      error.textContent = `El tamaño ${label} «${value}» no es válido: usa, por ejemplo, 500K o 10M.`;
      return;
    }
  }
  for (const [label, value] of [
    ["desde", filters.after],
    ["hasta", filters.before],
    ["de añadido desde", filters.added_after],
    ["de añadido hasta", filters.added_before],
  ]) {
    if (value && !DATE_FILTER_INPUT.test(value)) {
      error.textContent = `La fecha ${label} «${value}» no es válida: usa 2024, 2024-05 o 2024-05-31.`;
      return;
    }
  }
  hideSearchFilters();
  navigate([ROOT, searchCrumb(filters)]);
}

/** Back to the search's text without its filters, or to the root without
 * even text (one with less than 2 letters couldn't search). */
function stripSearchFilters() {
  const filters = searchFiltersOf(currentCrumb());
  const query = filters.query.trim();
  if (query.length >= 2) navigate([ROOT, searchCrumb({ ...EMPTY_SEARCH_FILTERS, query })]);
  else navigate([ROOT]);
}

/** Set after restoring from the trash: the next folder shown is listed
 * afresh, as what came back may be in it. */
let freshNextListing = false;

/** List the current folder. `fresh` skips the backend's listing cache;
 * `saved` says it is the automatic one that follows a saved listing: its
 * failure is told by the listing's notice, not by an error. */
async function refresh(options: { fresh?: boolean; saved?: boolean } = {}) {
  const crumb = currentCrumb();
  const view = crumbKey(crumb);
  if (freshNextListing && viewKind(crumb) === "files" && !crumb.virtual) {
    freshNextListing = false;
    options = { ...options, fresh: true };
  }
  // Asked for afresh: no saved listing is waited for any more.
  if (options.fresh) cancelSavedRefresh(view);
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
  // views leave several on their way). `here` is that view's key: the one
  // it was asked for by, until the listing brings its folder another path.
  let here = view;
  const stillHere = () => crumbKey(currentCrumb()) === here;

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
  // From now on what comes is this account's: a session of another service
  // loads the window again, even before the first listing arrives.
  accountShown = true;
  shownPhone ??= state.session?.phone ?? null;
  state.loading = true;
  renderPathbar();
  renderPlaces();
  renderListing();
  let listed = false;
  try {
    const listing = await withTimeout(
      loadListing(crumb, options.fresh ?? false),
      `${serviceShort()} está tardando demasiado en listar la carpeta. Vuelve a intentarlo.`,
    );
    if (!stillHere()) return;
    state.listing = applyPendingMutations(view, listing);
    listingView = view;
    listed = true;
    // Every song came with Música's listing: the player has them (with
    // fresh links) without asking the CLI again.
    if (crumb.virtual === MUSIC.virtual && listing.tracks?.length) allTracks = listing.tracks;
    if (listing.path && listing.path !== crumb.path && listing.path !== "/") {
      crumb.path = listing.path;
      // Renamed or moved since it was opened (here before, or elsewhere and
      // it is pinned). A view's key has its path: the one on show is the
      // same view by its new key, and this listing is its own.
      if (currentCrumb() === crumb) listingView = here = crumbKey(crumb);
    }
    if (listing.stale) {
      // Show the saved listing at once (the whole-account `ls` can take a
      // minute) and ask for it again in the background, without a notice
      // that would be gone in a moment: the notice stays only if that was
      // asked for not long ago (it failed) or the one afresh is still stale.
      const plan = options.saved ? "notice" : savedRefreshes.plan(here, Date.now(), !!state.session?.logged_in);
      if (plan === "refresh") scheduleSavedRefresh(here);
      else listing.warnings.push(SAVED_LISTING_NOTICE);
    } else {
      savedRefreshes.done(here);
    }
    if (state.stack.length === 1) state.rootFolders = listing.folders;
    reconcilePins(crumb, listing);
    // Forget selected rows that are gone.
    const keys = new Set(visibleEntries().map((entry) => entry.key));
    state.selected = new Set([...state.selected].filter((key) => keys.has(key)));
    renderWarnings();
    renderPlaces();
    // A cached listing can load without touching O2; check the session so
    // the badge and the login prompt stay accurate.
    if (!state.session?.logged_in) void refreshSession(false);
    if (options.fresh && !options.saved) void refreshQuota();
  } catch (error) {
    if (!stillHere()) return;
    // A pinned folder that isn't there any more: the sidebar says so.
    if (pinOf(crumb.id) && /no existe|not found|no se encuentra|does not exist|404/i.test(String(error))) {
      missingPins.add(crumb.id!);
      renderPlaces();
    }
    // The automatic refresh of a saved listing doesn't pop up: the notice
    // says it failed (a session that ended is still told, as anywhere).
    if (!(options.saved && listingView === here && state.listing)) reportError(error, 9000);
    else if (isSessionError(String(error))) void refreshSession();
    if (listingView === here && state.listing) {
      // A failed refresh must not throw away the rows already on screen.
      const saved = !!options.saved && state.listing.stale;
      state.listing = {
        ...state.listing,
        stale: saved,
        warnings: [
          ...state.listing.warnings.filter((warning) => !isSavedNotice(warning)),
          ...(saved ? [SAVED_LISTING_FAILED] : []),
          String(error),
        ],
      };
    } else {
      state.listing = {
        path: crumb.path,
        folders: [],
        files: [],
        warnings: [String(error)],
        virtual_folders: [],
        stale: false,
      };
      listingView = here;
    }
    renderWarnings();
  } finally {
    listingsInFlight.delete(view);
    const pending = pendingListings.get(view);
    if (pending !== undefined) {
      pendingListings.delete(view);
      if (stillHere()) void refresh({ fresh: pending });
    }
    if (stillHere()) {
      // A reload asked for meanwhile is on its way by now (just above): the
      // view goes on loading until that one comes.
      // (Also while a saved listing waits to be asked for again.)
      state.loading = listingsInFlight.has(here) || savedTimers.has(here);
      const revealed = takeReveal(view, { fresh: options.fresh ?? false, listed });
      renderListing();
      if (revealed) revealEntry(revealed);
    }
  }
}

/** A file to select once its folder is listed («Mostrar en su carpeta»):
 * its view, its key there, its name, whether that view has been asked for
 * afresh for it, and whether it was said not to be there. */
let pendingReveal: { view: string; key: string; name: string; fresh: boolean; told: boolean } | null = null;

/** Open the folder `file` is in (it comes from a view that gathers files
 * from all over the account), with it selected. A photo at the root may be
 * in Cámara: there, if the root doesn't list it. */
function showInFolder(file: LogicalFile) {
  const folder = normalPath(file.folder_path ?? "/");
  const stack = folder === "/" ? [ROOT] : stackForPath(folder, null);
  // Its key as its folder lists it (not where a search found it).
  pendingReveal = {
    view: crumbKey(stack[stack.length - 1]),
    key: fileKey({ ...file, folder_path: undefined }),
    name: file.name,
    fresh: false,
    told: false,
  };
  navigate(stack);
}

/** The file `showInFolder` is after, selected, if `view` is its folder and
 * lists it; else on to Cámara, or the view listed afresh (`revealStep`).
 * It's waited for while the view is on show, so «Recargar» chooses it too;
 * `listed` is false when the listing failed. */
function takeReveal(view: string, { fresh, listed }: { fresh: boolean; listed: boolean }): string | null {
  const reveal = pendingReveal;
  if (!reveal) return null;
  if (reveal.view !== view) {
    // Somewhere else now.
    pendingReveal = null;
    return null;
  }
  if (!listed) return null;
  const entries = visibleEntries();
  const index = entries.findIndex((entry) => entry.key === reveal.key);
  const step = revealStep({
    found: index >= 0,
    camera:
      state.stack.length === 1 &&
      entries.some((entry) => entry.kind === "virtual" && entry.folder.key === CAMERA.virtual),
    media: IMAGE_NAME.test(reveal.name) || VIDEO_NAME.test(reveal.name),
    fresh,
    askedFresh: reveal.fresh,
    told: reveal.told,
  });
  if (step === "camera") {
    pendingReveal = { ...reveal, view: crumbKey(CAMERA), fresh: false };
    window.setTimeout(() => navigate([ROOT, CAMERA]));
  } else if (step === "again") {
    reveal.fresh = true;
    // Unless a «Recargar» is on its way already (only those wait their turn).
    if (!listingsInFlight.has(view)) {
      window.setTimeout(() => {
        if (pendingReveal === reveal && crumbKey(currentCrumb()) === view) void refresh({ fresh: true });
      });
    }
  } else if (step === "missing") {
    reveal.told = true;
    toast(`«${reveal.name}» no está aquí: puede que se haya movido o borrado.`, "info", 8000);
  }
  if (step !== "select") return null;
  pendingReveal = null;
  state.visibleLimit = Math.max(state.visibleLimit, index + 1);
  state.selected = new Set([reveal.key]);
  state.anchor = reveal.key;
  state.cursor = reveal.key;
  return reveal.key;
}

/** Scroll to the entry `key` (selected by `takeReveal`), in the list or the grid. */
function revealEntry(key: string) {
  if (gridShown && photoGrid) {
    const index = gridKeys.get(key);
    if (index != null) photoGrid.reveal(index);
    return;
  }
  rowByKey.get(key)?.scrollIntoView({ block: "center" });
}

/** `status`'s errors, each said once while it lasts (`refreshSession`). */
const statusErrorsSaid = statusErrors();

/** Check the O2 session. Close the login window if it's active; open it if not, unless `prompt` is false. */
async function refreshSession(prompt = true) {
  const loggedOut = (raw: string): SessionStatus => ({
    logged_in: false,
    raw,
    phone: null,
    since: null,
    session: null,
    renews_silently: false,
    storage: null,
    services: state.session?.services,
    app_login: state.session?.app_login ?? false,
  });
  let status: SessionStatus;
  try {
    status = await invoke<SessionStatus>("get_session_status");
  } catch (error) {
    const message = String(error);
    // Not an ended session (`statusFailure`): said, without the login
    // window. The session known stays; with none, the window waits signed
    // out (its «Iniciar sesión» still there).
    if (statusFailure(message) === "error") {
      if (statusErrorsSaid.fresh(message)) toast(message, "error", 10000);
      if (!state.session) {
        state.session = loggedOut(message);
        renderSession();
      }
      return;
    }
    status = loggedOut(message);
  }
  showSession(status, prompt);
}

/** What a `status` said of the session, on screen: the sidebar and the
 * content (`renderSession`), and the login window closed if the session is
 * usable, or opened if not and `prompt`. */
function showSession(status: SessionStatus, prompt: boolean) {
  state.session = status;
  statusErrorsSaid.answered();
  if (noteService(status)) return;
  renderSession();
  if (status.logged_in) {
    hideLoginModal();
  } else if (prompt) {
    showLoginModal();
    setLoginStatus("Inicia sesión para acceder a tus archivos.");
  }
}

/** A `status` the backend sent to keep the web session alive found it
 * ended (keep_alive.rs, `session-ended`): shown as `refreshSession(false)`
 * would, without the login window. The next thing done asks for a login,
 * as for any ended session. The services the CLI logs in to stay as known
 * if the backend couldn't say them. */
function sessionEnded(status: SessionStatus) {
  showSession(
    {
      ...status,
      services: status.services?.length ? status.services : state.session?.services,
      app_login: status.app_login || state.session?.app_login === true,
    },
    false,
  );
}

// ---------- Actions ----------

function reportUploadSummary(summary: UploadSummary) {
  const conflicts = summary.conflicts?.length ?? 0;
  const leftOut = summary.left_out ?? 0;
  const links = summary.links ?? 0;
  const skipped =
    (summary.skipped
      ? ` ${summary.skipped} ya estaba${summary.skipped === 1 ? "" : "n"} en ${serviceShort()}.`
      : "") +
    (leftOut
      ? ` ${leftOut} omitido${leftOut === 1 ? "" : "s"}: ${serviceShort()} no acepta temporales .tmp ni metadatos de FrontPage (_vti_cnf).`
      : "") +
    (links ? ` ${plural(links, "enlace simbólico", "enlaces simbólicos")} sin seguir.` : "") +
    (conflicts ? ` ${conflicts} con otra versión en ${serviceShort()}: elige qué hacer.` : "");
  if (summary.failed.length) {
    toast(
      `${agree(summary.uploaded, "Subido", "Subidos")} ${summary.uploaded}. ${agree(summary.failed.length, "Falló", "Fallaron")} ${summary.failed.length}.${skipped} ${summary.failed[0]}`,
      "error",
      10000,
    );
    console.error(summary.failed);
  } else {
    toast(
      `${agree(summary.uploaded, "Subido", "Subidos")} ${plural(summary.uploaded, "archivo", "archivos")}.${skipped} ${serviceShort()} puede tardar unos segundos en mostrarlos.`,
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
    await inform(
      problems.length
        ? describeLocalProblems(problems, [spec.path])
        : `No hay nada que se pueda reparar: la extensión es la correcta y el perfil de color se lee bien. ${serviceShort()} lo rechaza por otra causa (vacío, dañado o incompleto).`,
      { title: "Reparar" },
    );
    return;
  }
  const choice = await choose(
    `${describeLocalProblems(problems, [spec.path])}\n\n«Reparar y reintentar» cambia esos archivos en tu disco (renombra o corrige el perfil de color, sin tocar su contenido ni su fecha) y vuelve a subir.`,
    { title: "Reparar", buttons: { ok: "Reparar y reintentar", cancel: "Cancelar" } },
  );
  if (choice !== "ok") return;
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
      `• ${plural(extension.length, "archivo", "archivos")} con la extensión equivocada (p. ej. ${baseName(e.path)} es ${e.is ?? "otra cosa"}${e.rename_to ? `: pasaría a ${baseName(e.rename_to)}` : ""}). ${serviceShort()} puede rechazarlos.`,
    );
  }
  const mislabelled = of("mislabelled");
  if (mislabelled.length) {
    lines.push(
      `• ${plural(mislabelled.length, "JPEG", "JPEG")} con un perfil de color que ${serviceShort()} no lee (MED-1000; p. ej. ${baseName(mislabelled[0].path)}). Se corrige el perfil sin tocar la imagen.`,
    );
  }
  const name = of("name");
  if (name.length) {
    lines.push(
      `• ${plural(name.length, "nombre", "nombres")} que ${serviceShort()} cambia (comillas alrededor, un punto al final; p. ej. ${baseName(name[0].path)}): no los volvería a encontrar y los subiría cada vez.`,
    );
  }
  const damaged = of("damaged");
  if (damaged.length) {
    lines.push(
      `• ${plural(damaged.length, "JPEG", "JPEG")} con el perfil de color dañado (p. ej. ${baseName(damaged[0].path)}): no se puede reparar sin riesgo; guárdalos de nuevo desde un editor de fotos. ${serviceShort()} los rechazará.`,
    );
  }
  for (const p of manual) {
    lines.push(
      `• ${baseName(p.path)}: ${serviceShort()} lo guardaría con otro nombre${p.rename_to ? `; renómbralo tú a ${baseName(p.rename_to)}` : ""} (lo que eliges no se renombra solo).`,
    );
  }
  return lines.join("\n");
}

/** Before an upload, look for what O2 would refuse or rename (`o2cloud
 * fix`, which only reads) and offer to repair it on the disk: the user's
 * choice (2026-12-03), nothing changes without it. The paths to upload,
 * with any renamed one's new name, or null to upload nothing. */
async function offerLocalRepairs(paths: string[]): Promise<string[] | null> {
  const checkId = queueOperation("library", `Comprobando qué rechazará ${serviceShort()}`, "Leyendo los archivos…", false);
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
    `En lo que vas a subir hay archivos que ${serviceShort()} rechazará o guardará con otro nombre:\n\n${describeLocalProblems(problems, paths)}` +
    (repairable.length
      ? "\n\n«Reparar y subir» cambia esos archivos en tu disco (renombra o corrige el perfil de color, sin tocar su contenido ni su fecha) y luego sube."
      : "");
  const choice = repairable.length
    ? await choose(text, {
        title: "Antes de subir",
        buttons: { yes: "Reparar y subir", no: "Subir sin reparar", cancel: "Cancelar" },
      })
    : await choose(text, {
        title: "Antes de subir",
        buttons: { ok: "Subir igualmente", cancel: "Cancelar" },
      });
  if (choice === "cancel") return null;
  if (choice !== "yes") return paths;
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
  // Where they go: the folder on show now, as they are dropped or chosen.
  // The checks that follow read every file without holding the window, and
  // the user may be somewhere else by the time they end.
  const crumb = currentCrumb();
  const repaired = await offerLocalRepairs(paths);
  if (!repaired) return;
  paths = repaired;
  // The check hashes files before the upload queue starts, which can take a
  // while on a slow disk. Show it as an operation with live progress instead
  // of a toast that disappears.
  const checkId = queueOperation(
    "library",
    "Comprobando duplicados",
    `Buscando en ${serviceShort()}…`,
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
    toast(`No hay nada que subir: ya estaba todo en ${serviceShort()}.`, "success");
    return;
  }
  // Actividad then counts only what goes up: say so, with
  // what was left out.
  const skipped = duplicates.length - uploadDuplicates.size;
  if (skipped) {
    toast(
      (onlyFiles
        ? plural(remaining.length, "archivo", "archivos")
        : plural(remaining.length, "elemento", "elementos")) +
        " a la cola; " +
        `${plural(skipped, "saltado porque ya estaba", "saltados porque ya estaban")} en ${serviceShort()}.`,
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
  /** With types chosen: the folder has no file of any of them. */
  no_matches: boolean;
  warnings: string[];
}

/** «Qué archivos» of a dialog (`prefix`: "sync" or "download"): the list,
 * «Otras extensiones…»'s field and what each choice takes. */
function typesChoice(prefix: "sync" | "download"): TypeChoice {
  return ($(`#${prefix}-types`) as HTMLSelectElement).value as TypeChoice;
}

function renderTypePicker(prefix: "sync" | "download") {
  const choice = typesChoice(prefix);
  $(`#${prefix}-ext-row`).classList.toggle("hidden", choice !== "custom");
  $(`#${prefix}-types-hint`).textContent =
    choice === "all" ? "" : `${typesHint(choice)} ${typesNote(prefix)}`;
  clearTypesError(prefix);
}

function clearTypesError(prefix: "sync" | "download") {
  $(`#${prefix}-ext`).removeAttribute("aria-invalid");
  $(`#${prefix}-error`).textContent = "";
}

function resetTypePicker(prefix: "sync" | "download") {
  ($(`#${prefix}-types`) as HTMLSelectElement).value = "all";
  ($(`#${prefix}-ext`) as HTMLInputElement).value = "";
  renderTypePicker(prefix);
}

/** The extensions chosen (none: every file), or null with the error said
 * in the dialog and the focus in its field. */
function readTypes(prefix: "sync" | "download"): string[] | null {
  const field = $(`#${prefix}-ext`) as HTMLInputElement;
  const chosen = chosenTypes(typesChoice(prefix), field.value);
  if ("ext" in chosen) return chosen.ext;
  field.setAttribute("aria-invalid", "true");
  $(`#${prefix}-error`).textContent = chosen.error;
  field.focus();
  return null;
}

/** Answers `#sync-modal`, while it is open. */
let syncAnswer: ((ext: string[] | null) => void) | null = null;

/** Which files «Sincronizar carpeta…» takes, into `target`; null if the
 * dialog is closed. */
function askSyncTypes(target: string): Promise<string[] | null> {
  finishSyncTypes(null);
  resetTypePicker("sync");
  $("#sync-what").textContent =
    `Sube a ${target} lo nuevo y lo cambiado de una carpeta del disco. Antes de hacer nada se compara y verás qué va a pasar.`;
  $("#sync-modal").classList.remove("hidden");
  return new Promise((resolve) => (syncAnswer = resolve));
}

function finishSyncTypes(ext: string[] | null) {
  const answer = syncAnswer;
  syncAnswer = null;
  $("#sync-modal").classList.add("hidden");
  answer?.(ext);
}

function submitSyncTypes(event: SubmitEvent) {
  event.preventDefault();
  const ext = readTypes("sync");
  if (ext) finishSyncTypes(ext);
}

/** «Sincronizar carpeta…»: a local folder into the folder shown, as the
 * CLI's `upload-dir --update` does it (the user's choice, 2026-12-03): new
 * and changed files go up, the old copies to O2's trash; and, if the user
 * says so after seeing the list, what the disk no longer has goes to the
 * trash too (`--delete`, at most what was shown). A dry run first. With
 * only some types of file chosen (`--ext`) nothing is removed. */
async function chooseSyncFolder() {
  if (!state.session?.logged_in) {
    showLoginModal();
    return;
  }
  if (groupedView() === "labels") {
    toast("Aquí no se puede subir: abre una carpeta o la raíz.", "info");
    return;
  }
  // A view that is no folder (Inicio, Recientes, Cámara…) syncs into the
  // root, where its uploads go.
  const here = currentCrumb();
  const crumb = here.virtual ? ROOT : here;
  const ext = await askSyncTypes(crumb.path === "/" ? serviceName() : crumb.path);
  if (!ext) return;
  const selected = await open({ directory: true, multiple: false, title: "Elige la carpeta que sincronizar" });
  if (!selected || Array.isArray(selected)) return;
  const repaired = await offerLocalRepairs([selected]);
  if (!repaired) return;
  const path = repaired[0];
  const name = baseName(path);
  const where = crumb.path === "/" ? serviceName() : crumb.path;
  const target = joinPath(crumb.path, name);
  const checkId = queueOperation("cli", `Sincronizar ${name}`, `Comparando con ${serviceShort()} (ensayo: no cambia nada)…`, true);
  let plan: SyncPlan;
  try {
    plan = await invoke<SyncPlan>("sync_plan", { path, folderId: crumb.id, delete: !ext.length, ext });
    finishOperation(checkId, "Comparada");
  } catch (error) {
    finishOperation(checkId, String(error), true);
    reportError(error);
    return;
  }
  if (plan.no_matches) {
    toast(syncNoMatches(name, ext), "info", 8000);
    return;
  }
  const deletions = plan.delete_items;
  const toSend = plan.upload + plan.update + plan.resume;
  if (plan.delete_refused && !toSend) {
    toast(syncUpToDate(name, target, ext), "success");
    return;
  }
  if (!toSend && !deletions) {
    toast(syncUpToDate(name, target, ext), "success", ext.length ? 8000 : undefined);
    return;
  }
  const lines = [
    `Sincronizar «${name}» con ${target}:`,
    "",
    ...(ext.length
      ? [`${onlyTypes(ext)}: lo demás no se sube ni se quita de ${serviceShort()}.`, ""]
      : []),
    `• ${plural(plan.upload, "archivo nuevo", "archivos nuevos")} que subir${plan.new_folders ? ` (${plural(plan.new_folders, "carpeta nueva", "carpetas nuevas")})` : ""}.`,
  ];
  if (plan.update) {
    lines.push(`• ${plural(plan.update, "archivo cambiado", "archivos cambiados")} que actualizar: la versión de ${serviceShort()} va a la papelera.`);
  }
  if (plan.resume) lines.push(`• ${plural(plan.resume, "archivo", "archivos")} a medias que terminar.`);
  if (plan.unchanged) lines.push(`• ${plural(plan.unchanged, "archivo igual", "archivos iguales")}: no se tocan.`);
  if (plan.older) lines.push(`• ${plural(plan.older, "archivo más nuevo", "archivos más nuevos")} en ${serviceShort()} que en el disco: no se tocan.`);
  // Names it never takes (a .tmp since CLI 2.4.2, one too long…) and
  // folders too deep: left out by the CLI.
  if (plan.beyond_limits) lines.push(`• ${plural(plan.beyond_limits, "archivo", "archivos")} por encima de los límites de ${serviceShort()} (de nombre, como los .tmp, o de carpetas): no se suben.`);
  if (deletions) {
    const examples = plan.delete_examples.join(", ");
    lines.push(
      "",
      `Y en ${serviceShort()} hay ${plural(plan.delete_files, "archivo", "archivos")} y ${plural(plan.delete_folders, "carpeta", "carpetas")} que ya no están en el disco (p. ej. ${examples}). «Sincronizar y quitar lo borrado» los manda a la papelera de ${serviceShort()} (60 días); «Sincronizar sin quitar nada» los deja.`,
    );
    // The CLI holds every deletion back while a file is left out
    // (`delete_withheld`), so as not to take its old copy.
    if (plan.beyond_limits) {
      lines.push(`Pero mientras quede algún archivo sin subir por los límites de ${serviceShort()}, no se quita nada: cámbiale el nombre o sácalo de la carpeta antes.`);
    }
    if (plan.duplicates) {
      lines.push(
        `Con eso también irían a la papelera ${plural(plan.duplicates, "copia repetida", "copias repetidas")} (iguales) de archivos que están más de una vez con su nombre.`,
      );
    }
    if (plan.warnings.some((w) => w.includes("more than half"))) {
      lines.push(`Ojo: es más de la mitad de lo que hay en esa carpeta de ${serviceShort()}. ¿Seguro que es la carpeta correcta?`);
    }
  }
  if (plan.delete_refused) {
    lines.push("", `No se puede quitar de ${serviceShort()} lo que ya no esté en el disco: ${plan.delete_refused}`);
  }
  lines.push("", "Se añade a la cola de transferencias.");
  const choice = deletions
    ? await choose(lines.join("\n"), {
        title: "Sincronizar carpeta",
        buttons: { yes: "Sincronizar y quitar lo borrado", no: "Sincronizar sin quitar nada", cancel: "Cancelar" },
      })
    : await choose(lines.join("\n"), {
        title: "Sincronizar carpeta",
        kind: "info",
        buttons: { ok: "Sincronizar", cancel: "Cancelar" },
      });
  if (choice === "cancel") return;
  const withDelete = deletions > 0 && choice === "yes";
  if (!toSend && !withDelete) return;
  await addJobs(
    [
      {
        spec: {
          kind: "upload_path" as const,
          path,
          folder_id: crumb.id,
          folder_path: crumb.path,
          sync: {
            delete: withDelete,
            delete_max: withDelete ? deletions : null,
            ...(ext.length ? { ext } : {}),
          },
        },
        name,
      },
    ],
    crumbKey(crumb),
  );
  toast(
    ext.length
      ? `«${name}» se sincronizará con ${where}: solo ${typesName(ext)}.`
      : `«${name}» se sincronizará con ${where}.`,
    "info",
  );
}

/** Choose local folders and send each as .zip (several, if large) to the folder shown. */
async function chooseZipFolders() {
  const selected = await open({
    multiple: true,
    directory: true,
    title: "Elige carpetas para subir como .zip",
  });
  if (!selected) return;
  await uploadZips(Array.isArray(selected) ? selected : [selected]);
}

/** Add these local folders to the upload queue, each to go as a .zip (or
 * several, of under 4 GB) into `target` or the folder shown. A .zip takes no
 * folders from O2's limit of about 10,000; the app makes it on this disk
 * first. */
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
    if (state.photos.selectWhenRead) {
      // What is chosen by hand wins over a selection still to come.
      state.photos.selectWhenRead = null;
      renderPhotos();
      return;
    }
    updatePhotosSelection();
  });

  const thumbnail = document.createElement("img");
  thumbnail.className = "photos-thumb";
  thumbnail.alt = "";

  const kind = document.createElement("span");
  kind.className = "photos-icon";
  kind.appendChild(icon(asset.media_type === "video" ? "file-video-camera" : "file-image"));

  const name = document.createElement("span");
  name.className = "photos-name";
  name.textContent = asset.name;

  const meta = document.createElement("span");
  meta.className = "photos-meta";
  const details: string[] = [];
  if (asset.date) details.push(formatDate(asset.date));
  if (asset.media_type === "video" && asset.duration > 0) {
    details.push(formatClipTime(asset.duration));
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
    badge.textContent = `Ya en ${serviceShort()}`;
    badge.classList.add("elsewhere");
  } else {
    badge.classList.add("hidden");
  }
  badge.title = copyPaths.join("\n");

  row.append(check, thumbnail, kind, name, meta, size, badge);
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
  $("#photos-empty").classList.toggle(
    "hidden",
    state.photos.loading || visible.length > 0 || (state.photos.reading && !photoFilterOn()),
  );

  const library = state.photos.syncingLibrary
    ? " · sincronizando biblioteca…"
    : state.libraryStats
      ? ` · biblioteca: ${plural(state.libraryStats.files, "archivo", "archivos")}`
      : "";
  const read = Math.min(state.photos.assets.length, state.photos.total).toLocaleString("es-ES");
  const total = state.photos.total.toLocaleString("es-ES");
  const progress = state.photos.reading
    ? ` · leyendo Fotos: ${read} de ${total}`
    : state.photos.truncated
      ? ` · leídos ${read} de ${total}`
      : "";
  const waiting = state.photos.selectWhenRead ? " · se seleccionarán al acabar de leer" : "";
  $("#photos-summary").textContent = state.photos.loading
    ? "Leyendo Fotos…"
    : `${plural(visible.length, noun.one, noun.many)} · ${formatSize(totalBytes)}${
        onO2 ? ` · ${onO2} ya en ${serviceShort()}` : ""
      }${progress}${library}${waiting}`;

  renderPhotoRows(visible.slice(0, state.photos.visibleLimit), existing);
  // Only when a read stopped halfway (it failed): it goes on from there.
  $("#photos-more-wrap").classList.toggle(
    "hidden",
    !state.photos.truncated || state.photos.reading || state.photos.loading,
  );
  $("#photos-dates-clear").classList.toggle("hidden", !state.photos.dateFilter);
  const ready = photosReady();
  const pending = visible.filter(
    (asset) => !photoInTarget(asset, existing) && !(photoMatch(asset)?.copies.length ?? 0),
  ).length;
  const pendingButton = $("#photos-select-pending") as HTMLButtonElement;
  const allButton = $("#photos-select-all") as HTMLButtonElement;
  const waitingFor = state.photos.selectWhenRead;
  pendingButton.disabled = state.photos.loading || (ready && pending === 0);
  allButton.disabled = state.photos.loading || (ready && visible.length === 0);
  setText(pendingButton, waitingFor === "pending" ? "Seleccionando pendientes…" : "Seleccionar pendientes");
  setText(allButton, waitingFor === "all" ? "Seleccionando todo…" : "Todo");
  pendingButton.setAttribute("aria-busy", String(waitingFor === "pending"));
  allButton.setAttribute("aria-busy", String(waitingFor === "all"));
  ($("#photos-select-none") as HTMLButtonElement).disabled =
    state.photos.selected.size === 0 && !waitingFor;
  updatePhotosSelection();

  if (!state.photos.loading && visible.length === 0) {
    $("#photos-empty-title").textContent =
      state.photos.assets.length === 0
        ? "No hay elementos en Fotos."
        : "No hay elementos que coincidan con el filtro.";
  }
}

/** A filter of the window's own (name, size, already uploaded) is on. */
function photoFilterOn(): boolean {
  return !!state.photos.filter.trim() || state.photos.onlyLarge || state.photos.hideExisting;
}

/** Everything of the list asked for is read, and matched with the
 * upload library: «pendiente» and «ya en O2» are known for all of it. */
function photosReady(): boolean {
  return (
    !state.photos.loading &&
    !state.photos.reading &&
    !state.photos.syncingLibrary &&
    state.photos.matching === 0
  );
}

/** The rows on show, by asset, in order. While what is shown only grows
 * at the end (a batch read, more rows as the list scrolls), the new rows
 * are added after them; anything else (a filter, a match, a selection of
 * many) draws them all again (`photoRowsStale`). */
let photoRowIds: string[] = [];
let photoRowsStale = true;
let photoRowsFilter = "";

function renderPhotoRows(shown: PhotoAsset[], existing: Set<string>) {
  const list = $("#photos-list");
  const filter = JSON.stringify([state.photos.filter, state.photos.onlyLarge, state.photos.hideExisting]);
  if (filter !== photoRowsFilter) {
    photoRowsFilter = filter;
    photoRowsStale = true;
  }
  const row = (asset: PhotoAsset) => createPhotoRow(asset, photoInTarget(asset, existing), photoMatch(asset));
  const grows =
    !photoRowsStale &&
    photoRowIds.length <= shown.length &&
    photoRowIds.every((id, index) => shown[index].id === id);
  if (grows) {
    if (shown.length > photoRowIds.length) list.append(...shown.slice(photoRowIds.length).map(row));
  } else {
    list.replaceChildren(...shown.map(row));
  }
  photoRowIds = shown.map((asset) => asset.id);
  photoRowsStale = false;
}

/** How near its end a list is scrolled for more of its rows to be drawn. */
const LIST_END_MARGIN = 800;

function nearListEnd(list: HTMLElement): boolean {
  return list.scrollTop + list.clientHeight >= list.scrollHeight - LIST_END_MARGIN;
}

/** The list was scrolled near its end: a page more of rows, as soon as
 * they are read. */
function showMorePhotoRows() {
  if (state.photos.visibleLimit > photoRowIds.length) return;
  state.photos.visibleLimit = photoRowIds.length + PHOTO_PAGE;
  renderPhotos();
}

function hidePhotos() {
  $("#photos-modal").classList.add("hidden");
  // What was being read or matched for it is of no use any more.
  photosSeq++;
  state.photos.reading = false;
  state.photos.selectWhenRead = null;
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
/** A conflict dialog's «Marcar todos», from its boxes, which it returns. */
function syncConflictAll(prefix: "library" | "upload") {
  const boxes = conflictBoxes(`#${prefix}-conflict-list`);
  const ticked = boxes.filter((box) => box.checked).length;
  const all = $(`#${prefix}-conflict-all`) as HTMLInputElement;
  all.checked = ticked > 0 && ticked === boxes.length;
  all.indeterminate = ticked > 0 && ticked < boxes.length;
  all.parentElement?.classList.toggle("hidden", boxes.length < 2);
  return boxes;
}

function syncLibraryConflict() {
  const boxes = syncConflictAll("library");
  const ticked = boxes.filter((box) => box.checked).length;
  $("#library-conflict-continue").textContent = !ticked
    ? boxes.length === 1
      ? "Saltar"
      : "Saltar todos"
    : `Subir ${ticked === 1 ? "el marcado" : `los ${ticked.toLocaleString("es-ES")} marcados`}`;
}

function syncUploadConflicts() {
  const boxes = syncConflictAll("upload");
  const texts = conflictButtons(uploadConflictGroups, boxes.map((box) => box.checked));
  $("#upload-conflict-overwrite").textContent = texts.overwrite;
  $("#upload-conflict-continue").textContent = texts.ignore;
  const keep = $("#upload-conflict-keep") as HTMLButtonElement;
  keep.classList.toggle("hidden", !texts.keep);
  keep.textContent = texts.keep?.label ?? "";
  keep.disabled = !!texts.keep?.disabled;
}

/** Ask, file by file, which duplicates to upload again. `others`: how many
 * of the chosen go to the queue in any case. */
function askLibraryConflict(
  items: ConflictItem[],
  destination: string,
  others = 0,
): Promise<ConflictChoice> {
  if (conflictResolve) conflictResolve({ kind: "cancel" });
  const where = destination === "/" ? `la raíz de ${serviceName()}` : destination;
  const rest = others
    ? ` ${others === 1 ? "El otro elemento va" : `Los otros ${others.toLocaleString("es-ES")} van`} a la cola igualmente.`
    : "";
  $("#library-conflict-text").textContent =
    (items.length === 1
      ? `«${items[0].name}» ya está en ${serviceShort()} en otra carpeta. Sáltalo o sube otra copia a ${where}.`
      : `${items.length.toLocaleString("es-ES")} archivos ya están en ${serviceShort()} en otras carpetas. Sáltalos, súbelos todos de nuevo a ${where} o marca solo los que quieras subir.`) +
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

/** What the «Otra versión en O2» dialog was closed with: «keep» both or
 * overwrite these (none: all ignored). */
interface UploadChoice {
  action: ConflictAction;
  chosen: ConflictGroup[];
}

let uploadConflictResolve: ((choice: UploadChoice) => void) | null = null;
/** The open dialog's boxes, in order. */
let uploadConflictGroups: ConflictGroup[] = [];

const ignoreAll: UploadChoice = { action: "overwrite", chosen: [] };

/**
 * Ask what to do with the files O2 already has with the same name and another
 * size: ignore them, overwrite them or keep both.
 */
function askUploadConflicts(conflicts: UploadConflict[], destination: string | null): Promise<UploadChoice> {
  if (uploadConflictResolve) uploadConflictResolve(ignoreAll);
  const where =
    destination === null
      ? `sus carpetas de ${serviceShort()}`
      : destination === "/"
        ? `la raíz de ${serviceName()}`
        : destination;
  const groups = groupConflicts(conflicts);
  uploadConflictGroups = groups;
  $("#upload-conflict-text").textContent = conflictQuestion(groups, where, serviceShort());
  const list = $("#upload-conflict-list");
  list.replaceChildren();
  for (const conflict of groups) {
    const row = document.createElement("label");
    row.className = "conflict-item";
    const check = document.createElement("input");
    check.type = "checkbox";
    check.checked = false;
    const copy = document.createElement("div");
    copy.className = "conflict-copy";
    const name = document.createElement("strong");
    name.textContent = conflict.name;
    const sizes = document.createElement("span");
    sizes.textContent =
      `Aquí: ${formatSize(conflict.size)}, ${formatDate(conflict.modified ?? null)} · ` +
      `En ${serviceShort()}: ${formatSize(conflict.cloud.size)}, ${formatDate(conflict.cloud.modified ?? null)}` +
      // Which ones «Conservar las dos» leaves out, when it is for others.
      (!canKeepBoth(conflict) && groups.some(canKeepBoth) ? " · No se pueden conservar las dos" : "");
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

/** Close the «Otra versión en O2» dialog: overwriting or keeping both of
 * those ticked (none: of all), or ignoring them all. */
function finishUploadConflicts(action?: ConflictAction) {
  const ticked = conflictBoxes("#upload-conflict-list").map((box) => box.checked);
  const choice = action ? { action, chosen: conflictChoice(uploadConflictGroups, ticked, action) } : ignoreAll;
  $("#upload-conflict-modal").classList.add("hidden");
  const resolve = uploadConflictResolve;
  uploadConflictResolve = null;
  resolve?.(choice);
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
      "Cúmulo necesita permiso para leer tu biblioteca y subir los originales, también los que solo están en iCloud.";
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

/** How many items each read after the first page asks PhotoKit for. */
const PHOTO_BATCH = 1000;

/** The first page at once; then the rest of the library in the background
 * (`readRestOfPhotos`), so filters and «Seleccionar pendientes» go by all
 * of it. Names and sizes come from the app's cache when it has them
 * (`photo_cache.rs`): the first time, some 1-2 minutes for 50,000 items;
 * after that, seconds. */
async function loadPhotos() {
  const seq = ++photosSeq;
  state.photos.loading = true;
  state.photos.reading = false;
  state.photos.syncingLibrary = true;
  state.photos.matching = 0;
  state.photos.selectWhenRead = null;
  state.photos.assets = [];
  state.photos.total = 0;
  state.photos.truncated = false;
  state.photos.nextOffset = 0;
  state.photos.matches.clear();
  state.photos.visibleLimit = PHOTO_PAGE;
  photoRowsStale = true;
  renderPhotos();

  // Matches wait for the library sync, then go one batch after another.
  const libraryPromise = invoke<LibraryStats>("library_sync", { force: false })
    .then((stats) => {
      if (seq === photosSeq) state.libraryStats = stats;
    })
    .catch((error) => {
      console.error(error);
    })
    .finally(() => {
      if (seq !== photosSeq) return;
      state.photos.syncingLibrary = false;
      renderPhotos();
      selectWhenReady();
    });
  state.photos.matchPromise = libraryPromise;

  try {
    const list = await invoke<PhotoList>("photos_list", photoListArgs(0));
    if (seq !== photosSeq) return;
    state.photos.assets = list.assets;
    state.photos.total = list.total;
    state.photos.truncated = list.truncated;
    state.photos.nextOffset = PHOTO_PAGE;
    matchPhotoBatch(seq, list.assets);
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
  // The rest in the background: the window is usable meanwhile.
  if (seq === photosSeq) void readRestOfPhotos(seq);
}

/** The rest of the list, a batch at a time, while the window is open and
 * its filters the same. A batch that fails stops it; «Seguir leyendo»
 * goes on from there. */
async function readRestOfPhotos(seq: number) {
  if (!state.photos.truncated || state.photos.reading) return;
  state.photos.reading = true;
  renderPhotos();
  const ids = new Set(state.photos.assets.map((asset) => asset.id));
  while (seq === photosSeq && state.photos.truncated) {
    const offset = state.photos.nextOffset;
    let list: PhotoList;
    try {
      list = await invoke<PhotoList>("photos_list", { ...photoListArgs(offset), limit: PHOTO_BATCH });
    } catch (error) {
      if (seq !== photosSeq) return;
      state.photos.reading = false;
      renderPhotos();
      selectWhenReady();
      reportError(error);
      return;
    }
    if (seq !== photosSeq) return;
    // An item added to Fotos meanwhile moves the rest one place: the one
    // read twice is kept once.
    const fresh = list.assets.filter((asset) => !ids.has(asset.id));
    for (const asset of fresh) ids.add(asset.id);
    state.photos.assets.push(...fresh);
    state.photos.total = list.total;
    state.photos.truncated = list.truncated;
    state.photos.nextOffset = offset + PHOTO_BATCH;
    matchPhotoBatch(seq, fresh);
    renderPhotos();
  }
  if (seq !== photosSeq) return;
  state.photos.reading = false;
  renderPhotos();
  selectWhenReady();
}

/** Ask whether these items are already in the account (the upload
 * library), after the batches before them. */
function matchPhotoBatch(seq: number, assets: PhotoAsset[]) {
  if (!assets.length) return;
  state.photos.matching += 1;
  const previous = state.photos.matchPromise ?? Promise.resolve();
  state.photos.matchPromise = previous.then(async () => {
    if (seq !== photosSeq) return;
    try {
      const crumb = PHOTOS_TARGET;
      const matches = await invoke<PhotoLibraryMatch[]>("library_match_photos", {
        assets,
        folderId: crumb.id,
        folderPath: crumb.path,
      });
      if (seq !== photosSeq) return;
      for (const match of matches) state.photos.matches.set(match.asset_id, match);
      // Rows on show may now say «ya en O2», or go with «Ocultar…».
      const shown = new Set(photoRowIds);
      if (state.photos.hideExisting || matches.some((match) => shown.has(match.asset_id))) {
        photoRowsStale = true;
      }
    } catch (error) {
      console.error(error);
    } finally {
      if (seq === photosSeq) {
        state.photos.matching -= 1;
        renderPhotos();
        selectWhenReady();
      }
    }
  });
}

/** «Seleccionar pendientes» or «Todo» asked for before all was read:
 * done now that it is. */
function selectWhenReady() {
  const wanted = state.photos.selectWhenRead;
  if (!wanted || !photosReady()) return;
  state.photos.selectWhenRead = null;
  if (wanted === "pending") selectPendingPhotos();
  else selectAllPhotos();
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
    `Se subirán a la raíz de ${serviceName()}, con la Cámara: todo lo que llega de Fotos y del móvil va junto.`;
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
  if (!photosReady()) {
    state.photos.selectWhenRead = "pending";
    renderPhotos();
    return;
  }
  const existing = existingPhotoKeys();
  state.photos.selected.clear();
  photoRowsStale = true;
  for (const asset of visiblePhotos(existing)) {
    if (!photoInTarget(asset, existing) && !photoMatch(asset)?.copies.length) {
      state.photos.selected.add(asset.id);
    }
  }
  renderPhotos();
}

function selectAllPhotos() {
  if (!photosReady()) {
    state.photos.selectWhenRead = "all";
    renderPhotos();
    return;
  }
  state.photos.selected.clear();
  photoRowsStale = true;
  for (const asset of visiblePhotos(existingPhotoKeys())) {
    state.photos.selected.add(asset.id);
  }
  renderPhotos();
}

function clearPhotoSelection() {
  state.photos.selected.clear();
  state.photos.selectWhenRead = null;
  photoRowsStale = true;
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
    if (state.photos.syncingLibrary || state.photos.matching > 0) {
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
      toast(`No hay nada que subir: ya estaba todo en ${serviceShort()}.`, "success");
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
      defaultPath: safeDownloadName(files[0].name, IS_WINDOWS),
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
        dest: await join(dir, safeDownloadName(file.name, IS_WINDOWS)),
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
  updated?: number;
  skipped: number;
  joined: number;
  deleted?: number;
  deleted_folders?: number;
  failed: string[];
  delete_withheld?: string[];
  trash?: string | null;
}

/** What `download_plan` says a dry run would do: nothing has changed. */
interface DownloadPlan {
  files: number;
  download: number;
  resume: number;
  update: number;
  skipped: number;
  delete_files: number;
  delete_folders: number;
  bytes: number;
  examples: string[];
  delete_examples: string[];
  failed: string[];
  delete_withheld: string[];
}

/**
 * Download folders, with everything in them, and any files selected with
 * them, into a local folder chosen once. Each folder lands as a folder of
 * its name; files already there with the same size are skipped and cut
 * downloads resumed, so downloading again (or «Reintentar») carries on.
 * `update` replaces changed files, and `delete` (with it) moves aside local
 * extras so the folder mirrors the cloud; `preview` shows the dry run first.
 */
async function downloadFolders(folders: RemoteFolder[], files: LogicalFile[] = []) {
  if (!folders.length) return;
  openDownloadModal({ kind: "folders", folders, files });
}

/** A folder or label download being asked about in `#download-modal`. */
type DownloadRequest =
  | { kind: "folders"; folders: RemoteFolder[]; files: LogicalFile[] }
  | { kind: "label"; label: string; name: string };

/** How to download folders: what `#download-modal` says. */
interface DownloadChoice {
  update: boolean;
  delete: boolean;
  /** Only those files (`--ext`); none, everything. */
  ext: string[];
}

let downloading:
  | {
      request: DownloadRequest;
      destination: string | null;
      plan: DownloadPlan | null;
      /** What the plan was made with, and so what is downloaded. */
      choice: DownloadChoice | null;
      busy: boolean;
    }
  | null = null;

function openDownloadModal(request: DownloadRequest) {
  downloading = { request, destination: null, plan: null, choice: null, busy: false };
  const folders = request.kind === "folders";
  $("#download-title").textContent = folders
    ? request.folders.length === 1 && !request.files.length
      ? "Descargar carpeta"
      : "Descargar carpetas"
    : "Descargar grupo";
  const what =
    request.kind === "folders"
      ? request.folders.length === 1 && !request.files.length
        ? `Se descargará «${request.folders[0].name}» con todo lo que tiene dentro, como una carpeta de su nombre.`
        : `Se descargarán ${plural(request.folders.length, "carpeta", "carpetas")}${
            request.files.length ? ` y ${plural(request.files.length, "archivo", "archivos")}` : ""
          }, cada uno como carpeta de su nombre.`
      : `Se descargarán todas las fotos y vídeos de «${request.name}» en una carpeta con su nombre.`;
  $("#download-what").textContent = what;
  $("#download-what").dataset.all = what;
  // A label is downloaded whole.
  $("#download-types-box").classList.toggle("hidden", !folders);
  resetTypePicker("download");
  $("#download-modes").classList.toggle("hidden", !folders);
  ($("#download-preview") as HTMLInputElement).checked = true;
  for (const radio of document.querySelectorAll<HTMLInputElement>('input[name="download-mode"]')) {
    radio.checked = radio.value === "missing";
    radio.disabled = false;
  }
  renderDownloadTypes();
  $("#download-plan").replaceChildren();
  $("#download-plan").classList.add("hidden");
  $("#download-error").textContent = "";
  const submit = $("#download-submit") as HTMLButtonElement;
  submit.textContent = "Elegir carpeta…";
  submit.disabled = false;
  submit.removeAttribute("aria-busy");
  $("#download-modal").classList.remove("hidden");
}

function hideDownloadModal() {
  $("#download-modal").classList.add("hidden");
  downloading = null;
}

/** The chosen option for what to do with local files: missing (default),
 * update (`--update`) or mirror (`--update --delete`), and of which files.
 * Null, with the error said, if the extensions written aren't such. */
function chosenDownloadOptions(): DownloadChoice | null {
  const ext = readTypes("download");
  if (!ext) return null;
  const mode = document.querySelector<HTMLInputElement>('input[name="download-mode"]:checked')?.value ?? "missing";
  return { update: mode !== "missing", delete: mode === "mirror", ext };
}

/** What follows from the types chosen: what the dialog says it downloads,
 * and no mirror, which would remove from the disk. */
function renderDownloadTypes() {
  const request = downloading?.request;
  if (!request) return;
  renderTypePicker("download");
  const choice = request.kind === "folders" ? typesChoice("download") : "all";
  const only = choice !== "all";
  const mirror = document.querySelector<HTMLInputElement>('input[name="download-mode"][value="mirror"]')!;
  if (only && mirror.checked) {
    document.querySelector<HTMLInputElement>('input[name="download-mode"][value="missing"]')!.checked = true;
  }
  mirror.disabled = only;
  $("#download-mirror-why").classList.toggle("hidden", !only);
  const what = $("#download-what");
  if (request.kind !== "folders" || !only) {
    what.textContent = what.dataset.all ?? "";
    return;
  }
  const folder =
    request.folders.length === 1
      ? `De «${request.folders[0].name}» se descargará solo lo elegido abajo, en una carpeta de su nombre.`
      : `De las ${request.folders.length} carpetas se descargará solo lo elegido abajo, cada una en una carpeta de su nombre.`;
  what.textContent = request.files.length
    ? `${folder} ${
        request.files.length === 1
          ? "El archivo que has seleccionado se descarga sea del tipo que sea."
          : `Los ${request.files.length} archivos que has seleccionado se descargan sean del tipo que sean.`
      }`
    : folder;
}

/** Forget a preview when the strategy changes: the next try asks for a
 * folder and plans afresh. */
function resetDownloadPlan() {
  if (!downloading) return;
  // Another object, so a preview still on its way for what was chosen
  // before is dropped.
  downloading = { ...downloading, plan: null, choice: null, destination: null, busy: false };
  $("#download-submit").removeAttribute("aria-busy");
  const plan = $("#download-plan");
  plan.replaceChildren();
  plan.classList.add("hidden");
  $("#download-error").textContent = "";
  const submit = $("#download-submit") as HTMLButtonElement;
  submit.textContent = "Elegir carpeta…";
  submit.disabled = false;
}

function chooseDownloadFolder(request: DownloadRequest): Promise<string | null> {
  const count =
    request.kind === "folders" ? request.folders.length + request.files.length : 1;
  return open({
    directory: true,
    title:
      count === 1
        ? `Elige dónde guardar «${request.kind === "folders" ? request.folders[0].name : request.name}»`
        : `Elige dónde guardar ${count} elementos`,
  }).then((dir) => (typeof dir === "string" && dir ? dir : null));
}

async function addDownloadJobs(request: DownloadRequest, dest: string, choice: DownloadChoice) {
  if (request.kind === "label") {
    await addJobs([
      {
        spec: {
          kind: "download_label" as const,
          label: request.label,
          name: request.name,
          dest,
        },
        name: request.name,
        size: 0,
      },
    ]);
    return;
  }
  const { update, delete: remove, ext } = choice;
  await addJobs(
    request.folders.map((folder) => ({
      spec: {
        kind: "download_folder" as const,
        id: folder.id,
        name: folder.name,
        dest,
        update,
        delete: remove,
        ...(ext.length ? { ext } : {}),
      },
      name: folder.name,
      // With types, how much of it comes down isn't known.
      size: ext.length ? 0 : folder.size,
    })),
  );
  if (request.files.length) await downloadFiles(request.files, dest);
}

/** The preview is over and its «Descargar» pressed, or there was no preview:
 * queue the downloads for the chosen folder and close the dialog. */
async function startDownload(request: DownloadRequest, dest: string, choice: DownloadChoice) {
  hideDownloadModal();
  await addDownloadJobs(request, dest, choice);
}

async function submitDownloadForm(event: SubmitEvent) {
  event.preventDefault();
  const flow = downloading;
  if (!flow || flow.busy) return;
  const error = $("#download-error");
  const submit = $("#download-submit") as HTMLButtonElement;

  if (flow.destination && flow.plan && flow.choice) {
    // The preview was shown: download what it said (or close if nothing).
    const empty =
      downloadPlanEmpty(flow.plan) &&
      !(flow.request.kind === "folders" && flow.request.files.length > 0);
    if (empty) {
      hideDownloadModal();
      return;
    }
    await startDownload(flow.request, flow.destination, flow.choice);
    return;
  }

  // Before the folder is asked for: what is written may not do.
  const choice = chosenDownloadOptions();
  if (!choice) return;
  const dest = await chooseDownloadFolder(flow.request);
  if (!dest || downloading !== flow) return;
  const preview = ($("#download-preview") as HTMLInputElement).checked;
  if (!preview) {
    await startDownload(flow.request, dest, choice);
    return;
  }
  flow.destination = dest;
  flow.busy = true;
  submit.disabled = true;
  submit.textContent = "Comprobando…";
  submit.setAttribute("aria-busy", "true");
  error.textContent = "";
  const { update, delete: remove, ext } = choice;
  try {
    let plan: DownloadPlan;
    if (flow.request.kind === "label") {
      plan = await invoke<DownloadPlan>("download_plan", {
        folderId: null,
        labelId: flow.request.label,
        dest,
        update: false,
        delete: false,
        service: currentService,
      });
    } else {
      const plans = await Promise.all(
        flow.request.folders.map((folder) =>
          invoke<DownloadPlan>("download_plan", {
            folderId: folder.id,
            labelId: null,
            dest,
            update,
            delete: remove,
            ext,
            service: currentService,
          }),
        ),
      );
      plan = mergeDownloadPlans(plans);
    }
    if (downloading !== flow) return;
    flow.plan = plan;
    flow.choice = choice;
    flow.busy = false;
    submit.removeAttribute("aria-busy");
    renderDownloadPlan(plan, flow.request.kind === "folders" ? flow.request.files.length : 0, ext);
    const empty =
      downloadPlanEmpty(plan) &&
      !(flow.request.kind === "folders" && flow.request.files.length > 0);
    submit.textContent = empty ? "Cerrar" : "Descargar";
    submit.disabled = false;
    submit.focus();
  } catch (err) {
    if (downloading !== flow) return;
    flow.destination = null;
    flow.busy = false;
    submit.removeAttribute("aria-busy");
    submit.disabled = false;
    submit.textContent = "Elegir carpeta…";
    error.textContent = String(err);
  }
}

function mergeDownloadPlans(plans: DownloadPlan[]): DownloadPlan {
  const merged: DownloadPlan = {
    files: 0,
    download: 0,
    resume: 0,
    update: 0,
    skipped: 0,
    delete_files: 0,
    delete_folders: 0,
    bytes: 0,
    examples: [],
    delete_examples: [],
    failed: [],
    delete_withheld: [],
  };
  for (const plan of plans) {
    merged.files += plan.files;
    merged.download += plan.download;
    merged.resume += plan.resume;
    merged.update += plan.update;
    merged.skipped += plan.skipped;
    merged.delete_files += plan.delete_files;
    merged.delete_folders += plan.delete_folders;
    merged.bytes += plan.bytes;
    for (const name of plan.examples) {
      if (merged.examples.length < 12) merged.examples.push(name);
    }
    for (const name of plan.delete_examples) {
      if (merged.delete_examples.length < 12) merged.delete_examples.push(name);
    }
    merged.failed.push(...plan.failed);
    merged.delete_withheld.push(...plan.delete_withheld);
  }
  return merged;
}

function downloadPlanEmpty(plan: DownloadPlan): boolean {
  return plan.download + plan.update + plan.delete_files + plan.delete_folders === 0;
}

function renderDownloadPlan(plan: DownloadPlan, extraFiles = 0, ext: string[] = []) {
  const box = $("#download-plan");
  box.replaceChildren();
  box.classList.remove("hidden");
  const p = (text: string, className?: string) => {
    const line = document.createElement("p");
    if (className) line.className = className;
    line.textContent = text;
    box.appendChild(line);
    return line;
  };
  const list = (items: string[]) => {
    if (!items.length) return;
    const ul = document.createElement("ul");
    ul.className = "download-plan-list";
    for (const item of items) {
      const li = document.createElement("li");
      li.textContent = item;
      ul.appendChild(li);
    }
    box.appendChild(ul);
  };
  const total = plan.download + plan.update;
  if (plan.download > 0) {
    const resumed =
      plan.resume > 0
        ? ` (${plan.resume} ${plan.resume === 1 ? "se reanudará" : "se reanudarán"} desde donde se quedó)`
        : "";
    p(
      plan.download === 1
        ? `Se descargará 1 archivo${resumed}.`
        : `Se descargarán ${plan.download} archivos${resumed}.`,
    );
  }
  if (plan.update > 0) {
    p(
      plan.update === 1
        ? "Se actualizará 1 archivo con la copia nueva de O2."
        : `Se actualizarán ${plan.update} archivos con la copia nueva de O2.`,
    );
  }
  if (total > 0) {
    if (total > 1 || plan.bytes > 0) p(`En total, ${formatSize(plan.bytes)}.`);
    list(plan.examples);
    if (total > plan.examples.length) {
      p(`…y ${total - plan.examples.length} ${total - plan.examples.length === 1 ? "archivo más" : "archivos más"}.`);
    }
  }
  if (plan.skipped > 0) {
    p(`${plan.skipped} ${plan.skipped === 1 ? "ya está" : "ya están"} al día y no se ${plan.skipped === 1 ? "toca" : "tocan"}.`);
  }
  if (plan.delete_files + plan.delete_folders > 0) {
    const moved = [
      plan.delete_files ? `${plan.delete_files} ${plan.delete_files === 1 ? "archivo" : "archivos"}` : "",
      plan.delete_folders ? `${plan.delete_folders} ${plan.delete_folders === 1 ? "carpeta" : "carpetas"}` : "",
    ]
      .filter(Boolean)
      .join(" y ");
    p(`Se apartarán del disco ${moved}; se guardan en .o2cloud-trash dentro de la carpeta.`, "download-plan-warn");
    list(plan.delete_examples);
  }
  for (const why of plan.delete_withheld) p(why, "download-plan-warn");
  if (plan.failed.length) {
    p(`No se ${plan.failed.length === 1 ? "ha podido comprobar 1 archivo" : `han podido comprobar ${plan.failed.length} archivos`}.`, "download-plan-warn");
    list(plan.failed);
  }
  if (extraFiles > 0) {
    p(`Además se ${extraFiles === 1 ? "descargará 1 archivo seleccionado" : `descargarán ${extraFiles} archivos seleccionados`}.`);
  }
  if (downloadPlanEmpty(plan) && !plan.failed.length && extraFiles === 0) {
    p(nothingToDownload(plan.skipped > 0 || plan.files > 0, ext));
  }
}

/** In a label's view (`label:<id>`: a moment, place, person or album), its
 * «Descargar todo…» asks for the whole label through `download-dir --label`. */
function openLabelDownload() {
  const crumb = currentCrumb();
  const view = crumb.virtual ?? "";
  if (!view.startsWith("label:")) return;
  openDownloadModal({
    kind: "label",
    label: view.slice("label:".length),
    name: crumb.sourceName ?? crumb.name,
  });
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
      ? ` Se borra el archivo de ${serviceName()}, no solo de esta vista.`
      : "";
  const ok = await confirmAction(`¿Mover ${what} a la papelera de ${serviceShort()}?${note}`, {
    title: "Mover a la papelera",
    ok: "Mover a la papelera",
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
      service: currentService,
    });
    deleted = true;
    for (const { folder } of folders) {
      repathPins(folder.id, folder.path ?? (crumb.virtual ? null : joinPath(crumb.path, folder.name)), null);
    }
    void refreshTrashCount();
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
    // Only these: what was selected while they went stays selected.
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

/** Why an entry can't be renamed, if it can't: as `cantAddress`, except that a
 * file in parts of the app's own format can be, from its folder: the backend
 * renames its parts and its manifest together. */
function cantRename(entry: FolderEntry | FileEntry): string | null {
  if (entry.kind === "file") {
    const file = entry.file;
    if (file.chunked && !file.cli_split && !file.incomplete) {
      return file.manifest_id != null && partsFolder(file) !== undefined ? null : "Ábrelo desde su carpeta";
    }
  }
  return cantAddress(entry);
}

/** The ID of the folder the file's parts are in (`null`: the root); none
 * (`undefined`) where it isn't known: a search or a grouping of folders. */
function partsFolder(file: LogicalFile): number | null | undefined {
  if (file.folder_path != null) return undefined;
  const crumb = currentCrumb();
  return crumb.virtual ? undefined : crumb.id;
}

/** What `rename_entry` takes of a file in parts, so that its parts and its
 * manifest are renamed with it. */
function inPartsOf(file: LogicalFile) {
  const folderId = partsFolder(file);
  if (!file.chunked || file.manifest_id == null || folderId === undefined) return null;
  return {
    name: file.name,
    parts: file.parts,
    manifestId: file.manifest_id,
    folderId,
    cliSplit: file.cli_split,
  };
}

/** What the CLI takes for an entry: its ID, a folder's or a file's
 * (`folder`: the backend names it `folder:<id>` or `file:<id>`, as O2's
 * files and folders number apart), or a file in parts by its path (the CLI
 * then acts on every part). */
function addressOf(entry: FolderEntry | FileEntry): { id: number; folder: boolean; splitPath: string | null } {
  if (entry.kind === "folder") return { id: entry.folder.id, folder: true, splitPath: null };
  const file = entry.file;
  if (file.cli_split) {
    return { id: file.parts[0]?.id ?? 0, folder: false, splitPath: joinPath(folderPathOf(file) ?? "/", file.name) };
  }
  return { id: file.normal_id ?? 0, folder: false, splitPath: null };
}

/** The IDs a file goes by, as `delete_entries` and `move_entries` take them. */
function fileIds(file: LogicalFile) {
  return file.chunked
    ? { ids: file.parts.map((part) => part.id), manifest_id: file.manifest_id }
    : { ids: file.normal_id != null ? [file.normal_id] : [], manifest_id: null };
}

let renaming: FolderEntry | FileEntry | null = null;

function openRename(entry: FolderEntry | FileEntry) {
  if (cantRename(entry)) return;
  renaming = entry;
  namingPerson = null;
  $("#rename-title").textContent = entry.kind === "folder" ? "Renombrar carpeta" : "Renombrar archivo";
  // Ready again, whatever a person's naming left (it lets go of the button
  // only while the dialog is still its own).
  ($("#rename-ok") as HTMLButtonElement).disabled = false;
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
  namingPerson = null;
}

async function submitRename(event: SubmitEvent) {
  event.preventDefault();
  if (namingPerson) {
    await submitPersonName(namingPerson);
    return;
  }
  const entry = renaming;
  if (!entry) return;
  const name = ($("#rename-name") as HTMLInputElement).value.trim();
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
  // As a person's naming: the dialog may be closed meanwhile, or opened
  // for something else (another entry, a person's name), and only its own
  // is closed, told why or given its button back.
  const asking = () => renaming === entry;
  try {
    const { id, folder, splitPath } = addressOf(entry);
    const inParts = entry.kind === "file" ? inPartsOf(entry.file) : null;
    await invoke("rename_entry", { id, folder, splitPath, newName: name, service: currentService, inParts });
    if (entry.kind === "folder") {
      const from = folderPin(entry)?.path ?? null;
      if (from || pinOf(entry.folder.id)) {
        repathPins(entry.folder.id, from, joinPath(parentPath(from ?? pinOf(entry.folder.id)!.path), name));
      }
    }
    if (asking()) hideRename();
    renameInView(entry, name);
    toast(`«${entry.name}» ahora se llama «${name}»`, "success");
  } catch (err) {
    const message = String(err);
    if (isSessionError(message) || !asking()) {
      if (asking()) hideRename();
      reportError(err);
    } else {
      error.textContent = message.split("\n")[0];
      error.title = message;
    }
  } finally {
    if (asking()) {
      button.disabled = false;
      button.textContent = "Renombrar";
    }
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

/** What `move_entries` says: the folders O2 wouldn't move whole, now moved
 * in parts by a job of the queue. */
interface MovedEntries {
  in_parts: { job: string; id: number; name: string }[];
  /** What O2 refused, one named error each; the rest was moved. */
  failed: string[];
  /** Which of the files (by position) and folders (by ID) those are. */
  failed_files: number[];
  failed_folders: number[];
}

/** «Mover a…» and «Copiar a…»: what goes (`MoveSource`: where it can't
 * go), and the folder being looked at. */
let moving:
  | (MoveSource & {
      entries: (FolderEntry | FileEntry)[];
      stack: Crumb[];
      seq: number;
      /** Going up: the folder it came from, to put the focus back on. */
      cameFrom?: string;
    })
  | null = null;

/** Go to the folder `stack` ends in, in «Mover a…»; going up, `cameFrom`
 * is the folder left, which takes the focus there. */
function moveTo(stack: Crumb[], cameFrom?: string) {
  if (!moving) return;
  moving.stack = stack;
  moving.cameFrom = cameFrom;
  void renderMoveTarget();
}

/** «Mover a…»'s folders: one Tab stop (the one with tabindex 0), ↑ ↓
 * Inicio Fin between them; Intro (the button's) or → goes in, ← up. */
function onMoveListKey(event: KeyboardEvent) {
  if (!moving || event.metaKey || event.ctrlKey || event.altKey) return;
  const options = [...$("#move-list").querySelectorAll<HTMLButtonElement>(".move-item")];
  const at = options.indexOf(document.activeElement as HTMLButtonElement);
  const steps: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, Home: -Infinity, End: Infinity };
  if (event.key in steps && options.length) {
    event.preventDefault();
    const step = steps[event.key];
    const next = Number.isFinite(step)
      ? Math.max(0, Math.min(options.length - 1, (at < 0 ? (step > 0 ? -1 : options.length) : at) + step))
      : step < 0
        ? 0
        : options.length - 1;
    focusMoveOption(options[next]);
  } else if (event.key === "ArrowRight" && at >= 0) {
    event.preventDefault();
    options[at].click();
  } else if (event.key === "ArrowLeft" && moving.stack.length > 1) {
    event.preventDefault();
    moveTo(moving.stack.slice(0, -1), moving.stack[moving.stack.length - 1].name);
  }
}

/** The list's Tab stop to `option`, with the focus. */
function focusMoveOption(option: HTMLElement) {
  for (const other of $("#move-list").querySelectorAll<HTMLElement>(".move-item")) other.tabIndex = other === option ? 0 : -1;
  option.focus();
  option.scrollIntoView({ block: "nearest" });
}

/** Open «Mover a…» or «Copiar a…» at the folder on show, with the path
 * above it to go up (from a view that isn't a folder, at the root). */
function openMove(entries: (FolderEntry | FileEntry)[], mode: "move" | "copy" = "move") {
  if (!entries.length) return;
  const here = currentCrumb();
  const folders = entries.filter((entry): entry is FolderEntry => entry.kind === "folder");
  const blocked = folders
    .map((entry) => entry.folder.path ?? (here.virtual ? null : joinPath(here.path, entry.folder.name)))
    .filter((path): path is string => path != null)
    .map(normalPath);
  const sources = new Set(
    entries.map((entry) => {
      const path =
        entry.kind === "file"
          ? folderPathOf(entry.file)
          : entry.folder.path
            ? parentPath(entry.folder.path)
            : here.virtual
              ? null
              : here.path;
      return path == null ? null : normalPath(path);
    }),
  );
  const stack = state.stack.some((crumb) => crumb.virtual) ? [ROOT] : state.stack.map((crumb) => ({ ...crumb }));
  moving = {
    mode,
    entries,
    stack,
    // Neither moving nor copying can go inside a folder that goes (or is
    // copied): it would move into itself or be made inside itself.
    blockedIds: new Set(folders.map((entry) => entry.folder.id)),
    blocked,
    from: sources.size === 1 ? [...sources][0] : null,
    seq: 0,
  };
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

/** `stack` with the ID of each folder in it, as far as they're found: one
 * opened by its path («Mostrar en su carpeta», a folder of the path bar)
 * has none yet, and things are moved or copied to a folder by its ID. From
 * the root's folders or its parent's listing (one kept, usually). */
async function stackWithIds(stack: Crumb[]): Promise<Crumb[]> {
  const found: Crumb[] = [stack[0]];
  for (const crumb of stack.slice(1)) {
    let id = crumb.id;
    if (id == null) {
      const parent = found[found.length - 1];
      const named = (folders: RemoteFolder[]) => folders.find((folder) => folder.name === crumb.name)?.id ?? null;
      id = parent.path === "/" ? named(state.rootFolders) : null;
      if (id == null) {
        try {
          const listing = await invoke<LogicalListing>("list_dir", {
            folderId: parent.id,
            path: parent.path,
            virtualPath: null,
            fresh: false,
          });
          id = named(listing.folders);
        } catch {
          id = null;
        }
      }
    }
    if (id == null) break;
    found.push({ ...crumb, id });
  }
  return found;
}

async function renderMoveTarget() {
  if (!moving) return;
  const seq = ++moving.seq;
  // Gone into a folder or up from the list or the path: their buttons are
  // drawn again, and the focus goes to the list (not lost to the page),
  // then to a folder of it once they're there.
  const list = $("#move-list");
  const active = document.activeElement;
  const refocus = !!active && (list.contains(active) || $("#move-path").contains(active));
  if (refocus) list.focus();
  const cameFrom = moving.cameFrom;
  moving.cameFrom = undefined;
  if (moving.stack.some((crumb, index) => index > 0 && crumb.id == null)) {
    ($("#move-ok") as HTMLButtonElement).disabled = true;
    list.replaceChildren();
    list.dataset.empty = "Cargando carpetas…";
    const known = await stackWithIds(moving.stack);
    if (!moving || seq !== moving.seq) return;
    moving.stack = known;
  }
  const stack = moving.stack;
  const crumb = stack[stack.length - 1];
  const nav = $("#move-path");
  nav.replaceChildren();
  stack.forEach((item, index) => {
    if (index) {
      const sep = icon("chevron-right", "xs");
      sep.classList.add("crumb-sep");
      nav.appendChild(sep);
    }
    const button = document.createElement("button");
    button.type = "button";
    button.className = `crumb${index === stack.length - 1 ? " current" : ""}`;
    button.textContent = item.name;
    button.addEventListener("click", () => {
      if (!moving) return;
      moveTo(stack.slice(0, index + 1), stack[index + 1]?.name);
    });
    nav.appendChild(button);
  });
  const ok = $("#move-ok") as HTMLButtonElement;
  ok.disabled = !canGoTo(
    moving,
    stack.map((item) => ({ id: item.id, path: normalPath(item.path) })),
  );
  const verb = moving.mode === "move" ? "Mover" : "Copiar";
  ok.textContent = crumb.id == null ? `${verb} a ${serviceName()}` : `${verb} a «${crumb.name}»`;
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
      // An option of the listbox (a button: Intro and a click go in).
      const button = document.createElement("button");
      button.type = "button";
      button.className = "move-item";
      button.setAttribute("role", "option");
      button.tabIndex = -1;
      const label = document.createElement("span");
      label.className = "move-item-name";
      label.textContent = folder.name;
      button.append(icon("folder"), label);
      // What goes can't be where it goes: still reached with the arrows,
      // saying why (its title).
      const blocked = insideMoved(moving, folder.id, normalPath(path));
      if (blocked) {
        button.setAttribute("aria-disabled", "true");
        button.title = moving.mode === "move" ? "Es lo que se mueve" : "Es lo que se copia";
      }
      button.addEventListener("click", () => {
        if (!moving || blocked) return;
        moveTo([...moving.stack, { id: folder.id, name: folder.name, path }]);
      });
      button.addEventListener("focus", () => {
        for (const other of list.querySelectorAll<HTMLElement>(".move-item")) other.tabIndex = other === button ? 0 : -1;
      });
      list.appendChild(button);
    }
    const options = [...list.querySelectorAll<HTMLButtonElement>(".move-item")];
    // The Tab stop: the folder just left (going up), or the first.
    const stop = options.find((option) => option.querySelector(".move-item-name")?.textContent === cameFrom) ?? options[0];
    if (stop) stop.tabIndex = 0;
    // With the focus kept in the list: on that folder, or with none, on
    // the button that moves here.
    if (refocus && document.activeElement === list) {
      if (stop) focusMoveOption(stop);
      else ok.focus();
    }
  } catch (err) {
    if (!moving || seq !== moving.seq) return;
    list.dataset.empty = "";
    $("#move-error").textContent = String(err).split("\n")[0];
    if (refocus && document.activeElement === list) ($("#move-cancel") as HTMLButtonElement).focus();
  }
}

async function submitMove() {
  if (!moving) return;
  const { entries, stack } = moving;
  const target = stack[stack.length - 1];
  // What «Mover a…» doesn't offer (or not yet: its folders on their way);
  // and never the root for a folder whose ID isn't known.
  if (($("#move-ok") as HTMLButtonElement).disabled || (target.id == null && stack.length > 1)) return;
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
  const where = target.id == null ? serviceName() : target.path;
  const operation = queueOperation("move", `${what} → ${where}`, "Moviendo…", true);
  // A folder made a moment ago isn't empty any more.
  if (target.id != null) knownEmptyFolders.delete(target.id);
  try {
    const moved = await invoke<MovedEntries | null>("move_entries", {
      files: files.map(({ file }) => fileIds(file)),
      folders: folders.map(({ folder }) => folder.id),
      to: target.id,
      service: currentService,
      fileNames: files.map(({ name }) => name),
      folderNames: folders.map(({ name }) => name),
    });
    // What O2 refused (FOL-1010, say) stays where it was: its rows come
    // back; the rest went, and the message says how many.
    const refusedFiles = new Set(moved?.failed_files ?? []);
    const refusedFolders = new Set(moved?.failed_folders ?? []);
    const refused = new Set<string>([
      ...files.filter((_, index) => refusedFiles.has(index)).map(({ key }) => key),
      ...folders.filter(({ folder }) => refusedFolders.has(folder.id)).map(({ key }) => key),
    ]);
    const failed = moved?.failed ?? [];
    const went = new Set([...keys].filter((key) => !refused.has(key)));
    // Where they are now shows them: moved out of a folder by mistake and
    // back, that folder was still hiding them, as gone from it.
    forgetMoved(pendingRemovals, went, view);
    if (failed.length) forgetRemovals(view, refused);
    // A folder O2 won't move whole goes in parts, as a job of the queue:
    // its row in Actividad says how it goes, and its pins move once it's over.
    const inParts = new Set((moved?.in_parts ?? []).map((part) => part.id));
    const whole = entries.filter(
      (entry) => !refused.has(entry.key) && (entry.kind !== "folder" || !inParts.has(entry.folder.id)),
    );
    if (failed.length) {
      // Kept until it is closed: the full text is behind «Ver detalles», and
      // the row of Actividad has it too. Nothing is tried again: it lasts.
      const message = partialMoveMessage(entries.length, refused.size || failed.length, failed);
      finishOperation(operation, message, true);
      reportError(message, 0);
    } else if (whole.length) {
      finishOperation(operation, whole.length === 1 ? "Movido" : "Movidos");
    } else {
      state.queue.delete(operation);
      renderQueue();
    }
    for (const entry of folders) {
      if (inParts.has(entry.folder.id) || refused.has(entry.key)) continue;
      const from = folderPin(entry)?.path ?? pinOf(entry.folder.id)?.path ?? null;
      repathPins(entry.folder.id, from, joinPath(target.path, entry.folder.name));
    }
    if (failed.length) {
      // What did move shows where it went, and what didn't, where it was.
      void refresh({ fresh: true });
    } else if (inParts.size) {
      toast(`Moviendo por partes: ${serviceShort()} no mueve más de 1.000 elementos de una vez`, "info", 8000);
    } else {
      toast(`${what} ${entries.length === 1 ? "movido" : "movidos"} a ${where}`, "success");
    }
    // The sidebar lists the root's folders.
    if (folders.length && (target.id == null || state.stack.length === 1)) void refresh({ fresh: true });
  } catch (error) {
    finishOperation(operation, String(error), true);
    reportError(error);
    forgetRemovals(view, keys);
    void refresh({ fresh: true });
  }
}

/** Copy files and folders into `target` on O2's side (`o2cloud cp`, and
 * `cp -r` for a folder). One copied into its own folder is named
 * «nombre (copia)». */
async function submitCopy(entries: (FolderEntry | FileEntry)[], target: Crumb) {
  if (!entries.length) return;
  const files = entries.filter((entry): entry is FileEntry => entry.kind === "file");
  const folders = entries.filter((entry): entry is FolderEntry => entry.kind === "folder");
  const what = entries.length === 1 ? `«${entries[0].name}»` : `${entries.length} elementos`;
  const where = target.id == null ? serviceName() : target.path;
  const operation = queueOperation("copy", `${what} → ${where}`, "Copiando…", true);
  if (target.id != null) knownEmptyFolders.delete(target.id);
  const crumb = currentCrumb();
  const here = crumb.virtual ? null : normalPath(crumb.path);
  try {
    await invoke("copy_entries", {
      entries: [
        ...files.map((entry) => {
          const { id, splitPath } = addressOf(entry);
          const parent = folderPathOf(entry.file);
          return {
            id,
            folder: false,
            split_path: splitPath,
            name: entry.file.name,
            same_folder: parent != null && normalPath(parent) === normalPath(target.path),
          };
        }),
        ...folders.map((entry) => {
          const parent = entry.folder.path ? parentPath(entry.folder.path) : here;
          return {
            id: entry.folder.id,
            folder: true,
            split_path: null,
            name: entry.folder.name,
            same_folder:
              parent != null && normalPath(parent) === normalPath(target.path),
          };
        }),
      ],
      to: target.id,
      service: currentService,
    });
    finishOperation(operation, entries.length === 1 ? "Copiado" : "Copiados");
    const done = entries.length === 1 ? (entries[0].kind === "folder" ? "copiada" : "copiado") : "copiados";
    toast(`${what} ${done} a ${where}`, "success");
    // The copy shows in the folder being looked at.
    if (!currentCrumb().virtual && currentCrumb().path === target.path) void refresh({ fresh: true });
  } catch (error) {
    finishOperation(operation, String(error), true);
    reportError(error);
  }
}

/** The link on show in «Enlace para compartir», to remove it: a folder's
 * or one to files (`folder`), `unshare` takes either. */
let sharedLink: { id: number; name: string; folder: boolean } | null = null;

async function shareEntry(entry: FolderEntry | FileEntry) {
  if (cantAddress(entry)) return;
  const { id, folder, splitPath } = addressOf(entry);
  const operation = queueOperation("cli", entry.name, "Creando el enlace…");
  try {
    const link = await invoke<SharedLink>("share_entry", { id, folder, splitPath, service: currentService });
    finishOperation(operation, "Enlace creado");
    sharedLink = { id: link.id, name: entry.name, folder: link.folder };
    $("#share-what").textContent = `«${entry.name}»`;
    ($("#share-url") as HTMLInputElement).value = link.url;
    $("#share-error").textContent = "";
    $("#share-modal").classList.remove("hidden");
    ($("#share-url") as HTMLInputElement).select();
  } catch (error) {
    finishOperation(operation, String(error), true);
    reportError(error);
  }
}

function hideShare() {
  $("#share-modal").classList.add("hidden");
  sharedLink = null;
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

/** What the backend says of a link that isn't there any more (unshare_link):
 * nothing was removed. */
const LINK_GONE = "Ese enlace ya no existe.";
/** What the backend says when the CLI removed another link than the one
 * asked, or didn't say which: the list must be read again, and «sigue
 * compartido» wouldn't be true. */
const LINK_OTHER = /^(Ese enlace ya no existía, y el CLI ha quitado|El CLI no dijo qué enlace ha quitado)/;

/** Remove `link`; whether it's gone now (one that already was, says so). */
async function removeSharedLink(link: { id: number; folder: boolean }): Promise<boolean> {
  try {
    await invoke("unshare_link", { linkId: link.id, folder: link.folder, service: currentService });
    toast("El enlace ya no funciona", "success");
    return true;
  } catch (error) {
    reportError(error);
    const message = String(error);
    return message.startsWith(LINK_GONE) || LINK_OTHER.test(message);
  }
}

/** Open a shared folder from Enlaces compartidos, by its path. */
function openSharedFolder(link: ListedLink) {
  if (!link.path) return;
  navigate(stackForPath(link.path, link.folderid));
}

/** Copy these links (one a line). */
async function copyLinks(entries: ShareEntry[]) {
  if (!entries.length) return;
  const text = entries.map((entry) => entry.link.url).join("\n");
  try {
    await navigator.clipboard.writeText(text);
    toast(entries.length === 1 ? "Enlace copiado" : `${entries.length} enlaces copiados`, "success");
  } catch {
    toast(text, "success", 10000);
  }
}

/** Ask before removing links: one removed can't be had again (sharing
 * again makes another). */
function confirmUnshare(names: string[]): Promise<boolean> {
  return confirmAction(
    names.length === 1
      ? `¿Dejar de compartir «${names[0]}»? Quien tenga el enlace ya no podrá abrirlo, y no se puede recuperar: si lo vuelves a compartir, el enlace será otro.`
      : `¿Dejar de compartir ${plural(names.length, "enlace", "enlaces")}? Quien los tenga ya no podrá abrirlos, y no se pueden recuperar: si los vuelves a compartir, los enlaces serán otros.`,
    { title: "Dejar de compartir", ok: "Dejar de compartir" },
  );
}

/** While links are being removed, «Dejar de compartir» is off. */
const links = { busy: false };

/** Remove these public links, after asking, one after another: each row
 * says so meanwhile and leaves the list once it's gone; one that couldn't
 * stays, with why, and so does its selection. An ended session stops the
 * rest. */
async function unshareEntries(entries: ShareEntry[]) {
  if (!entries.length || links.busy) return;
  if (!(await confirmUnshare(entries.map((entry) => entry.name)))) return;
  links.busy = true;
  for (const entry of entries) {
    state.rowErrors.delete(entry.key);
    state.working.set(entry.key, "Dejando de compartir…");
  }
  renderListing();
  const gone = new Set<string>();
  const failed: { name: string; error: string }[] = [];
  // A link already gone (removed elsewhere): the list is read again after.
  let stale = false;
  try {
    for (const entry of entries) {
      try {
        await invoke("unshare_link", {
          linkId: entry.link.id,
          folder: entry.link.folder,
          service: currentService,
        });
        gone.add(entry.key);
      } catch (error) {
        const message = String(error);
        failed.push({ name: entry.name, error: message });
        state.rowErrors.set(entry.key, message);
        stale ||= message.startsWith(LINK_GONE) || LINK_OTHER.test(message);
        if (isSessionError(message)) break;
      } finally {
        state.working.delete(entry.key);
        // Out of the list at once; O2 has it gone too.
        if (state.listing?.shares) {
          state.listing.shares = state.listing.shares.filter((link) => !gone.has(shareKey(link)));
          entriesCache.listing = null;
        }
        for (const key of gone) state.selected.delete(key);
        renderListing();
      }
    }
  } finally {
    // The ones an ended session left untried: as they were.
    for (const entry of entries) state.working.delete(entry.key);
    links.busy = false;
    renderListing();
  }
  if (gone.size) {
    toast(gone.size === 1 ? "El enlace ya no funciona" : `${gone.size} enlaces ya no funcionan`, "success");
  }
  const missing = failed.filter((failure) => failure.error.startsWith(LINK_GONE));
  // Another link went instead, or the CLI didn't say: said as it is.
  const other = failed.filter((failure) => LINK_OTHER.test(failure.error));
  const kept = failed.filter((failure) => !failure.error.startsWith(LINK_GONE) && !LINK_OTHER.test(failure.error));
  for (const failure of other) reportError(`«${failure.name}»: ${failure.error}`);
  if (missing.length) {
    toast(
      missing.length === 1
        ? `El enlace de «${missing[0].name}» ya no existía.`
        : `${plural(missing.length, "enlace ya no existía", "enlaces ya no existían")}.`,
      "info",
    );
  }
  if (kept.length) {
    const why = kept[0].error.split("\n")[0];
    reportError(
      kept.length === 1
        ? `«${kept[0].name}» sigue compartido: ${why}`
        : `${plural(kept.length, "enlace sigue", "enlaces siguen")} compartidos. ${why}`,
    );
  }
  // As they are now: the ones gone elsewhere leave the list.
  if (stale && currentCrumb().virtual === SHARES_VIEW) void refresh({ fresh: true });
}

// ---------- Papelera ----------

type TrashWork = "restore" | "delete" | "empty";

const TRASH_WORKING: Record<TrashWork, string> = {
  restore: "Restaurando…",
  delete: "Borrando…",
  empty: "Vaciando…",
};

/** While a trash action runs, its buttons are off, and the one running
 * says so. */
const trash = { busy: false, working: null as TrashWork | null };

/** Why the last trash action failed as a whole: said over Papelera's list
 * until the next one, or until you leave it (the reload that follows
 * doesn't take it away). */
let trashNotice: string | null = null;

/** Papelera's buttons say what is running. */
function renderTrashButtons() {
  setText($("#selection-restore-text"), trash.working === "restore" ? TRASH_WORKING.restore : "Restaurar");
  setText($("#selection-delete"), trash.working === "delete" ? TRASH_WORKING.delete : "Borrar para siempre");
  setText($("#empty-trash-btn"), trash.working === "empty" ? TRASH_WORKING.empty : "Vaciar papelera");
}

/** Run a trash action on `entries` (all of Papelera's, to empty it): each
 * says what is being done meanwhile, and Actividad too; then the trash is
 * listed again. What failed stays, with why, and so does its selection;
 * what went leaves it. */
async function trashAction(
  kind: TrashWork,
  entries: TrashEntry[],
  work: () => Promise<{ failed: TrashFailed[]; message: string }>,
) {
  trash.busy = true;
  trash.working = kind;
  trashNotice = null;
  for (const key of [...state.rowErrors.keys()]) if (key.startsWith("trash:")) state.rowErrors.delete(key);
  for (const entry of entries) state.working.set(entry.key, TRASH_WORKING[kind]);
  const what =
    kind === "empty" ? "Papelera" : entries.length === 1 ? `«${entries[0].name}»` : plural(entries.length, "elemento", "elementos");
  const operation = queueOperation(kind === "restore" ? "cli" : "delete", what, TRASH_WORKING[kind]);
  renderListing();
  try {
    const { failed, message } = await work();
    const left = new Set<string>();
    for (const item of failed) {
      // By its kind and ID (a folder and a file can share an ID); by its
      // ID if the CLI didn't say its kind.
      const entry =
        entries.find((e) => e.item.id === item.id && e.item.kind === item.kind) ??
        entries.find((e) => e.item.id === item.id);
      if (!entry) continue;
      left.add(entry.key);
      state.rowErrors.set(entry.key, item.error || "No se pudo, y el CLI no dijo por qué.");
    }
    for (const entry of entries) if (!left.has(entry.key)) state.selected.delete(entry.key);
    finishOperation(operation, message, failed.length > 0);
  } catch (error) {
    const message = String(error);
    finishOperation(operation, message.split("\n")[0], true);
    reportError(error);
    // An ended session asks for a login instead.
    if (!isSessionError(message)) trashNotice = message;
  } finally {
    trash.busy = false;
    trash.working = null;
    for (const entry of entries) state.working.delete(entry.key);
    void refreshQuota();
  }
  if (viewKind() === "trash") await refresh({ fresh: true });
  else void refreshTrashCount();
}

/** Say how a Papelera action went: «1 elemento borrado para siempre», «3
 * elementos restaurados; 1 no: …». `one` and `many`, what was done, agree
 * with how many. */
function reportTrashOutcome(outcome: TrashOutcome, one: string, many: string): string {
  const failed = outcome.failed.length;
  const done = outcome.done.length;
  const said =
    `${plural(done, "elemento", "elementos")} ${agree(done, one, many)}` +
    (failed ? `; ${failed} no: ${outcome.failed[0]?.error ?? ""}` : "") +
    (outcome.warnings.length ? `. ${outcome.warnings[0]}` : "");
  toast(said, failed ? "error" : "success", failed || outcome.warnings.length ? 10000 : undefined);
  return failed ? `${failed} de ${outcome.done.length + failed} no` : said;
}

const trashRefs = (entries: TrashEntry[]) => entries.map(({ item }) => ({ id: item.id, kind: item.kind }));

async function restoreTrash(entries: TrashEntry[]) {
  if (!entries.length || trash.busy) return;
  await trashAction("restore", entries, async () => {
    const outcome = await invoke<TrashOutcome>("trash_restore", {
      items: trashRefs(entries),
      service: currentService,
    });
    const message = reportTrashOutcome(outcome, "restaurado", "restaurados");
    // They're back in their folders: list those afresh, and show them there
    // (sent to the trash from here a moment ago, they were still hidden).
    freshNextListing = true;
    forgetRestored(pendingRemovals, outcome.done);
    return { failed: outcome.failed, message: outcome.failed.length ? message : "Restaurado" };
  });
}

async function deleteTrash(entries: TrashEntry[]) {
  if (!entries.length || trash.busy) return;
  const ok = await confirmAction(
    `¿Borrar para siempre ${plural(entries.length, "elemento", "elementos")} de la papelera? No se puede deshacer.`,
    { title: "Borrar para siempre", ok: "Borrar para siempre" },
  );
  if (!ok) return;
  await trashAction("delete", entries, async () => {
    const outcome = await invoke<TrashOutcome>("trash_delete", {
      items: trashRefs(entries),
      service: currentService,
    });
    const message = reportTrashOutcome(outcome, "borrado para siempre", "borrados para siempre");
    return { failed: outcome.failed, message: outcome.failed.length ? message : "Borrado para siempre" };
  });
}

async function emptyTrash() {
  if (trash.busy) return;
  const ok = await confirmAction(
    "¿Vaciar la papelera? Todo lo que hay en ella se borra para siempre y no se puede deshacer. Así se libera también el hueco de sus carpetas.",
    { title: "Vaciar papelera", ok: "Vaciar papelera" },
  );
  if (!ok) return;
  const entries = (state.listing?.trash?.items ?? []).map(
    (item): TrashEntry => ({ kind: "trash", key: trashKey(item), name: item.name || String(item.id), item }),
  );
  await trashAction("empty", entries, async () => {
    const emptied = await invoke<TrashEmptied>("trash_empty", { service: currentService });
    const stuck = emptied.not_deleted;
    const first = stuck[0];
    toast(
      `Papelera vacía: ${plural(emptied.folders, "carpeta", "carpetas")} y ${plural(emptied.files, "archivo", "archivos")}` +
        (emptied.freed != null ? `, ${formatSize(emptied.freed)}` : "") +
        (first
          ? `. ${stuck.length === 1 ? `Queda 1 que ${serviceShort()} no ha borrado` : `Quedan ${stuck.length} que ${serviceShort()} no ha borrado`} (${first.name}: ${first.error}).`
          : "."),
      first ? "error" : "success",
      10000,
    );
    return {
      failed: stuck,
      message: first ? `${plural(stuck.length, "queda", "quedan")} sin borrar` : "Vaciada",
    };
  });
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
      service: currentService,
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
      if (state.stack.length === 1 && !state.rootFolders.some((item) => item.id === folder.id)) {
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
      if (state.stack.length === 1 && !state.rootFolders.some((item) => item.id === folder.id)) {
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

/** Take what a `login` run said: remember the service, reload the window
 * if it is another account's, or show the session. `"reloaded"` and
 * `"pending"` mean the caller shouldn't celebrate: the window is loading
 * again, or the CLI didn't confirm the session. */
function applyLoginStatus(status: SessionStatus, service: ServiceId): "reloaded" | "pending" | "ok" {
  state.session = status;
  // Remembered, and offered first next time, once it worked.
  if (status.logged_in) saveChoice(SERVICE_STORAGE, status.service ?? service);
  // Another service's account than the one on screen: the window starts
  // again, with this one.
  if (noteService(status)) return "reloaded";
  // So it does for another account of the same service (a login after
  // the session expired, with another phone).
  if (status.logged_in && accountShown && shownPhone && status.phone && status.phone !== shownPhone) {
    reloadSaying("Sesión iniciada");
    return "reloaded";
  }
  renderSession();
  return status.logged_in ? "ok" : "pending";
}

async function startLogin() {
  const service = loginChoice();
  const method = loginMethod();
  let credentials: AppCredentials | undefined;
  if (method === "app") {
    const check = checkAppCredentials(
      ($("#login-client-id") as HTMLInputElement).value,
      ($("#login-client-secret") as HTMLInputElement).value,
    );
    if (!check.ok) {
      setLoginStatus(check.error, "error");
      if (check.missing) {
        ($(check.missing === "secret" ? "#login-client-secret" : "#login-client-id") as HTMLInputElement).focus();
      }
      return;
    }
    credentials = check.credentials;
  }
  $("#login-btn").setAttribute("disabled", "true");
  setLoginStatus(
    method === "app"
      ? "Abriendo la ventana de inicio de sesión de app…"
      : `Abriendo la ventana de login de ${service === "o2" ? "O2" : serviceName(service)}…`,
  );
  try {
    // The backend carries on with the queue if it stopped for the session
    // (not while the app updates itself): a login to the other service
    // loads the window again before this could. The jobs of the other
    // service's account wait for a session of theirs.
    const status = await invoke<SessionStatus>(
      "login",
      loginRequest(method, service, !updatingApp, credentials),
    );
    if (method === "app") clearLoginAppFields();
    const outcome = applyLoginStatus(status, service);
    if (outcome === "reloaded") return;
    if (outcome === "pending") {
      setLoginStatus(
        "El CLI no ha confirmado la sesión. Vuelve a intentarlo.",
        "error",
      );
      return;
    }
    hideLoginModal();
    toast("Sesión iniciada", "success");
    await refresh({ fresh: true });
    void refreshTrashCount();
  } catch (error) {
    setLoginStatus(redactSecret(String(error), credentials?.clientSecret), "error");
  } finally {
    $("#login-btn").removeAttribute("disabled");
  }
}

// ---------- Face recognition (Ajustes › Personas, and Personas) ----------
//
// The service groups the photos by person only with face recognition on
// (`o2cloud faces`, CLI 2.3). Turning it off deletes, there, the people it
// found and the names given to them: the app asks first, natively, and only
// then runs `faces off -y`.

/** As `get_faces` last said; null until asked (or after a logout). */
let faces: FacesState | null = null;
/** Asking or changing it now. */
let facesBusy = false;
/** Why it couldn't be asked, as said. */
let facesError = "";

/** Whether the switch can show it: on, off or on its way. */
function facesKnown(value: string | undefined): value is "on" | "off" | "turning_on" {
  return value === "on" || value === "off" || value === "turning_on";
}

/** What Ajustes says of it, under the switch. */
function facesText(): string {
  const name = serviceName();
  if (!state.session?.logged_in) return "Inicia sesión para verlo.";
  if (facesError) return facesError;
  if (!faces) return facesBusy ? "Comprobando…" : "";
  switch (faces.state) {
    case "on":
      return "Activado.";
    case "off":
      return "Desactivado: «Personas» no agrupa tus fotos.";
    case "turning_on":
      return `Activándose: ${name} está buscando caras en tus fotos, y las personas irán apareciendo en «Personas».`;
    case "not_offered":
      return `${name} no ofrece el reconocimiento de caras a esta cuenta.`;
    default:
      return `${name} lo está cambiando (${faces.state}). Vuelve a mirarlo dentro de un rato.`;
  }
}

/** The switch in Ajustes, and Personas' notice. */
function renderFaces() {
  const input = $("#faces-switch") as HTMLInputElement;
  const known = faces?.state;
  input.checked = known === "on" || known === "turning_on";
  input.disabled = facesBusy || !state.session?.logged_in || !facesKnown(known);
  input.setAttribute("aria-busy", String(facesBusy));
  setText($("#faces-state"), facesText());
  // Personas' notice, and what its empty state says.
  renderFacesNotice();
  if (currentCrumb().virtual === PEOPLE.virtual && state.listing) renderListing();
}

/** Personas, when the people can't be there: face recognition off (with
 * the button to turn it on), still going through the photos, or not
 * offered. */
function renderFacesNotice() {
  const box = $("#faces-notice");
  const inPeople = currentCrumb().virtual === PEOPLE.virtual;
  const known = faces?.state;
  const name = serviceName();
  const text =
    known === "off"
      ? `El reconocimiento de caras está desactivado: ${name} no agrupa tus fotos por persona.`
      : known === "turning_on"
        ? `${name} está buscando caras en tus fotos: las personas irán apareciendo aquí. Puede tardar un rato.`
        : known === "not_offered"
          ? `${name} no ofrece el reconocimiento de caras a esta cuenta.`
          : "";
  box.classList.toggle("hidden", !inPeople || !text || !state.session?.logged_in);
  setText($("#faces-notice-text"), text);
  const button = $("#faces-notice-btn") as HTMLButtonElement;
  button.classList.toggle("hidden", known !== "off");
  button.disabled = facesBusy;
}

/** Ask whether face recognition is on (Ajustes, Personas). */
async function loadFaces() {
  if (!state.session?.logged_in || facesBusy) return;
  facesBusy = true;
  facesError = "";
  renderFaces();
  try {
    faces = await invoke<FacesState>("get_faces");
  } catch (error) {
    const message = String(error);
    facesError = forService(message);
    if (isSessionError(message)) reportError(error);
  } finally {
    facesBusy = false;
    renderFaces();
  }
}

/** Turn face recognition on, or off once the user agrees to what it
 * deletes. */
async function switchFaces(on: boolean) {
  if (facesBusy) return;
  const name = serviceName();
  if (!on) {
    // On until they say yes.
    renderFaces();
    const ok = await confirmAction(
      `¿Desactivar el reconocimiento de caras? ${name} borrará las personas que ha encontrado y los nombres que les has dado. No se puede deshacer: si lo vuelves a activar, tendrá que buscarlas de nuevo y tendrás que volver a nombrarlas.`,
      { title: "Desactivar el reconocimiento de caras", ok: "Desactivar y borrar" },
    );
    if (!ok) return;
  }
  facesBusy = true;
  facesError = "";
  renderFaces();
  try {
    faces = await invoke<FacesState>("set_faces", { on, confirmed: !on, service: currentService });
    const changed = faces.changed !== false;
    toast(
      on
        ? faces.state === "turning_on"
          ? `Reconocimiento de caras activado: ${name} está buscando caras en tus fotos.`
          : "Reconocimiento de caras activado."
        : changed
          ? `Reconocimiento de caras desactivado: ${name} ha borrado las personas y sus nombres.`
          : "El reconocimiento de caras ya estaba desactivado.",
      "success",
      8000,
    );
    // Personas shows what there is now.
    if (currentCrumb().virtual === PEOPLE.virtual) void refresh({ fresh: true });
  } catch (error) {
    reportError(error);
  } finally {
    facesBusy = false;
    renderFaces();
  }
}

// ---------- People, changed in the service ----------
//
// As the service's website does (`labels rename|merge|add|remove|cover`:
// people.rs; from danielperez9430's PR #4). Personas' menu names a person
// or merges it into another; inside a person, the selection's bar and menu
// move photos to another person, take them out of this one, or make one
// its picture. Nothing of Personas is kept (each listing is a `labels`
// run): the views are listed again afterwards.

/** A person's, place's or moment's label ID (`label:<id>`). */
function labelIdOf(folder: VirtualFolder): string {
  return folder.key.replace(/^label:/, "");
}

/** A person of Personas. */
function isPerson(entry: VirtualEntry): boolean {
  return entry.folder.kind === "label-people";
}

/** One the service hasn't named: it goes by its ID. */
function personUnnamed(folder: VirtualFolder): boolean {
  return folder.name === labelIdOf(folder);
}

/** The person open (its label ID), or null. */
function personShown(crumb: Crumb = currentCrumb()): string | null {
  const view = crumb.virtual ?? "";
  return crumb.group === "label-people" && view.startsWith("label:") ? view.slice("label:".length) : null;
}

/** A change to people that failed once it may have been made, or a merge
 * that finds one of the two gone, merged before (people.rs's `MAYBE_DONE`,
 * `MERGED_ALREADY`): said, and the view read again to show what is. */
const RELOAD_TO_CHECK = /recarga para comprobarlo\.$/i;

function reloadToCheck(message: string): boolean {
  return RELOAD_TO_CHECK.test(message.split("\n")[0]);
}

/** Personas, or the person open, as the service has them now. */
function reloadPeople() {
  const crumb = currentCrumb();
  if (crumb.virtual === PEOPLE.virtual || personShown(crumb)) void refresh({ fresh: true });
}

/** A change to people on its way: no other is asked for until it ends, so
 * a double click or Enter twice never sends one twice (people.rs refuses
 * a second one too). */
let peopleBusy = false;

function setPeopleBusy(busy: boolean) {
  peopleBusy = busy;
  updateSelection();
}

/** The selected photos and videos, when only those are selected. */
function selectedFiles(): FileEntry[] {
  const entries = selectedEntries();
  return entries.every((entry) => entry.kind === "file") ? (entries as FileEntry[]) : [];
}

function fileIdsOf(entries: FileEntry[]): number[] {
  return entries.map((entry) => entry.file.normal_id).filter((id): id is number => id != null);
}

/** «esta foto», «estas 3 fotos», «estos 2 vídeos». */
function thesePhotos(entries: FileEntry[]): string {
  const videos = entries.filter((entry) => VIDEO_NAME.test(entry.name)).length;
  const count = entries.length;
  if (count === 1) return videos ? "este vídeo" : "esta foto";
  if (videos === count) return `estos ${count} vídeos`;
  return videos ? `estas ${count} fotos y vídeos` : `estas ${count} fotos`;
}

/** «Movida», «Movido» (a video), «3 fotos movidas», «2 vídeos movidos». */
function donePhotos(entries: FileEntry[], photo: string, video: string, photos: string, videos: string): string {
  const allVideos = entries.every((entry) => VIDEO_NAME.test(entry.name));
  const one = allVideos ? video : photo;
  if (entries.length === 1) return `${one.charAt(0).toUpperCase()}${one.slice(1)}`;
  return allVideos ? `${entries.length} vídeos ${videos}` : `${entries.length} fotos ${photos}`;
}

/** A person's menu in Personas: open it, name it, or say who else it is. */
function personMenu(entry: VirtualEntry): MenuEntry[] {
  return [
    { label: "Abrir", icon: "folder-open", hint: "↩", run: () => openEntry(entry) },
    "separator",
    {
      label: personUnnamed(entry.folder) ? "Ponerle nombre…" : "Cambiar el nombre…",
      icon: "pencil",
      disabled: peopleBusy,
      run: () => openPersonName(entry),
    },
    { label: "Es la misma persona que…", icon: "users-round", disabled: peopleBusy, run: () => openMergePeople(entry) },
  ];
}

/** Inside a person, for the selected photos: what the service's website
 * offers on them. */
function personPhotosMenu(files: FileEntry[]): MenuEntry[] {
  const items: MenuEntry[] = [];
  if (files.length === 1 && IMAGE_NAME.test(files[0].name)) {
    const file = files[0];
    items.push({ label: "Usar como foto principal", icon: "circle-user-round", disabled: peopleBusy, run: () => void setPersonCover(file) });
  }
  items.push(
    { label: "Es otra persona…", icon: "user-round-search", inBar: true, disabled: peopleBusy, run: () => openMoveToPerson(files) },
    { label: "No es esta persona", icon: "user-round-x", inBar: true, disabled: peopleBusy, run: () => void removeFromPerson(files) },
  );
  return items;
}

// «Ponerle nombre» / «Cambiar el nombre»: the dialog of Renombrar.

let namingPerson: VirtualEntry | null = null;

function openPersonName(entry: VirtualEntry) {
  if (peopleBusy) return;
  renaming = null;
  namingPerson = entry;
  const unnamed = personUnnamed(entry.folder);
  $("#rename-title").textContent = unnamed ? "Ponerle nombre" : "Cambiar el nombre";
  $("#rename-where").textContent = `Se guarda en ${serviceName()}. Si lo dejas vacío, se queda sin nombre.`;
  ($("#rename-ok") as HTMLButtonElement).disabled = false;
  $("#rename-ok").textContent = "Guardar";
  const input = $("#rename-name") as HTMLInputElement;
  input.value = unnamed ? "" : entry.folder.name;
  $("#rename-error").textContent = "";
  $("#rename-modal").classList.remove("hidden");
  input.focus();
  input.select();
}

async function submitPersonName(entry: VirtualEntry) {
  if (peopleBusy) return;
  const name = ($("#rename-name") as HTMLInputElement).value.trim().replace(/\s+/g, " ");
  const error = $("#rename-error");
  const before = personUnnamed(entry.folder) ? "" : entry.folder.name;
  if (name === before) {
    hideRename();
    return;
  }
  if ([...name].length > 100) {
    error.textContent = "El nombre puede tener como mucho 100 caracteres.";
    return;
  }
  const button = $("#rename-ok") as HTMLButtonElement;
  button.disabled = true;
  button.textContent = "Guardando…";
  error.textContent = "";
  setPeopleBusy(true);
  // The dialog may be closed meanwhile, or opened for something else (a
  // file's Renombrar): only its own is closed or told why.
  const asking = () => namingPerson === entry;
  try {
    await invoke("rename_person", { id: labelIdOf(entry.folder), name, service: currentService });
    if (asking()) hideRename();
    namePersonInView(entry.folder, name);
    toast(
      name ? (before ? `«${before}» ahora se llama «${name}»` : `Ahora se llama «${name}»`) : `«${before}» ya no tiene nombre`,
      "success",
    );
  } catch (err) {
    const message = String(err);
    if (isSessionError(message) || reloadToCheck(message) || !asking()) {
      if (asking()) hideRename();
      reportError(err);
      if (reloadToCheck(message)) reloadPeople();
    } else {
      error.textContent = message.split("\n")[0];
      error.title = message;
    }
  } finally {
    setPeopleBusy(false);
    // The dialog may be a file's Renombrar by now, with its own work going.
    if (asking()) {
      button.disabled = false;
      button.textContent = "Guardar";
    }
  }
}

/** The new name at once, in Personas and in the path if it's open. */
function namePersonInView(folder: VirtualFolder, name: string) {
  const shown = name || labelIdOf(folder);
  for (const listed of state.listing?.virtual_folders ?? []) {
    if (listed.key === folder.key) listed.name = shown;
  }
  for (const crumb of state.stack) {
    if (crumb.virtual === folder.key) crumb.name = shown;
  }
  entriesCache.listing = null;
  renderPathbar();
  renderListing();
}

// «Es la misma persona que…» and «Es otra persona…»: a person to pick.

interface PersonPick {
  title: string;
  what: string;
  ok: string;
  working: string;
  /** What choosing `other` will do, said under the list. */
  outcome: (other: VirtualFolder) => string;
  /** Asked before (a merge can't be undone): false, nothing is done. */
  confirm?: (other: VirtualFolder) => Promise<boolean>;
  run: (other: VirtualFolder) => Promise<void>;
}

const picker = {
  pick: null as PersonPick | null,
  people: [] as VirtualFolder[],
  chosen: null as VirtualFolder | null,
  /** From the OK to the end of what it does: nothing else is picked or sent. */
  busy: false,
  seq: 0,
};

/** The people `pick` offers: `people`, or what they load into. */
async function openPersonPicker(pick: PersonPick, people: VirtualFolder[] | Promise<VirtualFolder[]>) {
  if (peopleBusy || picker.busy) return;
  const seq = ++picker.seq;
  Object.assign(picker, { pick, people: [], chosen: null });
  $("#person-title").textContent = pick.title;
  $("#person-what").textContent = pick.what;
  $("#person-outcome").textContent = "";
  $("#person-error").textContent = "";
  const filter = $("#person-filter") as HTMLInputElement;
  filter.value = "";
  filter.classList.add("hidden");
  renderPickerButtons();
  const list = $("#person-list");
  list.replaceChildren();
  list.dataset.empty = "Cargando personas…";
  $("#person-modal").classList.remove("hidden");
  try {
    const loaded = await people;
    if (seq !== picker.seq) return;
    picker.people = loaded;
  } catch (error) {
    if (seq !== picker.seq) return;
    list.dataset.empty = "";
    $("#person-error").textContent = String(error).split("\n")[0];
    return;
  }
  // Many people: a field to find one by name.
  filter.classList.toggle("hidden", picker.people.length <= 8);
  renderPersonOptions();
  // Into the list (or its field) once there is one, unless the focus went
  // somewhere in the dialog on purpose.
  const active = document.activeElement;
  if (active === $("#person-modal") || active === $("#person-cancel") || !$("#person-modal").contains(active)) {
    (filter.classList.contains("hidden") ? list.querySelector<HTMLInputElement>("input") : filter)?.focus();
  }
}

function renderPickerButtons() {
  const pick = picker.pick;
  const ok = $("#person-ok") as HTMLButtonElement;
  ok.disabled = !picker.chosen || picker.busy;
  setText(ok, pick ? (picker.busy ? pick.working : pick.ok) : "");
  ($("#person-cancel") as HTMLButtonElement).disabled = picker.busy;
  ($("#person-pick") as HTMLFieldSetElement).disabled = picker.busy;
  ($("#person-filter") as HTMLInputElement).disabled = picker.busy;
  $("#person-modal").setAttribute("aria-busy", String(picker.busy));
}

function renderPersonOptions() {
  const list = $("#person-list");
  const filter = normalize(($("#person-filter") as HTMLInputElement).value.trim());
  const shown = picker.people.filter((folder) => !filter || normalize(personName(folder)).includes(filter));
  list.dataset.empty = picker.people.length ? "Nadie se llama así." : "No hay otras personas.";
  list.replaceChildren(
    ...shown.map((folder) => {
      const option = document.createElement("label");
      option.className = "person-option";
      const chosen = picker.chosen?.key === folder.key;
      option.classList.toggle("is-chosen", chosen);
      const radio = document.createElement("input");
      radio.type = "radio";
      radio.name = "person-pick";
      radio.value = folder.key;
      radio.className = "sr-only";
      radio.checked = chosen;
      radio.addEventListener("change", () => choosePerson(folder));
      // Intro on the chosen one does what OK does.
      radio.addEventListener("keydown", (event) => {
        if (event.key !== "Enter") return;
        event.preventDefault();
        if (picker.chosen?.key !== folder.key) choosePerson(folder);
        void submitPersonPick();
      });
      const name = document.createElement("span");
      name.className = "person-option__name";
      name.textContent = personName(folder);
      const count = document.createElement("span");
      count.className = "person-option__count";
      count.textContent = plural(folder.files, "foto", "fotos");
      option.append(radio, personFace(folder, "person-option__face", null), name, count);
      return option;
    }),
  );
}

function choosePerson(folder: VirtualFolder) {
  if (picker.busy || !picker.pick) return;
  picker.chosen = folder;
  for (const option of document.querySelectorAll<HTMLElement>("#person-list .person-option")) {
    option.classList.toggle("is-chosen", option.querySelector("input")?.value === folder.key);
  }
  $("#person-outcome").textContent = picker.pick.outcome(folder);
  $("#person-error").textContent = "";
  renderPickerButtons();
}

async function submitPersonPick() {
  const { pick, chosen } = picker;
  if (!pick || !chosen || picker.busy || peopleBusy) return;
  picker.busy = true;
  const error = $("#person-error");
  error.textContent = "";
  let done = false;
  try {
    // While it asks, the OK can't be pressed again either.
    ($("#person-ok") as HTMLButtonElement).disabled = true;
    if (pick.confirm && !(await pick.confirm(chosen))) return;
    renderPickerButtons();
    setPeopleBusy(true);
    await pick.run(chosen);
    done = true;
  } catch (err) {
    const message = String(err);
    if (isSessionError(message) || reloadToCheck(message)) {
      done = true;
      reportError(err);
      if (reloadToCheck(message)) reloadPeople();
    } else {
      error.textContent = message.split("\n")[0];
      error.title = message;
    }
  } finally {
    picker.busy = false;
    if (peopleBusy) setPeopleBusy(false);
    renderPickerButtons();
  }
  if (done) hidePersonPicker();
}

function hidePersonPicker() {
  // Not while it runs: it could be started again.
  if (picker.busy) return;
  $("#person-modal").classList.add("hidden");
  picker.seq++;
  Object.assign(picker, { pick: null, people: [], chosen: null });
}

/** The people of Personas as they are now, but `except` (its label ID),
 * the ones with most photos first. */
async function otherPeople(except: string): Promise<VirtualFolder[]> {
  const listing =
    currentCrumb().virtual === PEOPLE.virtual && state.listing
      ? state.listing
      : await invoke<LogicalListing>("list_dir", { folderId: null, path: "/", virtualPath: PEOPLE.virtual, fresh: false });
  return listing.virtual_folders
    .filter((folder) => folder.kind === "label-people" && labelIdOf(folder) !== except)
    .sort((a, b) => b.files - a.files);
}

/** «Es la misma persona que…»: the two become one. The one with a name
 * stays (the one picked, if both have one), so no name is lost. */
function openMergePeople(entry: VirtualEntry) {
  const person = entry.folder;
  const name = personName(person);
  const merged = (other: VirtualFolder) => {
    const keepThis = !personUnnamed(person) && personUnnamed(other);
    return keepThis ? { from: other, into: person } : { from: person, into: other };
  };
  void openPersonPicker(
    {
      title: "Es la misma persona que…",
      what: `Elige quién es «${name}»: sus ${plural(person.files, "foto", "fotos")} y las de esa persona quedarán juntas.`,
      ok: "Fusionar…",
      working: "Fusionando…",
      outcome: (other) => {
        const { into } = merged(other);
        return `Quedará una sola persona, «${personName(into)}», con ${plural(person.files + other.files, "foto", "fotos")}. ${serviceShort()} no permite deshacerlo.`;
      },
      confirm: (other) => {
        const { into } = merged(other);
        return confirmAction(
          `¿Fusionar «${name}» y «${personName(other)}»? Quedará una sola persona, «${personName(into)}», con las fotos de las dos. ${serviceShort()} no permite deshacerlo.`,
          { title: "Es la misma persona", ok: "Fusionar" },
        );
      },
      run: async (other) => {
        const { from, into } = merged(other);
        await invoke("merge_people", {
          ids: [labelIdOf(from)],
          into: labelIdOf(into),
          service: currentService,
        });
        // At once in Personas; then as the service lists it.
        if (state.listing && currentCrumb().virtual === PEOPLE.virtual) {
          state.listing.virtual_folders = state.listing.virtual_folders.filter((folder) => folder.key !== from.key);
          const kept = state.listing.virtual_folders.find((folder) => folder.key === into.key);
          if (kept) kept.files += from.files;
          entriesCache.listing = null;
          renderListing();
        }
        toast(`«${name}» y «${personName(other)}» ya son la misma persona`, "success");
        if (currentCrumb().virtual === PEOPLE.virtual) void refresh({ fresh: true });
      },
    },
    otherPeople(labelIdOf(person)),
  );
}

/** «Es otra persona…»: the selected photos, to another person. */
function openMoveToPerson(files: FileEntry[]) {
  const person = personShown();
  if (!person || !files.length) return;
  const name = currentCrumb().name;
  const what = thesePhotos(files);
  const many = files.length > 1;
  void openPersonPicker(
    {
      title: "Es otra persona",
      what: `¿Quién sale en ${what}? ${many ? "Pasarán" : "Pasará"} a la persona que elijas y ${many ? "saldrán" : "saldrá"} de «${name}».`,
      ok: "Mover",
      working: "Moviendo…",
      outcome: (other) => `${what.charAt(0).toUpperCase()}${what.slice(1)} ${many ? "pasarán" : "pasará"} de «${name}» a «${personName(other)}».`,
      run: async (other) => {
        await takeOutOfPerson(files, () =>
          invoke("move_to_person", {
            from: person,
            to: labelIdOf(other),
            files: fileIdsOf(files),
            service: currentService,
          }),
        );
        toast(`${donePhotos(files, "movida", "movido", "movidas", "movidos")} a «${personName(other)}»`, "success");
      },
    },
    otherPeople(person),
  );
}

/** Run `change`, which takes `files` out of the person open: they go from
 * the view at once, and come back (still selected) if it fails. */
async function takeOutOfPerson(files: FileEntry[], change: () => Promise<unknown>) {
  const view = crumbKey(currentCrumb());
  const keys = new Set(files.map((entry) => entry.key));
  rememberRemovals(view, keys);
  removeEntriesFromView(view, keys);
  state.selected.clear();
  try {
    await change();
  } catch (error) {
    forgetRemovals(view, keys);
    if (crumbKey(currentCrumb()) === view) for (const key of keys) state.selected.add(key);
    throw error;
  } finally {
    if (crumbKey(currentCrumb()) === view) void refresh({ fresh: true });
  }
}

/** «No es esta persona»: the selected photos, out of the person open
 * (they stay in their folders). */
async function removeFromPerson(files: FileEntry[]) {
  const person = personShown();
  if (!person || !files.length || peopleBusy) return;
  const name = currentCrumb().name;
  setPeopleBusy(true);
  try {
    await takeOutOfPerson(files, () =>
      invoke("remove_from_person", { id: person, files: fileIdsOf(files), service: currentService }),
    );
    toast(`${donePhotos(files, "quitada", "quitado", "quitadas", "quitados")} de «${name}»`, "success");
  } catch (error) {
    reportError(error);
  } finally {
    setPeopleBusy(false);
  }
}

/** «Usar como foto principal»: the person's picture in Personas. */
async function setPersonCover(file: FileEntry) {
  const person = personShown();
  if (!person || file.file.normal_id == null || peopleBusy) return;
  const name = currentCrumb().name;
  setPeopleBusy(true);
  try {
    await invoke("set_person_cover", { id: person, file: file.file.normal_id, service: currentService });
    toast(`Es la foto principal de «${name}»`, "success");
  } catch (error) {
    reportError(error);
    if (reloadToCheck(String(error))) reloadPeople();
  } finally {
    setPeopleBusy(false);
  }
}

// ---------- Ajustes: ListenBrainz ----------

/** The token is being checked with ListenBrainz. */
let listenBrainzConnecting = false;
/** Error of the last disconnect or status request, shown beside the state
 * (a connect error goes under the token field instead). */
let listenBrainzError: string | null = null;

/** The connect error under the token field (an alert: read when it shows,
 * and the field's description, with `aria-invalid` while it says
 * something). */
function setListenBrainzError(message: string) {
  $("#settings-listenbrainz-error").textContent = message;
}

/** The token field empties as Ajustes closes or the account connects: it is
 * never kept in the page. */
function clearListenBrainzToken() {
  ($("#settings-listenbrainz-token") as HTMLInputElement).value = "";
  setListenBrainzError("");
}

/** Ajustes › ListenBrainz: whether it is connected and as whom, listens
 * waiting and what failed; without an account, the token field. */
function renderListenBrainz() {
  const box = $("#settings-listenbrainz");
  box.replaceChildren();
  const status = state.listenbrainz;
  const lines: string[] = [];
  if (listenBrainzConnecting) {
    lines.push("Comprobando el token con ListenBrainz…");
  } else if (!status) {
    lines.push("Comprobando…");
  } else {
    lines.push(
      status.connected
        ? status.username
          ? `Conectado como ${status.username}.`
          : "Conectado a ListenBrainz."
        : "Sin conectar.",
    );
    if (status.pending > 0) {
      lines.push(`${plural(status.pending, "escucha esperando", "escuchas esperando")} para enviarse.`);
    }
  }
  if (listenBrainzError) lines.push(listenBrainzError);
  else if (!listenBrainzConnecting && status?.error) lines.push(status.error);
  for (const line of lines) {
    const div = document.createElement("div");
    div.textContent = line;
    box.appendChild(div);
  }
  const connected = !!status?.connected && !listenBrainzConnecting;
  $("#settings-listenbrainz-form").classList.toggle("hidden", connected);
  const input = $("#settings-listenbrainz-token") as HTMLInputElement;
  input.disabled = listenBrainzConnecting;
  const connect = $("#settings-listenbrainz-connect") as HTMLButtonElement;
  connect.disabled = listenBrainzConnecting;
  $("#settings-listenbrainz-connected").classList.toggle("hidden", !connected);
  ($("#settings-listenbrainz-disconnect") as HTMLButtonElement).disabled = !connected;
}

/** Ask the backend for the ListenBrainz state each time Ajustes opens. */
async function loadListenBrainzStatus() {
  try {
    state.listenbrainz = await invoke<ListenBrainzStatus>("listenbrainz_status");
  } catch (error) {
    listenBrainzError = error instanceof Error ? error.message : String(error);
  }
  if (!$("#settings-modal").classList.contains("hidden")) renderListenBrainz();
}

/** «Conectar»: the backend checks the token with ListenBrainz and, if it is
 * valid, keeps it in the system keychain. What went wrong is said under the
 * field, which keeps the focus to fix it. */
async function connectListenBrainz() {
  if (listenBrainzConnecting) return;
  const input = $("#settings-listenbrainz-token") as HTMLInputElement;
  const token = input.value.trim();
  if (!token) {
    setListenBrainzError("Pega tu token de usuario de ListenBrainz.");
    input.focus();
    return;
  }
  listenBrainzConnecting = true;
  listenBrainzError = null;
  setListenBrainzError("");
  renderListenBrainz();
  try {
    const status = await invoke<ListenBrainzStatus>("listenbrainz_connect", { token });
    state.listenbrainz = status;
    listenBrainzConnecting = false;
    clearListenBrainzToken();
    renderListenBrainz();
    toast(status.username ? `ListenBrainz conectado como ${status.username}` : "ListenBrainz conectado", "success");
    focusListenBrainz("#settings-listenbrainz-disconnect");
  } catch (error) {
    listenBrainzConnecting = false;
    renderListenBrainz();
    // The backend never repeats the token; this is in case anything did.
    setListenBrainzError(redactSecret(error instanceof Error ? error.message : String(error), token));
    focusListenBrainz("#settings-listenbrainz-token");
  }
}

/** The control that was used may have been hidden: focus goes to the one
 * that replaces it, while Ajustes is open. */
function focusListenBrainz(selector: string) {
  if ($("#settings-modal").classList.contains("hidden")) return;
  const control = $(selector) as HTMLElement;
  if (!control.closest(".hidden")) control.focus();
}

async function disconnectListenBrainz() {
  listenBrainzError = null;
  try {
    state.listenbrainz = await invoke<ListenBrainzStatus>("listenbrainz_disconnect");
    toast("ListenBrainz desconectado", "success");
    renderListenBrainz();
    focusListenBrainz("#settings-listenbrainz-token");
  } catch (error) {
    listenBrainzError = error instanceof Error ? error.message : String(error);
    toast(listenBrainzError, "error");
    renderListenBrainz();
  }
}

/** «Obtener token en ListenBrainz»: the page with the user token, in the
 * system browser (the backend opens it). */
async function openListenBrainzSettings() {
  try {
    await invoke("listenbrainz_open_settings");
  } catch (error) {
    reportError(error);
  }
}

// ---------- Settings ----------

function populateSettings() {
  // What is chosen and typed, only as Ajustes opens (showSettings fills it
  // before showing it): its library and CLI buttons come back here when
  // they end, for the new figures, and what was changed meanwhile and not
  // yet saved stays as the user left it.
  if ($("#settings-modal").classList.contains("hidden")) {
    ($("#group-camera") as HTMLInputElement).checked = state.settings.group_camera;
    ($("#theme") as HTMLSelectElement).value = state.settings.theme ?? "auto";
    ($("#slideshow-music") as HTMLSelectElement).value = state.settings.slideshow_music || "forget-me-not";
    ($("#hash-non-media") as HTMLInputElement).checked = state.settings.hash_non_media;
    ($("#skip-empty-folders") as HTMLInputElement).checked = state.settings.skip_empty_folders ?? true;
    ($("#upload-limit") as HTMLInputElement).value = formatSpeedLimit(state.settings.upload_limit);
    ($("#download-limit") as HTMLInputElement).value = formatSpeedLimit(state.settings.download_limit);
  }
  renderMusicPreview();

  const appDetails = $("#settings-app-info");
  appDetails.replaceChildren();
  for (const line of [appVersion ? `Versión: ${appVersion}` : "", ...appCopyLines()]) {
    if (!line) continue;
    const div = document.createElement("div");
    div.textContent = line;
    appDetails.appendChild(div);
  }

  const cliDetails = $("#settings-cli-info");
  cliDetails.replaceChildren();
  const managedUpdates = state.cli?.managed_updates ?? true;
  $("#settings-check-update").classList.toggle("hidden", !managedUpdates);
  if (!managedUpdates) {
    $("#settings-install-update").classList.add("hidden");
    $("#cli-update-result").textContent = "";
  }
  if (state.cli?.available) {
    const lines = [
      `Versión: ${state.cli.version} (mínima ${state.cli.minimum_version})`,
      `Origen: ${state.cli.source}`,
      `Ruta: ${state.cli.path}`,
      state.cli.supported
        ? ""
        : managedUpdates
          ? "El CLI es demasiado antiguo. Pulsa «Buscar actualización» para actualizarlo."
          : "El CLI es demasiado antiguo. Actualiza la app: trae el que necesita.",
      managedUpdates
        ? ""
        : "En macOS el CLI se actualiza con la app, firmado con su certificado, para que el llavero no pida la contraseña con cada versión.",
    ].filter(Boolean);
    for (const line of lines) {
      const div = document.createElement("div");
      div.textContent = line;
      cliDetails.appendChild(div);
    }
  } else {
    cliDetails.textContent = managedUpdates
      ? "CLI no instalado. Pulsa «Buscar actualización» para descargar la última versión."
      : "CLI no encontrado. Reinstala la app: lo trae incluido.";
  }

  const libraryDetails = $("#settings-library");
  libraryDetails.replaceChildren();
  const stats = state.libraryStats;
  const libraryLines = stats
    ? [
        `${plural(stats.files, "archivo", "archivos")} · ${formatSize(stats.bytes)}`,
        `${plural(stats.copies, "copia", "copias")} en ${serviceShort()} · ${plural(stats.devices, "dispositivo", "dispositivos")}`,
        `Última sincronización: ${formatAgo(stats.last_sync)}`,
        stats.pending_snapshot ? `Hay cambios pendientes de subir a ${serviceShort()}.` : "",
      ].filter(Boolean)
    : ["Sin sincronizar todavía."];
  for (const line of libraryLines) {
    const div = document.createElement("div");
    div.textContent = line;
    libraryDetails.appendChild(div);
  }

  // Asked again each time Ajustes opens (showSettings).
  renderFaces();
  renderSettingsSession();
  renderListenBrainz();
}

/** Ajustes › Sesión: the session as the last `status` said, and the button
 * to log in or out. */
function renderSettingsSession() {
  const sessionDetails = $("#settings-session");
  sessionDetails.replaceChildren();
  if (state.session?.logged_in) {
    // An expired session that renews itself (the CLI's app login): the next
    // thing done renews it, with no login.
    const renewing = state.session.renews_silently && state.session.session === "expired";
    const lines = [
      renewing ? "Sesión caducada: se renueva sola con lo siguiente que hagas" : "Sesión activa",
      `Servicio: ${serviceLabel()}`,
      state.session.renews_silently && !renewing ? "Se renueva sola, sin volver a pedir el SMS" : "",
      state.session.phone ? `Teléfono: ${state.session.phone}` : "",
      state.session.storage
        ? `Almacenamiento: ${storageLabel(state.session.storage)}`
        : "",
    ].filter(Boolean);
    for (const line of lines) {
      const div = document.createElement("div");
      div.textContent = line;
      sessionDetails.appendChild(div);
    }
  } else {
    sessionDetails.textContent = "No hay sesión iniciada.";
  }
  // One or the other (from PR #4): another account's login goes through
  // «Cerrar sesión» first.
  $("#settings-login").classList.toggle("hidden", !!state.session?.logged_in);
  $("#settings-logout").classList.toggle("hidden", !state.session?.logged_in);
  // With a session, the app login (the one that renews itself) is offered
  // here too, if the CLI has it.
  $("#settings-app-login").classList.toggle(
    "hidden",
    !(state.session?.logged_in && state.session?.app_login === true),
  );
}

/** Ajustes › Sesión › login de app: re-login to the session's service with
 * the CLI's app login and the client id and secret written here. Keeps
 * Ajustes open so the session's new lines show; the secret is cleared once
 * the run ends and never goes into a message. */
async function startSettingsAppLogin() {
  if (!state.session?.logged_in) return;
  const idInput = $("#settings-app-client-id") as HTMLInputElement;
  const secretInput = $("#settings-app-client-secret") as HTMLInputElement;
  const check = checkAppCredentials(idInput.value, secretInput.value);
  if (!check.ok) {
    setSettingsAppStatus(check.error, "error");
    if (check.missing === "secret") secretInput.focus();
    else if (check.missing === "id") idInput.focus();
    return;
  }
  const service = state.session.service ?? currentService;
  const button = $("#settings-app-login-btn") as HTMLButtonElement;
  button.disabled = true;
  setSettingsAppStatus("Abriendo la ventana de inicio de sesión de app…");
  try {
    const status = await invoke<SessionStatus>(
      "login",
      loginRequest("app", service, !updatingApp, check.credentials),
    );
    clearSettingsAppFields();
    const outcome = applyLoginStatus(status, service);
    if (outcome === "reloaded") return;
    if (outcome === "pending") {
      setSettingsAppStatus("El CLI no ha confirmado la sesión. Vuelve a intentarlo.", "error");
      return;
    }
    setSettingsAppStatus("Sesión iniciada: se renueva sola, sin volver a pedir el SMS.");
    toast("Sesión iniciada", "success");
    await refresh({ fresh: true });
    void refreshTrashCount();
  } catch (error) {
    setSettingsAppStatus(redactSecret(String(error), check.credentials.clientSecret), "error");
  } finally {
    button.disabled = false;
  }
}

/** A speed limit (bytes a second) as Settings shows it, in MB/s. */
function formatSpeedLimit(limit?: number | null): string {
  if (!limit) return "";
  return (limit / 1e6).toLocaleString("es-ES", { maximumFractionDigits: 2, useGrouping: false });
}

/** A speed limit's box takes only a number of MB/s (`cleanSpeedText`),
 * the caret staying where it was. */
function numericSpeedInput(input: HTMLInputElement) {
  input.addEventListener("input", () => {
    const text = input.value;
    const clean = cleanSpeedText(text);
    if (clean === text) return;
    const caret = cleanSpeedCaret(text, input.selectionStart ?? text.length);
    input.value = clean;
    input.setSelectionRange(caret, caret);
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
        upload_limit: uploadLimit,
        download_limit: downloadLimit,
        // Not in this dialog, or kept when chosen: as they are.
        pinned_folders: allPins(),
        theme: state.settings.theme ?? "auto",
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
  details.textContent = reconcile ? `Reconciliando con ${serviceShort()}…` : "Sincronizando biblioteca…";
  const operation = queueOperation(
    "library",
    reconcile ? "Reconciliar biblioteca" : "Sincronizar biblioteca",
    reconcile ? `Reconciliando con ${serviceShort()}…` : "Sincronizando biblioteca…",
  );
  try {
    const stats = reconcile
      ? await invoke<LibraryStats>("library_reconcile")
      : await invoke<LibraryStats>("library_sync", { force: true });
    state.libraryStats = stats;
    finishOperation(operation, "Biblioteca actualizada");
    toast(
      reconcile
        ? `Biblioteca reconciliada con ${serviceShort()}`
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
  const ok = await confirmAction(
    `Se borrarán los hashes y los snapshots de este equipo en ${serviceShort()}. Los snapshots de otros equipos se conservarán y se volverán a sincronizar. ¿Olvidar la biblioteca de este equipo?`,
    { title: "Olvidar biblioteca", ok: "Olvidar biblioteca" },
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
  result.textContent = cliReleaseText(release);
  if (installable(release)) {
    install.textContent = `Actualizar CLI a ${release.latest}`;
    install.classList.remove("hidden");
  } else {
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
  if (state.cli?.source === "env" || state.cli?.managed_updates === false) return;
  let release: CliRelease;
  try {
    release = await invoke<CliRelease>("check_cli_update");
  } catch {
    return;
  }
  showCliRelease(release);
  if (!installable(release)) return;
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
  showSettings();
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
/** Where this copy runs from, on macOS (after the rename from «O2 Cloud»). */
let appCopy: AppCopy | null = null;
/** A newer version found by the last check, ready to install. */
let pendingAppUpdate: Update | null = null;
/** Closes the notification of a new app version, if it's showing. */
let dismissAppUpdateNotice: (() => void) | null = null;

/** What to say about another copy of the app next to this one: two copies
 * would share the queue. Empty if there's none. */
function appCopyWarning(): string {
  const other = appCopy?.other_copy;
  if (!other) return "";
  const folder = other.slice(0, other.lastIndexOf("/")) || "/";
  const where = folder === "/Applications" ? "Aplicaciones" : folder;
  return appCopy?.old_name
    ? `Esta copia de la app aún se llama «O2 Cloud» y en ${where} ya está «Cúmulo». Deja solo una: cierra esta y llévala a la Papelera, porque las dos usan la misma cola.`
    : `En ${where} queda una copia vieja de la app, «O2 Cloud». Deja solo una: ciérrala y llévala a la Papelera, porque las dos usan la misma cola.`;
}

/** The lines Settings adds about the app's name and copies, on macOS. */
function appCopyLines(): string[] {
  if (!appCopy) return [];
  const warning = appCopyWarning();
  if (warning) return [warning];
  return appCopy.old_name
    ? ["La app no ha podido cambiar su nombre de «O2 Cloud» a «Cúmulo». Puedes cambiárselo tú en el Finder, con la app cerrada."]
    : [];
}

/** On start: say the app has a new name, the first time it opens as Cúmulo,
 * and whether a second copy is next to it. Both stay until closed: on macOS
 * the first start of a new CLI asks for the keychain password, and that
 * dialog sits over the window while a timed notice would come and go. */
function noticeAppCopy() {
  if (!appCopy) return;
  if (appCopy.renamed) {
    toast("O2 Cloud ahora se llama Cúmulo. Tus datos, la sesión y la cola siguen igual.", "info", 0);
  }
  const warning = appCopyWarning();
  if (warning) toast(warning, "info", 0);
}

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
    `Hay una versión nueva de Cúmulo: ${update.version} (tienes la ${update.currentVersion}).`,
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
  // One at a time: pressed again while this one pauses the queue or
  // downloads, it would pause and install a second time.
  if (!update || updatingApp) return;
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
  // Said at once: pausing the queue takes over a second, with nothing to
  // see and the button still there to press.
  const button = $("#settings-install-app-update") as HTMLButtonElement;
  button.disabled = true;
  result.textContent = `Descargando ${update.version}…`;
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
      button.disabled = false;
      return;
    }
    // Let the stopped CLI exit.
    await new Promise((resolve) => window.setTimeout(resolve, 1000));
  }
  dismissAppUpdateNotice?.();
  let total = 0;
  let received = 0;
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
    result.textContent = `${update.version} instalada. Se usará al volver a abrir Cúmulo.`;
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
    // The backend finds the release itself: it takes no version or URL.
    const info = await invoke<CliInfo>("install_cli_update");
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

async function logout() {
  try {
    await invoke("logout");
  } catch (error) {
    toast(String(error), "error");
    return;
  }
  // Signed links play without a session: nothing goes on after logout.
  if (slideshowOpen()) closeSlideshow();
  stopPlayer();
  clearPlaylistsOnLogout();
  // Nothing of the account stays, on screen or kept by the window: it
  // loads again, signed out (and asks for a login, as at the start).
  reloadSaying("Sesión cerrada");
}

// ---------- The window's chrome and the sidebar as a drawer ----------

/** macOS: the toolbar is the window's title bar (titleBarStyle Overlay), so
 * where nothing takes the click it drags the window and a double click zooms
 * it, as a title bar does (Tauri's `data-tauri-drag-region`; «deep»: what's
 * inside it too). Windows and Linux keep their own title bar: the toolbar is
 * only a toolbar there. The platform goes on <html> for the CSS (the band
 * under the window buttons, the drawer's room for them). */
function applyPlatformChrome() {
  document.documentElement.dataset.platform = PLATFORM;
  if (PLATFORM !== "mac") return;
  for (const region of document.querySelectorAll<HTMLElement>("[data-drag-region]")) {
    region.setAttribute("data-tauri-drag-region", region.dataset.dragRegion || "");
  }
  // What covers the toolbar drags too: a dialog's backdrop (a click right
  // on it), the viewer's top row and the slideshow's title.
  for (const modal of document.querySelectorAll<HTMLElement>(".modal")) modal.setAttribute("data-tauri-drag-region", "");
  $(".viewer-head").setAttribute("data-tauri-drag-region", "deep");
  $(".slideshow-title").setAttribute("data-tauri-drag-region", "");
  // The window's buttons are the system's: with zoom (⌘+) they keep their
  // size in points while CSS pixels grow, so the room kept for them shrinks
  // by as much. The zoom, from the window's width in points against the
  // page's in CSS pixels (1 when it can't be told).
  const fitTrafficLights = () => {
    const zoom = window.outerWidth > 0 && window.innerWidth > 0 ? window.outerWidth / window.innerWidth : 1;
    const scale = Math.min(4, Math.max(1, Math.round(zoom * 20) / 20));
    // --ui-traffic-lights-width (tokens/components.css), in points.
    document.documentElement.style.setProperty("--ui-traffic-lights-width", `${Math.ceil(86 / scale)}px`);
  };
  fitTrafficLights();
  window.addEventListener("resize", fitTrafficLights);
}

/** Below this width (a narrow window, or zoom: 200 % of the default window
 * is ≈ 550 px) the sidebar is a drawer over the content, opened from the
 * toolbar. */
const drawerQuery = window.matchMedia("(max-width: 759px)");
let drawerReturnFocus: HTMLElement | null = null;

/** The sidebar hidden from the menu bar (Visualización › Ocultar barra
 * lateral, ⌃⌘S): at any width it is then the drawer. Remembered. */
const SIDEBAR_STORAGE = "o2cloud.sidebar";
let sidebarHidden = loadChoice(SIDEBAR_STORAGE, ["shown", "hidden"] as const, "shown") === "hidden";

function sidebarIsDrawer(): boolean {
  return drawerQuery.matches || sidebarHidden;
}

/** `sidebar-drawer` on <html>: the CSS of the drawer and its button
 * (patterns/sidebar.css, toolbar.css). */
function syncSidebarMode() {
  document.documentElement.classList.toggle("sidebar-drawer", sidebarIsDrawer());
  if (!sidebarIsDrawer()) closeDrawer({ restoreFocus: false });
  syncViewMenu();
}

/** The menu's «Ocultar/Mostrar barra lateral»: the drawer, if it is one by
 * the width; else the sidebar in its place goes or comes back. */
function toggleSidebar() {
  if (drawerOpen()) closeDrawer();
  else if (drawerQuery.matches) openDrawer();
  else {
    const hadFocus = $("#sidebar").contains(document.activeElement);
    sidebarHidden = !sidebarHidden;
    saveChoice(SIDEBAR_STORAGE, sidebarHidden ? "hidden" : "shown");
    syncSidebarMode();
    if (sidebarHidden && hadFocus) focusView();
  }
}

function drawerOpen(): boolean {
  return document.documentElement.classList.contains("drawer-open");
}

/** Open the drawer with the focus on its place (the one you are in). The
 * rest of the window can't be reached until it closes (`inert`). */
function openDrawer() {
  if (!sidebarIsDrawer() || drawerOpen()) return;
  drawerReturnFocus = document.activeElement as HTMLElement | null;
  document.documentElement.classList.add("drawer-open");
  $("#sidebar-toggle").setAttribute("aria-expanded", "true");
  for (const id of ["#content", "#activity"]) $(id).inert = true;
  document.querySelector<HTMLElement>('#sidebar-nav .place[tabindex="0"]')?.focus();
  syncViewMenu();
}

function closeDrawer({ restoreFocus = true }: { restoreFocus?: boolean } = {}) {
  if (!drawerOpen()) return;
  const hadFocus = $("#sidebar").contains(document.activeElement);
  document.documentElement.classList.remove("drawer-open");
  $("#sidebar-toggle").setAttribute("aria-expanded", "false");
  for (const id of ["#content", "#activity"]) $(id).inert = false;
  if (restoreFocus && hadFocus) {
    const back = drawerReturnFocus;
    (back && document.contains(back) && back.offsetParent !== null ? back : $("#sidebar-toggle")).focus();
  }
  drawerReturnFocus = null;
  syncViewMenu();
}

// ---------- Widths: the list's columns and the toolbar ----------

/**
 * `data-below="880 720 …"` on `element`: the steps its content box is
 * narrower than, in CSS px, for the CSS to key on (the list's columns in
 * patterns/file-list.css; the toolbar and the status bar on #content).
 * Measured here rather than with container queries: under WKWebView's page
 * zoom (⌘+) those read the container as wide as at 100 % and nothing
 * narrowed. `clientWidth` is in CSS px whatever the zoom.
 */
function observeWidthSteps(element: HTMLElement, steps: readonly number[], changed?: () => void) {
  const measure = () => {
    const style = getComputedStyle(element);
    const width = element.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    const below = steps.filter((step) => width < step).join(" ");
    if (element.dataset.below === below) return;
    element.dataset.below = below;
    changed?.();
  };
  new ResizeObserver(measure).observe(element);
  measure();
}

// ---------- Keyboard ----------

function isTyping(target: EventTarget | null): boolean {
  return (
    (target instanceof HTMLInputElement && target.type !== "checkbox") ||
    target instanceof HTMLTextAreaElement
  );
}

/** Esc in a dialog: the one open closes (the focus goes back where it was:
 * manageDialogFocus). */
function closeDialogs() {
  if (conflictResolve) {
    // Cancel the duplicate prompt but leave the Photos view open.
    finishLibraryConflict("cancel");
  } else if (uploadConflictResolve) {
    // Escape ignores them all, ticked or not.
    finishUploadConflicts();
  } else {
    hideSettings();
    hideFolderModal();
    hideRename();
    hideMove();
    hideSearchFilters();
    hideDownloadModal();
    finishSyncTypes(null);
    hidePersonPicker();
    hideShare();
    hidePhotos();
    hidePlaylistsModal();
    hidePlaylistPickModal();
    if (state.session?.logged_in) hideLoginModal();
  }
}

/** Esc, also when the system's text input hands it on as another key (by
 * the key's place), but not while it ends a composition (an accent, an IME). */
function isEscape(event: KeyboardEvent): boolean {
  return (event.key === "Escape" || event.code === "Escape") && !event.isComposing;
}

/** In the capture phase: Esc closes a dialog from any of its controls,
 * before a field or anything else in it can keep the key. A native select's
 * list, open, takes the key itself (the page doesn't get it). */
function onDialogEscape(event: KeyboardEvent) {
  if (!isEscape(event) || !anyModalOpen() || menuOpen() || slideshowOpen() || viewerOpen()) return;
  event.preventDefault();
  event.stopPropagation();
  closeDialogs();
}

/** ⌥⌘L (Ctrl+Alt+L elsewhere): Actividad, as Safari's downloads. By the
 * key's place: with ⌥ held, `key` is another character. On Windows Ctrl+Alt
 * is AltGr: in a field, a letter AltGr types there (ł) is left to it. */
function isActivityShortcut(event: KeyboardEvent): boolean {
  if (event.code !== "KeyL" || !event.altKey || event.shiftKey) return false;
  if (IS_MAC) return event.metaKey && !event.ctrlKey;
  if (!event.ctrlKey || event.metaKey) return false;
  return !(isTyping(event.target) && event.key.length === 1 && event.key.toLowerCase() !== "l");
}

// ---------- The menu bar (macOS) ----------
//
// src-tauri/src/app_menu.rs makes it. Its items that are the app's come here
// as a `menu` event with their id; their keys reach the page first, and the
// menu only gets those the page leaves (no preventDefault). So the page takes
// the keys it handles (⌘, ⌥⌘L, ⌘+ ⌘− ⌘0) and leaves the rest to the menu
// (⌃⌘S, ⌃⌘F…). Just in case a key ever came both ways, the menu's echo of a
// key handled here a moment ago is dropped.

const MENU_COMMANDS = ["settings", "toggle-sidebar", "toggle-activity", "zoom-in", "zoom-out", "zoom-reset"] as const;
type MenuCommand = (typeof MENU_COMMANDS)[number];

let keyCommandEcho: { id: MenuCommand; timer: number } | null = null;

/** A key did what the menu's `id` does. */
function noteKeyCommand(id: MenuCommand) {
  if (!IS_MAC) return;
  if (keyCommandEcho) window.clearTimeout(keyCommandEcho.timer);
  keyCommandEcho = { id, timer: window.setTimeout(() => (keyCommandEcho = null), 500) };
}

function runMenuCommand(id: string) {
  if (!(MENU_COMMANDS as readonly string[]).includes(id)) return;
  const command = id as MenuCommand;
  if (keyCommandEcho?.id === command) {
    window.clearTimeout(keyCommandEcho.timer);
    keyCommandEcho = null;
    return;
  }
  if (command === "zoom-in" || command === "zoom-out" || command === "zoom-reset") {
    zoomFromMenu(command);
    return;
  }
  // What covers the window takes no orders from the menu, as from the keys.
  if (slideshowOpen() || viewerOpen() || anyModalOpen()) return;
  hideMenu();
  if (command === "settings") openSettingsFromKeys();
  else if (command === "toggle-activity") toggleActivityFromKeys();
  else toggleSidebar();
}

/** The zoom is Tauri's (zoomHotkeysEnabled): a script of its own listens for
 * ⌘+ ⌘− ⌘0 on the window and keeps the level. The menu's items press the
 * same keys for it, so there is one level whichever way it changes. */
function zoomFromMenu(command: "zoom-in" | "zoom-out" | "zoom-reset") {
  const key = command === "zoom-in" ? "+" : command === "zoom-out" ? "-" : "0";
  window.dispatchEvent(new KeyboardEvent("keydown", { key, metaKey: IS_MAC, ctrlKey: !IS_MAC }));
}

/** ⌘+ ⌘− ⌘0 (what Tauri's zoom script takes: ⌘ and that key): taken here
 * too, so the menu's Ampliar, Reducir and Tamaño real don't zoom again. */
function onZoomKey(event: KeyboardEvent) {
  if (!IS_MAC || !event.isTrusted || !event.metaKey) return;
  const command = ({ "+": "zoom-in", "=": "zoom-in", "-": "zoom-out", "0": "zoom-reset" } as const)[event.key as "+" | "=" | "-" | "0"];
  if (!command) return;
  event.preventDefault();
  noteKeyCommand(command);
}

/** Ajustes, from ⌘, or the menu: over the drawer and menus, which close. */
function openSettingsFromKeys() {
  hideMenu();
  closeDrawer({ restoreFocus: false });
  showSettings();
}

function toggleActivityFromKeys() {
  closeDrawer({ restoreFocus: false });
  toggleActivity(document.activeElement as HTMLElement | null);
}

/** What the menu's sidebar item says (or would): it shows or hides it. */
let viewMenuSent = "";

function sidebarShown(): boolean {
  return sidebarIsDrawer() ? drawerOpen() : true;
}

/** Tell the menu whether the sidebar and Actividad are shown («Ocultar…» or
 * «Mostrar…»). Only macOS has one. */
function syncViewMenu() {
  if (PLATFORM !== "mac") return;
  const sidebar = sidebarShown();
  const activity = activityOpen();
  const sent = `${sidebar} ${activity}`;
  if (sent === viewMenuSent) return;
  viewMenuSent = sent;
  invoke("sync_view_menu", { sidebar, activity }).catch(() => {
    // An old backend without it: the titles stay as they were.
  });
}

function onKeyDown(event: KeyboardEvent) {
  // Only real keys: the menu's zoom presses one for Tauri's script.
  if (!event.isTrusted) return;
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
    // What is on top first: a dialog covers Actividad (the duplicate
    // check opens it right before asking).
    if (menuOpen()) hideMenu();
    else if (drawerOpen() && !anyModalOpen()) closeDrawer();
    else if (anyModalOpen()) closeDialogs();
    else if (upNextOpen() && event.target !== search) closeUpNext();
    else if (activityOpen() && (activityOverlays() || $("#activity").contains(document.activeElement))) {
      leaveActivity();
    } else if (event.target === search && search.value) {
      cancelFilter();
      search.value = "";
      state.filter = "";
      renderListing();
      renderSearchScope();
    } else if (event.target === search) search.blur();
    else if (state.selected.size) clearSelection();
    return;
  }
  if (anyModalOpen()) return;
  if (key === "F6") {
    event.preventDefault();
    hideMenu();
    cycleRegions(event.shiftKey);
    return;
  }
  if (menuOpen()) {
    const steps: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, Home: -Infinity, End: Infinity };
    if (key in steps) {
      event.preventDefault();
      moveMenuFocus(steps[key]);
      return;
    }
    // Tab leaves the menu: it closes, and Tab goes on from its button.
    if (key === "Tab") {
      hideMenu();
      return;
    }
  }
  // ⌃⌘ with a key is the system's or the menu's (⌃⌘F full screen, ⌃⌘S the
  // sidebar, ⌃⌘Space emoji): none of the app's.
  if (event.metaKey && event.ctrlKey) return;
  // ⌘, (Ctrl+,): Ajustes, as in every Mac app.
  if (mod && key === ",") {
    event.preventDefault();
    noteKeyCommand("settings");
    openSettingsFromKeys();
    return;
  }
  // ⌥⌘L: Actividad, also from a field, as ⌘, and ⌘F.
  if (isActivityShortcut(event)) {
    event.preventDefault();
    noteKeyCommand("toggle-activity");
    toggleActivityFromKeys();
    return;
  }
  // The row's menu, from the keyboard: Mayús+F10 or the menu key, on the
  // focused row (or the cursor's, with the focus in the list).
  if (key === "ContextMenu" || (key === "F10" && event.shiftKey)) {
    const inList = !!target?.closest("#table-wrap");
    const row =
      target?.closest<HTMLTableRowElement>("#file-list tr.row") ??
      (inList && state.cursor ? (rowByKey.get(state.cursor) ?? null) : null);
    if (row) {
      event.preventDefault();
      openRowMenu(row);
      return;
    }
    // A cell of the grid: the focused one, or the cursor's.
    const cell = photoGrid?.indexOf(target) ?? -1;
    const index = cell >= 0 ? cell : inList && gridShown ? gridHost.cursor() : -1;
    if (index >= 0 && gridItems[index]?.entry) {
      event.preventDefault();
      openCellMenu(index);
      return;
    }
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
  } else if (mod && key === "ArrowUp") {
    event.preventDefault();
    goUp();
  } else if ((mod && key === "[") || (!IS_MAC && event.altKey && key === "ArrowLeft")) {
    event.preventDefault();
    goBack();
  } else if ((mod && key === "]") || (!IS_MAC && event.altKey && key === "ArrowRight")) {
    event.preventDefault();
    goForward();
  } else if (key === "Enter" || (mod && key === "ArrowDown")) {
    event.preventDefault();
    // The focused row (or cell) opens; with it selected, what is selected.
    const entry = focusedEntry(target);
    if (entry && !state.selected.has(entry.key)) openEntry(entry);
    else openSelection();
  } else if (key === "Delete" || (mod && key === "Backspace")) {
    event.preventDefault();
    // Not in Papelera or Enlaces: what's there has its own buttons.
    if (viewKind() === "files") void trashEntries(selectedEntries());
  } else if (
    !mod &&
    !event.altKey &&
    (key === "ArrowLeft" || key === "ArrowRight") &&
    target instanceof HTMLButtonElement &&
    target.matches(".file-table thead .sort")
  ) {
    // The header's sort buttons: one Tab stop, ← → between them.
    event.preventDefault();
    moveSortFocus(target, key === "ArrowRight" ? 1 : -1);
  } else if (
    !mod &&
    ["ArrowDown", "ArrowUp", "ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown"].includes(key) &&
    gridHasKeys(target)
  ) {
    // The grid: in two dimensions.
    event.preventDefault();
    moveGridCursor(key, event.shiftKey);
  } else if (!mod && !gridShown && (key === "ArrowDown" || key === "ArrowUp")) {
    event.preventDefault();
    moveSelection(key === "ArrowDown" ? 1 : -1, event.shiftKey);
  } else if (!mod && !gridShown && ["Home", "End", "PageUp", "PageDown"].includes(key) && (!target || target === document.body || target.closest("#table-wrap"))) {
    // In the list: to the first or last row, or a page up or down.
    event.preventDefault();
    const page = Math.max(1, Math.floor($("#table-wrap").clientHeight / (rowByKey.values().next().value?.offsetHeight || 28)) - 2);
    const steps: Record<string, number> = { Home: -Infinity, End: Infinity, PageUp: -page, PageDown: page };
    moveSelection(steps[key], event.shiftKey);
  } else if (!mod && key === " ") {
    // Space: a preview, as Quick Look; with the list focused, never a scroll.
    // On a button or another control the focus is on, it is the control's,
    // as Intro (above). A row's checkbox and buttons are their row's: they
    // aren't Tab stops.
    const row = target?.closest<HTMLTableRowElement>("#file-list tr.row, .photo-grid__cell");
    const control = target?.closest("button, a[href], [role=button], select, input");
    const on: ListSpaceTarget =
      control && !row ? "control" : row || target?.id === "table-wrap" || target?.id === "content" ? "list" : "other";
    const focused = focusedEntry(target);
    const files =
      focused?.kind === "file" && !state.selected.has(focused.key)
        ? [focused]
        : selectedEntries().filter((e): e is FileEntry => e.kind === "file");
    const action = listSpace(on, files.length === 1 && previewable(files[0].file));
    // With a song in the player, Space plays and pauses it where it would
    // do nothing of its own (player.ts's `spaceToggles`); held down, once.
    if (spaceToggles({ listAction: action, target: on, song: playerHasSong(), covered: menuOpen(), repeat: false })) {
      event.preventDefault();
      if (!event.repeat) togglePlayback();
      return;
    }
    if (action === "own") return;
    event.preventDefault();
    if (action === "preview") openViewer(files[0].file);
  }
}

// ---------- Start ----------

/** Replace the macOS-only symbols in tooltips and the shortcuts panel. */
function applyPlatformLabels() {
  if (IS_MAC) return;
  const titles: Record<string, string> = {
    "back-btn": "Atrás (Alt+←)",
    "forward-btn": "Adelante (Alt+→)",
    "refresh-btn": `Recargar (${SHORTCUT.refresh})`,
    "search-label": `Buscar en esta carpeta (${SHORTCUT.search}); Intro busca en toda la cuenta`,
    "activity-btn": `Actividad (${SHORTCUT.activity})`,
    "activity-close": `Ocultar Actividad (${SHORTCUT.activity})`,
    "settings-btn": `Ajustes (${SHORTCUT.settings})`,
    "selection-trash": `Mover a la papelera (${SHORTCUT.trash})`,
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
    activity: SHORTCUT.activity,
    back: SHORTCUT.back,
    settings: SHORTCUT.settings,
    menu: SHORTCUT.menu,
    zoom: SHORTCUT.zoom,
  };
  for (const element of document.querySelectorAll<HTMLElement>("[data-shortcut]")) {
    const key = element.dataset.shortcut;
    if (key && shortcuts[key]) element.textContent = shortcuts[key];
  }
  const arrows = document.querySelector<HTMLElement>("[data-shortcut-help='arrows']");
  if (arrows) arrows.textContent = "Moverse por la lista (con Mayús, ampliar la selección); en su cabecera, ← → de una columna a otra";
  const regions = document.querySelector<HTMLElement>("[data-shortcut-help='regions']");
  if (regions) regions.textContent = "Pasar a la barra lateral, a la lista, a Actividad o a los avisos (con Mayús, al revés)";
  $("#activity-btn").setAttribute("aria-keyshortcuts", "Control+Alt+L");
  $("#settings-btn").setAttribute("aria-keyshortcuts", "Control+Comma");
  $("#refresh-btn").setAttribute("aria-keyshortcuts", "Control+R");
  $("#selection-trash").setAttribute("aria-keyshortcuts", "Delete");
  $("#back-btn").setAttribute("aria-keyshortcuts", "Alt+ArrowLeft");
  $("#forward-btn").setAttribute("aria-keyshortcuts", "Alt+ArrowRight");
}

/** Icons named in index.html (`data-icon`, `data-icon-size`). */
function hydrateIcons() {
  for (const slot of document.querySelectorAll<HTMLElement>("[data-icon]")) {
    const size = slot.dataset.iconSize as "xs" | "md" | "lg" | undefined;
    slot.replaceChildren(icon(slot.dataset.icon as IconName, size));
  }
}

async function bootstrap() {
  applyPlatformChrome();
  syncSidebarMode();
  // The column priority (Añadido, then Fecha…) and the toolbar's steps
  // (patterns/file-list.css, toolbar.css, statusbar.css).
  // A narrower list hides columns: maybe the header's Tab stop.
  observeWidthSteps($("#table-wrap"), [880, 720, 520, 400], syncSortStop);
  observeWidthSteps($("#content"), [700, 640, 600, 560, 520, 480]);
  applyPlatformLabels();
  hydrateIcons();
  // The service remembered, until the session's is known; it draws the
  // sidebar and the path bar.
  applyServiceTexts();
  // Actividad as it was left (closed the first time).
  if (loadChoice(ACTIVITY_STORAGE, ["open", "closed"] as const, "closed") === "open") {
    $("#activity").classList.remove("hidden");
  }
  syncActivityOpeners();
  renderQueue();
  // «Sesión cerrada», after a logout loaded the window again.
  noticeAfterReload();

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
    appCopy = await invoke<AppCopy>("app_copy_status");
    noticeAppCopy();
  } catch {
    // An older backend: nothing to say.
  }

  try {
    state.settings = await invoke<Settings>("get_settings");
    // The theme the backend keeps, kept here too for the next start
    // (without it, the one public/theme.js applied stays).
    applyTheme(state.settings.theme);
  } catch {
    // defaults
  }
  settingsLoaded = true;
  renderPlaces();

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
    // Counted even if the window doesn't know yet that it runs (a big queue
    // is told now and then).
    if (!queuePaused) trackUploads(item);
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
  // The session's service changed (a login to the other one, here or in a
  // terminal, seen by any `status`): the window loads again for it, so
  // nothing of the other account stays on screen nor is acted on by path.
  await listen<ServiceId>("service-changed", (event) => {
    if (SERVICES.includes(event.payload)) reloadForService(event.payload);
  });
  // The backend keeps a web session alive while the app is open; when a
  // `status` it sent finds it ended, the window shows so (keep_alive.rs).
  await listen<SessionStatus>("session-ended", (event) => sessionEnded(event.payload));
  // ListenBrainz's state changed (a listen queued or sent, the token no
  // longer valid): Ajustes shows it at once.
  await listen<ListenBrainzStatus>("listenbrainz-changed", (event) => {
    state.listenbrainz = event.payload;
    if (!$("#settings-modal").classList.contains("hidden")) renderListenBrainz();
  });
  // Back online: send the listens waiting in the queue right away.
  window.addEventListener("online", () => {
    void invoke("listenbrainz_flush").catch(() => {});
  });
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
  $("#back-btn").addEventListener("click", goBack);
  $("#forward-btn").addEventListener("click", goForward);
  $("#sidebar-toggle").addEventListener("click", (event) => {
    event.stopPropagation();
    if (drawerOpen()) closeDrawer();
    else openDrawer();
  });
  $("#drawer-scrim").addEventListener("click", () => closeDrawer());
  // The path folds and unfolds with the toolbar's width (the window, the
  // drawer, Actividad docked).
  let toolbarWidth = 0;
  new ResizeObserver(([entry]) => {
    const width = Math.round(entry.contentRect.width);
    if (width === toolbarWidth) return;
    toolbarWidth = width;
    fitPathbar();
  }).observe($(".toolbar"));
  // Wide again: the sidebar is in its place, not a drawer (unless hidden).
  drawerQuery.addEventListener("change", syncSidebarMode);
  $("#loading-retry").addEventListener("click", () => window.location.reload());
  $("#refresh-btn").addEventListener("click", () => void refresh({ fresh: true }));
  $("#search").addEventListener("input", (event) => {
    // What Intro would search shows at once; the view, once typing pauses.
    renderSearchScope();
    cancelFilter();
    if (!(event.target as HTMLInputElement).value.trim()) applyFilter();
    else filterTimer = window.setTimeout(applyFilter, FILTER_PAUSE);
  });
  $("#search").addEventListener("focus", renderSearchScope);
  $("#search").addEventListener("blur", renderSearchScope);
  // The option keeps the focus in the box: a click doesn't blur it first.
  $("#search-everywhere").addEventListener("mousedown", (event) => event.preventDefault());
  $("#search-everywhere").addEventListener("click", () => {
    const text = ($("#search") as HTMLInputElement).value;
    if (text.trim().length >= 2) searchAccount(text);
  });
  $("#upload-btn").addEventListener("click", (event) => {
    event.stopPropagation();
    const button = event.currentTarget as HTMLElement;
    if (menuButton === button && menuOpen()) {
      hideMenu();
      return;
    }
    showMenuFrom(button, uploadMenu(), "start", event.detail === 0);
  });
  $("#empty-trash-btn").addEventListener("click", () => void emptyTrash());
  $("#selection-download").addEventListener("click", downloadSelected);
  $("#selection-move").addEventListener("click", () => void openMove(selectedEntries()));
  $("#selection-trash").addEventListener("click", () => void trashEntries(selectedEntries()));
  $("#selection-more").addEventListener("click", (event) => {
    event.stopPropagation();
    const button = event.currentTarget as HTMLElement;
    if (menuButton === button && menuOpen()) {
      hideMenu();
      return;
    }
    showMenuFrom(button, selectionMoreMenu(), "end", event.detail === 0);
  });
  $("#selection-restore").addEventListener("click", () => void restoreTrash(selectedTrash()));
  $("#selection-delete").addEventListener("click", () => void deleteTrash(selectedTrash()));
  $("#selection-copy-link").addEventListener("click", () => void copyLinks(selectedShares()));
  $("#selection-unshare").addEventListener("click", () => void unshareEntries(selectedShares()));
  $("#signed-out-login").addEventListener("click", showLoginModal);
  $("#empty-action").addEventListener("click", () => emptyActionRun?.());
  // Inicio's cards open what they tell of.
  $("#home-folders").addEventListener("click", () => navigate([ROOT]));
  $("#home-trash").addEventListener("click", () => navigate([ROOT, TRASH]));
  $("#home-recent-all").addEventListener("click", () => navigate([ROOT, RECENT]));
  $("#home-upload").addEventListener("click", () => void chooseFiles(false));
  $("#select-all").addEventListener("change", (event) => {
    if ((event.target as HTMLInputElement).checked) selectAll();
    else clearSelection();
  });
  // The header's Tab stop follows the focus in it, and goes back to the
  // sorted column (or Nombre) when the focus leaves.
  const head = $(".file-table thead");
  head.addEventListener("focusin", () => syncSortStop());
  head.addEventListener("focusout", (event) => {
    if (!head.contains(event.relatedTarget as Node | null)) window.setTimeout(syncSortStop);
  });
  for (const button of document.querySelectorAll<HTMLButtonElement>(".sort")) {
    button.addEventListener("click", () => {
      const key = button.dataset.sort as SortKey;
      const sort = activeSort();
      // Names A→Z first; sizes and dates largest/newest first; when O2
      // deletes for good, soonest first.
      const first = key === "name" || (key === "added" && viewKind() === "trash") ? 1 : -1;
      setActiveSort(sort.key === key ? { key, dir: sort.dir === 1 ? -1 : 1 } : { key, dir: first });
      renderListing();
    });
  }
  const tableWrap = $("#table-wrap");
  // More rows as the list nears its end, instead of a «Mostrar más».
  tableWrap.addEventListener(
    "scroll",
    () => {
      if (nearListEnd(tableWrap)) showMoreListingRows();
    },
    { passive: true },
  );
  tableWrap.addEventListener("click", (event) => {
    if (!(event.target as HTMLElement).closest("tr, .photo-grid__cell, .photo-grid__rail")) clearSelection();
  });
  tableWrap.addEventListener("contextmenu", (event) => {
    if ((event.target as HTMLElement).closest("thead, .photo-grid__rail")) return;
    event.preventDefault();
    clearSelection();
    showMenu(backgroundMenu(), event.clientX, event.clientY);
  });
  tableWrap.addEventListener("scroll", hideMenu, { passive: true });

  // Top bar
  $("#activity-btn").addEventListener("click", (event) => {
    event.stopPropagation();
    toggleActivity(event.currentTarget as HTMLElement);
  });
  // Actividad
  $("#activity-pause").addEventListener("click", toggleQueuePause);
  $("#activity-more").addEventListener("click", (event) => {
    event.stopPropagation();
    const button = event.currentTarget as HTMLElement;
    const rect = button.getBoundingClientRect();
    showMenu(activityMenu(activityView()), rect.right - 220, rect.bottom + 4, button);
  });
  $("#activity-close").addEventListener("click", () => closeActivity());
  $("#settings-btn").addEventListener("click", () => {
    closeDrawer({ restoreFocus: false });
    showSettings();
  });

  // Modals
  $("#settings-close").addEventListener("click", hideSettings);
  $("#settings-listenbrainz-connect").addEventListener("click", () => void connectListenBrainz());
  $("#settings-listenbrainz-token").addEventListener("keydown", (event) => {
    if ((event as KeyboardEvent).key !== "Enter") return;
    event.preventDefault();
    void connectListenBrainz();
  });
  $("#settings-listenbrainz-open").addEventListener("click", () => void openListenBrainzSettings());
  $("#settings-listenbrainz-disconnect").addEventListener("click", () => void disconnectListenBrainz());
  $("#login-btn").addEventListener("click", () => void startLogin());
  $("#login-service").addEventListener("change", renderLoginChoice);
  $("#login-method").addEventListener("change", () => {
    renderLoginChoice();
    setLoginStatus("");
  });
  for (const id of ["#login-client-id", "#login-client-secret"]) {
    $(id).addEventListener("keydown", (event) => {
      if ((event as KeyboardEvent).key !== "Enter") return;
      event.preventDefault();
      void startLogin();
    });
  }
  $("#settings-app-login-btn").addEventListener("click", () => void startSettingsAppLogin());
  for (const id of ["#settings-app-client-id", "#settings-app-client-secret"]) {
    $(id).addEventListener("keydown", (event) => {
      if ((event as KeyboardEvent).key !== "Enter") return;
      event.preventDefault();
      void startSettingsAppLogin();
    });
  }
  $("#faces-switch").addEventListener("change", (event) => {
    void switchFaces((event.target as HTMLInputElement).checked);
  });
  $("#faces-notice-btn").addEventListener("click", () => void switchFaces(true));
  $("#login-cancel").addEventListener("click", hideLoginModal);
  $("#folder-form").addEventListener("submit", (event) => void submitFolder(event as SubmitEvent));
  $("#folder-cancel").addEventListener("click", hideFolderModal);
  $("#rename-form").addEventListener("submit", (event) => void submitRename(event as SubmitEvent));
  $("#rename-cancel").addEventListener("click", hideRename);
  $("#move-cancel").addEventListener("click", hideMove);
  $("#move-list").addEventListener("keydown", onMoveListKey);
  $("#search-filters-form").addEventListener("submit", (event) => void submitSearchFilters(event as SubmitEvent));
  $("#search-filters-cancel").addEventListener("click", hideSearchFilters);
  $("#search-filters-btn").addEventListener("click", openSearchFilters);
  $("#download-form").addEventListener("submit", (event) => void submitDownloadForm(event as SubmitEvent));
  $("#download-cancel").addEventListener("click", hideDownloadModal);
  $("#download-label-btn").addEventListener("click", openLabelDownload);
  // Changing how to download sends the preview back to choosing a folder.
  $("#download-form").addEventListener("change", (event) => {
    const target = event.target as HTMLElement;
    if (target.id === "download-types") renderDownloadTypes();
    if (target.id === "download-preview" || target.id === "download-types" || target.matches('input[name="download-mode"]')) {
      resetDownloadPlan();
    }
  });
  // At each keystroke: a preview of other extensions is no longer it.
  $("#download-ext").addEventListener("input", () => {
    resetDownloadPlan();
    clearTypesError("download");
  });
  $("#sync-form").addEventListener("submit", (event) => submitSyncTypes(event as SubmitEvent));
  $("#sync-cancel").addEventListener("click", () => finishSyncTypes(null));
  $("#sync-types").addEventListener("change", () => renderTypePicker("sync"));
  $("#sync-ext").addEventListener("input", () => clearTypesError("sync"));
  $("#person-cancel").addEventListener("click", hidePersonPicker);
  $("#person-ok").addEventListener("click", () => void submitPersonPick());
  $("#person-filter").addEventListener("input", renderPersonOptions);
  $("#person-filter").addEventListener("keydown", (event) => {
    // Intro in the field: the only one left is the one chosen.
    if (event.key !== "Enter") return;
    event.preventDefault();
    const options = $("#person-list").querySelectorAll<HTMLInputElement>("input");
    if (options.length !== 1) return;
    options[0].focus();
    const folder = picker.people.find((person) => person.key === options[0].value);
    if (folder) choosePerson(folder);
    options[0].checked = true;
  });
  $("#selection-other-person").addEventListener("click", () => openMoveToPerson(selectedFiles()));
  $("#selection-not-person").addEventListener("click", () => void removeFromPerson(selectedFiles()));
  $("#move-ok").addEventListener("click", () => void submitMove());
  $("#share-copy").addEventListener("click", () => void copyFrom($("#share-url") as HTMLInputElement));
  $("#share-close").addEventListener("click", hideShare);
  $("#share-remove").addEventListener("click", async () => {
    const link = sharedLink;
    if (!link || !(await confirmUnshare([link.name]))) return;
    if (await removeSharedLink(link)) hideShare();
  });
  // Sidebar
  $("#sidebar-nav").addEventListener("keydown", onSidebarKey);
  // Intro searches the whole account; typing filters the folder shown.
  $("#search").addEventListener("keydown", (event) => {
    const key = (event as KeyboardEvent).key;
    if (key !== "Enter" || (event as KeyboardEvent).isComposing) return;
    event.preventDefault();
    searchAccount(($("#search") as HTMLInputElement).value);
  });
  $("#save-settings").addEventListener("click", () => void saveSettings());
  $("#save-speed").addEventListener("click", () => void saveSettings());
  $("#theme").addEventListener("change", (event) =>
    void changeTheme((event.target as HTMLSelectElement).value as Theme),
  );
  $("#slideshow-music-preview").addEventListener("click", toggleMusicPreview);
  $("#slideshow-music").addEventListener("change", changeMusicPreview);
  numericSpeedInput($("#upload-limit") as HTMLInputElement);
  numericSpeedInput($("#download-limit") as HTMLInputElement);
  $("#settings-library-sync").addEventListener("click", () => void syncUploadLibrary(false));
  $("#settings-library-reconcile").addEventListener("click", () =>
    void syncUploadLibrary(true),
  );
  $("#settings-library-forget").addEventListener("click", () => void forgetUploadLibrary());
  $("#settings-library-index").addEventListener("click", () => void indexLibraryManifests());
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
  $("#settings-clear-cache").addEventListener("click", () => void clearCache());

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
  $("#photos-more").addEventListener("click", () => void readRestOfPhotos(photosSeq));
  const photosList = $("#photos-list");
  photosList.addEventListener(
    "scroll",
    () => {
      if (nearListEnd(photosList)) showMorePhotoRows();
    },
    { passive: true },
  );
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
  $("#upload-conflict-overwrite").addEventListener("click", () => finishUploadConflicts("overwrite"));
  $("#upload-conflict-keep").addEventListener("click", () => finishUploadConflicts("keep"));
  $("#upload-conflict-continue").addEventListener("click", () => finishUploadConflicts());
  $("#upload-conflict-list").addEventListener("change", syncUploadConflicts);
  $("#upload-conflict-all").addEventListener("change", (event) => {
    const checked = (event.target as HTMLInputElement).checked;
    for (const box of conflictBoxes("#upload-conflict-list")) box.checked = checked;
    syncUploadConflicts();
  });

  // Close menus when clicking elsewhere; and Actividad, when it is over
  // the content (docked, it stays).
  // In the capture phase: before Tauri's window dragging (macOS), which
  // takes the mouse-down on the toolbar's empty places for itself.
  window.addEventListener("mousedown", (event) => {
    const target = event.target as HTMLElement;
    if (menuOpen() && !target.closest("#menu, [aria-haspopup=menu]")) hideMenu();
    // The drawer, from anywhere outside it (its scrim, or the toolbar).
    if (drawerOpen() && !target.closest("#sidebar, #sidebar-toggle, #menu, .modal")) closeDrawer({ restoreFocus: false });
    if (
      activityOpen() &&
      activityOverlays() &&
      !target.closest("#activity, #activity-btn, #activity-summary, #menu, .modal, .toast-container")
    ) {
      closeActivity({ restoreFocus: false });
    }
  }, true);
  window.addEventListener("blur", hideMenu);
  window.addEventListener("resize", hideMenu);
  // No browser menu ("Reload", "Inspect"); ours is shown where it applies.
  window.addEventListener("contextmenu", (event) => {
    if (!isTyping(event.target)) event.preventDefault();
  });
  window.addEventListener("keydown", onDialogEscape, true);
  window.addEventListener("keydown", onKeyDown);
  window.addEventListener("keydown", onZoomKey);
  // The menu bar's items that are the app's (app_menu.rs).
  if (PLATFORM === "mac") void listen<string>("menu", (event) => runMenuCommand(event.payload));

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
    if (state.session?.logged_in) {
      await refresh({ fresh: true });
      // Papelera's count, once the account is on screen.
      void refreshTrashCount();
      // What was playing when the app closed, paused where it was.
      void restorePlayback();
      // The account's playlists (and forgetting another account's, if any).
      ensurePlaylistsLoaded();
    }
  } else if (state.cli?.available) {
    showSettings();
    toast(
      `El CLI instalado (${state.cli.version}) es anterior al mínimo (${state.cli.minimum_version}). Actualízalo desde Ajustes.`,
      "error",
      9000,
    );
  } else {
    showSettings();
    toast("Instala el CLI de O2 Cloud desde Ajustes para empezar.", "info", 9000);
  }
}

/** A field and the line that says what's wrong with it (an alert, and its
 * description: index.html): `aria-invalid` while the line says something,
 * whoever writes it. */
function linkFieldError(field: HTMLElement, error: HTMLElement) {
  const sync = () => {
    if (error.textContent?.trim()) field.setAttribute("aria-invalid", "true");
    else field.removeAttribute("aria-invalid");
  };
  new MutationObserver(sync).observe(error, { childList: true, characterData: true, subtree: true });
  sync();
}

window.addEventListener("DOMContentLoaded", () => {
  manageDialogFocus();
  linkFieldError($("#folder-name"), $("#folder-error"));
  linkFieldError($("#rename-name"), $("#rename-error"));
  linkFieldError($("#settings-listenbrainz-token"), $("#settings-listenbrainz-error"));
  bindLabelViews();
  void bootstrap();
});
