// Cúmulo en el móvil: Inicio, Archivos, Fotos y Música en una barra de
// pestañas, cada una con su pila de pantallas. Usa el mismo backend que el
// escritorio; lo que aún no hace (subir carpetas, los archivos en partes) no
// está aquí.

import { takeBack } from "./android.ts";
import { ROOT, allowLogin, currentConnection, forgetAccount, logIn, onConnection, probe, status, type Connection } from "./backend.ts";
import { startBackup, stopBackup } from "./backup.ts";
import { openDocuments, openFolder, openRecents } from "./browse.ts";
import { button, el, icon, type IconName } from "./dom.ts";
import { explain, isOffline, needsLogin } from "./errors.ts";
import { forgetHome, startHome } from "./home.ts";
import { forgetNoted, note } from "./log.ts";
import { openShares, openTrash } from "./more.ts";
import { forgetLastFolder } from "./move.ts";
import { openGroup, openMusicFolder, startMusic } from "./music.ts";
import { onPeople } from "./people-sheets.ts";
import { openLabel, startPhotos } from "./photos.ts";
import { ANDROID, PHONE } from "./phone.ts";
import { closePlayer, forgetTracks } from "./player.ts";
import { applyTheme, checkForUpdate } from "./settings.ts";
import { toast } from "./sheets.ts";
import { buildShell, canPop, clearShell, currentTab, message, popScreen, setNotice, showTab, topScreen, update, whereNow, type TabKey } from "./shell.ts";
import { openUploads } from "./uploads-sheet.ts";
import { setUploadsSheet, startUploads, stopUploads } from "./uploads.ts";
import { forgetWhere, saveWhere, takeWhere, type Route } from "./where.ts";

const app = document.querySelector<HTMLElement>("#app")!;

// ---------- Si hay una sesión guardada ----------

// La próxima vez se abre lo que se veía, sin esperar a saber si la sesión
// sigue valiendo: con mala red, eso tarda, y lo guardado ya se puede ver.
const ENTERED = "cumulo.ios.entered";

function hasEntered(): boolean {
  try {
    return localStorage.getItem(ENTERED) === "1";
  } catch {
    return false;
  }
}

function setEntered(entered: boolean) {
  try {
    if (entered) localStorage.setItem(ENTERED, "1");
    else localStorage.removeItem(ENTERED);
  } catch {
    // Sin poder recordarlo, se pregunta al abrir.
  }
}

// ---------- Fuera y dentro ----------

/** Fuera todo lo que hay en la página. */
function clear() {
  closePlayer();
  clearShell();
  for (const open of document.querySelectorAll<HTMLDialogElement>("dialog[open]")) open.close();
  document.querySelector(".viewer")?.remove();
  document.querySelector(".toast")?.remove();
  app.inert = false;
  app.replaceChildren();
}

/** Fuera lo de la cuenta: al cerrar sesión. */
function forget() {
  stopBackup();
  stopUploads();
  setEntered(false);
  forgetWhere();
  forgetHome();
  forgetTracks();
  forgetAccount();
  forgetLastFolder();
  forgetNoted();
}

function welcome(problem = "") {
  clear();
  const error = el("p", "problem", problem);
  error.setAttribute("role", "alert");
  const enter = button("primary", "Entrar en O2 Cloud", () => {
    enter.disabled = true;
    enter.textContent = "Abriendo O2 Cloud…";
    error.textContent = "";
    allowLogin();
    void logIn().then(home, (reason) => {
      // La ha cerrado sin entrar: no ha pasado nada que contar.
      const text = String(reason);
      welcome(needsLogin(text) ? "" : explain(text));
    });
  });
  const point = (name: IconName, title: string, text: string) =>
    el("li", "", icon(name, "lg"), el("div", "", el("strong", "", title), el("p", "", text)));
  const content = el("div", "welcome-content");
  // Con teclado se desplaza desde aquí: dentro no hay nada que enfocar.
  content.tabIndex = 0;
  content.setAttribute("role", "region");
  content.setAttribute("aria-label", "Qué hace Cúmulo");
  // Por qué esta y no la oficial. Solo lo que se puede comprobar: lo que hace
  // Cúmulo, y de la otra, lo que dice su ficha de la App Store (IOS.md).
  content.append(
    el("span", "welcome-mark", icon("cloud", "lg")),
    el("h1", "", "Cúmulo"),
    el("p", "", `Tu O2 Cloud en el ${PHONE}, como debería ser.`),
    el(
      "ul",
      "welcome-points",
      point("images", "Copia tus fotos sin repetirlas", "Sube solas las nuevas, y antes mira si ya están en O2, aunque las subiera la app oficial."),
      point("folder", "Tus carpetas, a tu manera", "Mueve, copia, renombra, busca y comparte, y sube archivos a la que quieras."),
      point("music", "Tu música, con sus portadas", "Por carpetas o por álbumes, con la calidad de cada canción y sin descargarla."),
      point("key-round", "Tú decides qué ve", "Solo pide tus fotos si vas a subirlas. Sin anuncios ni analíticas, y con el código a la vista."),
      // Lo que ocupa la oficial de Android, Google Play no lo dice.
      ANDROID
        ? point("clock", "También sin abrirla", "Haces una foto y al poco está en O2, aunque Cúmulo esté cerrada.")
        : point("hard-drive", "Ligera", "Ocupa 13 MB. La app oficial, 379 MB."),
    ),
  );
  app.append(
    el(
      "main",
      "welcome",
      content,
      el(
        "div",
        "welcome-enter",
        error,
        enter,
        el("p", "", "Entras en la página de O2, con tu número y el código del SMS. Cúmulo no es de O2 ni de Telefónica: es un cliente no oficial."),
      ),
    ),
  );
}

