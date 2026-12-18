// The player's Winamp view: Webamp (a reimplementation of Winamp 2.9 in
// HTML5, MIT licence, https://github.com/captbaritone/webamp) floating over
// the app, with its main window, equalizer and playlist, and classic `.wsz`
// skins. Cúmulo's own player stays in charge: Webamp is a face for it.
//
// - Its media is `CumuloMedia`, not Webamp's: play, pause, seek, volume and
//   the song chosen in its playlist go to Cúmulo's player (main.ts), which
//   keeps doing shuffle, repeat, «A continuación», loading ahead, ListenBrainz
//   and restoring what played.
// - What the player does comes back (`WinampView.sync`): the playlist shows
//   the list in the order it plays, with «A continuación» after the song
//   playing; the song, its time, its real bitrate and sampling rate, shuffle,
//   repeat and volume follow.
// - Previous, next and eject are taken before Webamp sees them (the player
//   decides what comes next), and editing Webamp's playlist (removing,
//   sorting, adding files) is refused: the lists are edited in Cúmulo.
// - The equalizer, balance and spectrum work on the real audio: the songs go
//   through `AudioGraph` (Web Audio), which needs them with CORS headers, so
//   in this view they come through the app (`cumulo-media://`,
//   media_proxy.rs).
//
// Webamp's `__customMediaClass` and `__customMiddlewares` options are
// private: the package is pinned to an exact version (package.json).

import type { TrackQuality } from "./audio-quality";
import type { Repeat } from "./player";

// ---------- The playlist ----------

/** The song data Webamp's playlist shows. */
export interface SlotSong {
  id: number;
  title: string;
  artist: string | null;
  album: string | null;
  duration: number | null;
}

/** A row of Webamp's playlist: a key that says where it comes from (a song
 * of the list at its position, one of «A continuación», or the one of «A
 * continuación» playing now) and its song. */
export interface Slot<T> {
  key: string;
  track: T;
}

/** What Webamp's playlist shows, in the order it plays: the list up to the
 * song that played last of it, the song of «A continuación» playing (if one
 * is), the rest of «A continuación», and the rest of the list. */
export function playlistSlots<T extends { id: number }>(input: {
  list: readonly T[];
  index: number;
  current: T | null;
  fromQueue: boolean;
  queue: readonly { key: number; track: T }[];
}): Slot<T>[] {
  const { list, index, current, fromQueue, queue } = input;
  const listSlot = (track: T, i: number): Slot<T> => ({ key: `l${i}-${track.id}`, track });
  const played = list.slice(0, index + 1).map(listSlot);
  const playing = fromQueue && current ? [{ key: `c-${current.id}`, track: current }] : [];
  const queued = queue.map((item) => ({ key: `q${item.key}`, track: item.track }));
  const rest = list.slice(index + 1).map((track, i) => listSlot(track, index + 1 + i));
  return [...played, ...playing, ...queued, ...rest];
}

/** The key of the row playing (see `playlistSlots`), or null. */
export function currentSlotKey<T extends { id: number }>(input: {
  list: readonly T[];
  index: number;
  current: T | null;
  fromQueue: boolean;
}): string | null {
  const { list, index, current, fromQueue } = input;
  if (!current) return null;
  if (fromQueue) return `c-${current.id}`;
  return list[index]?.id === current.id ? `l${index}-${current.id}` : null;
}

/** The fewest rows to remove and insert to turn `from` into `to`, keeping
 * what both start and end with: a song that ends moves «A continuación»
 * one row down, not the whole list. */
export function playlistEdit(from: readonly string[], to: readonly string[]): { at: number; remove: number; insert: string[] } {
  let start = 0;
  while (start < from.length && start < to.length && from[start] === to[start]) start += 1;
  let end = 0;
  while (
    end < from.length - start &&
    end < to.length - start &&
    from[from.length - 1 - end] === to[to.length - 1 - end]
  ) {
    end += 1;
  }
  return { at: start, remove: from.length - start - end, insert: to.slice(start, to.length - end) };
}

