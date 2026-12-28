// Buscar en toda la cuenta, o solo dentro de la carpeta desde la que se abre.

import { plural } from "../src/counts.ts";
import { call } from "./backend.ts";
import { entryRow, fileDetail, fileMenu, folderLead, folderMenu, openFile, openFolder, picture, type Context } from "./browse.ts";
import { button, el, icon, say } from "./dom.ts";
import { lastSegment, parentPath, sortFiles, sortFolders, type FileEntry, type FolderEntry } from "./files.ts";
import { paged } from "./load.ts";
import { active, foldersWithFileFilters, NO_FILTERS, pills, searchRequest, without, type Filters } from "./search-filters.ts";
import { openFilters } from "./search-sheet.ts";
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
  // Duran lo que la pantalla.
  let filters: Filters = { ...NO_FILTERS };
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

  const filterButton = button("search-filters", "Filtros", () => {
    input.blur();
    openFilters(filters, setFilters);
  }, icon("sliders-horizontal", "lg"));
  const badge = el("span", "filters-badge");
  badge.setAttribute("aria-hidden", "true");
  filterButton.append(badge);
  const applied = el("div", "applied");
  applied.setAttribute("role", "group");
  applied.setAttribute("aria-label", "Filtros puestos");
  const drawFilters = () => {
    const count = active(filters);
    badge.textContent = String(count);
    badge.hidden = !count;
    filterButton.classList.toggle("is-on", !!count);
    filterButton.setAttribute("aria-label", count ? `Filtros: ${plural(count, "puesto", "puestos")}` : "Filtros");
    applied.replaceChildren(
      ...pills(filters).map((pill, index) => {
        const chip = button("applied-pill", pill.label, () => {
          setFilters(without(filters, pill.key));
          // La pastilla ya no está: a la que ocupa su sitio, o al botón.
          const rest = applied.querySelectorAll<HTMLElement>("button");
          (rest[Math.min(index, rest.length - 1)] ?? filterButton).focus({ preventScroll: true });
        }, el("span", "applied-face", el("span", "applied-text", pill.label), icon("x")));
        chip.setAttribute("aria-label", `Quitar «${pill.label}»`);
        return chip;
      }),
    );
    applied.hidden = !applied.childElementCount;
  };
  function setFilters(next: Filters) {
    filters = next;
    drawFilters();
    screen.body.scrollTop = 0;
    void run();
  }
  drawFilters();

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
  screen.content.append(el("div", "search-head", el("div", "search-row", field, filterButton), chips, applied), results);

  const context: Context = { tab, reload: () => run() };

  const hint = () =>
    results.replaceChildren(message("search", "Busca por nombre", "Carpetas y archivos de toda tu cuenta. Con dos letras basta."));

  async function run() {
    window.clearTimeout(timer);
    const query = input.value.trim();
    clear.hidden = !input.value;
    const mine = ++seq;
    const wanted = searchRequest({ query, type, within: here && within ? within.path : null, filters, today: new Date() });
    if (!wanted) {
      screen.busy(false);
      hint();
      return;
    }
    if (foldersWithFileFilters(type, filters)) {
      screen.busy(false);
      const fix = button("primary", "Quitar tamaño y fecha", () => {
        setFilters(without(without(filters, "size"), "date"));
        filterButton.focus({ preventScroll: true });
      });
      results.replaceChildren(message("folder", "Sin tamaño ni fecha", "Las carpetas no se pueden filtrar por tamaño ni por fecha.", fix));
      say("Las carpetas no se pueden filtrar por tamaño ni por fecha");
      return;
    }
    screen.busy(true);
    // Sin nada que dejar a la vista, se dice que se está en ello.
    if (!results.querySelector(".rows")) results.replaceChildren(message("loader-circle", "Buscando…", ""));
    try {
      const found = await call<Found>("search_account", { filters: wanted });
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
      const scope = here && within ? ` en ${within.name}` : "";
      const filtered = active(filters);
      const text = filtered
        ? `Hay ${plural(filtered, "filtro puesto", "filtros puestos")}: nada${query ? ` con «${query}»` : ""}${scope} los cumple.`
        : `Nada se llama como «${query}»${scope}.`;
      const clearAll = button("secondary", "Quitar filtros", () => {
        setFilters({ ...NO_FILTERS });
        filterButton.focus({ preventScroll: true });
      });
      results.replaceChildren(message("search", "Sin resultados", text, filtered ? clearAll : undefined));
      say("Sin resultados");
      return;
    }
    // Cuáles son los primeros, si hay más, ya lo ha dicho el backend; aquí, el
    // orden de las carpetas (el alfabeto en español).
    const order = filters.order;
    const folders = order === "name" ? sortFolders(found.folders) : found.folders;
    const files = order ? sortFiles(found.files, order) : found.files;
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
