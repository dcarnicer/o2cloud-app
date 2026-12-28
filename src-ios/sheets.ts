// Lo que sube desde abajo: hojas, menús de acciones, confirmaciones, el
// cuadro para escribir un nombre y los avisos. Todo propio: en iOS la app no
// tiene los diálogos nativos del escritorio.

import { button, el, icon, lastPressed, reducedMotion, type IconName } from "./dom.ts";
import { explain, isLong, isOffline, needsLogin, wasCancelled } from "./errors.ts";

export interface Action {
  label: string;
  /** Debajo del rótulo, lo que conviene saber antes de pulsarla. */
  detail?: string;
  icon?: IconName;
  /** Borra o quita algo: en rojo. */
  danger?: boolean;
  /** Lo elegido ahora, en un menú de opciones. */
  checked?: boolean;
  /** Por qué no se puede, si no se puede: se dice en vez de hacerlo. */
  blocked?: string | null;
  run: () => void | Promise<void>;
}

export interface Sheet {
  root: HTMLDialogElement;
  content: HTMLElement;
  close(): void;
}

/** Cierra `dialog` con su animación de salida. */
function closeDialog(dialog: HTMLDialogElement) {
  if (!dialog.open || dialog.classList.contains("is-closing")) return;
  if (reducedMotion()) return dialog.close();
  dialog.classList.add("is-closing");
  window.setTimeout(() => dialog.close(), 180);
}

/** Abre `dialog` con el foco en la hoja y no en su primer botón: abierta con
 * el dedo, WebKit le pintaría a ese botón el aro de quien llega con teclado.
 * Con teclado, el tabulador sigue por sus botones, e Intro no pulsa ninguno.
 * Al cerrarse, el foco vuelve solo a lo que lo tenía: lo que se pulsó. */
function show(dialog: HTMLDialogElement) {
  dialog.tabIndex = -1;
  lastPressed()?.focus({ preventScroll: true });
  dialog.showModal();
  dialog.focus({ preventScroll: true });
}

/** Arrastrar la hoja hacia abajo desde su cabecera la cierra. */
function dragToClose(dialog: HTMLDialogElement, handle: HTMLElement) {
  let from: number | null = null;
  let moved = 0;
  handle.addEventListener(
    "touchstart",
    (event) => {
      from = event.touches.length === 1 ? event.touches[0].clientY : null;
      moved = 0;
    },
    { passive: true },
  );
  handle.addEventListener(
    "touchmove",
    (event) => {
      if (from == null) return;
      moved = Math.max(0, event.touches[0].clientY - from);
      dialog.style.transform = `translateY(${moved}px)`;
      dialog.style.transition = "none";
    },
    { passive: true },
  );
  const end = () => {
    if (from == null) return;
    from = null;
    dialog.style.transition = "";
    dialog.style.transform = "";
    if (moved > 90) closeDialog(dialog);
  };
  handle.addEventListener("touchend", end);
  handle.addEventListener("touchcancel", end);
}

/** Una hoja que sube desde abajo, con su título y «Hecho». `tall`: casi toda
 * la pantalla (Ajustes, la cola del reproductor). */
export function openSheet(options: { title: string; tall?: boolean; done?: string; onClose?: () => void }): Sheet {
  const dialog = el("dialog", options.tall ? "sheet sheet--tall" : "sheet");
  const heading = el("h2", "sheet-title", options.title);
  heading.id = `sheet-${Date.now().toString(36)}`;
  dialog.setAttribute("aria-labelledby", heading.id);
  const bar = el(
    "header",
    "sheet-bar",
    el("span", "sheet-grabber"),
    heading,
    button("sheet-done", options.done ?? "Hecho", () => closeDialog(dialog)),
  );
  const content = el("div", "sheet-content");
  dialog.append(bar, content);
  dialog.addEventListener("close", () => {
    dialog.remove();
    options.onClose?.();
  });
  dialog.addEventListener("cancel", (event) => {
    event.preventDefault();
    closeDialog(dialog);
  });
  dialog.addEventListener("click", (event) => event.target === dialog && closeDialog(dialog));
  dragToClose(dialog, bar);
  document.body.append(dialog);
  show(dialog);
  return { root: dialog, content, close: () => closeDialog(dialog) };
}

/** Un menú de acciones sobre algo: su nombre arriba (`header`), una fila por
 * acción y «Cancelar». Una acción que no se puede dice por qué. Un texto
 * entre las acciones empieza un grupo con ese rótulo (vacío: sin rótulo). */
