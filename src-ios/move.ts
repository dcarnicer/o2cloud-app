// «Mover a…» y «Copiar a…»: se elige la carpeta bajando por ellas, en una
// hoja que se queda hasta que O2 termina, para poder elegir otra si no deja.

import { listen } from "@tauri-apps/api/event";
import { ROOT, change, listDir, type Place } from "./backend.ts";
import { button, el, icon, say } from "./dom.ts";
import { explain } from "./errors.ts";
import { fileIds, isInside, joinPath, nameProblem, sortFolders, type FileEntry, type FolderEntry } from "./files.ts";
import { openSheet, promptName, sayError, toast } from "./sheets.ts";
import { failure, message } from "./shell.ts";

/** Lo que se mueve o se copia, y la carpeta en la que está, si se sabe. */
export interface Moving {
  file?: FileEntry;
  folder?: FolderEntry;
  from: string | null;
}

/** El camino hasta la última carpeta elegida: lo siguiente suele ir al mismo sitio. */
let last: Place[] = [ROOT];

export function forgetLastFolder() {
  last = [ROOT];
}

const nameOf = (moving: Moving) => moving.file?.name ?? moving.folder!.name;

/** Elige una carpeta y hace `run` con ella; la hoja se cierra si sale bien. */
function chooseFolder(options: {
  title: string;
  confirm: string;
  doing: string;
  /** Por qué no vale la carpeta que se ve, si no vale. */
  refuses: (place: Place) => string | null;
  /** La carpeta que se mueve: no se puede entrar en ella. */
  skip?: FolderEntry;
  /** Bajo la lista: qué se va a dejar ahí. */
  note?: string;
  /** Se ha cerrado (también después de elegir). */
  closed?: () => void;
  /** Devuelve lo que queda por hacer con la hoja ya cerrada: decirlo. */
  run: (place: Place) => Promise<() => void>;
}) {
  let trail = [...last];
  let seq = 0;
  let busy = false;
  let closed = false;
  const here = () => trail.at(-1)!;

  const sheet = openSheet({
    title: options.title,
    tall: true,
    done: "Cancelar",
    onClose: () => {
      closed = true;
      seq++;
      options.closed?.();
    },
  });
  sheet.root.classList.add("sheet--picker");
  const place = el("h3", "picker-name");
  const back = button("picker-back", "Subir una carpeta", () => {
    trail.pop();
    show();
  }, icon("chevron-left", "lg"));
  const create = button("picker-new", "Nueva carpeta", newFolder, icon("folder-plus", "lg"));
  const list = el("div", "picker-list");
  const problem = el("p", "note is-problem");
  problem.setAttribute("role", "alert");
  const confirm = button("primary", options.confirm, () => void go());
  sheet.content.append(el("div", "picker-bar", back, place, create), list, el("div", "picker-foot", options.note ? el("p", "note", options.note) : null, problem, confirm));

  async function go() {
    if (busy) return;
    busy = true;
    problem.textContent = "";
    confirm.textContent = options.doing;
    confirm.disabled = true;
    const chosen = here();
    try {
      const after = await options.run(chosen);
      last = trail;
      sheet.close();
      after();
    } catch (error) {
      // Cerrada mientras tanto: se dice fuera.
      if (closed) return sayError(error);
      problem.textContent = explain(error);
      busy = false;
      drawConfirm();
    }
  }

  function drawConfirm() {
    const refused = options.refuses(here());
    confirm.textContent = refused ?? options.confirm;
    confirm.disabled = !!refused;
  }

  async function newFolder() {
    const parent = here();
    const name = await promptName({
      title: "Nueva carpeta",
      label: "Nombre",
      confirm: "Crear",
      check: nameProblem,
    });
    if (name == null) return;
    try {
      const made = await change<{ folder: FolderEntry }>("create_folder", { parentId: parent.id, parentPath: parent.path ?? "/", name });
      if (here() !== parent) return;
      trail.push({ title: made.folder.name, id: made.folder.id, path: joinPath(parent.path ?? "/", made.folder.name), virtual: null });
      show();
    } catch (error) {
      problem.textContent = explain(error);
    }
  }

  function draw(folders: FolderEntry[]) {
    const parent = here();
    const rows = el("div", "rows");
    for (const folder of sortFolders(folders)) {
      if (folder.id === options.skip?.id) continue;
      const open = button(
        "row-main",
        folder.name,
        () => {
          if (busy) return;
          trail.push({ title: folder.name, id: folder.id, path: joinPath(parent.path ?? "/", folder.name), virtual: null });
          show();
        },
        el("span", "row-icon folder", icon("folder", "lg")),
        el("span", "row-text", el("span", "row-name", folder.name)),
        icon("chevron-right"),
      );
      rows.append(el("div", "row", open));
    }
    list.replaceChildren(rows.childElementCount ? rows : message("folder-open", "Sin carpetas dentro", "Puedes dejarlo aquí o crear una."));
  }

  function show() {
    const mine = ++seq;
    const now = here();
    problem.textContent = "";
    place.textContent = now.title;
    back.hidden = trail.length < 2;
    drawConfirm();
    list.scrollTop = 0;
    list.replaceChildren(message("loader-circle", "Cargando…", ""));
    let drawn = false;
    const load = async (fresh: boolean): Promise<void> => {
      try {
        const listing = await listDir(now, fresh);
        if (mine !== seq) return;
        draw(listing.folders);
        if (!drawn) say(`${now.title}: ${listing.folders.length} carpetas`);
        drawn = true;
        if (listing.stale && !fresh) await load(true);
      } catch (error) {
        if (mine !== seq || drawn) return;
        // La carpeta de la última vez puede no estar ya.
        if (trail.length > 1 && trail.every((one, at) => one === last[at])) {
          trail = [ROOT];
          last = [ROOT];
          return show();
        }
        list.replaceChildren(failure("No se pudo abrir", error, show));
      }
    };
    void load(false);
  }
  show();
}

