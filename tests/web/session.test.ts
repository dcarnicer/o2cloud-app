// Which failures of `status` are a logout and which an error to show
// (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { isSessionError, statusErrors, statusFailure } from "../../src/session.ts";

test("an ended session asks for a login", () => {
  for (const message of [
    "La sesión de O2 ha caducado. Vuelve a iniciar sesión.",
    "Not logged in: run `o2cloud login`",
    "Session expired: log in again",
    "Authentication failed: the session is for O2 Cloud, and this run is for Movistar Cloud",
  ]) {
    assert.ok(isSessionError(message), message);
    assert.equal(statusFailure(message), "logged_out", message);
  }
});

test("a session the CLI can't read is an error, not a logout (CLI 2.3.2)", () => {
  for (const message of [
    // The backend's words for a damaged session file and for the keychain.
    "No se ha podido leer la sesión guardada en este equipo: su archivo está dañado. Cierra sesión y vuelve a entrar.\nConfiguration error: Failed to parse auth file: EOF while parsing a value at line 1 column 18",
    "El llavero del sistema no ha dejado leer la sesión de O2: se denegó el permiso o está bloqueado. Vuelve a intentarlo y, si el sistema pregunta, pulsa «Permitir siempre»; o cierra sesión y vuelve a entrar.",
    // A CLI that couldn't run, or the CLI's own words for another error.
    "El CLI terminó con el código 101 sin decir por qué.",
    "Configuration error: Invalid config.toml: expected value",
  ]) {
    assert.ok(!isSessionError(message), message);
    assert.equal(statusFailure(message), "error", message);
  }
});

test("a status error is said once while it lasts", () => {
  const errors = statusErrors();
  const keychain = "El llavero del sistema no ha dejado leer la sesión de O2: se denegó el permiso o está bloqueado.";
  const damaged = "No se ha podido leer la sesión guardada en este equipo: su archivo está dañado.";
  assert.ok(errors.fresh(keychain));
  // Every folder opened meanwhile asks again: not said again.
  assert.ok(!errors.fresh(keychain));
  assert.ok(!errors.fresh(keychain));
  // Another error is.
  assert.ok(errors.fresh(damaged));
  assert.ok(!errors.fresh(damaged));
  // After a `status` that answered, the same one is said again.
  errors.answered();
  assert.ok(errors.fresh(damaged));
});
