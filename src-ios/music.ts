// Música: las canciones, por carpetas, y por álbumes, artistas y géneros según
// sus etiquetas; el reproductor pequeño sobre la barra de pestañas y el grande
// que sube al tocarlo.

import { albumTags, qualityLabel, qualityShort, qualityTags, type TrackQuality } from "../src/audio-quality.ts";
import { formatClipTime } from "../src/clip-time.ts";
import { plural } from "../src/counts.ts";
import { listDir } from "./backend.ts";
import { button, el, icon, iconButton, loadImage, onLongPress, remembered, say, whenNear } from "./dom.ts";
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
import { paged, source, type Source } from "./load.ts";
import { findFolder, firstChoice, folderTree, songsUnder, type MusicFolder } from "./music-folders.ts";
import { actionSheet, openSheet, sayError, toast } from "./sheets.ts";
import { message, moreButton, openScreen, refresh, segmented, setDock, type Screen, type TabKey } from "./shell.ts";
import { albumCover, noteSongs, songCover, wantCover, wantQuality, type CoverSource } from "./song-info.ts";

type Part = "songs" | "folders" | "albums" | "artists" | "genres";

const PARTS: { key: Part; label: string }[] = [
  { key: "songs", label: "Canciones" },
  { key: "folders", label: "Carpetas" },
  { key: "albums", label: "Álbumes" },
  { key: "artists", label: "Artistas" },
  { key: "genres", label: "Géneros" },
];

/** Cómo se abre un álbum: con esto delante de su clave. */
const ALBUM = "media:music-album:";
const partChoice = remembered<Part>("cumulo.ios.music", PARTS.map((part) => part.key), "songs");
const byName = new Intl.Collator("es", { numeric: true, sensitivity: "base" });

// ---------- Portadas y filas ----------

/** Pone en `node`, cuando se acerca a la vista, la portada que haya: la de O2;
 * si no da ninguna o no carga, la que llevan las canciones. */
function showCover(node: HTMLElement, { url, ...own }: CoverSource) {
  whenNear(node, () => {
    let image: HTMLImageElement | null = null;
    let stop = () => {};
    const put = (from: string, otherwise = () => {}) => {
      image = loadImage(
        from,
        () => node.classList.add("has-image"),
        () => {
          image?.remove();
          otherwise();
        },
      );
      node.append(image);
    };
    const inside = () => {
      stop = wantCover(own, (found) => found && put(found));
    };
    if (url) put(url, inside);
    else inside();
    return () => {
      stop();
      image?.remove();
      node.classList.remove("has-image");
    };
  });
}

/** Una portada; mientras no la hay, el nombre sobre un tinte (el mismo álbum,
 * el mismo tinte), como en el escritorio. */
function cover(name: string, seed: string, from: CoverSource, className = "album-cover"): HTMLElement {
  const node = el("span", className, el("span", "album-cover__title", name));
  node.dataset.tint = String(tintOf(seed));
  node.setAttribute("aria-hidden", "true");
  showCover(node, from);
  return node;
}

const trackCover = (track: Track, className = "album-cover track-cover") =>
  cover(track.album ?? trackTitle(track), track.album_key || track.name, songCover(track), className);

/** Las etiquetas de calidad, dentro de `host`. */
function showTags(host: HTMLElement, tags: string[], spoken = tags.join(", ")) {
  const pills = el("span", "pills", ...tags.map((tag) => el("span", "pill", tag)));
  pills.setAttribute("aria-hidden", "true");
  host.replaceChildren(...(tags.length ? [pills, el("span", "visually-hidden", spoken)] : []));
}

function trackDetail(track: Track): string {
  return [track.artist, track.album].filter(Boolean).join(" · ") || "Sin etiquetas";
}

/** Una canción en una lista: tocarla la reproduce con las demás de `tracks`.
 * `numbered`: con su número de pista en vez de la portada (un álbum). */
