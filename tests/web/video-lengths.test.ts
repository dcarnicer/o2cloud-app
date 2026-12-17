// The length of each video: when the service is asked (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { VIDEO_LENGTHS_EVERY_MS, VIDEO_LENGTHS_RETRY_MS, VideoLengths } from "../../src/video-lengths.ts";

test("what was kept is asked for first, once, and the service only for videos it doesn't know", () => {
  const lengths = new VideoLengths();
  assert.equal(lengths.step([1, 2], 0), "kept");
  lengths.askKept();
  // While it is on its way the service isn't asked: it may be all there is to know.
  assert.equal(lengths.step([1, 2], 1), "none");
  lengths.keptAnswered();
  assert.equal(lengths.step([1, 2], 1), "ask");
  assert.ok(lengths.add([{ id: 1, duration: 12 }, { id: 2, duration: null }]));
  assert.equal(lengths.length(1), 12);
  assert.equal(lengths.length(2), undefined);
  // Both were told of: nothing to ask, and the one with no length isn't asked for again.
  assert.equal(lengths.step([1, 2], 2), "none");
});

test("a video that came after the last time is asked for, once, and not often", () => {
  const lengths = new VideoLengths();
  lengths.askKept();
  lengths.keptAnswered();
  lengths.add([{ id: 1, duration: 5 }]);
  assert.equal(lengths.step([1, 9], 1_000), "ask");
  lengths.ask(1_000);
  // On its way: not another.
  assert.equal(lengths.step([1, 9], 1_001), "none");
  lengths.answered();
  lengths.add([{ id: 1, duration: 5 }]);
  // The service doesn't have it yet (uploaded a moment ago): not before the wait is over.
  assert.equal(lengths.step([1, 9], 1_002), "none");
  assert.equal(lengths.step([1, 9], 1_000 + VIDEO_LENGTHS_EVERY_MS - 1), "none");
  assert.equal(lengths.step([1, 9], 1_000 + VIDEO_LENGTHS_EVERY_MS), "ask");
});

test("after a failure it waits longer", () => {
  const lengths = new VideoLengths();
  lengths.askKept();
  lengths.keptAnswered();
  lengths.ask(0);
  lengths.fail();
  assert.equal(lengths.step([3], VIDEO_LENGTHS_EVERY_MS), "none");
  assert.equal(lengths.step([3], VIDEO_LENGTHS_RETRY_MS - 1), "none");
  assert.equal(lengths.step([3], VIDEO_LENGTHS_RETRY_MS), "ask");
});

test("a length that is the same is nothing new, and a shorter than a second is kept", () => {
  const lengths = new VideoLengths();
  assert.ok(lengths.add([{ id: 1, duration: 0.4 }]));
  assert.equal(lengths.length(1), 0.4);
  assert.ok(!lengths.add([{ id: 1, duration: 0.4 }]));
  assert.ok(!lengths.add([{ id: 2, duration: 0 }, { id: 3, duration: null }]));
  assert.equal(lengths.length(2), undefined);
});

test("a clock that went back doesn't hold it off", () => {
  const lengths = new VideoLengths();
  lengths.askKept();
  lengths.keptAnswered();
  lengths.ask(50_000);
  lengths.answered();
  assert.equal(lengths.step([1], 10_000), "ask");
});
