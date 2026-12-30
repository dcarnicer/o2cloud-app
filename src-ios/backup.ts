// La copia automática de las fotos: cómo está, seguida mientras la app está
// abierta, y su parte de Ajustes. Qué se sube lo decide el backend
// (src-tauri/src/ios_backup.rs); lo que se dice, backup-text.ts.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { backupLine, earlierText, lookingText, noneEarlier, type Backup, type Earlier } from "./backup-text.ts";
import { call, renewQuietly, status } from "./backend.ts";
import { el, icon, type IconName } from "./dom.ts";
import { needsLogin } from "./errors.ts";
import { note } from "./log.ts";
import { ANDROID, PHONE } from "./phone.ts";
import { nothingBeyond } from "./queue.ts";
import { row, toggle } from "./rows.ts";
import { actionSheet, confirmSheet, sayError, toast } from "./sheets.ts";
import { onUploads, setBeyond, uploadsNow } from "./uploads.ts";

let now: Backup | null = null;
let started = false;
let active = false;
/** Ya se ha intentado renovar la sesión que le hacía falta para mirar. */
let triedSession = false;
const watchers = new Set<() => void>();

function take(backup: Backup) {
  if (!active) return;
  now = backup;
  setBeyond(backup.waiting);
  if (!needsLogin(backup.problem ?? "")) triedSession = false;
  else if (!triedSession) {
    // Como con las subidas: muchas veces se renueva sola, y el backend vuelve a
    // mirar. Si no, lo pide el aviso de abajo.
    triedSession = true;
    void renewQuietly();
  }
  for (const watcher of watchers) watcher();
}

async function read() {
  try {
    take(await invoke<Backup>("ios_backup"));
  } catch (error) {
    note("ios_backup", error);
  }
}

/** Desde que hay sesión. */
export function startBackup() {
  active = true;
  if (!started) {
    started = true;
    void listen<Backup>("ios-backup-changed", ({ payload }) => take(payload));
    document.addEventListener("visibilitychange", () => {
      if (document.hidden || !active) return;
      triedSession = false;
      void read();
    });
  }
  void read();
}

export function stopBackup() {
  active = false;
  now = null;
  setBeyond(nothingBeyond());
  watchers.clear();
}

/** Con la copia activada, en «En espera» no están todas. */
export const backupIsOn = () => !!now?.enabled;

// ---------- Activarla ----------

const POINTS: [IconName, string, string][] = [
  ["images", "Lo nuevo, a Cámara", ANDROID
      ? "Las fotos y los vídeos que hagas desde ahora, con Wi‑Fi. Lo de otras apps, como los chats, no. Las que ya tienes, si lo pides después."
      : "Las fotos y los vídeos que hagas o guardes desde ahora, con Wi‑Fi. Las que ya tienes, si lo pides después."],
  [
    "circle-check",
    "Ninguna repetida",
    "Las que ya estén en O2 Cloud no se suben otra vez, aunque las subiera la app de O2. Si esa app también hace copia, desactívala: con las dos a la vez, una puede repetir lo de la otra.",
  ],
  ANDROID
    ? ["clock", "También sin abrirla", "Suben al poco de hacerlas, aunque Cúmulo esté cerrada. Algunos teléfonos no dejan, por ahorrar batería: entonces, al abrirla."]
    : ["clock", "Cuando iOS deja", "Al abrir Cúmulo y, con ella cerrada, de vez en cuando: la hora la elige iOS. Si la quitas del selector de apps, espera a que la abras."],
  ["trash-2", "No borra nada", `Si borras una foto del ${PHONE}, en O2 Cloud se queda. Y al revés.`],
];

const openIosSettings = () => void invoke("ios_open_settings").catch((error) => sayError(error, "No se han abierto los ajustes"));

const change = (backup: Backup) =>
  call<Backup>("ios_backup_set", { enabled: backup.enabled, videos: backup.videos, liveVideos: backup.live_videos });