/** The URL a row has in Webamp (never fetched: `CumuloMedia` reads it). */
const SLOT_SCHEME = "cumulo-slot:";

export function slotUrl(key: string): string {
  return `${SLOT_SCHEME}${encodeURIComponent(key)}`;
}

export function slotKeyOf(url: string): string | null {
  if (!url.startsWith(SLOT_SCHEME)) return null;
  try {
    return decodeURIComponent(url.slice(SLOT_SCHEME.length)) || null;
  } catch {
    return null;
  }
}

/** What Webamp's main window shows of the file (kbps, kHz, mono/stereo),
 * from what its headers said; null for what isn't known (left blank). */
export function webampQuality(quality: TrackQuality | null): {
  bitrate: number | null;
  sampleRate: number | null;
  numberOfChannels: number | null;
} {
  return {
    bitrate: quality?.bitrate_kbps ? Math.round(quality.bitrate_kbps * 1000) : null,
    sampleRate: quality?.sample_rate ?? null,
    numberOfChannels: quality?.channels ?? null,
  };
}

// ---------- The equalizer and what is kept ----------

/** Winamp's ten bands (Hz). */
export const EQ_BANDS = [60, 170, 310, 600, 1000, 3000, 6000, 12000, 14000, 16000] as const;

/** A slider of Webamp's equalizer (0–100, 50 flat) in decibels (−12 to +12). */
export function sliderDb(value: number): number {
  const v = Number.isFinite(value) ? Math.min(100, Math.max(0, value)) : 50;
  return (v / 100) * 24 - 12;
}

/** What the Winamp view keeps between runs: the equalizer, balance and
 * double size. */
export interface WinampPrefs {
  eqOn: boolean;
  preamp: number;
  bands: number[];
  balance: number;
  doubled: boolean;
}

export const DEFAULT_WINAMP_PREFS: WinampPrefs = {
  eqOn: true,
  preamp: 50,
  bands: EQ_BANDS.map(() => 50),
  balance: 0,
  doubled: false,
};

function inRange(value: unknown, min: number, max: number, fallback: number): number {
  return typeof value === "number" && Number.isFinite(value) ? Math.min(max, Math.max(min, Math.round(value))) : fallback;
}

/** The saved settings, read defensively: anything missing or wrong is the
 * default. */
export function parseWinampPrefs(raw: string | null): WinampPrefs {
  let value: Record<string, unknown> = {};
  try {
    const parsed: unknown = raw ? JSON.parse(raw) : null;
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) value = parsed as Record<string, unknown>;
  } catch {
    // Default settings.
  }
  const bands = Array.isArray(value.bands) ? value.bands : [];
  return {
    eqOn: typeof value.eqOn === "boolean" ? value.eqOn : DEFAULT_WINAMP_PREFS.eqOn,
    preamp: inRange(value.preamp, 0, 100, 50),
    bands: EQ_BANDS.map((_, i) => inRange(bands[i], 0, 100, 50)),
    balance: inRange(value.balance, -100, 100, 0),
    doubled: typeof value.doubled === "boolean" ? value.doubled : false,
  };
}

// ---------- The audio, through Web Audio ----------

/** Both audio elements of the player into one Web Audio graph: preamp and
 * the ten bands (as Webamp's own: low shelf, peaking, high shelf), balance,
 * the analyser for the spectrum, and the volume. Once an element is in it,
 * it stays (Web Audio can't take it out): its songs must come with CORS
 * headers from then on. Outside the Winamp view it is flat (`setShaped`). */
export class AudioGraph {
  readonly context: AudioContext;
  readonly analyser: AnalyserNode;
  private readonly input: GainNode;
  private readonly preamp: GainNode;
  private readonly bands: BiquadFilterNode[];
  private readonly balance: StereoPannerNode;
  private readonly master: GainNode;
  private readonly attached = new WeakSet<HTMLMediaElement>();
  private prefs: WinampPrefs = { ...DEFAULT_WINAMP_PREFS, bands: [...DEFAULT_WINAMP_PREFS.bands] };
  private shaped = false;