interface Moved {
  in_parts: { job: string; name: string }[];
  failed?: string[];
}

/** Mueve un archivo o una carpeta a la que se elija. */
export function moveTo(moving: Moving, done: () => void) {
  const { file, folder, from } = moving;
  const name = nameOf(moving);
  chooseFolder({
    title: "Mover a…",
    confirm: "Mover aquí",
    doing: "Moviendo…",
    skip: folder,
    refuses: (place) => {
      if (from != null && place.path === from) return "Ya está aquí";
      const own = folder && from != null ? joinPath(from, folder.name) : null;
      return own && place.path && isInside(place.path, own) ? "Está dentro de la que se mueve" : null;
    },
    async run(place) {
      const moved = await change<Moved | null>("move_entries", {
        files: file ? [fileIds(file)] : [],
        folders: folder ? [folder.id] : [],
        to: place.id,
        fileNames: file ? [file.name] : [],
        folderNames: folder ? [folder.name] : [],
      });
      if (moved?.failed?.length) throw moved.failed[0];
      return () => {
        if (moved?.in_parts.length) watchParts(moved.in_parts[0], place, done);
        else toast(`«${name}» está en ${place.title}`);
        done();
      };
    },
  });
}

/** O2 no mueve de una vez una carpeta de más de mil elementos: el backend lo
 * hace por partes, mientras la app siga abierta, y aquí se dice cómo acaba. */
function watchParts(part: Moved["in_parts"][number], place: Place, done: () => void) {
  toast(`«${part.name}» es muy grande y se mueve por partes. Deja Cúmulo abierto hasta que acabe.`, { stays: true });
  const listening = listen<{ jobs: { id: string; state: string; message: string }[] }>("queue-changed", ({ payload }) => {
    const job = payload.jobs.find((one) => one.id === part.job);
    if (job && job.state !== "done" && job.state !== "failed") return;
    void listening.then((stop) => stop());
    if (job?.state === "failed") sayError(job.message, "No se ha movido entera");
    else toast(`«${part.name}» está en ${place.title}`);
    done();
  });
}

/** Copia un archivo o una carpeta en la que se elija, sin descargarlos. */
export function copyTo(moving: Moving, done: () => void) {
  const { file, folder, from } = moving;
  const name = nameOf(moving);
  chooseFolder({
    title: "Copiar a…",
    confirm: "Copiar aquí",
    doing: "Copiando…",
    skip: folder,
    refuses: () => null,
    async run(place) {
      await change("copy_entries", {
        entries: [
          { id: file ? file.normal_id : folder!.id, folder: !!folder, split_path: null, name, same_folder: from != null && place.path === from },
        ],
        to: place.id,
      });
      return () => {
        toast(`Copia de «${name}» en ${place.title}`);
        done();
      };
    },
  });
}

/** Elige en qué carpeta dejar lo que se va a subir. `null`: ha dicho que no. */
export function chooseUploadFolder(note: string): Promise<Place | null> {
  return new Promise((resolve) => {
    chooseFolder({
      title: "Subir a…",
      confirm: "Subir aquí",
      doing: "Subir aquí",
      note,
      refuses: () => null,
      run: async (place) => () => resolve(place),
      closed: () => resolve(null),
    });
  });
}
