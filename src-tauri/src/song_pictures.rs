//! The picture inside a song: its cover, as its tags have it.
//!
//! O2 gives a photo's thumbnails but none for a song, so the cover is read
//! from the file itself with HTTP ranges: the header that says where it is
//! (an ID3v2 tag at the start of an MP3; the `covr` atom of an MP4/M4A) and
//! then only its bytes, never the sound. What O2 lists as music is MP3, M4A
//! and WAV; a WAV has no usual place for a cover.

use crate::audio_meta::{self, fetch_range};

/// The least asked for at once: the next header is often a little further.
const PIECE: usize = 32 * 1024;
/// A cover bigger than this isn't read: on a phone it isn't worth it.
const PICTURE_MAX: u64 = 8 * 1024 * 1024;
/// How many headers are looked at before giving up on an odd file.
const HEADERS_MAX: usize = 400;

enum From<'a> {
    Link(&'a str),
    /// A tag already read whole.
    Bytes(Vec<u8>),
}

/// A file read by pieces, keeping those read.
struct Pieces<'a> {
    from: From<'a>,
    kept: Vec<(u64, Vec<u8>)>,
}

impl<'a> Pieces<'a> {
    fn new(from: From<'a>) -> Self {
        Self { from, kept: Vec::new() }
    }

    /// The `len` bytes at `at`, fewer at the end of the file. An error is
    /// the network's, or a service that doesn't do ranges.
    async fn get(&mut self, at: u64, len: usize) -> Result<Vec<u8>, String> {
        let slice = |start: u64, bytes: &[u8]| {
            let from = usize::try_from(at - start).unwrap_or(usize::MAX).min(bytes.len());
            bytes[from..from.saturating_add(len).min(bytes.len())].to_vec()
        };
        let link = match &self.from {
            From::Bytes(bytes) => return Ok(slice(0, bytes)),
            From::Link(link) => *link,
        };
        // Where a damaged file's sizes lead: no file is that long.
        if at > u64::MAX / 2 {
            return Ok(Vec::new());
        }
        if let Some((start, bytes)) = self
            .kept
            .iter()
            .find(|(start, bytes)| *start <= at && at + len as u64 <= start + bytes.len() as u64)
        {
            return Ok(slice(*start, bytes));
        }
        let wanted = len.max(PIECE);
        let end = at + wanted as u64 - 1;
        let client = crate::media_proxy::client();
        let piece = fetch_range(client, link, at, Some(end), wanted).await?;
        if piece.start != at {
            return Err("El servicio no deja leer una parte del archivo".into());
        }
        let found = slice(at, &piece.bytes);
        self.kept.push((at, piece.bytes));
        Ok(found)
    }
}

/// The cover inside the song at `url`, as it is there (JPEG, PNG…); `None`
/// if it has none.
pub async fn embedded(url: &str) -> Result<Option<Vec<u8>>, String> {
    picture_in(Pieces::new(From::Link(url))).await
}

/// The picture at `url`, whole.
pub async fn download(url: &str) -> Result<Vec<u8>, String> {
    let max = PICTURE_MAX as usize;
    let client = crate::media_proxy::client();
    Ok(fetch_range(client, url, 0, Some(PICTURE_MAX - 1), max).await?.bytes)
}

async fn picture_in(mut song: Pieces<'_>) -> Result<Option<Vec<u8>>, String> {
    let head = song.get(0, 16).await?;
    if head.starts_with(b"ID3") {
        id3_picture(song, &head).await
    } else if head.get(4..8) == Some(b"ftyp") {
        mp4_picture(song).await
    } else {
        Ok(None)
    }
}

/// Where `bytes` starts being a picture, by its first bytes. What a frame
/// has before it (its type, a description in some encoding) is short.
fn picture_start(bytes: &[u8]) -> Option<usize> {
    (0..bytes.len()).find(|&at| {
        let rest = &bytes[at..];
        rest.starts_with(b"\xFF\xD8\xFF")
            || rest.starts_with(b"\x89PNG\r\n\x1A\n")
            || rest.starts_with(b"GIF8")
            || (rest.starts_with(b"RIFF") && rest.get(8..12) == Some(b"WEBP"))
    })
}

/// The picture somewhere in the first bytes of `start..end`, to its end.
async fn picture_between(
    file: &mut Pieces<'_>,
    start: u64,
    end: u64,
) -> Result<Option<Vec<u8>>, String> {
    let size = end.saturating_sub(start);
    if size == 0 || size > PICTURE_MAX {
        return Ok(None);
    }
    let before = file.get(start, size.min(1024) as usize).await?;
    let Some(at) = picture_start(&before) else {
        return Ok(None);
    };
    let picture = file.get(start + at as u64, size as usize - at).await?;
    // Cut short: not one to keep.
    Ok((picture.len() == size as usize - at).then_some(picture))
}

