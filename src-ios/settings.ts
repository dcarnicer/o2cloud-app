// Ajustes: la cuenta, la apariencia, la sesión, lo que la app ocupa en el
// iPhone y lo que es la app (su versión, sus licencias y el diagnóstico).

import { invoke } from "@tauri-apps/api/core";
import { agree, plural } from "../src/counts.ts";
import { dressBars } from "./android.ts";
import { currentConnection, logIn, status } from "./backend.ts";
import { backupSection } from "./backup.ts";
import { backupFact, type Backup } from "./backup-text.ts";
import { button, el, icon, remembered } from "./dom.ts";
import { explain, wasCancelled } from "./errors.ts";
import { formatSize, formatSpan, summarize, type Login } from "./files.ts";
import { readNotices } from "./licences.ts";
import { note, noted, report } from "./log.ts";
import { ANDROID, FOR, PHONE } from "./phone.ts";
import { fact, heading, row, toggle } from "./rows.ts";
import { confirmSheet, copyText, openSheet, sayError, toast } from "./sheets.ts";
import { segmented } from "./shell.ts";
import { copiesNow, mobileAllowed, onUploads, setMobileData, uploadsValue } from "./uploads.ts";

const PROJECT = "https://github.com/dcarnicer/o2cloud-app";

// ---------- Apariencia ----------

type Theme = "auto" | "light" | "dark";

const THEMES: { key: Theme; label: string }[] = [
  { key: "auto", label: "Automático" },
  { key: "light", label: "Claro" },
  { key: "dark", label: "Oscuro" },
];

const themeChoice = remembered<Theme>("cumulo.ios.theme", THEMES.map((theme) => theme.key), "auto");

/** El tema elegido, en la página: «Automático» sigue al del teléfono. */
export function applyTheme() {
  const theme = themeChoice.get();
  if (theme === "auto") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
  dressBars(theme);
}

// ---------- Una versión nueva ----------

interface Update {
  version: string;
  url: string;
}

const CHECKED = "cumulo.ios.update-checked";
const DAY_MS = 24 * 3_600_000;

let found: Update | null = null;
let told: () => void = () => {};

export const hasUpdate = () => found != null;

/** Avisa cuando se sabe que hay una versión nueva: el punto de Ajustes. */
export function onUpdate(run: () => void) {
  told = run;
}

async function lookForUpdate(): Promise<Update | null> {
  found = await invoke<Update | null>("ios_update");
  told();
  return found;
}

/** Una vez al día mira si hay una versión nueva. Sin red, otro día. */
export function checkForUpdate() {
  try {
    const last = Number(localStorage.getItem(CHECKED) ?? 0);
    if (Date.now() - last < DAY_MS && Date.now() >= last) return;
    localStorage.setItem(CHECKED, String(Date.now()));
  } catch {
    // Sin poder recordarlo, se mira.
  }
  lookForUpdate().then(
    // Con una pendiente, mañana y en cada arranque: el punto no se pierde.
    (update) => update && localStorage.removeItem(CHECKED),
    (error) => note("ios_update", error),
  );
}

// ---------- La hoja ----------

interface About {
  version: string;
  device: string;
  cli: string;
}

const openPage = (path: string) => invoke("ios_open_page", { url: PROJECT + path }).catch((error) => sayError(error));

