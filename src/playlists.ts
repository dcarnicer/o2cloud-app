// Listas de reproducción propias: guardadas en el equipo (`localStorage`,
// una por cuenta y servicio), con exportación e importación M3U/M3U8.
// Lo que decide está aquí, separado de la página, para probarlo con
// `npm run test:web`.

/** Una canción de la lista: su ID en O2 y lo que hace falta para mostrarla y
 * para exportarla a M3U sin volver a pedir las etiquetas. */
export interface PlaylistTrack {
  id: number;
  name: string;
  path: string | null;
  title: string | null;
  artist: string | null;
  album: string | null;
  duration: number | null;
}

export interface Playlist {
  id: string;
  name: string;
  createdAt: number;
  updatedAt: number;
  tracks: PlaylistTrack[];
}

export interface PlaylistAccount {
  service: string;
  phone: string | null;
}

export interface PlaylistStore {
  version: 1;
  account: PlaylistAccount;
  playlists: Playlist[];
}

/** Where the lists live: local to this computer, not in O2. */
export const PLAYLISTS_STORAGE = "o2cloud.playlists";
export const PLAYLIST_NAME_MAX = 80;

const MAX_JSON = 2 * 1024 * 1024;

function cleanText(value: unknown): string {
  return typeof value === "string" ? value.replace(/[\r\n\t]+/g, " ").trim() : "";
}

function optionalText(value: unknown): string | null {
  const text = cleanText(value);
  return text ? text : null;
}

function optionalNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function validId(value: unknown): number | null {
  return Number.isSafeInteger(value) && (value as number) > 0 ? (value as number) : null;
}

export function playlistTrackFromTrack(track: {
  id: number;
  name: string;
  path?: string | null;
  title?: string | null;
  artist?: string | null;
  album?: string | null;
  duration?: number | null;
}): PlaylistTrack {
  return {
    id: track.id,
    name: cleanText(track.name),
    path: optionalText(track.path ?? null),
    title: optionalText(track.title ?? null),
    artist: optionalText(track.artist ?? null),
    album: optionalText(track.album ?? null),
    duration: optionalNumber(track.duration ?? null),
  };
}

export function playlistTrackTitle(track: Pick<PlaylistTrack, "title" | "name">): string {
  return track.title || track.name.replace(/\.[^.]+$/, "") || track.name || "Canción";
}

function parseTrack(value: unknown): PlaylistTrack | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const id = validId(raw.id);
  const name = cleanText(raw.name);
  if (id == null || !name) return null;
  return {
    id,
    name,
    path: optionalText(raw.path),
    title: optionalText(raw.title),
    artist: optionalText(raw.artist),
    album: optionalText(raw.album),
    duration: optionalNumber(raw.duration),
  };
}

function parsePlaylist(value: unknown): Playlist | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const id = cleanText(raw.id);
  const name = cleanText(raw.name);
  if (!id || !name) return null;
  const tracks = Array.isArray(raw.tracks)
    ? raw.tracks.map(parseTrack).filter((track): track is PlaylistTrack => track !== null)
    : [];
  const createdAt = optionalNumber(raw.createdAt) ?? 0;
  const updatedAt = optionalNumber(raw.updatedAt) ?? createdAt;
  return { id, name, createdAt, updatedAt, tracks };
}

/** Read what was saved for `account`; null when nothing valid was saved.
 * A store from another account is not returned: its lists don't leak into
 * another session. */
export function parsePlaylistStore(raw: string | null, account?: PlaylistAccount): PlaylistStore | null {
  if (!raw || raw.length > MAX_JSON) return null;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const stored = value as Record<string, unknown>;
  if (stored.version !== 1) return null;
  const storedAccount = stored.account;
  if (!storedAccount || typeof storedAccount !== "object") return null;
  const accountRaw = storedAccount as Record<string, unknown>;
  const service = cleanText(accountRaw.service);
  if (!service) return null;
  const phone = accountRaw.phone == null ? null : cleanText(accountRaw.phone) || null;
  if (account && (account.service !== service || account.phone !== phone)) return null;
  const playlists = Array.isArray(stored.playlists)
    ? stored.playlists.map(parsePlaylist).filter((playlist): playlist is Playlist => playlist !== null)
    : [];
  return { version: 1, account: { service, phone }, playlists };
}

