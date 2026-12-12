//! A local folder made into one `.zip`, for «Subir como .zip».
//!
//! The CLI's `upload-zip` deletes its zip when an upload fails, so the next
//! try zips the folder again, the zip gets another date, and the parts O2
//! already took (O2 answers 504 at the end of big parts and lists them
//! minutes later) are another version's. This zip is made by the app,
//! kept until the upload is done, and comes out the same every time from
//! the same folder: entries in name order with their files' dates, and the
//! zip's own date that of the newest file. A zip made again is then the
//! same file to the CLI (same size and date), which resumes its parts.
//!
//! Photos, videos, music and archives are stored as they are (compressing
//! them again only costs time: 35 MB/s with the CLI's zip); the rest is
//! deflated at a fast level. Empty folders are kept, and hidden files too:
//! a zip is a copy of the folder. Links are left out.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

/// What goes in the zip, in order.
#[derive(Debug)]
pub struct ZipPlan {
    entries: Vec<Entry>,
    /// Bytes of the files to read.
    pub total: u64,
    /// The newest file's date: the zip's own.
    pub newest: Option<SystemTime>,
    /// Links left out.
    pub links: u64,
}

#[derive(Debug)]
struct Entry {
    /// Its name in the zip, with `/` (and a final `/` for a folder).
    name: String,
    path: PathBuf,
    dir: bool,
    size: u64,
    modified: Option<SystemTime>,
}

/// Walk `dir` and say what its zip will have.
pub fn plan(dir: &Path) -> Result<ZipPlan, String> {
    let mut plan = ZipPlan {
        entries: Vec::new(),
        total: 0,
        newest: None,
        links: 0,
    };
    for entry in walkdir::WalkDir::new(dir)
        .min_depth(1)
        .follow_links(false)
        .sort_by_file_name()
    {
        let entry = entry.map_err(|e| format!("No se pudo leer {}: {e}", dir.display()))?;
        let file_type = entry.file_type();
        if file_type.is_symlink() {
            plan.links += 1;
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(dir)
            .map_err(|e| e.to_string())?
            .iter()
            .map(|part| part.to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let meta = entry
            .metadata()
            .map_err(|e| format!("No se pudo leer {}: {e}", entry.path().display()))?;
        let modified = meta.modified().ok();
        if file_type.is_dir() {
            plan.entries.push(Entry {
                name: format!("{rel}/"),
                path: entry.path().to_path_buf(),
                dir: true,
                size: 0,
                modified,
            });
        } else if file_type.is_file() {
            plan.total += meta.len();
            if modified > plan.newest {
                plan.newest = modified;
            }
            plan.entries.push(Entry {
                name: rel,
                path: entry.path().to_path_buf(),
                dir: false,
                size: meta.len(),
                modified,
            });
        }
    }
    Ok(plan)
}

/// Write the zip of `plan` to `out`, calling `progress` with the bytes read
/// so far; `cancel` stops it. The zip gets the newest file's date.
pub fn build(
    plan: &ZipPlan,
    out: &Path,
    mut progress: impl FnMut(u64),
    cancel: &AtomicBool,
) -> Result<(), String> {
    let write_error = |e: &dyn std::fmt::Display| {
        format!("No se pudo escribir el .zip en {}: {e}", out.display())
    };
    let file = std::fs::File::create(out).map_err(|e| write_error(&e))?;
    let mut zip = ZipWriter::new(std::io::BufWriter::with_capacity(1 << 20, file));
    let mut done = 0u64;
    let mut buffer = vec![0u8; 1 << 20];
    for entry in &plan.entries {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelado".into());
        }
        let options = SimpleFileOptions::default()
            .last_modified_time(dos_time(entry.modified))
            .unix_permissions(if entry.dir { 0o755 } else { 0o644 });
        if entry.dir {
            zip.add_directory(entry.name.clone(), options)
                .map_err(|e| write_error(&e))?;
            continue;
        }
        let options = if stored(&entry.name) {
            options.compression_method(CompressionMethod::Stored)
        } else {
            options
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(1))
        }
        // 4 GiB or more needs ZIP64, written only when asked.
        .large_file(entry.size >= u32::MAX as u64);
        zip.start_file(entry.name.clone(), options)
            .map_err(|e| write_error(&e))?;
        let mut source = std::fs::File::open(&entry.path)
            .map_err(|e| format!("No se pudo leer {}: {e}", entry.path.display()))?;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelado".into());
            }
            let read = source
                .read(&mut buffer)
                .map_err(|e| format!("No se pudo leer {}: {e}", entry.path.display()))?;
            if read == 0 {
                break;
            }
            zip.write_all(&buffer[..read])
                .map_err(|e| write_error(&e))?;
            done += read as u64;
            progress(done);
        }
    }
    let mut writer = zip.finish().map_err(|e| write_error(&e))?;
    writer.flush().map_err(|e| write_error(&e))?;
    let file = writer.into_inner().map_err(|e| write_error(&e.error()))?;
    file.sync_all().map_err(|e| write_error(&e))?;
    if let Some(newest) = plan.newest {
        file.set_modified(newest).map_err(|e| write_error(&e))?;
    }
    Ok(())
}

