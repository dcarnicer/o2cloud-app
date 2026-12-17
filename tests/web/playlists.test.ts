// Listas de reproducción propias: guardado por cuenta, cambios y M3U/M3U8
// (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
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
} from "../../src/playlists.ts";

const account = { service: "o2", phone: "+34600000000" };
const otherAccount = { service: "movistar", phone: "+34600000001" };

const track = (id: number, name: string, extra: Partial<Parameters<typeof playlistTrackFromTrack>[0]> = {}) =>
  playlistTrackFromTrack({
    id,
    name,
    path: `/Música/${name}`,
    title: name.replace(/\.mp3$/, ""),
    artist: "Artista",
    album: "Álbum",
    duration: 180,
    ...extra,
  });

test("the store survives a restart for its account and doesn't leak to another", () => {
  let lists = createPlaylist([], "Favoritas", { id: "pl-1", now: 10 }).playlists;
  const created = lists[0];
  assert.equal(created.name, "Favoritas");
  assert.deepEqual(created.tracks, []);
  lists = addTracksToPlaylist(lists, "pl-1", [track(1, "Una.mp3"), track(2, "Dos.mp3")], 20);
  const raw = serializePlaylistStore(lists, account);
  const read = parsePlaylistStore(raw, account);
  assert.equal(read?.version, 1);
  assert.deepEqual(read?.account, account);
  assert.equal(read?.playlists[0].name, "Favoritas");
  assert.deepEqual(read?.playlists[0].tracks.map((t) => t.id), [1, 2]);
  // Another account sees nothing (and the app removes the old key).
  assert.equal(parsePlaylistStore(raw, otherAccount), null);
  // Corrupt or absent storage is simply empty.
  assert.equal(parsePlaylistStore(null, account), null);
  assert.equal(parsePlaylistStore("no es json", account), null);
  assert.equal(parsePlaylistStore(JSON.stringify({ version: 2 }), account), null);
});

test("names are trimmed and validated, and imports get a free name", () => {
  const lists = createPlaylist([], "Rock", { id: "pl-1" }).playlists;
  assert.equal(playlistNameError("  ", lists), "Escribe un nombre.");
  assert.equal(playlistNameError("a/b", lists), "El nombre no puede llevar «/».");
  assert.equal(playlistNameError("rock", lists), "Ya hay una lista con ese nombre.");
  assert.equal(playlistNameError("Rock", lists, "pl-1"), null);
  assert.equal(playlistNameError("Jazz", lists), null);
  assert.equal(uniquePlaylistName(lists, "Rock"), "Rock (2)");
  assert.equal(uniquePlaylistName(lists, "Jazz"), "Jazz");
  const long = "x".repeat(80);
  const full = createPlaylist(lists, long, { id: "pl-2" }).playlists;
  assert.equal(uniquePlaylistName(full, long).length, 80);
  assert.ok(uniquePlaylistName(full, long).endsWith(" (2)"));
});

test("a song already in the list is not added a second time", () => {
  let lists = createPlaylist([], "Única", { id: "pl-1" }).playlists;
  lists = addTracksToPlaylist(lists, "pl-1", [track(1, "A.mp3"), track(2, "B.mp3")], 2);
  lists = addTracksToPlaylist(lists, "pl-1", [track(2, "B.mp3"), track(3, "C.mp3"), track(3, "C.mp3")], 3);
  assert.deepEqual(lists[0].tracks.map((t) => t.id), [1, 2, 3]);
  const before = lists;
  assert.deepEqual(addTracksToPlaylist(lists, "pl-1", [track(1, "A.mp3")], 4), before);
});

test("rename, delete, add, remove and reorder change only the selected list", () => {
  let lists = createPlaylist([], "Primera", { id: "pl-1", now: 1 }).playlists;
  lists = createPlaylist(lists, "Segunda", { id: "pl-2", now: 2 }).playlists;
  lists = addTracksToPlaylist(lists, "pl-1", [track(1, "A.mp3"), track(2, "B.mp3"), track(3, "C.mp3")], 3);
  lists = addTracksToPlaylist(lists, "pl-2", [track(4, "D.mp3")], 4);
  lists = renamePlaylist(lists, "pl-1", "  Renombrada  ", 5);
  assert.equal(lists.find((p) => p.id === "pl-1")?.name, "Renombrada");
  assert.equal(lists.find((p) => p.id === "pl-1")?.updatedAt, 5);
  assert.equal(lists.find((p) => p.id === "pl-2")?.name, "Segunda");
  lists = movePlaylistTrack(lists, "pl-1", 2, 0, 6);
  assert.deepEqual(lists[0].tracks.map((t) => t.id), [3, 1, 2]);
  lists = movePlaylistTrack(lists, "pl-1", 0, 99, 7);
  assert.deepEqual(lists[0].tracks.map((t) => t.id), [1, 2, 3]);
  lists = removePlaylistTrack(lists, "pl-1", 1, 8);
  assert.deepEqual(lists[0].tracks.map((t) => t.id), [1, 3]);
  assert.deepEqual(lists.find((p) => p.id === "pl-2")?.tracks.map((t) => t.id), [4]);
  lists = deletePlaylist(lists, "pl-1");
  assert.deepEqual(lists.map((p) => p.id), ["pl-2"]);
});