export function serializePlaylistStore(playlists: readonly Playlist[], account: PlaylistAccount): string {
  const store: PlaylistStore = {
    version: 1,
    account: { service: account.service, phone: account.phone },
    playlists: playlists.map((playlist) => ({
      ...playlist,
      tracks: playlist.tracks.map((track) => ({ ...track })),
    })),
  };
  return JSON.stringify(store);
}

// ---------- Names ----------

export function playlistNameError(name: string, playlists: readonly Playlist[], ignoreId: string | null = null): string | null {
  const trimmed = name.trim();
  if (!trimmed) return "Escribe un nombre.";
  if (trimmed.includes("/")) return "El nombre no puede llevar «/».";
  if (trimmed.length > PLAYLIST_NAME_MAX) return `El nombre no puede pasar de ${PLAYLIST_NAME_MAX} caracteres.`;
  const lower = trimmed.toLocaleLowerCase("es");
  if (playlists.some((playlist) => playlist.id !== ignoreId && playlist.name.toLocaleLowerCase("es") === lower)) {
    return "Ya hay una lista con ese nombre.";
  }
  return null;
}

/** The first free name from `wanted`: «Lista», «Lista (2)», «Lista (3)»… */
export function uniquePlaylistName(playlists: readonly Playlist[], wanted: string): string {
  const base = (wanted.trim() || "Lista importada").slice(0, PLAYLIST_NAME_MAX);
  const taken = new Set(playlists.map((playlist) => playlist.name.toLocaleLowerCase("es")));
  if (!taken.has(base.toLocaleLowerCase("es"))) return base;
  for (let n = 2; ; n++) {
    const suffix = ` (${n})`;
    const candidate = `${base.slice(0, PLAYLIST_NAME_MAX - suffix.length)}${suffix}`;
    if (!taken.has(candidate.toLocaleLowerCase("es"))) return candidate;
  }
}

// ---------- Changes (new arrays, no mutation) ----------

