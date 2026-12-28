// Cúmulo en el móvil: Inicio, Archivos, Fotos y Música en una barra de
// pestañas, cada una con su pila de pantallas. Usa el mismo backend que el
// escritorio; lo que aún no hace (subir, descargar al teléfono, mover) no
// está aquí.

import { isSessionError } from "../src/session.ts";
import { ROOT, forgetAccount, logIn, status } from "./backend.ts";
import { openFolder } from "./browse.ts";
import { button, el, icon } from "./dom.ts";
import { startHome } from "./home.ts";
import { applyTheme } from "./more.ts";
import { startMusic } from "./music.ts";
import { startPhotos } from "./photos.ts";
import { closePlayer, forgetTracks } from "./player.ts";
import { buildShell, clearShell, message, showTab, topScreen } from "./shell.ts";

const app = document.querySelector<HTMLElement>("#app")!;

/** Fuera todo lo de la cuenta: al cerrar sesión. */
function clear() {
  closePlayer();
  forgetTracks();
  forgetAccount();
  clearShell();
  for (const open of document.querySelectorAll<HTMLDialogElement>("dialog[open]")) open.close();
  document.querySelector(".viewer")?.remove();
  app.inert = false;
  app.replaceChildren();
}

function welcome(problem = "") {
  clear();
  const error = el("p", "problem", problem);
  error.setAttribute("role", "alert");
  const enter = button("primary", "Entrar en O2 Cloud", () => {
    enter.disabled = true;
    enter.textContent = "Abriendo O2 Cloud…";
    void logIn().then(home, (reason) => welcome(String(reason)));
  });
  app.append(
    el(
      "main",
      "welcome",
      el("span", "welcome-mark", icon("cloud", "lg")),
      el("h1", "", "Cúmulo"),
      el("p", "", "Tus archivos, tus fotos y tu música de O2 Cloud, en el iPhone."),
      enter,
      error,
      el("p", "note", "Cliente no oficial, sin relación con Telefónica ni O2."),
    ),
  );
}

function home() {
  clear();
  buildShell(app, [
    { key: "home", label: "Inicio", icon: "house", start: () => startHome("home", () => welcome()) },
    { key: "files", label: "Archivos", icon: "folder", start: () => void openFolder("files", ROOT, { large: true, title: "Archivos" }) },
    { key: "photos", label: "Fotos", icon: "images", start: () => startPhotos("photos") },
    { key: "music", label: "Música", icon: "music", start: () => startMusic("music") },
  ]);
  showTab("home");
}

async function start() {
  applyTheme();
  app.append(message("cloud", "Cúmulo", "Abriendo tu sesión…"));
  try {
    const found = await status();
    if (found.logged_in) return home();
    // Nunca ha entrado, o cerró la sesión: que entre cuando quiera.
    if (!found.stored) return welcome();
  } catch (error) {
    if (!isSessionError(String(error))) return welcome(String(error));
  }
  // La sesión guardada ha caducado: muchas veces se renueva sola.
  try {
    await logIn();
    home();
  } catch (error) {
    welcome(String(error));
  }
}

// De vuelta a la app después de un rato: lo que se ve, al día.
let hiddenAt = 0;
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    hiddenAt = Date.now();
  } else if (hiddenAt && Date.now() - hiddenAt > 10 * 60_000) {
    void topScreen()?.onRefresh?.();
  }
});

void start();