test("M3U export writes #EXTM3U, #EXTINF, O2 ID and O2 path; import reads them back", () => {
  let lists = createPlaylist([], "Viaje", { id: "pl-1" }).playlists;
  const tracks = [
    { ...track(11, "01 Mañana.mp3"), title: "Mañana", artist: "Los Ejemplos", duration: 215.4 },
    { ...track(12, "Sin etiqueta.mp3"), title: null, artist: null, duration: null, path: null },
  ];
  lists = addTracksToPlaylist(lists, "pl-1", tracks);
  const m3u = toM3u(lists[0]);
  assert.equal(
    m3u,
    [
      "#EXTM3U",
      "#EXTINF:215,Los Ejemplos - Mañana",
      "#CUMULO-ID:11",
      "/Música/01 Mañana.mp3",
      "#EXTINF:-1,Sin etiqueta",
      "#CUMULO-ID:12",
      "/Sin etiqueta.mp3",
      "",
    ].join("\n"),
  );
  const parsed = parseM3u(m3u);
  assert.equal(parsed.ignored, 0);
  assert.equal(parsed.entries.length, 2);
  assert.deepEqual(parsed.entries[0], { path: "/Música/01 Mañana.mp3", duration: 215, title: "Los Ejemplos - Mañana", id: 11 });
  assert.deepEqual(parsed.entries[1], { path: "/Sin etiqueta.mp3", duration: null, title: "Sin etiqueta", id: 12 });
});

test("import matches by O2 ID first, then path, then a unique file name, and reports invalid entries", () => {
  const tracks = [
    track(1, "Uno.mp3", { path: "/Música/Uno.mp3" }),
    track(2, "Dos.mp3", { path: "/Música/Álbum/Dos.mp3" }),
    track(3, "Mismo.mp3", { path: "/A/Mismo.mp3" }),
    track(4, "Mismo.mp3", { path: "/B/Mismo.mp3" }),
  ];
  const m3u = [
    "\uFEFF#EXTM3U",
    "#EXTINF:200,Artista - Uno",
    "#CUMULO-ID:1",
    "/otra/ruta/que-no-existe.mp3",
    "#EXTINF:100,Dos",
    "D:\\Musica\\Dos.mp3",
    "/B/Mismo.mp3",
    "Mismo.mp3",
    "no-existe.mp3",
    "#EXTINF:50,Comentario colgando sin ruta",
  ].join("\r\n");
  const parsed = parseM3u(m3u);
  assert.equal(parsed.entries.length, 5);
  assert.equal(parsed.ignored, 1);
  const resolved = resolveM3u(parsed.entries, tracks);
  assert.deepEqual(resolved.tracks.map((t) => t.id), [1, 2, 4]);
  assert.deepEqual(resolved.unmatched, ["Mismo.mp3", "no-existe.mp3"]);
  // A broken path with a control character is ignored rather than imported.
  assert.equal(parseM3u("#EXTM3U\n/a\u0000b.mp3\n").ignored, 1);
});

test("import names a playlist after its file and the title falls back to the file name", () => {
  assert.equal(playlistNameFromPath("/Users/usuario/Música/Favoritas 2026.m3u8"), "Favoritas 2026");
  assert.equal(playlistNameFromPath("C:\\Listas\\Rock.M3U"), "Rock");
  assert.equal(playlistNameFromPath("/tmp/.m3u"), "Lista importada");
  assert.equal(playlistTrackTitle({ title: null, name: "03 Noche.mp3" }), "03 Noche");
  assert.equal(playlistTrackTitle({ title: "Noche", name: "03.mp3" }), "Noche");
});