export function actionSheet(options: {
  title?: string;
  message?: string;
  /** Sobre el título: de qué son las acciones. */
  header?: HTMLElement;
  /** Bajo el mensaje: lo que las acciones manejan (un enlace). */
  detail?: HTMLElement;
  actions: (Action | string | null | false)[];
  /** Cómo se llama el botón de cerrar sin elegir. Por defecto, «Cancelar». */
  cancel?: string;
  /** Se ha cerrado sin elegir ninguna. */
  onCancel?: () => void;
}): { close(): void } {
  const dialog = el("dialog", "sheet sheet--menu");
  let chosen = false;
  const groups = el("div", "menus");
  let list: HTMLElement | null = null;
  const group = (label?: string) => {
    list = el("div", "menu");
    list.setAttribute("role", "group");
    if (label) {
      list.setAttribute("aria-label", label);
      groups.append(el("p", "menu-caption", label));
    }
    groups.append(list);
    return list;
  };
  const note = el("p", "menu-note");
  note.setAttribute("role", "alert");
  for (const action of options.actions) {
    if (typeof action === "string") {
      group(action);
      continue;
    }
    if (!action) continue;
    const row = button(
      `menu-row${action.danger ? " is-danger" : ""}${action.blocked ? " is-blocked" : ""}`,
      action.label,
      () => {
        if (action.blocked) {
          note.textContent = action.blocked;
          return;
        }
        chosen = true;
        // Cerrada ya: lo que la acción abra (otra hoja) no queda debajo.
        dialog.close();
        void action.run();
      },
      action.icon ? icon(action.icon, "lg") : el("span", "menu-gap"),
      action.detail
        ? el("span", "menu-label", el("span", "", action.label), el("span", "menu-detail", action.detail))
        : el("span", "menu-label", action.label),
      action.checked ? icon("check", "md") : "",
    );
    if (action.checked != null) row.setAttribute("aria-pressed", String(action.checked));
    // VoiceOver la dice atenuada; pulsarla dice por qué.
    if (action.blocked) row.setAttribute("aria-disabled", "true");
    (list ?? group()).append(row);
  }
  const head = el("div", "menu-head");
  if (options.header) head.append(options.header);
  if (options.title) {
    const title = el("h2", "menu-title", options.title);
    title.id = `menu-${Date.now().toString(36)}`;
    dialog.setAttribute("aria-labelledby", title.id);
    head.append(title);
  } else {
    dialog.setAttribute("aria-label", "Acciones");
  }
  if (options.message) head.append(el("p", "menu-message", options.message));
  if (options.detail) head.append(options.detail);
  const cancel = button("menu-cancel", options.cancel ?? "Cancelar", () => closeDialog(dialog));
  dialog.append(el("span", "sheet-grabber"), head, groups, note, cancel);
  dialog.addEventListener("close", () => {
    dialog.remove();
    if (!chosen) options.onCancel?.();
  });
  dialog.addEventListener("cancel", (event) => {
    event.preventDefault();
    closeDialog(dialog);
  });
  dialog.addEventListener("click", (event) => event.target === dialog && closeDialog(dialog));
  dragToClose(dialog, head);
  document.body.append(dialog);
  show(dialog);
  return { close: () => closeDialog(dialog) };
}

/** Un menú del que se espera la respuesta: `null`, si se cierra sin elegir. */
export function askSheet<T extends string>(options: {
  title: string;
  message?: string;
  cancel?: string;
  choices: (Pick<Action, "label" | "detail" | "icon"> & { key: T })[];
}): Promise<T | null> {
  return new Promise((resolve) => {
    actionSheet({
      title: options.title,
      message: options.message,
      cancel: options.cancel,
      onCancel: () => resolve(null),
      actions: options.choices.map(({ key, ...choice }) => ({ ...choice, run: () => resolve(key) })),
    });
  });
}

/** «¿Seguro?», con el botón de hacerlo y «Cancelar». */
export function confirmSheet(options: { title: string; message?: string; confirm: string; danger?: boolean; icon?: IconName }): Promise<boolean> {
  return new Promise((resolve) => {
    const dialog = el("dialog", "sheet sheet--menu");
    let answer = false;
    const title = el("h2", "menu-title", options.title);
    title.id = `confirm-${Date.now().toString(36)}`;
    dialog.setAttribute("aria-labelledby", title.id);
    dialog.setAttribute("role", "alertdialog");
    const go = button(
      `menu-row is-confirm${options.danger ? " is-danger" : ""}`,
      options.confirm,
      () => {
        answer = true;
        dialog.close();
      },
      options.icon ? icon(options.icon, "lg") : "",
      el("span", "menu-label", options.confirm),
    );
    const cancel = button("menu-cancel", "Cancelar", () => closeDialog(dialog));
    dialog.append(
      el("div", "menu-head", title, options.message ? el("p", "menu-message", options.message) : null),
      el("div", "menu", go),
      cancel,
    );
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(answer);
    });
    dialog.addEventListener("cancel", (event) => {
      event.preventDefault();
      closeDialog(dialog);
    });
    dialog.addEventListener("click", (event) => event.target === dialog && closeDialog(dialog));
    document.body.append(dialog);
    // Lo que no tiene vuelta atrás no es lo primero que pulsa Intro.
    show(dialog);
  });
}

/** Un cuadro para escribir un nombre. `check` dice qué le pasa, si le pasa
 * algo; `stem`: se selecciona el nombre sin la extensión. Arriba de la
 * pantalla, para que el teclado no lo tape. */
