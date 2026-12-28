use crate::types::LogicalFile;

const PICTURE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "heic", "heif", "png", "webp", "gif", "tiff", "tif", "bmp", "dng", "raw",
    "cr2", "cr3", "nef", "arw", "orf", "rw2", "srw", "pef", "raf", "avif",
];

const VIDEO_EXTENSIONS: &[&str] = &[
    "mov", "mp4", "m4v", "3gp", "3g2", "avi", "mkv", "webm", "mts", "m2ts", "mpg", "mpeg", "wmv",
    "flv", "vob", "ogv", "divx", "hevc",
];

pub fn media_kind(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    if PICTURE_EXTENSIONS.contains(&ext.as_str()) {
        Some("picture")
    } else if VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        Some("video")
    } else {
        None
    }
}

/// Names that are clearly not camera captures: screenshots, messaging apps,
/// social networks, screen recordings, wallpapers and downloaded artwork.
pub fn is_obvious_non_camera(name: &str) -> bool {
    let lower = name.to_lowercase();
    const PREFIXES: &[&str] = &[
        "screenshot",
        "screen shot",
        "captura de pantalla",
        "whatsapp",
        "telegram",
        "received_",
        "fb_",
        "instagram",
        "snapchat",
        "screenrecord",
        "rpreplay",
        "vlcsnap",
        "wallpaper",
        "temp",
        "welcome",
        "@",
    ];
    if PREFIXES.iter().any(|prefix| lower.starts_with(prefix)) {
        return true;
    }
    if let Some(rest) = lower.strip_prefix("wp") {
        if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            return true;
        }
    }
    const CONTAINS: &[&str] = &[
        "whatsapp",
        "screenshot",
        "screen shot",
        "vlcsnap",
        "http",
        "www.",
        "img-",
    ];
    CONTAINS.iter().any(|needle| lower.contains(needle))
}

pub fn is_camera_capture(file: &LogicalFile) -> bool {
    media_kind(&file.name).is_some() && !is_obvious_non_camera(&file.name)
}

/// Year shown in the virtual camera folder. Uses the date the CLI exposes
/// (capture date when available, otherwise upload date). The year is the
/// LOCAL one, as the grid groups by local time; a photo taken near New Year
/// must not land under the neighbouring year.
pub fn year_of(date: Option<&str>) -> String {
    let Some(date) = date else {
        return "Sin fecha".into();
    };
    let text = date.get(0..4).unwrap_or("");
    if text.len() != 4 || !text.chars().all(|c| c.is_ascii_digit()) {
        return "Sin fecha".into();
    }
    // Date-only or unparsable stamps keep the written year.
    let year = local_year(date).or_else(|| text.parse::<i64>().ok());
    match year {
        Some(y) if (1900..=2100).contains(&y) => y.to_string(),
        _ => "Sin fecha".into(),
    }
}

/// Seconds since the Unix epoch for an ISO-8601 stamp (`Z` or `+hh:mm`
/// offset, optional fraction). None when it is date-only or malformed.
pub(crate) fn parse_epoch(date: &str) -> Option<i64> {
    let b = date.as_bytes();
    let num = |from: usize, len: usize| -> Option<i64> {
        let t = date.get(from..from + len)?;
        if t.chars().all(|c| c.is_ascii_digit()) {
            t.parse().ok()
        } else {
            None
        }
    };
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b' ') {
        return None;
    }
    let (y, m, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (hh, mm, ss) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    let mut rest = date.get(19..)?;
    if let Some(frac) = rest.strip_prefix('.') {
        rest = frac.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let offset = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let digits: String = rest[1..].chars().filter(|c| *c != ':').collect();
            if digits.len() != 4 || !digits.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let oh: i64 = digits[0..2].parse().ok()?;
            let om: i64 = digits[2..4].parse().ok()?;
            sign * (oh * 3600 + om * 60)
        }
    };
    // Days from civil date (proleptic Gregorian).
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + hh * 3600 + mm * 60 + ss - offset)
}

