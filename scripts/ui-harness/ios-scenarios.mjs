// Los escenarios de la interfaz del móvil (ios.mjs): una pantalla o un estado
// cada uno. `run(h)` recibe la página ya abierta; `dark: true` lo repite en
// oscuro; `config` es el de mock-tauri.js.

/** La pestaña `name`, ya cargada. */
const tab = async (h, name) => {
  await h.settle();
  await h.page.getByRole("tab", { name, exact: true }).click();
  await h.settle();
};

/** La fila o la tarjeta con ese nombre, de la pantalla de arriba. */
const entry = (h, name) =>
  h.page.locator(".pane:not([hidden]) .screen:not([inert]) button").filter({ has: h.page.getByText(name, { exact: true }) }).first();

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
    name: "musica",
    title: "Música: canciones, álbumes y artistas",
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
      await h.page.getByRole("button", { name: "Opciones de Viajes" }).click();
      await sheetButton("Nueva carpeta…").click();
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
];