export function promptName(options: {
  title: string;
  label: string;
  value?: string;
  confirm: string;
  stem?: boolean;
  check?: (name: string) => string | null;
}): Promise<string | null> {
  return new Promise((resolve) => {
    const dialog = el("dialog", "alert");
    let answer: string | null = null;
    const title = el("h2", "alert-title", options.title);
    title.id = `prompt-${Date.now().toString(36)}`;
    dialog.setAttribute("aria-labelledby", title.id);
    const input = el("input", "alert-input");
    input.type = "text";
    input.value = options.value ?? "";
    input.setAttribute("aria-label", options.label);
    input.placeholder = options.label;
    input.autocapitalize = "sentences";
    input.autocomplete = "off";
    input.spellcheck = false;
    input.enterKeyHint = "done";
    const problem = el("p", "alert-problem");
    problem.setAttribute("role", "alert");
    const ok = button("alert-button is-main", options.confirm, () => form.requestSubmit());
    const form = el(
      "form",
      "alert-form",
      title,
      input,
      problem,
      el("div", "alert-buttons", button("alert-button", "Cancelar", () => dialog.close()), ok),
    );
    form.method = "dialog";
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const name = input.value.trim();
      const wrong = options.check?.(name) ?? null;
      if (wrong) {
        problem.textContent = wrong;
        return;
      }
      answer = name;
      dialog.close();
    });
    input.addEventListener("input", () => {
      problem.textContent = "";
    });
    dialog.append(form);
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(answer);
    });
    document.body.append(dialog);
    dialog.showModal();
    input.focus();
    const dot = options.stem ? input.value.lastIndexOf(".") : -1;
    input.setSelectionRange(0, dot > 0 ? dot : input.value.length);
  });
}

// ---------- Avisos ----------

let toastTimer = 0;

interface ToastAction {
  label: string;
  run: () => void;
}

/** El último que había que leer (`stays`), y dónde está puesto. */
let standing: { node: HTMLElement; text: string; action?: ToastAction } | null = null;

/** Un aviso corto encima de la barra de pestañas; se va solo (`stays`: tarda
 * más, hay que leerlo). Uno a la vez: el nuevo sustituye al anterior. Con
 * `joins`, si el que está puesto hay que leerlo, se dice detrás del nuevo. */
export function toast(text: string, options: { error?: boolean; action?: ToastAction; stays?: boolean; joins?: boolean } = {}) {
  const kept = options.joins && standing?.node.isConnected ? standing : null;
  document.querySelector(".toast")?.remove();
  window.clearTimeout(toastTimer);
  const node = el("div", options.error ? "toast is-error" : "toast", el("span", "toast-text", kept ? `${text}. ${kept.text}` : text));
  node.setAttribute("role", options.error ? "alert" : "status");
  const close = () => node.remove();
  const action = options.action ?? kept?.action;
  standing = kept ? { ...kept, node } : options.stays ? { node, text, action } : null;
  if (action) {
    const { label, run } = action;
    node.append(
      button("toast-action", label, () => {
        close();
        run();
      }),
    );
  }
  node.addEventListener("click", (event) => event.target === node.firstChild && close());
  // Dentro de la hoja abierta, si hay una que se queda: lo de fuera va debajo.
  const host = [...document.querySelectorAll<HTMLDialogElement>("dialog[open]:not(.is-closing)")].at(-1) ?? document.body;
  host.append(node);
  toastTimer = window.setTimeout(close, options.error || action || options.stays || kept ? 7000 : 3500);
}

/** Dice que algo no ha salido: en un aviso, o en una hoja si hay más que leer
 * de lo que dura uno. `title`: qué no se ha podido hacer. */
export function sayError(reason: unknown, title = "No se ha podido") {
  if (wasCancelled(String(reason))) return;
  const text = explain(reason);
  if (!isLong(text)) return toast(text, { error: true });
  document.querySelector(".toast")?.remove();
  const sheet = openSheet({ title, done: "Entendido" });
  sheet.content.append(el("p", "sheet-text", text));
}

/** Lo mismo de algo que no se ha pedido (poner al día lo que se ve): si no
 * hay conexión o la sesión ha caducado, ya lo dice el aviso de abajo. */
export function sayQuietly(reason: unknown) {
  const text = String(reason);
  if (!isOffline(text) && !needsLogin(text)) toast(explain(text), { error: true });
}

/** Copia `text` y lo dice. */
export async function copyText(text: string, done = "Copiado") {
  try {
    await navigator.clipboard.writeText(text);
    toast(done);
  } catch {
    // Sin permiso para el portapapeles: que se pueda copiar a mano.
    const sheet = openSheet({ title: "Copia el enlace" });
    const field = el("textarea", "copy-field");
    field.value = text;
    field.readOnly = true;
    field.rows = 3;
    sheet.content.append(field);
    field.focus();
    field.select();
  }
}

/** La hoja de compartir de iOS con `url`; sin ella, se copia. */
export async function shareLink(url: string, title: string) {
  if (typeof navigator.share === "function") {
    try {
      await navigator.share({ title, url });
      return;
    } catch (error) {
      // La cerró sin elegir: nada que decir.
      if ((error as DOMException)?.name === "AbortError") return;
    }
  }
  await copyText(url, "Enlace copiado");
}
