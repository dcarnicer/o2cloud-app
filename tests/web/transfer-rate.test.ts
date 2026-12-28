import assert from "node:assert/strict";
import { test } from "node:test";

import { aboutDuration, amountText, formatDuration, nextRate, spokenDuration } from "../../src/transfer-rate.ts";

test("la velocidad se suaviza y empieza de cero cuando un intento se repite", () => {
  let rate = nextRate(undefined, 0, 0);
  assert.equal(rate.rate, 0);
  rate = nextRate(rate, 1_000_000, 1000);
  assert.equal(rate.rate, 1_000_000);
  // Dos avisos casi a la vez no dicen a qué velocidad va.
  assert.equal(nextRate(rate, 1_500_000, 1100), rate);
  const slower = nextRate(rate, 1_500_000, 2000);
  assert.equal(Math.round(slower.rate), 850_000);
  assert.deepEqual(nextRate(slower, 200_000, 3000), { bytes: 200_000, time: 3000, rate: 0 });
});

test("lo que queda se dice sin más precisión de la que hay", () => {
  assert.equal(formatDuration(0.2), "1 s");
  assert.equal(formatDuration(59), "59 s");
  assert.equal(formatDuration(3700), "1 h 2 min");
  assert.equal(aboutDuration(20), "Menos de un minuto");
  assert.equal(aboutDuration(660), "Unos 11 min");
  assert.equal(aboutDuration(3600), "Una hora");
  assert.equal(aboutDuration(2.5 * 3600), "Unas 2 h y 30 min");
  assert.equal(spokenDuration(61), "1 minuto");
  assert.equal(spokenDuration(3700), "1 hora y 2 minutos");
});

test("la unidad se dice una vez si es la misma", () => {
  assert.equal(amountText("4,3 GB", "9,6 GB"), "4,3 de 9,6 GB");
  assert.equal(amountText("500 MB", "9,6 GB"), "500 MB de 9,6 GB");
});