  constructor() {
    const context = new AudioContext();
    this.context = context;
    this.input = context.createGain();
    this.preamp = context.createGain();
    this.bands = EQ_BANDS.map((frequency, i) => {
      const filter = context.createBiquadFilter();
      filter.type = i === 0 ? "lowshelf" : i === EQ_BANDS.length - 1 ? "highshelf" : "peaking";
      filter.frequency.value = frequency;
      filter.gain.value = 0;
      return filter;
    });
    this.balance = context.createStereoPanner();
    this.analyser = context.createAnalyser();
    this.analyser.fftSize = 2048;
    this.analyser.smoothingTimeConstant = 0;
    this.master = context.createGain();
    let node: AudioNode = this.preamp;
    for (const filter of this.bands) {
      node.connect(filter);
      node = filter;
    }
    node.connect(this.balance);
    this.balance.connect(this.analyser);
    this.balance.connect(this.master);
    this.master.connect(context.destination);
    this.route();
  }

  /** Whether `element` already plays through the graph. */
  has(element: HTMLMediaElement): boolean {
    return this.attached.has(element);
  }

  /** `element`'s sound through the graph from now on. */
  attach(element: HTMLMediaElement) {
    if (this.attached.has(element)) return;
    this.context.createMediaElementSource(element).connect(this.input);
    this.attached.add(element);
  }

  /** The context running (it may start suspended, or be suspended by the
   * system). */
  resume() {
    if (this.context.state !== "running") void this.context.resume().catch(() => {});
  }

  /** 0 to 1. */
  setVolume(volume: number) {
    this.master.gain.value = Math.min(1, Math.max(0, volume));
  }

  /** The Winamp view's settings in the sound (`true`), or flat. */
  setShaped(shaped: boolean) {
    this.shaped = shaped;
    this.apply();
  }

  setPrefs(prefs: WinampPrefs) {
    this.prefs = { ...prefs, bands: [...prefs.bands] };
    this.apply();
  }

  private apply() {
    const { eqOn, preamp, bands, balance } = this.prefs;
    const shaped = this.shaped;
    this.preamp.gain.value = shaped ? Math.pow(10, sliderDb(preamp) / 20) : 1;
    this.bands.forEach((filter, i) => {
      filter.gain.value = shaped ? sliderDb(bands[i] ?? 50) : 0;
    });
    this.balance.pan.value = shaped ? Math.min(1, Math.max(-1, balance / 100)) : 0;
    this.route(shaped && eqOn);
  }

  /** Through the equalizer, or around it (off, or outside the view). */
  private route(eq = false) {
    this.input.disconnect();
    this.input.connect(eq ? this.preamp : this.balance);
  }
}

// ---------- The view ----------

/** What the view needs of Cúmulo's player (main.ts). */
export interface WinampEngine {
  /** The element playing (they swap: the other loads the next song). */
  audio(): HTMLAudioElement;
  slots(): Slot<SlotSong>[];
  currentKey(): string | null;
  playing(): boolean;
  quality(): TrackQuality | null;
  /** 0 to 100, as the volume slider shows it. */
  volume(): number;
  shuffle(): boolean;
  repeat(): Repeat;
  play(): void;
  pause(): void;
  /** Winamp's stop: paused, back at the start of the song. */
  stop(): void;
  next(): void;
  previous(): void;
  /** The row `key` of the playlist (double click), playing or not. */
  playKey(key: string, play: boolean): void;
  seek(seconds: number): void;
  setVolume(percent: number): void;
  toggleShuffle(): void;
  cycleRepeat(): void;
  /** Eject, «Load list» and «Save list»: Cúmulo's playlists. */
  openLists(): void;
  /** Close or minimize: back to the normal player (the music goes on). */
  leave(): void;
  /** Something to say (editing the playlist here, say). */
  notify(message: string): void;
  /** The settings changed (to keep them). */
  savePrefs(prefs: WinampPrefs): void;
}