function trackRow(tracks: Track[], at: number, numbered = false): HTMLElement {
  const track = tracks[at];
  const tag = el("span", "pill track-tag");
  const lead = numbered ? el("span", "track-number", track.track != null ? String(track.track) : "–") : trackCover(track);
  const row = button(
    "row-main",
    trackTitle(track),
    () => playTracks(tracks, at),
    lead,
    el("span", "row-text", el("span", "row-name", trackTitle(track)), el("span", "row-detail", numbered ? (track.artist ?? "") : trackDetail(track))),
    el("span", "track-side", el("span", "track-length", track.duration ? formatClipTime(track.duration) : ""), tag),
  );
  const holder = el("div", "row track-row", row);
  whenNear(holder, () => wantQuality(track, (quality) => (tag.textContent = qualityShort(quality) ?? "")));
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

/** Pinta `head` y, debajo, una lista por tandas, y vuelve a `at`: por
 * defecto, a donde se estaba. */
function fill(screen: Screen, head: HTMLElement[], list: Omit<Parameters<typeof paged>[0], "screen">, at = screen.body.scrollTop) {
  const pages = paged({ screen, ...list });
  screen.content.replaceChildren(...head, ...pages.nodes);
  pages.reach(at);
  screen.body.scrollTop = at;
}

const trackList = (tracks: Track[], numbered = false) => ({
  list: el("div", "rows"),
  count: tracks.length,
  make: (at: number) => trackRow(tracks, at, numbered),
});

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
  const scrolls: Record<Part, number> = { songs: 0, folders: 0, albums: 0, artists: 0, genres: 0 };

  const view: Source = source(screen, {
    wait: "Cargando tu música…",
    problem: "No se pudo abrir Música",
    read: (fresh) => listDir({ id: null, path: "/", virtual: "media:music" }, fresh),
    draw(listing) {
      tracks = [...(listing.tracks ?? [])].sort((a, b) => byName.compare(trackTitle(a), trackTitle(b)));
      groups = listing.virtual_folders;
      folders = folderTree(tracks);
      noteSongs(tracks);
      draw();
      say(`Música: ${plural(tracks.length, "canción", "canciones")}`);
    },
  });

  function draw(top?: number) {
    const { content } = screen;
    if (!tracks.length) {
      content.replaceChildren(message("music", "Sin música todavía", "Aquí salen las canciones que tengas en O2 Cloud, por sus etiquetas."));
      return;
    }
    const part = shown;
    if (part === "folders") return fill(screen, [], folderList(tab, firstChoice(folders!)), top);
    const kind = { albums: "music-album", artists: "music-artist", genres: "music-genre" } as const;
    if (part === "songs") {
      const end = el("p", "count", plural(tracks.length, "canción", "canciones"));
      return fill(screen, [playButtons(() => tracks)], { ...trackList(tracks), end }, top);
    }
    const entries = groups.filter((group) => group.kind === kind[part]);
    if (part === "albums") {
      return fill(screen, [], {
        list: el("div", "cards cards--albums"),
        count: entries.length,
        size: 60,
        make: (at) => albumCard(entries[at]),
        end: el("p", "count", plural(entries.length, "álbum", "álbumes")),
      }, top);
    }
    const total = part === "artists" ? plural(entries.length, "artista", "artistas") : plural(entries.length, "género", "géneros");
    fill(screen, [], {
      list: el("div", "rows"),
      count: entries.length,
      make: (at) => groupRow(entries[at], part === "artists"),
      end: el("p", "count", total),
    }, top);
  }

  function albumCard(entry: VirtualEntry): HTMLElement {
    return button(
      "card",
      entry.name,
      () => openGroup(tab, entry),
      cover(entry.name, entry.key, albumCover(entry.key.slice(ALBUM.length), entry.thumbnail)),
      el("strong", "card-name", entry.name),
      el("span", "card-detail", entry.artist ?? plural(entry.files, "canción", "canciones")),
    );
  }

  function groupRow(entry: VirtualEntry, artist: boolean): HTMLElement {
    const songs = plural(entry.files, "canción", "canciones");
    const more = artist
      ? entry.albums && plural(entry.albums, "álbum", "álbumes")
      : entry.artists && plural(entry.artists, "artista", "artistas");
    return el(
      "div",
      "row",
      button(
        "row-main",
        entry.name,
        () => openGroup(tab, entry),
        el("span", artist ? "row-icon is-round" : "row-icon", icon(artist ? "user-round" : "music", "lg")),
        el("span", "row-text", el("span", "row-name", entry.name), el("span", "row-detail", [songs, more].filter(Boolean).join(" · "))),
        icon("chevron-right"),
      ),
    );
  }

  screen.setSubbar(
    segmented("Cómo ver la música", PARTS, shown, (part) => {
      scrolls[shown] = screen.body.scrollTop;
      shown = part;
      partChoice.set(part);
      if (!view.loaded()) return;
      // Al principio, para no pintar de más; y luego, a donde se estaba.
      screen.body.scrollTop = 0;
      draw(scrolls[part]);
    }),
  );
  screen.setActions(
    moreButton("Opciones de Música", () =>
      actionSheet({ title: "Música", actions: [{ label: "Recargar", icon: "rotate-cw", run: () => refresh(screen) }] }),
    ),
  );
  screen.onRefresh = () => view.load(true);
  screen.shows = ({ kinds }) => kinds.has("music");
  screen.whenSeen(() => void view.load(false));
}

