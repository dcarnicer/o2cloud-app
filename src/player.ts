// What the music player decides, apart from the page so it can be tested
// (`npm run test:web`): what follows a song that won't play (main.ts's
// `error` listener), what comes next and before (shuffle, repeat and «A
// continuación»), when to load the next song ahead, and what is kept
// between runs of the app (localStorage).

/**
 * - `next`: on with the next song.
 * - `stop`: it stays on this one: the only song, or nothing has played
 *   since a whole round failed.
 * - `none`: with this one, every song has failed in turn: it stops, and
 *   says that none could be played.
 */
export type AfterFailure = "next" | "stop" | "none";

/** What follows a song that failed, its link asked for again: `failed` is
 * how many have failed one after another, this one too, with none playing
 * in between; `songs`, how many the player goes through. It goes on to the
 * next one until they have all failed: one more would be one that failed
 * already, and so on without end (no network, links that don't answer). */
export function afterFailure(failed: number, songs: number): AfterFailure {
  if (failed < songs) return "next";
  return songs > 1 && failed === songs ? "none" : "stop";
}

// ---------- Repeat and shuffle ----------

/** «Repetir»: no (the list plays once and goes back to its first song,
 * paused), the whole list (round and round), or the song playing (again
 * and again when it ends; «Siguiente» still moves on). */
export type Repeat = "off" | "all" | "one";
export const REPEATS: readonly Repeat[] = ["off", "all", "one"];

/** The repeat button, pressed: no → the list → this song → no. */
export function nextRepeat(mode: Repeat): Repeat {
  return REPEATS[(REPEATS.indexOf(mode) + 1) % REPEATS.length];
}

/** `items` in a random order (Fisher–Yates). With `first`, the item at that
 * index goes first: the song playing when shuffle is turned on, or the one
 * chosen, plays first and the rest follow in a random order. */
export function shuffled<T>(items: readonly T[], first: number | null = null, random: () => number = Math.random): T[] {
  const rest = items.filter((_, index) => index !== first);
  for (let i = rest.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [rest[i], rest[j]] = [rest[j], rest[i]];
  }
  return first != null && first >= 0 && first < items.length ? [items[first], ...rest] : rest;
}

// ---------- What comes next, and before ----------

/** Where the player goes:
 * - `queue`: the first song of «A continuación» (it leaves the queue).
 * - `list`: the song at `index` of the list it goes through, playing or,
 *   with `play` false, paused at its start (the end of a list that doesn't
 *   repeat: back to its first song, as other players).
 * - `same`: the song playing, from its start.
 * - `none`: nowhere; it stays where it is. */
export type Step = { to: "queue" } | { to: "list"; index: number; play: boolean } | { to: "same" } | { to: "none" };

/** Where it goes on: when a song ends (`ended`) or with «Siguiente».
 * `index` is the list's song that played last (-1 for none yet; a song of
 * the queue may be playing after it), `length` how many the list has and
 * `queued` how many wait in «A continuación». The queue goes first, always:
 * whatever the list's order or repeat. Repeating one song only holds when it
 * ends by itself; «Siguiente» moves on. */
export function stepForward(at: { index: number; length: number; queued: number; repeat: Repeat; ended: boolean }): Step {
  if (at.ended && at.repeat === "one") return { to: "same" };
  if (at.queued > 0) return { to: "queue" };
  if (at.length <= 0) return { to: "none" };
  const next = at.index + 1;
  if (next < at.length) return { to: "list", index: Math.max(0, next), play: true };
  return { to: "list", index: 0, play: at.repeat !== "off" };
}

/** «Anterior»: past the first 3 seconds, back to the start of the song, as
 * players do; otherwise the song before it in the list. From a song of the
 * queue, the list's song that played before it. On the list's first song,
 * the last one when the list repeats, or its start. */
export function stepBack(at: { index: number; length: number; repeat: Repeat; fromQueue: boolean; elapsed: number }): Step {
  if (at.elapsed > 3) return { to: "same" };
  if (at.fromQueue) return at.index >= 0 && at.index < at.length ? { to: "list", index: at.index, play: true } : { to: "same" };
  if (at.index > 0 && at.index <= at.length) return { to: "list", index: at.index - 1, play: true };
  if (at.repeat === "all" && at.length > 1) return { to: "list", index: at.length - 1, play: true };
  return { to: "same" };
}

/** Load the next song ahead once the one playing has `lead` seconds left:
 * late enough that its signed link is fresh, soon enough that it has
 * started to arrive when this one ends. A stream of unknown length never. */
export function preloadDue(currentTime: number, duration: number, lead = 30): boolean {
  if (!Number.isFinite(duration) || duration <= 0 || !Number.isFinite(currentTime)) return false;
  return duration - currentTime <= lead;
}

// ---------- «A continuación» ----------

/** `items` with the one at `from` moved to `to` (clamped to the list). */
export function moveItem<T>(items: readonly T[], from: number, to: number): T[] {
  const list = [...items];
  if (from < 0 || from >= list.length) return list;
  const [item] = list.splice(from, 1);
  list.splice(Math.max(0, Math.min(to, list.length)), 0, item);
  return list;
}

/** The list it goes through, after the songs were asked for again (their
 * links had expired, or the app opened again): those it had, in the order
 * it had them (shuffled or not), that are still there; then those it
 * didn't have, in their own order (a song uploaded since). */