// ---------- ID3v2 (MP3) ----------

fn be(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |sum, &byte| (sum << 8) | u64::from(byte))
}

/// ID3v2.4's numbers: 7 bits a byte.
fn syncsafe(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |sum, &byte| (sum << 7) | u64::from(byte & 0x7F))
}

/// `FF 00` back to `FF`: a tag written «unsynchronised».
fn resynchronised(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for (at, &byte) in bytes.iter().enumerate() {
        if !(byte == 0 && at > 0 && bytes[at - 1] == 0xFF) {
            out.push(byte);
        }
    }
    out
}

async fn id3_picture(mut song: Pieces<'_>, head: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let (version, flags) = (head[3], head[5]);
    let end = audio_meta::id3v2_len(head) as u64;
    if !(2..=4).contains(&version) || end <= 10 {
        return Ok(None);
    }
    // Up to 2.3 the whole tag is: its sizes count without the bytes added.
    if flags & 0x80 != 0 && version < 4 {
        if end > PICTURE_MAX {
            return Ok(None);
        }
        let tag = resynchronised(&song.get(10, (end - 10) as usize).await?);
        let end = tag.len() as u64;
        let start = after_extended_header(version, flags, &tag);
        let mut tag = Pieces::new(From::Bytes(tag));
        return id3_frames(&mut tag, version, start, end).await;
    }
    let extended = song.get(10, 4).await?;
    let start = 10 + after_extended_header(version, flags, &extended);
    id3_frames(&mut song, version, start, end).await
}

/// How far from its start the tag's first frame is.
fn after_extended_header(version: u8, flags: u8, tag: &[u8]) -> u64 {
    match tag.get(..4) {
        Some(size) if flags & 0x40 != 0 && version == 3 => 4 + be(size),
        Some(size) if flags & 0x40 != 0 && version == 4 => syncsafe(size),
        _ => 0,
    }
}

/// Among a tag's frames, the front cover; else its first other picture.
async fn id3_frames(
    file: &mut Pieces<'_>,
    version: u8,
    start: u64,
    end: u64,
) -> Result<Option<Vec<u8>>, String> {
    let (header_len, id_len) = if version == 2 { (6, 3) } else { (10, 4) };
    let mut other = None;
    let mut at = start;
    for _ in 0..HEADERS_MAX {
        if at + header_len as u64 >= end {
            break;
        }
        let header = file.get(at, header_len).await?;
        if header.len() < header_len || !is_frame_id(&header[..id_len]) {
            break; // Its padding.
        }
        let body = at + header_len as u64;
        let raw = &header[id_len..if version == 2 { 6 } else { 8 }];
        let mut size = if version == 4 { syncsafe(raw) } else { be(raw) };
        // iTunes wrote 2.4 tags with 2.3's sizes: the one with a frame (or
        // the end) after it is right.
        if version == 4 && size != be(raw) && !frame_at(file, body + size, end).await? {
            size = be(raw);
        }
        let next = body + size;
        if size == 0 || next > end {
            break;
        }
        // 2.4 says so in 0x0C, 2.3 in 0xC0.
        let flags = if version == 2 { 0 } else { header[9] };
        let packed = flags & if version == 4 { 0x0C } else { 0xC0 } != 0;
        if !packed && (header.starts_with(b"APIC") || (version == 2 && header.starts_with(b"PIC"))) {
            let unsynchronised = version == 4 && flags & 0x02 != 0;
            if is_front(&file.get(body, size.min(64) as usize).await?, version) {
                if let Some(picture) = id3_frame_picture(file, body, next, unsynchronised).await? {
                    return Ok(Some(picture));
                }
            } else if other.is_none() {
                other = Some((body, next, unsynchronised));
            }
        }
        at = next;
    }
    match other {
        Some((body, next, unsynchronised)) => {
            id3_frame_picture(file, body, next, unsynchronised).await
        }
        None => Ok(None),
    }
}

async fn id3_frame_picture(
    file: &mut Pieces<'_>,
    body: u64,
    end: u64,
    unsynchronised: bool,
) -> Result<Option<Vec<u8>>, String> {
    if !unsynchronised {
        return picture_between(file, body, end).await;
    }
    if end - body > PICTURE_MAX {
        return Ok(None);
    }
    let frame = resynchronised(&file.get(body, (end - body) as usize).await?);
    let len = frame.len() as u64;
    picture_between(&mut Pieces::new(From::Bytes(frame)), 0, len).await
}

