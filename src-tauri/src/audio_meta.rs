//! Audio quality read from a song's own headers.
//!
//! The page can't `fetch()` O2's signed links (the CSP only lets them reach
//! `<audio>` and `<img>`), so the backend asks for the first and last bytes
//! with HTTP `Range` requests and parses the container headers itself:
//! MP3 (with ID3v2 tags and Xing/Info VBR headers), FLAC, Ogg (Vorbis and
//! Opus), MP4/M4A (AAC, ALAC, AC-3, Opus), WAV and raw ADTS AAC. Nothing is
//! inferred from the file extension: when a header can't be read or a
//! container isn't one of those, the fields stay `None`.

use serde::{Deserialize, Serialize};

/// The first piece asked for: enough for every header here, and little: the
/// iPhone's lists read one for each song that comes into view.
const HEAD_BYTES: usize = 32 * 1024;
const MP3_AFTER_TAG_BYTES: usize = 8 * 1024;
const OGG_TAIL_BYTES: usize = 64 * 1024;
/// The start of a `moov` atom, where the sound's own headers are nearly
/// always; the rest is its tables, and an embedded cover.
const MOOV_HEAD_BYTES: usize = 64 * 1024;
const MOOV_MAX_BYTES: usize = 8 * 1024 * 1024;

/// What a song's headers say. Every field is optional: `None` means the
/// file didn't say (or couldn't be read), never a guess from its extension.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TrackQuality {
    /// Container: «MP3», «FLAC», «Ogg», «MP4/M4A», «WAV», «AAC».
    pub format: Option<String>,
    /// Codec: «MPEG-1 Layer III», «FLAC», «Vorbis», «Opus», «AAC LC»…
    pub codec: Option<String>,
    /// PCM bit depth. `None` for lossy codecs (MP3, AAC, Vorbis, Opus…).
    pub bits: Option<u32>,
    /// Sampling rate in Hz.
    pub sample_rate: Option<u32>,
    /// Average or nominal bitrate in kbps.
    pub bitrate_kbps: Option<u32>,
    pub channels: Option<u32>,
    /// `Some(true)` for lossless codecs, `Some(false)` for lossy ones,
    /// `None` when the codec wasn't read.
    pub lossless: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Mp3,
    Flac,
    Ogg,
    Mp4,
    Wav,
    Adts,
}

fn detect(head: &[u8]) -> Option<Kind> {
    if head.is_empty() {
        return None;
    }
    // An ID3v2 tag can precede MP3, AAC or (rarely) FLAC.
    let after_id3 = {
        let tag = id3v2_len(head);
        if tag > 0 && tag < head.len() {
            &head[tag..]
        } else {
            head
        }
    };
    if head.starts_with(b"fLaC") || after_id3.starts_with(b"fLaC") {
        return Some(Kind::Flac);
    }
    if head.starts_with(b"OggS") {
        return Some(Kind::Ogg);
    }
    if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WAVE" {
        return Some(Kind::Wav);
    }
    if head.len() >= 8 {
        let fourcc = &head[4..8];
        if fourcc == b"ftyp"
            || fourcc == b"moov"
            || fourcc == b"mdat"
            || fourcc == b"free"
            || fourcc == b"wide"
        {
            return Some(Kind::Mp4);
        }
    }
    if find_mp3_frame(after_id3).is_some() {
        return Some(Kind::Mp3);
    }
    if find_adts_frame(after_id3).is_some() {
        return Some(Kind::Adts);
    }
    // MP3 without a tag: the first frame may start after a few zero bytes.
    if find_mp3_frame(after_id3).is_some() {
        return Some(Kind::Mp3);
    }
    if find_adts_frame(after_id3).is_some() {
        return Some(Kind::Adts);
    }
    None
}

/// Length in bytes of an ID3v2 tag at the start of `bytes` (0 if none, or
/// if the header is incomplete or its size is not a valid syncsafe number).
pub(crate) fn id3v2_len(bytes: &[u8]) -> usize {
    if bytes.len() < 10 || &bytes[..3] != b"ID3" {
        return 0;
    }
    let size = ((bytes[6] as usize & 0x7F) << 21)
        | ((bytes[7] as usize & 0x7F) << 14)
        | ((bytes[8] as usize & 0x7F) << 7)
        | (bytes[9] as usize & 0x7F);
    let footer = if bytes[5] & 0x10 != 0 { 10 } else { 0 };
    10 + size + footer
}

// ---------- Small readers ----------

fn be16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn be32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn be64(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(o..o + 8)?.try_into().ok()?))
}
fn le16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn le32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn le64(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?))
}

fn average_kbps(total_bytes: Option<u64>, seconds: Option<f64>) -> Option<u32> {
    let total = total_bytes? as f64;
    let secs = seconds.filter(|s| s.is_finite() && *s > 0.0)?;
    let kbps = (total * 8.0 / secs / 1000.0).round();
    (kbps.is_finite() && kbps > 0.0 && kbps < 100_000.0).then_some(kbps as u32)
}

// ---------- MP3 ----------

const MP3_BITRATES_V1_L1: [u16; 16] = [
    0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448, 0,
];
const MP3_BITRATES_V1_L2: [u16; 16] = [
    0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 0,
];
const MP3_BITRATES_V1_L3: [u16; 16] = [
    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
];
const MP3_BITRATES_V2_L1: [u16; 16] = [
    0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256, 0,
];
const MP3_BITRATES_V2_L23: [u16; 16] = [
    0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
];

#[derive(Debug, Clone, Copy)]
struct Mp3Header {
    frame_len: usize,
    version: u8, // 3 MPEG-1, 2 MPEG-2, 0 MPEG-2.5
    layer: u8,   // 1, 2, 3
    bitrate_kbps: u16,
    sample_rate: u32,
    channels: u32,
    samples_per_frame: u32,
    side_info: usize,
}

fn mp3_header(bytes: &[u8], pos: usize) -> Option<Mp3Header> {
    if pos + 4 > bytes.len() || bytes[pos] != 0xFF {
        return None;
    }
    let b1 = bytes[pos + 1];
    let b2 = bytes[pos + 2];
    let b3 = bytes[pos + 3];
    if b1 & 0xE0 != 0xE0 {
        return None;
    }
    let version = (b1 >> 3) & 0x3;
    let layer_bits = (b1 >> 1) & 0x3;
    if version == 1 || layer_bits == 0 {
        return None;
    }
    let layer = match layer_bits {
        3 => 1,
        2 => 2,
        _ => 3,
    };
    let br_idx = ((b2 >> 4) & 0xF) as usize;
    let sr_idx = ((b2 >> 2) & 0x3) as usize;
    if br_idx == 0 || br_idx == 15 || sr_idx == 3 {
        return None;
    }
    let bitrate_kbps = if version == 3 {
        match layer {
            1 => MP3_BITRATES_V1_L1[br_idx],
            2 => MP3_BITRATES_V1_L2[br_idx],
            _ => MP3_BITRATES_V1_L3[br_idx],
        }
    } else {
        match layer {
            1 => MP3_BITRATES_V2_L1[br_idx],
            _ => MP3_BITRATES_V2_L23[br_idx],
        }
    };
    if bitrate_kbps == 0 {
        return None;
    }
    let sample_rate = match version {
        3 => [44100u32, 48000, 32000][sr_idx],
        2 => [22050, 24000, 16000][sr_idx],
        _ => [11025, 12000, 8000][sr_idx],
    };
    let padding = ((b2 >> 1) & 1) as usize;
    let channels = if ((b3 >> 6) & 0x3) == 3 { 1 } else { 2 };
    let samples_per_frame = match layer {
        1 => 384,
        2 => 1152,
        _ => {
            if version == 3 {
                1152
            } else {
                576
            }
        }
    };
    let frame_len = match layer {
        1 => ((12 * bitrate_kbps as usize * 1000 / sample_rate as usize) + padding) * 4,
        2 => 144 * bitrate_kbps as usize * 1000 / sample_rate as usize + padding,
        _ => {
            let factor = if version == 3 { 144 } else { 72 };
            factor * bitrate_kbps as usize * 1000 / sample_rate as usize + padding
        }
    };
    let side_info = if layer == 3 {
        match (version == 3, channels == 1) {
            (true, true) => 17,
            (true, false) => 32,
            (false, true) => 9,
            (false, false) => 17,
        }
    } else {
        0
    };
    if frame_len < 4 {
        return None;
    }
    Some(Mp3Header {
        frame_len,
        version,
        layer,
        bitrate_kbps,
        sample_rate,
        channels,
        samples_per_frame,
        side_info,
    })
}

