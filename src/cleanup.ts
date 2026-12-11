// What the window says of the parts an upload had sent, once its job is out
// of the queue (`npm run test:web`).

/** What taking uploads out of the queue did with the parts they had sent
 * (the backend's `Cleanup`). */
export interface Cleanup {
  trashed: number;
  /** Uploads whose parts stay: another job of the queue carries on from
   * them, or they are in another service's account than the session's. */
  kept: number;
  /** That service, when so: only a session there can take them to its trash. */
  kept_in?: "o2" | "movistar";
  /** Uploads whose parts couldn't go to the trash now (no session, no
   * network, the service failing): the queue keeps them, and tries again. */
  pending?: number;
  /** Why some parts stay although they could go: a folder has their ID,
   * and the CLI would take (or took) the folder instead. */
  left?: string[];
}

export interface CleanupNotice {
  message: string;
  type: "info" | "success";
  timeout?: number;
}

/** The notices for `cleanup`, of the file `name` if it was one's. `here` is
 * how the session's service is called, `keptIn` the one of `kept_in`.
 * Parts that are still there are never said to be gone: «No quedaban
 * partes» only when the folder was listed and had none to take. */
export function cleanupNotices(
  cleanup: Cleanup,
  where: { here: string; keptIn?: string },
  name?: string,
): CleanupNotice[] {
  const of = name ? ` de «${name}»` : "";
  const notices: CleanupNotice[] = [];
  if (cleanup.pending) {
    notices.push({
      message: `Las partes ya subidas${of} siguen en ${where.here}: ahora no se han podido llevar a la papelera. Irán solas cuando haya sesión.`,
      type: "info",
      timeout: 10000,
    });
  }
  if (cleanup.kept_in && !cleanup.trashed) {
    // Its own service's name: not rewritten for the session's.
    notices.push({
      message: `Las partes ya subidas${of} se quedan por ahora en ${where.keptIn}: irán solas a su papelera cuando haya una sesión de ${where.keptIn}.`,
      type: "info",
      timeout: 10000,
    });
  } else if (cleanup.kept && !cleanup.trashed) {
    notices.push({
      message: `Las partes ya subidas${of} se quedan en ${where.here}: otra subida de la cola sigue desde ellas.`,
      type: "info",
      timeout: 8000,
    });
  } else if (cleanup.trashed) {
    notices.push({
      message: `${cleanup.trashed} parte${cleanup.trashed === 1 ? "" : "s"}${of} en la papelera de ${where.here}.`,
      type: "success",
    });
  } else if (name && !cleanup.pending && !cleanup.left?.length) {
    notices.push({ message: `No quedaban partes${of} que llevar a la papelera.`, type: "info" });
  }
  return notices;
}