/// Year of the instant in the machine's local time zone.
fn local_year(date: &str) -> Option<i64> {
    let epoch = parse_epoch(date)?;
    #[cfg(unix)]
    {
        let t = epoch as libc::time_t;
        // SAFETY: tm is plain data and localtime_r only writes into it.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return None;
        }
        Some(i64::from(tm.tm_year) + 1900)
    }
    #[cfg(not(unix))]
    {
        // No local-time source without extra deps: fall back to the written year.
        let _ = epoch;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> LogicalFile {
        LogicalFile {
            name: name.into(),
            size: 1,
            date: None,
            added: None,
            chunked: false,
            cli_split: false,
            manifest_id: None,
            normal_id: Some(1),
            parts: vec![],
            incomplete: false,
            folder_path: None,
        }
    }

    #[test]
    fn classifies_camera_media() {
        for name in [
            "IMG_0009.WEBP",
            "IMG_20260124_120000.jpg",
            "DSC_0001.JPG",
            "VID_20240101_120000.mp4",
            "ABCD1234.jpg",
            "000001.jpg",
            "2010-01-01 12.00.00.mp4",
            "0123456789abcdef0123456789abcdef.mov",
        ] {
            assert!(is_camera_capture(&file(name)), "{name}");
        }
    }

    #[test]
    fn rejects_obvious_non_camera_media() {
        for name in [
            "Screenshot 2026-01-01 at 10.00.00.png",
            "WhatsApp Image 2024-01-01 at 10.00.00.jpeg",
            "ScreenRecording_2026.mp4",
            "wp1234567.jpg",
            "@instagram_reel.mp4",
            "welcome.png",
        ] {
            assert!(!is_camera_capture(&file(name)), "{name}");
        }
    }

    #[test]
    fn extracts_year() {
        assert_eq!(year_of(Some("2026-08-14T17:11:38Z")), "2026");
        assert_eq!(year_of(Some("2012-05-18T22:11:58Z")), "2012");
        assert_eq!(year_of(None), "Sin fecha");
        assert_eq!(year_of(Some("2026")), "2026");
        assert_eq!(year_of(Some("abcd-01-01T00:00:00Z")), "Sin fecha");
    }

    #[test]
    fn parses_epoch_with_offsets() {
        assert_eq!(parse_epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_epoch("2000-03-01T00:00:00.500Z"), Some(951_868_800));
        assert_eq!(parse_epoch("2000-03-01T01:00:00+01:00"), Some(951_868_800));
        assert_eq!(parse_epoch("2000-03-01"), None);
    }

    #[cfg(unix)]
    #[test]
    fn year_follows_local_time_near_new_year() {
        // TZ is process-wide: keep every TZ-dependent assertion in this test.
        unsafe extern "C" {
            fn tzset();
        }
        let set = |tz: &str| unsafe {
            let k = std::ffi::CString::new("TZ").unwrap();
            let v = std::ffi::CString::new(tz).unwrap();
            libc::setenv(k.as_ptr(), v.as_ptr(), 1);
            tzset();
        };
        set("UTC");
        assert_eq!(year_of(Some("2026-01-01T00:30:00Z")), "2026");
        set("Etc/GMT+5"); // UTC-5
        assert_eq!(year_of(Some("2026-01-01T00:30:00Z")), "2025");
        set("Etc/GMT-5"); // UTC+5
        assert_eq!(year_of(Some("2025-12-31T21:30:00Z")), "2026");
        set("UTC");
    }

    #[test]
    fn recognises_raw_and_live_photo_media() {
        for name in [
            "IMG_0001.DNG",
            "A.cr3",
            "A.NEF",
            "A.arw",
            "A.raf",
            "A.orf",
            "A.rw2",
            "IMG_0001.MOV",
            "a.hevc",
        ] {
            assert!(media_kind(name).is_some(), "{name}");
        }
    }
}
