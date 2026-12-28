// Lo que cuelga de Inicio: Enlaces compartidos, Papelera y Ajustes.

import { invoke } from "@tauri-apps/api/core";
import { plural } from "../src/counts.ts";
import { call, change, logIn, status } from "./backend.ts";
import { KIND_ICONS, entryRow, folderLead, linkSheet } from "./browse.ts";
import { button, el, icon, loadImage, remembered, say, type IconName } from "./dom.ts";
import { formatDay, formatSize, formatSpan, formatUntil, kindOf, summarize, type Login } from "./files.ts";
import { actionSheet, confirmSheet, openSheet, toast } from "./sheets.ts";
import { message, moreButton, openScreen, segmented, type Screen, type TabKey } from "./shell.ts";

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
  const screen = openScreen(tab, { title: "Enlaces compartidos" });
  let seq = 0;
  let loaded = false;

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
      void load();
    } catch (error) {
      toast(String(error), { error: true });
    }
  }

  async function load(): Promise<void> {
    const mine = ++seq;
    screen.busy(true);
    if (!loaded) screen.content.replaceChildren(message("loader-circle", "Cargando…", ""));
    try {
      const links = await call<Share[]>("list_shares");
      if (mine !== seq) return;
      loaded = true;
      if (!links.length) {
        screen.content.replaceChildren(
          message("link", "Sin enlaces", "Los enlaces públicos que crees con «Compartir enlace» aparecerán aquí."),
        );
        return;
      }
      const rows = el("div", "rows");
      for (const link of links) {
        const name = link.name ?? (link.folder ? "Carpeta" : "Archivo");
        const several = !link.folder && (link.count ?? 1) > 1;
        const lead = link.folder
          ? folderLead()
          : el("span", "row-icon", icon(several ? "images" : KIND_ICONS[kindOf(name)], "lg"));
        if (link.thumbnail && !link.folder) loadImage(link.thumbnail, (image) => lead.replaceChildren(image));
        const detail = [
          link.created ? `Creado el ${formatDay(link.created)}` : "",
          link.uses ? plural(link.uses, "visita", "visitas") : "",
        ]
          .filter(Boolean)
          .join(" · ");
        const open = () =>
          linkSheet(link.url, name, [{ label: "Quitar el enlace", icon: "link-2-off", danger: true, run: () => remove(link, name) }]);
        rows.append(entryRow({ lead, name, detail: detail || link.url, open, menu: open }));
      }
      screen.content.replaceChildren(rows, el("p", "count", plural(links.length, "enlace", "enlaces")));
      say(`Enlaces compartidos: ${links.length}`);
    } catch (error) {
      if (mine !== seq || loaded) return;
      screen.content.replaceChildren(
        message("circle-alert", "No se pudieron leer los enlaces", String(error), button("primary", "Reintentar", () => void load())),
      );
    } finally {
      if (mine === seq) screen.busy(false);
    }
  }

  screen.onRefresh = () => load();
  screen.onLeave.push(() => {
    seq++;
  });
  void load();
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
  const screen = openScreen(tab, { title: "Papelera" });
  let seq = 0;
  let loaded = false;
  let items: TrashItem[] = [];

  const said = (outcome: TrashOutcome, done: string) => {
    if (outcome.failed.length) toast(`${outcome.failed[0].name}: ${outcome.failed[0].error}`, { error: true });
    else toast(done);
  };

  async function restore(item: TrashItem) {
    try {
      said(await change<TrashOutcome>("trash_restore", { items: [{ id: item.id, kind: item.kind }] }), `«${item.name}» ha vuelto a su sitio`);
    } catch (error) {
      toast(String(error), { error: true });
    }
    void load();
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
      toast(String(error), { error: true });
    }
    void load();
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
      if (outcome.not_deleted?.length) toast(`${outcome.not_deleted[0].name}: ${outcome.not_deleted[0].error}`, { error: true });
      else toast("Papelera vacía");
    } catch (error) {
      toast(String(error), { error: true });
    }
    void load();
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

  async function load(): Promise<void> {
    const mine = ++seq;
    screen.busy(true);
    if (!loaded) screen.content.replaceChildren(message("loader-circle", "Cargando…", ""));
    try {
      const list = await call<TrashList>("trash_list");
      if (mine !== seq) return;
      loaded = true;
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
      const rows = el("div", "rows");
      for (const item of items) {
        const lead =
          item.kind === "folder"
            ? folderLead()
            : el("span", "row-icon", icon(TRASH_ICONS[item.mediatype ?? ""] ?? KIND_ICONS[kindOf(item.name)], "lg"));
        const detail = [item.size != null ? formatSize(item.size) : "", item.expires ? `Se borra ${formatUntil(item.expires)}` : ""]
          .filter(Boolean)
          .join(" · ");
        rows.append(entryRow({ lead, name: item.name, detail, open: () => menu(item), menu: () => menu(item) }));
      }
      const count = el("p", "count", plural(items.length, "elemento", "elementos"));
      if (list.truncated) count.textContent += ". Hay más: O2 no los enseña todos de una vez.";
      screen.content.replaceChildren(note, rows, count);
      say(`Papelera: ${count.textContent}`);
    } catch (error) {
      if (mine !== seq || loaded) return;
      screen.content.replaceChildren(
        message("circle-alert", "No se pudo leer la papelera", String(error), button("primary", "Reintentar", () => void load())),
      );
    } finally {
      if (mine === seq) screen.busy(false);
    }
  }

  screen.onRefresh = () => load();
  screen.onLeave.push(() => {
    seq++;
  });
  void load();
  return screen;
}

