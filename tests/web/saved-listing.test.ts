// A listing the backend had saved: when it is asked for again on its own
// (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  SAVED_LISTING_NOTICE,
  SAVED_LISTING_RETRY_MS,
  SAVED_LISTING_FAILED,
  SavedRefreshes,
  isSavedNotice,
} from "../../src/saved-listing.ts";

test("a saved listing is asked for again the first time", () => {
  const saved = new SavedRefreshes();
  assert.equal(saved.plan("/Viajes", 1_000), "refresh");
});

test("one that was just asked for keeps its notice, until the wait is over", () => {
  const saved = new SavedRefreshes();
  saved.ask("/Viajes", 1_000);
  assert.equal(saved.plan("/Viajes", 1_001), "notice");
  assert.equal(saved.plan("/Viajes", 1_000 + SAVED_LISTING_RETRY_MS - 1), "notice");
  assert.equal(saved.plan("/Viajes", 1_000 + SAVED_LISTING_RETRY_MS), "refresh");
});

test("each view has its own wait", () => {
  const saved = new SavedRefreshes();
  saved.ask("/Viajes", 1_000);
  assert.equal(saved.plan("/Casa", 1_500), "refresh");
});

test("a listing afresh ends the wait", () => {
  const saved = new SavedRefreshes();
  saved.ask("/Viajes", 1_000);
  saved.done("/Viajes");
  assert.equal(saved.plan("/Viajes", 1_100), "refresh");
});

test("a clock that went back doesn't hold a view back", () => {
  const saved = new SavedRefreshes();
  saved.ask("/Viajes", 50_000);
  assert.equal(saved.plan("/Viajes", 10_000), "refresh");
});

test("without a session nothing is asked for", () => {
  const saved = new SavedRefreshes();
  assert.equal(saved.plan("/Viajes", 1_000, false), "notice");
});

test("views that were left long ago are forgotten, not collected", () => {
  const saved = new SavedRefreshes();
  for (let i = 0; i < 200; i++) saved.ask(`/carpeta ${i}`, i);
  saved.ask("/ahora", 10 * SAVED_LISTING_RETRY_MS);
  // The old ones are gone: asked for again at once.
  assert.equal(saved.plan("/carpeta 0", 10 * SAVED_LISTING_RETRY_MS + 1), "refresh");
  assert.equal(saved.plan("/ahora", 10 * SAVED_LISTING_RETRY_MS + 1), "notice");
});

test("both notices are told apart from other warnings", () => {
  assert.ok(isSavedNotice(SAVED_LISTING_NOTICE));
  assert.ok(isSavedNotice(SAVED_LISTING_FAILED));
  assert.ok(!isSavedNotice("Hay más resultados de los que se muestran."));
});
