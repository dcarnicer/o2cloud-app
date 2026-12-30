// Cómo se cuentan la calidad de una canción y lo que el backend no pudo leer
// (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  albumTags,
  formatSampleRate,
  parseTrackQuality,
  qualityLabel,
  qualityShort,
  qualitySummary,
  qualityTags,
  type TrackQuality,
} from "../../src/audio-quality.ts";

test("the backend's quality is read defensively, keeping unknown fields unknown", () => {
  const lossless = parseTrackQuality({
    format: "FLAC",
    codec: "FLAC",
    bits: 16,
    sample_rate: 44100,
    bitrate_kbps: 850,
    channels: 2,
    lossless: true,
  });
  assert.deepEqual(lossless, {
    format: "FLAC",
    codec: "FLAC",
    bits: 16,
    sample_rate: 44100,
    bitrate_kbps: 850,
    channels: 2,
    lossless: true,
  });
  assert.equal(parseTrackQuality(null), null);
  assert.equal(parseTrackQuality("mp3"), null);
  assert.equal(parseTrackQuality({ bits: 0, sample_rate: -1 }), null);
  const unknown = parseTrackQuality({ format: "Ogg", codec: "Vorbis", bits: null, sample_rate: 44100 });
  assert.equal(unknown?.bits, null);
  assert.equal(unknown?.bitrate_kbps, null);
  assert.equal(unknown?.lossless, null);
});

test("sampling rates use Spanish decimal commas and drop useless zeros", () => {
  assert.equal(formatSampleRate(44100), "44,1 kHz");
  assert.equal(formatSampleRate(48000), "48 kHz");
  assert.equal(formatSampleRate(22050), "22,05 kHz");
  assert.equal(formatSampleRate(null), null);
  assert.equal(formatSampleRate(0), null);
});

test("the summary shows format, codec, depth, rate and bitrate, with lossy and unknown said honestly", () => {
  assert.equal(
    qualitySummary({
      format: "MP3",
      codec: "MPEG-1 Layer III",
      bits: null,
      sample_rate: 44100,
      bitrate_kbps: 320,
      channels: 2,
      lossless: false,
    }),
    "MP3 · MPEG-1 Layer III · 44,1 kHz · sin bits · 320 kbps",
  );
  assert.equal(
    qualitySummary({
      format: "FLAC",
      codec: "FLAC",
      bits: 24,
      sample_rate: 96000,
      bitrate_kbps: 2300,
      channels: 2,
      lossless: true,
    }),
    "FLAC · 96 kHz · 24 bits · 2300 kbps",
  );
  assert.equal(
    qualitySummary({
      format: "Ogg",
      codec: "Vorbis",
      bits: null,
      sample_rate: 44100,
      bitrate_kbps: null,
      channels: 2,
      lossless: false,
    }),
    "Ogg · Vorbis · 44,1 kHz · sin bits · tasa de bits desconocida",
  );
  assert.equal(qualitySummary(null), "Calidad no disponible");
  assert.match(qualityLabel(null), /no disponible/);
  assert.match(
    qualityLabel({
      format: "MP3",
      codec: "MPEG-1 Layer III",
      bits: null,
      sample_rate: 44100,
      bitrate_kbps: 320,
      channels: 2,
      lossless: false,
    }),
    /Formato: MP3; códec: MPEG-1 Layer III; profundidad: sin bits \(con pérdida\); frecuencia de muestreo: 44,1 kHz; tasa de bits: 320 kbps/,
  );
});

const sound = (fields: Partial<TrackQuality>): TrackQuality => ({
  format: null, codec: null, bits: null, sample_rate: null, bitrate_kbps: null, channels: 2, lossless: null, ...fields,
});
const mp3 = (kbps: number) => sound({ format: "MP3", codec: "MPEG-1 Layer III", sample_rate: 44100, bitrate_kbps: kbps, lossless: false });
const alac = (bits: number, rate: number, kbps = 900) =>
  sound({ format: "MP4/M4A", codec: "ALAC", bits, sample_rate: rate, bitrate_kbps: kbps, lossless: true });

test("a song's tag in a list: its format, and how much of it", () => {
  assert.equal(qualityShort(mp3(320)), "MP3 320");
  assert.equal(qualityShort(sound({ format: "MP4/M4A", codec: "AAC LC", bitrate_kbps: 256, lossless: false })), "AAC 256");
  assert.equal(qualityShort(sound({ format: "MP4/M4A", codec: "HE-AAC v2", lossless: false })), "AAC");
  // A CD's quality goes without saying; more than that is said.
  assert.equal(qualityShort(alac(16, 44100)), "ALAC");
  assert.equal(qualityShort(alac(24, 96000)), "ALAC 24/96");
  assert.equal(qualityShort(alac(24, 44100)), "ALAC 24/44,1");
  assert.equal(qualityShort(sound({ format: "WAV", codec: "PCM", bits: 16, sample_rate: 44100, bitrate_kbps: 1411, lossless: true })), "WAV");
  assert.equal(qualityShort(sound({ format: "MP4/M4A" })), "M4A");
  assert.equal(qualityShort(sound({ sample_rate: 44100 })), null);
  assert.equal(qualityShort(null), null);
});

test("the tags of the song playing say only what is known", () => {
  assert.deepEqual(qualityTags(alac(16, 44100, 1165)), ["ALAC", "Sin pérdida", "16/44,1 kHz", "1165 kbps"]);
  assert.deepEqual(qualityTags(mp3(320)), ["MP3", "44,1 kHz", "320 kbps"]);
  assert.deepEqual(qualityTags(sound({ format: "MP3" })), ["MP3"]);
  assert.deepEqual(qualityTags(null), []);
});

test("an album's tags: what its songs have in common", () => {
  assert.deepEqual(albumTags([alac(16, 44100, 700), alac(16, 44100, 1100)]), ["ALAC", "Sin pérdida", "16/44,1 kHz"]);
  assert.deepEqual(albumTags([mp3(320), mp3(320)]), ["MP3", "44,1 kHz", "320 kbps"]);
  assert.deepEqual(albumTags([mp3(245), mp3(192), mp3(256)]), ["MP3", "44,1 kHz", "192–256 kbps"]);
  assert.deepEqual(albumTags([alac(24, 96000), mp3(320)]), ["ALAC y MP3", "320–900 kbps"]);
  // One that couldn't be read doesn't silence the rest.
  assert.deepEqual(albumTags([mp3(320), null]), ["MP3", "44,1 kHz", "320 kbps"]);
  assert.deepEqual(albumTags([null]), []);
});
