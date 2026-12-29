// Los escenarios de la copia automática de las fotos (ios.mjs): activarla, lo
// que se dice de cómo va, las de antes, y cómo se ve en «Subidas».

import { entry, sheetButton, tab, toast } from "./ios-helpers.mjs";

const NONE = { photos: 0, videos: 0, bytes: 0 };
/** Como la da el backend sin activar. */
const OFF = {
  enabled: false, videos: true, live_videos: false, access: "not_determined", looking: null, left: 0,
  waiting: NONE, failed: 0, earlier: 0, up_to_date: null, wakes: 0, woken: null, problem: null,
};
const ON = { ...OFF, enabled: true, access: "authorized" };

const auto = (id, name, state, more = {}) => ({
  id, name, state, message: "", partials: [], service: "o2", size: 2_640_000,
  spec: { kind: "upload_photo", asset_id: `AUTO-${id}/L0/001`, folder_id: null, folder_path: "/", auto: true },
  ...more,
});

const settings = async (h) => {
  await h.settle();
  await h.page.getByRole("button", { name: "Ajustes" }).click();
  await h.settle(350);
};
const main = (h) => h.page.getByRole("switch", { name: "Subir las fotos nuevas" });
const line = (h) => h.page.locator("dialog[open] .note[role=status]").textContent();
const change = (h, now) => h.page.evaluate((c) => window.__harness.backup(c), now);
const confirm = (h, name) => h.page.getByRole("alertdialog").getByRole("button", { name, exact: true });

