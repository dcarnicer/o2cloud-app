// Lo que cuelga de Inicio: Enlaces compartidos y Papelera.

import { plural } from "../src/counts.ts";
import { call, change } from "./backend.ts";
import { KIND_ICONS, entryRow, folderLead, linkSheet } from "./browse.ts";
import { el, icon, loadImage, say, type IconName } from "./dom.ts";
import { formatDay, formatSize, formatUntil, kindOf } from "./files.ts";
import { paged, source, type Source } from "./load.ts";
import { actionSheet, confirmSheet, sayError, toast } from "./sheets.ts";
import { message, moreButton, openScreen, type Screen, type TabKey } from "./shell.ts";

// ---------- Enlaces compartidos ----------

interface Share {
  id: number;
  url: string;
  folder: boolean;
  name: string | null;
  uses: number | null;
  count: number | null;
  created: string | null;
  thumbnail: string | null;
}

export function openShares(tab: TabKey): Screen {
  const screen = openScreen(tab, { title: "Enlaces compartidos", route: { screen: "shares" } });

  async function remove(link: Share, name: string) {
    const sure = await confirmSheet({
      title: `¿Quitar el enlace de «${name}»?`,
      message: "Quien lo tenga dejará de poder verlo. El archivo se queda en tu cuenta.",
      confirm: "Quitar el enlace",
      icon: "link-2-off",
      danger: true,
    });
    if (!sure) return;
    try {
      await change("unshare_link", { linkId: link.id, folder: link.folder });
      toast("Enlace quitado");
      void view.load(true);
    } catch (error) {
      sayError(error, "No se ha quitado el enlace");
    }
  }

  function draw(links: Share[]) {
    if (!links.length) {
      screen.content.replaceChildren(
        message("link", "Sin enlaces", "Los enlaces públicos que crees con «Compartir enlace» aparecerán aquí."),
      );
      return;
    }
    const pages = paged({
      screen,
      list: el("div", "rows"),
      count: links.length,
      make: (index) => shareRow(links[index]),
      end: el("p", "count", plural(links.length, "enlace", "enlaces")),
    });
    const at = screen.body.scrollTop;
    screen.content.replaceChildren(...pages.nodes);
    pages.reach(at);
    screen.body.scrollTop = at;
    say(`Enlaces compartidos: ${links.length}`);
  }

  function shareRow(link: Share): HTMLElement {
    const name = link.name ?? (link.folder ? "Carpeta" : "Archivo");
    const several = !link.folder && (link.count ?? 1) > 1;
    const lead = link.folder ? folderLead() : el("span", "row-icon", icon(several ? "images" : KIND_ICONS[kindOf(name)], "lg"));
    if (link.thumbnail && !link.folder) loadImage(link.thumbnail, (image) => lead.replaceChildren(image));
    const detail = [
      link.created ? `Creado el ${formatDay(link.created)}` : "",
      link.uses ? plural(link.uses, "visita", "visitas") : "",
    ]
      .filter(Boolean)
      .join(" · ");
    const open = () =>
      linkSheet(link.url, name, [{ label: "Quitar el enlace", icon: "link-2-off", danger: true, run: () => remove(link, name) }]);
    return entryRow({ lead, name, detail: detail || link.url, open, menu: open });
  }

  const view: Source = source(screen, {
    problem: "No se pudieron leer los enlaces",
    read: () => call<Share[]>("list_shares"),
    draw,
  });
  screen.onRefresh = () => view.load(true);
  screen.whenSeen(() => void view.load(false));
  return screen;
}

// ---------- Papelera ----------

interface TrashItem {
  id: number;
  kind: "folder" | "file" | "unknown";
  name: string;
  mediatype: string | null;
  size: number | null;
  deleted: string | null;
  expires: string | null;
}

interface TrashList {
  items: TrashItem[];
  trash_size: number;
  trash_expiry_minutes: number | null;
  truncated: boolean;
}

interface TrashOutcome {
  done: { name: string }[];
  failed: { name: string; error: string }[];
}

const TRASH_ICONS: Record<string, IconName> = { picture: "file-image", video: "file-video-camera", audio: "file-music" };

