// The length of each video, which the photo grid's badges show (`media
// videos`, the whole account's, asked for as little as it can be), apart from
// the page so it can be tested (`npm run test:web`).

/** A full `media videos` is asked for at most this often… */
export const VIDEO_LENGTHS_EVERY_MS = 2 * 60_000;
/** …and after one that failed, this often. */
export const VIDEO_LENGTHS_RETRY_MS = 5 * 60_000;

/** What the backend says of a video: its length, or none. */
export interface VideoLength {
  id: number;
  duration: number | null;
}

/** What to do for the videos on show: ask the backend for what it kept
 * (`kept`: from the last time, no service involved), ask the service
 * (`ask`), or nothing (`none`). */
export type LengthStep = "kept" | "ask" | "none";

/**
 * The lengths the page knows, and which videos it has been told of: a
 * video the service gave no length for is told of too, and isn't asked for
 * again. The service is asked only when a video on show isn't among those
 * told of (one that came after the last time), once at a time and not
 * often.
 */
export class VideoLengths {
  private lengths = new Map<number, number>();
  private told = new Set<number>();
  private keptAsked = false;
  private keptPending = false;
  private busy = false;
  private askedAt: number | null = null;
  private failed = false;

  /** The length of the video `id`, if known. */
  length(id: number): number | undefined {
    return this.lengths.get(id);
  }

  /** What to do for the videos `ids`, shown at `now` (ms). */
  step(ids: Iterable<number>, now: number): LengthStep {
    if (!this.keptAsked) return "kept";
    // Before the service: what was kept may be all there is to know.
    if (this.keptPending || this.busy) return "none";
    let missing = false;
    for (const id of ids) {
      if (!this.told.has(id)) {
        missing = true;
        break;
      }
    }
    if (!missing) return "none";
    const wait = this.failed ? VIDEO_LENGTHS_RETRY_MS : VIDEO_LENGTHS_EVERY_MS;
    if (this.askedAt != null && now >= this.askedAt && now - this.askedAt < wait) return "none";
    return "ask";
  }

  /** The kept lengths are being asked for. */
  askKept() {
    this.keptAsked = true;
    this.keptPending = true;
  }

  /** They came, or there were none. */
  keptAnswered() {
    this.keptPending = false;
  }

  /** The service is being asked, at `now`. */
  ask(now: number) {
    this.busy = true;
    this.askedAt = now;
  }

  /** The service answered. */
  answered() {
    this.busy = false;
    this.failed = false;
  }

  /** It could not be asked: later, not on every redraw. */
  fail() {
    this.busy = false;
    this.failed = true;
  }

  /** Take what the backend says; whether a length is new. */
  add(videos: VideoLength[]): boolean {
    let fresh = false;
    for (const { id, duration } of videos) {
      this.told.add(id);
      if (duration != null && duration > 0 && this.lengths.get(id) !== duration) {
        this.lengths.set(id, duration);
        fresh = true;
      }
    }
    return fresh;
  }
}
