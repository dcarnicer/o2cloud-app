// «Mostrar en su carpeta»: what each listing of the file's folder leads to
// (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { revealStep, type RevealSeen } from "../../src/reveal.ts";

const seen = (over: Partial<RevealSeen>): RevealSeen => ({
  found: false,
  camera: false,
  media: false,
  fresh: false,
  askedFresh: false,
  told: false,
  ...over,
});

test("a file the listing has is chosen, kept or afresh", () => {
  assert.equal(revealStep(seen({ found: true })), "select");
  assert.equal(revealStep(seen({ found: true, fresh: true, askedFresh: true, told: true })), "select");
});

test("a kept listing without the file has the folder listed afresh, once", () => {
  // What the owner saw on 10 Dec 2026: the folder's listing kept from when
  // it was made, without the file uploaded to it since.
  assert.equal(revealStep(seen({})), "again");
  // Another kept one comes meanwhile: the one afresh is on its way.
  assert.equal(revealStep(seen({ askedFresh: true })), "wait");
});

test("listed afresh without the file: said once, and still waited for", () => {
  assert.equal(revealStep(seen({ fresh: true, askedFresh: true })), "missing");
  // «Recargar» again: not said again (if it comes, it's chosen).
  assert.equal(revealStep(seen({ fresh: true, askedFresh: true, told: true })), "wait");
  // «Recargar» before the app asked: the same.
  assert.equal(revealStep(seen({ fresh: true })), "missing");
});

test("a photo the root doesn't list goes on to Cámara; anything else once the root is listed afresh", () => {
  assert.equal(revealStep(seen({ camera: true, media: true })), "camera");
  assert.equal(revealStep(seen({ camera: true, media: true, fresh: true })), "camera");
  // A document at the root, the root's listing a kept one: the root afresh first.
  assert.equal(revealStep(seen({ camera: true })), "again");
  assert.equal(revealStep(seen({ camera: true, fresh: true, askedFresh: true })), "camera");
  // Not the root (or no Cámara): the folder afresh, as any.
  assert.equal(revealStep(seen({ media: true })), "again");
});
