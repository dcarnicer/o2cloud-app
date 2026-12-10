// Las capturas de la documentación (README.md, README.es.md): una ventana
// cada una, con los datos inventados de fixture.mjs. Tienen la forma de las de
// scenarios.mjs, más `variant` (la única ventana que se captura: macOS en
// claro salvo que diga `dark` o `platform`). docs-shots.mjs las hace con
// `capture.mjs --scenarios` y les pone el marco; `name` es el nombre del PNG
// en docs/screenshots/.
//
// Casi todas reutilizan un escenario de scenarios.mjs tal cual: lo que se ve
// es lo mismo que en la línea base, a 2× y sin sus variantes ni sus partes.

import { DOWN_PROGRESS, MIXED_QUEUE, UP_PROGRESS, closeToasts, openActivity, scenarios as all } from "./scenarios.mjs";

/** El escenario de scenarios.mjs con ese nombre, para reutilizarlo. */
function reuse(name, extra) {
  const scenario = all.find((s) => s.name === name);
  if (!scenario) throw new Error(`No hay escenario «${name}» en scenarios.mjs`);
  const { widths, dark, platforms, parts, ...rest } = scenario;
  return { ...rest, variant: {}, ...extra };
}

/** La cola de la captura principal: dos transferencias en curso (una subida
 * de 9,6 GB, que va en partes, y una descarga), cinco en cola y tres hechas;
 * nada que necesite atención (eso es la de Actividad). */
const HERO_QUEUE = {
  ...MIXED_QUEUE,
  jobs: MIXED_QUEUE.jobs.filter((job) => job.state === "running" || job.state === "queued" || (job.state === "done" && !job.conflicts)),
};

export const scenarios = [
  {
    name: "main-window",
    title: "Ventana principal: «Viajes» con miniaturas y Actividad acoplada, con una subida en partes y una descarga en curso",
    how: "«Viajes» → el botón de Actividad, con dos transferencias en curso y cinco en cola.",
    variant: {},
    config: { queue: HERO_QUEUE },
    async run(h) {
      await h.ready();
      await closeToasts(h);
      await h.sidebar("Viajes", "files");
      await h.page.evaluate(
        ([up, down]) =>
          Promise.all([
            window.__harness.progress(up, { to: up.bytes_done + 21 * 1024 ** 2, steps: 6, every: 300 }),
            window.__harness.progress(down, { to: down.bytes_done + 42 * 1024 ** 2, steps: 6, every: 300 }),
          ]),
        [UP_PROGRESS, DOWN_PROGRESS],
      );
      await openActivity(h);
      await h.settle();
      await h.shot();
    },
  },
  // The app opens on Inicio (1.2.0).
  reuse("inicio", { name: "home" }),
  reuse("recientes", { name: "recent" }),
  reuse("transferencias", { name: "activity" }),
  reuse("camara-cuadricula", { name: "camera" }),
  // Seis caras en una ventana de 1280 dejan casi todo en blanco: la ventana
  // más pequeña (la misma proporción) las deja verse.
  reuse("personas", { name: "people", size: { width: 1024, height: 640 } }),
  {
    name: "music-dark",
    title: "Música › Álbumes en oscuro, con el reproductor sonando",
    how: "Música → «Álbumes» → «Reproducir»; el arnés deja la canción quieta en 1:04.",
    caveat: "El audio es el WAV de silencio del arnés, a velocidad 0 para que la posición no avance.",
    variant: { dark: true },
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.page.click('#music-toggle button[data-view="albums"]');
      await h.settle();
      await h.page.click("#play-music-btn");
      await h.page.waitForSelector("#player:not(.hidden)");
      await h.page.waitForFunction(
        () => !document.querySelector("#player-audio").paused && document.querySelector("#player-audio").readyState >= 1,
        null,
        { timeout: 10000 },
      );
      await h.page.evaluate(
        () =>
          new Promise((resolve) => {
            const audio = document.querySelector("#player-audio");
            audio.playbackRate = 0;
            audio.addEventListener("seeked", resolve, { once: true });
            audio.currentTime = 64;
          }),
      );
      await h.settle(600);
      await h.shot();
    },
  },
  reuse("papelera", { name: "trash" }),
  reuse("seleccion", { name: "windows", variant: { platform: "windows" } }),
];
