// Buscar en toda la cuenta, o solo dentro de la carpeta desde la que se abre.

import { plural } from "../src/counts.ts";
import { call } from "./backend.ts";
import { entryRow, fileDetail, fileMenu, folderLead, folderMenu, openFile, openFolder, picture, type Context } from "./browse.ts";
import { button, el, icon, say } from "./dom.ts";
import { lastSegment, parentPath, type FileEntry, type FolderEntry } from "./files.ts";
import { paged } from "./load.ts";
import { failure, message, openScreen, type TabKey } from "./shell.ts";

interface Found {
  folders: (FolderEntry & { path: string })[];
  files: FileEntry[];
  truncated: boolean;
}

const TYPES: { key: string; label: string }[] = [
  { key: "", label: "Todo" },
  { key: "photo", label: "Fotos" },
  { key: "video", label: "Vídeos" },
  { key: "music", label: "Música" },
  { key: "document", label: "Documentos" },
  { key: "folder", label: "Carpetas" },
];

/** La pantalla de búsqueda. `within`: la carpeta desde la que se abre, para
 * poder buscar solo en ella. */
export function openSearch(tab: TabKey, within: { path: string; name: string } | null) {
  const screen = openScreen(tab, { title: "Buscar" });
  let type = "";
  let here = !!within;
  let seq = 0;
  let timer = 0;

  const input = el("input", "search-input");
  input.type = "search";
  input.placeholder = within ? `Buscar en ${within.name}` : "Buscar en O2 Cloud";
  input.setAttribute("aria-label", "Buscar");
  input.autocapitalize = "none";
  input.autocomplete = "off";
  input.spellcheck = false;
  input.enterKeyHint = "search";
  const clear = button("search-clear", "Borrar la búsqueda", () => {
    input.value = "";
    input.focus();
    run();
  }, icon("x", "md"));
  const field = el("form", "search-field", icon("search", "md"), input, clear);
  field.setAttribute("role", "search");
  field.addEventListener("submit", (event) => {
    event.preventDefault();
    input.blur();
    run();
  });

  const chips = el("div", "chips");
  chips.setAttribute("role", "group");
  chips.setAttribute("aria-label", "Qué buscar");
  const drawChips = () => {
    chips.replaceChildren();
    if (within) {
      for (const [scoped, label] of [[true, within.name], [false, "O2 Cloud"]] as const) {
        const chip = button("chip is-scope", label, () => {
          here = scoped;
          input.placeholder = scoped ? `Buscar en ${within.name}` : "Buscar en O2 Cloud";
          drawChips();
          run();
        });
        chip.setAttribute("aria-pressed", String(here === scoped));
        chips.append(chip);
      }
      chips.append(el("span", "chips-gap"));
    }
    for (const one of TYPES) {
      const chip = button("chip", one.label, () => {
        type = one.key;
        drawChips();
        run();
      });
      chip.setAttribute("aria-pressed", String(type === one.key));
      chips.append(chip);
    }
  };
  drawChips();

  const results = el("div", "results");
  // Arrastrar los resultados esconde el teclado, que tapa los de abajo.
  results.addEventListener("touchmove", () => input.blur(), { passive: true });
  screen.content.append(el("div", "search-head", field, chips), results);

  const context: Context = { tab, reload: () => run() };

  const hint = () =>
    results.replaceChildren(message("search", "Busca por nombre", "Carpetas y archivos de toda tu cuenta. Con dos letras basta."));

  async function run() {
    window.clearTimeout(timer);
    const query = input.value.trim();
    clear.hidden = !input.value;
    const mine = ++seq;
    if (query.length < 2) {
      screen.busy(false);
      hint();
      return;
    }
    screen.busy(true);
    try {
      const found = await call<Found>("search_account", {
        filters: { query, ...(type ? { types: [type] } : {}), ...(here && within ? { within: within.path } : {}) },
      });
      if (mine !== seq) return;
      draw(found, query);
    } catch (error) {
      if (mine !== seq) return;
      results.replaceChildren(failure("No se pudo buscar", error, () => void run()));
    } finally {
      if (mine === seq) screen.busy(false);
    }
  }

  function draw(found: Found, query: string) {
    const total = found.folders.length + found.files.length;
    if (!total) {
      results.replaceChildren(message("search", "Sin resultados", `Nada se llama como «${query}»${here && within ? ` en ${within.name}` : ""}.`));
      say("Sin resultados");
      return;
    }
    const { folders, files } = found;
    const folderRow = (folder: Found["folders"][number]) => {
      const open = () => void openFolder(tab, { title: folder.name, id: folder.id, path: folder.path, virtual: null });
      return entryRow({
        lead: folderLead(),
        name: folder.name,
        detail: `En ${lastSegment(parentPath(folder.path))}`,
        open,
        menu: () => folderMenu(folder, context, open),
      });
    };
    const fileRow = (index: number) => {
      const file = files[index];
      const row = entryRow({
        lead: picture("row-icon", file),
        name: file.name,
        detail: fileDetail(file, true),
        open: () => openFile(files, index, context, row.querySelector("button")),
        menu: () => fileMenu(file, context),
      });
      return row;
    };
    const count = el("p", "count", plural(total, "resultado", "resultados"));
    if (found.truncated) count.textContent += ". Hay más: afina la búsqueda.";
    const pages = paged({
      screen,
      list: el("div", "rows"),
      count: total,
      make: (index) => (index < folders.length ? folderRow(folders[index]) : fileRow(index - folders.length)),
      end: count,
    });
    results.replaceChildren(...pages.nodes);
    pages.reach();
    say(count.textContent ?? "");
  }

  input.addEventListener("input", () => {
    clear.hidden = !input.value;
    window.clearTimeout(timer);
    timer = window.setTimeout(run, 350);
  });
  clear.hidden = true;
  hint();
  screen.onLeave.push(() => {
    seq++;
    window.clearTimeout(timer);
  });
  // Al llegar, el teclado ya está: es a lo que se viene. El foco va ahora,
  // dentro del toque que abre la pantalla: iOS no saca el teclado si llega
  // después, por su cuenta. Sin desplazar, que la pantalla aún está entrando.
  input.focus({ preventScroll: true });
  return screen;
}
