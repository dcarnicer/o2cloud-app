//! A local folder made into `.zip`s, for «Subir como .zip».
//!
//! The CLI has its own `upload-zip`. The app makes the zips itself because
//! that command leaves empty folders out, says nothing in JSON while it
//! zips (one event before, one after: 77 GB took it 1 h 40 min), and
//! deflates at a slower level (35 MB/s). This zip is kept until its upload
//! is done, and comes out the same every time from the same folder: entries
//! in name order with their files' dates, and the zip's own date that of the
//! newest file. A zip made again is then the same file to the CLI (same size
//! and date), which resumes its parts (O2 answers 504 at the end of big ones
//! and lists them minutes later).
//!
//! A folder whose zip could pass what O2 takes in one file goes in several
//! (`volumes`), as `upload-zip` does since CLI 2.9.0 and under the same
//! names: `Fotos.001.zip`, `Fotos.002.zip`… Each opens by itself and is
//! made, uploaded and deleted before the next, so the disk needs room for
//! one. Those already up are written down (`SentVolumes`), for a retry to
//! go on from the one that failed.
//!
//! Photos, videos, music and archives are stored as they are (compressing
//! them again only costs time); the rest is deflated at a fast level. Empty
//! folders are kept, and hidden files too: a zip is a copy of the folder.
//! Links are left out.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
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

impl Entry {
    /// The most it can take in a zip, with its two headers. At its fast
    /// level deflate can make a file that doesn't compress an eighth larger
    /// (nine bits for a byte; random ones came out 5.5 % larger).
    fn most(&self) -> u64 {
        let grown = if stored(&self.name) {
            0
        } else {
            self.size / 8 + self.size / 1000
        };
        self.size + grown + 2 * self.name.len() as u64 + 256
    }
}

/// One of the zips a folder goes up in.
#[derive(Debug)]
pub struct Volume {
    /// Its file name: `Fotos.zip`, or `Fotos.001.zip` with others.
    pub name: String,
    pub plan: ZipPlan,
}

/// The zips the folder of `plan` goes up in, `zip_name` (`Fotos.zip`) being
/// the name of a single one: that, if it surely takes at most `whole_max`
/// (its files aren't compressed yet: they count whole); else several of at
/// most `volume_max`, in the folder's order. A file that alone may take
/// more has one of its own, as large as it. The same folder always gives
/// the same ones, and a change in it only those from there on.
pub fn volumes(plan: ZipPlan, zip_name: &str, whole_max: u64, volume_max: u64) -> Vec<Volume> {
    let one = |plan| {
        vec![Volume {
            name: zip_name.to_string(),
            plan,
        }]
    };
    let files = plan.entries.iter().filter(|entry| !entry.dir).count();
    if files < 2 || plan.entries.iter().map(Entry::most).sum::<u64>() <= whole_max {
        return one(plan);
    }
    let links = plan.links;
    let mut groups: Vec<Vec<Entry>> = Vec::new();
    let mut used = 0u64;
    let mut has_file = false;
    for entry in plan.entries {
        let most = entry.most();
        // A folder's own entry never begins a zip, nor do folders alone
        // make one: it would be a zip of nothing.
        let fits = entry.dir || !has_file || used + most <= volume_max;
        match groups.last_mut() {
            Some(group) if fits => {
                used += most;
                has_file |= !entry.dir;
                group.push(entry);
            }
            _ => {
                used = most;
                has_file = !entry.dir;
                groups.push(vec![entry]);
            }
        }
    }
    if groups.len() < 2 {
        return one(ZipPlan::of(groups.into_iter().flatten().collect(), links));
    }
    let digits = groups.len().to_string().len().max(3);
    let folder = zip_name.strip_suffix(".zip").unwrap_or(zip_name);
    groups
        .into_iter()
        .enumerate()
        .map(|(index, entries)| Volume {
            name: format!("{folder}.{:0digits$}.zip", index + 1),
            plan: ZipPlan::of(entries, 0),
        })
        .collect()
}

impl ZipPlan {
    fn of(entries: Vec<Entry>, links: u64) -> Self {
        let files = || entries.iter().filter(|entry| !entry.dir);
        Self {
            total: files().map(|entry| entry.size).sum(),
            newest: files().filter_map(|entry| entry.modified).max(),
            links,
            entries,
        }
    }

    /// What its zip is made of, as a hash: what `made_from` compares.
    pub fn fingerprint(&self) -> String {
        let mut hash = Sha256::new();
        for entry in &self.entries {
            let date = dos_time(entry.modified);
            hash.update(entry.name.as_bytes());
            hash.update(format!(
                "\0{}\0{}\0{}\n",
                entry.size,
                date.datepart(),
                date.timepart()
            ));
        }
        hex::encode(hash.finalize())
    }
}

