import assert from "node:assert/strict";
import { test } from "node:test";

import { asksLogin, explain, isLong, isOffline, needsLogin, wasCancelled } from "../../src-ios/errors.ts";
import { redact, report } from "../../src-ios/log.ts";

test("lo que pide entrar otra vez, venga de donde venga", () => {
  for (const text of [
    "La sesión de O2 ha caducado. Vuelve a iniciar sesión.",
    "O2 pide que inicies sesión otra vez.",
    "Has cerrado la ventana de inicio de sesión.",
    "Authentication failed: 401",
  ]) {
    assert.ok(needsLogin(text), text);
    assert.match(explain(text), /entra otra vez/);
  }
  assert.ok(asksLogin("O2 pide que inicies sesión otra vez."));
  assert.ok(!needsLogin("No existe la carpeta 12"));
});

test("sin red se dice igual, lo diga el CLI o iOS", () => {
  for (const text of [
    "HTTP request failed: error sending request for url (https://cloud.o2online.es/sapi/x)",
    "No se pudo abrir el inicio de sesión: La conexión a Internet parece estar desactivada.",
    "No se pudo abrir el inicio de sesión: Se ha agotado el tiempo de espera.",
    "No se ha podido conectar con O2 Cloud. Comprueba la conexión.",
  ]) {
    assert.ok(isOffline(text), text);
    assert.match(explain(text), /Comprueba la conexión del iPhone/);
  }
  assert.ok(!isOffline("API error: Create folder failed (FOL-1035)"));
});

test("los errores de O2 se explican para el teléfono, sin las palabras del CLI", () => {
  const limit = explain(
    "O2 no deja crear más carpetas: la cuenta ha llegado a su máximo (Papelera, en la barra lateral), o sube como .zip.\nAPI error: Create folder failed (FOL-1035) [run b64f8422]",
  );
  assert.match(limit, /Papelera, que está en Inicio/);
  assert.doesNotMatch(limit, /barra lateral|zip|API error/);

  const cycle = "O2 no deja mover esta carpeta ahí (FOL-1010), aunque no es así.";
  assert.equal(explain(`${cycle}\nAPI error: Update folder failed: Cycling (FOL-1010)`), cycle);
  assert.equal(explain(`«Viajes»: ${cycle}\nAPI error: x (FOL-1010)`), `«Viajes»: ${cycle}`);

  assert.match(explain("API error: Update file failed: Not allowed (MED-1000)"), /dañados/);
  assert.equal(
    explain("API error: Folder cannot be shared (SHA-1004)"),
    "O2 no ha podido hacerlo (SHA-1004). Prueba otra vez dentro de un momento.",
  );
  assert.equal(explain("Invalid response: expected value"), "O2 no ha podido hacerlo. Prueba otra vez dentro de un momento.");
  assert.equal(explain("Ya hay una carpeta con ese nombre allí."), "Ya hay una carpeta con ese nombre allí.");
  assert.ok(isLong(limit));
  assert.ok(!isLong("Ya hay una carpeta con ese nombre allí."));
  assert.ok(wasCancelled("Se ha cancelado."));
});

test("lo que impide subir dice dónde falta el sitio: en el iPhone o en O2", () => {
  for (const text of ["Espacio libre insuficiente en el disco: hacen falta 180 MB.", "I/O error: No space left on device (os error 28)"]) {
    assert.match(explain(text), /sitio en el iPhone/, text);
  }
  assert.match(explain("API error: Upload failed: Quota exceeded (MED-1004)"), /espacio en O2 Cloud.*Papelera/);
});

test("el diagnóstico no lleva nada de la cuenta", () => {
  const said = redact(
    [
      "«Mi carpeta»: no se pudo mover",
      "/Viajes/Roma 2024/foto uno.jpg: API error: Delete failed: (FOL-1036)",
      "HTTP request failed: error sending request for url (https://cloud.o2online.es/s/AbC123?x=1)",
      "Teléfono 612 345 678, +34612345678, ID 123456789",
      "persona@example.com no vale",
      'Nombre "Factura.pdf" repetido',
      "Contrato.pdf no existe",
    ].join("\n"),
  );
  assert.doesNotMatch(said, /Mi carpeta|Viajes|Roma|foto uno|AbC123|612|persona|Factura|Contrato|123456789/);
  // Lo que sirve para saber qué pasó sigue ahí.
  assert.match(said, /API error: Delete failed: \(FOL-1036\)/);
  assert.match(said, /error sending request for url/);
  assert.equal(redact("CLI 2.8.0 falló"), "CLI 2.8.0 falló");
  assert.equal(redact("no se pudo /Viajes/Roma (norte) (SHA-1004)"), "no se pudo <ruta> (SHA-1004)");

  const text = report([["Versión", "0.1.0"]], [{ at: Date.UTC(2026, 11, 28, 10, 5), what: "list_dir", text: "x" }]);
  assert.match(text, /Versión: 0\.1\.0/);
  assert.match(text, /2026-12-28 10:05:00 {2}list_dir: x/);
  assert.match(report([], []), /Sin errores apuntados/);
});
