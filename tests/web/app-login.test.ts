// El login de app del CLI: campos, petición y secret fuera de los mensajes
// (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  INVALID_APP_CREDENTIALS,
  MISSING_APP_CREDENTIALS,
  checkAppCredentials,
  loginRequest,
  redactSecret,
} from "../../src/app-login.ts";

test("the two fields are needed and kept without surrounding spaces", () => {
  const ok = checkAppCredentials("  client-id  ", "  valor-de-prueba  ");
  assert.deepEqual(ok, {
    ok: true,
    credentials: { clientId: "client-id", clientSecret: "valor-de-prueba" },
  });
  for (const [id, secret, missing] of [
    ["", "valor-de-prueba", "id"],
    ["   ", "valor-de-prueba", "id"],
    ["client-id", "", "secret"],
    ["client-id", "  ", "secret"],
  ] as const) {
    const result = checkAppCredentials(id, secret);
    assert.equal(result.ok, false);
    if (result.ok) continue;
    assert.equal(result.error, MISSING_APP_CREDENTIALS);
    assert.equal(result.missing, missing);
    // Never repeats what was written.
    assert.ok(!result.error.includes("client-id"));
    assert.ok(!result.error.includes("valor-de-prueba"));
  }
});

test("control characters are refused without echoing the value", () => {
  for (const [id, secret] of [
    ["client\nid", "valor-de-prueba"],
    ["client-id", "secret\n123"],
    ["client-id", "secret\u0000"],
  ]) {
    const result = checkAppCredentials(id, secret);
    assert.equal(result.ok, false);
    if (result.ok) continue;
    assert.equal(result.error, INVALID_APP_CREDENTIALS);
    assert.equal(result.missing, null);
    assert.ok(!result.error.includes(secret));
    assert.ok(!result.error.includes(id));
  }
});

test("only the app login sends the client id and secret", () => {
  const credentials = { clientId: "client-id", clientSecret: "valor-de-prueba" };
  assert.deepEqual(loginRequest("web", "o2", true, credentials), {
    service: "o2",
    method: "web",
    resumeQueue: true,
  });
  assert.deepEqual(loginRequest("app", "movistar", false, credentials), {
    service: "movistar",
    method: "app",
    resumeQueue: false,
    clientId: "client-id",
    clientSecret: "valor-de-prueba",
  });
  assert.throws(() => loginRequest("app", "o2", true), new RegExp(MISSING_APP_CREDENTIALS));
});

test("the secret is redacted from every message", () => {
  const secret = "valor-de-prueba";
  assert.equal(redactSecret("error with valor-de-prueba twice: valor-de-prueba", secret), "error with <redacted> twice: <redacted>");
  assert.equal(redactSecret("nothing here", secret), "nothing here");
  assert.equal(redactSecret("error with valor-de-prueba", ""), "error with valor-de-prueba");
  assert.equal(redactSecret("error with valor-de-prueba", null), "error with valor-de-prueba");
});
