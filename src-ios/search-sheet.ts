// La hoja de los filtros de Buscar: todo se elige tocando. Nada cambia hasta
// «Aplicar» o «Quitar filtros».

import { button, el } from "./dom.ts";
import { DATES, NO_FILTERS, ORDERS, problem, SIZES, type DateField, type Filters } from "./search-filters.ts";
import { openSheet } from "./sheets.ts";

/** Unas opciones de las que se elige una tocando. */
function choices<K extends string>(
  label: string,
  items: readonly { key: K; label: string }[],
  current: K,
  onChange: (key: K) => void,
  kind: "choice" | "segment" = "choice",
): HTMLElement {
  const group = el("div", kind === "choice" ? "choices" : "segmented");
  group.setAttribute("role", "group");
  group.setAttribute("aria-label", label);
  for (const item of items) {
    const one = button(kind, item.label, () => {
      for (const other of group.children) other.setAttribute("aria-pressed", String(other === one));
      onChange(item.key);
    });
    one.setAttribute("aria-pressed", String(item.key === current));
    group.append(one);
  }
  return group;
}

export function openFilters(current: Filters, apply: (next: Filters) => void) {
  const draft: Filters = { ...current };
  // El teclado no encoge la página en iOS: la hoja se sube lo que tape.
  const view = window.visualViewport;
  const fit = () => {
    const covered = view ? Math.max(0, window.innerHeight - view.height - view.offsetTop) : 0;
    sheet.root.style.setProperty("--keyboard", `${covered}px`);
    // Con el teclado, el pie deja de estar fijo: taparía lo que se escribe.
    sheet.root.classList.toggle("has-keyboard", covered > 0);
    if (covered && document.activeElement === pattern) pattern.scrollIntoView({ block: "center" });
  };
  const sheet = openSheet({
    title: "Filtros",
    done: "Cancelar",
    onClose: () => view?.removeEventListener("resize", fit),
  });
  sheet.root.classList.add("sheet--filters");

  const wrong = el("p", "note is-problem");
  wrong.setAttribute("role", "alert");
  const changed = () => (wrong.textContent = "");

  const partsNote = el("p", "note", "O2 guarda en partes lo que pasa de 4 GB, y este filtro mira cada parte: puede que no salga, o que salga por partes.");
  const big = () => (partsNote.hidden = draft.size !== "1G" && draft.size !== "4G");
  big();

  const dateInput = (label: string, key: "from" | "to") => {
    const input = el("input", "date-input");
    input.type = "date";
    input.min = "1970-01-01";
    input.value = draft[key];
    input.addEventListener("input", () => {
      draft[key] = input.value;
      changed();
    });
    return el("label", "date-row", el("span", "", label), input);
  };
  const range = el("div", "date-range", dateInput("Desde", "from"), dateInput("Hasta", "to"));
  const fields: { key: DateField; label: string }[] = [
    { key: "file", label: "Del archivo" },
    { key: "added", label: "Añadido a O2" },
  ];
  const field = choices("Qué fecha", fields, draft.field, (key) => (draft.field = key), "segment");
  const dates = () => {
    range.hidden = draft.date !== "range";
    field.hidden = !draft.date;
  };
  dates();

  const pattern = el("input", "pattern-input");
  pattern.type = "text";
  pattern.value = draft.pattern;
  pattern.placeholder = "IMG_*.heic";
  pattern.setAttribute("aria-label", "Patrón del nombre");
  pattern.autocapitalize = "none";
  pattern.autocomplete = "off";
  pattern.setAttribute("autocorrect", "off");
  pattern.spellcheck = false;
  // Intro aplica, sin tener que bajar hasta el botón.
  pattern.enterKeyHint = "search";
  pattern.addEventListener("input", () => (draft.pattern = pattern.value));
  pattern.addEventListener("focus", () => window.setTimeout(fit, 300));

  const done = (next: Filters) => {
    sheet.close();
    apply(next);
  };
  const submit = button("primary", "Aplicar", () => {});
  submit.type = "submit";
  const form = el(
    "form",
    "filters",
    el("h3", "sheet-heading", "Tamaño"),
    choices("Tamaño", SIZES, draft.size, (key) => {
      draft.size = key;
      big();
    }),
    partsNote,
    el("h3", "sheet-heading", "Fecha"),
    choices("Fecha", DATES, draft.date, (key) => {
      draft.date = key;
      dates();
      changed();
    }),
    range,
    field,
    el("h3", "sheet-heading", "Nombre"),
    pattern,
    el("p", "note", "El nombre entero: * vale por cualquier texto y ? por un carácter. Por ejemplo, IMG_*.heic"),
    el("h3", "sheet-heading", "Orden"),
    choices("Orden", ORDERS, draft.order, (key) => (draft.order = key)),
    el("div", "filters-foot", wrong, button("secondary", "Quitar filtros", () => done({ ...NO_FILTERS })), submit),
  );
  form.noValidate = true;
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const text = problem(draft);
    if (text) {
      wrong.textContent = text;
      return;
    }
    done({ ...draft, pattern: draft.pattern.trim() });
  });
  sheet.content.append(form);
  view?.addEventListener("resize", fit);
}
