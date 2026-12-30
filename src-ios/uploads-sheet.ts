// La hoja «Subidas»: lo que sube, lo que espera, lo que no ha podido y lo ya
// subido, con lo que se puede hacer con cada cosa. Solo se cambia lo que
// cambia: con miles en la cola, ni se pintan todas ni se repinta la hoja.

import { cleanupNotices } from "../src/cleanup.ts";
import { plural } from "../src/counts.ts";
import { allowLogin, logIn } from "./backend.ts";
import { backupIsOn } from "./backup.ts";
import { KIND_ICONS } from "./browse.ts";
import { button, el, icon, iconButton } from "./dom.ts";
import { kindOf } from "./files.ts";
import { ANDROID, PHONE } from "./phone.ts";
import { uploadFiles, uploadPhotos } from "./pick.ts";
import { isAuto, jobLine, mixCount, mixOf, mixText, refused, removalWarning, runningLine, type Job, type State } from "./queue.ts";
import { actionSheet, confirmSheet, openSheet, sayError, toast } from "./sheets.ts";
import { message } from "./shell.ts";
import {
  answerConflicts,
  beyondNow,
  clearUploaded,
  onUploads,
  pauseUploads,
  removeUploads,
  resumeUploads,
  retryUploads,
  setMobileData,
  uploadsNow,
  watchUploads,
  type News,
} from "./uploads.ts";

/** Escribe `text` solo si es otro: lo que no cambia no se vuelve a medir. */
function put(node: HTMLElement, text: string) {
  if (node.textContent !== text) node.textContent = text;
}

/** Hace `work` y, si no sale, dice qué no se ha podido hacer. */
const doing = (work: Promise<unknown>, problem: string) => void work.catch((error) => sayError(error, problem));

// ---------- Una fila ----------

interface Row {
  node: HTMLElement;
  draw(job: Job): void;
}

type RowKind = "conflicts" | "failed" | "running" | "waiting" | "done";

function makeRow(kind: RowKind, first: Job): Row {
  let job = first;
  const detail = el("span", "up-detail");
  const text = el("div", "up-text", el("span", "up-name", job.name), detail);
  const row = el("div", "up-row", el("span", "row-icon", icon(KIND_ICONS[kindOf(job.name)], "lg")), text);
  const fill = el("span", "");
  const meter = el("span", "meter", fill);
  if (kind === "running") text.append(meter);
  if (kind === "conflicts") {
    text.append(
      el(
        "div",
        "up-answers",
        button("up-answer", `Omitir ${job.name}`, () => answer([job], false), "Omitir"),
        button("up-answer is-main", `Sobrescribir ${job.name}`, () => answer([job], true), "Sobrescribir"),
      ),
    );
    row.setAttribute("role", "group");
    row.setAttribute("aria-label", job.name);
  }
  const retry = iconButton("rotate-cw", `Reintentar ${job.name}`, () => doing(retryUploads([job.id]), "No se ha reintentado"), "up-button");
  if (kind === "failed") row.append(retry);
  if (kind === "failed" || kind === "running" || kind === "waiting") {
    row.append(iconButton("x", `${kind === "running" ? "Cancelar" : "Quitar"} ${job.name}`, () => void remove(job), "up-button"));
  }
  if (kind === "done") row.append(el("span", "up-check", icon("check", "md")));
  return {
    node: row,
    draw(now) {
      job = now;
      retry.hidden = refused(job);
      if (kind !== "running") return put(detail, jobLine(job));
      const { text: line, part } = runningLine(job, uploadsNow().running);
      put(detail, line);
      meter.classList.toggle("is-waiting", part == null);
      fill.style.width = `${(part ?? 0) * 100}%`;
    },
  };
}

const answer = (jobs: Job[], overwrite: boolean) =>
  doing(answerConflicts(jobs, overwrite), overwrite ? "No se ha sobrescrito" : "No se ha podido quitar");