async function turnOn(backup: Backup) {
  const sure = await confirmSheet({
    title: "Copia automática de fotos",
    body: el("ul", "welcome-points", ...POINTS.map(([name, title, text]) => el("li", "", icon(name, "lg"), el("div", "", el("strong", "", title), el("p", "", text))))),
    confirm: "Activar",
  });
  if (!sure) return;
  const after = await change({ ...backup, enabled: true });
  take(after);
  if (after.enabled) return toast("Copia automática activada");
  actionSheet({
    title: "Cúmulo necesita ver todas tus fotos",
    message: ANDROID
      ? "Para saber cuáles son nuevas. En Ajustes, en Permisos, en Fotos y vídeos, elige «Permitir todo siempre» y vuelve a activar la copia."
      : "Para saber cuáles son nuevas. En Ajustes del iPhone, en Fotos, elige «Acceso total» y vuelve a activar la copia.",
    actions: [{ label: "Abrir Ajustes", icon: "settings", run: openIosSettings }],
  });
}

async function turnOff(backup: Backup) {
  if (backup.left) {
    const sure = await confirmSheet({
      title: "¿Desactivar la copia automática?",
      message: "Lo que falta se queda sin subir. De lo que ya está en O2 Cloud no se borra nada.",
      confirm: "Desactivar",
    });
    if (!sure) return;
  }
  take(await change({ ...backup, enabled: false }));
}

// ---------- En Ajustes ----------

/** Su parte de la hoja de Ajustes, y cómo dejar de ponerla al día. */
export function backupSection(): { nodes: HTMLElement[]; stop: () => void } {
  // Lo que se pulsa y se cancela vuelve a como está: `draw`.
  const turning = (work: (backup: Backup) => Promise<unknown>) => async () => {
    try {
      if (now) await work(now);
    } finally {
      draw();
    }
  };
  const main = toggle("Subir las fotos nuevas", false, (on) => turning(on ? turnOn : turnOff)());
  const videos = toggle("También los vídeos", true, (on) => turning(async (backup) => take(await change({ ...backup, videos: on })))());
  const live = toggle("El vídeo de las Live Photos", false, (on) => turning(async (backup) => take(await change({ ...backup, live_videos: on })))());
  const line = el("p", "note");
  line.setAttribute("role", "status");
  let open = true;
  let looking = false;

  const earlier = row(null, "Subir también las anteriores", async () => {
    looking = true;
    draw();
    try {
      const [found, storage] = await Promise.all([
        call<Earlier>("ios_backup_earlier"),
        status().then((session) => session.storage, () => null),
      ]);
      if (!open) return;
      const asked = earlierText(found, storage && !storage.nolimit ? Math.max(0, storage.quota - storage.used) : null);
      if (!asked) return toast(noneEarlier(found), { stays: true });
      if (await confirmSheet({ ...asked, confirm: "Subirlas" })) take(await call<Backup>("ios_backup_send_earlier"));
    } catch (error) {
      if (open) sayError(error, "No se han podido mirar tus fotos");
    } finally {
      looking = false;
      draw();
    }
  });
  const label = earlier.querySelector<HTMLElement>(".group-label")!;
  const value = earlier.querySelector<HTMLElement>(".link-value")!;

  function draw() {
    if (!open) return;
    main.disabled = !now;
    if (!now) return;
    const { enabled } = now;
    main.setAttribute("aria-checked", String(enabled));
    videos.setAttribute("aria-checked", String(now.videos));
    live.setAttribute("aria-checked", String(now.live_videos));
    videos.hidden = !enabled;
    // Las Live Photos son del iPhone.
    live.hidden = !enabled || ANDROID;
    earlier.hidden = !enabled || (!now.earlier && !looking);
    earlier.disabled = looking || !!now.looking;
    label.textContent = looking ? (now.looking ? lookingText(now.looking) : "Mirando cuáles faltan…") : "Subir también las anteriores";
    value.textContent = looking ? "" : now.earlier.toLocaleString("es-ES");
    const said = backupLine(looking ? { ...now, looking: null } : now, uploadsNow().state, Date.now());
    if (line.textContent !== said) line.textContent = said;
  }
  watchers.add(draw);
  const unfollow = onUploads((news) => news === "queue" && draw());
  draw();
  return {
    nodes: [el("div", "group", main, videos, live, earlier), line],
    stop: () => {
      open = false;
      watchers.delete(draw);
      unfollow();
    },
  };
}