/// Whether the zip at `zip` is the one `build` makes of `plan`: the same
/// entries in the same order, each with its size and its date as a zip
/// keeps it. Only its list is read. A zip kept from an earlier try is the
/// folder's as long as this holds; once a file was added, removed or
/// changed, it is the zip of what the folder was.
pub fn made_from(plan: &ZipPlan, zip: &Path) -> bool {
    let Ok(file) = std::fs::File::open(zip) else {
        return false;
    };
    let Ok(archive) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return false;
    };
    archive.len() == plan.entries.len()
        && plan.entries.iter().enumerate().all(|(index, entry)| {
            archive.by_index_data(index).is_ok_and(|kept| {
                kept.name().is_ok_and(|name| name == entry.name)
                    && kept.size() == entry.size
                    && kept.last_modified() == Some(dos_time(entry.modified))
            })
        })
}

/// Already compressed: stored as it is.
fn stored(name: &str) -> bool {
    const STORED: &[&str] = &[
        "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "avif", "dng", "cr2", "cr3", "nef",
        "arw", "raf", "orf", "rw2", "mp4", "m4v", "mov", "mkv", "avi", "wmv", "webm", "mts",
        "m2ts", "3gp", "mp3", "m4a", "aac", "ogg", "opus", "flac", "wma", "zip", "7z", "rar", "gz",
        "tgz", "bz2", "xz", "zst", "lz4", "cab", "dmg", "jar", "apk", "ipa", "epub", "docx",
        "xlsx", "xlsm", "pptx", "odt", "ods", "odp", "pdf", "chd", "cso", "nsp", "xci",
    ];
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| STORED.iter().any(|s| ext.eq_ignore_ascii_case(s)))
}

/// A file's date as a zip keeps it (UTC; zip dates go from 1980 to 2107).
fn dos_time(time: Option<SystemTime>) -> DateTime {
    let Some(secs) = time
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|elapsed| elapsed.as_secs())
    else {
        return DateTime::default();
    };
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    u16::try_from(year)
        .ok()
        .and_then(|year| {
            DateTime::from_date_and_time(
                year,
                month,
                day,
                (rest / 3600) as u8,
                (rest % 3600 / 60) as u8,
                (rest % 60) as u8,
            )
            .ok()
        })
        .unwrap_or_default()
}

