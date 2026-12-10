// The app's native dialogs (plugin-dialog's `confirm` and `message`), only
// from here: each button says in Spanish what it does. Left to themselves,
// the buttons say «OK» and «Cancel», in English whatever the system's
// language (the dialog library names them so). `npm run test:web` checks
// that nothing else in src/ calls them.

import { confirm, message } from "@tauri-apps/plugin-dialog";

export type DialogKind = "info" | "warning" | "error";

/** Ask before doing something: true when the user picks `ok`, the
 * action's own words («Mover a la papelera»); the other button says
 * `cancel`, «Cancelar» unless told otherwise. */
export function confirmAction(
  question: string,
  options: { title: string; ok: string; cancel?: string; kind?: DialogKind },
): Promise<boolean> {
  return confirm(question, {
    title: options.title,
    kind: options.kind ?? "warning",
    okLabel: options.ok,
    cancelLabel: options.cancel ?? "Cancelar",
  });
}

/** Say something that only needs reading: one button, «Aceptar». */
export async function inform(text: string, options: { title: string; kind?: DialogKind }): Promise<void> {
  await message(text, { title: options.title, kind: options.kind ?? "info", buttons: { ok: "Aceptar" } });
}

type Choices = { ok: string; cancel: string } | { yes: string; no: string; cancel: string };

/** Offer two or three ways on, each button with its own words; which one
 * was chosen (closing the dialog is «cancel»). */
export async function choose<C extends Choices>(
  text: string,
  options: { title: string; kind?: DialogKind; buttons: C },
): Promise<keyof C & string> {
  const answer = await message(text, {
    title: options.title,
    kind: options.kind ?? "warning",
    buttons: options.buttons,
  });
  return chosen(options.buttons, answer);
}

/** The button an answer of `message` stands for: the label of the one
 * clicked or, on some systems, the name of its place («Ok», «Yes», «No»,
 * «Cancel»). Anything else is «cancel»: nothing is done. */
export function chosen<C extends Choices>(buttons: C, answer: string): keyof C & string {
  const places: Record<string, string> = { ok: "Ok", yes: "Yes", no: "No", cancel: "Cancel" };
  for (const [key, label] of Object.entries(buttons)) {
    if (answer === label || answer === places[key]) return key as keyof C & string;
  }
  return "cancel" as keyof C & string;
}