// The parts of Webamp used here (its types pull in React's).
interface WebampAction {
  type: string;
  [key: string]: unknown;
}
interface WebampState {
  playlist: { currentTrack: number | null; trackOrder: number[] };
  media: { status: string; shuffle: boolean; repeat: boolean; volume: number; balance: number };
  equalizer: { on: boolean; sliders: Record<string, number> };
  display: { doubled: boolean };
}
interface WebampStore {
  dispatch(action: WebampAction): unknown;
  getState(): WebampState;
}
interface WebampInstance {
  store: WebampStore;
  renderWhenReady(node: HTMLElement): Promise<void>;
  setSkinFromUrl(url: string): void;
  skinIsLoaded(): Promise<void>;
  onWillClose(cb: (cancel: () => void) => void): () => void;
  onMinimize(cb: () => void): () => void;
}
interface WebampConstructor {
  new (options: Record<string, unknown>): WebampInstance;
  browserIsSupported(): boolean;
}

/** Webamp's windows over the app: above the lists and the Actividad panel,
 * under menus (400), the viewer (500) and dialogs (600). */
const WEBAMP_Z_INDEX = 300;
/** Row IDs of our own, far from those Webamp would give. */
const FIRST_ROW_ID = 1_000_000;

/** Webamp's actions that would change its playlist behind the player's
 * back: refused (see `WinampView.guard`). */
const LIST_EDITS = new Set([
  "ADD_TRACK_FROM_URL",
  "REMOVE_TRACKS",
  "REMOVE_ALL_TRACKS",
  "REVERSE_LIST",
  "RANDOMIZE_LIST",
  "SET_TRACK_ORDER",
  "DRAG_SELECTED",
]);
/** Webamp's actions that change what is kept. */
const PREF_ACTIONS = new Set(["SET_BAND_VALUE", "SET_EQ_ON", "SET_EQ_OFF", "SET_BALANCE", "TOGGLE_DOUBLESIZE_MODE"]);

type Listener = () => void;

export class WinampView {
  private webamp: WebampInstance | null = null;
  private creating: Promise<void> | null = null;
  /** True while the view itself dispatches to Webamp: its media then does
   * nothing (the player already is as Webamp is told). */
  private syncing = false;
  private syncQueued = false;
  private open = false;
  /** The rows in Webamp's playlist: keys and Webamp IDs, in order. */
  private keys: string[] = [];
  private ids: number[] = [];
  private nextId = FIRST_ROW_ID;
  private shownTags = "";
  private editHinted = false;
  private readonly listeners = new Map<string, Listener[]>();
  private prefs: WinampPrefs;
  private readonly engine: WinampEngine;
  private readonly graph: AudioGraph;

  constructor(engine: WinampEngine, graph: AudioGraph, prefs: WinampPrefs) {
    this.engine = engine;
    this.graph = graph;
    this.prefs = prefs;
    graph.setPrefs(prefs);
  }

  /** Whether Webamp's windows show. */
  get shown(): boolean {
    return this.open;
  }

  /** Show Webamp's windows (created the first time, over `anchor`; with the
   * skin at `skinUrl`, or Webamp's own). */
  async show(anchor: HTMLElement, skinUrl: string | null) {
    this.open = true;
    this.graph.setShaped(true);
    if (!this.webamp) {
      this.creating ??= this.create(anchor, skinUrl);
      await this.creating;
    } else {
      this.quietly(() => this.webamp?.store.dispatch({ type: "OPEN_WINAMP" }));
    }
    this.syncNow();
  }

  /** Hide them (the music goes on, flat). */
  hide() {
    this.open = false;
    this.graph.setShaped(false);
    if (this.webamp) this.quietly(() => this.webamp?.store.dispatch({ type: "CLOSE_WINAMP" }));
  }