/// Days since 1970-01-01 to (year, month, day), as in Howard Hinnant's
/// `civil_from_days`.
pub(crate) fn civil_from_days(days: i64) -> (i64, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Free bytes on the disk that holds `path`, if the system says.
pub fn free_space(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: a valid C string and a zeroed struct for the call to fill.
        if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
            return None;
        }
        #[allow(clippy::unnecessary_cast)]
        Some(stat.f_bavail as u64 * stat.f_frsize as u64)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// How often a long zip says how far it has got.
pub const PROGRESS_EVERY: Duration = Duration::from_millis(250);

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> PathBuf {
        let root = std::env::temp_dir().join(format!("o2-zip-{}", uuid::Uuid::new_v4()));
        for dir in ["fotos", "vacía", "docs/sub"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        for (file, text) in [
            ("fotos/a.JPG", "jpeg bytes"),
            ("docs/sub/notas.txt", "texto texto texto texto texto texto"),
            (".oculto", "x"),
            ("z.bin", "bin"),
        ] {
            std::fs::write(root.join(file), text).unwrap();
        }
        root
    }

    #[test]
    fn zips_a_folder_the_same_way_every_time() {
        let root = folder();
        let plan = plan(&root).unwrap();
        let names: Vec<&str> = plan.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                ".oculto",
                "docs/",
                "docs/sub/",
                "docs/sub/notas.txt",
                "fotos/",
                "fotos/a.JPG",
                "vacía/",
                "z.bin"
            ]
        );
        assert_eq!(plan.total, 10 + 35 + 1 + 3);
        let out = |n: u32| {
            std::env::temp_dir().join(format!("o2-zip-out-{n}-{}.zip", uuid::Uuid::new_v4()))
        };
        let (first, second) = (out(1), out(2));
        let cancel = AtomicBool::new(false);
        let mut seen = 0;
        build(&plan, &first, |done| seen = done, &cancel).unwrap();
        assert_eq!(seen, plan.total);
        // Later, made again: the very same bytes and date.
        std::thread::sleep(Duration::from_millis(1100));
        build(&plan, &second, |_| {}, &cancel).unwrap();
        assert_eq!(
            std::fs::read(&first).unwrap(),
            std::fs::read(&second).unwrap()
        );
        let date = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
        assert_eq!(date(&first), date(&second));
        assert_eq!(Some(date(&first)), plan.newest);

        // It opens, with what it should have.
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&first).unwrap()).unwrap();
        let mut text = String::new();
        archive
            .by_name("docs/sub/notas.txt")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert!(text.starts_with("texto"));
        assert_eq!(
            archive.by_name("fotos/a.JPG").unwrap().compression(),
            CompressionMethod::Stored
        );
        assert_eq!(
            archive.by_name("z.bin").unwrap().compression(),
            CompressionMethod::Deflated
        );
        assert!(archive.by_name("vacía/").unwrap().is_dir());

        for path in [&first, &second] {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn tells_the_zip_of_the_folder_as_it_is_from_an_older_one() {
        let cancel = AtomicBool::new(false);
        // A folder and its zip, kept from an earlier try.
        let zipped = || {
            let root = folder();
            let out =
                std::env::temp_dir().join(format!("o2-zip-kept-{}.zip", uuid::Uuid::new_v4()));
            let first = plan(&root).unwrap();
            assert!(!made_from(&first, &out), "none kept yet");
            build(&first, &out, |_| {}, &cancel).unwrap();
            assert!(made_from(&first, &out));
            (root, out)
        };
        let done = |root: PathBuf, out: PathBuf| {
            std::fs::remove_file(out).unwrap();
            std::fs::remove_dir_all(root).unwrap();
        };
        // Read again with nothing changed: still its zip.
        let (root, out) = zipped();
        assert!(made_from(&plan(&root).unwrap(), &out));
        // A file added since.
        std::fs::write(root.join("docs/nuevo.txt"), "x").unwrap();
        assert!(!made_from(&plan(&root).unwrap(), &out));
        done(root, out);
        // One removed.
        let (root, out) = zipped();
        std::fs::remove_file(root.join("z.bin")).unwrap();
        assert!(!made_from(&plan(&root).unwrap(), &out));
        done(root, out);
        // One of another size.
        let (root, out) = zipped();
        std::fs::write(root.join("z.bin"), "binario").unwrap();
        assert!(!made_from(&plan(&root).unwrap(), &out));
        done(root, out);
        // One of the same size, written later.
        let (root, out) = zipped();
        let file = std::fs::File::options()
            .write(true)
            .open(root.join("fotos/a.JPG"))
            .unwrap();
        let later = file.metadata().unwrap().modified().unwrap() + Duration::from_secs(10);
        file.set_modified(later).unwrap();
        assert!(!made_from(&plan(&root).unwrap(), &out));
        // Not a zip at all (cut short): made again.
        std::fs::write(&out, b"PK").unwrap();
        assert!(!made_from(&plan(&root).unwrap(), &out));
        done(root, out);
    }

    #[test]
    fn stops_when_cancelled() {
        let root = folder();
        let plan = plan(&root).unwrap();
        let out = std::env::temp_dir().join(format!("o2-zip-cancel-{}.zip", uuid::Uuid::new_v4()));
        let cancel = AtomicBool::new(true);
        assert_eq!(
            build(&plan, &out, |_| {}, &cancel).unwrap_err(),
            "Cancelado"
        );
        let _ = std::fs::remove_file(&out);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn keeps_dates_as_a_zip_can() {
        let at = |secs: u64| Some(UNIX_EPOCH + Duration::from_secs(secs));
        // 2021-08-02 14:27:05 UTC: a zip keeps even seconds.
        let date = dos_time(at(1_627_914_425));
        assert_eq!(
            (
                date.year(),
                date.month(),
                date.day(),
                date.hour(),
                date.minute(),
                date.second()
            ),
            (2021, 8, 2, 14, 27, 4)
        );
        // Before 1980, or none: the zip's earliest date.
        assert_eq!(dos_time(at(0)), DateTime::default());
        assert_eq!(dos_time(None), DateTime::default());
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert!(stored("IMG_7314.MP4") && stored("a.7z") && !stored("notas.txt"));
        // Windows doesn't say (the zip is made without checking first).
        #[cfg(unix)]
        assert!(free_space(&std::env::temp_dir()).is_some_and(|free| free > 0));
    }
}
