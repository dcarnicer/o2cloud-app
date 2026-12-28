// Personas en pantalla: la cara de cada una, ponerle nombre y juntarla con
// otra. Qué se queda y qué se dice, en people.ts.

import { change, changeOnce, listDir } from "./backend.ts";
import { button, el, icon, loadImage, say } from "./dom.ts";
import { explain, needsLogin } from "./errors.ts";
import type { VirtualEntry } from "./files.ts";
import {
  SEARCH_OVER,
  cleanName,
  isUnnamed,
  mergePlan,
  mergeText,
  mergedText,
  otherPeople,
  peopleNamed,
  personId,
  personName,
  personNameProblem,
  personSpeech,
  photoCount,
  reloadToCheck,
  renamedText,
  type Merge,
  type PeopleChange,
} from "./people.ts";
import { actionSheet, confirmSheet, openSheet, promptName, sayError, sayQuietly, toast, type Action } from "./sheets.ts";

// ---------- La cara ----------

/** Recorta la cara de la foto grande de una persona: como el escritorio (main.ts, cutFace). */
function cutFace(image: HTMLImageElement, box: NonNullable<VirtualEntry["face"]>) {
  const width = image.naturalWidth;
  const height = image.naturalHeight;
  if (!width || !height) return;
  const side = Math.min(width, height, Math.max(box.w * width, box.h * height) * 1.8);
  const clamp = (value: number, max: number) => Math.max(0, Math.min(value, max));
  const left = clamp((box.x + box.w / 2) * width - side / 2, width - side);
  const top = clamp((box.y + box.h / 2) * height - side / 2, height - side);
  image.style.width = `${(width / side) * 100}%`;
  image.style.height = `${(height / side) * 100}%`;
  image.style.left = `${(-left / side) * 100}%`;
  image.style.top = `${(-top / side) * 100}%`;
  image.classList.add("is-cut");
}

export function face(entry: VirtualEntry): HTMLElement {
  const slot = el("span", "face", icon("user-round", "lg"));
  const cut = !!(entry.face && entry.preview);
  const url = cut ? entry.preview : entry.thumbnail;
  if (!url) return slot;
  const show = (image: HTMLImageElement, cutIt: boolean) => {
    if (cutIt) cutFace(image, entry.face!);
    slot.replaceChildren(image);
  };
  loadImage(
    url,
    (image) => show(image, cut),
    // La grande no abrió (un enlace caducado): la pequeña, entera.
    () => cut && entry.thumbnail && loadImage(entry.thumbnail, (image) => show(image, false)),
  );
  return slot;
}

// ---------- Lo que cambia ----------

const watchers = new Set<(change: PeopleChange) => void>();
/** Cuántos cambios van: lo que se leyó antes del último ya no vale. */
let version = 0;

/** Avisa de cada cambio en las personas. Devuelve cómo dejar de hacerlo. */
export function onPeople(watcher: (change: PeopleChange) => void): () => void {
  watchers.add(watcher);
  return () => watchers.delete(watcher);
}

function tell(changed: PeopleChange) {
  version++;
  for (const watcher of [...watchers]) watcher(changed);
}

const readPeople = async () => (await listDir({ id: null, path: "/", virtual: "labels:people" }, true)).virtual_folders;

/** Las personas como las tiene O2 ahora: su orden, sus cuentas y quién queda. */
async function resync() {
  const mine = version;
  try {
    const listed = await readPeople();
    if (mine === version) tell({ listed });
  } catch (error) {
    sayQuietly(error);
  }
}

/** Un cambio a la vez: mientras se guarda uno no sale otro. */
let busy = false;

/** Lo que se hace, ya sin la hoja delante, cuando un cambio ha fallado y no
 * basta con decirlo en ella; null si basta. */
function afterFailure(message: string): (() => void) | null {
  const reload = reloadToCheck(message);
  if (!reload && !needsLogin(message)) return null;
  return () => {
    // La primera línea, la de la app: debajo van las del CLI.
    sayError(reload ? message.split("\n")[0] : message, "Comprueba el cambio");
    if (reload) void resync();
  };
}

// ---------- El nombre ----------

export async function namePerson(entry: VirtualEntry) {
  const before = isUnnamed(entry) ? "" : entry.name;
  let after: () => void = () => {};
  await promptName({
    title: before ? "Cambiar nombre" : "Poner nombre",
    label: "Nombre",
    value: before,
    note: "Se guarda en O2 Cloud. Si lo dejas vacío, se queda sin nombre.",
    confirm: "Guardar",
    words: true,
    clean: cleanName,
    check: personNameProblem,
    working: "Guardando…",
    save: async (name) => {
      if (name === before) return null;
      if (busy) return "Ya se está guardando otro cambio en las personas. Espera a que termine.";
      busy = true;
      try {
        await change("rename_person", { id: personId(entry), name });
        after = () => {
          tell({ renamed: { key: entry.key, name } });
          toast(renamedText(before, name));
          void resync();
        };
        return null;
      } catch (error) {
        const message = String(error);
        const later = afterFailure(message);
        if (!later) return explain(message);
        after = later;
        return null;
      } finally {
        busy = false;
      }
    },
  });
  after();
}

// ---------- Juntar dos ----------