fn find_mp3_frame(bytes: &[u8]) -> Option<(usize, Mp3Header)> {
    // The frame has to be followed by another plausible frame (or the end of
    // the probe), so a stray 0xFFE in a tag doesn't win.
    let limit = bytes.len().min(64 * 1024);
    let mut pos = 0;
    while pos + 4 <= limit {
        if let Some(header) = mp3_header(bytes, pos) {
            let next = pos + header.frame_len;
            if next + 4 > bytes.len() || mp3_header(bytes, next).is_some() {
                return Some((pos, header));
            }
        }
        pos += 1;
    }
    None
}

/// MP3: MPEG audio frame header (and Xing/Info VBR header when present).
pub fn parse_mp3(bytes: &[u8]) -> TrackQuality {
    let tag = id3v2_len(bytes);
    if tag > 0 && tag >= bytes.len() {
        return TrackQuality {
            format: Some("MP3".into()),
            ..Default::default()
        };
    }
    let body = &bytes[tag.min(bytes.len())..];
    let Some((pos, header)) = find_mp3_frame(body) else {
        return TrackQuality {
            format: Some("MP3".into()),
            ..Default::default()
        };
    };
    let version_name = match header.version {
        3 => "MPEG-1",
        2 => "MPEG-2",
        _ => "MPEG-2.5",
    };
    let layer_name = match header.layer {
        1 => "I",
        2 => "II",
        _ => "III",
    };
    let mut bitrate_kbps = Some(header.bitrate_kbps as u32);
    // Xing/Info header, inside the first Layer III frame after its side info.
    if header.layer == 3 {
        let at = pos + 4 + header.side_info;
        if body
            .get(at..at + 4)
            .is_some_and(|magic| magic == b"Xing" || magic == b"Info")
        {
            if let Some(flags) = be32(body, at + 4) {
                let mut cursor = at + 8;
                let frames = if flags & 1 != 0 {
                    let value = be32(body, cursor);
                    cursor += 4;
                    value
                } else {
                    None
                };
                let bytes_in_file = if flags & 2 != 0 {
                    let value = be32(body, cursor);
                    cursor += 4;
                    value
                } else {
                    None
                };
                let _ = cursor;
                if let (Some(frames), Some(file_bytes)) = (frames, bytes_in_file) {
                    if frames > 0 && file_bytes > 0 {
                        let seconds = frames as f64 * header.samples_per_frame as f64
                            / header.sample_rate as f64;
                        bitrate_kbps =
                            average_kbps(Some(file_bytes as u64), Some(seconds)).or(bitrate_kbps);
                    }
                }
            }
        }
    }
    TrackQuality {
        format: Some("MP3".into()),
        codec: Some(format!("{version_name} Layer {layer_name}")),
        bits: None,
        sample_rate: Some(header.sample_rate),
        bitrate_kbps,
        channels: Some(header.channels),
        lossless: Some(false),
    }
}

// ---------- FLAC ----------

/// FLAC: STREAMINFO (sample rate, channels, bit depth and total samples).
pub fn parse_flac(bytes: &[u8], total_bytes: Option<u64>) -> TrackQuality {
    let tag = id3v2_len(bytes);
    let body = if tag > 0 && tag < bytes.len() {
        &bytes[tag..]
    } else {
        bytes
    };
    if !body.starts_with(b"fLaC") {
        return TrackQuality::default();
    }
    let mut pos = 4usize;
    while pos + 4 <= body.len() {
        let header = body[pos];
        let block_type = header & 0x7F;
        let last = header & 0x80 != 0;
        let len = ((body[pos + 1] as usize) << 16)
            | ((body[pos + 2] as usize) << 8)
            | body[pos + 3] as usize;
        let data_start = pos + 4;
        if data_start + len > body.len() {
            break;
        }
        if block_type == 0 && len >= 34 {
            let data = &body[data_start..data_start + 34];
            // Min/max block (4), min/max frame (6) = 10 bytes, then the
            // 64-bit packed field: rate (20), channels-1 (3), bps-1 (5),
            // total samples (36).
            let sample_rate =
                ((data[10] as u32) << 12) | ((data[11] as u32) << 4) | ((data[12] as u32) >> 4);
            let channels = (((data[12] >> 1) & 0x07) as u32) + 1;
            let bits = ((((data[12] & 0x01) as u32) << 4) | ((data[13] as u32) >> 4)) + 1;
            let total_samples = (((data[13] & 0x0F) as u64) << 32)
                | ((data[14] as u64) << 24)
                | ((data[15] as u64) << 16)
                | ((data[16] as u64) << 8)
                | data[17] as u64;
            let seconds = (sample_rate > 0 && total_samples > 0)
                .then(|| total_samples as f64 / sample_rate as f64);
            return TrackQuality {
                format: Some("FLAC".into()),
                codec: Some("FLAC".into()),
                bits: Some(bits),
                sample_rate: (sample_rate > 0).then_some(sample_rate),
                bitrate_kbps: average_kbps(total_bytes, seconds),
                channels: Some(channels),
                lossless: Some(true),
            };
        }
        pos = data_start + len;
        if last {
            break;
        }
    }
    TrackQuality {
        format: Some("FLAC".into()),
        codec: Some("FLAC".into()),
        lossless: Some(true),
        ..Default::default()
    }
}

// ---------- Ogg (Vorbis, Opus) ----------

fn ogg_first_payload(bytes: &[u8]) -> Option<&[u8]> {
    let start = if bytes.starts_with(b"OggS") {
        0
    } else {
        let tag = id3v2_len(bytes);
        if tag > 0 && bytes.get(tag..tag + 4) == Some(b"OggS") {
            tag
        } else {
            return None;
        }
    };
    let page = bytes.get(start..)?;
    if page.len() < 27 {
        return None;
    }
    let segments = page[26] as usize;
    let payload_start = 27 + segments;
    if payload_start >= page.len() {
        return None;
    }
    Some(&page[payload_start..])
}

fn last_ogg_granule(tail: &[u8]) -> Option<u64> {
    if tail.len() < 14 {
        return None;
    }
    // The last complete page's granule: search from the end for "OggS" and
    // take the first one with a valid (non -1) granule.
    let mut pos = tail.len().saturating_sub(4);
    loop {
        if &tail[pos..pos + 4] == b"OggS" && pos + 14 <= tail.len() {
            if let Some(granule) = le64(tail, pos + 6) {
                if granule != u64::MAX {
                    return Some(granule);
                }
            }
        }
        if pos == 0 {
            break;
        }
        pos -= 1;
    }
    None
}

/// Ogg: Vorbis or Opus identification header, and the last page's granule
/// (for the average bitrate when the header gives no nominal one).
pub fn parse_ogg(
    head: &[u8],
    tail: &[u8],
    total_bytes: Option<u64>,
    duration_hint: Option<f64>,
) -> TrackQuality {
    let Some(payload) = ogg_first_payload(head) else {
        return TrackQuality::default();
    };
    if payload.len() >= 30 && &payload[..7] == b"\x01vorbis" {
        let channels = payload[11] as u32;
        let sample_rate = le32(payload, 12).unwrap_or(0);
        let nominal = le32(payload, 20).unwrap_or(0) as i32;
        let seconds = last_ogg_granule(tail)
            .filter(|_| sample_rate > 0)
            .map(|g| g as f64 / sample_rate as f64)
            .or(duration_hint);
        let bitrate = if nominal > 0 {
            Some((nominal as u32) / 1000)
        } else {
            average_kbps(total_bytes, seconds)
        };
        return TrackQuality {
            format: Some("Ogg".into()),
            codec: Some("Vorbis".into()),
            bits: None,
            sample_rate: (sample_rate > 0).then_some(sample_rate),
            bitrate_kbps: bitrate,
            channels: (channels > 0).then_some(channels),
            lossless: Some(false),
        };
    }
    if payload.len() >= 19 && &payload[..8] == b"OpusHead" {
        let channels = payload[9] as u32;
        // Opus always decodes at 48 kHz; the input rate in the header is
        // only the rate it was encoded from.
        let rate = 48_000u32;
        let seconds = last_ogg_granule(tail)
            .map(|g| g as f64 / rate as f64)
            .or(duration_hint);
        return TrackQuality {
            format: Some("Ogg".into()),
            codec: Some("Opus".into()),
            bits: None,
            sample_rate: Some(rate),
            bitrate_kbps: average_kbps(total_bytes, seconds),
            channels: (channels > 0).then_some(channels),
            lossless: Some(false),
        };
    }
    TrackQuality {
        format: Some("Ogg".into()),
        ..Default::default()
    }
}

