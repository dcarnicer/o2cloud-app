// What the speed limits in Ajustes let through as they are typed.
import { test } from "node:test";
import assert from "node:assert/strict";
import { cleanSpeedText as clean } from "../../src/speed.ts";

test("only a number of MB/s gets typed", () => {
  assert.equal(clean("2,5"), "2,5");
  // A point is a comma, as people in Spain write it.
  assert.equal(clean("2.5"), "2,5");
  // Letters and signs go.
  assert.equal(clean("abc"), "");
  assert.equal(clean("1a2b"), "12");
  assert.equal(clean("10 MB/s"), "10");
  assert.equal(clean("-3"), "3");
  assert.equal(clean(""), "");
});

test("one separator, two decimals, five digits before it", () => {
  assert.equal(clean("3,456"), "3,45");
  assert.equal(clean("1,2,3"), "1,23");
  assert.equal(clean(",5"), "0,5");
  assert.equal(clean("1234567"), "12345");
});
