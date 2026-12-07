use serde::{Deserialize, Serialize};

/// A folder as returned by `o2cloud ls --json`: an item of `kind`
/// `folder`, whose `ids` hold its one ID.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteFolder {
    /// `ids` from the CLI; `id` in the app's own listing cache.
    #[serde(
        rename(deserialize = "ids"),
        alias = "id",
        deserialize_with = "first_id"
    )]
    pub id: u64,
    /// O2 keeps a folder created with a name of only emoji with none
    /// (CLI 1.6.0 lists it with an empty one): it shows as «(sin nombre)».
    #[serde(default = "unnamed_folder", deserialize_with = "folder_name")]
    pub name: String,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub size: u64,
}

/// A file as returned by `o2cloud ls --json`: an item of `kind` `file`.
/// The app uploads files over 4 GB in its own chunks, each a file of one
/// ID; a file the CLI split (`ids` with several) is listed by its first.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteFile {
    /// `ids` from the CLI; `id` in the app's own listing cache.
    #[serde(
        rename(deserialize = "ids"),
        alias = "id",
        deserialize_with = "first_id"
    )]
    pub id: u64,
    /// `null` or missing reads as empty: one odd file doesn't fail a list.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub name: String,
    #[serde(default)]
    pub size: Option<u64>,
    /// `o2cloud ls --json` renders dates as ISO-8601 strings (or null).
    #[serde(default)]
    pub date: Option<String>,
    /// When it was added to the account (CLI 1.9.0): a rename or move
    /// doesn't change it. `None` with older CLIs or a file O2 didn't say.
    #[serde(default)]
    pub added: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
}

/// A folder's listing (`o2cloud ls --json`): its path, folders and files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LsResponse {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub folders: Vec<RemoteFolder>,
    #[serde(default)]
    pub files: Vec<RemoteFile>,
}

