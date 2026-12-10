// Where «Mover a…» and «Copiar a…» can take things (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { canGoTo, insideMoved, type MoveSource } from "../../src/move-target.ts";

const root = { id: null, path: "/" };
const viaje = { id: 5, path: "/Viaje" };

/** «destino» (6), in «Viaje», moved. */
const moving: MoveSource = { mode: "move", blockedIds: new Set([6]), blocked: ["/Viaje/destino"], from: "/Viaje" };

test("a folder that goes isn't somewhere to go, nor what is in it", () => {
  assert.ok(insideMoved(moving, 6, "/Viaje/destino"));
  assert.ok(insideMoved(moving, 7, "/Viaje/destino/dentro"));
  assert.ok(!insideMoved(moving, 9, "/Viaje/destino-b"));
  assert.ok(!canGoTo(moving, [root, viaje, { id: 6, path: "/Viaje/destino" }]));
  assert.ok(!canGoTo(moving, [root, viaje, { id: 6, path: "/Viaje/destino" }, { id: 7, path: "/Viaje/destino/dentro" }]));
});

test("by its ID, whatever name a kept listing gives it", () => {
  // Renamed to «carpeta-renombrada» and listed with its old name, or the other way round.
  assert.ok(insideMoved(moving, 6, "/Viaje/otro-nombre"));
  const renamed: MoveSource = { ...moving, blocked: ["/Viaje/carpeta-renombrada"] };
  assert.ok(insideMoved(renamed, 6, "/Viaje/destino"));
  assert.ok(!canGoTo(renamed, [root, viaje, { id: 6, path: "/Viaje/destino" }]));
});

test("moving, not where it all is already; copying, there too («(copia)»)", () => {
  assert.ok(!canGoTo(moving, [root, viaje]));
  assert.ok(canGoTo(moving, [root]));
  assert.ok(canGoTo(moving, [root, viaje, { id: 8, path: "/Viaje/otra" }]));
  const copying: MoveSource = { mode: "copy", blockedIds: new Set(), blocked: [], from: "/Viaje" };
  assert.ok(canGoTo(copying, [root, viaje]));
  // From several folders (a search): any.
  assert.ok(canGoTo({ ...moving, from: null }, [root, viaje]));
});
