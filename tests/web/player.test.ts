// When the music player gives up on songs that won't play (`npm run
// test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { afterFailure } from "../../src/player.ts";

test("a song that fails gives way to the next one", () => {
  assert.equal(afterFailure(1, 12), "next");
  assert.equal(afterFailure(2, 12), "next");
  assert.equal(afterFailure(11, 12), "next");
});

test("once every song has failed in turn it stops, saying that none plays", () => {
  assert.equal(afterFailure(12, 12), "none");
  assert.equal(afterFailure(2, 2), "none");
});

test("a whole round is never followed by another", () => {
  // As the songs fail one after another, with none playing in between.
  const songs = 4;
  const outcomes = [1, 2, 3, 4].map((failed) => afterFailure(failed, songs));
  assert.deepEqual(outcomes, ["next", "next", "next", "none"]);
  // Nothing has played since: «siguiente» tries one song, not all again.
  assert.equal(afterFailure(5, songs), "stop");
  assert.equal(afterFailure(40, songs), "stop");
});

test("the only song stops at once, by its name", () => {
  assert.equal(afterFailure(1, 1), "stop");
  assert.equal(afterFailure(2, 1), "stop");
});

test("with no songs left there is nothing to go on to", () => {
  assert.equal(afterFailure(1, 0), "stop");
});

// ---------- Repeat, shuffle, what comes next ----------

import {
  mergeOrder,
  moveItem,
  nextRepeat,
  parsePlayback,
  parsePrefs,
  preloadDue,
  resumeAt,
  shuffled,
  spaceToggles,
  stepBack,
  stepForward,
} from "../../src/player.ts";

test("the repeat button goes through no, the list, this song, and back", () => {
  assert.equal(nextRepeat("off"), "all");
  assert.equal(nextRepeat("all"), "one");
  assert.equal(nextRepeat("one"), "off");
});

/** A random source that always says the same (for a fixed order). */
const fixed = (values: number[]) => {
  let at = 0;
  return () => values[at++ % values.length];
};

test("shuffle keeps every song once, the chosen one first", () => {
  const songs = [10, 11, 12, 13, 14, 15];
  for (const first of [0, 3, 5]) {
    const order = shuffled(songs, first, fixed([0.9, 0.1, 0.5, 0.3, 0.7]));
    assert.equal(order[0], songs[first]);
    assert.deepEqual([...order].sort(), [...songs].sort());
  }
  // With none chosen, all of them in some order.
  assert.deepEqual([...shuffled(songs, null)].sort(), [...songs].sort());
  assert.deepEqual(shuffled([], null), []);
  assert.deepEqual(shuffled([7], 0), [7]);
});

test("shuffle doesn't change the list it is given", () => {
  const songs = [1, 2, 3, 4];
  shuffled(songs, 2);
  assert.deepEqual(songs, [1, 2, 3, 4]);
});

test("a song that ends gives way to the next one of the list", () => {
  assert.deepEqual(stepForward({ index: 0, length: 3, queued: 0, repeat: "off", ended: true }), { to: "list", index: 1, play: true });
  // Nothing played yet from the list (a song of the queue first).
  assert.deepEqual(stepForward({ index: -1, length: 3, queued: 0, repeat: "off", ended: true }), { to: "list", index: 0, play: true });
});

test("at the end of a list that doesn't repeat, back to its first song, paused", () => {
  assert.deepEqual(stepForward({ index: 2, length: 3, queued: 0, repeat: "off", ended: true }), { to: "list", index: 0, play: false });
  // «Siguiente» on the last song does the same.
  assert.deepEqual(stepForward({ index: 2, length: 3, queued: 0, repeat: "off", ended: false }), { to: "list", index: 0, play: false });
});

test("repeating the list goes round", () => {
  assert.deepEqual(stepForward({ index: 2, length: 3, queued: 0, repeat: "all", ended: true }), { to: "list", index: 0, play: true });
  // A list of one song, again and again.
  assert.deepEqual(stepForward({ index: 0, length: 1, queued: 0, repeat: "all", ended: true }), { to: "list", index: 0, play: true });
});

test("repeating one song holds when it ends, not with «Siguiente»", () => {
  assert.deepEqual(stepForward({ index: 1, length: 3, queued: 2, repeat: "one", ended: true }), { to: "same" });
  assert.deepEqual(stepForward({ index: 1, length: 3, queued: 0, repeat: "one", ended: false }), { to: "list", index: 2, play: true });
  assert.deepEqual(stepForward({ index: 1, length: 3, queued: 2, repeat: "one", ended: false }), { to: "queue" });
});

