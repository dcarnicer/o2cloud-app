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