export function mergeOrder(previous: readonly number[], fresh: readonly number[]): number[] {
  const there = new Set(fresh);
  const kept = previous.filter((id, index) => there.has(id) && previous.indexOf(id) === index);
  const had = new Set(kept);
  return [...kept, ...fresh.filter((id) => !had.has(id))];
}

// ---------- What is kept between runs ----------

/** The player's settings, the same for every account: volume (0 to 1),
 * muted, shuffle and repeat. */
export interface PlayerPrefs {
  volume: number;
  muted: boolean;
  shuffle: boolean;
  repeat: Repeat;
}

export const DEFAULT_PREFS: PlayerPrefs = { volume: 1, muted: false, shuffle: false, repeat: "off" };

/** The settings kept, or the defaults for what is missing or wrong. */
export function parsePrefs(raw: string | null): PlayerPrefs {
  const saved = parseObject(raw);
  if (!saved) return { ...DEFAULT_PREFS };
  const volume = typeof saved.volume === "number" && Number.isFinite(saved.volume) ? Math.min(1, Math.max(0, saved.volume)) : DEFAULT_PREFS.volume;
  return {
    volume,
    muted: saved.muted === true,
    shuffle: saved.shuffle === true,
    repeat: REPEATS.includes(saved.repeat as Repeat) ? (saved.repeat as Repeat) : DEFAULT_PREFS.repeat,
  };
}

/** Where the songs came from (main.ts's `TrackSource`): every song, one of
 * Música's folders, albums, artists or genres, or the songs of a folder
 * view, by ID. */
export type SavedSource =
  | { kind: "all" }
  | { kind: "music-folder"; folder: string }
  | { kind: "music-album"; album: string }
  | { kind: "music-artist"; artist: string }
  | { kind: "music-genre"; genre: string }
  | { kind: "ids"; ids: number[] };

/** What was playing, and by where, for the account it was playing in:
 * opened again, the player shows it paused there. Songs by ID: their
 * links expire, and are asked for again. */
export interface SavedPlayback {
  service: string;
  phone: string | null;
  source: SavedSource;
  /** How the player names where they come from («el álbum «Mareas»»). */
  name: string;
  /** The list, in the order it went through it when shuffled; empty in
   * the source's own order (it is the source's). */
  order: number[];
  /** The list's song that played last; null for none yet. */
  last: number | null;
  /** The song playing: the list's, or one of the queue's. */
  current: number;
  fromQueue: boolean;
  /** Seconds into it. */
  time: number;
  /** «A continuación». */
  queue: number[];
}

const ids = (value: unknown): number[] | null =>
  Array.isArray(value) && value.every((id) => Number.isSafeInteger(id)) ? (value as number[]) : null;

function parseSource(value: unknown): SavedSource | null {
  if (!value || typeof value !== "object") return null;
  const source = value as Record<string, unknown>;
  if (source.kind === "all") return { kind: "all" };
  if (source.kind === "music-folder" && typeof source.folder === "string") return { kind: "music-folder", folder: source.folder };
  if (source.kind === "music-album" && typeof source.album === "string") return { kind: "music-album", album: source.album };
  if (source.kind === "music-artist" && typeof source.artist === "string") return { kind: "music-artist", artist: source.artist };
  if (source.kind === "music-genre" && typeof source.genre === "string") return { kind: "music-genre", genre: source.genre };
  const list = source.kind === "ids" ? ids(source.ids) : null;
  return list ? { kind: "ids", ids: list } : null;
}

/** What was playing, as kept; null if nothing was or it can't be read. */
export function parsePlayback(raw: string | null): SavedPlayback | null {
  const saved = parseObject(raw);
  if (!saved) return null;
  const source = parseSource(saved.source);
  const order = ids(saved.order);
  const queue = ids(saved.queue) ?? [];
  if (!source || !order || typeof saved.service !== "string" || !Number.isSafeInteger(saved.current)) return null;
  const time = typeof saved.time === "number" && Number.isFinite(saved.time) && saved.time > 0 ? saved.time : 0;
  return {
    service: saved.service,
    phone: typeof saved.phone === "string" ? saved.phone : null,
    source,
    name: typeof saved.name === "string" ? saved.name : "",
    order,
    last: Number.isSafeInteger(saved.last) ? (saved.last as number) : null,
    current: saved.current as number,
    fromQueue: saved.fromQueue === true,
    time,
    queue,
  };
}

/** Where to go back to, opened again: a song that ended (or nearly) starts
 * over, rather than at its last second. */
export function resumeAt(time: number, duration: number | null): number {
  if (!Number.isFinite(time) || time < 0) return 0;
  if (duration != null && Number.isFinite(duration) && duration > 0 && time >= duration - 2) return 0;
  return time;
}

function parseObject(raw: string | null): Record<string, unknown> | null {
  if (!raw) return null;
  try {
    const value: unknown = JSON.parse(raw);
    return value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : null;
  } catch {
    return null;
  }
}

// ---------- Space ----------

/** Whether Space plays and pauses the music, by what Space would do in the
 * list otherwise (`list-keys.ts`'s `listSpace`): only where it would do
 * nothing of its own (no control focused, no file to preview), with a song
 * in the player, and nothing over the window (a dialog, the viewer, the
 * slideshow, a menu). Held down, it doesn't toggle again and again. */
export function spaceToggles(at: { listAction: "own" | "preview" | "nothing"; target: "control" | "list" | "other"; song: boolean; covered: boolean; repeat: boolean }): boolean {
  if (!at.song || at.covered || at.repeat) return false;
  if (at.target === "control") return false;
  return at.listAction !== "preview";
}
