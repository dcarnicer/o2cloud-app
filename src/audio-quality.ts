// What a song's headers say, formatted for the player and tested with
// `npm run test:web`. The backend reads the headers (`audio_meta.rs`);
// nothing here guesses from the file extension.

export interface TrackQuality {
  format: string | null;
  codec: string | null;
  bits: number | null;
  sample_rate: number | null;
  bitrate_kbps: number | null;
  channels: number | null;
  lossless: boolean | null;
}

function optionalString(value: unknown): string | null {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function optionalPositive(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) && value > 0 ? value : null;
}

/** Read the backend's answer defensively: anything missing is `null`, never
 * filled in from the extension. */
export function parseTrackQuality(raw: unknown): TrackQuality | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const value = raw as Record<string, unknown>;
  const quality: TrackQuality = {
    format: optionalString(value.format),
    codec: optionalString(value.codec),
    bits: optionalPositive(value.bits),
    sample_rate: optionalPositive(value.sample_rate),
    bitrate_kbps: optionalPositive(value.bitrate_kbps),
    channels: optionalPositive(value.channels),
    lossless: typeof value.lossless === "boolean" ? value.lossless : null,
  };
  if (Object.values(quality).every((field) => field === null)) return null;
  return quality;
}

/** 44100 → «44,1 kHz»; 48000 → «48 kHz»; 22050 → «22,05 kHz». */
export function formatSampleRate(hz: number | null): string | null {
  if (hz == null || !Number.isFinite(hz) || hz <= 0) return null;
  const kHz = hz / 1000;
  const fixed = kHz.toFixed(2).replace(/0+$/, "").replace(/\.$/, "");
  return `${fixed.replace(".", ",")} kHz`;
}

function bitDepthText(quality: TrackQuality): string {
  if (quality.bits != null) return `${quality.bits} bits`;
  if (quality.lossless === false) return "sin bits (con pérdida)";
  return "profundidad desconocida";
}

/** The visible line in the player: format, codec, bit depth, sampling rate
 * and bitrate, each shown (or honestly marked unknown). */
export function qualitySummary(quality: TrackQuality | null): string {
  if (!quality) return "Calidad no disponible";
  const parts: string[] = [];
  if (quality.format) {
    parts.push(quality.codec && quality.codec.toLowerCase() !== quality.format.toLowerCase()
      ? `${quality.format} · ${quality.codec}`
      : quality.format);
  } else if (quality.codec) {
    parts.push(`formato desconocido · ${quality.codec}`);
  } else {
    parts.push("formato desconocido");
  }
  const rate = formatSampleRate(quality.sample_rate);
  parts.push(rate ?? "frecuencia desconocida");
  if (quality.bits != null) parts.push(`${quality.bits} bits`);
  else if (quality.lossless === false) parts.push("sin bits");
  else parts.push("profundidad desconocida");
  parts.push(quality.bitrate_kbps != null ? `${quality.bitrate_kbps} kbps` : "tasa de bits desconocida");
  return parts.join(" · ");
}

/** The same, worded for a screen reader and the `title` tooltip. */
export function qualityLabel(quality: TrackQuality | null): string {
  if (!quality) return "Calidad del archivo no disponible";
  const rate = formatSampleRate(quality.sample_rate);
  return [
    `Formato: ${quality.format ?? "desconocido"}`,
    `códec: ${quality.codec ?? "desconocido"}`,
    `profundidad: ${bitDepthText(quality)}`,
    `frecuencia de muestreo: ${rate ?? "desconocida"}`,
    `tasa de bits: ${quality.bitrate_kbps != null ? `${quality.bitrate_kbps} kbps` : "desconocida"}`,
  ].join("; ");
}

// ---------- In few words: a tag beside a song ----------

/** What a listener calls the sound's format: «MP3», «AAC», «ALAC»… */
export function codecName(quality: TrackQuality): string | null {
  const codec = quality.codec ?? "";
  if (codec.includes("AAC")) return "AAC";
  if (codec === "MP3" || codec.includes("Layer III")) return "MP3";
  if (quality.format === "WAV") return "WAV";
  return codec || (quality.format === "MP4/M4A" ? "M4A" : quality.format);
}

/** «16/44,1 kHz», as records are sold; what is known of it. */
function resolution(quality: TrackQuality): string {
  const rate = formatSampleRate(quality.sample_rate);
  if (quality.bits == null) return rate ?? "";
  return rate ? `${quality.bits}/${rate}` : `${quality.bits} bits`;
}

/** The tag of a song in a list: «MP3 320», «ALAC», «ALAC 24/96» over a CD's
 * quality. Null when nothing is known. */
export function qualityShort(quality: TrackQuality | null): string | null {
  const name = quality && codecName(quality);
  if (!name) return null;
  if (!quality.lossless) return quality.bitrate_kbps != null ? `${name} ${quality.bitrate_kbps}` : name;
  const { bits, sample_rate: rate } = quality;
  if (bits == null || rate == null || (bits <= 16 && rate <= 48_000)) return name;
  return `${name} ${bits}/${formatSampleRate(rate)!.replace(" kHz", "")}`;
}

/** The tags of the song playing, one for each thing known. */
export function qualityTags(quality: TrackQuality | null): string[] {
  if (!quality) return [];
  return [
    codecName(quality),
    quality.lossless ? "Sin pérdida" : null,
    resolution(quality),
    quality.bitrate_kbps != null ? `${quality.bitrate_kbps} kbps` : null,
  ].filter((tag): tag is string => !!tag);
}

/** An album's tags: what all its songs have in common, and from how much to
 * how much their bitrate goes where it isn't the same. */
export function albumTags(songs: (TrackQuality | null)[]): string[] {
  const known = songs.filter((quality): quality is TrackQuality => quality != null && codecName(quality) != null);
  if (!known.length) return [];
  const same = <T>(values: T[]) => (new Set(values).size === 1 ? values[0] : null);
  const names = [...new Set(known.map((quality) => codecName(quality)!))];
  const lossless = known.every((quality) => quality.lossless);
  const rates = known.map((quality) => quality.bitrate_kbps).filter((rate): rate is number => rate != null);
  const [low, high] = [Math.min(...rates), Math.max(...rates)];
  return [
    names.join(" y "),
    lossless ? "Sin pérdida" : null,
    same(known.map(resolution)),
    // A lossless song's goes by its music, not by its quality.
    lossless || rates.length < known.length ? null : low === high ? `${low} kbps` : `${low}–${high} kbps`,
  ].filter((tag): tag is string => !!tag);
}