// ---------- WAV ----------

/// WAV: `fmt ` chunk (PCM, IEEE float, or WAVE_FORMAT_EXTENSIBLE).
pub fn parse_wav(bytes: &[u8]) -> TrackQuality {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return TrackQuality::default();
    }
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = le32(bytes, pos + 4).unwrap_or(0) as usize;
        let data_start = pos + 8;
        if id == b"fmt " && data_start + 16 <= bytes.len() {
            let mut format_tag = le16(bytes, data_start).unwrap_or(0);
            let channels = le16(bytes, data_start + 2).unwrap_or(0) as u32;
            let sample_rate = le32(bytes, data_start + 4).unwrap_or(0);
            let byte_rate = le32(bytes, data_start + 8).unwrap_or(0);
            let bits = le16(bytes, data_start + 14).unwrap_or(0) as u32;
            if format_tag == 0xFFFE && size >= 40 && data_start + 40 <= bytes.len() {
                format_tag = le16(bytes, data_start + 24).unwrap_or(format_tag);
            }
            let (codec, lossless) = match format_tag {
                1 => ("PCM", Some(true)),
                3 => ("IEEE float", Some(true)),
                2 => ("ADPCM", Some(false)),
                0x55 => ("MP3", Some(false)),
                _ => ("Desconocido", None),
            };
            let kbps = if byte_rate > 0 {
                Some(((byte_rate as u64 * 8) / 1000) as u32)
            } else if sample_rate > 0 && channels > 0 && bits > 0 {
                Some((sample_rate * channels * bits) / 1000)
            } else {
                None
            };
            return TrackQuality {
                format: Some("WAV".into()),
                codec: Some(codec.into()),
                bits: (bits > 0).then_some(bits),
                sample_rate: (sample_rate > 0).then_some(sample_rate),
                bitrate_kbps: kbps,
                channels: (channels > 0).then_some(channels),
                lossless,
            };
        }
        let advance = 8 + size + (size & 1);
        if advance == 0 {
            break;
        }
        pos += advance;
    }
    TrackQuality {
        format: Some("WAV".into()),
        ..Default::default()
    }
}

// ---------- ADTS AAC ----------

const AAC_RATES: [u32; 13] = [
    96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
];

fn adts_header(bytes: &[u8], pos: usize) -> Option<(u32, u32, Option<u32>)> {
    if pos + 7 > bytes.len() || bytes[pos] != 0xFF || bytes[pos + 1] & 0xF6 != 0xF0 {
        return None;
    }
    let b2 = bytes[pos + 2];
    let b3 = bytes[pos + 3];
    let profile = (b2 >> 6) & 0x3;
    let sf_idx = ((b2 >> 2) & 0xF) as usize;
    let sample_rate = if sf_idx == 15 {
        0
    } else {
        *AAC_RATES.get(sf_idx)?
    };
    let channel_cfg = (((b2 & 0x1) << 2) | ((b3 >> 6) & 0x3)) as u32;
    let channels = match channel_cfg {
        1 => Some(1),
        2 => Some(2),
        3 => Some(3),
        4 => Some(4),
        5 => Some(5),
        6 => Some(6),
        7 => Some(8),
        _ => None,
    };
    Some(((profile + 1) as u32, sample_rate, channels))
}

fn find_adts_frame(bytes: &[u8]) -> Option<(usize, u32, u32, Option<u32>)> {
    let limit = bytes.len().min(64 * 1024);
    let mut pos = 0;
    while pos + 7 <= limit {
        if let Some((profile, rate, channels)) = adts_header(bytes, pos) {
            return Some((pos, profile, rate, channels));
        }
        pos += 1;
    }
    None
}

/// Raw ADTS AAC: profile, sampling rate and channels from the first frame.
pub fn parse_adts(
    bytes: &[u8],
    total_bytes: Option<u64>,
    duration_hint: Option<f64>,
) -> TrackQuality {
    let tag = id3v2_len(bytes);
    let body = if tag > 0 && tag < bytes.len() {
        &bytes[tag..]
    } else {
        bytes
    };
    let Some((_, profile, rate, channels)) = find_adts_frame(body) else {
        return TrackQuality {
            format: Some("AAC".into()),
            ..Default::default()
        };
    };
    let codec = match profile {
        1 => "AAC Main",
        2 => "AAC LC",
        3 => "AAC SSR",
        _ => "AAC LTP",
    };
    TrackQuality {
        format: Some("AAC".into()),
        codec: Some(codec.into()),
        bits: None,
        sample_rate: (rate > 0).then_some(rate),
        bitrate_kbps: average_kbps(total_bytes, duration_hint),
        channels,
        lossless: Some(false),
    }
}

// ---------- MP4 / M4A ----------

fn box_header(buf: &[u8], pos: usize) -> Option<(u64, [u8; 4], usize)> {
    if pos + 8 > buf.len() {
        return None;
    }
    let size32 = be32(buf, pos)? as u64;
    let typ: [u8; 4] = buf.get(pos + 4..pos + 8)?.try_into().ok()?;
    if size32 == 1 {
        let size = be64(buf, pos + 8)?;
        if size < 16 {
            return None;
        }
        Some((size, typ, 16))
    } else if size32 == 0 {
        Some(((buf.len() - pos) as u64, typ, 8))
    } else if size32 < 8 {
        None
    } else {
        Some((size32, typ, 8))
    }
}

/// The payload of the first `typ` box of `buf`: what there is of it, where
/// `buf` is only the start of a file.
fn find_box<'a>(buf: &'a [u8], typ: &[u8; 4]) -> Option<&'a [u8]> {
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        let (size, kind, header) = box_header(buf, pos)?;
        let end = pos.checked_add(usize::try_from(size).ok()?)?;
        if &kind == typ {
            return buf.get(pos + header..end.min(buf.len()));
        }
        pos = end;
    }
    None
}

struct MoovInfo {
    duration: Option<f64>,
    channels: Option<u32>,
    sample_rate: Option<u32>,
    bits: Option<u32>,
    codec: Option<String>,
    bitrate_kbps: Option<u32>,
    lossless: Option<bool>,
}

fn mvhd_duration(moov: &[u8]) -> Option<f64> {
    let mvhd = find_box(moov, b"mvhd")?;
    let version = *mvhd.first()?;
    let (timescale, duration) = if version == 1 {
        (be32(mvhd, 20)? as f64, be64(mvhd, 24)? as f64)
    } else {
        (be32(mvhd, 12)? as f64, be32(mvhd, 16)? as f64)
    };
    if timescale > 0.0 && duration.is_finite() && duration > 0.0 {
        Some(duration / timescale)
    } else {
        None
    }
}

