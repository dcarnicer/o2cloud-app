// People's faces: the square around each, and their links in CSS.
import { test } from "node:test";
import assert from "node:assert/strict";
import { cssUrl, faceSquare } from "../../src/faces.ts";

test("a face's square is 2.4 times it, centred on it", () => {
  const square = faceSquare({ x: 0.45, y: 0.45, w: 0.1, h: 0.1 }, 1000, 1000);
  assert.ok(Math.abs(square.w - 0.24) < 1e-9);
  assert.ok(Math.abs(square.x - 0.38) < 1e-9);
  assert.ok(Math.abs(square.y - 0.38) < 1e-9);
});

test("near an edge, the square stays inside the picture", () => {
  const square = faceSquare({ x: 0, y: 0.9, w: 0.1, h: 0.1 }, 1000, 1000);
  assert.equal(square.x, 0);
  assert.ok(Math.abs(square.y + square.h - 1) < 1e-9);
  // Never larger than the picture's short side.
  const big = faceSquare({ x: 0, y: 0, w: 0.9, h: 0.9 }, 1600, 900);
  assert.ok(Math.abs(big.h - 1) < 1e-9);
  assert.ok(Math.abs(big.w - 900 / 1600) < 1e-9);
});

test("a signed link goes into CSS as it is", () => {
  const link = "https://cloud.o2online.es/sapi/download/picture?action=get&k=a%2Fb%3D";
  assert.equal(cssUrl(link), `url("${link}")`);
  // Only what would end the string is escaped.
  assert.equal(cssUrl('a"b\\c'), 'url("a\\"b\\\\c")');
  assert.equal(cssUrl("a\nb"), 'url("ab")');
});