  /** Another skin (a blob URL), or Webamp's own (`null`). */
  setSkin(url: string | null) {
    if (!this.webamp) return;
    if (url) this.webamp.setSkinFromUrl(url);
    else this.quietly(() => this.webamp?.store.dispatch({ type: "LOAD_DEFAULT_SKIN" }));
  }

  /** Double size on or off. */
  toggleDoubled() {
    this.webamp?.store.dispatch({ type: "TOGGLE_DOUBLESIZE_MODE" });
  }

  get doubled(): boolean {
    return this.prefs.doubled;
  }

  /** What the player does, into Webamp (once, after the current task: the
   * player changes several things in a row). */
  sync() {
    if (!this.webamp || this.syncQueued) return;
    this.syncQueued = true;
    queueMicrotask(() => {
      this.syncQueued = false;
      this.syncNow();
    });
  }

  /** An event of the element playing, for Webamp's media (`timeupdate`,
   * `playing`, `waiting`, `stopWaiting`). */
  emit(event: string) {
    for (const listener of this.listeners.get(event) ?? []) listener();
  }

  private quietly(work: () => void) {
    const was = this.syncing;
    this.syncing = true;
    try {
      work();
    } finally {
      this.syncing = was;
    }
  }

  private async create(anchor: HTMLElement, skinUrl: string | null) {
    const { default: Webamp } = (await import("webamp")) as unknown as { default: WebampConstructor };
    if (!Webamp.browserIsSupported()) throw new Error("Este sistema no puede mostrar la vista Winamp.");
    const view = this;
    const engine = this.engine;
    const graph = this.graph;
    /** Webamp's media: Cúmulo's player. */
    class CumuloMedia {
      on(event: string, callback: Listener) {
        const list = view.listeners.get(event) ?? [];
        list.push(callback);
        view.listeners.set(event, list);
      }
      setVolume(volume: number) {
        if (!view.syncing) engine.setVolume(volume);
      }
      setBalance(balance: number) {
        view.prefs.balance = balance;
        graph.setPrefs(view.prefs);
      }
      setPreamp(value: number) {
        view.prefs.preamp = value;
        graph.setPrefs(view.prefs);
      }
      setEqBand(band: number, value: number) {
        const i = EQ_BANDS.indexOf(band as (typeof EQ_BANDS)[number]);
        if (i < 0) return;
        view.prefs.bands[i] = value;
        graph.setPrefs(view.prefs);
      }
      disableEq() {
        view.prefs.eqOn = false;
        graph.setPrefs(view.prefs);
      }
      enableEq() {
        view.prefs.eqOn = true;
        graph.setPrefs(view.prefs);
      }
      timeElapsed(): number {
        return engine.audio().currentTime || 0;
      }
      duration(): number {
        const duration = engine.audio().duration;
        return Number.isFinite(duration) ? duration : 0;
      }
      async play() {
        if (view.syncing) return;
        graph.resume();
        engine.play();
      }
      pause() {
        if (!view.syncing) engine.pause();
      }
      stop() {
        if (!view.syncing) engine.stop();
      }
      seekToPercentComplete(percent: number) {
        const duration = this.duration();
        if (duration > 0) engine.seek((duration * percent) / 100);
      }
      async loadFromUrl(url: string, autoPlay: boolean) {
        if (view.syncing) return;
        const key = slotKeyOf(url);
        if (!key) return;
        graph.resume();
        engine.playKey(key, autoPlay);
      }
      getAnalyser(): AnalyserNode {
        return graph.analyser;
      }
      dispose() {}
    }
    const guard = () => (next: (action: WebampAction) => unknown) => (action: WebampAction) => {
      if (view.syncing) return next(action);
      if (LIST_EDITS.has(action.type)) {
        if (!view.editHinted) {
          view.editHinted = true;
          engine.notify("Esta lista es la del reproductor: añade, quita y ordena canciones desde Cúmulo.");
        }
        return undefined;
      }
      if (action.type === "TOGGLE_SHUFFLE") {
        engine.toggleShuffle();
        return undefined;
      }
      if (action.type === "TOGGLE_REPEAT") {
        engine.cycleRepeat();
        return undefined;
      }
      const result = next(action);
      if (PREF_ACTIONS.has(action.type)) view.keepPrefs();
      return result;
    };
    const { doubled } = this.prefs;
    let webamp!: WebampInstance;
    this.quietly(() => {
      webamp = new Webamp({
        ...(skinUrl ? { initialSkin: { url: skinUrl } } : {}),
        // Stacked, as Winamp's: main window, equalizer, playlist.
        windowLayout: {
          main: { position: { top: 0, left: 0 } },
          equalizer: { position: { top: 116, left: 0 } },
          playlist: { position: { top: 232, left: 0 }, size: { extraHeight: 2, extraWidth: 0 } },
        },
        enableDoubleSizeMode: doubled,
        enableHotkeys: false,
        enableMediaSession: false,
        zIndex: WEBAMP_Z_INDEX,
        handleTrackDropEvent: () => null,
        handleAddUrlEvent: () => {
          engine.notify("Añade canciones desde Cúmulo: su menú (clic derecho) las pone en «A continuación» o en una lista.");
          return null;
        },
        handleLoadListEvent: () => {
          engine.openLists();
          return null;
        },
        handleSaveListEvent: () => {
          engine.openLists();
          return null;
        },
        __customMediaClass: CumuloMedia,
        __customMiddlewares: [guard],
      });
    });
    // Close (×, «Exit») and minimize: back to the normal player.
    webamp.onWillClose((cancel) => {
      if (view.syncing) return;
      cancel();
      engine.leave();
    });
    webamp.onMinimize(() => engine.leave());
    this.webamp = webamp;
    // Previous, next and eject: the player's, before Webamp sees them.
    document.addEventListener("click", (event) => this.takeButton(event), true);
    await webamp.renderWhenReady(anchor);
    this.restorePrefs();
    if (!this.open) this.quietly(() => webamp.store.dispatch({ type: "CLOSE_WINAMP" }));
  }

