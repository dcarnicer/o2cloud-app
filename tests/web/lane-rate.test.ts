// The speed Actividad says of small files going up two at a time (`npm run
// test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { LaneRate } from "../../src/lane-rate.ts";

const MB = 1_000_000;

/** Files of 9 MB, two at a time: each sent in 1 s, and O2 takes 1 s more to
 * answer. Ends at `seconds`, looking at the speed ten times a second. */
function photos(lane: LaneRate, seconds: number): number[] {
  const rates: number[] = [];
  for (let tick = 0; tick <= seconds * 10; tick++) {
    const now = 1000 + tick * 100;
    for (const slot of [0, 1]) {
      // The second one goes half a file behind.
      const at = tick - slot * 10;
      if (at < 0) continue;
      const file = `${slot}-${Math.floor(at / 20)}`;
      const step = at % 20;
      if (step === 0 && at > 0) lane.end(`${slot}-${at / 20 - 1}`, 9 * MB, now);
      lane.note(file, Math.min(step / 10, 1) * 9 * MB, now);
    }
    rates.push(lane.rate(now));
  }
  return rates;
}

test("two small files at a time have one steady speed", () => {
  // Past the first moments: what the lane sends, whichever file does.
  const steady = photos(new LaneRate(), 40).slice(100);
  for (const rate of steady) assert.ok(rate > 8 * MB && rate < 10 * MB, String(rate));
});

test("it says nothing until a file has ended, nor with too little to look at", () => {
  const lane = new LaneRate();
  lane.note("a", 0, 1000);
  lane.note("a", 5 * MB, 4000);
  // One that goes on has its own speed.
  assert.equal(lane.rate(4000), 0);
  const quick = new LaneRate();
  quick.note("a", 0, 1000);
  quick.end("a", MB, 1200);
  assert.equal(quick.rate(1200), 0);
  assert.equal(quick.rate(3000), MB / 2);
});

test("long after the last one ended, the one that goes on says its own", () => {
  const lane = new LaneRate();
  lane.note("a", 0, 1000);
  lane.note("big", 0, 1000);
  lane.end("a", MB, 3000);
  assert.ok(lane.rate(3000) > 0);
  lane.note("big", 50 * MB, 14_000);
  assert.equal(lane.rate(14_000), 0);
});

test("only what is sent counts: not what was there, nor a new attempt", () => {
  const lane = new LaneRate();
  // One that resumes, one O2 had already, and one that starts over.
  lane.note("resumed", 100 * MB, 1000);
  lane.note("there", 0, 1000);
  lane.end("there", 0, 1500);
  lane.note("resumed", 104 * MB, 3000);
  assert.equal(lane.rate(3000), 2 * MB);
  lane.note("resumed", 0, 3000);
  assert.equal(lane.rate(3000), 2 * MB);
  // Never seen to send: O2 had it, or it failed before.
  lane.end("other", 50 * MB, 3000);
  assert.equal(lane.rate(3000), 2 * MB);
});

test("after a pause it starts anew", () => {
  const lane = new LaneRate();
  photos(lane, 20);
  lane.clear();
  assert.equal(lane.rate(21_100), 0);
  lane.note("a", 0, 60_000);
  lane.end("a", 4 * MB, 62_000);
  assert.equal(lane.rate(62_000), 2 * MB);
});