export function openSettings(logOut: () => void) {
  const sheet = openSheet({
    title: "Ajustes",
    tall: true,
    onClose: () => {
      stopFollowing();
      backup.stop();
    },
  });
  const about = invoke<About>("ios_about").catch(() => null);

  // ---------- La cuenta y la sesión ----------

  const account = el("dl", "facts", fact("Teléfono", "…"));
  const session = el("dl", "facts");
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
        problem.textContent = explain(error);
      })
      .finally(() => {
        renew.disabled = false;
      });
  });
  const out = button("danger", "Cerrar sesión", async () => {
    const sure = await confirmSheet({
      title: "¿Cerrar sesión?",
      message: `Para volver a entrar hará falta el SMS de O2.${uploadsValue() ? " Lo que queda por subir seguirá cuando vuelvas a entrar con esta cuenta." : ""}`,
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
      problem.textContent = explain(error);
      out.disabled = false;
    }
  });

  void status().then(
    ({ phone, storage }) => {
      account.replaceChildren(fact("Teléfono", phone ?? "—"));
      if (storage) {
        const { used, quota, nolimit } = storage;
        account.append(fact("Espacio", nolimit ? formatSize(used) : `${formatSize(used)} de ${formatSize(quota)}`));
      }
    },
    (error) => account.replaceChildren(fact("Cuenta", explain(error))),
  );
  void drawSession();

  // ---------- La copia automática y las subidas ----------

  const backup = backupSection();
  const mobile = toggle("Subir con datos móviles", mobileAllowed(), (on) => setMobileData(on));
  const copies = el("p", "note");
  const drawUploads = () => {
    mobile.setAttribute("aria-checked", String(mobileAllowed()));
    const { count, bytes } = copiesNow();
    copies.textContent = `Sin activarlo, las subidas esperan a la Wi‑Fi.${
      count ? ` Ahora ${agree(count, "espera", "esperan")} ${plural(count, "archivo", "archivos")}: ${formatSize(bytes)} en el ${PHONE}, hasta que ${agree(count, "suba", "suban")}.` : ""
    }`;
  };
  drawUploads();
  const stopFollowing = onUploads((news) => news === "queue" && drawUploads());

  // ---------- Lo que ocupa en el iPhone ----------

  const space = el("dl", "facts", fact("Lo guardado para ir más rápido", "…"));
  const empty = button("secondary", "Vaciar la caché", async () => {
    empty.disabled = true;
    try {
      drawSpace(await invoke<Record<string, number>>("clear_cache"));
      toast("Caché vacía");
    } catch (error) {
      sayError(error, "No se ha vaciado la caché");
    }
    empty.disabled = false;
  });
  const drawSpace = (usage: Record<string, number>) => {
    // Lo que un movimiento por partes necesita se queda.
    const total = Object.entries(usage).reduce((sum, [key, bytes]) => (key === "pending" ? sum : sum + bytes), 0);
    space.replaceChildren(fact("Lo guardado para ir más rápido", formatSize(total)));
  };
  void invoke<Record<string, number>>("cache_usage").then(drawSpace, () => space.replaceChildren(fact("Lo guardado para ir más rápido", "—")));

  // ---------- La app ----------

  const update = row(
    "circle-check",
    "Buscar una versión nueva",
    async () => {
      if (found) return void openPage(`/releases/tag/ios-v${found.version}`);
      update.disabled = true;
      try {
        if (!(await lookForUpdate())) toast("Tienes la última versión");
      } catch (error) {
        note("ios_update", error);
        sayError(error, "No se ha podido mirar");
      }
      update.disabled = false;
      drawUpdate();
    },
  );
  const version = el("dl", "facts", fact("Versión", "…"));
  const drawUpdate = () => {
    if (!found) return;
    update.classList.add("is-news");
    update.querySelector(".group-icon")!.replaceChildren(icon("download", "md"));
    update.querySelector(".group-label")!.textContent = `Hay una versión nueva: ${found.version}`;
    update.querySelector(".link-value")!.textContent = "Ver cómo instalarla";
  };
  drawUpdate();
  void about.then((facts) => {
    if (facts) version.replaceChildren(fact("Versión", facts.version), fact("o2cloud-cli incluido", facts.cli));
  });

  sheet.content.append(
    heading("Cuenta"),
    account,
    heading("Apariencia"),
    segmented("Apariencia", THEMES, themeChoice.get(), (key) => {
      themeChoice.set(key);
      applyTheme();
    }),
    heading("Copia automática"),
    ...backup.nodes,
    heading("Subidas"),
    el("div", "group", mobile),
    copies,
    heading("Sesión"),
    session,
    el("p", "note", "O2 cierra la sesión al rato de no usarla. Cúmulo la renueva sin SMS mientras Telefónica te recuerde: aquí se mide cuánto."),
    renew,
    problem,
    out,
    heading(`Espacio en el ${PHONE}`),
    space,
    el("p", "note", "Los listados de tus carpetas y lo que se descarga para verlo. Vaciarla no borra nada de O2 Cloud."),
    empty,
    heading("Acerca de"),
    version,
    el(
      "div",
      "group",
      update,
      row("info", "Licencias", () => void openLicences()),
      row("link", "Página del proyecto", () => void openPage("")),
      row("copy", "Copiar diagnóstico", () => void copyReport(about)),
    ),
    el(
      "p",
      "note",
      `Cúmulo para ${FOR}, en pruebas. Es un cliente no oficial de O2 Cloud, sin relación con Telefónica ni O2. «Copiar diagnóstico» copia la versión y los últimos errores, sin nombres de archivos, enlaces ni tu teléfono.`,
    ),
  );
}

/** Las licencias de lo que la app lleva dentro. Solo se cargan al abrirlas. */
async function openLicences() {
  const sheet = openSheet({ title: "Licencias", tall: true });
  const { default: text } = await import("../THIRD_PARTY_NOTICES.md?raw");
  for (const { title, text: words } of readNotices(text)) sheet.content.append(title ? heading(words) : el("p", "licence", words));
}

async function copyReport(about: Promise<About | null>) {
  const [facts, logins, backup] = await Promise.all([
    about,
    invoke<Login[]>("ios_logins").catch(() => [] as Login[]),
    invoke<Backup>("ios_backup").catch(() => null),
  ]);
  const summary = summarize(logins);
  const text = report(
    [
      ["Versión", facts?.version ?? "?"],
      [ANDROID ? "Teléfono" : "iPhone", facts?.device ?? "?"],
      ["o2cloud-cli", facts?.cli ?? "?"],
      ["Conexión", { ok: "bien", offline: "sin conexión", login: "sesión caducada" }[currentConnection()]],
      ["Copia automática", backup ? backupFact(backup) : "?"],
      ["Sesiones renovadas sin SMS", String(summary.renewals)],
      ["La más larga", summary.longest == null ? "sin datos" : formatSpan(summary.longest)],
    ],
    noted().filter((entry) => !wasCancelled(entry.text)),
  );
  await copyText(text, "Diagnóstico copiado");
}