test("«A continuación» goes before the rest of the list, whatever its repeat", () => {
  for (const repeat of ["off", "all"] as const) {
    assert.deepEqual(stepForward({ index: 0, length: 3, queued: 1, repeat, ended: true }), { to: "queue" });
    assert.deepEqual(stepForward({ index: 2, length: 3, queued: 1, repeat, ended: true }), { to: "queue" });
  }
  // Only a queue, no list: the queue, then nowhere.
  assert.deepEqual(stepForward({ index: -1, length: 0, queued: 1, repeat: "off", ended: true }), { to: "queue" });
  assert.deepEqual(stepForward({ index: -1, length: 0, queued: 0, repeat: "all", ended: true }), { to: "none" });
});

test("«Anterior» goes to the start of the song past its first 3 seconds", () => {
  assert.deepEqual(stepBack({ index: 2, length: 3, repeat: "off", fromQueue: false, elapsed: 12 }), { to: "same" });
  assert.deepEqual(stepBack({ index: 2, length: 3, repeat: "off", fromQueue: false, elapsed: 1 }), { to: "list", index: 1, play: true });
});

test("«Anterior» on the first song: the last one if the list repeats, else its start", () => {
  assert.deepEqual(stepBack({ index: 0, length: 3, repeat: "off", fromQueue: false, elapsed: 0 }), { to: "same" });
  assert.deepEqual(stepBack({ index: 0, length: 3, repeat: "one", fromQueue: false, elapsed: 0 }), { to: "same" });
  assert.deepEqual(stepBack({ index: 0, length: 3, repeat: "all", fromQueue: false, elapsed: 0 }), { to: "list", index: 2, play: true });
});

test("«Anterior» from a song of the queue goes back to the list's", () => {
  assert.deepEqual(stepBack({ index: 1, length: 3, repeat: "off", fromQueue: true, elapsed: 0 }), { to: "list", index: 1, play: true });
  // None of the list had played: the start of this one.
  assert.deepEqual(stepBack({ index: -1, length: 3, repeat: "off", fromQueue: true, elapsed: 0 }), { to: "same" });
});

test("the next song loads ahead in the last 30 seconds, of a known length", () => {
  assert.equal(preloadDue(10, 200), false);
  assert.equal(preloadDue(170, 200), true);
  assert.equal(preloadDue(199.9, 200), true);
  // A song shorter than that: from the start.
  assert.equal(preloadDue(0, 20), true);
  assert.equal(preloadDue(10, Infinity), false);
  assert.equal(preloadDue(10, Number.NaN), false);
});

test("a song of «A continuación» moves up and down, never out of the list", () => {
  assert.deepEqual(moveItem(["a", "b", "c"], 2, 0), ["c", "a", "b"]);
  assert.deepEqual(moveItem(["a", "b", "c"], 0, 1), ["b", "a", "c"]);
  assert.deepEqual(moveItem(["a", "b", "c"], 0, 9), ["b", "c", "a"]);
  assert.deepEqual(moveItem(["a", "b", "c"], 1, -1), ["b", "a", "c"]);
  assert.deepEqual(moveItem(["a", "b", "c"], 5, 0), ["a", "b", "c"]);
});

test("the list asked for again keeps its order, without the songs gone, with the new ones last", () => {
  // Shuffled as 3, 1, 4, 2; 4 was deleted and 5 uploaded since.
  assert.deepEqual(mergeOrder([3, 1, 4, 2], [1, 2, 3, 5]), [3, 1, 2, 5]);
  assert.deepEqual(mergeOrder([], [1, 2]), [1, 2]);
  assert.deepEqual(mergeOrder([1, 1, 2], [1, 2]), [1, 2]);
});

// ---------- What is kept between runs ----------

test("the player's settings, kept or by default", () => {
  assert.deepEqual(parsePrefs(null), { volume: 1, muted: false, shuffle: false, repeat: "off" });
  assert.deepEqual(parsePrefs("no es JSON"), { volume: 1, muted: false, shuffle: false, repeat: "off" });
  assert.deepEqual(parsePrefs('{"volume":0.4,"muted":true,"shuffle":true,"repeat":"one"}'), {
    volume: 0.4,
    muted: true,
    shuffle: true,
    repeat: "one",
  });
  // Out of range or unknown: within range, or the default.
  assert.deepEqual(parsePrefs('{"volume":7,"repeat":"siempre","shuffle":"sí"}'), { volume: 1, muted: false, shuffle: false, repeat: "off" });
  assert.equal(parsePrefs('{"volume":-1}').volume, 0);
});