// ---------- Por carpetas ----------

/** Las carpetas con música de la cuenta, como se leyeron la última vez. */
let folders: MusicFolder | null = null;

/** Las subcarpetas de `folder` y, detrás, sus canciones. */
function folderList(tab: TabKey, folder: MusicFolder) {
  const total = songsUnder(folder).length;
  return {
    list: el("div", "rows"),
    count: folder.folders.length + folder.songs.length,
    make: (at: number) => (at < folder.folders.length ? folderRow(tab, folder.folders[at]) : trackRow(folder.songs, at - folder.folders.length)),
    end: el("p", "count", plural(total, "canción", "canciones")),
  };
}

function folderRow(tab: TabKey, folder: MusicFolder): HTMLElement {
  const mark = el("span", "row-icon folder", icon("folder", "lg"));
  // La carpeta de un álbum, con su portada.
  if (folder.songs.length) showCover(mark, songCover(folder.songs[0]));
  const detail = [
    folder.folders.length ? plural(folder.folders.length, "carpeta", "carpetas") : null,
    plural(songsUnder(folder).length, "canción", "canciones"),
  ];
  return el(
    "div",
    "row",
    button(
      "row-main",
      folder.name,
      () => openMusicFolder(tab, folder.path),
      mark,
      el("span", "row-text", el("span", "row-name", folder.name), el("span", "row-detail", detail.filter(Boolean).join(" · "))),
      icon("chevron-right"),
    ),
  );
}

/** Una carpeta con música: sus subcarpetas y sus canciones. */
export function openMusicFolder(tab: TabKey, path: string): Screen {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const screen = openScreen(tab, { title: name, route: { screen: "music-folder", path } });
  const view = source(screen, {
    problem: "No se pudo abrir la carpeta",
    async read(fresh) {
      if (fresh || !folders) {
        const tracks = (await listDir({ id: null, path: "/", virtual: "media:music" }, fresh)).tracks ?? [];
        folders = folderTree(tracks);
        noteSongs(tracks);
      }
      return { folder: findFolder(folders, path) };
    },
    draw({ folder }) {
      if (!folder) {
        screen.content.replaceChildren(message("folder", "Sin canciones", "En esta carpeta ya no queda ninguna."));
        return;
      }
      const songs = songsUnder(folder);
      const [first] = songs;
      // Las canciones de un solo álbum: la carpeta se enseña como él.
      const album = !folder.folders.length && !!first.album && songs.every((song) => song.album_key === first.album_key);
      const artist = new Set(songs.map((song) => song.artist)).size === 1 ? first.artist : null;
      const inside = folder.folders.length ? plural(folder.folders.length, "carpeta", "carpetas") : null;
      const meta = [inside, plural(songs.length, "canción", "canciones"), totalLength(songs)].filter(Boolean).join(" · ");
      const { list, count, make } = folderList(tab, folder);
      const quality = el("p", "album-quality");
      const head = album
        ? el("div", "album-head", cover(name, first.album_key, songCover(first)), el("h2", "album-name", name), el("p", "album-artist", artist ?? "Varios artistas"), el("p", "album-meta", meta), quality)
        : el("div", "group-head", el("h2", "album-name", name), el("p", "album-meta", meta), quality);
      fill(screen, [head, playButtons(() => songs)], { list, count, make });
      stop();
      if (!folder.folders.length) stop = albumQuality(songs, quality, list);
    },
  });
  let stop = () => {};
  screen.onLeave.push(() => stop());
  screen.onRefresh = () => view.load(true);
  screen.whenSeen(() => void view.load(false));
  return screen;
}