export function openTrash(tab: TabKey): Screen {
  const screen = openScreen(tab, { title: "Papelera", route: { screen: "trash" } });
  let items: TrashItem[] = [];

  const said = (outcome: TrashOutcome, done: string) => {
    if (outcome.failed.length) sayError(outcome.failed[0].error, `No se ha podido con «${outcome.failed[0].name}»`);
    else toast(done);
  };

  async function restore(item: TrashItem) {
    try {
      said(await change<TrashOutcome>("trash_restore", { items: [{ id: item.id, kind: item.kind }] }), `«${item.name}» ha vuelto a su sitio`);
    } catch (error) {
      sayError(error, "No se ha restaurado");
    }
    void view.load(true);
  }

  async function erase(item: TrashItem) {
    const sure = await confirmSheet({
      title: `¿Borrar «${item.name}» para siempre?`,
      message: "No se puede deshacer.",
      confirm: "Borrar para siempre",
      icon: "trash-2",
      danger: true,
    });
    if (!sure) return;
    try {
      said(await change<TrashOutcome>("trash_delete", { items: [{ id: item.id, kind: item.kind }] }), `«${item.name}» se ha borrado`);
    } catch (error) {
      sayError(error, "No se ha borrado");
    }
    void view.load(true);
  }

  async function empty() {
    const sure = await confirmSheet({
      title: "¿Vaciar la papelera?",
      message: `${plural(items.length, "elemento se borrará", "elementos se borrarán")} para siempre. No se puede deshacer.`,
      confirm: "Vaciar la papelera",
      icon: "trash-2",
      danger: true,
    });
    if (!sure) return;
    screen.busy(true);
    try {
      const outcome = await change<{ left: number | null; not_deleted: { name: string; error: string }[] }>("trash_empty", {});
      if (outcome.not_deleted?.length) sayError(outcome.not_deleted[0].error, `No se ha borrado «${outcome.not_deleted[0].name}»`);
      else toast("Papelera vacía");
    } catch (error) {
      sayError(error, "No se ha vaciado la papelera");
    }
    void view.load(true);
  }

  const menu = (item: TrashItem) =>
    actionSheet({
      title: item.name,
      message: item.expires ? `O2 lo borrará para siempre ${formatUntil(item.expires)}.` : undefined,
      actions: [
        {
          label: "Restaurar",
          icon: "rotate-ccw",
          blocked: item.kind === "unknown" ? "O2 no dice qué es: restáuralo desde su web." : null,
          run: () => restore(item),
        },
        {
          label: "Borrar para siempre",
          icon: "trash-2",
          danger: true,
          blocked: item.kind === "unknown" ? "O2 no dice qué es: bórralo desde su web." : null,
          run: () => erase(item),
        },
      ],
    });

  function trashRow(item: TrashItem): HTMLElement {
    const lead =
      item.kind === "folder"
        ? folderLead()
        : el("span", "row-icon", icon(TRASH_ICONS[item.mediatype ?? ""] ?? KIND_ICONS[kindOf(item.name)], "lg"));
    const detail = [item.size != null ? formatSize(item.size) : "", item.expires ? `Se borra ${formatUntil(item.expires)}` : ""]
      .filter(Boolean)
      .join(" · ");
    return entryRow({ lead, name: item.name, detail, open: () => menu(item), menu: () => menu(item) });
  }

  function draw(list: TrashList) {
    items = list.items;
    screen.setActions(...(items.length ? [moreButton("Opciones de la papelera", () =>
      actionSheet({ title: "Papelera", actions: [{ label: "Vaciar la papelera…", icon: "trash-2", danger: true, run: empty }] }),
    )] : []));
    if (!items.length) {
      screen.content.replaceChildren(message("trash-2", "La papelera está vacía", "Lo que borres pasa por aquí antes de irse para siempre."));
      return;
    }
    const days = list.trash_expiry_minutes ? Math.round(list.trash_expiry_minutes / 1440) : 0;
    const note = el(
      "p",
      "list-note",
      `${formatSize(list.trash_size)} en la papelera.${days ? ` O2 borra para siempre lo que lleva ${plural(days, "día", "días")} aquí.` : ""}`,
    );
    const count = el("p", "count", plural(items.length, "elemento", "elementos"));
    if (list.truncated) count.textContent += ". Hay más: O2 no los enseña todos de una vez.";
    const pages = paged({ screen, list: el("div", "rows"), count: items.length, make: (index) => trashRow(items[index]), end: count });
    const at = screen.body.scrollTop;
    screen.content.replaceChildren(note, ...pages.nodes);
    pages.reach(at);
    screen.body.scrollTop = at;
    say(`Papelera: ${count.textContent}`);
  }

  const view: Source = source(screen, {
    problem: "No se pudo leer la papelera",
    read: () => call<TrashList>("trash_list"),
    draw,
  });
  screen.onRefresh = () => view.load(true);
  screen.whenSeen(() => void view.load(false));
  return screen;
}