test("what was playing is read back only when whole", () => {
  const saved = {
    service: "o2",
    phone: "+34600000000",
    source: { kind: "music-album", album: "mareas" },
    name: "el álbum «Mareas»",
    order: [7, 5, 6],
    last: 5,
    current: 9,
    fromQueue: true,
    time: 64.5,
    queue: [9, 9],
  };
  assert.deepEqual(parsePlayback(JSON.stringify(saved)), saved);
  assert.equal(parsePlayback(null), null);
  assert.equal(parsePlayback("[]"), null);
  assert.equal(parsePlayback(JSON.stringify({ ...saved, source: { kind: "otra" } })), null);
  assert.equal(parsePlayback(JSON.stringify({ ...saved, order: ["5"] })), null);
  assert.equal(parsePlayback(JSON.stringify({ ...saved, current: null })), null);
  // What can be mended is: no song of the list yet, a time below zero, no queue, no name.
  const mended = parsePlayback(JSON.stringify({ ...saved, last: "5", time: -3, queue: undefined, name: 3 }));
  assert.equal(mended?.last, null);
  assert.equal(mended?.time, 0);
  assert.deepEqual(mended?.queue, []);
  assert.equal(mended?.name, "");
  assert.deepEqual(parsePlayback(JSON.stringify({ ...saved, source: { kind: "ids", ids: [1, 2] } }))?.source, { kind: "ids", ids: [1, 2] });
});

test("an artist's and a genre's list are read back by their key", () => {
  const saved = {
    service: "o2",
    phone: null,
    source: { kind: "music-artist", artist: "los ejemplos" },
    name: "el artista «Los Ejemplos»",
    order: [],
    last: 5,
    current: 5,
    fromQueue: false,
    time: 12,
    queue: [],
  };
  assert.deepEqual(parsePlayback(JSON.stringify(saved)), saved);
  assert.deepEqual(parsePlayback(JSON.stringify({ ...saved, source: { kind: "music-genre", genre: "rock" } }))?.source, {
    kind: "music-genre",
    genre: "rock",
  });
  // The empty key is «Sin artista» / «Sin género», still a valid source.
  assert.deepEqual(parsePlayback(JSON.stringify({ ...saved, source: { kind: "music-artist", artist: "" } }))?.source, {
    kind: "music-artist",
    artist: "",
  });
  assert.equal(parsePlayback(JSON.stringify({ ...saved, source: { kind: "music-artist", artist: 3 } })), null);
  assert.equal(parsePlayback(JSON.stringify({ ...saved, source: { kind: "music-genre", genre: null } })), null);
});

test("opened again, a song that had (nearly) ended starts over", () => {
  assert.equal(resumeAt(64, 230), 64);
  assert.equal(resumeAt(229, 230), 0);
  assert.equal(resumeAt(64, null), 64);
  assert.equal(resumeAt(Number.NaN, 230), 0);
});

// ---------- Space ----------

test("Space plays and pauses where it does nothing else, with a song in the player", () => {
  const at = { listAction: "nothing" as const, target: "list" as const, song: true, covered: false, repeat: false };
  assert.equal(spaceToggles(at), true);
  // The focus nowhere in particular (on the page).
  assert.equal(spaceToggles({ ...at, listAction: "own", target: "other" }), true);
});

test("Space stays a control's, a preview's, and nothing at all over the window", () => {
  const at = { listAction: "nothing" as const, target: "list" as const, song: true, covered: false, repeat: false };
  // A button, a checkbox, a select, the player's own buttons.
  assert.equal(spaceToggles({ ...at, listAction: "own", target: "control" }), false);
  // A photo selected: Quick Look's preview, as before.
  assert.equal(spaceToggles({ ...at, listAction: "preview" }), false);
  // A dialog, a menu, the viewer or the slideshow open.
  assert.equal(spaceToggles({ ...at, covered: true }), false);
  // No song in the player, or the key held down.
  assert.equal(spaceToggles({ ...at, song: false }), false);
  assert.equal(spaceToggles({ ...at, repeat: true }), false);
});