/** Una de las dos caras de la confirmación. */
function side(entry: VirtualEntry, stays: boolean): HTMLElement {
  const node = el(
    "div",
    "merge-side",
    face(entry),
    el("strong", "card-name", personName(entry)),
    el("span", "card-detail", photoCount(entry.files)),
    el("span", stays ? "merge-fate is-kept" : "merge-fate", stays ? "Se queda" : "Desaparece"),
  );
  node.setAttribute("role", "group");
  node.setAttribute("aria-label", `${stays ? "Se queda" : "Desaparece"}: ${personSpeech(entry)}`);
  return node;
}

/** Pregunta y, si se dice que sí, junta. `true`: ya no hay nada que elegir. */
async function confirmMerge(person: VirtualEntry, other: VirtualEntry): Promise<boolean> {
  const merge: Merge = mergePlan(person, other);
  const { from, into } = merge;
  const text = mergeText(merge);
  let after: () => void = () => {};
  const done = await confirmSheet({
    title: "¿Es la misma persona?",
    body: el(
      "div",
      "merge",
      el("div", "merge-faces", side(from, false), icon("chevron-right", "lg"), side(into, true)),
      el("p", "merge-text", text.result),
      text.lost ? el("p", "merge-text is-lost", text.lost) : null,
      el("p", "merge-text is-final", text.final),
    ),
    confirm: "Fusionar",
    danger: true,
    icon: "users-round",
    working: "Fusionando…",
    save: async () => {
      if (busy) return "Ya se está guardando otro cambio en las personas. Espera a que termine.";
      busy = true;
      try {
        await changeOnce("merge_people", { ids: [personId(from)], into: personId(into) });
        after = () => {
          tell({ merged: { from: from.key, into: into.key, files: from.files } });
          toast(mergedText(person, other));
          void resync();
        };
        return null;
      } catch (error) {
        const message = String(error);
        const later = afterFailure(message);
        if (!later) return explain(message);
        after = later;
        return null;
      } finally {
        busy = false;
      }
    },
  });
  // Lo que se dice, después de cerrarse también la lista de debajo.
  if (done) window.setTimeout(after);
  return done;
}

/** «Es la misma persona que…»: con quién juntar a la de `key`. Se lee de O2
 * al abrirlo: de los nombres de ahora depende cuál se pierde. */
export function mergeWith(key: string) {
  const sheet = openSheet({ title: "Es la misma persona que…", tall: true, done: "Cancelar" });
  sheet.root.classList.add("sheet--people");

  async function load() {
    sheet.content.replaceChildren(el("p", "sheet-text", "Cargando personas…"));
    let listed: VirtualEntry[];
    try {
      listed = await readPeople();
    } catch (error) {
      if (!sheet.root.open) return;
      const problem = el("p", "sheet-text", explain(error));
      problem.setAttribute("role", "alert");
      sheet.content.replaceChildren(problem, button("secondary", "Reintentar", () => void load()));
      return;
    }
    if (!sheet.root.open) return;
    const person = listed.find((entry) => entry.key === key);
    if (!person) {
      sheet.close();
      tell({ listed });
      sayError("Esa persona ya no está: puede que ya se haya fusionado.");
      return;
    }
    draw(person, otherPeople(listed, personId(person)));
  }

  function draw(person: VirtualEntry, others: VirtualEntry[]) {
    const who = isUnnamed(person) ? "esta persona" : `«${person.name}»`;
    const intro = el("p", "sheet-text", `Elige quién es ${who}: sus ${photoCount(person.files)} y las de esa persona quedarán juntas.`);
    const list = el("div", "people-list");
    const none = el("p", "sheet-text");
    none.setAttribute("role", "status");
    const show = (query: string) => {
      const shown = peopleNamed(others, query);
      none.textContent = shown.length ? "" : others.length ? "Nadie se llama así." : "No hay otras personas.";
      list.replaceChildren(
        ...shown.map((other) => {
          const row = button(
            "person-row",
            personName(other),
            () => void confirmMerge(person, other).then((done) => done && sheet.close()),
            face(other),
            " ",
            el("span", "person-row__name", personName(other)),
            " ",
            el("span", "card-detail", photoCount(other.files)),
          );
          row.setAttribute("aria-label", personSpeech(other));
          return row;
        }),
      );
    };
    const nodes: HTMLElement[] = [intro];
    if (others.length > SEARCH_OVER) {
      const input = el("input", "alert-input people-search");
      input.type = "search";
      input.placeholder = "Buscar por nombre";
      input.setAttribute("aria-label", "Buscar por nombre");
      input.autocomplete = "off";
      input.spellcheck = false;
      input.enterKeyHint = "done";
      input.addEventListener("input", () => show(input.value));
      input.addEventListener("keydown", (event) => event.key === "Enter" && input.blur());
      // Arrastrar la lista esconde el teclado, que tapa las de abajo.
      list.addEventListener("touchmove", () => input.blur(), { passive: true });
      nodes.push(input);
    }
    sheet.content.replaceChildren(...nodes, none, list);
    show("");
    say(`Personas para elegir: ${others.length}`);
  }

  void load();
}

/** Lo que se puede hacer con una persona. */
export function personActions(entry: VirtualEntry): Action[] {
  return [
    { label: isUnnamed(entry) ? "Poner nombre" : "Cambiar nombre", icon: "pencil", run: () => namePerson(entry) },
    { label: "Es la misma persona que…", icon: "users-round", run: () => mergeWith(entry.key) },
  ];
}

export function personMenu(entry: VirtualEntry) {
  actionSheet({ title: personName(entry), message: photoCount(entry.files), actions: personActions(entry) });
}
