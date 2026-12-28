import assert from "node:assert/strict";
import { test } from "node:test";

import { keepable, parseWhere, type Visited, type Where } from "../../src-ios/where.ts";

const folder = (name: string): Visited => ({
  route: { screen: "folder", place: { title: name, id: 7, path: `/${name}`, virtual: null } },
  scroll: 120,
});

test("se guarda hasta la primera pantalla que no se vuelve a abrir, y sin enlaces firmados", () => {
  const root: Visited = { route: null, scroll: 40 };
  const search: Visited = { route: null, scroll: 0 };
  assert.deepEqual(keepable([root, folder("Viajes"), search, folder("Roma")]), [root, folder("Viajes")]);

  const entry = { key: "label:1", name: "Ana", files: 3, size: 0, thumbnail: "https://x/1", preview: "https://x/2", face: { x: 0, y: 0, w: 1, h: 1 } };
  const [, label] = keepable([root, { route: { screen: "label", entry, name: "Ana" }, scroll: 0 }]);
  assert.deepEqual(label.route, { screen: "label", entry: { key: "label:1", name: "Ana", files: 3, size: 0 }, name: "Ana" });
  assert.equal(entry.thumbnail, "https://x/1", "la de la pantalla no se toca");
});

test("al día siguiente, o con algo que no se entiende, se empieza de cero", () => {
  const where: Where = { at: 1_000, tab: "files", stacks: { files: [{ route: null, scroll: 0 }, folder("Viajes")] } };
  assert.deepEqual(parseWhere(JSON.stringify(where), 2_000), where);
  assert.equal(parseWhere(JSON.stringify(where), 1_000 + 25 * 3_600_000), null);
  assert.equal(parseWhere(null), null);
  assert.equal(parseWhere("{no es json"), null);
  assert.equal(parseWhere(JSON.stringify({ ...where, tab: "otra" }), 2_000), null);
  assert.equal(parseWhere(JSON.stringify({ tab: "files", stacks: {} }), 2_000), null, "sin fecha");
});
