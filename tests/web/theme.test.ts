// The dark theme is written twice in the tokens (the system's and the one
// chosen in Ajustes): both copies must say the same (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const css = readFileSync(new URL("../../src/styles/tokens/semantic.css", import.meta.url), "utf8");

/** The declarations of the first rule after `selector`, one a line. */
function declarations(selector: string): string[] {
  const at = css.indexOf(selector);
  assert.notEqual(at, -1, `${selector} is in semantic.css`);
  const open = css.indexOf("{", at);
  const body = css.slice(open + 1, css.indexOf("}", open));
  return body
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .split(";")
    .map((line) => line.trim().replace(/\s+/g, " "))
    .filter(Boolean);
}

test("the system's dark and the chosen dark are the same", () => {
  const system = declarations(':root:not([data-theme="light"])');
  const chosen = declarations(':root[data-theme="dark"]');
  assert.ok(system.length > 40, `${system.length} declarations`);
  assert.deepEqual(chosen, system);
  assert.equal(system[0], "color-scheme: dark");
});

test("the system's dark gives way to a chosen light", () => {
  assert.match(css, /@media \(prefers-color-scheme: dark\) \{\s*:root:not\(\[data-theme="light"\]\) \{/);
  assert.deepEqual(declarations(':root[data-theme="light"]'), ["color-scheme: light"]);
});