export const backup = [
  {
    name: "copia-activar",
    title: "Copia automática: se explica, se activa y dice cómo va",
    dark: true,
    config: { iosBackup: { ...OFF, earlier: 2140, found: { photos: 1210, videos: 34, bytes: 14_300_000_000, there: 896 }, slow: 250 } },
    async run(h) {
      await settings(h);
      h.expect((await main(h).getAttribute("aria-checked")) === "false", "apagada de inicio");
      h.expect((await h.page.getByRole("switch", { name: "También los vídeos" }).count()) === 0, "lo demás no se ve hasta activarla");
      await main(h).scrollIntoViewIfNeeded();
      await h.shot("apagada");
      await main(h).click();
      await h.settle(400);
      await h.shot("explicada");
      // Se cancela: se queda apagada, sin errores.
      await confirm(h, "Cancelar").click();
      await h.settle(350);
      h.expect((await main(h).getAttribute("aria-checked")) === "false", "sin activarla, vuelve a apagada");
      h.expect((await toast(h).count()) === 0, "y no es un fallo");
      await main(h).click();
      await h.settle(700);
      await confirm(h, "Activar").click();
      await h.settle(400);
      await h.called("ios_backup_set", { enabled: true, videos: true, liveVideos: false });
      h.expect((await main(h).getAttribute("aria-checked")) === "true", "activada");
      // Con el reloj de la página, que en el harness está parado.
      await change(h, { up_to_date: (await h.page.evaluate(() => Date.now())) - 4 * 60_000 });
      await h.wait(300);
      h.expect((await line(h)) === "Al día. Miró tus fotos hace 4 minutos.", "dice cómo va");
      await h.shot("activada");

      // Las de antes: se miran, se dice cuántas faltan y se pregunta.
      await h.page.getByRole("button", { name: /Subir también las anteriores/ }).click();
      await h.wait(400);
      h.expect(/^Mirando tus fotos… /.test(await h.page.locator("dialog[open] .group-row:disabled .group-label").textContent()), "por cuántas va");
      await h.shot("mirando");
      await h.wait(900);
      await h.settle(400);
      await h.shot("anteriores");
      const asked = await h.page.getByRole("alertdialog").textContent();
      h.expect(asked.includes("¿Subir también 1.244 fotos y vídeos de antes?") || asked.includes("1244 fotos y vídeos"), "cuántas faltan");
      await h.wait(500);
      await confirm(h, "Subirlas").click();
      await h.settle(400);
      await h.called("ios_backup_send_earlier", {});
      h.expect(/^Faltan 1\.?244 por subir/.test(await line(h)), "y ya cuentan");

      // Desactivarla con cosas por subir pregunta.
      await main(h).click();
      await h.settle(700);
      await confirm(h, "Desactivar").click();
      await h.settle(400);
      h.expect((await main(h).getAttribute("aria-checked")) === "false", "desactivada");
    },
  },
  {
    name: "copia-sin-permiso",
    title: "Copia automática sin acceso a todas las fotos",
    config: { iosBackup: { ...OFF, grants: "limited" } },
    async run(h) {
      await settings(h);
      await main(h).click();
      await h.settle(700);
      await confirm(h, "Activar").click();
      await h.settle(400);
      await h.shot();
      await sheetButton(h, "Abrir Ajustes").click();
      await h.settle(300);
      await h.called("ios_open_settings", {});
      h.expect((await main(h).getAttribute("aria-checked")) === "false", "se queda apagada");
      // El permiso se quita después, con la copia activada.
      await change(h, { enabled: true, access: "limited" });
      await h.wait(200);
      h.expect((await line(h)).includes("la copia está parada"), "se dice que está parada");
      // Y un fallo al guardarlo la deja como estaba.
      await change(h, { ...ON });
      await h.configure({ fail: { ios_backup_set: "No se pudo guardar el ajuste: disco lleno" } });
      const live = h.page.getByRole("switch", { name: "El vídeo de las Live Photos" });
      await live.click();
      await h.settle(300);
      h.expect((await live.getAttribute("aria-checked")) === "false", "si no se guarda, se queda como estaba");
      h.expect((await toast(h).textContent()).includes("disco lleno"), "y se dice");
    },
  },
  {
    name: "copia-sesion",
    title: "Copia automática con la sesión caducada: se renueva sola o se avisa",
    config: { iosBackup: ON },
    async run(h) {
      const ended = { problem: "La sesión de O2 ha caducado. Vuelve a iniciar sesión." };
      const quiet = async () => (await h.calls("login")).map(({ args }) => args.quiet).join();
      const notice = h.page.getByText("Tu sesión de O2 ha caducado", { exact: true });
      await tab(h, "Inicio");
      await change(h, ended);
      await change(h, { ...ended, left: 1 });
      await h.settle(400);
      h.expect((await quiet()) === "true", "se intenta una vez, sin enseñar nada");
      h.expect((await notice.count()) === 0, "se ha renovado: no hay nada que decir");
      // La vez siguiente hace falta el SMS.
      await change(h, { problem: null, left: 0 });
      await h.configure({ iosLogin: "asks" });
      await change(h, ended);
      await h.settle(400);
      h.expect((await quiet()) === "true,true", "se vuelve a intentar");
      h.expect(await notice.isVisible(), "y lo pide el aviso, sin abrir la página de O2");
      await h.shot();
    },
  },
  {
    name: "copia-subidas",
    title: "«Subidas» con la copia automática: cuenta todas y no las quita de golpe",
    config: {
      iosBackup: { ...ON, left: 1250, waiting: { photos: 1210, videos: 34, bytes: 14_300_000_000 } },
      queue: {
        paused: null,
        jobs: [
          auto("a1", "IMG_6001.HEIC", "running"),
          { ...auto("m1", "IMG_7001.HEIC", "queued"), spec: { kind: "upload_photo", asset_id: "MANO-1/L0/001", folder_id: null, folder_path: "" } },
          { ...auto("m2", "IMG_7002.HEIC", "queued"), spec: { kind: "upload_photo", asset_id: "MANO-2/L0/001", folder_id: null, folder_path: "" } },
          auto("a2", "IMG_6002.HEIC", "queued"),
          auto("a3", "IMG_6003.MOV", "queued"),
        ],
      },
    },
    async run(h) {
      await tab(h, "Inicio");
      h.expect(/^Subiendo 1 de 1\.?249$/.test(await h.page.locator(".uploads-bar-text").textContent()), "cuenta también las que no han entrado en la cola");
      await entry(h, "Subidas").click();
      await h.settle(400);
      await h.shot();
      const sheet = h.page.locator("dialog[open]");
      h.expect(/Detrás van 1\.?244 fotos y vídeos más de la copia automática/.test(await sheet.textContent()), "dice cuántas van detrás");
      await sheetButton(h, "Quitar todo").click();
      await h.settle(700);
      h.expect((await h.page.getByRole("alertdialog").textContent()).includes("¿Quitar 2 fotos de la cola?"), "solo las elegidas a mano");
      await confirm(h, "Quitar todo").click();
      await h.settle(400);
      await h.called("queue_remove_many", { ids: ["m1", "m2"] });
      h.expect((await sheetButton(h, "Quitar todo").count()) === 0, "las de la copia no se quitan de golpe");
      await sheet.getByRole("button", { name: "Quitar IMG_6002.HEIC" }).click();
      await h.settle(300);
      h.expect((await toast(h).textContent()).startsWith("No se subirá sola"), "quitar una dice lo que significa");
    },
  },
];