/** Un álbum, un artista o un género: sus canciones. */
export function openGroup(tab: TabKey, entry: VirtualEntry): Screen {
  const screen = openScreen(tab, { title: entry.name, route: { screen: "group", entry } });
  const album = entry.kind === "music-album";
  const view = source(screen, {
    problem: "No se pudo abrir",
    read: (fresh) => listDir({ id: null, path: "/", virtual: entry.key }, fresh),
    draw(listing) {
      const tracks = listing.tracks ?? [];
      if (!tracks.length) {
        screen.content.replaceChildren(message("music", "Sin canciones", "Aquí ya no queda ninguna."));
        return;
      }
      const meta = [plural(tracks.length, "canción", "canciones"), totalLength(tracks)].filter(Boolean).join(" · ");
      const songs = trackList(tracks, album);
      const quality = el("p", "album-quality");
      const head = album
        ? el(
            "div",
            "album-head",
            cover(entry.name, entry.key, albumCover(entry.key.slice(ALBUM.length), entry.thumbnail ?? tracks.find((track) => track.thumbnail)?.thumbnail, tracks)),
            el("h2", "album-name", entry.name),
            el("p", "album-artist", entry.artist ?? ""),
            el("p", "album-meta", meta),
            quality,
          )
        : el("div", "group-head", el("h2", "album-name", entry.name), el("p", "album-meta", meta));
      fill(screen, [head, playButtons(() => tracks)], songs);
      stop();
      if (album) stop = albumQuality(tracks, quality, songs.list);
    },
  });
  let stop = () => {};
  screen.onLeave.push(() => stop());
  screen.onRefresh = () => view.load(true);
  screen.whenSeen(() => void view.load(false));
  return screen;
}

/** Más canciones no son un álbum: las que no lo dicen, «Sin álbum». */
const ALBUM_MAX = 60;

/** La calidad de un álbum, en `host`, cuando se sabe la de todas sus canciones.
 * Si es la misma, `list` no la repite en cada una. Devuelve cómo dejarlo. */
function albumQuality(tracks: Track[], host: HTMLElement, list: HTMLElement): () => void {
  if (tracks.length > ALBUM_MAX) return () => {};
  const found = new Map<Track, TrackQuality | null>();
  const stops = tracks.map((track) =>
    wantQuality(track, (quality) => {
      found.set(track, quality);
      if (found.size < tracks.length) return;
      showTags(host, albumTags([...found.values()]));
      list.classList.toggle("is-even", new Set([...found.values()].map(qualityShort)).size === 1);
    }),
  );
  return () => stops.forEach((stop) => stop());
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
    sayError(error, "No se ha podido reproducir");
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
  const quality = el("p", "now-quality");
  let stopQuality = () => {};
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

  const sheet = openSheet({ title: "Reproduciendo", tall: true, done: "Cerrar", onClose: () => (stop(), stopQuality()) });
  sheet.root.classList.add("now");
  sheet.content.append(
    art,
    el("div", "now-text", title, artist, quality),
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
      stopQuality();
      quality.replaceChildren();
      stopQuality = wantQuality(track, (found) => showTags(quality, qualityTags(found), qualityLabel(found)));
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
