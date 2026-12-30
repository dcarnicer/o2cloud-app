// La música por carpetas: el árbol que hacen las rutas de las canciones, sin
// las carpetas donde no hay ninguna.

import type { Track } from "./files.ts";

export interface MusicFolder {
  path: string;
  name: string;
  folders: MusicFolder[];
  /** Las que están en ella misma, por el nombre del archivo: el orden en que
   * las dejó quien hizo la carpeta. */
  songs: Track[];
}

const byName = new Intl.Collator("es", { numeric: true, sensitivity: "base" });

/** El árbol, desde la raíz de la cuenta. */
export function folderTree(tracks: readonly Track[]): MusicFolder {
  const root: MusicFolder = { path: "/", name: "", folders: [], songs: [] };
  const known = new Map([["/", root]]);
  const at = (path: string): MusicFolder => {
    const found = known.get(path);
    if (found) return found;
    const cut = path.lastIndexOf("/");
    const folder: MusicFolder = { path, name: path.slice(cut + 1), folders: [], songs: [] };
    known.set(path, folder);
    at(path.slice(0, cut) || "/").folders.push(folder);
    return folder;
  };
  for (const track of tracks) at(track.path?.slice(0, track.path.lastIndexOf("/")) || "/").songs.push(track);
  for (const folder of known.values()) {
    folder.folders.sort((a, b) => byName.compare(a.name, b.name));
    folder.songs.sort((a, b) => byName.compare(a.name, b.name));
  }
  return root;
}

/** Por dónde empezar: la primera carpeta donde hay algo que elegir. Con toda
 * la música en «Música», su contenido, y no una lista con solo «Música». */
export function firstChoice(root: MusicFolder): MusicFolder {
  let folder = root;
  while (!folder.songs.length && folder.folders.length === 1) folder = folder.folders[0];
  return folder;
}

export function findFolder(root: MusicFolder, path: string): MusicFolder | null {
  if (root.path === path) return root;
  const next = root.folders.find((folder) => path === folder.path || path.startsWith(`${folder.path}/`));
  return next ? findFolder(next, path) : null;
}

/** Todas las de `folder` y sus subcarpetas, en el orden en que se ven. */
export function songsUnder(folder: MusicFolder): Track[] {
  return [...folder.folders.flatMap(songsUnder), ...folder.songs];
}
