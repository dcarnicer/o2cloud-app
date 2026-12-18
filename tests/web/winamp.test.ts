// The Winamp view's pure parts (`npm run test:web`): what Webamp's playlist
// shows and how it is edited, the equalizer's scale, the file's data for the
// main window and the settings kept.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_WINAMP_PREFS,
  EQ_BANDS,
  currentSlotKey,
  parseWinampPrefs,
  playlistEdit,
  playlistSlots,
  sliderDb,
  slotKeyOf,
  slotUrl,
  webampQuality,
} from "../../src/winamp.ts";

const song = (id: number) => ({ id });
const list = [song(1), song(2), song(3), song(4)];

// ---------- The playlist ----------

test("the playlist is the list in the order it plays", () => {
  const slots = playlistSlots({ list, index: 1, current: list[1], fromQueue: false, queue: [] });
  assert.deepEqual(
    slots.map((slot) => slot.key),
    ["l0-1", "l1-2", "l2-3", "l3-4"],
  );
  assert.equal(currentSlotKey({ list, index: 1, current: list[1], fromQueue: false }), "l1-2");
});

test("«A continuación» goes after the song playing", () => {
  const queue = [
    { key: 7, track: song(9) },
    { key: 8, track: song(1) },
  ];
  const slots = playlistSlots({ list, index: 1, current: list[1], fromQueue: false, queue });
  assert.deepEqual(
    slots.map((slot) => slot.key),
    ["l0-1", "l1-2", "q7", "q8", "l2-3", "l3-4"],
  );
  // The same song twice (in the list and the queue) has two rows.
  assert.deepEqual(
    slots.map((slot) => slot.track.id),
    [1, 2, 9, 1, 3, 4],
  );
});

test("a song of «A continuación» playing has its own row after the list's last", () => {
  const queue = [{ key: 3, track: song(8) }];
  const input = { list, index: 0, current: song(9), fromQueue: true, queue };
  assert.deepEqual(
    playlistSlots(input).map((slot) => slot.key),
    ["l0-1", "c-9", "q3", "l1-2", "l2-3", "l3-4"],
  );
  assert.equal(currentSlotKey(input), "c-9");
  // Before any song of the list.
  const first = { list, index: -1, current: song(9), fromQueue: true, queue: [] };
  assert.deepEqual(
    playlistSlots(first).map((slot) => slot.key),
    ["c-9", "l0-1", "l1-2", "l2-3", "l3-4"],
  );
});

test("no row plays when nothing does, or the list moved under the song", () => {
  assert.equal(currentSlotKey({ list, index: -1, current: null, fromQueue: false }), null);
  assert.equal(currentSlotKey({ list, index: 2, current: song(1), fromQueue: false }), null);
  assert.deepEqual(playlistSlots({ list: [], index: -1, current: null, fromQueue: false, queue: [] }), []);
});

test("the playlist changes as little as it can", () => {
  // The next song: «A continuación» moves one row down.
  assert.deepEqual(playlistEdit(["l0-1", "q1", "l1-2", "l2-3"], ["l0-1", "l1-2", "q1", "l2-3"]), {
    at: 1,
    remove: 2,
    insert: ["l1-2", "q1"],
  });
  // A song added to «A continuación».
  assert.deepEqual(playlistEdit(["l0-1", "l1-2"], ["l0-1", "q5", "l1-2"]), { at: 1, remove: 0, insert: ["q5"] });
  // Nothing changed.
  assert.deepEqual(playlistEdit(["a", "b"], ["a", "b"]), { at: 2, remove: 0, insert: [] });
  // Another list.
  assert.deepEqual(playlistEdit(["a", "b"], ["c"]), { at: 0, remove: 2, insert: ["c"] });
  assert.deepEqual(playlistEdit([], ["a", "b"]), { at: 0, remove: 0, insert: ["a", "b"] });
  assert.deepEqual(playlistEdit(["a", "b"], []), { at: 0, remove: 2, insert: [] });
  // Repeated keys at both ends don't overlap.
  assert.deepEqual(playlistEdit(["a"], ["a", "a"]), { at: 1, remove: 0, insert: ["a"] });
});

test("applying the edit gives the new playlist", () => {
  const cases: [string[], string[]][] = [
    [["l0-1", "q1", "l1-2", "l2-3"], ["l0-1", "l1-2", "q1", "l2-3"]],
    [["x", "y", "z"], ["y", "z", "x"]],
    [["a", "b", "c", "d"], ["a", "d"]],
    [[], []],
  ];
  for (const [from, to] of cases) {
    const { at, remove, insert } = playlistEdit(from, to);
    assert.deepEqual([...from.slice(0, at), ...insert, ...from.slice(at + remove)], to);
  }
});

test("a row's URL carries its key, and only ours are read", () => {
  for (const key of ["l12-345", "q7", "c-9"]) assert.equal(slotKeyOf(slotUrl(key)), key);
  assert.equal(slotKeyOf("https://cloud.o2online.es/song.mp3"), null);
  assert.equal(slotKeyOf("blob:abc"), null);
  assert.equal(slotKeyOf("cumulo-slot:"), null);
  assert.equal(slotKeyOf("cumulo-slot:%E0%A4%A"), null);
});

// ---------- The file and the equalizer ----------

test("the main window shows the file's real bitrate, rate and channels", () => {
  const quality = {
    format: "FLAC",
    codec: "FLAC",
    bits: 16,
    sample_rate: 44100,
    bitrate_kbps: 912.4,
    channels: 2,
    lossless: true,
  };
  assert.deepEqual(webampQuality(quality), { bitrate: 912400, sampleRate: 44100, numberOfChannels: 2 });
  assert.deepEqual(webampQuality(null), { bitrate: null, sampleRate: null, numberOfChannels: null });
  assert.deepEqual(webampQuality({ ...quality, bitrate_kbps: null, sample_rate: null, channels: 1 }), {
    bitrate: null,
    sampleRate: null,
    numberOfChannels: 1,
  });
});

test("the equalizer's sliders go from -12 to +12 dB, 50 flat", () => {
  assert.equal(sliderDb(50), 0);
  assert.equal(sliderDb(0), -12);
  assert.equal(sliderDb(100), 12);
  assert.equal(sliderDb(75), 6);
  assert.equal(sliderDb(150), 12);
  assert.equal(sliderDb(Number.NaN), 0);
  assert.equal(EQ_BANDS.length, 10);
});

test("the settings kept are read defensively", () => {
  assert.deepEqual(parseWinampPrefs(null), DEFAULT_WINAMP_PREFS);
  assert.deepEqual(parseWinampPrefs("not json"), DEFAULT_WINAMP_PREFS);
  assert.deepEqual(parseWinampPrefs("[1,2]"), DEFAULT_WINAMP_PREFS);
  const saved = { eqOn: false, preamp: 70, bands: [0, 100, 50, 51.6, "x"], balance: -300, doubled: true };
  assert.deepEqual(parseWinampPrefs(JSON.stringify(saved)), {
    eqOn: false,
    preamp: 70,
    bands: [0, 100, 50, 52, 50, 50, 50, 50, 50, 50],
    balance: -100,
    doubled: true,
  });
});