  private takeButton(event: MouseEvent) {
    const target = event.target instanceof Element ? event.target : null;
    const button = target?.closest(
      "#webamp #previous, #webamp #next, #webamp #eject, #webamp .playlist-previous-button, #webamp .playlist-next-button, #webamp .playlist-eject-button",
    );
    if (!button) return;
    event.stopPropagation();
    event.preventDefault();
    this.graph.resume();
    if (button.matches("#previous, .playlist-previous-button")) this.engine.previous();
    else if (button.matches("#next, .playlist-next-button")) this.engine.next();
    else this.engine.openLists();
  }

  /** The kept equalizer and balance into Webamp's sliders (and the sound). */
  private restorePrefs() {
    const store = this.webamp?.store;
    if (!store) return;
    const { eqOn, preamp, bands, balance } = this.prefs;
    store.dispatch({ type: "SET_BAND_VALUE", band: "preamp", value: preamp });
    EQ_BANDS.forEach((band, i) => store.dispatch({ type: "SET_BAND_VALUE", band, value: bands[i] }));
    store.dispatch({ type: eqOn ? "SET_EQ_ON" : "SET_EQ_OFF" });
    store.dispatch({ type: "SET_BALANCE", balance });
  }

  /** What Webamp's sliders say now, kept. */
  private keepPrefs() {
    const state = this.webamp?.store.getState();
    if (!state) return;
    const sliders = state.equalizer.sliders;
    this.prefs = {
      eqOn: state.equalizer.on,
      preamp: sliders.preamp ?? 50,
      bands: EQ_BANDS.map((band) => sliders[String(band)] ?? 50),
      balance: state.media.balance,
      doubled: state.display.doubled,
    };
    this.graph.setPrefs(this.prefs);
    this.engine.savePrefs(this.prefs);
  }