/** Vuelve a abrir una pantalla de antes de cerrarse la app. */
function reopen(tab: TabKey, route: Route) {
  if (route.screen === "folder") openFolder(tab, route.place);
  else if (route.screen === "recents") openRecents(tab);
  else if (route.screen === "documents") openDocuments(tab);
  else if (route.screen === "shares") openShares(tab);
  else if (route.screen === "label") openLabel(tab, route.entry, route.name);
  else if (route.screen === "group") openGroup(tab, route.entry);
  else if (route.screen === "music-folder") openMusicFolder(tab, route.path);
  else openTrash(tab);
}

function home() {
  clear();
  setEntered(true);
  const before = takeWhere();
  const leave = () => {
    clear();
    forget();
    welcome();
  };
  buildShell(
    app,
    [
      { key: "home", label: "Inicio", icon: "house", start: () => startHome("home", leave) },
      { key: "files", label: "Archivos", icon: "folder", start: () => void openFolder("files", ROOT, { large: true, title: "Archivos" }) },
      { key: "photos", label: "Fotos", icon: "images", start: () => startPhotos("photos") },
      { key: "music", label: "Música", icon: "music", start: () => startMusic("music") },
    ],
    before?.stacks ?? {},
    reopen,
  );
  startUploads();
  startBackup();
  showTab(before?.tab ?? "home");
  tell(currentConnection());
  checkForUpdate();
}

/** El aviso que se queda sobre las pestañas mientras dura. */
function tell(connection: Connection) {
  if (connection === "ok") setNotice(null);
  else if (connection === "offline") {
    setNotice({
      text: "Sin conexión: ves lo último guardado",
      action: "Reintentar",
      // Si se llega, lo que se ve se pone al día solo.
      run: async () => {
        await probe();
        if (currentConnection() === "offline") toast("Sigue sin haber conexión con O2 Cloud.", { error: true });
      },
    });
  } else {
    setNotice({
      text: "Tu sesión de O2 ha caducado",
      action: "Entrar",
      // Si no entra, el aviso sigue ahí.
      run: () => void logIn().catch(() => {}),
    });
  }
}

onConnection((now) => {
  if (!topScreen()) return;
  tell(now);
  // De vuelta: lo que se ve, al día.
  if (now === "ok") update();
});

async function start() {
  applyTheme();
  if (hasEntered()) return home();
  app.append(message("cloud", "Cúmulo", "Abriendo tu sesión…"));
  // Con mala red, `status` puede tardar minutos en rendirse.
  const slow = new Promise<never>((_, reject) => window.setTimeout(() => reject("HTTP request failed: timed out"), 12_000));
  try {
    const found = await Promise.race([status(), slow]);
    // Con una sesión guardada, aunque haya caducado: muchas veces se renueva sola.
    if (found.logged_in || found.stored) return home();
    welcome();
  } catch (error) {
    welcome(isOffline(String(error)) ? explain(error) : "");
  }
}

// ---------- La app se va y vuelve ----------

let kept = "";
const keepWhere = () => {
  const where = whereNow();
  if (where) saveWhere(where);
  kept = JSON.stringify(where);
};
window.addEventListener("pagehide", keepWhere);
// Una persona juntada con otra no vuelve al reabrir, aunque iOS cierre ya.
onPeople(() => void window.setTimeout(keepWhere));
// También si algo cierra la página sin avisar (se queda sin memoria).
window.setInterval(() => {
  if (!document.hidden && JSON.stringify(whereNow()) !== kept) keepWhere();
}, 5_000);

let hiddenAt = 0;
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    hiddenAt = Date.now();
    keepWhere();
    return;
  }
  void probe();
  // De vuelta después de un rato: lo que se ve, al día.
  if (hiddenAt && Date.now() - hiddenAt > 10 * 60_000) {
    allowLogin();
    update();
    if (topScreen()) checkForUpdate();
  }
});

window.addEventListener("error", (event) => note("página", event.message));
window.addEventListener("unhandledrejection", (event) => note("página", event.reason));

setUploadsSheet(openUploads);
takeBack({ canPop, popScreen, currentTab, showTab });
void start();
