// The native dialogs' buttons say in Spanish what they do (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chosen, choose, confirmAction, inform } from "../../src/dialogs.ts";

/** What the page asks Tauri for, and what the dialog answers. */
const calls: { cmd: string; args: Record<string, unknown> }[] = [];
let answer = "Cancel";
(globalThis as { window?: unknown }).window = {
  __TAURI_INTERNALS__: {
    invoke: async (cmd: string, args: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return answer;
    },
  },
};

function asked() {
  const call = calls.at(-1);
  assert.equal(call?.cmd, "plugin:dialog|message");
  return call!.args;
}

test("a confirmation's buttons are the action and «Cancelar»", async () => {
  answer = "Mover a la papelera";
  assert.equal(await confirmAction("¿Mover «a.jpg» a la papelera?", { title: "Mover a la papelera", ok: "Mover a la papelera" }), true);
  assert.deepEqual(asked().buttons, { OkCancelCustom: ["Mover a la papelera", "Cancelar"] });
  assert.equal(asked().kind, "warning");
  assert.equal(asked().title, "Mover a la papelera");
  answer = "Cancelar";
  assert.equal(await confirmAction("¿Borrar?", { title: "Borrar para siempre", ok: "Borrar para siempre" }), false);
  assert.deepEqual(asked().buttons, { OkCancelCustom: ["Borrar para siempre", "Cancelar"] });
});

test("a confirmation can say its own «no»", async () => {
  answer = "Seguir";
  const ok = await confirmAction("¿Cancelar la subida?", {
    title: "Cancelar transferencia",
    ok: "Cancelar transferencia",
    cancel: "Seguir",
  });
  assert.equal(ok, false);
  assert.deepEqual(asked().buttons, { OkCancelCustom: ["Cancelar transferencia", "Seguir"] });
});

test("a message to read closes with «Aceptar»", async () => {
  answer = "Aceptar";
  await inform("No hay nada que se pueda reparar.", { title: "Reparar" });
  assert.deepEqual(asked().buttons, { OkCustom: "Aceptar" });
  assert.equal(asked().kind, "info");
});

test("a choice says which button, by its label or by its place", async () => {
  const three = { yes: "Reparar y subir", no: "Subir sin reparar", cancel: "Cancelar" };
  answer = "Subir sin reparar";
  assert.equal(await choose("…", { title: "Antes de subir", buttons: three }), "no");
  assert.deepEqual(asked().buttons, { YesNoCancelCustom: ["Reparar y subir", "Subir sin reparar", "Cancelar"] });
  assert.equal(chosen(three, "Reparar y subir"), "yes");
  assert.equal(chosen(three, "Yes"), "yes");
  assert.equal(chosen(three, "No"), "no");
  assert.equal(chosen(three, "Cancel"), "cancel");
  const two = { ok: "Sincronizar", cancel: "Cancelar" };
  assert.equal(chosen(two, "Ok"), "ok");
  assert.equal(chosen(two, "Sincronizar"), "ok");
  assert.equal(chosen(two, "Cancelar"), "cancel");
  // Anything else does nothing.
  assert.equal(chosen(two, ""), "cancel");
  assert.equal(chosen(three, "Subir"), "cancel");
});

test("only dialogs.ts opens a native confirmation or message", () => {
  const src = join(import.meta.dirname, "../../src");
  for (const name of readdirSync(src).filter((file) => file.endsWith(".ts"))) {
    if (name === "dialogs.ts") continue;
    const code = readFileSync(join(src, name), "utf8");
    for (const imported of code.matchAll(/import\s*\{([^}]*)\}\s*from\s*"@tauri-apps\/plugin-dialog"/g)) {
      const names = imported[1].split(",").map((part) => part.trim().split(/\s+as\s+/)[0]);
      for (const forbidden of ["confirm", "message", "ask"]) {
        assert.ok(!names.includes(forbidden), `${name} imports «${forbidden}» from plugin-dialog: use dialogs.ts`);
      }
    }
    // Nor the page's own (window.confirm, alert, prompt): English, and blocking.
    const bare = code.match(/(?<![\w.$])(confirm|alert|prompt)\(/);
    assert.equal(bare, null, `${name} calls ${bare?.[0]}…): use dialogs.ts`);
  }
});
