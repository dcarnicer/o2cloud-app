// What is asked about the files O2 has in another version (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { conflictFolder, conflictQuestion, groupConflicts } from "../../src/upload-conflicts.ts";

const conflict = (local: string, name: string, size: number, zip = false) => ({
  local,
  name,
  size,
  zip,
  modified: "2026-12-01T10:00:00Z",
  cloud: { size: size + 1, modified: "2026-11-01T10:00:00Z" },
});
const ask = (conflicts: ReturnType<typeof conflict>[]) => conflictQuestion(groupConflicts(conflicts), "/Copias", "O2");

test("each file has its box", () => {
  const files = [conflict("/d/a.txt", "a.txt", 1), conflict("/d/b.txt", "b.txt", 2)];
  assert.deepEqual(
    groupConflicts(files).map(({ local, name, count }) => ({ local, name, count })),
    [
      { local: "/d/a.txt", name: "a.txt", count: 1 },
      { local: "/d/b.txt", name: "b.txt", count: 1 },
    ],
  );
  assert.match(ask(files.slice(0, 1)), /^«a\.txt» ya está en \/Copias con otro tamaño\. Ignóralo/);
  assert.match(ask(files), /^2 archivos ya están en \/Copias .* marca solo los que quieras/);
});

test("the zips of a large folder share one: they go up again together", () => {
  const zips = [1, 3].map((n) => conflict("/d/Fotos", `Fotos.00${n}.zip`, n * 100, true));
  zips[1].cloud.modified = "2026-11-02T10:00:00Z";
  const groups = groupConflicts([...zips, conflict("/d/Otra", "Otra.zip", 5, true)]);
  // The folder once: uploading it twice would make every zip twice.
  assert.deepEqual(groups.map((group) => group.local), ["/d/Fotos", "/d/Otra"]);
  const [fotos] = groups;
  assert.equal(fotos.name, "Fotos.001.zip y Fotos.003.zip");
  assert.deepEqual([fotos.count, fotos.size, fotos.cloud.size], [2, 400, 402]);
  assert.equal(fotos.cloud.modified, "2026-11-02T10:00:00Z");
  // What it was given stays as it was.
  assert.deepEqual([zips[0].size, zips[0].cloud.size], [100, 101]);
  assert.equal(
    ask(zips),
    "2 de los .zip de «Fotos» ya están en /Copias con otro tamaño. Ignóralos o sobrescríbelos (las versiones de O2 irán a la papelera).",
  );
});

test("many zips are named in short", () => {
  const zips = Array.from({ length: 9 }, (_, n) => conflict("C:\\d\\Fotos", `Fotos.00${n + 1}.zip`, 1, true));
  assert.equal(groupConflicts(zips)[0].name, "Fotos.001.zip, Fotos.002.zip y 7 más");
  assert.match(ask(zips), /^9 de los \.zip de «Fotos» /);
});

test("a file inside an uploaded folder goes back to its own subfolder", () => {
  const job = { path: "/d/Viaje", folder_id: 1, folder_path: "/Copias" };
  const inside = { ...conflict("/d/Viaje/Dia/a.txt", "a.txt", 1), folder_id: 9, folder_path: "/Copias/Viaje/Dia" };
  assert.deepEqual(conflictFolder(inside, job), { folder_id: 9, folder_path: "/Copias/Viaje/Dia" });
  const own = { folder_id: 1, folder_path: "/Copias" };
  assert.deepEqual(conflictFolder(conflict("/d/Viaje", "Viaje", 1), job), own);
  assert.deepEqual(conflictFolder(conflict("/d/Viaje", "Viaje.zip", 1, true), job), own);
  // Saved by 1.6.2, without its subfolder: not sent to the job's.
  assert.equal(conflictFolder(conflict("/d/Viaje/Dia/a.txt", "a.txt", 1), job), null);
});