export function newPlaylistId(playlists: readonly Playlist[]): string {
  const taken = new Set(playlists.map((playlist) => playlist.id));
  for (;;) {
    const id = `pl-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
    if (!taken.has(id)) return id;
  }
}

export function createPlaylist(
  playlists: readonly Playlist[],
  name: string,
  options: { id?: string; now?: number } = {},
): { playlists: Playlist[]; playlist: Playlist } {
  const now = options.now ?? Date.now();
  const playlist: Playlist = {
    id: options.id ?? newPlaylistId(playlists),
    name: name.trim(),
    createdAt: now,
    updatedAt: now,
    tracks: [],
  };
  return { playlists: [...playlists, playlist], playlist };
}

export function renamePlaylist(
  playlists: readonly Playlist[],
  id: string,
  name: string,
  now = Date.now(),
): Playlist[] {
  return playlists.map((playlist) =>
    playlist.id === id ? { ...playlist, name: name.trim(), updatedAt: now } : playlist,
  );
}

export function deletePlaylist(playlists: readonly Playlist[], id: string): Playlist[] {
  return playlists.filter((playlist) => playlist.id !== id);
}

export function addTracksToPlaylist(
  playlists: readonly Playlist[],
  id: string,
  tracks: readonly PlaylistTrack[],
  now = Date.now(),
): Playlist[] {
  if (!tracks.length) return [...playlists];
  return playlists.map((playlist) => {
    if (playlist.id !== id) return playlist;
    const have = new Set(playlist.tracks.map((track) => track.id));
    const fresh: PlaylistTrack[] = [];
    for (const track of tracks) {
      if (have.has(track.id)) continue;
      have.add(track.id);
      fresh.push({ ...track });
    }
    if (!fresh.length) return playlist;
    return { ...playlist, tracks: [...playlist.tracks, ...fresh], updatedAt: now };
  });
}

export function removePlaylistTrack(
  playlists: readonly Playlist[],
  id: string,
  index: number,
  now = Date.now(),
): Playlist[] {
  return playlists.map((playlist) => {
    if (playlist.id !== id || index < 0 || index >= playlist.tracks.length) return playlist;
    return {
      ...playlist,
      tracks: playlist.tracks.filter((_, at) => at !== index),
      updatedAt: now,
    };
  });
}

export function movePlaylistTrack(
  playlists: readonly Playlist[],
  id: string,
  from: number,
  to: number,
  now = Date.now(),
): Playlist[] {
  return playlists.map((playlist) => {
    if (playlist.id !== id) return playlist;
    const tracks = [...playlist.tracks];
    if (from < 0 || from >= tracks.length) return playlist;
    const [item] = tracks.splice(from, 1);
    const target = Math.max(0, Math.min(to, tracks.length));
    tracks.splice(target, 0, item);
    return { ...playlist, tracks, updatedAt: now };
  });
}

// ---------- M3U / M3U8 ----------

export interface M3uEntry {
  path: string;
  duration: number | null;
  title: string | null;
  id: number | null;
}

export interface M3uParse {
  entries: M3uEntry[];
  /** Lines that looked like an entry but couldn't be read (for example a
   * path with control characters), plus dangling metadata after the last
   * entry. Comments and blank lines are not counted. */
  ignored: number;
}

function parseExtinf(line: string): { duration: number | null; title: string | null } {
  const rest = line.slice(line.indexOf(":") + 1);
  const comma = rest.indexOf(",");
  const durationText = (comma >= 0 ? rest.slice(0, comma) : rest).trim();
  const title = comma >= 0 ? cleanText(rest.slice(comma + 1)) : "";
  const value = Number(durationText);
  const duration = durationText !== "" && Number.isFinite(value) && value >= 0 ? value : null;
  return { duration, title: title || null };
}

/** Parse M3U/M3U8 text: `#EXTINF:<seconds>,<title>`, our own `#CUMULO-ID:<id>`
 * (written before each O2 path), other comments, and one path per line.
 * Handles UTF-8 BOM and CRLF/LF/CR line endings. */
export function parseM3u(text: string): M3uParse {
  const lines = text.replace(/^\uFEFF/, "").split(/\r\n|\n|\r/);
  const entries: M3uEntry[] = [];
  let ignored = 0;
  let pendingDuration: number | null = null;
  let pendingTitle: string | null = null;
  let pendingId: number | null = null;
  let pendingMeta = false;
  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line) continue;
    if (line.startsWith("#")) {
      if (/^#EXTINF:/i.test(line)) {
        const info = parseExtinf(line);
        pendingDuration = info.duration;
        pendingTitle = info.title;
        pendingMeta = true;
      } else if (/^#CUMULO-ID:/i.test(line)) {
        const value = Number(line.slice(line.indexOf(":") + 1).trim());
        pendingId = Number.isSafeInteger(value) && value > 0 ? value : null;
        pendingMeta = true;
      }
      // Any other # line (including #EXTM3U) is a comment or a tag we don't use.
      continue;
    }
    if (/[\u0000-\u001F\u007F]/.test(line)) {
      ignored += 1;
      pendingDuration = null;
      pendingTitle = null;
      pendingId = null;
      pendingMeta = false;
      continue;
    }
    entries.push({
      path: line,
      duration: pendingDuration,
      title: pendingTitle,
      id: pendingId,
    });
    pendingDuration = null;
    pendingTitle = null;
    pendingId = null;
    pendingMeta = false;
  }
  if (pendingMeta) ignored += 1;
  return { entries, ignored };
}

function m3uPath(track: PlaylistTrack): string {
  const raw = cleanText(track.path ?? "") || `/${cleanText(track.name)}`;
  const slashed = raw.replace(/\\/g, "/");
  return slashed.startsWith("/") ? slashed : `/${slashed}`;
}

function oneLine(value: string): string {
  return value.replace(/[\r\n]+/g, " ").trim();
}

/** Export a playlist as M3U8: `#EXTINF` with its duration, artist and title;
 * `#CUMULO-ID` with the O2 file ID (so it imports back even if the file
 * moved); and its O2 path, which other players can read or match by name. */
