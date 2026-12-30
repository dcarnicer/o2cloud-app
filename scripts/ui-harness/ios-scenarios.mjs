// Los escenarios de la interfaz del móvil (ios.mjs): una pantalla o un estado
// cada uno. `run(h)` recibe la página ya abierta; `dark: true` lo repite en
// oscuro; `config` es el de mock-tauri.js.

import { entry, listings, notice, sheetButton, tab, toast, top } from "./ios-helpers.mjs";
import { backup } from "./ios-backup.mjs";
import { uploads } from "./ios-uploads.mjs";

/** Fotos › Personas. */
async function openPeople(h) {
  await tab(h, "Fotos");
  await h.page.getByRole("tab", { name: "Personas" }).click();
  await h.settle();
}

/** Mantener pulsado, con el dedo. */
async function hold(h, target) {
  const box = await target.boundingBox();
  const cdp = await h.page.context().newCDPSession(h.page);
  const at = [{ x: Math.round(box.x + box.width / 2), y: Math.round(box.y + box.height / 2), id: 1 }];
  await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: at });
  await h.wait(600);
  await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await cdp.detach();
  await h.settle();
}

export const scenarios = [
  {
    name: "inicio",
    title: "Inicio: el espacio, los accesos, lo último y qué ocupa sitio",
    dark: true,
    async run(h) {
      await h.settle();
      await h.shot();
      await h.page.locator(".pane:not([hidden]) .body").evaluate((body) => body.scrollTo(0, body.scrollHeight));
      await h.wait(200);
      await h.shot("abajo");
    },
  },
  {
    name: "archivos",
    title: "Archivos: la raíz de la cuenta",
    dark: true,
    async run(h) {
      await tab(h, "Archivos");
      await h.shot();
    },
  },
  {
    name: "carpeta",
    title: "Una carpeta con subcarpetas y archivos, y el menú de un archivo",
    async run(h) {
      await tab(h, "Archivos");
      await entry(h, "Viajes").click();
      await h.settle();
      await h.shot();
      await h.page.getByRole("button", { name: "Acciones de IMG_2041.jpg" }).click();
      await h.wait(350);
      await h.shot("menu");
      await h.page.getByRole("button", { name: "Renombrar…" }).click();
      await h.wait(350);
      await h.shot("renombrar");
    },
  },
  {
    name: "carpeta-opciones",
    title: "Las opciones de una carpeta y verla como cuadrícula",
    async run(h) {
      await tab(h, "Archivos");
      await entry(h, "Viajes").click();
      await h.settle();
      await h.page.getByRole("button", { name: "Opciones de Viajes" }).click();
      await h.wait(350);
      await h.shot();
      await h.page.getByRole("button", { name: "Ver como cuadrícula" }).click();
      await h.settle();
      await h.shot("cuadricula");
    },
  },
  {
    name: "buscar",
    title: "Buscar en toda la cuenta",
    async run(h) {
      await tab(h, "Archivos");
      await h.page.getByRole("button", { name: "Buscar en O2 Cloud" }).click();
      await h.wait(400);
      await h.shot("vacio");
      await h.page.getByRole("searchbox").fill("lis");
      await h.wait(500);
      await h.settle();
      await h.shot();
    },
  },
  {
    name: "buscar-filtros",
    title: "Buscar con filtros: la hoja, lo que se manda, quitar uno y no encontrar nada",
    dark: true,
    async run(h) {
      const asked = async (wanted) => {
        const last = (await h.calls("search_account")).at(-1)?.args.filters;
        const sorted = (object) => JSON.stringify(Object.entries(object ?? {}).sort());
        h.expect(sorted(last) === sorted(wanted), `se pide ${JSON.stringify(wanted)}, no ${JSON.stringify(last)}`);
      };
      const sheet = h.page.locator("dialog[open]");
      const filters = h.page.getByRole("button", { name: /^Filtros/ });
      await tab(h, "Archivos");
      await h.page.getByRole("button", { name: "Buscar en O2 Cloud" }).click();
      await h.wait(400);
      await filters.click();
      await h.settle();
      await h.shot("hoja");
      for (const one of await sheet.locator("button:visible, input:visible").all()) {
        const box = await one.boundingBox();
        h.expect(box.height >= 44, `44 px de alto: ${await one.evaluate((node) => node.outerHTML.slice(0, 80))}`);
      }
      // Fechas: sin ninguna y al revés no se aplica, y se dice por qué.
      await sheetButton(h, "Entre dos fechas").click();
      await sheetButton(h, "Aplicar").click();
      h.expect(await sheet.getByText("Elige al menos una de las dos fechas.").isVisible(), "pide una fecha");
      await sheet.getByLabel("Desde").fill("2026-05-01");
      await sheet.getByLabel("Hasta").fill("2026-04-01");
      await sheetButton(h, "Aplicar").click();
      h.expect(await sheet.getByText("«Desde» es posterior a «Hasta».").isVisible(), "no van al revés");
      await h.shot("hoja-fechas");
      h.expect((await h.calls("search_account")).length === 0, "aún no se ha buscado");
      await sheetButton(h, "Cualquiera").last().click();
      await sheetButton(h, "Cancelar").click();
      await h.settle();
      h.expect(await filters.evaluate((node) => node === document.activeElement), "el foco vuelve al botón");

      // Solo filtros, sin escribir: los vídeos de más de 10 MB.
      await h.tap("Vídeos");
      h.expect((await h.calls("search_account")).length === 0, "un tipo solo no busca");
      await filters.click();
      await sheetButton(h, "Más de 10 MB").click();
      await sheet.getByRole("group", { name: "Orden" }).getByRole("button", { name: "Tamaño" }).click();
      await sheetButton(h, "Aplicar").click();
      await h.settle();
      await asked({ query: "", types: ["video"], min_size: "10M", sort: "size", reverse: true });
      h.expect((await filters.getAttribute("aria-label")) === "Filtros: 1 puesto", "cuántos hay puestos");
      h.expect(await filters.evaluate((node) => node === document.activeElement), "el foco vuelve al botón");
      await h.shot("resultados");

      // Con nombre y fechas: nada los cumple.
      await filters.click();
      await sheetButton(h, "Entre dos fechas").click();
      await sheet.getByLabel("Desde").fill("2001-03-01");
      await sheet.getByLabel("Hasta").fill("2001-03-31");
      await sheetButton(h, "Añadido a O2").click();
      await sheet.getByRole("textbox", { name: "Patrón del nombre" }).fill("IMG_*.mov");
      await sheetButton(h, "Aplicar").click();
      await h.settle();
      await asked({
        query: "",
        types: ["video"],
        name: "IMG_*.mov",
        min_size: "10M",
        added_after: "2001-03-01",
        added_before: "2001-03-31",
        sort: "size",
        reverse: true,
      });
      await h.shot("sin-resultados");
      h.expect(await top(h).getByText("Hay 3 filtros puestos: nada los cumple.").isVisible(), "dice que hay filtros");
      await top(h).getByRole("button", { name: "Quitar «Añadido: 1 mar 2001 – 31 mar 2001»" }).click();
      await h.settle();
      await asked({ query: "", types: ["video"], name: "IMG_*.mov", min_size: "10M", sort: "size", reverse: true });
      h.expect((await filters.getAttribute("aria-label")) === "Filtros: 2 puestos", "uno menos");
      await h.shot("quitado-uno");

      // Las carpetas no tienen tamaño: no se pide lo que el CLI rechaza.
      const before = (await h.calls("search_account")).length;
      await h.tap("Carpetas");
      h.expect((await h.calls("search_account")).length === before, "no se pide");
      await h.shot("carpetas");
      await h.tap("Quitar tamaño y fecha");
      await asked({ query: "", types: ["folder"], name: "IMG_*.mov", sort: "size", reverse: true });

      await h.tap("Quitar «Nombre: IMG_*.mov»");
      h.expect(await top(h).getByText("Busca por nombre").isVisible(), "sin texto ni filtros, la ayuda");
      await h.tap("Quitar «Orden: tamaño»");

      // «Quitar filtros», desde el propio «Sin resultados».
      await h.tap("Todo");
      await h.page.getByRole("searchbox").fill("zzzz");
      await filters.click();
      await sheetButton(h, "Última semana").click();
      await sheetButton(h, "Aplicar").click();
      await h.settle();
      await top(h).getByRole("button", { name: "Quitar filtros" }).click();
      await h.settle();
      await asked({ query: "zzzz" });
    },
  },
  {
    name: "buscar-filtros-pequeno",
    title: "Los filtros en un iPhone pequeño, con la letra grande, el teclado fuera y muchos resultados",
    size: { width: 375, height: 667 },
    dark: true,
    config: { searchLimit: 3 },
    async run(h) {
      const sheet = h.page.locator("dialog[open]");
      await tab(h, "Archivos");
      await h.page.getByRole("button", { name: "Buscar en O2 Cloud" }).click();
      await h.wait(400);
      await h.page.addStyleTag({ content: ":root { font-size: 23px !important }" });
      await h.page.getByRole("button", { name: /^Filtros/ }).click();
      await h.settle();
      await h.shot("hoja");
      await sheetButton(h, "Más de 4 GB").click();
      await sheetButton(h, "Entre dos fechas").click();
      await h.shot("hoja-fechas");
      // El teclado de un iPhone pequeño: lo que queda a la vista es menos.
      await sheet.getByRole("textbox", { name: "Patrón del nombre" }).focus();
      await h.page.evaluate(() => {
        Object.defineProperty(window.visualViewport, "height", { configurable: true, get: () => window.innerHeight - 290 });
        window.visualViewport.dispatchEvent(new Event("resize"));
      });
      await h.wait(400);
      const name = sheet.getByRole("textbox", { name: "Patrón del nombre" });
      const box = await name.boundingBox();
      h.expect(box.y >= 0 && box.y + box.height <= 667 - 290, "el nombre queda sobre el teclado");
      h.expect(
        await name.evaluate((node) => {
          const at = node.getBoundingClientRect();
          return [at.top + 2, at.bottom - 2].every((y) => document.elementFromPoint(at.left + 20, y) === node);
        }),
        "y nada lo tapa",
      );
      await h.shot("teclado");
      await h.page.evaluate(() => {
        delete window.visualViewport.height;
        window.visualViewport.dispatchEvent(new Event("resize"));
      });
      await sheetButton(h, "Cualquiera").first().click();
      await sheetButton(h, "Último mes").click();
      await sheet.getByRole("textbox", { name: "Patrón del nombre" }).fill("*.*");
      await sheet.getByRole("group", { name: "Orden" }).getByRole("button", { name: "Fecha" }).click();
      await name.press("Enter");
      await h.settle();
      await h.shot("resultados");
      h.expect(await top(h).getByText(/Hay más: afina la búsqueda\.$/).count(), "dice que hay más");
      const wide = await h.page.evaluate(() => document.documentElement.scrollWidth);
      h.expect(wide <= 375, "nada se sale de lado");
    },
  },
  {
    name: "visor",
    title: "El visor: una foto y un vídeo",
    async run(h) {
      await tab(h, "Archivos");
      await entry(h, "Viajes").click();
      await h.settle();
      await entry(h, "IMG_2041.jpg").click();
      await h.settle(400);
      await h.shot("foto");
      await h.page.keyboard.press("Escape");
      await entry(h, "Atardecer Belém.mov").click();
      await h.settle(400);
      await h.shot("video");
    },
  },
  {
    name: "fotos",
    title: "Fotos: Cámara por meses",
    dark: true,
    async run(h) {
      await tab(h, "Fotos");
      await h.shot();
      await h.page.locator(".pane:not([hidden]) .body").evaluate((body) => body.scrollTo(0, 2400));
      await h.settle();
      await h.shot("desplazada");
    },
  },
  {
    name: "fotos-opciones",
    title: "Fotos: agrupar por años o días y el tamaño de las fotos",
    async run(h) {
      await tab(h, "Fotos");
      await h.page.getByRole("button", { name: "Opciones" }).click();
      await h.wait(350);
      await h.shot();
      await h.page.getByRole("button", { name: "Fotos pequeñas" }).click();
      await h.settle();
      await h.shot("pequenas");
    },
  },
  {
    name: "momentos",
    title: "Fotos: Momentos, Lugares y Personas",
    async run(h) {
      await tab(h, "Fotos");
      await h.page.getByRole("tab", { name: "Momentos" }).click();
      await h.settle();
      await h.shot();
      await h.page.getByRole("tab", { name: "Lugares" }).click();
      await h.settle();
      await h.shot("lugares");
      await h.page.getByRole("tab", { name: "Personas" }).click();
      await h.settle();
      await h.shot("personas");
      await h.page.locator(".face-card").first().click();
      await h.settle();
      await h.shot("persona");
    },
  },
  {
    name: "personas-nombre",
    title: "Personas: poner, cambiar y quitar un nombre",
    dark: true,
    config: { peopleNames: ["Lucía", ""], delays: { rename_person: 1200 } },
    async run(h) {
      await openPeople(h);
      const [, second] = h.fixture.labels.people;
      const cards = h.page.locator(".face-card");
      h.expect((await cards.nth(1).getAttribute("aria-label")) === "Sin nombre, 132 fotos", "la cara dice «Sin nombre» y sus fotos");
      await cards.nth(1).click();
      await h.settle();
      await h.tap("Opciones");
      await h.shot("opciones");
      await h.tap("Poner nombre");
      const input = h.page.locator("dialog[open] input");
      h.expect((await input.inputValue()) === "", "sin nombre, el campo empieza vacío (nunca el ID)");
      await h.shot("hoja");
      await input.fill("x".repeat(101));
      await sheetButton(h, "Guardar").click();
      h.expect((await h.page.locator(".alert-problem").textContent()).includes("100 caracteres"), "el límite se dice");
      h.expect((await h.calls("rename_person")).length === 0, "y no se manda");
      await input.fill("  Marta   Ruiz ");
      await sheetButton(h, "Guardar").dblclick();
      await input.press("Enter");
      await h.wait(100);
      h.expect(await h.page.getByRole("button", { name: "Guardando…" }).isDisabled(), "mientras se guarda, lo dice y no se pulsa");
      h.expect(await sheetButton(h, "Cancelar").isDisabled(), "ni se cancela");
      await h.page.keyboard.press("Escape");
      h.expect((await h.page.locator("dialog.alert[open]").count()) === 1, "ni se cierra con Escape");
      await h.shot("guardando");
      await h.settle();
      h.expect((await h.calls("rename_person")).length === 1, "una sola vez");
      await h.called("rename_person", { id: String(second.id), name: "Marta Ruiz", service: "o2" });
      h.expect((await top(h).locator(".bar-title").textContent()) === "Marta Ruiz", "el título cambia");
      await h.shot("guardado");
      await h.tap("Volver a Fotos");
      h.expect((await cards.nth(1).getAttribute("aria-label")) === "Marta Ruiz, 132 fotos", "y la tarjeta");

      // Quitarlo, manteniendo pulsada la tarjeta.
      await hold(h, cards.nth(1));
      await h.shot("mantener");
      await h.tap("Cambiar nombre");
      h.expect((await input.inputValue()) === "Marta Ruiz", "con el nombre que tenía");
      await input.fill("");
      await sheetButton(h, "Guardar").click();
      await h.wait(1300);
      await h.settle();
      await h.called("rename_person", { id: String(second.id), name: "", service: "o2" });
      h.expect((await cards.nth(1).getAttribute("aria-label")) === "Sin nombre, 132 fotos", "se queda sin nombre");
      h.expect(!(await h.page.locator("body").innerText()).includes(String(second.id)), "y el ID no sale");
      h.expect((await toast(h).textContent()).includes("«Marta Ruiz» ya no tiene nombre"), "lo dice");
      await h.shot("quitado");

      // El mismo nombre: no se manda nada.
      await hold(h, cards.nth(0));
      await h.tap("Cambiar nombre");
      await sheetButton(h, "Guardar").click();
      await h.settle();
      h.expect((await h.calls("rename_person")).length === 2, "sin cambios, sin llamada");

      // Sin conexión: se dice en la hoja, que sigue ahí.
      await h.configure({ offline: true, delays: {} });
      await hold(h, cards.nth(0));
      await h.tap("Cambiar nombre");
      await input.fill("Lucía M");
      await sheetButton(h, "Guardar").click();
      await h.settle();
      h.expect((await h.page.locator(".alert-problem").textContent()).includes("No se llega a O2 Cloud"), "sin conexión, lo dice");
      await h.shot("sin-conexion");
    },
  },
  {
    name: "personas-juntar",
    title: "Personas: «Es la misma persona que…», confirmar y juntar",
    dark: true,
    config: { peopleNames: ["Lucía", "", "Andrés"], extraPeople: 4, delays: { merge_people: 1500 } },
    async run(h) {
      await openPeople(h);
      const [lucia, nameless, andres] = h.fixture.labels.people;
      const cards = h.page.locator(".face-card");
      const count = await cards.count();
      const row = (name) => h.page.locator("dialog[open] .person-row").filter({ hasText: name }).first();
      await hold(h, cards.nth(0));
      await h.tap("Es la misma persona que…");
      const rows = h.page.locator(".person-row__name");
      h.expect((await rows.first().textContent()) === "Andrés", "las que tienen nombre, primero");
      h.expect((await rows.last().textContent()) === "Sin nombre", "y las que no, al final");
      await h.shot("selector");
      const search = h.page.locator(".people-search");
      await search.fill("andres");
      h.expect((await rows.count()) === 1, "se busca por nombre, sin tildes");
      await search.fill("zzz");
      h.expect((await h.page.locator("dialog[open]").innerText()).includes("Nadie se llama así."), "sin resultados, lo dice");
      await search.fill("");

      // Las dos con nombre: un doble toque no junta, y cancelar no manda nada.
      await row("Andrés").dblclick();
      await h.settle();
      h.expect((await h.calls("merge_people")).length === 0, "un doble toque no junta");
      if (!(await h.page.locator(".merge").count())) await row("Andrés").click();
      await h.wait(600);
      const said = await h.page.locator("dialog[open] .merge").innerText();
      h.expect(said.includes("«Andrés», con 261 fotos"), "cuántas fotos y con qué nombre");
      h.expect(said.includes("El nombre «Lucía» se pierde."), "qué nombre se pierde");
      h.expect(said.includes("O2 no permite deshacerlo."), "y que no hay vuelta atrás");
      h.expect((await h.page.evaluate(() => document.activeElement?.tagName)) === "DIALOG", "el botón de juntar no tiene el foco");
      await h.shot("confirmacion");
      await h.page.keyboard.press("Enter");
      await sheetButton(h, "Cancelar").last().click();
      await h.settle();
      h.expect((await h.calls("merge_people")).length === 0, "cancelar no manda nada");

      // La que no tiene nombre se va con la que lo tiene.
      await row("Sin nombre").click();
      // El segundo toque de un doble toque, sobre «Fusionar»: nada.
      await sheetButton(h, "Fusionar").click({ force: true });
      h.expect((await h.calls("merge_people")).length === 0, "recién abierta, «Fusionar» no se pulsa");
      await h.wait(600);
      h.expect((await h.page.locator("dialog[open] .merge").innerText()).includes("«Lucía», con 316 fotos"), "se queda la del nombre");
      await h.shot("confirmacion-sin-nombre");
      await sheetButton(h, "Fusionar").dblclick();
      await h.wait(150);
      h.expect(await h.page.getByRole("button", { name: "Fusionando…" }).isDisabled(), "mientras, lo dice y no se pulsa");
      h.expect(await sheetButton(h, "Cancelar").last().isDisabled(), "ni se cancela");
      await h.page.keyboard.press("Escape");
      h.expect((await h.page.locator("dialog[open] .merge").count()) === 1, "ni se cierra");
      await h.shot("fusionando");
      await h.wait(1500);
      await h.settle();
      const calls = await h.calls("merge_people");
      h.expect(calls.length === 1, `una sola vez (${calls.length})`);
      h.expect(
        JSON.stringify(calls[0]?.args) === JSON.stringify({ ids: [String(nameless.id)], into: String(lucia.id), service: "o2" }),
        `se manda ${JSON.stringify(calls[0]?.args)}`,
      );
      h.expect((await h.page.locator("dialog[open]").count()) === 0, "todo cerrado");
      h.expect((await cards.count()) === count - 1, "una tarjeta menos");
      h.expect((await cards.nth(0).getAttribute("aria-label")) === "Lucía, 316 fotos", "con las fotos de las dos");
      h.expect((await h.page.locator(".part .count:visible").textContent()) === `${count - 1} personas`, "y la cuenta");
      h.expect((await toast(h).textContent()).includes("Ya son la misma persona: «Lucía»"), "lo dice");
      await h.shot("juntadas");

      // Desde la pantalla de la que desaparece: se cierra, y no vuelve.
      await cards.nth(0).click();
      await h.settle();
      await h.configure({ delays: {} });
      await h.tap("Opciones");
      await h.tap("Es la misma persona que…");
      await row("Andrés").click();
      await h.wait(600);
      await sheetButton(h, "Fusionar").click();
      await h.settle();
      await h.called("merge_people", { ids: [String(lucia.id)], into: String(andres.id), service: "o2" });
      h.expect((await h.page.locator(".pane:not([hidden]) .screen").count()) === 1, "su pantalla se cierra");
      const saved = await h.page.evaluate(() => localStorage.getItem("cumulo.ios.where"));
      h.expect(!saved?.includes(`label:${lucia.id}`), "y no queda guardada para reabrir");
    },
  },
  {
    name: "personas-juntar-en-la-que-se-queda",
    title: "Personas: juntar desde la pantalla de la que se queda",
    config: { peopleNames: ["Lucía", ""] },
    async run(h) {
      await openPeople(h);
      const [lucia, nameless] = h.fixture.labels.people;
      await h.page.locator(".face-card").first().click();
      await h.settle();
      await h.tap("Opciones");
      await h.tap("Es la misma persona que…");
      await h.page.locator("dialog[open] .person-row").filter({ hasText: "Sin nombre" }).click();
      await h.wait(600);
      const listed = (await h.calls("list_dir")).filter(({ args }) => args.virtualPath === `label:${lucia.id}`).length;
      await sheetButton(h, "Fusionar").click();
      await h.settle();
      await h.called("merge_people", { ids: [String(nameless.id)], into: String(lucia.id), service: "o2" });
      h.expect((await top(h).locator(".bar-title").textContent()) === "Lucía", "sigue en ella");
      const after = (await h.calls("list_dir")).filter(({ args }) => args.virtualPath === `label:${lucia.id}`).length;
      h.expect(after > listed, "y vuelve a leer sus fotos");
    },
  },
  {
    name: "personas-fallo",
    title: "Personas: un juntar que falla a medias se dice, se relee y no se repite",
    dark: true,
    config: { failOnce: { merge_people: "Puede que se haya hecho: recarga para comprobarlo.\nHTTP request failed: timed out" } },
    async run(h) {
      await openPeople(h);
      const reads = async () => (await h.calls("list_dir")).filter(({ args }) => args.virtualPath === "labels:people").length;
      const merge = async () => {
        await hold(h, h.page.locator(".face-card").first());
        await h.tap("Es la misma persona que…");
        await h.page.locator("dialog[open] .person-row").first().click();
        await h.wait(600);
        const before = await reads();
        await sheetButton(h, "Fusionar").click();
        await h.settle();
        return before;
      };
      let before = await merge();
      h.expect((await h.calls("merge_people")).length === 1, "no se repite");
      h.expect((await reads()) > before, "se vuelve a leer la lista");
      h.expect((await h.page.locator("dialog[open]").count()) === 0, "las hojas se cierran");
      h.expect((await toast(h).textContent()).includes("Puede que se haya hecho: recarga para comprobarlo."), "lo dice");
      await h.shot("a-medias");

      await h.configure({ failOnce: { merge_people: "Una de las dos personas ya no está: puede que ya se hayan fusionado. Recarga para comprobarlo." } });
      before = await merge();
      h.expect((await h.calls("merge_people")).length === 2, "ni esta");
      h.expect((await reads()) > before, "y se relee");
      await h.shot("ya-no-esta");

      // La sesión caduca al juntar: no sale otra vez.
      await h.configure({ failOnce: { merge_people: "La sesión de O2 ha caducado. Vuelve a iniciar sesión." } });
      await merge();
      h.expect((await h.calls("merge_people")).length === 3, "con la sesión caducada tampoco se repite");
      await h.shot("sesion");

      // Caducada de antes: se renueva sin tocar nada, y sale una vez.
      await h.configure({ iosSessionEnded: true, failOnce: {} });
      await hold(h, h.page.locator(".face-card").first());
      await h.tap("Es la misma persona que…");
      await h.page.locator("dialog[open] .person-row").first().click();
      await h.wait(600);
      await h.configure({ iosSessionEnded: true });
      await sheetButton(h, "Fusionar").click();
      await h.settle();
      h.expect((await h.calls("merge_people")).length === 4, "renovada antes, una vez");

      // Sin conexión: no sale nada.
      await hold(h, h.page.locator(".face-card").first());
      await h.tap("Es la misma persona que…");
      await h.page.locator("dialog[open] .person-row").first().click();
      await h.wait(600);
      await h.configure({ offline: true });
      await sheetButton(h, "Fusionar").click();
      await h.settle();
      h.expect((await h.calls("merge_people")).length === 4, "sin conexión no sale");
      h.expect((await h.page.locator("dialog[open] .menu-note").textContent()).includes("No se llega a O2 Cloud"), "y lo dice en la hoja");
      await h.shot("sin-conexion");
    },
  },
  {
    name: "personas-pequeno",
    title: "Personas en un iPhone pequeño, con la letra grande",
    size: { width: 375, height: 667 },
    dark: true,
    config: { peopleNames: ["María de los Ángeles Fernández-Villaverde", "Maximiliano Echevarría"], extraPeople: 6 },
    async run(h) {
      await openPeople(h);
      await h.page.addStyleTag({ content: "html { font-size: 23px !important; }" });
      const cards = h.page.locator(".face-card");
      await hold(h, cards.first());
      await h.shot("menu");
      await h.tap("Cambiar nombre");
      // Con el teclado fuera queda la mitad de arriba.
      const box = await h.page.locator("dialog.alert").boundingBox();
      h.note(`hoja del nombre: ${Math.round(box.y)} a ${Math.round(box.y + box.height)} px`);
      await h.shot("nombre");
      await sheetButton(h, "Cancelar").click();
      await hold(h, cards.first());
      await h.tap("Es la misma persona que…");
      await h.shot("selector");
      await h.page.locator("dialog[open] .person-row").first().click();
      await h.wait(600);
      await h.shot("confirmacion");
      await sheetButton(h, "Fusionar").scrollIntoViewIfNeeded();
      const height = (await sheetButton(h, "Fusionar").boundingBox()).height;
      h.expect(height >= 44, "44 pt");
      await h.shot("confirmacion-abajo");
    },
  },
  {
    name: "musica",
    title: "Música: canciones, carpetas, álbumes y artistas",
    dark: true,
    async run(h) {
      await tab(h, "Música");
      await h.shot();
      await h.page.getByRole("tab", { name: "Álbumes" }).click();
      await h.settle();
      await h.shot("albumes");
      if (h.dark) return;
      await h.page.locator(".card").nth(1).click();
      await h.settle();
      await h.shot("album");
      await h.page.getByRole("button", { name: /^Volver a/ }).click();
      await h.wait(350);
      await h.page.getByRole("tab", { name: "Artistas" }).click();
      await h.settle();
      await h.shot("artistas");
    },
  },
  {
    name: "musica-carpetas",
    title: "Música por carpetas, con las portadas que llevan las canciones",
    dark: true,
    async run(h) {
      await tab(h, "Música");
      await h.page.getByRole("tab", { name: "Carpetas" }).click();
      await h.settle();
      const names = () => top(h).locator(".row-name").allTextContents();
      // Solo las carpetas donde hay música.
      h.expect((await names()).join() === "Música,Viajes", "las de arriba del todo");
      await entry(h, "Música").click();
      await h.settle();
      const inside = await names();
      h.expect(inside[0] === "Banda Sintética" && inside.at(-1) === "Nota de voz canción", `carpetas y, detrás, canciones sueltas (${inside.join(", ")})`);
      await h.shot();
      await entry(h, "Banda Sintética").click();
      await h.settle();
      h.expect((await names()).join() === "Luces de ciudad", "la carpeta del álbum");
      await h.page.waitForFunction(() => document.querySelector(".pane:not([hidden]) .screen:not([inert]) .row-icon.folder.has-image"));
      await h.shot("artista");
      if (h.dark) return;
      await entry(h, "Luces de ciudad").click();
      await h.settle();
      h.expect((await names()).join() === "Neón,Autopista,Azotea,Medianoche,Semáforo,Tráfico", "por el nombre del archivo, no por el título");
      const head = await top(h).locator(".album-head").textContent();
      h.expect(/Banda Sintética.*ALAC.*Sin pérdida.*16\/44,1 kHz/.test(head), `la carpeta de un álbum se ve como él (${head})`);
      await h.shot("album");
      // «Reproducir» en una carpeta con subcarpetas: todo lo que hay debajo.
      await h.page.getByRole("button", { name: /volver a Banda/ }).click();
      await h.wait(350);
      await top(h).getByRole("button", { name: "Reproducir", exact: true }).click();
      await h.settle(300);
      h.expect((await h.page.locator(".mini-title").textContent()) === "Neón", "suena la primera de la subcarpeta");
    },
  },
  {
    name: "musica-calidad",
    title: "Música: la calidad y la portada de cada canción, leídas una sola vez",
    async run(h) {
      await tab(h, "Música");
      const tagOf = (title) => top(h).locator(".track-row", { hasText: title }).locator(".track-tag");
      await h.page.waitForFunction(() => [...document.querySelectorAll(".track-tag")].filter((tag) => tag.textContent).length > 8);
      h.expect((await tagOf("Autopista").textContent()) === "ALAC", "sin pérdida: el formato");
      h.expect((await tagOf("Bajamar").textContent()) === "MP3 320", "con pérdida: también cuánto");
      h.expect((await tagOf("Camino").textContent()) === "AAC 256", "AAC");
      // Las de un álbum se leen una vez; las de un recopilatorio, cada una.
      const covers = () => h.page.evaluate(() => window.__musicReads.filter((read) => read.kind === "cover").map((read) => read.id));
      const all = await covers();
      h.expect(new Set(all).size === all.length, "ninguna portada dos veces");
      await h.page.getByRole("tab", { name: "Álbumes" }).click();
      await h.settle();
      await h.page.waitForFunction(() => document.querySelectorAll(".cards--albums .has-image").length === 4);
      h.expect((await h.page.locator(".cards--albums .album-cover:not(.has-image)").count()) === 2, "sin portada: el nombre");
      await h.page.locator(".card", { hasText: "Sinfonía en gris" }).click();
      await h.settle();
      await h.page.waitForFunction(() => document.querySelector(".album-quality .pill"));
      const pills = await top(h).locator(".album-quality .pill").allTextContents();
      h.expect(pills.join("|") === "ALAC|Sin pérdida|24/96 kHz", `la del álbum (${pills.join("|")})`);
      h.expect(!(await top(h).locator(".track-tag").first().isVisible()), "y no se repite en cada canción");
      await h.shot();
      const before = await h.page.evaluate(() => window.__musicReads.length);
      await h.page.getByRole("button", { name: /^Volver a/ }).click();
      await h.wait(350);
      await h.page.locator(".card", { hasText: "Sinfonía en gris" }).click();
      await h.settle();
      h.expect((await h.page.evaluate(() => window.__musicReads.length)) === before, "al volver no se lee nada otra vez");
      await top(h).locator(".track-row button").first().click();
      await h.settle(300);
      await h.page.getByRole("button", { name: /^Abrir el reproductor/ }).click();
      await h.wait(450);
      const playing = await h.page.locator(".now-quality .pill").allTextContents();
      h.expect(playing.join("|") === "ALAC|Sin pérdida|24/96 kHz|2710 kbps", `la que suena (${playing.join("|")})`);
      await h.shot("suena");
    },
  },
  {
    name: "reproductor",
    title: "El reproductor pequeño y el grande",
    dark: true,
    async run(h) {
      await tab(h, "Música");
      await h.page.locator(".track-row button").nth(2).click();
      await h.settle(400);
      await h.shot("mini");
      await h.page.getByRole("button", { name: /^Abrir el reproductor/ }).click();
      await h.wait(450);
      await h.shot();
    },
  },
  {
    name: "papelera",
    title: "Papelera y el menú de un elemento",
    async run(h) {
      await h.settle();
      await entry(h, "Papelera").click();
      await h.settle();
      await h.shot();
      await h.page.locator(".pane:not([hidden]) .screen:not([inert]) .row-main").first().click();
      await h.wait(350);
      await h.shot("menu");
    },
  },
  {
    name: "enlaces",
    title: "Enlaces compartidos y un enlace",
    async run(h) {
      await h.settle();
      await entry(h, "Enlaces compartidos").click();
      await h.settle();
      await h.shot();
      await h.page.locator(".pane:not([hidden]) .screen:not([inert]) .row-main").first().click();
      await h.wait(350);
      await h.shot("enlace");
    },
  },
  {
    name: "recientes",
    title: "Recientes y Documentos",
    async run(h) {
      await h.settle();
      await entry(h, "Recientes").click();
      await h.settle();
      await h.shot();
      await h.page.getByRole("button", { name: /^Volver a/ }).click();
      await h.wait(350);
      await entry(h, "Documentos").click();
      await h.settle();
      await h.shot("documentos");
    },
  },
  {
    name: "ajustes",
    title: "Ajustes",
    dark: true,
    async run(h) {
      await h.settle();
      await h.page.getByRole("button", { name: "Ajustes" }).click();
      await h.settle(400);
      await h.shot();
    },
  },
  {
    name: "bienvenida",
    title: "Sin sesión: la bienvenida",
    config: { session: "out" },
    async run(h) {
      await h.settle();
      await h.shot();
    },
  },
  {
    name: "bienvenida-pequena",
    title: "La bienvenida en un iPhone pequeño y con la letra grande: se llega a todo",
    config: { session: "out" },
    size: { width: 375, height: 667 },
    async run(h) {
      await h.settle();
      await h.page.addStyleTag({ content: ":root { font-size: 26px !important }" });
      await h.shot();
      const enter = h.page.getByRole("button", { name: "Entrar en O2 Cloud" });
      const box = await enter.boundingBox();
      h.expect(box.y > 0 && box.y + box.height <= 667, "el botón, entero y a la vista");
      const last = h.page.locator(".welcome-points li").last();
      await last.scrollIntoViewIfNeeded();
      const point = await last.boundingBox();
      h.expect(point.y + point.height <= box.y, "y lo de encima se alcanza entero");
      await h.shot("abajo");
    },
  },
  {
    name: "cuenta-grande",
    title: "Una cuenta grande: 40.000 fotos, 12.000 archivos en una carpeta y 8.000 canciones",
    config: { cameraCount: 40_000, songCount: 8_000, folderCounts: { "/Fotos antiguas": 12_000, "/Trabajo/Proyectos": 12_000 } },
    async run(h) {
      const nodes = () => h.page.evaluate(() => document.querySelectorAll("*").length);
      /** Lo que tarda en estar pintado desde que se toca. */
      const timed = async (what, run) => {
        await h.page.evaluate(() => {
          window.__long = 0;
          window.__observer ??= new PerformanceObserver((list) => {
            for (const entry of list.getEntries()) window.__long = Math.max(window.__long, entry.duration);
          });
          window.__observer.observe({ entryTypes: ["longtask"] });
        });
        await run();
        await h.settle();
        const long = await h.page.evaluate(() => Math.round(window.__long));
        h.note(`${what}: ${await nodes()} nodos, tarea más larga ${long} ms`);
        return long;
      };
      const bottom = async (times) => {
        for (let i = 0; i < times; i++) {
          await top(h).locator(".body").evaluate((body) => body.scrollTo(0, body.scrollHeight));
          await h.wait(60);
        }
      };
      await h.settle();
      // Un iPhone de hace unos años hace esto unas cuatro veces más despacio.
      const cdp = await h.page.context().newCDPSession(h.page);
      await cdp.send("Emulation.setCPUThrottlingRate", { rate: 4 });
      await timed("Cámara", () => tab(h, "Fotos"));
      h.expect((await nodes()) < 4_000, "Cámara solo tiene en la página lo que se ve");
      await timed("Cámara, al final", () => bottom(2));
      h.expect((await nodes()) < 4_000, "también al final");
      await tab(h, "Archivos");
      await timed("Carpeta de 12.000 fotos (cuadrícula)", () => entry(h, "Fotos antiguas").click());
      await timed("  veinte tandas más abajo", () => bottom(20));
      const images = await top(h).locator(".cell img").count();
      h.note(`  ${images} miniaturas cargadas`);
      h.expect(images < 700, "las que quedan lejos se sueltan");
      await top(h).getByRole("button", { name: /^Volver a/ }).click();
      await h.settle();
      await entry(h, "Trabajo").click();
      await h.settle();
      await timed("Carpeta de 12.000 documentos (lista)", () => entry(h, "Proyectos").click());
      h.expect((await top(h).locator(".row").count()) <= 300, "la lista va por tandas");
      await timed("  veinte tandas más abajo", () => bottom(20));
      await timed("Música: 8.000 canciones", () => tab(h, "Música"));
      h.expect((await top(h).locator(".track-row").count()) <= 300, "las canciones van por tandas");
      await timed("  tocar una", () => h.page.locator(".track-row button").nth(5).click());
      await timed("Álbumes", () => h.page.getByRole("tab", { name: "Álbumes" }).click());
      await h.shot();
    },
  },
  {
    name: "apaisado",
    title: "De lado: Fotos y una carpeta en un iPhone apaisado",
    size: { width: 852, height: 393 },
    safe: "landscape",
    async run(h) {
      await tab(h, "Fotos");
      await h.shot();
      await tab(h, "Archivos");
      await h.shot("archivos");
    },
  },
  {
    name: "gestos",
    title: "Con el dedo: pasar fotos, cerrar el visor, volver desde el borde y bajar una hoja",
    async run(h) {
      const screens = () => h.page.locator(".pane:not([hidden]) .screen").count();
      const position = () => h.page.locator(".viewer-detail").textContent();
      await tab(h, "Archivos");
      await entry(h, "Viajes").click();
      await h.settle();
      await entry(h, "IMG_2041.jpg").click();
      await h.settle(400);
      h.expect((await position()).startsWith("4 de 50"), "el visor abre la foto tocada");
      await h.swipe({ x: 320, y: 420 }, { x: 60, y: 420 });
      h.expect((await position()).startsWith("5 de 50"), "deslizar a la izquierda pasa a la siguiente");
      await h.swipe({ x: 60, y: 420 }, { x: 320, y: 420 });
      h.expect((await position()).startsWith("4 de 50"), "deslizar a la derecha vuelve a la anterior");
      // Un arrastre corto no pasa de foto.
      await h.swipe({ x: 200, y: 420 }, { x: 170, y: 420 });
      h.expect((await position()).startsWith("4 de 50"), "un arrastre corto se queda en la foto");
      await h.swipe({ x: 200, y: 300 }, { x: 200, y: 560 });
      h.expect((await h.page.locator(".viewer").count()) === 0, "deslizar hacia abajo cierra el visor");

      h.expect((await screens()) === 2, "sigue en la carpeta");
      await h.swipe({ x: 4, y: 400 }, { x: 300, y: 400 });
      await h.settle();
      h.expect((await screens()) === 1, "arrastrar desde el borde izquierdo vuelve atrás");

      // Tocar la pestaña en la que se está vuelve a su principio.
      await entry(h, "Viajes").click();
      await h.settle();
      await entry(h, "Lisboa 2024").click();
      await h.settle();
      h.expect((await screens()) === 3, "dos carpetas adentro");
      await h.page.getByRole("tab", { name: "Archivos", exact: true }).click();
      await h.settle();
      h.expect((await screens()) === 1, "tocar la pestaña vuelve a la raíz");

      // Una hoja se cierra arrastrándola hacia abajo.
      await h.page.getByRole("button", { name: "Acciones de Casa" }).click();
      await h.wait(350);
      const head = await h.page.locator("dialog[open] .menu-head").boundingBox();
      await h.swipe({ x: 200, y: head.y + 10 }, { x: 200, y: head.y + 260 });
      h.expect((await h.page.locator("dialog[open]").count()) === 0, "arrastrar una hoja hacia abajo la cierra");
    },
  },
  {
    name: "vacia",
    title: "Una carpeta vacía",
    async run(h) {
      await tab(h, "Archivos");
      await entry(h, "Escaneos").click();
      await h.settle();
      await h.shot();
    },
  },
  {
    name: "error",
    title: "O2 no responde: el error y cómo reintentar",
    dark: true,
    config: { fail: { list_dir: "O2 Cloud no responde. Comprueba la conexión y prueba otra vez." } },
    async run(h) {
      await tab(h, "Archivos");
      await h.shot();
      if (h.dark) return;
      await tab(h, "Fotos");
      await h.shot("fotos");
      await tab(h, "Música");
      await h.shot("musica");
    },
  },
  {
    name: "sin-conexion",
    title: "Sin conexión: se abre con lo guardado, se dice y se recupera solo",
    dark: true,
    config: { keepListings: true },
    async run(h) {
      await tab(h, "Archivos");
      await entry(h, "Viajes").click();
      await h.settle();
      await h.configure({ offline: true });
      await h.reload();
      h.expect((await h.page.getByText("Abriendo tu sesión…").count()) === 0, "no espera a saber si la sesión vale");
      h.expect(await top(h).getByText("IMG_2041.jpg", { exact: true }).isVisible(), "enseña el listado guardado");
      h.expect((await notice(h).textContent()).includes("Sin conexión"), "el aviso dice que no hay conexión");
      h.expect((await toast(h).count()) === 0, "sin un aviso rojo además");
      await h.shot();
      await entry(h, "Lisboa 2024").click();
      await h.settle();
      h.expect(await top(h).getByText(/Comprueba la conexión del iPhone/).isVisible(), "lo que no está guardado dice por qué no se abre");
      await h.shot("carpeta");
      await tab(h, "Inicio");
      h.expect((await h.page.locator(".tile").count()) > 0, "Inicio enseña lo último que se vio");
      await h.shot("inicio");
      if (h.dark) return;
      await notice(h).getByRole("button", { name: "Reintentar" }).click();
      await h.settle();
      h.expect((await toast(h).textContent()).includes("Sigue sin haber conexión"), "reintentar sin conexión se nota");

      await h.page.getByRole("tab", { name: "Archivos", exact: true }).click();
      await h.settle();
      await h.configure({ offline: false });
      const before = (await listings(h, "/Viajes/Lisboa 2024")).length;
      await notice(h).getByRole("button", { name: "Reintentar" }).click();
      await h.settle();
      h.expect((await notice(h).count()) === 0, "al volver la conexión se va el aviso");
      h.expect((await top(h).locator(".row, .cell").count()) > 10, "y lo que había fallado se carga solo");
      h.expect((await listings(h, "/Viajes/Lisboa 2024")).length === before + 1, "una sola vez");
    },
  },
  {
    name: "musica-sin-conexion",
    title: "La música sin conexión: se para y sigue sola, sin saltarse la lista entera",
    async run(h) {
      const playing = () => h.page.locator(".mini").getByRole("button", { name: "Pausar" }).count();
      const title = () => h.page.locator(".mini-title").textContent();
      await tab(h, "Música");
      await h.page.locator(".track-row button").nth(2).click();
      await h.settle(400);
      h.expect((await playing()) === 1, "suena");
      h.mediaDown = true;
      await h.configure({ offline: true });
      await h.page.locator(".mini").getByRole("button", { name: "Siguiente" }).click();
      await h.settle(600);
      const stopped = await title();
      h.expect((await playing()) === 0, "sin conexión se para");
      h.expect((await toast(h).textContent()).includes("seguirá cuando vuelva"), "y dice que seguirá");
      h.expect((await notice(h).count()) === 1, "con el aviso debajo del reproductor");
      await h.shot();
      h.mediaDown = false;
      await h.configure({ offline: false });
      await notice(h).getByRole("button", { name: "Reintentar" }).click();
      await h.settle(600);
      h.expect((await playing()) === 1, "al volver, suena sola");
      h.expect((await title()) === stopped, "la misma canción");
    },
  },
  {
    name: "sesion",
    title: "La sesión caduca a mitad: se renueva sola, o se puede dejar para luego",
    async run(h) {
      await h.settle();
      const logins = async () => (await h.calls("login")).length;
      await h.configure({ iosSessionEnded: true });
      await tab(h, "Archivos");
      h.expect(await entry(h, "Viajes").isVisible(), "se renueva sola y la carpeta se abre");
      h.expect((await logins()) === 1, "con un solo inicio de sesión");
      h.expect((await notice(h).count()) === 0, "sin decir nada");

      await h.configure({ iosSessionEnded: true, iosLogin: "closed" });
      await entry(h, "Viajes").click();
      await h.settle();
      h.expect((await logins()) === 2, "se enseña el inicio de sesión");
      h.expect((await notice(h).textContent()).includes("ha caducado"), "si se cierra, queda el aviso");
      h.expect(await top(h).getByRole("button", { name: "Entrar" }).isVisible(), "y la pantalla dice cómo seguir");
      await h.shot();
      await tab(h, "Fotos");
      await h.wait(400);
      h.expect((await logins()) === 2, "no vuelve a salir solo, ni por las miniaturas");
      await tab(h, "Archivos");
      await top(h).getByRole("button", { name: /^Volver a/ }).click();
      await h.settle();
      h.expect(await entry(h, "Facturas 2025").isVisible(), "lo que se veía sigue ahí");

      // «Entrar» en la propia pantalla: una lectura, no dos.
      await entry(h, "Viajes").click();
      await h.settle();
      await h.configure({ iosLogin: "asks" });
      const read = (await listings(h, "/Viajes")).length;
      await top(h).getByRole("button", { name: "Entrar" }).click();
      await h.settle();
      h.expect(await top(h).getByText("IMG_2041.jpg", { exact: true }).isVisible(), "al entrar se abre");
      h.expect((await listings(h, "/Viajes")).length === read + 2, "la que falla y la buena");
      h.expect((await notice(h).count()) === 0, "y se va el aviso");

      // Y desde el aviso, con algo ya a la vista.
      await h.configure({ iosSessionEnded: true, iosLogin: "closed" });
      await h.page.getByRole("button", { name: "Opciones de Viajes" }).click();
      await sheetButton(h, "Recargar").click();
      await h.settle();
      h.expect(await top(h).getByText("IMG_2041.jpg", { exact: true }).isVisible(), "lo que se ve se queda");
      h.expect((await toast(h).count()) === 0, "sin decirlo dos veces");
      await h.configure({ iosLogin: "asks" });
      await notice(h).getByRole("button", { name: "Entrar" }).click();
      await h.settle();
      h.expect((await notice(h).count()) === 0, "al entrar se va el aviso");
      h.expect(await top(h).getByText("IMG_2041.jpg", { exact: true }).isVisible(), "y la pantalla se pone al día");
      h.expect((await h.calls("login")).at(-1).args.quiet === false, "el que se enseña no va callado");
    },
  },
  {
    name: "volver",
    title: "iOS cierra la app y se vuelve a abrir: la pestaña, las pantallas y por dónde se iba",
    async run(h) {
      const scrollTo = (y) => top(h).locator(".body").evaluate((body, to) => body.scrollTo(0, to), y);
      const scroll = () => top(h).locator(".body").evaluate((body) => Math.round(body.scrollTop));
      await tab(h, "Fotos");
      await scrollTo(3000);
      await tab(h, "Archivos");
      await entry(h, "Viajes").click();
      await h.settle();
      await scrollTo(1400);
      await tab(h, "Música");
      await h.page.getByRole("tab", { name: "Álbumes" }).click();
      await h.settle();
      await h.page.locator(".card").first().click();
      await h.settle();
      await h.reload();
      h.expect((await h.page.getByRole("tab", { name: "Música", exact: true }).getAttribute("aria-selected")) === "true", "vuelve a la pestaña");
      h.expect((await top(h).locator(".album-head").count()) === 1, "y al álbum abierto");
      const asked = (await h.calls("list_dir")).map(({ args }) => args.virtualPath);
      h.expect(asked.length === 1 && asked[0].startsWith("media:music-album:"), `solo carga lo que se ve (${asked.join(", ")})`);
      await top(h).getByRole("button", { name: /^Volver a/ }).click();
      await h.settle();
      h.expect((await h.page.locator(".card").count()) > 0, "la de debajo carga al volver a ella");
      await tab(h, "Archivos");
      h.expect((await scroll()) === 1400, `la carpeta, por donde se iba (${await scroll()})`);
      await h.shot();
      await tab(h, "Fotos");
      h.expect((await scroll()) === 3000, `y Fotos también (${await scroll()})`);
      // Al cerrar sesión no queda nada de dónde se estaba.
      await tab(h, "Inicio");
      await h.page.getByRole("button", { name: "Ajustes" }).click();
      await h.settle();
      await sheetButton(h, "Cerrar sesión").click();
      await h.wait(350);
      await h.page.locator("dialog[open][role=alertdialog]").getByRole("button", { name: "Cerrar sesión", exact: true }).click();
      await h.settle();
      const left = await h.page.evaluate(() => Object.keys(localStorage));
      h.expect(!left.some((key) => /where|home|log|entered/.test(key)), `sin rastro de la cuenta (${left.join(", ")})`);
    },
  },
  {
    name: "abrir",
    title: "Abrir y compartir un archivo entero: el progreso, cancelar y lo que falla",
    dark: true,
    config: { iosFileDelay: 3000, iosFileCut: true },
    async run(h) {
      await tab(h, "Archivos");
      await entry(h, "Trabajo").click();
      await h.settle();
      const doc = h.fixture.folders[1005].files.find((file) => file.name === "Informe trimestral.docx");
      await entry(h, "Informe trimestral.docx").click();
      // Avanza, y se corta: dura poco, y se espera desde ya, no tras la captura.
      const cut = h.page.getByText("Se ha cortado: se intenta otra vez…").waitFor();
      cut.catch(() => {});
      await h.page.waitForFunction(() => Number(document.querySelector("dialog[open] [role=progressbar]")?.getAttribute("aria-valuenow")) > 0);
      await h.shot("progreso");
      if (h.dark) return;
      await cut;
      await h.page.locator("dialog[open]").waitFor({ state: "detached" });
      h.expect((await h.page.locator("dialog[open]").count()) === 0, "al llegar, la hoja se cierra");
      await h.called("ios_file", { id: doc.normal_id, name: doc.name, size: doc.size, how: "open" });

      // Cancelar no es un error.
      await h.configure({ iosFileDelay: "never" });
      await h.page.getByRole("button", { name: "Acciones de Calendario 2026.xlsx" }).click();
      await sheetButton(h, "Guardar o compartir…").click();
      await h.wait(700);
      await sheetButton(h, "Cancelar").click();
      await h.settle();
      h.expect((await h.calls("ios_file_cancel")).length === 1, "cancelar para la descarga, una vez");
      h.expect((await h.calls("ios_file")).at(-1).args.how === "share", "«Guardar o compartir…» pide compartir");
      h.expect((await h.page.locator(".toast, dialog[open]").count()) === 0, "y no dice que haya fallado");

      // Lo que no cabe se explica.
      await h.configure({ iosFileDelay: 0, fail: { ios_file: "No cabe en el iPhone: ocupa 3072 MB y quedan 1024 MB libres." } });
      await entry(h, "Informe trimestral.docx").click();
      await h.settle();
      h.expect((await toast(h).textContent()).includes("No cabe en el iPhone"), "el error se dice");
      await h.shot("no-cabe");
      await h.configure({ fail: {} });

      // Uno en partes no se abre aquí.
      await top(h).getByRole("button", { name: /^Volver a/ }).click();
      await h.settle();
      await entry(h, "Copias de seguridad").click();
      await h.settle();
      const files = (await h.calls("ios_file")).length;
      await entry(h, "Copia portátil 2025.zip").click();
      await h.wait(300);
      // Atenuada: Playwright no la tocaría sin `force`.
      h.expect((await sheetButton(h, "Abrir").getAttribute("aria-disabled")) === "true", "«Abrir» sale atenuado");
      await sheetButton(h, "Abrir").click({ force: true });
      h.expect((await h.page.locator(".menu-note").textContent()).includes("ordenador"), "uno en partes dice dónde se abre");
      h.expect((await h.calls("ios_file")).length === files, "y no se pide");
      await h.shot("partes");
      await sheetButton(h, "Cancelar").click();
      await h.wait(250);

      // El PDF entero, desde el visor, y compartirlo desde su barra.
      await top(h).getByRole("button", { name: /^Volver a/ }).click();
      await h.settle();
      await entry(h, "Facturas 2025").click();
      await h.settle();
      await entry(h, "Factura luz enero.pdf").click();
      await h.settle();
      await h.shot("pdf");
      await h.page.locator(".slide:not([inert])").getByRole("button", { name: "Ver el PDF entero" }).click();
      await h.settle();
      await h.called("ios_file", { name: "Factura luz enero.pdf", how: "open" });
      await h.page.locator(".viewer-tools").getByRole("button", { name: "Compartir", exact: true }).click();
      await h.settle();
      await h.called("ios_file", { name: "Factura luz enero.pdf", how: "share" });
    },
  },
  {
    name: "mover",
    title: "Mover y copiar: elegir la carpeta, lo que O2 no deja y lo que va por partes",
    dark: true,
    async run(h) {
      const id = (path) => Number(Object.entries(h.fixture.folders).find(([, one]) => one.path === path)[0]);
      const picker = h.page.locator("dialog.sheet--picker[open]");
      const inPicker = (name) => picker.getByRole("button", { name, exact: true });
      await tab(h, "Archivos");
      await entry(h, "Viajes").click();
      await h.settle();
      const file = h.fixture.folders[1000].files.find((one) => one.name === "IMG_2041.jpg");
      await h.page.getByRole("button", { name: "Acciones de IMG_2041.jpg" }).click();
      await sheetButton(h, "Mover a…").click();
      await h.settle();
      await h.shot();
      if (h.dark) return;
      await inPicker("Viajes").click();
      await h.settle();
      h.expect(await inPicker("Ya está aquí").isDisabled(), "a la carpeta en la que está no se mueve");
      await inPicker("Lisboa 2024").click();
      await h.settle();
      await h.shot("vacia");

      // Lo que O2 no deja se dice en la hoja, que sigue ahí.
      await h.configure({ fail: { move_entries: "Ya hay un archivo con ese nombre allí.\nAPI error: File already exists (MED-1002)" } });
      await inPicker("Mover aquí").click();
      await h.settle();
      h.expect((await picker.locator(".is-problem").textContent()) === "Ya hay un archivo con ese nombre allí.", "el error, sin las palabras del CLI");
      h.expect(!(await inPicker("Mover aquí").isDisabled()), "y se puede volver a intentar");
      await h.shot("error");
      await h.configure({ fail: {} });
      const before = (await listings(h, "/Viajes")).length;
      await inPicker("Mover aquí").click();
      await h.settle();
      await h.called("move_entries", {
        files: [{ ids: [file.normal_id], manifest_id: null }],
        folders: [],
        to: id("/Viajes/Lisboa 2024"),
        fileNames: ["IMG_2041.jpg"],
        folderNames: [],
        service: "o2",
      });
      h.expect((await picker.count()) === 0, "la hoja se cierra al acabar");
      h.expect((await toast(h).textContent()).includes("Lisboa 2024"), "y dice dónde está");
      h.expect((await listings(h, "/Viajes")).length === before + 1, "la carpeta se vuelve a leer, una vez");

      // Copiar: empieza donde se dejó la última vez; en una carpeta nueva.
      await h.page.getByRole("button", { name: "Acciones de IMG_2042.jpg" }).click();
      await sheetButton(h, "Copiar a…").click();
      await h.settle();
      h.expect((await picker.locator(".picker-name").textContent()) === "Lisboa 2024", "empieza en la última elegida");
      await inPicker("Subir una carpeta").click();
      await h.settle();
      await inPicker("Nueva carpeta").click();
      await h.page.locator("dialog.alert[open] input").fill("Oporto 2026");
      await h.page.locator("dialog.alert[open]").getByRole("button", { name: "Crear", exact: true }).click();
      await h.settle();
      await h.called("create_folder", { parentId: 1000, parentPath: "/Viajes", name: "Oporto 2026", service: "o2" });
      h.expect((await picker.locator(".picker-name").textContent()) === "Oporto 2026", "se entra en la recién creada");
      await inPicker("Copiar aquí").click();
      await h.settle();
      const second = h.fixture.folders[1000].files.find((one) => one.name === "IMG_2042.jpg");
      await h.called("copy_entries", {
        entries: [{ id: second.normal_id, folder: false, split_path: null, name: "IMG_2042.jpg", same_folder: false }],
        to: 9001,
        service: "o2",
      });

      // Una carpeta no sale donde se elige su sitio; una muy grande va por partes.
      await h.configure({ moveItems: { "/Viajes/Roma 2023": 4000 } });
      await h.page.getByRole("button", { name: "Acciones de Roma 2023" }).click();
      await sheetButton(h, "Mover a…").click();
      await h.settle();
      // La última (la recién creada no está en los datos del arnés) ya no existe.
      h.expect((await picker.locator(".picker-name").textContent()) === "O2 Cloud", "si la última ya no está, desde la raíz");
      await inPicker("Viajes").click();
      await h.settle();
      h.expect((await inPicker("Roma 2023").count()) === 0, "la que se mueve no está entre los sitios");
      await inPicker("Subir una carpeta").click();
      await h.settle();
      await inPicker("Fotos antiguas").click();
      await h.settle();
      await inPicker("Mover aquí").click();
      await h.settle();
      await h.called("move_entries", { files: [], folders: [id("/Viajes/Roma 2023")], to: id("/Fotos antiguas"), folderNames: ["Roma 2023"] });
      h.expect((await toast(h).textContent()).includes("por partes"), "dice que va por partes");
      await h.shot("partes");
      await h.page.evaluate(() => {
        const job = { id: "job-move-1003", name: "Roma 2023", state: "done", message: "", spec: {}, partials: [], size: 0 };
        window.__harness.setQueue({ jobs: [job], paused: null });
      });
      await h.settle();
      h.expect((await toast(h).textContent()).includes("está en Fotos antiguas"), "y cuándo acaba");
    },
  },
  {
    name: "errores",
    title: "Los errores de O2, en una frase; los largos, en una hoja",
    async run(h) {
      await tab(h, "Archivos");
      await h.configure({
        fail: {
          create_folder:
            "O2 no deja crear más carpetas: la cuenta ha llegado a su máximo. Vacía la papelera (Papelera, en la barra lateral), o sube como .zip.\nAPI error: Create folder failed (FOL-1035)",
          rename_entry: "API error: Update file failed: Not allowed (MED-1099)",
        },
      });
      await h.page.getByRole("button", { name: "Añadir a O2 Cloud" }).click();
      await sheetButton(h, "Nueva carpeta").click();
      await h.page.locator("dialog[open] input").fill("Otra");
      await sheetButton(h, "Crear").click();
      await h.settle();
      const text = await h.page.locator("dialog[open]").textContent();
      h.expect(text.includes("vacía la Papelera, que está en Inicio"), "el límite de carpetas, para el teléfono");
      h.expect(!/barra lateral|API error|zip/.test(text), "sin lo que es del escritorio ni del CLI");
      await h.shot();
      await sheetButton(h, "Entendido").click();
      await h.wait(300);
      await h.page.getByRole("button", { name: "Acciones de Casa" }).click();
      await sheetButton(h, "Renombrar…").click();
      await h.page.locator("dialog[open] input").fill("Casa nueva");
      await sheetButton(h, "Renombrar").click();
      await h.settle();
      h.expect((await toast(h).textContent()).includes("(MED-1099)"), "uno sin explicación lleva su código");
      await h.shot("codigo");
    },
  },
  {
    name: "ajustes-app",
    title: "Ajustes: la caché, la versión nueva, las licencias y el diagnóstico",
    dark: true,
    config: { iosUpdate: { version: "0.2.0", url: "https://github.com/dcarnicer/o2cloud-app/releases/tag/ios-v0.2.0" } },
    async run(h) {
      await h.settle();
      await h.page.getByRole("button", { name: "Ajustes: hay una versión nueva" }).waitFor({ timeout: 3000 });
      await h.shot("punto");
      // Un error que lleva cosas de la cuenta, para el diagnóstico.
      await h.configure({ fail: { list_shares: "«Mi carpeta secreta»: API error: https://cloud.o2online.es/s/AbC /Viajes/Roma (SHA-1004)" } });
      await entry(h, "Enlaces compartidos").click();
      await h.settle();
      await top(h).getByRole("button", { name: /^Volver a/ }).click();
      await h.settle();
      await h.page.getByRole("button", { name: /^Ajustes/ }).click();
      await h.settle();
      const sheet = h.page.locator("dialog[open]");
      await sheet.evaluate((dialog) => dialog.scrollTo(0, dialog.scrollHeight));
      await h.wait(200);
      await h.shot();
      const said = await sheet.textContent();
      h.expect(said.includes("0.1.0") && said.includes("Hay una versión nueva: 0.2.0"), "la versión y la que hay");
      await sheet.getByRole("button", { name: /^Hay una versión nueva/ }).click();
      await h.settle();
      await h.called("ios_open_page", { url: "https://github.com/dcarnicer/o2cloud-app/releases/tag/ios-v0.2.0" });
      if (h.dark) return;
      await sheetButton(h, "Vaciar la caché").click();
      await h.settle();
      h.expect((await h.calls("clear_cache")).length === 1, "vacía la caché");
      await h.page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
      await sheet.getByRole("button", { name: "Copiar diagnóstico" }).click();
      await h.settle();
      const copied = await h.page.evaluate(() => navigator.clipboard.readText());
      h.expect(copied.includes("Versión: 0.1.0") && copied.includes("list_shares") && copied.includes("SHA-1004"), "el diagnóstico lleva la versión y el error");
      h.expect(!/secreta|AbC|Viajes|600000000/.test(copied), "y nada de la cuenta");
      await sheet.getByRole("button", { name: "Licencias" }).click();
      await h.settle();
      h.expect((await h.page.locator("dialog[open]").last().textContent()).includes("o2cloud-cli"), "las licencias salen de THIRD_PARTY_NOTICES.md");
      await h.shot("licencias");
    },
  },
  {
    name: "foco",
    title: "El foco (y con él, VoiceOver) va a la pantalla nueva y vuelve a lo pulsado",
    async run(h) {
      const focused = () => h.page.evaluate(() => document.activeElement?.textContent?.trim() ?? "");
      const label = () => h.page.evaluate(() => document.activeElement?.getAttribute("aria-label") ?? "");
      await tab(h, "Archivos");
      await entry(h, "Viajes").click();
      await h.wait(400);
      h.expect((await focused()) === "Viajes", `al entrar, al título (${await focused()})`);
      await h.settle();
      await top(h).getByRole("button", { name: /^Volver a/ }).click();
      await h.settle();
      h.expect((await focused()).startsWith("Viajes"), `al volver, a la fila (${await focused()})`);
      await h.page.getByRole("button", { name: "Acciones de Casa" }).click();
      await h.wait(350);
      h.expect((await h.page.evaluate(() => document.activeElement?.tagName)) === "DIALOG", "una hoja lo toma");
      await sheetButton(h, "Cancelar").click();
      await h.wait(350);
      h.expect((await label()) === "Acciones de Casa", `y al cerrarse vuelve a su botón (${await label()})`);
      const ring = await h.page.evaluate(() => getComputedStyle(document.activeElement).outlineStyle);
      h.expect(ring === "none", "sin aro, que se ha usado el dedo");
      await entry(h, "Viajes").click();
      await h.settle();
      await entry(h, "IMG_2041.jpg").click();
      await h.settle();
      await h.page.locator(".viewer").getByRole("button", { name: "Siguiente" }).focus();
      await h.page.keyboard.press("Enter");
      await h.settle();
      h.expect((await h.page.locator(".viewer-detail").textContent()).startsWith("5 de 50"), "el visor pasa con un botón, para VoiceOver");
      h.expect((await h.page.locator("#status").textContent()).includes("5 de 50"), "y lo dice");
    },
  },
  {
    name: "salir",
    title: "Cerrar sesión con música sonando: vuelve a la bienvenida y no queda nada",
    async run(h) {
      await tab(h, "Música");
      await h.page.locator(".track-row button").nth(2).click();
      await h.settle(400);
      h.expect((await h.page.locator(".mini").count()) === 1, "suena una canción");
      await tab(h, "Inicio");
      await h.page.getByRole("button", { name: "Ajustes" }).click();
      await h.settle(400);
      await h.page.locator("dialog[open]").getByRole("button", { name: "Cerrar sesión", exact: true }).click();
      await h.wait(350);
      await h.shot("confirmar");
      await h.page.locator("dialog[open][role=alertdialog]").getByRole("button", { name: "Cerrar sesión", exact: true }).click();
      await h.settle(400);
      h.expect((await h.calls("logout")).length === 1, "se llama a logout una vez");
      h.expect(await h.page.getByRole("button", { name: "Entrar en O2 Cloud" }).isVisible(), "vuelve a la bienvenida");
      h.expect((await h.page.locator(".mini, .tabbar, dialog[open]").count()) === 0, "sin reproductor, pestañas ni hojas");
      h.expect(await h.page.evaluate(() => [...document.querySelectorAll("audio")].every((audio) => audio.paused)), "la música se para");
      await h.shot();
    },
  },
  {
    name: "acciones",
    title: "Lo que cambia la cuenta: lo que le llega al backend",
    async run(h) {
      const sheetButton = (name) => h.page.locator("dialog[open]").getByRole("button", { name, exact: true });
      await tab(h, "Archivos");
      await entry(h, "Viajes").click();
      await h.settle();
      const viajes = Object.values(h.fixture.folders).find((folder) => folder.path === "/Viajes");

      // Renombrar un archivo.
      await h.page.getByRole("button", { name: "Acciones de IMG_2041.jpg" }).click();
      await sheetButton("Renombrar…").click();
      await h.page.locator("dialog[open] input").fill("Mirador.jpg");
      await sheetButton("Renombrar").click();
      await h.settle();
      await h.called("rename_entry", { folder: false, newName: "Mirador.jpg", service: "o2" });
      await h.shot("renombrado");

      // Un nombre que no vale se dice y no se manda.
      await h.page.getByRole("button", { name: "Añadir a Viajes" }).click();
      await sheetButton("Nueva carpeta").click();
      await h.page.locator("dialog[open] input").fill("a/b");
      await sheetButton("Crear").click();
      await h.wait(200);
      await h.shot("nombre-malo");
      h.expect((await h.calls("create_folder")).length === 0, "un nombre con barra no llega a create_folder");
      await h.page.locator("dialog[open] input").fill("Oporto 2026");
      await sheetButton("Crear").click();
      await h.settle();
      await h.called("create_folder", { parentId: viajes.id, parentPath: "/Viajes", name: "Oporto 2026", service: "o2" });

      // A la papelera: un archivo, con su confirmación.
      await h.page.getByRole("button", { name: "Acciones de Fotos móvil.zip" }).click();
      await sheetButton("Mover a la papelera").click();
      await h.wait(350);
      await h.shot("confirmar");
      await sheetButton("Mover a la papelera").click();
      await h.settle();
      const removed = (await h.calls("delete_entries")).at(-1);
      h.expect(removed?.args.files.length === 1 && removed.args.files[0].ids.length === 1 && removed.args.folders.length === 0, "delete_entries lleva solo ese archivo");
      h.expect(removed?.args.service === "o2", "delete_entries dice el servicio");

      // Compartir una carpeta.
      await h.page.getByRole("button", { name: "Acciones de Lisboa 2024" }).click();
      await sheetButton("Compartir enlace…").click();
      await h.settle(350);
      await h.called("share_entry", { folder: true, splitPath: null, service: "o2" });
      await h.shot("enlace");
      await sheetButton("Cancelar").click();

      // La papelera: restaurar.
      await tab(h, "Inicio");
      await entry(h, "Papelera").click();
      await h.settle();
      await h.page.locator(".pane:not([hidden]) .screen:not([inert]) .row-more").first().click();
      await sheetButton("Restaurar").click();
      await h.settle();
      const restored = (await h.calls("trash_restore")).at(-1);
      h.expect(restored?.args.items.length === 1 && typeof restored.args.items[0].kind === "string", "trash_restore lleva el elemento con su tipo");
    },
  },
  ...uploads,
  ...backup,
];
