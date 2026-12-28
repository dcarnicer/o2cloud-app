// How fast the uploads go while small files come and go, two at a time
// (main.ts's `laneTotals`), apart from the page so it can be tested (`npm
// run test:web`).

/** How far back it looks. */
const WINDOW_MS = 10_000;
/** With less than this to look at, it says nothing yet. */
const LEAST_MS = 1_500;

/** What the uploads have sent lately, all of them together. A small file is
 * up before it has a speed of its own, and O2 takes about a second to answer
 * for each: added up row by row, the speed and the time left would come and
 * go with every file. */
export class LaneRate {
  /** The bytes each running upload has sent, as last told, and when. */
  private sent = new Map<string, { bytes: number; at: number }>();
  private steps: { at: number; bytes: number }[] = [];
  /** When what `steps` has began to be sent. */
  private since = 0;
  /** When an upload last ended. */
  private ended = -Infinity;

  /** The upload `id` has sent `bytes` in all. The first time says where it
   * starts from (one that resumes doesn't send again what is there); back
   * to less, it is being tried again. */
  note(id: string, bytes: number, now: number) {
    this.forget(now);
    const before = this.sent.get(id);
    this.sent.set(id, { bytes, at: now });
    if (!before || bytes <= before.bytes) return;
    if (!this.steps.length) this.since = before.at;
    this.steps.push({ at: now, bytes: bytes - before.bytes });
  }

  /** The upload `id` is over, with `bytes` sent in all. */
  end(id: string, bytes: number, now: number) {
    if (!this.sent.has(id)) return;
    this.note(id, bytes, now);
    this.sent.delete(id);
    this.ended = now;
  }

  /** Bytes per second. 0 when no upload has ended lately: the speed of each
   * one says it better then. */
  rate(now: number): number {
    this.forget(now);
    const from = Math.max(this.since, now - WINDOW_MS);
    if (this.ended < now - WINDOW_MS || now - from < LEAST_MS) return 0;
    return this.steps.reduce((sum, step) => sum + step.bytes, 0) / ((now - from) / 1000);
  }

  /** Nothing goes up any more (a pause). */
  clear() {
    this.sent.clear();
    this.steps = [];
    this.ended = -Infinity;
  }

  private forget(now: number) {
    this.steps = this.steps.filter((step) => step.at > now - WINDOW_MS);
  }
}
