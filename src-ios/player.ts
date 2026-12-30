// El reproductor: las canciones se oyen desde O2 sin descargarlas (el enlace
// firmado de cada una), con lo que decide qué viene después del escritorio
// (src/player.ts: aleatorio, repetir, qué hacer si una no suena).

import { codecName } from "../src/audio-quality.ts";
import { afterFailure, nextRepeat, parsePrefs, shuffled, stepBack, stepForward, type Repeat } from "../src/player.ts";
import { call, currentConnection, onConnection } from "./backend.ts";
import { trackTitle, type Track } from "./files.ts";
import { note } from "./log.ts";
import { ANDROID } from "./phone.ts";
import { toast } from "./sheets.ts";
import { noteSongs, songCover, wantCover, wantQuality } from "./song-info.ts";

const PREFS = "cumulo.ios.player";

export type Change = "track" | "state" | "time";

const audio = new Audio();
audio.preload = "auto";

/** La lista como se eligió, y como se recorre (barajada o no). */
let source: Track[] = [];
let queue: Track[] = [];
let index = -1;
let prefs = parsePrefs(readPrefs());
/** Cuántas han fallado seguidas, sin que ninguna sonara. */
let failed = 0;
/** Las que ya se han vuelto a pedir con un enlace nuevo. */
const retried = new Set<number>();
/** Se paró por falta de conexión, y por dónde iba: si sonaba, sigue sola al volver. */
let held: { track: Track; time: number; playing: boolean } | null = null;
const listeners = new Set<(change: Change) => void>();

function readPrefs(): string | null {
  try {
    return localStorage.getItem(PREFS);
  } catch {
    return null;
  }
}

function savePrefs() {
  try {
    localStorage.setItem(PREFS, JSON.stringify(prefs));
  } catch {
    // Vale mientras la app siga abierta.
  }
}

const emit = (change: Change) => {
  for (const listener of listeners) listener(change);
};