fn find_audio_sample_entry(moov: &[u8]) -> Option<&[u8]> {
    // moov › trak › mdia › minf › stbl › stsd
    let mut pos = 0usize;
    while pos + 8 <= moov.len() {
        let (size, kind, header) = box_header(moov, pos)?;
        let end = pos.checked_add(usize::try_from(size).ok()?)?;
        if &kind == b"trak" {
            // What there is of it: its tables may not have been read.
            let trak = moov.get(pos + header..end.min(moov.len()))?;
            if let Some(mdia) = find_box(trak, b"mdia") {
                // Only audio handlers (`hdlr` says `soun`).
                if let Some(hdlr) = find_box(mdia, b"hdlr") {
                    if hdlr.len() >= 12 {
                        let handler = &hdlr[8..12];
                        if handler != b"soun" {
                            pos = end;
                            continue;
                        }
                    }
                }
                if let Some(minf) = find_box(mdia, b"minf") {
                    if let Some(stbl) = find_box(minf, b"stbl") {
                        if let Some(stsd) = find_box(stbl, b"stsd") {
                            if stsd.len() >= 8 {
                                let count = be32(stsd, 4).unwrap_or(0);
                                if count > 0 {
                                    let entries = &stsd[8..];
                                    if box_header(entries, 0).is_some() {
                                        return Some(entries);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        pos = end;
    }
    None
}

fn read_esds(payload: &[u8]) -> (Option<u8>, Option<u32>, Option<Vec<u8>>) {
    fn read_len(data: &[u8], mut pos: usize) -> Option<(usize, usize)> {
        let mut len = 0usize;
        for _ in 0..4 {
            let b = *data.get(pos)?;
            pos += 1;
            len = (len << 7) | (b & 0x7F) as usize;
            if b & 0x80 == 0 {
                return Some((len, pos));
            }
        }
        None
    }
    fn walk(
        data: &[u8],
        start: usize,
        end: usize,
        out_oti: &mut Option<u8>,
        out_bitrate: &mut Option<u32>,
        out_asc: &mut Option<Vec<u8>>,
    ) {
        let mut pos = start;
        while pos < end {
            let tag = data[pos];
            let Some((len, content_start)) = read_len(data, pos + 1) else {
                break;
            };
            let content_end = content_start.saturating_add(len).min(end);
            match tag {
                0x03 => {
                    // ES_Descriptor: ES_ID (2), flags (1), optional fields.
                    if content_start + 3 <= content_end {
                        let flags = data[content_start + 2];
                        let mut nested = content_start + 3;
                        if flags & 0x80 != 0 {
                            nested += 2;
                        }
                        if flags & 0x40 != 0 {
                            if nested < content_end {
                                let url_len = data[nested] as usize;
                                nested += 1 + url_len;
                            }
                        }
                        if flags & 0x20 != 0 {
                            nested += 2;
                        }
                        if nested < content_end {
                            walk(data, nested, content_end, out_oti, out_bitrate, out_asc);
                        }
                    }
                }
                0x04 => {
                    // DecoderConfigDescriptor: objectTypeIndication,
                    // streamType, bufferSizeDB (3), maxBitrate (4),
                    // avgBitrate (4), then DecoderSpecificInfo.
                    if content_start + 13 <= content_end {
                        *out_oti = Some(data[content_start]);
                        let avg = be32(data, content_start + 9).unwrap_or(0);
                        if avg > 0 {
                            *out_bitrate = Some(avg);
                        }
                        walk(
                            data,
                            content_start + 13,
                            content_end,
                            out_oti,
                            out_bitrate,
                            out_asc,
                        );
                    }
                }
                0x05 => {
                    if content_start < content_end {
                        *out_asc = Some(data[content_start..content_end].to_vec());
                    }
                }
                _ => {}
            }
            pos = content_end;
        }
    }
    let mut oti = None;
    let mut bitrate = None;
    let mut asc = None;
    if payload.len() > 4 {
        walk(payload, 4, payload.len(), &mut oti, &mut bitrate, &mut asc);
    }
    (oti, bitrate, asc)
}

fn parse_audio_specific_config(asc: &[u8]) -> (Option<u32>, Option<u32>, Option<u32>) {
    // Returns (audioObjectType, sampleRate, channels).
    fn read_config(asc: &[u8]) -> Option<(Option<u32>, Option<u32>, Option<u32>)> {
        struct Bits<'a> {
            data: &'a [u8],
            pos: usize,
        }
        impl Bits<'_> {
            fn read(&mut self, count: usize) -> Option<u32> {
                let mut value = 0u32;
                for _ in 0..count {
                    let byte = *self.data.get(self.pos / 8)?;
                    let bit = (byte >> (7 - (self.pos % 8))) & 1;
                    value = (value << 1) | bit as u32;
                    self.pos += 1;
                }
                Some(value)
            }
        }
        let mut bits = Bits { data: asc, pos: 0 };
        let mut aot = bits.read(5)?;
        if aot == 31 {
            aot = 32 + bits.read(6)?;
        }
        let sf_index = bits.read(4)? as usize;
        let mut sample_rate = if sf_index == 15 {
            bits.read(24)?
        } else {
            *AAC_RATES.get(sf_index)?
        };
        let channel_cfg = bits.read(4)?;
        let channels = match channel_cfg {
            1 => Some(1),
            2 => Some(2),
            3 => Some(3),
            4 => Some(4),
            5 => Some(5),
            6 => Some(6),
            7 => Some(8),
            _ => None,
        };
        if aot == 5 || aot == 29 {
            // HE-AAC: the extension sampling rate is the output rate.
            if let Some(ext_idx) = bits.read(4) {
                let ext_rate = if ext_idx == 15 {
                    bits.read(24).unwrap_or(sample_rate)
                } else {
                    AAC_RATES
                        .get(ext_idx as usize)
                        .copied()
                        .unwrap_or(sample_rate)
                };
                sample_rate = ext_rate;
            }
            if let Some(core_aot) = bits.read(5) {
                // Keep the signalled AOT for the codec name, but validate the
                // core value only loosely.
                if core_aot == 0 {
                    aot = 2;
                }
            }
        }
        Some((Some(aot), Some(sample_rate), channels))
    }
    read_config(asc).unwrap_or((None, None, None))
}

fn aac_codec_name(aot: u32) -> String {
    match aot {
        1 => "AAC Main",
        2 => "AAC LC",
        3 => "AAC SSR",
        4 => "AAC LTP",
        5 => "HE-AAC",
        6 => "AAC Scalable",
        17 => "ER AAC LC",
        23 => "AAC LD",
        29 => "HE-AAC v2",
        39 => "AAC ELD",
        _ => "AAC",
    }
    .to_string()
}

fn parse_alac_config(p: &[u8]) -> (Option<u32>, Option<u32>, Option<u32>, Option<u32>) {
    // ALACSpecificConfig (24 bytes): frameLength(4), compatibleVersion(1),
    // bitDepth(1), pb(1), mb(1), kb(1), numChannels(1), maxRun(2),
    // maxFrameBytes(4), avgBitRate(4), sampleRate(4).
    if p.len() < 24 {
        return (None, None, None, None);
    }
    let bits = p[5] as u32;
    let channels = p[9] as u32;
    let avg_bitrate = be32(p, 16).unwrap_or(0);
    let sample_rate = be32(p, 20).unwrap_or(0);
    (
        (bits > 0).then_some(bits),
        (channels > 0).then_some(channels),
        (sample_rate > 0).then_some(sample_rate),
        (avg_bitrate > 0).then_some(avg_bitrate / 1000),
    )
}

fn parse_mp4_entry(entry: &[u8], info: &mut MoovInfo) {
    let Some((size, kind, header)) = box_header(entry, 0) else {
        return;
    };
    let size = usize::try_from(size)
        .unwrap_or(entry.len())
        .min(entry.len());
    let body = &entry[header.min(size)..size];
    if body.len() < 28 {
        info.codec = Some(String::from_utf8_lossy(&kind).to_string());
        return;
    }
    // AudioSampleEntry: channelcount (16), samplesize (18), samplerate
    // 16.16 fixed (24).
    let version = be16(body, 8).unwrap_or(0);
    let channels = be16(body, 16).unwrap_or(0) as u32;
    let sample_size_bits = be16(body, 18).unwrap_or(0) as u32;
    let sample_rate = be32(body, 24).unwrap_or(0) >> 16;
    let child_start = match version {
        1 => 44,
        2 => 64,
        _ => 28,
    };
    if channels > 0 {
        info.channels = Some(channels);
    }
    if sample_rate > 0 {
        info.sample_rate = Some(sample_rate);
    }
    match &kind {
        b"mp4a" => {
            let mut found_oti = None;
            let mut avg = None;
            let mut asc = None;
            if child_start <= body.len() {
                if let Some(esds) = find_box(&body[child_start..], b"esds") {
                    let (oti, bitrate, config) = read_esds(esds);
                    found_oti = oti;
                    avg = bitrate;
                    asc = config;
                }
            }
            let mut codec = None;
            if let Some(config) = asc {
                let (aot, rate, asc_channels) = parse_audio_specific_config(&config);
                if let Some(aot) = aot {
                    codec = Some(aac_codec_name(aot));
                }
                if let Some(rate) = rate {
                    if rate > 0 {
                        info.sample_rate = Some(rate);
                    }
                }
                if asc_channels.is_some() {
                    info.channels = asc_channels;
                }
            }
            if codec.is_none() {
                codec = Some(match found_oti {
                    Some(0x67) => "AAC LC (MPEG-2)".to_string(),
                    Some(0x68) => "AAC Main (MPEG-2)".to_string(),
                    Some(0x69) => "AAC SSR (MPEG-2)".to_string(),
                    Some(0x6B) => "MP3".to_string(),
                    Some(0xA5) => "AC-3".to_string(),
                    Some(0xA6) => "E-AC-3".to_string(),
                    Some(_) => "AAC".to_string(),
                    None => "AAC".to_string(),
                });
            }
            info.codec = codec;
            if let Some(avg) = avg {
                if avg > 0 {
                    info.bitrate_kbps = Some(avg / 1000);
                }
            }
            info.lossless = Some(false);
            info.bits = None;
            // The sample entry's `samplesize` for AAC is the decoder's
            // output size, not a bit depth of the encoded stream.
            let _ = sample_size_bits;
        }
        b"alac" => {
            info.codec = Some("ALAC".into());
            info.lossless = Some(true);
            let mut bits = (sample_size_bits > 0).then_some(sample_size_bits);
            if child_start <= body.len() {
                if let Some(config) = find_box(&body[child_start..], b"alac") {
                    let raw = config.get(4..).unwrap_or(config);
                    let (cfg_bits, cfg_channels, cfg_rate, cfg_bitrate) = parse_alac_config(raw);
                    if cfg_bits.is_some() {
                        bits = cfg_bits;
                    }
                    if cfg_channels.is_some() {
                        info.channels = cfg_channels;
                    }
                    if cfg_rate.is_some() {
                        info.sample_rate = cfg_rate;
                    }
                    if cfg_bitrate.is_some() {
                        info.bitrate_kbps = cfg_bitrate;
                    }
                }
            }
            info.bits = bits;
        }
        b"ac-3" => {
            info.codec = Some("AC-3".into());
            info.lossless = Some(false);
            info.bits = None;
        }
        b"ec-3" => {
            info.codec = Some("E-AC-3".into());
            info.lossless = Some(false);
            info.bits = None;
        }
        b"Opus" => {
            info.codec = Some("Opus".into());
            info.lossless = Some(false);
            info.bits = None;
            info.sample_rate = Some(48_000);
        }
        b"fLaC" => {
            info.codec = Some("FLAC".into());
            info.lossless = Some(true);
            info.bits = (sample_size_bits > 0).then_some(sample_size_bits);
        }
        other => {
            info.codec = Some(String::from_utf8_lossy(other).to_string());
        }
    }
}

/// `moov` atom of an MP4/M4A: sample entry (codec, bit depth, channels,
/// sampling rate) plus `mvhd` duration for the average bitrate.
pub fn parse_mp4_moov(
    moov: &[u8],
    total_bytes: Option<u64>,
    duration_hint: Option<f64>,
) -> TrackQuality {
    let mut info = MoovInfo {
        duration: mvhd_duration(moov),
        channels: None,
        sample_rate: None,
        bits: None,
        codec: None,
        bitrate_kbps: None,
        lossless: None,
    };
    if let Some(entries) = find_audio_sample_entry(moov) {
        parse_mp4_entry(entries, &mut info);
    }
    let seconds = info.duration.or(duration_hint);
    let bitrate = info
        .bitrate_kbps
        .or_else(|| average_kbps(total_bytes, seconds));
    TrackQuality {
        format: Some("MP4/M4A".into()),
        codec: info.codec,
        bits: info.bits,
        sample_rate: info.sample_rate,
        bitrate_kbps: bitrate,
        channels: info.channels,
        lossless: info.lossless,
    }
}

// ---------- HTTP range probe ----------

pub(crate) struct FetchedRange {
    pub bytes: Vec<u8>,
    pub start: u64,
    total: Option<u64>,
}

fn parse_content_range(value: &str) -> (Option<u64>, Option<u64>) {
    // "bytes 0-262143/1234567" or "bytes 0-262143/*".
    let Some(rest) = value.strip_prefix("bytes ") else {
        return (None, None);
    };
    let Some((range, total)) = rest.split_once('/') else {
        return (None, None);
    };
    let start = range
        .split_once('-')
        .and_then(|(a, _)| a.trim().parse().ok());
    let total = total.trim().parse().ok();
    (start, total)
}

pub(crate) async fn fetch_range(
    client: &reqwest::Client,
    url: &str,
    start: u64,
    end: Option<u64>,
    max: usize,
) -> Result<FetchedRange, String> {
    let range = match end {
        Some(end) => format!("bytes={start}-{end}"),
        None => format!("bytes={start}-"),
    };
    let mut response = client
        .get(url)
        .header(reqwest::header::RANGE, range)
        .send()
        .await
        .map_err(|e| format!("No se pudo leer el archivo: {e}"))?;
    let status = response.status();
    if !(status.is_success() || status == reqwest::StatusCode::PARTIAL_CONTENT) {
        return Err(format!("No se pudo leer el archivo: HTTP {status}"));
    }
    let mut content_start = None;
    let mut total = None;
    if let Some(value) = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
    {
        let (parsed_start, parsed_total) = parse_content_range(value);
        content_start = parsed_start;
        total = parsed_total;
    }
    if total.is_none() && status == reqwest::StatusCode::OK {
        total = response.content_length();
    }
    let mut bytes = Vec::with_capacity(max.min(HEAD_BYTES));
    while bytes.len() < max {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let take = (max - bytes.len()).min(chunk.len());
                bytes.extend_from_slice(&chunk[..take]);
                if take < chunk.len() {
                    break;
                }
            }
            Ok(None) => break,
            Err(e) => return Err(format!("No se pudo leer el archivo: {e}")),
        }
    }
    let base_start = if status == reqwest::StatusCode::PARTIAL_CONTENT {
        content_start.unwrap_or(start)
    } else {
        0
    };
    Ok(FetchedRange {
        bytes,
        start: base_start,
        total,
    })
}

/// The payload of the file's `moov` atom, its first `limit` bytes at most.
async fn fetch_mp4_moov(
    client: &reqwest::Client,
    url: &str,
    head: &[u8],
    total: Option<u64>,
    limit: usize,
) -> Option<Vec<u8>> {
    let mut pos = 0u64;
    for _ in 0..64 {
        if total.is_some_and(|total| pos >= total) {
            return None;
        }
        let header_bytes;
        let header: &[u8] = if (pos as usize) + 16 <= head.len() {
            &head[pos as usize..]
        } else {
            let fetched = fetch_range(client, url, pos, Some(pos + 15), 16)
                .await
                .ok()?;
            if fetched.start != pos {
                return None;
            }
            header_bytes = fetched.bytes;
            &header_bytes
        };
        let (size, kind, atom_header) = box_header(header, 0)?;
        if &kind == b"moov" {
            let payload_start = pos + atom_header as u64;
            let payload_len = size.saturating_sub(atom_header as u64);
            let payload_len = payload_len.min(limit as u64);
            if payload_len == 0 {
                return None;
            }
            let fetched = fetch_range(
                client,
                url,
                payload_start,
                Some(payload_start + payload_len - 1),
                payload_len as usize,
            )
            .await
            .ok()?;
            if fetched.start != payload_start {
                return None;
            }
            return Some(fetched.bytes);
        }
        if size < 8 {
            return None;
        }
        pos = pos.checked_add(size)?;
    }
    None
}

/// Read a song's quality from its signed URL (first bytes, plus the tail or
/// the `moov` atom when the container needs them).
pub async fn fetch_quality(url: &str, duration_hint: Option<f64>) -> Result<TrackQuality, String> {
    let client = crate::media_proxy::client();
    let head = fetch_range(client, url, 0, Some((HEAD_BYTES - 1) as u64), HEAD_BYTES).await?;
    let total = head.total;
    let mut probe = head.bytes;
    let mut from_start = true;
    let mut kind = detect(&probe);
    // A big ID3v2 tag (an embedded cover, say) can push the first frame past
    // the probe: ask again from the end of the tag.
    if kind.is_none() && probe.starts_with(b"ID3") {
        let tag = id3v2_len(&probe) as u64;
        if tag + MP3_AFTER_TAG_BYTES as u64 > probe.len() as u64 {
            if let Ok(after) = fetch_range(
                client,
                url,
                tag,
                Some(tag + (MP3_AFTER_TAG_BYTES as u64) - 1),
                MP3_AFTER_TAG_BYTES,
            )
            .await
            {
                if after.start == tag {
                    if let Some(found) = detect(&after.bytes) {
                        probe = after.bytes;
                        from_start = false;
                        kind = Some(found);
                    }
                }
            }
        }
    }
    let bytes = &probe;
    let kind = match kind {
        Some(kind) => kind,
        None => return Ok(TrackQuality::default()),
    };
    match kind {
        Kind::Mp3 => {
            let tag = id3v2_len(bytes) as u64;
            // The first frame and its Xing header, whole.
            if tag > 0
                && tag + MP3_AFTER_TAG_BYTES as u64 > bytes.len() as u64
                && total.is_none_or(|total| tag < total && total > bytes.len() as u64)
            {
                if let Ok(after) = fetch_range(
                    client,
                    url,
                    tag,
                    Some(tag + (MP3_AFTER_TAG_BYTES as u64) - 1),
                    MP3_AFTER_TAG_BYTES,
                )
                .await
                {
                    if after.start == tag {
                        let quality = parse_mp3(&after.bytes);
                        if quality.format.is_some() {
                            return Ok(quality);
                        }
                    }
                }
            }
            Ok(parse_mp3(bytes))
        }
        Kind::Flac => Ok(parse_flac(bytes, total)),
        Kind::Wav => Ok(parse_wav(bytes)),
        Kind::Adts => Ok(parse_adts(bytes, total, duration_hint)),
        Kind::Ogg => {
            let mut tail = Vec::new();
            if let Some(total) = total {
                if total > bytes.len() as u64 {
                    let tail_len = (total as usize).min(OGG_TAIL_BYTES);
                    let start = total - tail_len as u64;
                    if let Ok(fetched) =
                        fetch_range(client, url, start, Some(total - 1), OGG_TAIL_BYTES).await
                    {
                        if fetched.start == start {
                            tail = fetched.bytes;
                        }
                    }
                }
            }
            Ok(parse_ogg(bytes, &tail, total, duration_hint))
        }
        Kind::Mp4 => {
            let read = |moov: &[u8]| {
                Some(parse_mp4_moov(moov, total, duration_hint)).filter(|q| q.codec.is_some())
            };
            // What the first piece has of `moov`; else its start; else all
            // of it (its sound after something long, a cover say).
            let mut quality = find_box(bytes, b"moov").and_then(read);
            if from_start {
                for limit in [MOOV_HEAD_BYTES, MOOV_MAX_BYTES] {
                    if quality.is_some() {
                        break;
                    }
                    quality = fetch_mp4_moov(client, url, bytes, total, limit)
                        .await
                        .and_then(|moov| read(&moov));
                }
            }
            Ok(quality.unwrap_or_else(|| TrackQuality {
                format: Some("MP4/M4A".into()),
                ..Default::default()
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_id3v2(bytes: &mut Vec<u8>, payload_len: usize) {
        bytes.extend_from_slice(b"ID3\x04\x00\x00");
        let size = payload_len;
        bytes.extend_from_slice(&[
            ((size >> 21) & 0x7f) as u8,
            ((size >> 14) & 0x7f) as u8,
            ((size >> 7) & 0x7f) as u8,
            (size & 0x7f) as u8,
        ]);
        bytes.extend(std::iter::repeat_n(0u8, payload_len));
    }

    fn mp3_frame(
        version: u8,
        layer_bits: u8,
        bitrate_idx: u8,
        sr_idx: u8,
        padding: u8,
        mono: bool,
    ) -> Vec<u8> {
        let b1 = 0xE0 | (version << 3) | (layer_bits << 1) | 1;
        let b2 = (bitrate_idx << 4) | (sr_idx << 2) | (padding << 1);
        let b3 = if mono { 0xC0 } else { 0x00 };
        let mut frame = vec![0xFF, b1, b2, b3];
        frame.resize(1024, 0);
        frame
    }

    #[test]
    fn mp3_cbr_with_id3_tag() {
        let mut bytes = Vec::new();
        push_id3v2(&mut bytes, 200);
        // MPEG-1 Layer III, 128 kbps (index 9), 44.1 kHz (index 0), stereo.
        let mut frame = mp3_frame(3, 1, 9, 0, 0, false);
        frame.resize(417, 0);
        bytes.extend_from_slice(&frame);
        // Second frame for the sync check (another 417 bytes).
        let mut second = mp3_frame(3, 1, 9, 0, 0, false);
        second.resize(417, 0);
        bytes.extend_from_slice(&second);
        let quality = parse_mp3(&bytes);
        assert_eq!(quality.format.as_deref(), Some("MP3"));
        assert_eq!(quality.codec.as_deref(), Some("MPEG-1 Layer III"));
        assert_eq!(quality.bits, None);
        assert_eq!(quality.sample_rate, Some(44100));
        assert_eq!(quality.bitrate_kbps, Some(128));
        assert_eq!(quality.channels, Some(2));
        assert_eq!(quality.lossless, Some(false));
    }

    #[test]
    fn mp3_with_xing_header_uses_the_average_bitrate() {
        let mut bytes = Vec::new();
        // MPEG-1 Layer III, stereo: 32 bytes of side info before Xing.
        let mut frame = mp3_frame(3, 1, 14, 0, 0, false); // 320 kbps header
        frame.resize(1044, 0);
        let side = 4 + 32;
        frame[side..side + 4].copy_from_slice(b"Xing");
        frame[side + 4..side + 8].copy_from_slice(&3u32.to_be_bytes());
        frame[side + 8..side + 12].copy_from_slice(&1000u32.to_be_bytes()); // frames
        frame[side + 12..side + 16].copy_from_slice(&1_000_000u32.to_be_bytes()); // bytes
        bytes.extend_from_slice(&frame);
        let mut second = mp3_frame(3, 1, 14, 0, 0, false);
        second.resize(1044, 0);
        bytes.extend_from_slice(&second);
        // 1000 frames * 1152 / 44100 = 26.122 s; 8 Mbps / 26.122 s ≈ 306 kbps.
        let quality = parse_mp3(&bytes);
        assert_eq!(quality.bitrate_kbps, Some(306));
        assert_eq!(quality.sample_rate, Some(44100));
    }

    #[test]
    fn flac_streaminfo() {
        let mut bytes = vec![b'f', b'L', b'a', b'C'];
        // STREAMINFO metadata block: last block, type 0, length 34.
        bytes.extend_from_slice(&[0x80, 0x00, 0x00, 0x22]);
        let mut info = vec![0u8; 34];
        // sample rate 44100, channels 2, bits 16, total samples 44100 * 10.
        let rate = 44100u32;
        let channels = 2u32;
        let bits = 16u32;
        let total_samples = 44100u64 * 10;
        info[10] = (rate >> 12) as u8;
        info[11] = (rate >> 4) as u8;
        info[12] = (((rate & 0x0F) << 4) | ((channels - 1) << 1) | (((bits - 1) >> 4) & 1)) as u8;
        info[13] = ((((bits - 1) & 0x0F) << 4) | (((total_samples >> 32) as u32) & 0x0F)) as u8;
        info[14] = (total_samples >> 24) as u8;
        info[15] = (total_samples >> 16) as u8;
        info[16] = (total_samples >> 8) as u8;
        info[17] = total_samples as u8;
        bytes.extend_from_slice(&info);
        let quality = parse_flac(&bytes, Some(100_000));
        assert_eq!(quality.format.as_deref(), Some("FLAC"));
        assert_eq!(quality.codec.as_deref(), Some("FLAC"));
        assert_eq!(quality.bits, Some(16));
        assert_eq!(quality.sample_rate, Some(44100));
        assert_eq!(quality.channels, Some(2));
        assert_eq!(quality.lossless, Some(true));
        // 100 000 bytes * 8 / 10 s / 1000 = 80 kbps.
        assert_eq!(quality.bitrate_kbps, Some(80));
    }

    fn ogg_page(payload: &[u8], granule: u64) -> Vec<u8> {
        let mut page = vec![b'O', b'g', b'g', b'S', 0, 0];
        page.extend_from_slice(&granule.to_le_bytes());
        page.extend_from_slice(&1u32.to_le_bytes()); // serial
        page.extend_from_slice(&0u32.to_le_bytes()); // sequence
        page.extend_from_slice(&0u32.to_le_bytes()); // crc
        page.push(1); // one segment
        assert!(payload.len() <= 255);
        page.push(payload.len() as u8);
        page.extend_from_slice(payload);
        page
    }

    #[test]
    fn ogg_vorbis_and_opus() {
        let mut vorbis = vec![1];
        vorbis.extend_from_slice(b"vorbis");
        vorbis.extend_from_slice(&0u32.to_le_bytes());
        vorbis.push(2); // channels
        vorbis.extend_from_slice(&44100u32.to_le_bytes());
        vorbis.extend_from_slice(&0i32.to_le_bytes());
        vorbis.extend_from_slice(&160_000i32.to_le_bytes()); // nominal
        vorbis.extend_from_slice(&0i32.to_le_bytes());
        vorbis.push(0xB8); // blocksizes
        vorbis.push(1); // framing
        let head = ogg_page(&vorbis, 0);
        let q = parse_ogg(&head, &[], Some(500_000), None);
        assert_eq!(q.format.as_deref(), Some("Ogg"));
        assert_eq!(q.codec.as_deref(), Some("Vorbis"));
        assert_eq!(q.sample_rate, Some(44100));
        assert_eq!(q.bitrate_kbps, Some(160));
        assert_eq!(q.channels, Some(2));
        assert_eq!(q.bits, None);
        assert_eq!(q.lossless, Some(false));

        let mut opus = b"OpusHead".to_vec();
        opus.push(1);
        opus.push(2);
        opus.extend_from_slice(&312u16.to_le_bytes());
        opus.extend_from_slice(&44100u32.to_le_bytes());
        opus.extend_from_slice(&0u16.to_le_bytes());
        opus.push(0);
        let head = ogg_page(&opus, 0);
        // Last page: 48 000 * 100 granule = 100 s.
        let mut tail = ogg_page(&[0u8; 10], 4_800_000);
        tail.extend_from_slice(&[0u8; 4]);
        let q = parse_ogg(&head, &tail, Some(2_000_000), None);
        assert_eq!(q.codec.as_deref(), Some("Opus"));
        assert_eq!(q.sample_rate, Some(48000));
        assert_eq!(q.channels, Some(2));
        // 2 MB * 8 / 100 s / 1000 = 160 kbps.
        assert_eq!(q.bitrate_kbps, Some(160));
        assert_eq!(q.lossless, Some(false));
    }

    #[test]
    fn wav_pcm_and_float() {
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
        bytes.extend_from_slice(&2u16.to_le_bytes()); // channels
        bytes.extend_from_slice(&48000u32.to_le_bytes());
        bytes.extend_from_slice(&(48000u32 * 2 * 3).to_le_bytes()); // byte rate
        bytes.extend_from_slice(&6u16.to_le_bytes()); // block align
        bytes.extend_from_slice(&24u16.to_le_bytes()); // bits
        let q = parse_wav(&bytes);
        assert_eq!(q.format.as_deref(), Some("WAV"));
        assert_eq!(q.codec.as_deref(), Some("PCM"));
        assert_eq!(q.bits, Some(24));
        assert_eq!(q.sample_rate, Some(48000));
        assert_eq!(q.channels, Some(2));
        assert_eq!(q.bitrate_kbps, Some(48000 * 2 * 24 / 1000));
        assert_eq!(q.lossless, Some(true));
        // Unknown data: format only, no invented fields.
        let none = parse_wav(b"RIFF\0\0\0\0WAVE");
        assert_eq!(none.format.as_deref(), Some("WAV"));
        assert_eq!(none.bits, None);
        assert_eq!(none.bitrate_kbps, None);
    }

    #[test]
    fn adts_aac_profile_and_rate() {
        // ADTS header: sync, MPEG-4, no CRC; profile 1 (LC), 44100 Hz,
        // stereo; frame length 100.
        let len: u16 = 100;
        let mut bytes = vec![
            0xFF,
            0xF1,
            0x50,
            0x80 | ((len >> 11) & 0x3) as u8,
            ((len >> 3) & 0xFF) as u8,
            (((len & 0x7) << 5) | 0x1F) as u8,
            0xFC,
        ];
        bytes.extend(std::iter::repeat_n(0u8, 93));
        let q = parse_adts(&bytes, Some(100_000), Some(10.0));
        assert_eq!(q.format.as_deref(), Some("AAC"));
        assert_eq!(q.codec.as_deref(), Some("AAC LC"));
        assert_eq!(q.sample_rate, Some(44100));
        assert_eq!(q.channels, Some(2));
        assert_eq!(q.bits, None);
        assert_eq!(q.lossless, Some(false));
        assert_eq!(q.bitrate_kbps, Some(80));
    }

    fn atom(typ: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(typ);
        out.extend_from_slice(payload);
        out
    }

    fn full_box(version: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![version, 0, 0, 0];
        out.extend_from_slice(payload);
        out
    }

    fn build_mp4_aac() -> Vec<u8> {
        // mvhd v0: creation, modification, timescale 1000, duration 10 000.
        let mut mvhd = Vec::new();
        mvhd.extend_from_slice(&0u32.to_be_bytes());
        mvhd.extend_from_slice(&0u32.to_be_bytes());
        mvhd.extend_from_slice(&1000u32.to_be_bytes());
        mvhd.extend_from_slice(&10_000u32.to_be_bytes());
        mvhd.extend_from_slice(&[0u8; 80]);
        let mvhd = atom(b"mvhd", &full_box(0, &mvhd));

        // AudioSampleEntry for mp4a: 2 channels, 16 bits, 44100 Hz.
        let mut entry = Vec::new();
        entry.extend_from_slice(&[0u8; 6]); // reserved
        entry.extend_from_slice(&1u16.to_be_bytes()); // data ref
        entry.extend_from_slice(&0u16.to_be_bytes()); // version
        entry.extend_from_slice(&0u16.to_be_bytes()); // revision
        entry.extend_from_slice(&0u32.to_be_bytes()); // vendor
        entry.extend_from_slice(&2u16.to_be_bytes()); // channels
        entry.extend_from_slice(&16u16.to_be_bytes()); // sample size
        entry.extend_from_slice(&0u16.to_be_bytes());
        entry.extend_from_slice(&0u16.to_be_bytes());
        entry.extend_from_slice(&(44100u32 << 16).to_be_bytes());
        // esds: ES_Descriptor > DecoderConfigDescriptor (oti 0x40, avg
        // 128 kbps) > DecoderSpecificInfo (AAC LC, 44100, stereo = 0x12 0x10).
        let asc = [0x12u8, 0x10];
        let dsi = [0x05u8, 0x02, asc[0], asc[1]];
        let mut dcd = vec![0x40u8, 0x15, 0, 0, 0];
        dcd.extend_from_slice(&128_000u32.to_be_bytes());
        dcd.extend_from_slice(&128_000u32.to_be_bytes());
        dcd.extend_from_slice(&dsi);
        let mut dec = vec![0x04u8, dcd.len() as u8];
        dec.extend_from_slice(&dcd);
        let mut es = vec![0u8, 1, 0];
        es.extend_from_slice(&dec);
        let mut esds_payload = vec![0u8, 0, 0, 0];
        esds_payload.push(0x03);
        esds_payload.push(es.len() as u8);
        esds_payload.extend_from_slice(&es);
        let esds = atom(b"esds", &esds_payload);
        entry.extend_from_slice(&esds);
        let entry_box = atom(b"mp4a", &entry);
        let mut stsd_payload = full_box(0, &1u32.to_be_bytes());
        stsd_payload.extend_from_slice(&entry_box);
        let stsd = atom(b"stsd", &stsd_payload);
        let stbl = atom(b"stbl", &stsd);
        let minf = atom(b"minf", &stbl);
        let hdlr = atom(
            b"hdlr",
            &full_box(
                0,
                &[
                    0, 0, 0, 0, b's', b'o', b'u', b'n', 0, 0, 0, 0, 0, 0, 0, 0, 0,
                ],
            ),
        );
        let mut mdia_body = Vec::new();
        mdia_body.extend_from_slice(&hdlr);
        mdia_body.extend_from_slice(&minf);
        let mdia = atom(b"mdia", &mdia_body);
        let trak = atom(b"trak", &mdia);
        let mut moov_body = Vec::new();
        moov_body.extend_from_slice(&mvhd);
        moov_body.extend_from_slice(&trak);
        atom(b"moov", &moov_body)
    }

    #[test]
    fn mp4_aac_esds() {
        let moov = build_mp4_aac();
        // Extract the payload of moov (parse_mp4_moov expects it).
        let moov_payload = &moov[8..];
        let q = parse_mp4_moov(moov_payload, Some(2_000_000), None);
        assert_eq!(q.format.as_deref(), Some("MP4/M4A"));
        assert_eq!(q.codec.as_deref(), Some("AAC LC"));
        assert_eq!(q.sample_rate, Some(44100));
        assert_eq!(q.channels, Some(2));
        assert_eq!(q.bits, None);
        assert_eq!(q.lossless, Some(false));
        assert_eq!(q.bitrate_kbps, Some(128));
        // Found after an ftyp.
        let ftyp = atom(b"ftyp", b"M4A \0\0\0\0M4A isom");
        let mut file = ftyp.clone();
        file.extend_from_slice(&moov);
        assert_eq!(find_box(&file, b"moov"), Some(&moov[8..]));
    }

    async fn quality_of(file: Vec<u8>) -> (TrackQuality, usize) {
        let (url, sent) = crate::media_proxy::test_server(file).await;
        let quality = fetch_quality(&url, None).await.unwrap();
        let sent = sent.lock().unwrap().iter().sum();
        (quality, sent)
    }

    #[tokio::test]
    async fn an_m4as_quality_from_a_few_pieces_of_it() {
        let ftyp = atom(b"ftyp", b"M4A \0\0\0\0M4A isom");
        let sound = atom(b"mdat", &vec![9; 3_000_000]);
        let plain = build_mp4_aac();
        // Its cover, after its sound's headers or (odd) before them.
        let with = |parts: &[&[u8]]| atom(b"moov", &parts.concat());
        let cover = atom(b"udta", &vec![7; 900_000]);
        let after = with(&[&plain[8..], &cover]);
        let before = with(&[&cover, &plain[8..]]);
        for (moov, most) in [(&plain, 70_000), (&after, 100_000), (&before, 1_100_000)] {
            for file in [
                [&ftyp[..], moov, &sound].concat(),
                [&ftyp[..], &sound, moov].concat(),
            ] {
                let (quality, sent) = quality_of(file).await;
                assert_eq!(quality.codec.as_deref(), Some("AAC LC"));
                assert_eq!(quality.bitrate_kbps, Some(128));
                assert_eq!(quality.sample_rate, Some(44100));
                assert!(sent <= most, "{sent} bytes");
            }
        }
        // No `moov` to be found.
        let (quality, _) = quality_of([ftyp, sound].concat()).await;
        assert_eq!(quality.format.as_deref(), Some("MP4/M4A"));
        assert_eq!(quality.codec, None);
    }

    /// Whatever the length of its tag, its first frame is read with its
    /// Xing header: the average bitrate, not the first frame's.
    #[tokio::test]
    async fn an_mp3s_quality_after_a_tag_of_any_length() {
        for tag in [0, 200, 24_000, HEAD_BYTES - 60, HEAD_BYTES - 12, 700_000] {
            let mut file = Vec::new();
            if tag > 0 {
                push_id3v2(&mut file, tag);
            }
            let mut first = mp3_frame(3, 1, 9, 0, 0, false);
            first.truncate(417);
            first[36..40].copy_from_slice(b"Xing");
            first[40..44].copy_from_slice(&3u32.to_be_bytes());
            first[44..48].copy_from_slice(&1000u32.to_be_bytes());
            first[48..52].copy_from_slice(&800_000u32.to_be_bytes());
            file.extend_from_slice(&first);
            for _ in 0..500 {
                let mut frame = mp3_frame(3, 1, 9, 0, 0, false);
                frame.truncate(417);
                file.extend(frame);
            }
            let (quality, sent) = quality_of(file).await;
            assert_eq!(quality.codec.as_deref(), Some("MPEG-1 Layer III"), "{tag}");
            assert_eq!(quality.bitrate_kbps, Some(245), "{tag}");
            assert!(sent <= 48 * 1024, "{sent} bytes with a tag of {tag}");
        }
    }

    #[test]
    fn mp4_alac_config() {
        // ALAC sample entry with an `alac` config box: 24-bit, 2 channels,
        // 96 kHz, avg bitrate 1 500 000.
        let mut config = vec![0u8; 24];
        config[5] = 24; // bit depth
        config[9] = 2; // channels
        config[16..20].copy_from_slice(&1_500_000u32.to_be_bytes());
        config[20..24].copy_from_slice(&96_000u32.to_be_bytes());
        let alac_box = atom(b"alac", &full_box(0, &config));
        let mut entry = Vec::new();
        entry.extend_from_slice(&[0u8; 6]);
        entry.extend_from_slice(&1u16.to_be_bytes());
        entry.extend_from_slice(&0u16.to_be_bytes());
        entry.extend_from_slice(&0u16.to_be_bytes());
        entry.extend_from_slice(&0u32.to_be_bytes());
        entry.extend_from_slice(&2u16.to_be_bytes());
        entry.extend_from_slice(&24u16.to_be_bytes());
        entry.extend_from_slice(&0u16.to_be_bytes());
        entry.extend_from_slice(&0u16.to_be_bytes());
        entry.extend_from_slice(&(96_000u32 << 16).to_be_bytes());
        entry.extend_from_slice(&alac_box);
        let entry_box = atom(b"alac", &entry);
        let mut stsd_payload = full_box(0, &1u32.to_be_bytes());
        stsd_payload.extend_from_slice(&entry_box);
        let stbl = atom(b"stbl", &atom(b"stsd", &stsd_payload));
        let minf = atom(b"minf", &stbl);
        let hdlr = atom(
            b"hdlr",
            &full_box(
                0,
                &[
                    0, 0, 0, 0, b's', b'o', b'u', b'n', 0, 0, 0, 0, 0, 0, 0, 0, 0,
                ],
            ),
        );
        let mut mdia_body = hdlr;
        mdia_body.extend_from_slice(&minf);
        let trak = atom(b"trak", &atom(b"mdia", &mdia_body));
        let moov = atom(b"moov", &trak);
        let q = parse_mp4_moov(&moov[8..], Some(1_000_000), None);
        assert_eq!(q.codec.as_deref(), Some("ALAC"));
        assert_eq!(q.bits, Some(24));
        assert_eq!(q.channels, Some(2));
        assert_eq!(q.sample_rate, Some(96000));
        assert_eq!(q.lossless, Some(true));
        assert_eq!(q.bitrate_kbps, Some(1500));
    }

    #[test]
    fn content_range_and_unknown_headers() {
        assert_eq!(
            parse_content_range("bytes 0-262143/1234567"),
            (Some(0), Some(1234567))
        );
        assert_eq!(parse_content_range("bytes 100-199/*"), (Some(100), None));
        assert_eq!(parse_content_range("otro"), (None, None));
        let unknown = parse_mp3(b"not audio at all, just text");
        assert_eq!(unknown.format.as_deref(), Some("MP3"));
        assert_eq!(unknown.sample_rate, None);
        assert_eq!(unknown.codec, None);
        assert_eq!(detect(b"texto cualquiera"), None);
        assert!(parse_flac(b"nope", None).format.is_none());
    }
}