  /** Webamp as the player is: its playlist, the song, its data, playing or
   * not, shuffle, repeat and volume. */
  syncNow() {
    const webamp = this.webamp;
    if (!webamp) return;
    const store = webamp.store;
    const engine = this.engine;
    this.quietly(() => {
      // The rows, edited as little as possible.
      const slots = engine.slots();
      const keys = slots.map((slot) => slot.key);
      const edit = playlistEdit(this.keys, keys);
      if (edit.remove > 0) {
        store.dispatch({ type: "REMOVE_TRACKS", ids: this.ids.slice(edit.at, edit.at + edit.remove) });
      }
      const added = edit.insert.map((key, i) => {
        const song = slots[edit.at + i].track;
        const id = this.nextId++;
        const name = song.artist ? `${song.artist} - ${song.title}` : song.title;
        store.dispatch({ type: "ADD_TRACK_FROM_URL", url: slotUrl(key), duration: song.duration, defaultName: name, id, atIndex: edit.at + i });
        store.dispatch({ type: "SET_MEDIA_DURATION", id, duration: song.duration ?? 0 });
        store.dispatch({
          type: "SET_MEDIA_TAGS",
          id,
          title: song.title,
          artist: song.artist,
          album: song.album,
          albumArtUrl: null,
          sampleRate: null,
          bitrate: null,
          numberOfChannels: null,
        });
        return id;
      });
      if (edit.remove > 0 || added.length) {
        this.ids = [...this.ids.slice(0, edit.at), ...added, ...this.ids.slice(edit.at + edit.remove)];
        this.keys = keys;
        this.shownTags = "";
      }
      // The song: its row, its length and what its file is.
      const state = store.getState();
      const key = engine.currentKey();
      const index = key == null ? -1 : this.keys.indexOf(key);
      const id = index < 0 ? null : this.ids[index];
      const playing = engine.playing();
      if (id != null && state.playlist.currentTrack !== id) {
        store.dispatch({ type: playing ? "PLAY_TRACK" : "BUFFER_TRACK", id });
      }
      if (id != null) {
        const song = slots[index].track;
        const audio = engine.audio();
        const length = Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : (song.duration ?? 0);
        const quality = webampQuality(engine.quality());
        const tags = JSON.stringify([id, Math.round(length), quality]);
        if (tags !== this.shownTags) {
          this.shownTags = tags;
          store.dispatch({ type: "SET_MEDIA", id, length, kbps: "", khz: "", channels: quality.numberOfChannels ?? 2 });
          store.dispatch({
            type: "SET_MEDIA_TAGS",
            id,
            title: song.title,
            artist: song.artist,
            album: song.album,
            albumArtUrl: null,
            ...quality,
          });
        }
      }
      // Playing, paused or stopped; and the time.
      const status = store.getState().media.status;
      if (status !== "CLOSED") {
        if (id == null && status !== "STOPPED") store.dispatch({ type: "STOP" });
        else if (id != null && playing && status !== "PLAYING") store.dispatch({ type: "IS_PLAYING" });
        else if (id != null && !playing && status === "PLAYING") store.dispatch({ type: "PAUSE" });
      }
      store.dispatch({ type: "UPDATE_TIME_ELAPSED", elapsed: engine.audio().currentTime || 0 });
      // Shuffle, repeat (the list or this song) and volume.
      const media = store.getState().media;
      if (media.shuffle !== engine.shuffle()) store.dispatch({ type: "TOGGLE_SHUFFLE" });
      if (media.repeat !== (engine.repeat() !== "off")) store.dispatch({ type: "TOGGLE_REPEAT" });
      const volume = Math.round(engine.volume());
      if (media.volume !== volume) store.dispatch({ type: "SET_VOLUME", volume });
    });
  }
}
