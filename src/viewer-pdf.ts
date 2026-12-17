// A PDF in the viewer: whether it is read whole, and what the viewer says of
// it, apart from the page so it can be tested (`npm run test:web`).

/** The biggest PDF read whole (the backend's `PDF_MAX`). */
export const PDF_MAX_BYTES = 64 * 1024 * 1024;

/** How long the viewer stays on a PDF before it asks for it: one it passes
 * through isn't downloaded. */
export const PDF_WAIT_MS = 400;

/** How many PDFs already read are kept while the viewer is open. */
export const PDF_KEPT = 2;

/**
 * - `read`: the whole PDF is asked for and shown by the web view.
 * - `unsupported`: this web view has no PDF reader (WebKitGTK, on Linux).
 * - `too-big`: over `PDF_MAX_BYTES`.
 */
export type PdfPlan = "read" | "unsupported" | "too-big";

/** Whether the web view shows a PDF in a frame: what it says
 * (`navigator.pdfViewerEnabled`), or, from before it did (WebKit before
 * 16.4, on macOS 11 and 12, which showed them), only Linux's has none. */
export function pdfSupported(enabled: boolean | undefined, platform: "mac" | "windows" | "linux"): boolean {
  return enabled ?? platform !== "linux";
}

export function pdfPlan(supported: boolean, size: number | null | undefined): PdfPlan {
  if (!supported) return "unsupported";
  return size != null && size > PDF_MAX_BYTES ? "too-big" : "read";
}

/** What the viewer's note says of a PDF; `reason` is why it couldn't be read. */
export function pdfNote(step: PdfPlan | "loading" | "shown" | "failed", size = 0, reason = ""): string {
  switch (step) {
    case "read":
    case "loading":
      return "La primera página del PDF. Cargando el PDF entero…";
    case "shown":
      return "El PDF entero, con el lector del sistema. Descárgalo para guardarlo.";
    case "unsupported":
      return "La primera página del PDF. Este sistema no muestra PDF dentro de la app: descárgalo para leerlo entero.";
    case "too-big":
      return `La primera página del PDF. Pesa ${Math.ceil(size / (1024 * 1024))} MB, demasiado para leerlo aquí: descárgalo para leerlo entero.`;
    case "failed":
      return `La primera página del PDF. No se ha podido leerlo entero${reason ? `: ${reason}` : ""}. Descárgalo para leerlo.`;
  }
}

/** The PDFs read, by file ID, the last `PDF_KEPT` of them. */
export class PdfsRead<T> {
  private kept = new Map<number, T>();

  get(id: number): T | undefined {
    const found = this.kept.get(id);
    if (found !== undefined) {
      // Used last.
      this.kept.delete(id);
      this.kept.set(id, found);
    }
    return found;
  }

  /** Keep `value` for `id`; what no longer fits, for `release`. */
  set(id: number, value: T, release: (value: T) => void) {
    const before = this.kept.get(id);
    if (before !== undefined && before !== value) release(before);
    this.kept.delete(id);
    this.kept.set(id, value);
    while (this.kept.size > PDF_KEPT) {
      const [oldest, old] = this.kept.entries().next().value as [number, T];
      this.kept.delete(oldest);
      release(old);
    }
  }

  /** Let them all go. */
  clear(release: (value: T) => void) {
    for (const value of this.kept.values()) release(value);
    this.kept.clear();
  }
}
