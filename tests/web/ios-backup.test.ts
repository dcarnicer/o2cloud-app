import assert from "node:assert/strict";
import { test } from "node:test";

import { backupFact, backupLine, earlierText, noneEarlier, type Backup } from "../../src-ios/backup-text.ts";

const NOW = 1_798_539_330_000;
const on: Backup = {
  enabled: true,
  videos: true,
  live_videos: false,
  access: "authorized",
  looking: null,
  left: 0,
  waiting: { photos: 0, videos: 0, bytes: 0 },
  failed: 0,
  earlier: 0,
  up_to_date: NOW - 5 * 60_000,
  wakes: 0,
  woken: null,
  problem: null,
};
const line = (change: Partial<Backup>, state: Parameters<typeof backupLine>[1] = "none") => backupLine({ ...on, ...change }, state, NOW);

test("cómo va la copia automática", () => {
  assert.match(line({ enabled: false }), /sin repetir lo que ya esté en O2 Cloud/);
  assert.equal(line({}), "Al día. Miró tus fotos hace 5 minutos.");
  assert.equal(line({ up_to_date: null }), "Activada.");
  assert.equal(line({ looking: { seen: 0, total: 3 } }), "Mirando tus fotos…");
  assert.equal(line({ looking: { seen: 1200, total: 8000 } }), `Mirando tus fotos… ${(1200).toLocaleString("es-ES")} de ${(8000).toLocaleString("es-ES")}.`);
  assert.equal(line({ left: 1 }, "running"), "Falta 1 por subir.");
  assert.equal(line({ left: 12 }, "wifi"), "Faltan 12 por subir. Siguen al volver la Wi‑Fi.");
  assert.equal(line({ left: 2, failed: 1 }, "user"), "Faltan 2 por subir. Las subidas están en pausa. 1 no se ha podido subir: está en Subidas.");
});

test("lo que la para se dice con sus palabras", () => {
  assert.match(line({ access: "limited" }), /acceso completo en Ajustes/);
  assert.equal(line({ problem: "HTTP request failed: error sending request" }), "Sin conexión: mirará tus fotos cuando vuelva.");
  assert.equal(line({ problem: "La sesión de O2 ha caducado. Vuelve a iniciar sesión." }), "No se han podido mirar tus fotos. Tu sesión de O2 ha caducado: entra otra vez.");
});

test("lo de antes se pregunta diciendo cuánto es y si cabe", () => {
  const GB = 1024 ** 3;
  const found = { photos: 1200, videos: 30, bytes: 12 * GB, there: 800 };
  const fits = earlierText(found, 50 * GB)!;
  assert.equal(fits.title, `¿Subir también ${(1230).toLocaleString("es-ES")} fotos y vídeos de antes?`);
  assert.match(fits.message, /^Ocupan 12,0 GB\. Las otras 800 ya están en O2 Cloud y no se repiten\. Van subiendo con Wi‑Fi/);
  assert.match(earlierText(found, 5 * GB)!.message, /^No caben: en O2 Cloud quedan 5,0 GB/);
  assert.doesNotMatch(earlierText(found, null)!.message, /No caben/);
  const none = { photos: 0, videos: 0, bytes: 0, there: 41 };
  assert.equal(earlierText(none, null), null);
  assert.equal(noneEarlier(none), "Ya están en O2 Cloud: 41 fotos");
});

test("la copia automática en el diagnóstico", () => {
  assert.equal(backupFact({ ...on, enabled: false }), "apagada");
  assert.equal(backupFact({ ...on, left: 3 }), "activada; por subir 3, sin poder 0, anteriores 0; iOS la ha despertado 0 veces");
  assert.match(backupFact({ ...on, wakes: 1, woken: Date.UTC(2026, 11, 29, 3, 7) }), /iOS la ha despertado 1 vez, la última 2026-12-29 03:07 UTC$/);
});
