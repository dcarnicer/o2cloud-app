// Lo que cada canción lleva dentro: su portada y su calidad. O2 no las da, así
// que se leen de unos trozos del archivo (song_notes.rs, que las guarda en el
// iPhone), y solo de las que se ven.

import { parseTrackQuality, type TrackQuality } from "../src/audio-quality.ts";
import { call } from "./backend.ts";
import type { Track } from "./files.ts";

/** Cuántas a la vez: el resto espera, y lo último que se ha visto va antes. */
const AT_ONCE = 4;
/** Portadas en memoria, de unos 80 KB: las demás se vuelven a leer del iPhone. */
const COVERS_KEPT = 150;

let running = 0;
/** Lo que espera su turno; se coge por el final. */
const line: (() => Promise<void>)[] = [];

function next() {
  while (running < AT_ONCE && line.length) {
    running++;
    void line.pop()!().finally(() => {
      running--;
      next();
    });
  }
}

/** Lee algo una vez por clave y se lo da a todos los que lo esperan. Lo que
 * falla no se guarda: se vuelve a pedir cuando haga falta. */
function reader<T>(kept: number) {
  const known = new Map<string, T>();
  const asked = new Map<string, { waiting: Set<(found: T) => void>; job: () => Promise<void> }>();
  return (key: string, read: () => Promise<T>, done: (found: T) => void): (() => void) => {
    if (known.has(key)) {
      const found = known.get(key)!;
      // La usada hace más tiempo es la primera en irse.
      known.delete(key);
      known.set(key, found);
      done(found);
      return () => {};
    }
    const one = asked.get(key) ?? {
      waiting: new Set(),
      job: async () => {
        try {
          const found = await read();
          known.set(key, found);
          if (known.size > kept) known.delete(known.keys().next().value!);
          asked.delete(key);
          for (const tell of one.waiting) tell(found);
        } catch {
          asked.delete(key);
        }
      },
    };
    const mine = (found: T) => done(found);
    one.waiting.add(mine);
    const place = line.indexOf(one.job);
    if (place >= 0) line.splice(place, 1);
    if (place >= 0 || !asked.has(key)) line.push(one.job);
    asked.set(key, one);
    next();
    return () => {
      one.waiting.delete(mine);
      const waiting = line.indexOf(one.job);
      if (one.waiting.size || waiting < 0) return;
      // Ya no la espera nadie, y no se ha empezado: no se pide.
      line.splice(waiting, 1);
      asked.delete(key);
    };
  };
}

const readCover = reader<string | null>(COVERS_KEPT);
const readQuality = reader<TrackQuality | null>(Infinity);

const songOf = ({ id, url, path }: Track) => ({ id, url, path });

// ---------- Portadas ----------

/** De dónde sale una portada. */
export interface CoverSource {
  /** La que dé O2, si da alguna. */
  url?: string | null;
  /** Las que tienen la misma dicen la misma clave. */
  key: string;
  /** Las canciones donde buscarla, en orden. */
  songs: Track[];
}

/** En cuántas canciones de un álbum se busca. */
const TRIED = 3;
const byAlbum = new Map<string, Track[]>();

/** Las canciones de la cuenta: con ellas se sabe cuáles son de cada álbum. */
export function noteSongs(tracks: readonly Track[]) {
  byAlbum.clear();
  for (const track of tracks) {
    const songs = byAlbum.get(track.album_key);
    if (songs) songs.push(track);
    else byAlbum.set(track.album_key, [track]);
  }
}

/** La portada de un álbum (`<artista>\u001f<álbum>`, types.rs: Track). Las
 * canciones sin álbum no tienen una en común. */
export function albumCover(albumKey: string, url?: string | null, songs = byAlbum.get(albumKey) ?? []): CoverSource {
  const named = !!albumKey.split("\u001f")[1];
  return { url, key: `album:${albumKey}`, songs: named ? songs.slice(0, TRIED) : [] };
}

/** La portada de una canción: la de su álbum; en un recopilatorio, la suya. */
export function songCover(track: Track): CoverSource {
  const [artist, album] = track.album_key.split("\u001f");
  if (!album || artist === "varios artistas") return { url: track.thumbnail, key: `song:${track.id}`, songs: [track] };
  return albumCover(track.album_key, track.thumbnail, byAlbum.get(track.album_key) ?? [track]);
}

function dataUrl(picture: Uint8Array<ArrayBuffer>): Promise<string> {
  return new Promise((resolve, reject) => {
    const file = new FileReader();
    file.onload = () => resolve(file.result as string);
    file.onerror = () => reject(file.error);
    file.readAsDataURL(new Blob([picture], { type: "image/jpeg" }));
  });
}

/** Llama a `done` con la portada que hay dentro de las canciones de `cover`, o
 * en su carpeta; con null, si no la hay. Devuelve cómo dejar de esperarla. */
export function wantCover(cover: CoverSource, done: (url: string | null) => void): () => void {
  if (!cover.songs.length) return () => {};
  const read = async () => {
    // Una lista de números, si WebKit no deja pasar los bytes tal cual.
    const picture = new Uint8Array(await call<ArrayBuffer | number[]>("song_cover", { songs: cover.songs.map(songOf) }));
    return picture.length ? dataUrl(picture) : null;
  };
  return readCover(cover.key, read, done);
}

// ---------- Calidad ----------

/** Llama a `done` con lo que dice el archivo de `track` (null: nada). */
export function wantQuality(track: Track, done: (quality: TrackQuality | null) => void): () => void {
  const read = async () => parseTrackQuality(await call("song_quality", { song: songOf(track), duration: track.duration }));
  return readQuality(String(track.id), read, done);
}