fn is_frame_id(id: &[u8]) -> bool {
    id.iter().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

/// Whether a frame, the padding or the end of the tag is at `at`.
async fn frame_at(file: &mut Pieces<'_>, at: u64, end: u64) -> Result<bool, String> {
    if at + 10 >= end {
        return Ok(at <= end);
    }
    let id = file.get(at, 4).await?;
    Ok(is_frame_id(&id) || id == [0; 4])
}

/// Whether a picture's frame says it is the front cover (3): after its
/// encoding and its format (`image/jpeg\0`, or `JPG` in 2.2).
fn is_front(frame: &[u8], version: u8) -> bool {
    let kind = if version == 2 {
        frame.get(4)
    } else {
        // 2.4 may have the frame's own length first.
        let mime = frame.windows(6).position(|w| w == b"image/").unwrap_or(1);
        frame
            .get(mime..)
            .and_then(|rest| rest.iter().position(|&byte| byte == 0))
            .and_then(|zero| frame.get(mime + zero + 1))
    };
    kind == Some(&3)
}

// ---------- MP4 / M4A ----------

/// The payload of the first `kind` box between `start` and `end`, by where
/// it starts and ends.
async fn find_box(
    file: &mut Pieces<'_>,
    kind: &[u8; 4],
    start: u64,
    end: u64,
) -> Result<Option<(u64, u64)>, String> {
    let mut at = start;
    for _ in 0..HEADERS_MAX {
        if at.saturating_add(8) > end {
            break;
        }
        let header = file.get(at, 16).await?;
        if header.len() < 8 {
            break;
        }
        let (size, header_len) = match be(&header[..4]) {
            0 => (end - at, 8),
            1 if header.len() == 16 => (be(&header[8..16]), 16),
            size => (size, 8),
        };
        if size < header_len {
            break;
        }
        let next = at.saturating_add(size);
        if &header[4..8] == kind {
            return Ok(Some((at + header_len, next.min(end))));
        }
        at = next;
    }
    Ok(None)
}

/// `moov › udta › meta › ilst › covr › data`.
async fn mp4_picture(mut song: Pieces<'_>) -> Result<Option<Vec<u8>>, String> {
    let Some((start, end)) = find_box(&mut song, b"moov", 0, u64::MAX).await? else {
        return Ok(None);
    };
    let Some((start, end)) = find_box(&mut song, b"udta", start, end).await? else {
        return Ok(None);
    };
    let Some((start, end)) = find_box(&mut song, b"meta", start, end).await? else {
        return Ok(None);
    };
    // Its version comes first, but QuickTime's has none.
    let versioned = song.get(start, 8).await?.get(4..8) != Some(b"hdlr");
    let start = if versioned { start + 4 } else { start };
    let Some((start, end)) = find_box(&mut song, b"ilst", start, end).await? else {
        return Ok(None);
    };
    let Some((start, end)) = find_box(&mut song, b"covr", start, end).await? else {
        return Ok(None);
    };
    let Some((start, end)) = find_box(&mut song, b"data", start, end).await? else {
        return Ok(None);
    };
    picture_between(&mut song, start, end).await
}

// ---------- Made small ----------

/// `picture` as a JPEG of at most `side` pixels each way; `None` if it
/// isn't a picture. On the desktop off macOS, as it is: nothing there asks.
pub fn small(picture: &[u8], side: u32) -> Option<Vec<u8>> {
    #[cfg(target_vendor = "apple")]
    {
        unsafe extern "C" {
            fn cumulo_small_picture(
                bytes: *const u8,
                length: usize,
                side: i32,
                out_length: *mut usize,
            ) -> *mut u8;
        }
        let mut length = 0usize;
        // SAFETY: reads `picture` while it runs; what it returns is ours,
        // `length` bytes from malloc.
        unsafe {
            let jpeg =
                cumulo_small_picture(picture.as_ptr(), picture.len(), side as i32, &mut length);
            if jpeg.is_null() {
                return None;
            }
            let copy = std::slice::from_raw_parts(jpeg, length).to_vec();
            libc::free(jpeg.cast());
            Some(copy)
        }
    }
    #[cfg(target_os = "android")]
    {
        crate::phone_android::small_picture(picture, side)
    }
    #[cfg(not(any(target_vendor = "apple", target_os = "android")))]
    {
        let _ = side;
        picture_start(picture).filter(|at| *at == 0).map(|_| picture.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not a real picture, but it starts and ends as one.
    fn jpeg(len: usize) -> Vec<u8> {
        let mut out = b"\xFF\xD8\xFF\xE0".to_vec();
        out.extend((0..len).map(|n| (n % 251) as u8));
        out.extend_from_slice(b"\xFF\xD9");
        out
    }

    fn safe(size: usize) -> [u8; 4] {
        [21, 14, 7, 0].map(|shift| ((size >> shift) & 0x7F) as u8)
    }

    fn frame(id: &str, version: u8, body: &[u8]) -> Vec<u8> {
        let mut out = id.as_bytes().to_vec();
        match version {
            2 => out.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]),
            3 => out.extend_from_slice(&(body.len() as u32).to_be_bytes()),
            _ => out.extend_from_slice(&safe(body.len())),
        }
        if version > 2 {
            out.extend_from_slice(&[0, 0]);
        }
        out.extend_from_slice(body);
        out
    }

    fn picture_frame(version: u8, kind: u8, picture: &[u8]) -> Vec<u8> {
        let mut body = vec![0u8];
        body.extend_from_slice(if version == 2 { b"JPG" } else { b"image/jpeg\0" });
        body.push(kind);
        body.extend_from_slice(b"Portada\0");
        body.extend_from_slice(picture);
        frame(if version == 2 { "PIC" } else { "APIC" }, version, &body)
    }

    fn tagged(version: u8, flags: u8, frames: &[Vec<u8>]) -> Vec<u8> {
        let mut body = frames.concat();
        body.extend_from_slice(&[0; 300]);
        let mut out = vec![b'I', b'D', b'3', version, 0, flags];
        out.extend_from_slice(&safe(body.len()));
        out.extend(body);
        out.extend_from_slice(&[0xFF, 0xFB, 0x90, 0]);
        out
    }

    async fn cover_of(file: Vec<u8>) -> Option<Vec<u8>> {
        picture_in(Pieces::new(From::Bytes(file))).await.unwrap()
    }

    #[tokio::test]
    async fn an_mp3s_cover_in_every_version_of_the_tag() {
        for version in [2, 3, 4] {
            let title = frame(if version == 2 { "TT2" } else { "TIT2" }, version, b"\0Marea");
            let file = tagged(version, 0, &[title, picture_frame(version, 3, &jpeg(90_000))]);
            assert_eq!(cover_of(file).await, Some(jpeg(90_000)), "2.{version}");
        }
    }

    #[tokio::test]
    async fn the_front_cover_before_the_other_pictures() {
        let icon = picture_frame(3, 1, &jpeg(100));
        let back = picture_frame(3, 4, &jpeg(200));
        let front = picture_frame(3, 3, &jpeg(300));
        let all = tagged(3, 0, &[icon.clone(), back.clone(), front]);
        assert_eq!(cover_of(all).await, Some(jpeg(300)));
        // With none said to be the front, the first one.
        assert_eq!(cover_of(tagged(3, 0, &[icon, back])).await, Some(jpeg(100)));
    }

    #[tokio::test]
    async fn a_24_tag_with_23_sizes_as_itunes_wrote_them() {
        let mut cover = picture_frame(4, 3, &jpeg(70_000));
        let size = (cover.len() - 10) as u32;
        cover[4..8].copy_from_slice(&size.to_be_bytes());
        let genre = frame("TCON", 4, b"\0Rock");
        assert_eq!(cover_of(tagged(4, 0, &[cover, genre])).await, Some(jpeg(70_000)));
    }

    #[tokio::test]
    async fn an_unsynchronised_tag() {
        let split = |bytes: &[u8]| {
            let mut out = Vec::new();
            for (at, &byte) in bytes.iter().enumerate() {
                out.push(byte);
                if byte == 0xFF && bytes.get(at + 1).is_none_or(|&next| next >= 0xE0 || next == 0) {
                    out.push(0);
                }
            }
            out
        };
        let mut picture = jpeg(500);
        picture.splice(200..200, [0xFF, 0, 0xFF, 0xE1]);
        // 2.3: the whole tag.
        let body = split(&picture_frame(3, 3, &picture));
        assert_eq!(cover_of(tagged(3, 0x80, &[body])).await, Some(picture.clone()));
        // 2.4: the frame, with its length first.
        let plain = &picture_frame(4, 3, &picture)[10..];
        let mut body = safe(plain.len()).to_vec();
        body.extend(split(plain));
        let mut frame = frame("APIC", 4, &body);
        frame[9] = 0x03;
        assert_eq!(cover_of(tagged(4, 0x80, &[frame])).await, Some(picture));
    }

    #[tokio::test]
    async fn no_cover_nor_a_damaged_one() {
        let title = frame("TIT2", 3, b"\0Marea");
        assert_eq!(cover_of(tagged(3, 0, &[title.clone()])).await, None);
        // A link in place of a picture.
        let link = frame("APIC", 3, b"\0-->\0\x03\0https://example.com/a.jpg");
        assert_eq!(cover_of(tagged(3, 0, &[link])).await, None);
        // The file ends halfway through it.
        let mut cut = tagged(3, 0, &[picture_frame(3, 3, &jpeg(5000))]);
        cut.truncate(3000);
        assert_eq!(cover_of(cut).await, None);
        // A size out of the tag.
        let mut odd = tagged(3, 0, &[title]);
        odd[14..18].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(cover_of(odd).await, None);
        for other in [&b""[..], b"ID3", b"ID3\x09\0\0\0\0\0\x20", b"RIFF\0\0\0\0WAVEfmt "] {
            let mut other = other.to_vec();
            other.resize(other.len().max(20), 0);
            assert_eq!(cover_of(other).await, None);
        }
        assert_eq!(cover_of(Vec::new()).await, None);
    }

    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = (body.len() as u32 + 8).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn moov(cover: Option<&[u8]>, versioned: bool) -> Vec<u8> {
        let mut items = atom(b"\xA9nam", &atom(b"data", b"\0\0\0\x01\0\0\0\0Marea"));
        if let Some(cover) = cover {
            let data = [b"\0\0\0\x0D\0\0\0\0", cover].concat();
            items.extend(atom(b"covr", &atom(b"data", &data)));
        }
        let mut meta = if versioned { vec![0; 4] } else { Vec::new() };
        meta.extend(atom(b"hdlr", &[0; 25]));
        meta.extend(atom(b"ilst", &items));
        let tracks = [atom(b"mvhd", &[0; 100]), atom(b"trak", &[7; 60_000])].concat();
        atom(b"moov", &[tracks, atom(b"udta", &atom(b"meta", &meta))].concat())
    }

    #[tokio::test]
    async fn an_m4as_cover_wherever_its_moov_is() {
        let ftyp = atom(b"ftyp", b"M4A \0\0\0\0");
        let sound = atom(b"mdat", &[9; 200_000]);
        let cover = jpeg(80_000);
        for versioned in [true, false] {
            let moov = moov(Some(&cover), versioned);
            let first = [ftyp.clone(), moov.clone(), sound.clone()].concat();
            assert_eq!(cover_of(first).await.as_ref(), Some(&cover));
            let last = [ftyp.clone(), sound.clone(), moov].concat();
            assert_eq!(cover_of(last).await.as_ref(), Some(&cover));
        }
        let none = [ftyp.clone(), moov(None, true), sound.clone()].concat();
        assert_eq!(cover_of(none).await, None);
        assert_eq!(cover_of([ftyp, sound].concat()).await, None);
    }

    /// Over HTTP: the header and the cover, and none of the sound.
    #[tokio::test]
    async fn reads_only_what_it_needs() {
        let cover = jpeg(100_000);
        let file = [
            atom(b"ftyp", b"M4A \0\0\0\0"),
            atom(b"mdat", &vec![9; 5_000_000]),
            moov(Some(&cover), true),
        ]
        .concat();
        let (url, sent) = crate::media_proxy::test_server(file).await;
        assert_eq!(embedded(&url).await.unwrap(), Some(cover));
        let sent = sent.lock().unwrap().clone();
        assert!(sent.len() <= 5, "{sent:?}");
        assert!(sent.iter().sum::<usize>() < 250_000, "{sent:?}");
    }

    /// A damaged file whose next box is further than any file goes.
    #[tokio::test]
    async fn a_box_of_an_absurd_size() {
        let mut file = atom(b"ftyp", b"M4A \0\0\0\0");
        file.extend_from_slice(b"\0\0\0\x01mdat");
        file.extend_from_slice(&(u64::MAX - 30).to_be_bytes());
        file.resize(1000, 9);
        let (url, _) = crate::media_proxy::test_server(file).await;
        assert_eq!(embedded(&url).await, Ok(None));
        let quality = audio_meta::fetch_quality(&url, None).await.unwrap();
        assert_eq!(quality.codec, None);
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn made_small_and_a_jpeg() {
        let icon = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/icons/icon.png")).unwrap();
        let jpeg = small(&icon, 64).expect("a picture");
        assert!(jpeg.starts_with(b"\xFF\xD8\xFF"));
        assert!(jpeg.len() < icon.len());
        assert_eq!(small(b"no es una imagen", 64), None);
    }
}