// ---------- Ajustes ----------

type Theme = "auto" | "light" | "dark";

const THEMES: { key: Theme; label: string }[] = [
  { key: "auto", label: "Automático" },
  { key: "light", label: "Claro" },
  { key: "dark", label: "Oscuro" },
];

const themeChoice = remembered<Theme>("cumulo.ios.theme", THEMES.map((theme) => theme.key), "auto");

/** El tema elegido, en la página: «Automático» sigue al del iPhone. */
export function applyTheme() {
  const theme = themeChoice.get();
  if (theme === "auto") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
}

function fact(name: string, value: string) {
  return el("div", "fact", el("dt", "", name), el("dd", "", value));
}

export function openSettings(logOut: () => void) {
  const sheet = openSheet({ title: "Ajustes", tall: true });
  const account = el("dl", "facts");
  const session = el("dl", "facts");
  const note = el(
    "p",
    "note",
    "O2 cierra la sesión al rato de no usarla. Cúmulo la renueva sin SMS mientras Telefónica te recuerde: aquí se mide cuánto.",
  );
  const problem = el("p", "note is-problem");
  problem.setAttribute("role", "alert");

  const drawSession = async () => {
    const logins = await invoke<Login[]>("ios_logins").catch(() => [] as Login[]);
    const summary = summarize(logins);
    const last = logins.at(-1);
    session.replaceChildren();
    if (last) session.append(fact("Última sesión", `hace ${formatSpan(Date.now() / 1000 - last.at)}, ${last.shown ? "con SMS" : "sin SMS"}`));
    session.append(fact("Renovada sin SMS", plural(summary.renewals, "vez", "veces")));
    session.append(fact("Ha llegado a durar", summary.longest == null ? "Sin datos aún" : formatSpan(summary.longest)));
    if (summary.askedAgain.length) {
      session.append(fact("Volvió a pedir el SMS a", summary.askedAgain.slice(-3).map(formatSpan).join(", ")));
    }
  };

  const renew = button("secondary", "Renovar la sesión ahora", () => {
    renew.disabled = true;
    problem.textContent = "";
    void logIn()
      .then(drawSession, (error) => {
        problem.textContent = String(error);
      })
      .finally(() => {
        renew.disabled = false;
      });
  });
  const out = button("danger", "Cerrar sesión", async () => {
    const sure = await confirmSheet({
      title: "¿Cerrar sesión?",
      message: "Para volver a entrar hará falta el SMS de O2.",
      confirm: "Cerrar sesión",
      danger: true,
    });
    if (!sure) return;
    out.disabled = true;
    try {
      await invoke("logout");
      sheet.root.close();
      logOut();
    } catch (error) {
      problem.textContent = String(error);
      out.disabled = false;
    }
  });

  const theme = segmented("Apariencia", THEMES, themeChoice.get(), (key) => {
    themeChoice.set(key);
    applyTheme();
  });

  sheet.content.append(
    el("h3", "sheet-heading", "Cuenta"),
    account,
    el("h3", "sheet-heading", "Apariencia"),
    theme,
    el("h3", "sheet-heading", "Sesión"),
    session,
    note,
    renew,
    problem,
    out,
    el("p", "note", "Cúmulo para iPhone, en pruebas. Cliente no oficial, sin relación con Telefónica ni O2."),
  );

  account.append(fact("Teléfono", "…"));
  void status().then(
    (found) => {
      account.replaceChildren(fact("Teléfono", found.phone ?? "—"));
      if (found.storage) {
        const { used, quota, nolimit } = found.storage;
        account.append(fact("Espacio", nolimit ? formatSize(used) : `${formatSize(used)} de ${formatSize(quota)}`));
      }
    },
    (error) => account.replaceChildren(fact("Cuenta", String(error))),
  );
  void drawSession();
}
