// What the player sends to Last.fm and when (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  SCROBBLE_AFTER_SECONDS,
  SCROBBLE_MIN_SECONDS,
  lastfmNowPlaying,
  lastfmScrobble,
  lastfmStart,
  lastfmTrack,
  scrobbleDue,
  scrobbleThreshold,
} from "../../src/lastfm.ts";

// ---------- Track data ----------

const fields = {
  name: "azotea.mp3",
  title: "Azotea",
  artist: "Banda Sintética",
  album: "Luces de ciudad",
  track: 4,
  duration: 215.4,
};

test("a song with tags sends artist, title, album, number and duration", () => {
  assert.deepEqual(lastfmTrack(fields), {
    artist: "Banda Sintética",
    track: "Azotea",
    album: "Luces de ciudad",
    track_number: 4,
    duration: 215,
  });
});

test("without a title tag the file name (without extension) is the title", () => {
  const track = lastfmTrack({ ...fields, title: null, name: "Mi canción (en directo).flac" });
  assert.equal(track?.track, "Mi canción (en directo)");
});

test("blank optional tags are left out and the audio duration wins", () => {
  const track = lastfmTrack(
    { ...fields, album: "   ", track: null, duration: null },
    301.6,
  );
  assert.deepEqual(track, { artist: "Banda Sintética", track: "Azotea", duration: 302 });
  // Without an audio duration the tag's is used; zero and blank are dropped.
  assert.equal(lastfmTrack({ ...fields, duration: 0 }, null)?.duration, undefined);
  assert.equal(lastfmTrack({ ...fields, duration: null }, null)?.duration, undefined);
  assert.equal(lastfmTrack({ ...fields, duration: 215.4 }, null)?.duration, 215);
});

test("a song without artist can't be scrobbled", () => {
  assert.equal(lastfmTrack({ ...fields, artist: null }), null);
  assert.equal(lastfmTrack({ ...fields, artist: "   " }), null);
  // A blank title with no usable file name is not scrobbled either.
  assert.equal(lastfmTrack({ ...fields, title: " ", name: "  " }), null);
});

// ---------- When to scrobble ----------

test("tracks of 30 seconds or less are never scrobbled", () => {
  assert.equal(SCROBBLE_MIN_SECONDS, 30);
  assert.equal(scrobbleThreshold(30), null);
  assert.equal(scrobbleThreshold(12), null);
  assert.equal(scrobbleThreshold(null), null);
  assert.equal(scrobbleThreshold(Number.NaN), null);
  assert.equal(scrobbleDue(60, 30), false);
});

test("over 30 seconds the threshold is half the song or four minutes", () => {
  assert.equal(SCROBBLE_AFTER_SECONDS, 240);
  assert.equal(scrobbleThreshold(31), 15.5);
  assert.equal(scrobbleThreshold(200), 100);
  assert.equal(scrobbleThreshold(480), 240);
  assert.equal(scrobbleThreshold(600), 240);
  assert.equal(scrobbleDue(99.9, 200), false);
  assert.equal(scrobbleDue(100, 200), true);
  assert.equal(scrobbleDue(239.9, 600), false);
  assert.equal(scrobbleDue(240, 600), true);
  assert.equal(scrobbleDue(-1, 200), false);
  assert.equal(scrobbleDue(Number.NaN, 200), false);
});

// ---------- One play: «Escuchando ahora» and the scrobble ----------

test("now playing is sent once at start and not again after a pause", () => {
  const token = 7;
  let state = lastfmStart(token);
  const announced = lastfmNowPlaying(state, token);
  assert.ok(announced);
  state = announced;
  assert.equal(state.announced, true);
  // Playing again after pause/resume, or another event of the same token.
  assert.equal(lastfmNowPlaying(state, token), null);
  // A new song (another token) hasn't announced yet.
  assert.equal(lastfmNowPlaying(state, token + 1), null);
  assert.equal(lastfmNowPlaying(null, token), null);
});

test("the scrobble is sent once when the threshold is crossed", () => {
  const token = 3;
  let state = lastfmStart(token);
  assert.equal(lastfmScrobble(state, token, 10, 200), null);
  const scrobbled = lastfmScrobble(state, token, 100, 200);
  assert.ok(scrobbled);
  state = scrobbled;
  assert.equal(state.scrobbled, true);
  // Time goes on, or the seek bar moves: never twice in the same play.
  assert.equal(lastfmScrobble(state, token, 150, 200), null);
  assert.equal(lastfmScrobble(state, token, 199, 200), null);
  // Another play of the same song (repeat, previous/next) is a new token.
  assert.equal(lastfmScrobble(state, token + 1, 150, 200), null);
  const replay = lastfmStart(token + 1);
  assert.ok(lastfmScrobble(replay, token + 1, 100, 200));
});

test("a short or unknown-length song is not scrobbled, even at its end", () => {
  const token = 1;
  const state = lastfmStart(token);
  assert.equal(lastfmScrobble(state, token, 30, 30), null);
  assert.equal(lastfmScrobble(state, token, 12, 12), null);
  assert.equal(lastfmScrobble(state, token, 300, null), null);
  assert.equal(lastfmScrobble(null, token, 300, 600), null);
});

test("announcing now playing and scrobbling are independent", () => {
  const token = 9;
  let state = lastfmStart(token);
  // Scrobble due without a play event (shouldn't happen, but it doesn't
  // depend on now playing).
  state = lastfmScrobble(state, token, 300, 600) ?? state;
  assert.equal(state.scrobbled, true);
  const announced = lastfmNowPlaying(state, token);
  assert.ok(announced);
  assert.equal(announced.announced, true);
  assert.equal(announced.scrobbled, true);
});
