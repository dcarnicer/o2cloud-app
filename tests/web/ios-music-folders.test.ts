// La música por carpetas del iPhone (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import type { Track } from "../../src-ios/files.ts";
import { findFolder, firstChoice, folderTree, songsUnder, type MusicFolder } from "../../src-ios/music-folders.ts";

let id = 0;
const song = (path: string | null): Track => ({
  id: ++id, name: path?.slice(path.lastIndexOf("/") + 1) ?? "suelta.mp3", path, duration: 60, url: "", title: null,
  artist: null, album: null, track: null, genre: null, album_key: "\u001f",
});
const names = (songs: Track[]) => songs.map((track) => track.name);
const inside = (folder: MusicFolder) => folder.folders.map((one) => one.name);

const tree = folderTree(
  ["/Música/Los Ejemplos/Mareas/10 Faro.mp3", "/Música/Los Ejemplos/Mareas/2 Arena.mp3", "/Música/Los Ejemplos/Norte/1 Niebla.mp3", "/Música/banda/1 Neón.mp3", "/Música/suelta.mp3"].map(song),
);

test("the folders the songs are in, and nothing else", () => {
  const music = firstChoice(tree);
  assert.equal(music.path, "/Música");
  assert.deepEqual(inside(music), ["banda", "Los Ejemplos"]);
  assert.deepEqual(names(music.songs), ["suelta.mp3"]);
  const artist = findFolder(tree, "/Música/Los Ejemplos")!;
  assert.deepEqual(inside(artist), ["Mareas", "Norte"]);
  assert.equal(artist.songs.length, 0);
});

test("the songs by their files' names, numbers as numbers", () => {
  assert.deepEqual(names(findFolder(tree, "/Música/Los Ejemplos/Mareas")!.songs), ["2 Arena.mp3", "10 Faro.mp3"]);
});

test("a folder plays all under it, in the order it is seen", () => {
  assert.deepEqual(names(songsUnder(firstChoice(tree))), ["1 Neón.mp3", "2 Arena.mp3", "10 Faro.mp3", "1 Niebla.mp3", "suelta.mp3"]);
});

test("starts where there is something to choose", () => {
  assert.equal(firstChoice(folderTree([song("/a/b/c/1.mp3"), song("/a/b/c/2.mp3")])).path, "/a/b/c");
  assert.equal(firstChoice(folderTree([song("/1.mp3"), song("/a/2.mp3"), song(null)])).path, "/");
  assert.deepEqual(names(folderTree([song("/1.mp3"), song(null)]).songs), ["1.mp3", "suelta.mp3"]);
  assert.equal(firstChoice(folderTree([])).path, "/");
});

test("a folder that is gone isn't one with a name that starts the same", () => {
  const two = folderTree([song("/Mar/1.mp3"), song("/Mareas/1.mp3")]);
  assert.equal(findFolder(two, "/Mareas")!.songs.length, 1);
  assert.equal(findFolder(two, "/Mare"), null);
  assert.equal(findFolder(two, "/Mar/otra"), null);
});
