// Música: canciones, álbumes, artistas y géneros por sus etiquetas, el
// reproductor pequeño sobre la barra de pestañas y el grande que sube al
// tocarlo.

import { formatClipTime } from "../src/clip-time.ts";
import { plural } from "../src/counts.ts";
import { listDir } from "./backend.ts";
import { button, el, icon, iconButton, loadImage, onLongPress, remembered, say, type IconName } from "./dom.ts";
import { tintOf, trackTitle, type FileEntry, type Track, type VirtualEntry } from "./files.ts";
import {
  allTracks,
  closePlayer,
  cycleRepeat,
  nextTrack,
  onPlayer,
  playTracks,
  playUpcoming,
  player,
  previousTrack,
  seek,
  togglePlay,
  toggleShuffle,
} from "./player.ts";
import { actionSheet, openSheet, toast } from "./sheets.ts";
import { message, moreButton, openScreen, segmented, setDock, type Screen, type TabKey } from "./shell.ts";

type Part = "songs" | "albums" | "artists" | "genres";

const PARTS: { key: Part; label: string }[] = [
  { key: "songs", label: "Canciones" },
  { key: "albums", label: "Álbumes" },
  { key: "artists", label: "Artistas" },
  { key: "genres", label: "Géneros" },
];

const partChoice = remembered<Part>("cumulo.ios.music", PARTS.map((part) => part.key), "songs");
const byName = new Intl.Collator("es", { numeric: true, sensitivity: "base" });

// ---------- Portadas y filas ----------

/** La portada de un álbum: la de O2 si la tiene; si no, su nombre sobre un
 * tinte (el mismo álbum, el mismo tinte), como en el escritorio. */
export function cover(name: string, seed: string, url?: string | null, className = "album-cover"): HTMLElement {
  const node = el("span", className, el("span", "album-cover__title", name));
  node.dataset.tint = String(tintOf(seed));
  node.setAttribute("aria-hidden", "true");
  if (url) {
    const image = loadImage(url, () => node.classList.add("has-image"), () => image.remove());
    node.append(image);
  }
  return node;
}

const trackCover = (track: Track, className = "album-cover track-cover") =>
  cover(track.album ?? trackTitle(track), track.album_key || track.name, track.thumbnail, className);

function trackDetail(track: Track): string {
  return [track.artist, track.album].filter(Boolean).join(" · ") || "Sin etiquetas";
}

/** Una canción en una lista: tocarla la reproduce con las demás de `tracks`.
 * `numbered`: con su número de pista en vez de la portada (un álbum). */
function trackRow(tracks: Track[], at: number, numbered = false): HTMLElement {
  const track = tracks[at];
  const lead = numbered ? el("span", "track-number", track.track != null ? String(track.track) : "–") : trackCover(track);
  const row = button(
    "row-main",
    trackTitle(track),
    () => playTracks(tracks, at),
    lead,
    el("span", "row-text", el("span", "row-name", trackTitle(track)), el("span", "row-detail", numbered ? (track.artist ?? "") : trackDetail(track))),
    el("span", "track-length", track.duration ? formatClipTime(track.duration) : ""),
  );
  const holder = el("div", "row track-row", row);
  holder.dataset.track = String(track.id);
  if (player.track()?.id === track.id) holder.classList.add("is-current");
  return holder;
}

/** «Reproducir» y «Aleatorio», encima de una lista de canciones. */
function playButtons(tracks: () => Track[]): HTMLElement {
  return el(
    "div",
    "play-buttons",
    button("secondary", "Reproducir", () => playTracks(tracks(), 0, { shuffle: false }), icon("play", "md"), el("span", "", "Reproducir")),
    button("secondary", "Aleatorio", () => playTracks(tracks(), -1, { shuffle: true }), icon("shuffle", "md"), el("span", "", "Aleatorio")),
  );
}

function trackList(tracks: Track[], numbered = false): HTMLElement {
  const rows = el("div", "rows");
  tracks.forEach((_, at) => rows.append(trackRow(tracks, at, numbered)));
  return rows;
}

