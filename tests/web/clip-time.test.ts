// How long a video lasts, as the badge says it (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { formatClipTime, playedLength } from "../../src/clip-time.ts";

test("a video of one second says 0:01, and one of less than a second too", () => {
  assert.equal(formatClipTime(1), "0:01");
  assert.equal(formatClipTime(0.98), "0:01");
  assert.equal(formatClipTime(0.4), "0:01");
  assert.equal(formatClipTime(0.001), "0:01");
});

test("minutes and hours", () => {
  assert.equal(formatClipTime(7), "0:07");
  assert.equal(formatClipTime(59.6), "1:00");
  assert.equal(formatClipTime(723), "12:03");
  assert.equal(formatClipTime(3723), "1:02:03");
  assert.equal(formatClipTime(36000), "10:00:00");
});

test("what is no length says 0:00", () => {
  for (const value of [0, -3, NaN, Infinity, -Infinity]) assert.equal(formatClipTime(value), "0:00", String(value));
});

test("the player's own length first, the service's when it has none", () => {
  assert.equal(playedLength(1, 7), 1);
  assert.equal(playedLength(0.4, undefined), 0.4);
  assert.equal(playedLength(NaN, 1), 1);
  assert.equal(playedLength(0, 1), 1);
  assert.equal(playedLength(Infinity, 12), 12);
  assert.equal(playedLength(NaN, undefined), null);
  assert.equal(playedLength(0, 0), null);
});
