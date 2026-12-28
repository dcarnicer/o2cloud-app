// What is asked about the files O2 has in another version (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { canKeepBoth, conflictButtons, conflictChoice, conflictFolder, conflictQuestion, groupConflicts } from "../../src/upload-conflicts.ts";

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
  assert.equal(
    ask(files.slice(0, 1)),
    "«a.txt» ya está en /Copias con otro tamaño. «Ignorar» no sube nada, «Sobrescribir» manda la versión de O2 a la papelera y «Conservar las dos» sube la tuya como «nombre (1)» sin tocar la de O2.",
  );
  assert.equal(
    ask(files),
    "2 archivos ya están en /Copias con otro tamaño. «Ignorar» no sube nada, «Sobrescribir» manda las versiones de O2 a la papelera y «Conservar las dos» sube los tuyos como «nombre (1)» sin tocar los de O2. Marca algunos para aplicarlo solo a ellos; el resto se ignora.",
  );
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
    "2 de los .zip de «Fotos» ya están en /Copias con otro tamaño. Ignóralos o sobrescríbelos (las versiones de O2 irán a la papelera). De un .zip no se pueden conservar las dos.",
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
  // Saved by 1.7.0, without its subfolder: not sent to the job's.
  assert.equal(conflictFolder(conflict("/d/Viaje/Dia/a.txt", "a.txt", 1), job), null);
});

const whole = (name: string) => conflict(`/d/${name}`, name, 1);
const inParts = (name: string) => ({ ...whole(name), cloud: { size: 2, ids: [1, 2] } });

test("both are kept only of a file sent whole, next to a whole one", () => {
  assert.ok(canKeepBoth(whole("a")));
  assert.ok(canKeepBoth({ ...whole("a"), cloud: { size: 2, ids: [7] } }));
  assert.ok(!canKeepBoth(inParts("a")));
  assert.ok(!canKeepBoth({ ...whole("a"), cloud: { size: 2, parts: [31, 32] } }));
  assert.ok(!canKeepBoth(conflict("/d/a", "a", 5 * 1024 ** 3)));
  assert.ok(!canKeepBoth(conflict("/d/Fotos", "Fotos.zip", 1, true)));
});

test("a single file's buttons", () => {
  const one = groupConflicts([whole("a")]);
  assert.deepEqual(conflictButtons(one, [false]), {
    overwrite: "Sobrescribir",
    keep: { label: "Conservar las dos", disabled: false },
    ignore: "Ignorar",
  });
  const parts = groupConflicts([inParts("a.bin")]);
  assert.equal(conflictButtons(parts, [false]).keep, null);
  assert.match(conflictQuestion(parts, "/Copias", "O2"), /No se pueden conservar las dos porque va en partes\.$/);
});

test("the buttons of several say how many each is for, ticked or not", () => {
  const groups = groupConflicts([whole("a"), whole("b"), whole("c")]);
  const texts = (...ticked: boolean[]) => {
    const { overwrite, keep, ignore } = conflictButtons(groups, ticked);
    return [overwrite, keep?.label, ignore];
  };
  assert.deepEqual(texts(false, false, false), ["Sobrescribir los 3", "Conservar las dos de los 3", "Ignorar los 3"]);
  assert.deepEqual(texts(true, false, false), ["Sobrescribir el marcado", "Conservar las dos del marcado", "Ignorar los 3"]);
  assert.deepEqual(texts(true, true, false), ["Sobrescribir los 2 marcados", "Conservar las dos de los 2 marcados", "Ignorar los 3"]);
  assert.deepEqual(
    conflictChoice(groups, [false, true, false], "keep").map((group) => group.name),
    ["b"],
  );
  assert.equal(conflictChoice(groups, [false, false, false], "overwrite").length, 3);
});

test("keeping both never takes along what can't be kept, and says so", () => {
  const groups = groupConflicts([whole("a"), inParts("x.bin"), whole("c")]);
  const keep = (...ticked: boolean[]) => conflictButtons(groups, ticked).keep;
  assert.deepEqual(keep(false, false, false), { label: "Conservar las dos de 2 de los 3", disabled: false });
  assert.deepEqual(keep(true, true, false), { label: "Conservar las dos de 1 de los 2 marcados", disabled: false });
  assert.deepEqual(keep(false, true, false), { label: "Conservar las dos", disabled: true });
  assert.deepEqual(
    conflictChoice(groups, [false, false, false], "keep").map((group) => group.name),
    ["a", "c"],
  );
  assert.equal(conflictChoice(groups, [false, false, false], "overwrite").length, 3);
  assert.match(
    conflictQuestion(groups, "/Copias", "O2"),
    /De «x\.bin» no se pueden conservar las dos \(va en partes o en \.zip\): ese botón no lo sube\./,
  );
  const none = groupConflicts([inParts("x"), inParts("y")]);
  assert.equal(conflictButtons(none, [false, false]).keep, null);
  assert.doesNotMatch(conflictQuestion(none, "/Copias", "O2"), /«Conservar las dos»/);
});
