// Lo que usan los escenarios de la interfaz del móvil para tocar la pantalla.

/** La pestaña `name`, ya cargada. */
export const tab = async (h, name) => {
  await h.settle();
  await h.page.getByRole("tab", { name, exact: true }).click();
  await h.settle();
};

/** La fila o la tarjeta con ese nombre, de la pantalla de arriba. */
export const entry = (h, name) =>
  h.page.locator(".pane:not([hidden]) .screen:not([inert]) button").filter({ has: h.page.getByText(name, { exact: true }) }).first();

/** Un botón de la hoja abierta. */
export const sheetButton = (h, name) => h.page.locator("dialog[open]").getByRole("button", { name, exact: true });

/** La pantalla que se ve. */
export const top = (h) => h.page.locator(".pane:not([hidden]) .screen:not([inert])");

export const notice = (h) => h.page.locator(".notice");
export const toast = (h) => h.page.locator(".toast");

/** Cuántas veces se ha pedido ese listado (por el nombre de su carpeta). */
export const listings = async (h, path) => {
  const folder = Object.entries(h.fixture.folders).find(([, one]) => one.path === path);
  return (await h.calls("list_dir")).filter(({ args }) => args.path === path || String(args.folderId) === folder?.[0]);
};