impl LsResponse {
    /// From an `ls`/`find --json` run: its folder and file items, and the
    /// path in its summary.
    pub fn from_run(run: &crate::cli::Run) -> Result<Self, String> {
        Ok(Self {
            path: run.summary["path"].as_str().unwrap_or_default().to_string(),
            folders: run.items_of("folder")?,
            files: run.items_of("file")?,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PartRef {
    pub id: u64,
    pub name: String,
    pub size: u64,
}

/// A file as the app presents it: a normal object, an app chunk group
/// (`<name>.o2part.001`, ... plus `.o2manifest.json`), or a CLI split group
/// (`<name>.001`, ... plus `.o2split.json`).
#[derive(Debug, Clone, Serialize)]
pub struct LogicalFile {
    pub name: String,
    pub size: u64,
    pub date: Option<String>,
    /// When it was added to the account (CLI 1.9.0); for a file in parts,
    /// its first part's.
    pub added: Option<String>,
    pub chunked: bool,
    /// True for a CLI-native split, downloaded by asking the CLI to join it.
    pub cli_split: bool,
    pub manifest_id: Option<u64>,
    pub normal_id: Option<u64>,
    pub parts: Vec<PartRef>,
    /// True when chunks exist but the manifest is missing.
    pub incomplete: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct VirtualFolder {
    pub key: String,
    pub name: String,
    pub files: u64,
    pub size: u64,
    /// "camera", "year", "label-<kind>", "music-folder" or "music-album"
    pub kind: String,
    /// A label's cover, a signed O2 URL (it opens without the session).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    /// Where a place is, in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    /// A moment's date (ISO).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// An album's artist, or «Varios artistas».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// A person's face: the large picture of its cover and where the face
    /// is in it, to show the face rather than the whole photo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<Face>,
}

/// Where a face is in a picture, in fractions of it from its top left.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Face {
    /// The picture (a signed O2 URL, about 1440 px).
    pub image: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A point on the map.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Location {
    pub lat: f64,
    pub lon: f64,
}

/// A song for the player.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    #[serde(rename(deserialize = "ids"), deserialize_with = "first_id")]
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
    /// Seconds.
    #[serde(default)]
    pub duration: Option<f64>,
    /// A signed O2 URL that streams it.
    pub url: String,
    #[serde(flatten)]
    pub tags: SongTags,
    /// Its album in Música: it opens as `media:music-album:<album_key>`.
    #[serde(default, skip_deserializing)]
    pub album_key: String,
}

/// A song's tags, as `o2cloud media music --json` gives them (from CLI
/// 1.5.0 on). Each is `None` where the file has none, and with older CLIs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SongTags {
    #[serde(default, deserialize_with = "tag_text")]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "tag_text")]
    pub artist: Option<String>,
    #[serde(default, deserialize_with = "tag_text")]
    pub album: Option<String>,
    /// Its number in the album.
    #[serde(default, deserialize_with = "tag_number")]
    pub track: Option<u32>,
    #[serde(default, deserialize_with = "tag_text")]
    pub genre: Option<String>,
}

/// One photo of a moment or place's slideshow.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Slide {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub date: Option<String>,
    /// The large thumbnail (about 1440 px), a signed O2 URL.
    pub preview: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LogicalListing {
    pub path: String,
    pub folders: Vec<RemoteFolder>,
    pub files: Vec<LogicalFile>,
    pub warnings: Vec<String>,
    pub virtual_folders: Vec<VirtualFolder>,
    /// True when this is the last listing saved on disk; refresh in the
    /// background after showing it.
    #[serde(default)]
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkManifest {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub chunk_size: u64,
    pub parts: Vec<ManifestPart>,
    #[serde(default)]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestPart {
    pub name: String,
    pub size: u64,
    #[serde(default)]
    pub sha256: Option<String>,
}

/// Manifest for a file split by the CLI (`name.001`, `name.002`, …). The
/// app writes it in a later stage so a CLI split can still be verified.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliSplitManifest {
    pub format: String,
    #[serde(default)]
    pub version: u32,
    pub name: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub part_size: Option<u64>,
    #[serde(default)]
    pub parts: Vec<ManifestPart>,
    #[serde(default)]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    /// Show a virtual "Cámara" folder at the root and hide its media from the
    /// root listing. Purely a UI view; nothing is moved in O2.
    #[serde(default = "default_true")]
    pub group_camera: bool,
    /// Hash non-media files during preflight so renamed duplicates already in
    /// the shared library are found before uploading. Off by default because
    /// it reads every selected file once.
    #[serde(default)]
    pub hash_non_media: bool,
    /// The slideshow's music: a bundled track's name, or "none".
    #[serde(default = "default_slideshow_music")]
    pub slideshow_music: String,
    /// The most uploads may send, in bytes a second (the CLI's
    /// `--bwlimit`); none or 0, no limit.
    #[serde(default)]
    pub upload_limit: Option<u64>,
    /// The most downloads may receive, the same way.
    #[serde(default)]
    pub download_limit: Option<u64>,
    /// Folder uploads don't create, in O2, folders with nothing to upload
    /// in them or below: O2 allows about 10,000 folders an account.
    #[serde(default = "default_true")]
    pub skip_empty_folders: bool,
    /// "auto" (the system's), "light" or "dark".
    #[serde(default = "default_theme")]
    pub theme: String,
}

fn default_theme() -> String {
    "auto".to_string()
}

impl AppSettings {
    /// The window's theme: None follows the system.
    pub fn window_theme(&self) -> Option<tauri::Theme> {
        match self.theme.as_str() {
            "light" => Some(tauri::Theme::Light),
            "dark" => Some(tauri::Theme::Dark),
            _ => None,
        }
    }
}

fn default_slideshow_music() -> String {
    "forget-me-not".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            group_camera: true,
            hash_non_media: false,
            slideshow_music: default_slideshow_music(),
            upload_limit: None,
            download_limit: None,
            skip_empty_folders: true,
            theme: default_theme(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CliInfo {
    pub path: String,
    pub version: String,
    pub source: String,
    pub available: bool,
    /// False when the CLI is older than the version the app needs.
    pub supported: bool,
    pub minimum_version: String,
}

/// Storage figures shared by `status --json` and `quota --json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StorageSpace {
    #[serde(default)]
    pub quota: u64,
    #[serde(default)]
    pub used: u64,
    #[serde(default)]
    pub free: u64,
    /// Bytes in the trash (`trash` in the CLI's JSON).
    #[serde(default, alias = "trash")]
    pub softdeleted: u64,
    /// The plan has no storage limit.
    #[serde(default)]
    pub nolimit: bool,
}

/// The account item of `o2cloud status --json`, with the summary's
/// `storage` (see `from_run`).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct StatusOutput {
    #[serde(default)]
    pub logged_in: bool,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub renews_silently: bool,
    #[serde(default)]
    pub storage: Option<StorageSpace>,
    /// Where the session is kept: `keychain` or `file`.
    #[serde(default)]
    pub stored: Option<String>,
}

impl StatusOutput {
    pub fn from_run(run: &crate::cli::Run) -> Result<Self, String> {
        let mut status: StatusOutput = run
            .items_of::<StatusOutput>("account")?
            .into_iter()
            .next()
            .unwrap_or_default();
        if status.storage.is_none() && !run.summary["storage"].is_null() {
            status.storage = serde_json::from_value(run.summary["storage"].clone()).ok();
        }
        Ok(status)
    }
}

/// The folder `o2cloud mkdir --json` made or found: the last of the
/// path's folders it lists, each `created` or `exists`.
#[derive(Debug, Clone)]
pub struct MkdirOutput {
    pub id: u64,
    pub created: bool,
}

impl MkdirOutput {
    pub fn from_run(run: &crate::cli::Run) -> Result<Self, String> {
        let last = run
            .items
            .iter()
            .rev()
            .find(|item| item["kind"] == "folder")
            .ok_or("El CLI no devolvió la carpeta.")?;
        Ok(Self {
            id: last["ids"][0]
                .as_u64()
                .ok_or("El CLI no devolvió el ID de la carpeta.")?,
            created: last["action"] == "created",
        })
    }
}

/// A file's item from `o2cloud upload --json` (or its `item` event). `ids`
/// has one ID, or one per part for a file the CLI split (over its 4 GB
/// limit); the app chunks first, so it expects one.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UploadOutput {
    #[serde(default)]
    pub ids: Vec<u64>,
    /// What the CLI did: `uploaded`, `updated`, `skipped`, `differs`…
    #[serde(default)]
    pub action: Option<String>,
    /// Extra copies of its parts (a part there twice) the CLI moved to the
    /// trash (1.6.0).
    #[serde(default)]
    pub duplicates_trashed: Vec<u64>,
    /// The SHA-256 of the file, when the CLI sent all of it in this run.
    #[serde(default)]
    pub sha256: Option<String>,
}

impl UploadOutput {
    /// The single media ID, or a clear error when the CLI split the upload.
    pub fn single_id(&self) -> Result<u64, String> {
        match self.ids.as_slice() {
            [id] => Ok(*id),
            [] => Err("El CLI no devolvió el ID del archivo subido.".into()),
            parts => Err(format!(
                "El CLI ha dividido el archivo en {} partes por superar su límite de 4 GB. \
                 La app trocea los archivos antes de subirlos; actualiza la app.",
                parts.len()
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionStatus {
    pub logged_in: bool,
    pub raw: String,
    pub phone: Option<String>,
    pub since: Option<String>,
    pub session: Option<String>,
    pub renews_silently: bool,
    pub storage: Option<StorageSpace>,
    /// Where the CLI keeps the session: `keychain` or `file`.
    pub stored: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CliRelease {
    pub current: String,
    pub latest: Option<String>,
    pub update_available: bool,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TransferProgress {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub phase: String,
    pub current: u64,
    pub total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub message: String,
}

/// The first of an item's `ids` (a file or folder has one; a file the CLI
/// split, one per part), or a single ID as the app stores it itself.
pub(crate) fn first_id<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Ids {
        One(u64),
        Many(Vec<u64>),
    }
    match Ids::deserialize(deserializer)? {
        Ids::One(id) => Ok(id),
        Ids::Many(ids) => ids
            .first()
            .copied()
            .ok_or_else(|| serde::de::Error::custom("an item without ids")),
    }
}

fn null_as_empty<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

/// What a folder with no name shows as.
pub const UNNAMED_FOLDER: &str = "(sin nombre)";

fn unnamed_folder() -> String {
    UNNAMED_FOLDER.to_string()
}

fn folder_name<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let name = null_as_empty(deserializer)?;
    Ok(if name.is_empty() {
        UNNAMED_FOLDER.to_string()
    } else {
        name
    })
}

/// A tag's text, trimmed and without control characters. Empty, `null` or
/// not text reads as none: one odd tag doesn't fail a list.
fn tag_text<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let serde_json::Value::String(text) = serde_json::Value::deserialize(deserializer)? else {
        return Ok(None);
    };
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    let text = text.trim();
    Ok((!text.is_empty()).then(|| text.to_string()))
}

/// A track number: `7`, or the `7` of `"7/12"`. Zero or anything else reads
/// as none.
fn tag_number<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    let number = match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
        serde_json::Value::String(s) => {
            let digits: String = s.trim().chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        }
        _ => None,
    };
    Ok(number.filter(|n| *n > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_with_no_name_is_listed() {
        let listing: LsResponse = serde_json::from_str(
            r#"{"path":"/","folders":[{"ids":[7],"name":""},{"ids":[8]},{"ids":[9],"name":null},{"ids":[10],"name":"Fotos"}],"files":[]}"#,
        )
        .unwrap();
        let names: Vec<&str> = listing.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [UNNAMED_FOLDER, UNNAMED_FOLDER, UNNAMED_FOLDER, "Fotos"]
        );
    }

    #[test]
    fn a_file_with_no_name_still_reads() {
        let files: Vec<RemoteFile> =
            serde_json::from_str(r#"[{"ids":[1],"name":null},{"ids":[2]},{"ids":[3],"name":"a"}]"#)
                .unwrap();
        let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["", "", "a"]);
    }

    #[test]
    fn song_tags_read_leniently() {
        let tags: Vec<SongTags> = serde_json::from_str(
            r#"[{"title":"  Bohemian Rhapsody ","artist":"Queen","album":"A Night at the Opera","track":11,"genre":"Rock"},
                {"title":null,"artist":"","album":"a\u001fb","track":"7/12","genre":3},
                {"track":0},
                {}]"#,
        )
        .unwrap();
        assert_eq!(tags[0].title.as_deref(), Some("Bohemian Rhapsody"));
        assert_eq!(tags[0].track, Some(11));
        assert_eq!(tags[0].genre.as_deref(), Some("Rock"));
        // Empty and odd values are none; control characters go.
        assert_eq!(tags[1].title, None);
        assert_eq!(tags[1].artist, None);
        assert_eq!(tags[1].album.as_deref(), Some("ab"));
        assert_eq!(tags[1].track, Some(7));
        assert_eq!(tags[1].genre, None);
        assert_eq!(tags[2].track, None);
        // An older CLI: no tags at all.
        assert!(tags[3].title.is_none() && tags[3].album.is_none() && tags[3].track.is_none());
    }
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    #[test]
    fn the_theme_follows_the_system_unless_chosen() {
        // Settings saved before there was a theme: the system's.
        let old: AppSettings = serde_json::from_str(r#"{"group_camera":true}"#).unwrap();
        assert_eq!(old.theme, "auto");
        assert_eq!(old.window_theme(), None);
        let with = |theme: &str| AppSettings { theme: theme.into(), ..AppSettings::default() };
        assert_eq!(with("light").window_theme(), Some(tauri::Theme::Light));
        assert_eq!(with("dark").window_theme(), Some(tauri::Theme::Dark));
        assert_eq!(with("purple").window_theme(), None);
    }
}