/** Quita una. Si se corta a medias, se pregunta antes. */
async function remove(job: Job) {
  const warning = removalWarning(job);
  if (warning) {
    const running = job.state === "running";
    const sure = await confirmSheet({
      title: running ? `¿Dejar de subir «${job.name}»?` : `¿Quitar «${job.name}»?`,
      message: warning,
      confirm: running ? "Dejar de subir" : "Quitar",
      danger: true,
    });
    if (!sure) return;
  }
  try {
    const cleanup = await removeUploads([job]);
    if (isAuto(job) && !job.partials?.length) return void toast("No se subirá sola. Si la quieres en O2 Cloud, elígela en «Subir fotos»");
    // Solo si había partes a medias hay algo que contar de ellas.
    if (!job.partials?.length) return;
    const [notice] = cleanupNotices(cleanup, { here: "O2 Cloud" }, job.name);
    if (notice) toast(notice.message, { stays: true });
  } catch (error) {
    sayError(error, "No se ha quitado");
  }
}

// ---------- Una parte de la hoja ----------

/** Las que se pintan de entrada, y las que se añaden al llegar abajo. */
const FIRST = 40;
const MORE = 100;

/** Las de una clase, con su rótulo y lo que se puede hacer con todas. */
function part(kind: RowKind, title: string, sheet: HTMLElement, all?: { label: (jobs: Job[]) => string; run: (jobs: Job[]) => void }) {
  const rows = new Map<string, Row>();
  const list = el("div", "group up-list");
  const heading = el("h3", "sheet-heading");
  const every = button("up-all", "", () => all?.run(jobs));
  const more = button("more-button", "Ver más", () => grow());
  const root = el("section", "up-part", el("div", "up-part-head", heading, all ? every : null), list, more);
  let jobs: Job[] = [];
  let limit = FIRST;
  const grow = () => {
    if (jobs.length <= limit) return;
    limit += MORE;
    draw(jobs);
  };
  const observer = new IntersectionObserver((entries) => entries.some((entry) => entry.isIntersecting) && grow(), { root: sheet, rootMargin: "600px" });

  function draw(now: Job[]) {
    jobs = now;
    root.hidden = !jobs.length;
    put(heading, jobs.length > 1 ? `${title} · ${jobs.length.toLocaleString("es-ES")}` : title);
    const label = all?.label(jobs) ?? "";
    put(every, label);
    every.hidden = !label;
    const shown = jobs.slice(0, limit);
    const keep = new Set(shown.map((job) => job.id));
    for (const [id, row] of rows) {
      if (keep.has(id)) continue;
      // Con el foco en ella, a su rótulo: si no, VoiceOver se va al principio.
      if (row.node.contains(document.activeElement)) (sheet as HTMLDialogElement).focus({ preventScroll: true });
      row.node.remove();
      rows.delete(id);
    }
    let next = list.firstChild;
    for (const job of shown) {
      let row = rows.get(job.id);
      if (!row) {
        row = makeRow(kind, job);
        rows.set(job.id, row);
      }
      row.draw(job);
      if (row.node === next) next = next.nextSibling;
      else list.insertBefore(row.node, next);
    }
    const rest = jobs.length > limit;
    if (rest === more.hidden) {
      more.hidden = !rest;
      if (rest) observer.observe(more);
      else observer.disconnect();
    }
  }
  more.hidden = true;
  return { root, draw };
}

// ---------- La hoja ----------

/** Lo que se ofrece según cómo esté la cola, además de pausar. */
const OFFERS: Partial<Record<State, { label: string; run: () => Promise<unknown>; problem: string }>> = {
  user: { label: "Seguir", run: resumeUploads, problem: "No se ha podido seguir" },
  unreadable: { label: "Seguir", run: resumeUploads, problem: "No se ha podido seguir" },
  wifi: { label: "Subir ahora con datos móviles", run: () => setMobileData(true, true), problem: "No se ha podido seguir" },
  session: {
    label: "Entrar",
    run: () => {
      allowLogin();
      // Al entrar, la cola sigue sola. Si se cierra sin entrar, se queda como está.
      return logIn().catch(() => {});
    },
    problem: "No se ha podido entrar",
  },
};