/** Avisa de lo que cambia: la canción, si suena, o por dónde va. Devuelve cómo dejar de oírlo. */
export function onPlayer(listener: (change: Change) => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export const player = {
  track: (): Track | null => queue[index] ?? null,
  playing: () => !audio.paused && !audio.ended,
  waiting: () => audio.readyState < 3 && !audio.paused,
  time: () => audio.currentTime || 0,
  /** Lo que dura: lo que diga el audio; hasta entonces, la etiqueta. */
  duration: () => (Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : (queue[index]?.duration ?? 0)),
  shuffle: () => prefs.shuffle,
  repeat: (): Repeat => prefs.repeat,
  /** Lo que viene después de la que suena. */
  upcoming: (): Track[] => queue.slice(index + 1),
};

function load(play: boolean) {
  const track = queue[index];
  if (!track) return;
  held = null;
  audio.src = track.url;
  audio.load();
  if (play) void audio.play().catch(() => {});
  describe(track);
  emit("track");
}

let stopCover = () => {};

/** Lo que enseñan la pantalla de bloqueo y el Centro de control: la portada,
 * cuando se tiene. */
function describe(track: Track) {
  if (!("mediaSession" in navigator)) return;
  const tell = (cover?: string | null) => {
    navigator.mediaSession.metadata = new MediaMetadata({
      title: trackTitle(track),
      artist: track.artist ?? "",
      album: track.album ?? "",
      artwork: cover ? [{ src: cover }] : [],
    });
  };
  tell(track.thumbnail);
  stopCover();
  if (!track.thumbnail) stopCover = wantCover(songCover(track), (cover) => cover && queue[index] === track && tell(cover));
}

/** Reproduce `tracks` desde la que está en `start`. `shuffle`: barajadas (con
 * `start` < 0, empezando por una cualquiera). */
export function playTracks(tracks: Track[], start: number, options: { shuffle?: boolean } = {}) {
  if (!tracks.length) return;
  if (options.shuffle != null && options.shuffle !== prefs.shuffle) {
    prefs = { ...prefs, shuffle: options.shuffle };
    savePrefs();
  }
  source = tracks;
  failed = 0;
  retried.clear();
  if (prefs.shuffle) {
    queue = shuffled(tracks, start >= 0 ? start : null);
    index = 0;
  } else {
    queue = [...tracks];
    index = Math.max(0, start);
  }
  load(true);
}

export function togglePlay() {
  if (!queue[index]) return;
  if (held) return carryOn();
  if (audio.paused) void audio.play().catch(() => {});
  else audio.pause();
}

function go(step: ReturnType<typeof stepForward>) {
  if (step.to === "same") {
    audio.currentTime = 0;
    void audio.play().catch(() => {});
  } else if (step.to === "list") {
    index = step.index;
    load(step.play);
  }
}

export function nextTrack(ended = false) {
  go(stepForward({ index, length: queue.length, queued: 0, repeat: prefs.repeat, ended }));
}

export function previousTrack() {
  go(stepBack({ index, length: queue.length, repeat: prefs.repeat, fromQueue: false, elapsed: audio.currentTime }));
}

/** Salta a una de las que vienen después. */
export function playUpcoming(position: number) {
  if (!queue[index + 1 + position]) return;
  index += 1 + position;
  load(true);
}

export function seek(seconds: number) {
  if (Number.isFinite(seconds)) audio.currentTime = Math.max(0, seconds);
}

/** Barajar o no: la que suena sigue, y lo demás cambia de orden detrás. */
export function toggleShuffle() {
  prefs = { ...prefs, shuffle: !prefs.shuffle };
  savePrefs();
  const now = queue[index];
  if (now) {
    const at = source.indexOf(now);
    if (prefs.shuffle) {
      queue = shuffled(source, at >= 0 ? at : null);
      index = 0;
    } else {
      queue = [...source];
      index = Math.max(0, at);
    }
  }
  emit("state");
}

export function cycleRepeat() {
  prefs = { ...prefs, repeat: nextRepeat(prefs.repeat) };
  savePrefs();
  emit("state");
}

/** Deja de sonar y se va: el reproductor desaparece. */
export function closePlayer() {
  audio.pause();
  audio.removeAttribute("src");
  audio.load();
  source = [];
  queue = [];
  index = -1;
  held = null;
  if ("mediaSession" in navigator) {
    navigator.mediaSession.metadata = null;
    navigator.mediaSession.playbackState = "none";
  }
  emit("track");
}

// ---------- Todas las canciones de la cuenta ----------

let all: { at: number; tracks: Track[] } | null = null;

/** Las canciones que O2 deja oír, con su enlace. `fresh`: enlaces nuevos. */
export async function allTracks(fresh = false): Promise<Track[]> {
  if (!fresh && all && Date.now() - all.at < 10 * 60_000) return all.tracks;
  all = { at: Date.now(), tracks: await call<Track[]>("music_tracks") };
  noteSongs(all.tracks);
  return all.tracks;
}

export function forgetTracks() {
  all = null;
}

// ---------- Lo que pasa mientras suena ----------

/** Lo que la pantalla de bloqueo necesita para su barra y su botón. */
function tellSystem() {
  if (!("mediaSession" in navigator) || !queue[index]) return;
  navigator.mediaSession.playbackState = audio.paused ? "paused" : "playing";
  const duration = player.duration();
  if (!(duration > 0)) return;
  try {
    navigator.mediaSession.setPositionState({ duration, position: Math.min(audio.currentTime, duration), playbackRate: audio.playbackRate || 1 });
  } catch {
    // Una posición que el sistema no toma: su barra se queda como estaba.
  }
}

audio.addEventListener("playing", () => {
  failed = 0;
  emit("state");
});
for (const name of ["play", "pause", "waiting", "canplay", "durationchange"] as const) {
  audio.addEventListener(name, () => emit("state"));
}
for (const name of ["playing", "pause", "seeked", "durationchange"] as const) audio.addEventListener(name, tellSystem);
audio.addEventListener("timeupdate", () => emit("time"));
audio.addEventListener("ended", () => nextTrack(true));
audio.addEventListener("error", () => {
  const track = queue[index];
  if (!track || !audio.getAttribute("src")) return;
  const time = audio.currentTime;
  const playing = !audio.paused;
  note("audio", `error ${audio.error?.code ?? "?"} de la canción`);
  // Un enlace caducado: una vez, con uno nuevo.
  if (!retried.has(track.id)) {
    retried.add(track.id);
    void allTracks(true).then(
      (tracks) => {
        if (queue[index] !== track) return;
        const again = tracks.find((one) => one.id === track.id);
        if (!again) return skipFailed();
        track.url = again.url;
        load(playing);
        if (time > 1) seek(time);
      },
      () => {
        if (queue[index] !== track) return;
        // Sin conexión fallarían todas: se espera a que vuelva.
        if (currentConnection() !== "ok") hold(track, time, playing);
        else skipFailed();
      },
    );
    return;
  }
  if (currentConnection() !== "ok") hold(track, time, playing);
  else skipFailed();
});

function hold(track: Track, time: number, playing: boolean) {
  held = { track, time, playing };
  audio.pause();
  if (playing) toast("La música seguirá cuando vuelva la conexión.");
  emit("state");
}

/** Sigue donde se paró, con un enlace nuevo. */
function carryOn() {
  const at = held;
  if (!at) return;
  held = null;
  retried.delete(at.track.id);
  void allTracks(true).then(
    (tracks) => {
      if (queue[index] !== at.track) return;
      at.track.url = tracks.find((one) => one.id === at.track.id)?.url ?? at.track.url;
      load(true);
      if (at.time > 1) seek(at.time);
    },
    () => queue[index] === at.track && hold(at.track, at.time, true),
  );
}

onConnection((now) => {
  if (now === "ok" && held?.playing) carryOn();
});

/** Los que Android no trae (y iOS sí). */
const UNKNOWN_TO_ANDROID = new Set(["ALAC", "AIFF"]);

function skipFailed() {
  failed++;
  const then = afterFailure(failed, queue.length);
  if (ANDROID) {
    const track = queue[index];
    wantQuality(track, (quality) => {
      const codec = quality && codecName(quality);
      if (codec && UNKNOWN_TO_ANDROID.has(codec)) toast(`«${trackTitle(track)}» no suena: Android no reproduce ${codec}.`, { error: true });
    });
  }
  if (then === "next") return nextTrack();
  toast(then === "none" ? "No se ha podido reproducir ninguna canción." : "No se ha podido reproducir esta canción.", { error: true });
  emit("state");
}

/** Los mandos de fuera: la pantalla de bloqueo, el centro de control y los
 * auriculares. Se registran con la música ya sonando: antes, WebKit no se los
 * pasa a iOS, que en vez de «anterior» y «siguiente» pone saltos de 15 s. */
function takeControls() {
  if (!("mediaSession" in navigator)) return;
  const handle = (action: MediaSessionAction, run: (details: MediaSessionActionDetails) => void) => {
    try {
      navigator.mediaSession.setActionHandler(action, run);
    } catch {
      // Una acción que este sistema no tiene.
    }
  };
  // Dicen qué quieren, no «lo contrario de ahora»: con unos auriculares que
  // se quitan, «pausa» puede llegar dos veces.
  handle("play", () => audio.paused && togglePlay());
  handle("pause", () => audio.pause());
  handle("previoustrack", () => previousTrack());
  handle("nexttrack", () => nextTrack());
  handle("seekto", (details) => details.seekTime != null && seek(details.seekTime));
}
audio.addEventListener("playing", takeControls);