function totalLength(tracks: Track[]): string {
  const seconds = tracks.reduce((sum, track) => sum + (track.duration ?? 0), 0);
  if (!seconds) return "";
  const minutes = Math.round(seconds / 60);
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

/** La canción que suena, marcada en las listas a la vista. */
onPlayer((change) => {
  if (change !== "track") return;
  const id = String(player.track()?.id ?? "");
  for (const row of document.querySelectorAll<HTMLElement>(".track-row")) row.classList.toggle("is-current", row.dataset.track === id);
});

// ---------- La pestaña ----------

export function startMusic(tab: TabKey) {
  const screen = openScreen(tab, { title: "Música" });
  let shown: Part = partChoice.get();
  let tracks: Track[] = [];
  let groups: VirtualEntry[] = [];
  let loaded = false;
  let seq = 0;
  const scrolls: Record<Part, number> = { songs: 0, albums: 0, artists: 0, genres: 0 };

  async function load(fresh: boolean): Promise<void> {
    const mine = ++seq;
    screen.busy(true);
    if (!loaded) screen.content.replaceChildren(message("loader-circle", "Cargando tu música…", ""));
    try {
      const listing = await listDir({ id: null, path: "/", virtual: "media:music" }, fresh);
      if (mine !== seq) return;
      loaded = true;
      tracks = [...(listing.tracks ?? [])].sort((a, b) => byName.compare(trackTitle(a), trackTitle(b)));
      groups = listing.virtual_folders;
      draw();
      say(`Música: ${plural(tracks.length, "canción", "canciones")}`);
      if (listing.stale && !fresh) return load(true);
    } catch (error) {
      if (mine !== seq || loaded) return;
      screen.content.replaceChildren(
        message("circle-alert", "No se pudo abrir Música", String(error), button("primary", "Reintentar", () => void load(true))),
      );
    } finally {
      if (mine === seq) screen.busy(false);
    }
  }

  function draw() {
    const { content } = screen;
    if (!tracks.length) {
      content.replaceChildren(message("music", "Sin música todavía", "Aquí salen las canciones que tengas en O2 Cloud, por sus etiquetas."));
      return;
    }
    const kind = { albums: "music-album", artists: "music-artist", genres: "music-genre" } as const;
    const part = shown;
    if (part === "songs") {
      content.replaceChildren(playButtons(() => tracks), trackList(tracks), el("p", "count", plural(tracks.length, "canción", "canciones")));
      return;
    }
    const entries = groups.filter((group) => group.kind === kind[part]);
    if (part === "albums") {
      const cards = el("div", "cards cards--albums");
      for (const entry of entries) {
        cards.append(
          button(
            "card",
            entry.name,
            () => openGroup(tab, entry),
            cover(entry.name, entry.key, entry.thumbnail),
            el("strong", "card-name", entry.name),
            el("span", "card-detail", entry.artist ?? plural(entry.files, "canción", "canciones")),
          ),
        );
      }
      content.replaceChildren(cards, el("p", "count", plural(entries.length, "álbum", "álbumes")));
      return;
    }
    const rows = el("div", "rows");
    for (const entry of entries) {
      const songs = plural(entry.files, "canción", "canciones");
      const detail =
        part === "artists"
          ? [songs, entry.albums ? plural(entry.albums, "álbum", "álbumes") : ""].filter(Boolean).join(" · ")
          : [songs, entry.artists ? plural(entry.artists, "artista", "artistas") : ""].filter(Boolean).join(" · ");
      const leadIcon: IconName = part === "artists" ? "user-round" : "music";
      rows.append(
        el(
          "div",
          "row",
          button(
            "row-main",
            entry.name,
            () => openGroup(tab, entry),
            el("span", part === "artists" ? "row-icon is-round" : "row-icon", icon(leadIcon, "lg")),
            el("span", "row-text", el("span", "row-name", entry.name), el("span", "row-detail", detail)),
            icon("chevron-right"),
          ),
        ),
      );
    }
    content.replaceChildren(
      rows,
      el("p", "count", part === "artists" ? plural(entries.length, "artista", "artistas") : plural(entries.length, "género", "géneros")),
    );
  }

  screen.setSubbar(
    segmented("Cómo ver la música", PARTS, shown, (part) => {
      scrolls[shown] = screen.body.scrollTop;
      shown = part;
      partChoice.set(part);
      if (loaded) draw();
      screen.body.scrollTop = scrolls[part];
    }),
  );
  screen.setActions(
    moreButton("Opciones de Música", () =>
      actionSheet({ title: "Música", actions: [{ label: "Recargar", icon: "rotate-cw", run: () => void load(true) }] }),
    ),
  );
  screen.onRefresh = () => load(true);
  void load(false);
}

/** Un álbum, un artista o un género: sus canciones. */
function openGroup(tab: TabKey, entry: VirtualEntry): Screen {
  const screen = openScreen(tab, { title: entry.name });
  const album = entry.kind === "music-album";
  let seq = 0;
  let loaded = false;
  async function load(fresh: boolean): Promise<void> {
    const mine = ++seq;
    screen.busy(true);
    if (!loaded) screen.content.replaceChildren(message("loader-circle", "Cargando…", ""));
    try {
      const listing = await listDir({ id: null, path: "/", virtual: entry.key }, fresh);
      if (mine !== seq) return;
      loaded = true;
      const tracks = listing.tracks ?? [];
      if (!tracks.length) {
        screen.content.replaceChildren(message("music", "Sin canciones", "Aquí ya no queda ninguna."));
        return;
      }
      const meta = [plural(tracks.length, "canción", "canciones"), totalLength(tracks)].filter(Boolean).join(" · ");
      const head = album
        ? el(
            "div",
            "album-head",
            cover(entry.name, entry.key, entry.thumbnail ?? tracks.find((track) => track.thumbnail)?.thumbnail),
            el("h2", "album-name", entry.name),
            el("p", "album-artist", entry.artist ?? ""),
            el("p", "album-meta", meta),
          )
        : el("div", "group-head", el("h2", "album-name", entry.name), el("p", "album-meta", meta));
      screen.content.replaceChildren(head, playButtons(() => tracks), trackList(tracks, album));
      if (listing.stale && !fresh) return load(true);
    } catch (error) {
      if (mine !== seq || loaded) return;
      screen.content.replaceChildren(
        message("circle-alert", "No se pudo abrir", String(error), button("primary", "Reintentar", () => void load(true))),
      );
    } finally {
      if (mine === seq) screen.busy(false);
    }
  }
  screen.onRefresh = () => load(true);
  screen.onLeave.push(() => {
    seq++;
  });
  void load(false);
  return screen;
}

/** Reproduce un archivo de audio de una carpeta, con los demás que haya en ella. */
export async function playFile(file: FileEntry, siblings: FileEntry[]) {
  try {
    const byId = new Map((await allTracks()).map((track) => [track.id, track]));
    const tracks = siblings.flatMap((one) => byId.get(one.normal_id ?? -1) ?? []);
    const at = tracks.findIndex((track) => track.id === file.normal_id);
    if (at < 0) {
      toast("O2 no deja oír este archivo sin descargarlo.", { error: true });
      return;
    }
    playTracks(tracks, at, { shuffle: false });
  } catch (error) {
    toast(String(error), { error: true });
  }
}

// ---------- El reproductor ----------

const REPEAT_LABELS = { off: "Repetir: no", all: "Repetir: la lista", one: "Repetir: esta canción" } as const;

let mini: { root: HTMLElement; update: (change: string) => void } | null = null;

function buildMini() {
  const art = el("span", "mini-art");
  const title = el("span", "mini-title");
  const artist = el("span", "mini-artist");
  const play = iconButton("play", "Reproducir", togglePlay, "mini-button");
  const next = iconButton("skip-forward", "Siguiente", () => nextTrack(), "mini-button");
  // Su nombre es lo que se ve (la canción y de quién es), con para qué sirve delante.
  const open = button("mini-open", "", openNowPlaying, art, el("span", "visually-hidden", "Abrir el reproductor: "), el("span", "mini-text", title, artist));
  const progress = el("span", "mini-progress", el("span", ""));
  const root = el("div", "mini", progress, open, play, next);
  root.setAttribute("role", "region");
  root.setAttribute("aria-label", "Reproductor");
  onLongPress(open, () =>
    actionSheet({
      title: "Reproductor",
      actions: [{ label: "Cerrar el reproductor", icon: "x", run: closePlayer }],
    }),
  );
  const update = (change: string) => {
    const track = player.track();
    if (!track) return;
    if (change === "track") {
      art.replaceChildren(trackCover(track, "album-cover"));
      title.textContent = trackTitle(track);
      artist.textContent = track.artist ?? track.album ?? "";
    }
    if (change !== "time") {
      const playing = player.playing();
      play.replaceChildren(icon(playing ? "pause" : "play", "lg"));
      play.setAttribute("aria-label", playing ? "Pausar" : "Reproducir");
    }
    const duration = player.duration();
    (progress.firstElementChild as HTMLElement).style.transform = `scaleX(${duration ? Math.min(1, player.time() / duration) : 0})`;
  };
  return { root, update };
}

/** El reproductor pequeño aparece con la primera canción y se va al cerrarlo. */
onPlayer((change) => {
  const track = player.track();
  if (!track) {
    if (mini) setDock(null);
    mini = null;
    return;
  }
  if (!mini) {
    mini = buildMini();
    setDock(mini.root);
    mini.update("track");
  }
  mini.update(change);
});

/** El reproductor grande: una hoja que sube sobre todo lo demás. */
function openNowPlaying() {
  if (!player.track()) return;
  let scrubbing = false;
  const art = el("div", "now-art");
  const title = el("h3", "now-title");
  const artist = el("p", "now-artist");
  const bar = el("input", "now-bar");
  bar.type = "range";
  bar.min = "0";
  bar.step = "1";
  bar.setAttribute("aria-label", "Posición");
  const elapsed = el("span", "");
  const left = el("span", "");
  const shuffle = iconButton("shuffle", "Aleatorio", toggleShuffle, "now-button is-small");
  const previous = iconButton("skip-back", "Anterior", previousTrack, "now-button");
  const play = iconButton("play", "Reproducir", togglePlay, "now-button is-play");
  const next = iconButton("skip-forward", "Siguiente", () => nextTrack(), "now-button");
  const repeat = iconButton("repeat", "Repetir", cycleRepeat, "now-button is-small");
  const queue = el("div", "rows now-queue");
  const queueTitle = el("h3", "now-heading", "A continuación");

  const sheet = openSheet({ title: "Reproduciendo", tall: true, done: "Cerrar", onClose: () => stop() });
  sheet.root.classList.add("now");
  sheet.content.append(
    art,
    el("div", "now-text", title, artist),
    el("div", "now-scrub", bar, el("div", "now-times", elapsed, left)),
    el("div", "now-buttons", shuffle, previous, play, next, repeat),
    queueTitle,
    queue,
  );

  bar.addEventListener("input", () => {
    scrubbing = true;
    elapsed.textContent = formatClipTime(Number(bar.value));
  });
  bar.addEventListener("change", () => {
    seek(Number(bar.value));
    scrubbing = false;
  });

  const update = (change: string) => {
    const track = player.track();
    if (!track) return sheet.close();
    if (change === "track") {
      art.replaceChildren(trackCover(track, "album-cover"));
      title.textContent = trackTitle(track);
      artist.textContent = [track.artist, track.album].filter(Boolean).join(" — ");
    }
    if (change !== "time") {
      const playing = player.playing();
      play.replaceChildren(icon(playing ? "pause" : "play", "lg"));
      play.setAttribute("aria-label", playing ? "Pausar" : "Reproducir");
      shuffle.setAttribute("aria-pressed", String(player.shuffle()));
      const mode = player.repeat();
      repeat.replaceChildren(icon(mode === "one" ? "repeat-1" : "repeat", "lg"));
      repeat.setAttribute("aria-pressed", String(mode !== "off"));
      repeat.setAttribute("aria-label", REPEAT_LABELS[mode]);
      const upcoming = player.upcoming().slice(0, 30);
      queueTitle.hidden = !upcoming.length;
      queue.replaceChildren(
        ...upcoming.map((one, position) =>
          el(
            "div",
            "row",
            button(
              "row-main",
              trackTitle(one),
              () => playUpcoming(position),
              trackCover(one),
              el("span", "row-text", el("span", "row-name", trackTitle(one)), el("span", "row-detail", trackDetail(one))),
            ),
          ),
        ),
      );
    }
    const duration = player.duration();
    bar.max = String(Math.max(1, Math.floor(duration)));
    if (!scrubbing) {
      bar.value = String(Math.floor(player.time()));
      elapsed.textContent = formatClipTime(player.time());
    }
    bar.style.setProperty("--done", `${duration ? (Number(bar.value) / duration) * 100 : 0}%`);
    left.textContent = duration ? `-${formatClipTime(Math.max(0, duration - player.time()))}` : "";
  };
  const stop = onPlayer(update);
  update("track");
}