/// The volumes of a folder already in O2, written down next to its zips
/// (`volumes.json`): each is deleted once up, and the size a zip has is only
/// known by making it.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct SentVolumes {
    sent: Vec<SentVolume>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct SentVolume {
    name: String,
    /// What it was made of (`ZipPlan::fingerprint`).
    fingerprint: String,
    /// The folder of O2 it went to (`None`: the root).
    folder_id: Option<u64>,
    size: u64,
}

impl SentVolumes {
    pub const FILE: &str = "volumes.json";

    /// Those of the folder whose zips are made in `work`. None written
    /// down, or not readable: they are made again, and the upload finds
    /// them there.
    pub fn read(work: &Path) -> Self {
        std::fs::read(work.join(Self::FILE))
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    /// The size of `volume` as it went up to `folder_id`, if it did and its
    /// files are the same since.
    pub fn size_of(&self, volume: &Volume, folder_id: Option<u64>) -> Option<u64> {
        let fingerprint = volume.plan.fingerprint();
        self.sent
            .iter()
            .find(|sent| {
                sent.name == volume.name
                    && sent.folder_id == folder_id
                    && sent.fingerprint == fingerprint
            })
            .map(|sent| sent.size)
    }

    /// The volume `name`, made of `fingerprint`, is up in `folder_id`.
    /// Written aside, then put in place: never half of it.
    pub fn add(
        &mut self,
        work: &Path,
        name: String,
        fingerprint: String,
        folder_id: Option<u64>,
        size: u64,
    ) -> std::io::Result<()> {
        self.sent
            .retain(|sent| sent.name != name || sent.folder_id != folder_id);
        self.sent.push(SentVolume {
            name,
            fingerprint,
            folder_id,
            size,
        });
        let aside = work.join(format!("{}.new", Self::FILE));
        std::fs::write(&aside, serde_json::to_vec(self)?)?;
        std::fs::rename(&aside, work.join(Self::FILE))
    }
}

/// Leave nothing in `work` but the list of what is up: the room of a zip
/// of the folder as it was, or cut short, is for the next one.
pub fn clear(work: &Path) {
    for entry in std::fs::read_dir(work).into_iter().flatten().flatten() {
        if entry.file_name() != SentVolumes::FILE {
            let _ = std::fs::remove_file(entry.path());
        }
    }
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
        // What may take 4 GiB or more needs ZIP64, written only when asked.
        .large_file(entry.most() >= u32::MAX as u64);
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

    /// A plan of files and folders (`/` at the end) of those sizes.
    fn planned(entries: &[(&str, u64)]) -> ZipPlan {
        let entries = entries
            .iter()
            .map(|(name, size)| Entry {
                name: name.to_string(),
                path: PathBuf::from(name),
                dir: name.ends_with('/'),
                size: *size,
                modified: Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
            })
            .collect();
        ZipPlan::of(entries, 2)
    }

    fn names(volumes: &[Volume]) -> Vec<(&str, Vec<&str>)> {
        volumes
            .iter()
            .map(|volume| {
                let entries = volume.plan.entries.iter().map(|e| e.name.as_str());
                (volume.name.as_str(), entries.collect())
            })
            .collect()
    }

    #[test]
    fn a_large_folder_goes_in_several_zips() {
        const GIB: u64 = 1 << 30;
        let split = |plan| volumes(plan, "Fotos.zip", 4 * GIB, 4000 << 20);
        // Up to 4 GiB, one, with everything.
        let small = split(planned(&[("a/", 0), ("a/1.jpg", 2 * GIB), ("a/2.jpg", GIB)]));
        assert_eq!(names(&small), [("Fotos.zip", vec!["a/", "a/1.jpg", "a/2.jpg"])]);
        assert_eq!((small[0].plan.total, small[0].plan.links), (3 * GIB, 2));
        // More: in its order, none past the limit, and no entry lost.
        let large = [
            ("a/", 0),
            ("a/1.jpg", 2 * GIB),
            ("a/2.jpg", GIB),
            ("a/3.jpg", 2 * GIB),
            ("b/", 0),
            ("b/película.mkv", 9 * GIB),
            ("c/", 0),
            ("d/", 0),
            ("d/1.txt", 10),
            ("d/2.txt", 20),
            ("z/", 0),
        ];
        let split_up = split(planned(&large));
        assert_eq!(
            names(&split_up),
            [
                ("Fotos.001.zip", vec!["a/", "a/1.jpg", "a/2.jpg"]),
                ("Fotos.002.zip", vec!["a/3.jpg", "b/"]),
                // One over the limit goes by itself (in parts), and folders
                // alone never make a zip.
                ("Fotos.003.zip", vec!["b/película.mkv", "c/", "d/"]),
                ("Fotos.004.zip", vec!["d/1.txt", "d/2.txt", "z/"]),
            ]
        );
        let totals: Vec<u64> = split_up.iter().map(|volume| volume.plan.total).collect();
        assert_eq!(totals, [3 * GIB, 2 * GIB, 9 * GIB, 30]);
        // A file added at the end leaves the first ones as they were.
        let mut more = large.to_vec();
        more.push(("z/nuevo.mkv", 4 * GIB));
        let again = split(planned(&more));
        assert_eq!(again.len(), 5);
        for (before, now) in split_up.iter().zip(&again).take(3) {
            assert_eq!(before.plan.fingerprint(), now.plan.fingerprint());
        }
        // One file, however large, is one zip: splitting can't help.
        let film = split(planned(&[("b/", 0), ("b/película.mkv", 9 * GIB)]));
        assert_eq!(names(&film), [("Fotos.zip", vec!["b/", "b/película.mkv"])]);
        // Files that may just not fit (they aren't compressed yet) split.
        let two = |a, b| split(planned(&[(a, 2 * GIB), (b, 2 * GIB - 1000)])).len();
        assert_eq!((two("1.mp4", "2.mp4"), two("1.mp4", "2.iso")), (1, 2));
        // From a thousand on, the names still sort in order.
        let many: Vec<(String, u64)> = (0..1000).map(|n| (format!("{n:04}"), 3 * GIB)).collect();
        let many: Vec<(&str, u64)> = many.iter().map(|(n, size)| (n.as_str(), *size)).collect();
        let many = split(planned(&many));
        assert_eq!((many.len(), many[0].name.as_str()), (1000, "Fotos.0001.zip"));
    }

    #[test]
    fn a_zip_never_takes_more_than_reckoned() {
        // Files that don't compress, deflated (the worst for its fast level:
        // bytes it gives nine bits), and many tiny ones.
        let root = std::env::temp_dir().join(format!("o2-zip-most-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let noise: Vec<u8> = (0..3_000_000)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                144 + (seed % 112) as u8
            })
            .collect();
        std::fs::write(root.join("ruido.bin"), noise).unwrap();
        for n in 0..200 {
            std::fs::write(root.join(format!("sub/{}{n}.txt", "ñ".repeat(100))), "x").unwrap();
        }
        let out = root.with_extension("zip");
        let plan = plan(&root).unwrap();
        build(&plan, &out, |_| {}, &AtomicBool::new(false)).unwrap();
        let most: u64 = plan.entries.iter().map(Entry::most).sum();
        let size = std::fs::metadata(&out).unwrap().len();
        assert!(size > 3_300_000 && size <= most, "{size} of {most}");
        // Stored, it takes what it is.
        let sized = |name: &str| planned(&[(name, 1 << 30)]).entries[0].most() - (1 << 30);
        assert!(sized("v.mp4") < 1000 && sized("v.iso") > 1 << 27);
        std::fs::remove_file(out).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn remembers_the_volumes_that_are_up() {
        let work = std::env::temp_dir().join(format!("o2-zip-sent-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&work).unwrap();
        let volume = |name: &str, size: u64| Volume {
            name: name.into(),
            plan: planned(&[("a.jpg", size)]),
        };
        let first = volume("F.001.zip", 10);
        let mut sent = SentVolumes::read(&work);
        assert_eq!(sent.size_of(&first, Some(7)), None);
        let add = |sent: &mut SentVolumes, volume: &Volume, folder, size| {
            let (name, made_of) = (volume.name.clone(), volume.plan.fingerprint());
            sent.add(&work, name, made_of, folder, size).unwrap();
        };
        add(&mut sent, &first, Some(7), 100);
        add(&mut sent, &first, None, 100);
        // Read back: that one, into that folder, while its files are those.
        let sent = SentVolumes::read(&work);
        assert_eq!(sent.size_of(&first, Some(7)), Some(100));
        assert_eq!(sent.size_of(&first, None), Some(100));
        assert_eq!(sent.size_of(&first, Some(8)), None);
        assert_eq!(sent.size_of(&volume("F.002.zip", 10), Some(7)), None);
        assert_eq!(sent.size_of(&volume("F.001.zip", 11), Some(7)), None);
        // Up again after a change: only as it is now.
        let mut sent = sent;
        add(&mut sent, &volume("F.001.zip", 11), Some(7), 111);
        assert_eq!(sent.size_of(&first, Some(7)), None);
        assert_eq!(sent.size_of(&volume("F.001.zip", 11), Some(7)), Some(111));
        // Clearing the folder for the next zip keeps the list.
        std::fs::write(work.join("F.002.zip.partial"), "PK").unwrap();
        clear(&work);
        let left: Vec<_> = std::fs::read_dir(&work).unwrap().flatten().collect();
        assert_eq!(left.len(), 1);
        assert_eq!(SentVolumes::read(&work).sent, sent.sent);
        // Not readable: as if there were none.
        std::fs::write(work.join(SentVolumes::FILE), "{").unwrap();
        assert!(SentVolumes::read(&work).sent.is_empty());
        std::fs::remove_dir_all(work).unwrap();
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
