// Las filas de las hojas de ajustes: un rótulo, un dato, una que se pulsa y
// una que se enciende.

import { button, el, icon, type IconName } from "./dom.ts";
import { sayError } from "./sheets.ts";

export const heading = (text: string) => el("h3", "sheet-heading", text);

export function fact(name: string, value: string) {
  return el("div", "fact", el("dt", "", name), el("dd", "", value));
}

/** Una fila que se pulsa, en un grupo. Sin icono, entre las que se encienden. */
export function row(name: IconName | null, label: string, run: () => void, value = ""): HTMLButtonElement {
  const mark = name ? [el("span", "group-icon", icon(name, "md"))] : [];
  return button(`group-row${name ? "" : " is-plain"}`, label, run, ...mark, el("span", "group-label", label), el("span", "link-value", value));
}

/** Una fila que se enciende y se apaga. `turn` hace el cambio; si no sale, se
 * queda como estaba. */
export function toggle(label: string, on: boolean, turn: (on: boolean) => Promise<unknown>): HTMLButtonElement {
  const node = button(
    "group-row is-plain",
    label,
    () => {
      const next = node.getAttribute("aria-checked") !== "true";
      node.setAttribute("aria-checked", String(next));
      void turn(next).catch((error) => {
        node.setAttribute("aria-checked", String(!next));
        sayError(error, "No se ha cambiado");
      });
    },
    el("span", "group-label", label),
    el("span", "switch"),
  );
  node.setAttribute("role", "switch");
  node.setAttribute("aria-checked", String(on));
  return node;
}
