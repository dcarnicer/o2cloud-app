// Un archivo entero, del servicio al teléfono: para verlo con lo que tiene
// iOS (Quick Look: los documentos y los PDF completos) o para dejarlo en otra
// app («Guardar en Archivos», AirDrop…). Lo trae src-tauri/src/ios_app.rs.

import { Channel, invoke } from "@tauri-apps/api/core";
import { call } from "./backend.ts";
import { el } from "./dom.ts";
import { cantFetch, formatSize, type FileEntry } from "./files.ts";
import { PHONE } from "./phone.ts";
import { confirmSheet, openSheet, sayError, toast, type Sheet } from "./sheets.ts";

/** A partir de aquí se pregunta antes: puede ir por datos móviles. */
const BIG = 300 * 1024 * 1024;
/** Lo que llega enseguida no abre una hoja para cerrarla al momento. */
const SHOW_MS = 350;

let fetching = false;

/** Trae `file` y lo enseña (`open`), abre la hoja de compartir (`share`) o,
 * en Android, lo deja en Descargas (`save`): su hoja de compartir no guarda. */
export async function fetchFile(file: FileEntry, how: "open" | "share" | "save"): Promise<void> {
  const blocked = cantFetch(file);
  if (blocked) return toast(blocked, { error: true });
  if (fetching) return;
  if (file.size >= BIG) {
    const sure = await confirmSheet({
      title: `¿Descargar ${formatSize(file.size)}?`,
      message: `Hace falta «${file.name}» entero en el ${PHONE}. Con datos móviles, cuenta para tu tarifa.`,
      confirm: "Descargar",
      icon: "download",
    });
    if (!sure) return;
  }
  fetching = true;
  let over = false;
  let sheet: Sheet | null = null;

  const bar = el("span", "meter", el("span", ""));
  const fill = bar.firstElementChild as HTMLElement;
  fill.style.width = "0%";
  bar.setAttribute("role", "progressbar");
  bar.setAttribute("aria-label", "Descarga");
  const text = el("p", "note", "Empezando…");
  const progress = new Channel<{ bytes: number; again: boolean }>();
  progress.onmessage = ({ bytes, again }) => {
    const part = file.size > 0 ? Math.min(100, (bytes / file.size) * 100) : 0;
    fill.style.width = `${part}%`;
    bar.setAttribute("aria-valuenow", String(Math.round(part)));
    text.textContent = again ? "Se ha cortado: se intenta otra vez…" : `${formatSize(bytes)} de ${formatSize(file.size)}`;
  };
  const timer = window.setTimeout(() => {
    sheet = openSheet({
      title: "Descargando",
      done: "Cancelar",
      onClose: () => {
        if (!over) void invoke("ios_file_cancel");
      },
    });
    sheet.content.append(el("p", "sheet-text is-name", file.name), bar, text);
  }, SHOW_MS);

  try {
    await call("ios_file", { id: file.normal_id, name: file.name, size: file.size, how, progress });
    over = true;
    if (how === "save") toast("Guardado en Descargas");
  } catch (error) {
    over = true;
    sayError(error, how === "open" ? "No se ha podido abrir" : "No se ha podido descargar");
  } finally {
    fetching = false;
    window.clearTimeout(timer);
    (sheet as Sheet | null)?.close();
  }
}
