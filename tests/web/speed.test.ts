// What the speed limits' boxes in Ajustes let through as they are typed
// (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { cleanSpeedCaret as caret, cleanSpeedText as clean } from "../../src/speed.ts";

test("only a number of MB/s gets typed", () => {
  assert.equal(clean("2,5"), "2,5");
  // A point is the comma, as the limits are shown.
  assert.equal(clean("2.5"), "2,5");
  // Letters, spaces and signs go.
  assert.equal(clean("abc"), "");
  assert.equal(clean("1a2b"), "12");
  assert.equal(clean("10 MB/s"), "10");
  assert.equal(clean("-3"), "3");
  assert.equal(clean("1e3"), "13");
  assert.equal(clean(""), "");
});

test("one separator, two decimals, five digits before it", () => {
  assert.equal(clean("3,456"), "3,45");
  assert.equal(clean("1,2,3"), "1,23");
  assert.equal(clean("1.,5"), "1,5");
  assert.equal(clean(",5"), "0,5");
  assert.equal(clean("1234567"), "12345");
  assert.equal(clean("123456,75"), "12345,75");
});

test("what was clean already stays as it is", () => {
  for (const text of ["", "0", "7", "0,02", "12,5", "99999,99", "3,"]) assert.equal(clean(text), text);
});

test("the caret stays after what came before it", () => {
  // A letter typed in the middle goes; the caret stays where it was.
  assert.equal(caret("12a3", 3), 2);
  // A point typed becomes the comma, the caret after it.
  assert.equal(caret("2.5", 2), 2);
  // A separator first gets its 0: the caret after the comma.
  assert.equal(caret(",5", 1), 2);
  // A sixth digit, or a third decimal, doesn't move it on.
  assert.equal(caret("123456", 6), 5);
  assert.equal(caret("1,234", 5), 4);
  // A pasted text: at its end.
  assert.equal(caret("velocidad: 2.5 MB/s", 19), 3);
  assert.equal(caret("", 0), 0);
});