export function toM3u(playlist: Pick<Playlist, "tracks">): string {
  const lines = ["#EXTM3U"];
  for (const track of playlist.tracks) {
    const title = playlistTrackTitle(track);
    const display = track.artist ? `${track.artist} - ${title}` : title;
    const seconds =
      track.duration != null && Number.isFinite(track.duration) && track.duration >= 0
        ? Math.round(track.duration)
        : -1;
    lines.push(`#EXTINF:${seconds},${oneLine(display)}`);
    lines.push(`#CUMULO-ID:${track.id}`);
    lines.push(oneLine(m3uPath(track)));
  }
  return `${lines.join("\n")}\n`;
}

export interface M3uTrack {
  id: number;
  name: string;
  path: string | null;
  title: string | null;
  artist: string | null;
  album: string | null;
  duration: number | null;
}

export interface M3uResolution {
  tracks: PlaylistTrack[];
  /** Entries that matched no song of the account (their original lines). */
  unmatched: string[];
}

function normalizePath(path: string): string {
  let value = path.trim().replace(/\\/g, "/");
  if (/^file:\/\//i.test(value)) {
    value = value.replace(/^file:\/\//i, "");
    try {
      value = decodeURIComponent(value);
    } catch {
      // Keep the raw text.
    }
  }
  try {
    value = decodeURIComponent(value);
  } catch {
    // Not percent-encoded: use as it is.
  }
  value = value.replace(/\/+/g, "/");
  return value.toLocaleLowerCase("es");
}

function baseName(path: string): string {
  const normalized = normalizePath(path);
  const at = normalized.lastIndexOf("/");
  return at >= 0 ? normalized.slice(at + 1) : normalized;
}

function trackPath(track: M3uTrack): string {
  const raw = (track.path ?? "").trim() || `/${track.name}`;
  const slashed = raw.replace(/\\/g, "/");
  return slashed.startsWith("/") ? slashed : `/${slashed}`;
}

/** Match imported entries to the account's songs: first by O2 ID
 * (`#CUMULO-ID`), then by full O2 path (or its basename, which also lets
 * an M3U exported from another computer find its songs), exact path before
 * case-insensitive, and only when the basename is unique in the account. */
export function resolveM3u(entries: readonly M3uEntry[], tracks: readonly M3uTrack[]): M3uResolution {
  const byId = new Map<number, M3uTrack>();
  const byPath = new Map<string, M3uTrack>();
  const byBase = new Map<string, M3uTrack[]>();
  for (const track of tracks) {
    byId.set(track.id, track);
    const path = normalizePath(trackPath(track));
    if (!byPath.has(path)) byPath.set(path, track);
    const base = baseName(trackPath(track));
    const list = byBase.get(base) ?? [];
    list.push(track);
    byBase.set(base, list);
  }
  const resolved: PlaylistTrack[] = [];
  const unmatched: string[] = [];
  for (const entry of entries) {
    let found: M3uTrack | undefined;
    if (entry.id != null) found = byId.get(entry.id);
    if (!found) {
      const path = normalizePath(entry.path);
      found = byPath.get(path);
      if (!found) {
        const base = baseName(entry.path);
        const candidates = byBase.get(base) ?? [];
        if (candidates.length === 1) found = candidates[0];
      }
    }
    if (found) resolved.push(playlistTrackFromTrack(found));
    else unmatched.push(entry.path);
  }
  return { tracks: resolved, unmatched };
}

/** Name for a playlist imported from `path`: its file name without
 * `.m3u`/`.m3u8`. */
export function playlistNameFromPath(path: string): string {
  const clean = path.trim().replace(/\\/g, "/").replace(/\/+$/, "");
  const base = clean.slice(clean.lastIndexOf("/") + 1);
  let name = base;
  try {
    name = decodeURIComponent(base);
  } catch {
    // Keep the base as it is.
  }
  name = name.replace(/\.(m3u8?|M3U8?)$/, "").trim();
  return (name || "Lista importada").slice(0, PLAYLIST_NAME_MAX);
}