export function openUploads() {
  const sheet = openSheet({
    title: "Subidas",
    tall: true,
    onClose: () => {
      stop();
      watchUploads(false);
    },
  });
  watchUploads(true);
  const dialog = sheet.root;

  const title = el("strong", "up-title");
  const detail = el("p", "up-detail");
  const fill = el("span", "");
  const meter = el("span", "meter", fill);
  const pause = iconButton("pause", "Pausar las subidas", () => doing(pauseUploads(), "No se ha podido pausar"), "up-pause");
  const offer = button("secondary", "", () => {
    const chosen = OFFERS[state];
    if (chosen) doing(chosen.run(), chosen.problem);
  });
  const card = el("section", "up-card", el("div", "up-card-text", title, detail), pause, meter, offer);
  let state: State = "none";

  const parts = {
    conflicts: part("conflicts", "Ya hay otra versión en O2 Cloud", dialog, {
      label: (jobs) => (jobs.length > 1 ? "Todos…" : ""),
      run: (jobs) =>
        actionSheet({
          title: `${plural(jobs.length, "archivo tiene", "archivos tienen")} otra versión`,
          message: "Al sobrescribir, la versión de O2 Cloud va a la papelera.",
          actions: [
            { label: "Sobrescribir todos", icon: "cloud-upload", run: () => answer(jobs, true) },
            { label: "Omitir todos", icon: "x", run: () => answer(jobs, false) },
          ],
        }),
    }),
    failed: part("failed", "No se han subido", dialog, {
      label: (jobs) => (jobs.filter((job) => !refused(job)).length > 1 ? "Reintentar todo" : ""),
      run: (jobs) => doing(retryUploads(jobs.filter((job) => !refused(job)).map((job) => job.id)), "No se han reintentado"),
    }),
    running: part("running", "Ahora", dialog),
    // Las de la copia automática no se quitan de golpe: entrarían las
    // siguientes. Se para en Ajustes.
    waiting: part("waiting", "En espera", dialog, {
      label: (jobs) => (jobs.filter((job) => !isAuto(job)).length > 1 ? "Quitar todo" : ""),
      run: async (all) => {
        const jobs = all.filter((job) => !isAuto(job));
        const sure = await confirmSheet({
          title: `¿Quitar ${mixText(mixOf(jobs))} de la cola?`,
          message: `Se quedan sin subir. En tu ${PHONE} no se borra nada.`,
          confirm: "Quitar todo",
          danger: true,
        });
        if (sure) doing(removeUploads(jobs), "No se han quitado");
      },
    }),
    done: part("done", "Ya en O2 Cloud", dialog, {
      label: () => "Limpiar",
      run: () => doing(clearUploaded(), "No se han quitado"),
    }),
  };
  const empty = message(
    "cloud-upload",
    "Nada por subir",
    `Elige fotos o archivos de tu ${PHONE}. Las fotos van a Cámara, con las que ya sincroniza el móvil.`,
    el("div", "up-start", button("primary", "Subir fotos", () => void uploadPhotos()), button("secondary", "Subir archivos", () => void uploadFiles())),
  );
  const rest = el("p", "note");
  const behind = el(
    "p",
    "note",
    ANDROID
      ? "Puedes salir de Cúmulo: siguen solas, y un aviso dice cómo van."
      : "Puedes salir de Cúmulo: siguen mientras iOS las deje y, si las para, siguen solas cuando vuelvas.",
  );
  sheet.content.append(card, parts.running.root, parts.conflicts.root, parts.failed.root, parts.waiting.root, rest, parts.done.root, behind, empty);

  function draw(news: News) {
    const now = uploadsNow();
    state = now.state;
    card.hidden = state === "none";
    put(title, now.words.title);
    put(detail, now.words.detail);
    detail.hidden = !now.words.detail;
    fill.style.width = `${(now.part ?? 0) * 100}%`;
    // Sin nada subido aún, una barra vacía no dice nada.
    meter.hidden = !now.part && state !== "running";
    pause.hidden = !["running", "starting", "wifi", "offline", "background"].includes(state);
    const chosen = OFFERS[state];
    offer.hidden = !chosen;
    if (chosen) put(offer, chosen.label);
    behind.hidden = state === "none";
    parts.running.draw(now.parts.running);
    if (news === "progress") return;
    parts.conflicts.draw(now.parts.conflicts);
    parts.failed.draw(now.parts.failed);
    parts.waiting.draw(now.parts.waiting);
    parts.done.draw(now.parts.done);
    const more = { ...beyondNow(), files: 0 };
    rest.hidden = !(backupIsOn() && now.parts.waiting.some(isAuto));
    put(rest, `${mixCount(more) ? `Detrás van ${mixText(more)} más de la copia automática. ` : ""}La copia automática se para en Ajustes.`);
    empty.hidden = Object.values(now.parts).some((list) => list.length > 0);
  }
  const stop = onUploads(draw);
  draw("queue");
}
