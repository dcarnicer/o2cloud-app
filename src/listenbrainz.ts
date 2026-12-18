// What Cúmulo sends to ListenBrainz while a song plays, apart from the page
// so it can be tested (`npm run test:web`): which track data goes, when a
// listen is due and the «Escuchando ahora» / listen state of one play.
//
// ListenBrainz's guideline: a listen is submitted once the user has heard
// half the track or 4 minutes, whichever is lower. With an unknown length
// (no duration from the audio nor the tags) the listen is due at 4 minutes:
// that is enough whatever the real length, so the guideline still holds;
// a song of unknown length that ends earlier is not submitted. There is no
// minimum length.

/** A listen is due after half the song or this many seconds. */
export const LISTEN_AFTER_SECONDS = 4 * 60;

/** Track fields as `listenbrainz.rs`'s `TrackInfo` takes them. */
export interface ListenTrack {
  artist: string;
  track: string;
  album?: string;
  track_number?: number;
  duration?: number;
}

/** The player's song fields this module reads (main.ts's `Track`). */
export interface TrackFields {
  name: string;
  title: string | null;
  artist: string | null;
  album: string | null;
  track: number | null;
  duration: number | null;
}

export interface ListenPlayState {
  /** `playToken`: each play (or restart) of a song has its own. */
  token: number;
  announced: boolean;
  submitted: boolean;
  /** When this play really started (Unix seconds), once it has. */
  startedAt: number | null;
}

function clean(value: string | null | undefined): string {
  return (value ?? "").trim();
}

/** ListenBrainz needs an artist and a title. The title is the tag or, as in
 * the player, the file name without its extension; missing optional tags are
 * left out rather than sent blank. `null` when there is no artist or title
 * to submit. */
export function listenTrack(source: TrackFields, audioDuration?: number | null): ListenTrack | null {
  const artist = clean(source.artist);
  const title = clean(source.title) || clean(source.name).replace(/\.[^.]+$/, "").trim();
  if (!artist || !title) return null;
  const info: ListenTrack = { artist, track: title };
  const album = clean(source.album);
  if (album) info.album = album;
  if (source.track != null && Number.isInteger(source.track) && source.track > 0) {
    info.track_number = source.track;
  }
  const duration =
    audioDuration != null && Number.isFinite(audioDuration) && audioDuration > 0
      ? audioDuration
      : source.duration;
  if (duration != null && Number.isFinite(duration) && duration > 0) {
    info.duration = Math.round(duration);
  }
  return info;
}

/** Seconds of playback after which the listen is due: half the song or 4
 * minutes, whichever is lower; 4 minutes when the length is unknown. */
export function listenThreshold(duration: number | null | undefined): number {
  if (duration == null || !Number.isFinite(duration) || duration <= 0) return LISTEN_AFTER_SECONDS;
  return Math.min(duration / 2, LISTEN_AFTER_SECONDS);
}

/** Whether `elapsed` seconds into a song of `duration` seconds is enough to
 * submit the listen. */
export function listenDue(elapsed: number, duration: number | null | undefined): boolean {
  if (!Number.isFinite(elapsed) || elapsed < 0) return false;
  return elapsed >= listenThreshold(duration);
}

/** A song starts playing (loaded, restarted, or the next one): nothing sent
 * for this play yet. */
export function listenStart(token: number): ListenPlayState {
  return { token, announced: false, submitted: false, startedAt: null };
}

/** «Escuchando ahora» is due once per play, when it actually starts playing
 * (at `now`, Unix seconds, which is kept as the play's start); pausing and
 * resuming doesn't send it again. `null` if not due. */
export function listenNowPlaying(
  state: ListenPlayState | null,
  token: number,
  now: number,
): ListenPlayState | null {
  if (!state || state.token !== token || state.announced) return null;
  return { ...state, announced: true, startedAt: state.startedAt ?? now };
}

/** The listen is due once per play, when the song passes the threshold;
 * seeking or resuming later doesn't submit it twice. `null` if not due. */
export function listenSubmit(
  state: ListenPlayState | null,
  token: number,
  elapsed: number,
  duration: number | null | undefined,
): ListenPlayState | null {
  if (!state || state.token !== token || state.submitted) return null;
  if (!listenDue(elapsed, duration)) return null;
  return { ...state, submitted: true };
}

/** ListenBrainz's `listened_at`: when the play started (Unix seconds); if it
 * never said so, `elapsed` seconds before `now`. */
export function listenedAt(state: ListenPlayState, elapsed: number, now: number): number {
  if (state.startedAt != null) return state.startedAt;
  const back = Number.isFinite(elapsed) && elapsed > 0 ? elapsed : 0;
  return Math.round(now - back);
}
