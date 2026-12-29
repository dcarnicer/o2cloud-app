use serde::{Deserialize, Serialize};

use crate::cli_schema::{Action, Envelope, Item, Kind, Reason};

/// A folder as the app keeps it: in a folder's listing (`LsResponse`, also
/// saved on disk by `cache`) and for the front. Its serde shape is what CLI
/// 1.x printed and the app 0.5.6 saved; the CLI's 2.x items are mapped into
/// it (`from_item`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteFolder {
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

/// A file as the app keeps it. As with `RemoteFolder`, its serde shape is
/// the one from before 2.x, and `from_item` maps the CLI's items into it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteFile {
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

/// A folder's listing as the app keeps it, and saves it in its listing
/// cache (`cache`, `listings.json`): the shape CLI 1.x printed, so what the
/// app 0.5.6 saved still loads. `from_envelope` reads the CLI's `ls`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LsResponse {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub folders: Vec<RemoteFolder>,
    #[serde(default)]
    pub files: Vec<RemoteFile>,
}

/// A file or folder as the CLI lists it (schema 2): `ls`, `ls -a`, `find`,
/// `media`, `labels <id>`. A file stored in parts is listed as its parts
/// (`.001`, `.002`…), one ID each.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ListedItem {
    #[serde(flatten)]
    pub item: Item,
    /// How many files a folder of `ls` has (`null` with `--folder-only`;
    /// none in `find`).
    #[serde(default)]
    pub files: Option<u64>,
}

/// The `summary` of `ls --json`: the folder's path (none with `-a`).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ListingSummary {
    #[serde(default)]
    pub path: Option<String>,
}

impl RemoteFolder {
    /// A folder the CLI listed; `None` for a file, or a folder with no ID.
    /// Its size and file count are 0 where the CLI doesn't say (`find`,
    /// `ls --folder-only`).
    pub fn from_item(listed: ListedItem) -> Option<Self> {
        if listed.item.kind != Some(Kind::Folder) {
            return None;
        }
        Some(Self {
            id: listed.item.id()?,
            name: folder_name_or_unnamed(listed.item.name),
            files: listed.files.unwrap_or(0),
            size: listed.item.size.unwrap_or(0),
        })
    }
}

impl RemoteFile {
    /// A file the CLI listed (one part of a file stored in parts is a file
    /// of its own); `None` for a folder, or a file with no ID.
    pub fn from_item(item: Item) -> Option<Self> {
        if item.kind != Some(Kind::File) {
            return None;
        }
        Some(Self {
            id: item.id()?,
            name: item.name.unwrap_or_default(),
            size: item.size,
            date: item.date,
            added: item.added,
            path: item.path,
        })
    }
}

impl LsResponse {
    /// What `ls --json` (or `ls -a --json`) listed: its folders, then its
    /// files; anything else is left out.
    pub fn from_envelope(envelope: Envelope<ListedItem, ListingSummary>) -> Self {
        let mut listing = Self {
            path: envelope.summary.path.unwrap_or_default(),
            folders: Vec::new(),
            files: Vec::new(),
        };
        for listed in envelope.items {
            match listed.item.kind {
                Some(Kind::Folder) => listing.folders.extend(RemoteFolder::from_item(listed)),
                Some(Kind::File) => listing.files.extend(RemoteFile::from_item(listed.item)),
                _ => {}
            }
        }
        listing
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
    /// The folder it is in, where a view gathers files from all over the
    /// account (Documentos); none in a folder's own listing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VirtualFolder {
    pub key: String,
    pub name: String,
    pub files: u64,
    pub size: u64,
    /// "camera", "year", "label-<kind>", "music-folder", "music-album",
    /// "music-artist" or "music-genre"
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
    /// An artist's albums in Música's «Artistas».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub albums: Option<u64>,
    /// A genre's artists in Música's «Géneros».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artists: Option<u64>,
    /// Where a person's face is in `preview` (CLI 2.1): the page cuts a
    /// round face out of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<FaceBox>,
    /// A label's cover, large (about 1440 px; CLI 2.1), a signed O2 URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// Where a face is in a picture, as fractions of its width (`x`, `w`) and
/// height (`y`, `h`) from its top left corner (`labels --json`'s `face`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct FaceBox {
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
    /// Its cover, if O2 has one (a signed O2 URL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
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
    /// Música's songs with their tags, durations and links: the columns of
    /// its table and the player, without asking the CLI again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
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
    /// Folders the user pinned to the sidebar, in their order. Absent in
    /// the settings of 0.5.6 and before: then none.
    #[serde(default)]
    pub pinned_folders: Vec<PinnedFolder>,
    /// The look chosen in Ajustes: "auto" (the system's), "light" or
    /// "dark". The window's title bar and the page follow it.
    #[serde(default = "default_theme")]
    pub theme: String,
}

impl AppSettings {
    /// The theme as it is kept: one the app doesn't know is the system's.
    pub fn normalize_theme(&mut self) {
        if !matches!(self.theme.as_str(), "auto" | "light" | "dark") {
            self.theme = default_theme();
        }
    }

    /// The theme the windows are forced to; None, the system's.
    pub fn window_theme(&self) -> Option<tauri::Theme> {
        match self.theme.as_str() {
            "light" => Some(tauri::Theme::Light),
            "dark" => Some(tauri::Theme::Dark),
            _ => None,
        }
    }
}

/// A folder pinned to the sidebar: O2's ID, which stays when it's renamed
/// or moved, and the name and path it last had, to show and open it before
/// the folder is listed again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedFolder {
    pub id: u64,
    pub name: String,
    pub path: String,
    /// The service of its account (IDs are each account's): the sidebar
    /// shows the session's service's pins. None: O2 Cloud's, as every pin
    /// from before 1.1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<crate::service::Service>,
}

fn default_slideshow_music() -> String {
    "forget-me-not".to_string()
}

fn default_true() -> bool {
    true
}

fn default_theme() -> String {
    "auto".to_string()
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
            pinned_folders: Vec::new(),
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
    /// Whether Settings can install a newer CLI from GitHub (not on macOS:
    /// see `cli::MANAGED_UPDATES`).
    pub managed_updates: bool,
}

/// Storage figures as the front reads them (`get_quota`, a session's
/// `storage`), from the CLI's `CliStorage`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct StorageSpace {
    pub quota: u64,
    pub used: u64,
    pub free: u64,
    /// Bytes in the trash (O2's name; the CLI's `trash`).
    pub softdeleted: u64,
    /// The plan has no storage limit.
    pub nolimit: bool,
}

/// Storage figures as the CLI gives them: `summary.storage` of `o2cloud
/// status --json`, and the `summary` of `o2cloud quota --json` (which adds
/// `limits`, not read).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CliStorage {
    #[serde(default)]
    pub quota: u64,
    #[serde(default)]
    pub used: u64,
    #[serde(default)]
    pub free: u64,
    /// Bytes in the trash.
    #[serde(default)]
    pub trash: u64,
    /// The plan has no storage limit.
    #[serde(default)]
    pub nolimit: bool,
}

impl From<CliStorage> for StorageSpace {
    fn from(storage: CliStorage) -> Self {
        Self {
            quota: storage.quota,
            used: storage.used,
            free: storage.free,
            softdeleted: storage.trash,
            nolimit: storage.nolimit,
        }
    }
}

/// The `account` item of `o2cloud status --json`: `{"kind":"account",
/// "logged_in":false}` alone when not logged in.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AccountItem {
    #[serde(default)]
    pub logged_in: bool,
    /// `+34…`.
    #[serde(default)]
    pub phone: Option<String>,
    /// When the session began, ISO 8601.
    #[serde(default)]
    pub since: Option<String>,
    /// `active`, `expired` or `unknown` (O2 couldn't be asked).
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub renews_silently: bool,
    /// `app` (renews itself without SMS) or `web`.
    #[serde(default)]
    pub login: Option<String>,
    /// Where the session is kept: `keychain` or `file` (`auth.json`).
    #[serde(default)]
    pub stored: Option<String>,
    /// The CLI's profile; `None` for the default one.
    #[serde(default)]
    pub profile: Option<String>,
    /// The service the session is for, `o2` or `movistar` (CLI 2.3; a
    /// session from before says `o2`). Absent when not logged in.
    #[serde(default)]
    pub service: Option<String>,
}

/// The `summary` of `o2cloud status --json`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct StatusSummary {
    /// `None` when O2 couldn't be asked, or the session isn't active.
    #[serde(default)]
    pub storage: Option<CliStorage>,
}

/// The folder `o2cloud mkdir -p --json <path>` made or found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MkdirOutput {
    pub id: u64,
    /// False when it was there already.
    pub created: bool,
}

impl MkdirOutput {
    /// From a run that worked: the CLI gives one item per folder of the
    /// path, `created` or `exists`; the last one is the folder asked for.
    pub fn from_envelope(envelope: Envelope<Item, serde_json::Value>) -> Result<Self, String> {
        let last = envelope.items.last();
        let id = last
            .and_then(Item::id)
            .ok_or_else(|| "El CLI no devolvió el ID de la carpeta.".to_string())?;
        Ok(Self {
            id,
            created: last.is_some_and(|item| item.action == Some(Action::Created)),
        })
    }
}

/// What `o2cloud upload` says of a file: an `item` of `--json-lines`, or
/// of `--json`'s `items` (schema 2). The common fields, and the upload's
/// own.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UploadItem {
    #[serde(flatten)]
    pub item: Item,
    /// A conflict's (`action: "conflict"`): the cloud's copy of another
    /// size. A part there twice, not all of it this file's, is a conflict
    /// without it (the reason is in `error`).
    #[serde(default)]
    pub existing: Option<ExistingCopy>,
    /// The SHA-256 of the file, when the CLI sent all of it in this run
    /// (not when it resumed parts, nor when it skipped the file).
    #[serde(default)]
    pub sha256: Option<String>,
    /// Extra copies of its parts (a part there twice) the CLI moved to the
    /// trash.
    #[serde(default, deserialize_with = "null_as_default")]
    pub duplicates_trashed: Vec<u64>,
}

/// The cloud's copy of a file uploaded again with another size: the CLI's
/// `existing` (1.x called it `cloud`, and so does the app's conflict).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExistingCopy {
    #[serde(default, deserialize_with = "null_as_default")]
    pub size: u64,
    /// ISO 8601.
    #[serde(default)]
    pub modified: Option<String>,
    /// Its IDs (several for a file in parts); 1.x had `id` or `parts`.
    #[serde(default, deserialize_with = "null_as_default")]
    pub ids: Vec<u64>,
}

/// A file not uploaded because the folder has one of that name with
/// another size, for the user to choose to overwrite it or not: what the
/// front shows and asks about (`UploadConflict` in main.ts). The queue
/// keeps it as JSON in `Job::conflicts`, as 0.5.x wrote it (the 1.x CLI's
/// `file` event, with `cloud`): that reads as this too.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadConflict {
    /// What to upload again to overwrite it: the file, or the folder
    /// that went as a .zip.
    #[serde(default)]
    pub local: String,
    /// The folder it was going to, for a file inside an uploaded folder:
    /// not the job's, which is where the folder went. Both absent for a
    /// file uploaded on its own (and in a queue saved by 1.6.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_path: Option<String>,
    /// A folder sent as a .zip: uploading it again zips it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub zip: bool,
    #[serde(default)]
    pub name: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub size: u64,
    /// ISO 8601.
    #[serde(default)]
    pub modified: Option<String>,
    /// The cloud's copy.
    #[serde(default)]
    pub cloud: ExistingCopy,
}

/// What an upload did with a file, as the app keeps it (`UploadItem` read
/// into the app's terms). A file the CLI split (one over 4 GiB, or one whose
/// parts from an older CLI were there: `transfer::goes_in_parts`) has its
/// `parts`; any other has one `id`.
#[derive(Debug, Clone, Default)]
pub struct UploadOutput {
    /// A whole file's ID.
    pub id: Option<u64>,
    /// A file stored in parts: the parts' IDs, in order. A resumed upload
    /// lists them all, those that were already there too.
    pub parts: Vec<u64>,
    /// Why the CLI skipped it: `same` (already there; the IDs are the
    /// cloud's). None for one it uploaded.
    pub reason: Option<Reason>,
    /// Extra copies of its parts (a part there twice) the CLI moved to the
    /// trash.
    pub duplicates_trashed: Vec<u64>,
    /// The SHA-256 of the file, when the CLI sent all of it in this run.
    pub sha256: Option<String>,
}

impl From<UploadItem> for UploadOutput {
    fn from(upload: UploadItem) -> Self {
        let mut ids = upload.item.ids;
        let (id, parts) = match ids.len() {
            1 => (ids.pop(), Vec::new()),
            _ => (None, ids),
        };
        Self {
            id,
            parts,
            reason: upload
                .item
                .reason
                .filter(|_| upload.item.action == Some(Action::Skipped)),
            duplicates_trashed: upload.duplicates_trashed,
            sha256: upload.sha256,
        }
    }
}

impl UploadOutput {
    /// The single media ID, or a clear error when the CLI split the upload.
    pub fn single_id(&self) -> Result<u64, String> {
        if let Some(id) = self.id {
            return Ok(id);
        }
        if !self.parts.is_empty() {
            return Err(format!(
                "El CLI ha dividido el archivo en {} partes por superar su límite de 4 GB. \
                 La app trocea los archivos antes de subirlos; actualiza la app.",
                self.parts.len()
            ));
        }
        Err("El CLI no devolvió el ID del archivo subido.".into())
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
    /// `app` or `web` (see `AccountItem`).
    pub login: Option<String>,
    /// Where the CLI keeps the session: `keychain` or `file`.
    pub stored: Option<String>,
    /// The CLI's profile; `None` for the default one.
    pub profile: Option<String>,
    pub storage: Option<StorageSpace>,
    /// The service of the stored session (see `crate::service`), as the
    /// CLI says it; `None` when there is none (logged out) or the CLI names
    /// one the app doesn't know.
    pub service: Option<crate::service::Service>,
    /// The services the CLI can log in to: O2 Cloud, and Movistar Cloud
    /// when its `capabilities` has the `services` feature (2.3). Empty
    /// where the front isn't told (the session checks before a command).
    pub services: Vec<crate::service::Service>,
    /// Whether the CLI can do its app login (the session that renews
    /// itself without SMS, `login_app` in its `capabilities`).
    pub app_login: bool,
}

impl SessionStatus {
    /// No session the app can use, as a `status` that failed for it said
    /// (`raw`): the front's own for that case (`refreshSession`).
    pub fn logged_out(raw: String) -> Self {
        Self {
            logged_in: false,
            raw,
            phone: None,
            since: None,
            session: None,
            renews_silently: false,
            login: None,
            stored: None,
            profile: None,
            storage: None,
            service: None,
            services: Vec::new(),
            app_login: false,
        }
    }
}

/// Face recognition, as `o2cloud faces --json` gives it (CLI 2.3): its
/// summary's `state` and `status`, and for `faces on|off`, `changed`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FacesState {
    /// `on`, `off`, `turning_on`, `not_offered`, or the service's own word
    /// for a state the CLI doesn't know (passed on as it is).
    #[serde(default)]
    pub state: String,
    /// The service's word (`active`, `activatable`, `activating`,
    /// `notactivatable`…).
    #[serde(default)]
    pub status: String,
    /// Whether `faces on|off` changed it; `None` for `faces` alone.
    #[serde(default)]
    pub changed: Option<bool>,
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

fn null_as_empty<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

/// `null` as the type's default (0, an empty list), not an error: for the
/// CLI's counts and lists, and what the queue kept of them.
pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// What a folder with no name shows as.
pub const UNNAMED_FOLDER: &str = "(sin nombre)";

fn unnamed_folder() -> String {
    UNNAMED_FOLDER.to_string()
}

fn folder_name<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(folder_name_or_unnamed(Option::<String>::deserialize(
        deserializer,
    )?))
}

/// A folder's name, or «(sin nombre)» for none.
fn folder_name_or_unnamed(name: Option<String>) -> String {
    match name {
        Some(name) if !name.is_empty() => name,
        _ => UNNAMED_FOLDER.to_string(),
    }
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

    /// What CLI 2.2.0 wrote (tests/fixtures/cli2, MANIFEST.md there).
    fn fixture<I, S>(name: &str) -> Envelope<I, S>
    where
        I: serde::de::DeserializeOwned,
        S: serde::de::DeserializeOwned + Default,
    {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/cli2")
            .join(name);
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        crate::cli_schema::parse_envelope(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    #[test]
    fn a_folder_with_no_name_is_listed() {
        // As a listing saved by the app 0.5.6 (CLI 1.x's shape).
        let listing: LsResponse = serde_json::from_str(
            r#"{"path":"/","folders":[{"id":7,"name":""},{"id":8},{"id":9,"name":null},{"id":10,"name":"Fotos"}],"files":[]}"#,
        )
        .unwrap();
        let names: Vec<&str> = listing.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [UNNAMED_FOLDER, UNNAMED_FOLDER, UNNAMED_FOLDER, "Fotos"]
        );
        // And as CLI 2.x lists it.
        let envelope = crate::cli_schema::parse_envelope(
            r#"{"schema":2,"command":"ls","run":"r","items":[{"kind":"folder","ids":[7],"name":"","path":"/","folderid":1,"files":0,"size":0},{"kind":"folder","ids":[9],"name":null,"path":"/","folderid":1,"files":null,"size":null}],"summary":{"path":"/"}}"#,
        )
        .unwrap();
        let listing = LsResponse::from_envelope(envelope);
        let names: Vec<&str> = listing.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, [UNNAMED_FOLDER, UNNAMED_FOLDER]);
    }

    #[test]
    fn reads_ls_as_cli_2_2_writes_it() {
        // The root: its folders (the app's hidden one too), its own files
        // and the phone's photos, which have no folder.
        let root = LsResponse::from_envelope(fixture("ls-root.json"));
        assert_eq!(root.path, "/");
        let folders: Vec<(u64, &str, u64, u64)> = root
            .folders
            .iter()
            .map(|f| (f.id, f.name.as_str(), f.files, f.size))
            .collect();
        assert_eq!(
            folders,
            [
                (6, ".o2cloud-gui", 1, 2048),
                (5, "Documentos", 1, 180000),
                (2, "Fotos", 6, 4986236800),
                (4, "Música", 3, 10100000),
            ]
        );
        let files: Vec<(u64, &str)> = root.files.iter().map(|f| (f.id, f.name.as_str())).collect();
        assert_eq!(files, [(111, "IMG_0001.jpg"), (112, "notas.txt")]);
        let photo = &root.files[0];
        assert_eq!(photo.size, Some(3100000));
        assert_eq!(photo.date.as_deref(), Some("2026-10-05T11:00:00Z"));
        assert_eq!(photo.added.as_deref(), Some("2026-11-30T08:15:00Z"));
        assert_eq!(photo.path.as_deref(), Some("/IMG_0001.jpg"));

        // A folder by ID: a file stored in parts is its parts, one ID each.
        let fotos = LsResponse::from_envelope(fixture("ls-folder.json"));
        assert_eq!(fotos.path, "/Fotos");
        assert_eq!(fotos.folders.len(), 1);
        let ids: Vec<u64> = fotos.files.iter().map(|f| f.id).collect();
        assert_eq!(ids, [101, 106, 107, 104]);
        assert_eq!(fotos.files[1].name, "vacaciones.mov.001");

        // By path; `--folder-only`, whose folders don't say what they hold.
        let by_path = LsResponse::from_envelope(fixture("ls-folder-path.json"));
        assert_eq!(
            (by_path.path.as_str(), by_path.files.len()),
            ("/Fotos/2024", 2)
        );
        let own = LsResponse::from_envelope(fixture("ls-root-folder-only.json"));
        assert_eq!(own.files.iter().map(|f| f.id).collect::<Vec<_>>(), [112]);
        assert!(own.folders.iter().all(|f| f.files == 0 && f.size == 0));
        let empty = LsResponse::from_envelope(fixture("ls-empty-folder.json"));
        assert!(empty.folders.is_empty() && empty.files.is_empty());

        // `ls -a`: every file, no path.
        let all = LsResponse::from_envelope(fixture("ls-all.json"));
        assert_eq!((all.path.as_str(), all.files.len()), ("", 13));
        assert!(all.folders.is_empty());

        // What the app keeps reads back as it saved it (see `cache`).
        let saved: LsResponse =
            serde_json::from_str(&serde_json::to_string(&root).unwrap()).unwrap();
        assert_eq!(saved.folders[3].name, "Música");
        assert_eq!(saved.files[1].added, root.files[1].added);
    }

    #[test]
    fn reads_the_folder_mkdir_made_or_found() {
        // `mkdir -p /Fotos/2025/Verano`: one item per folder of the path.
        let made = MkdirOutput::from_envelope(fixture("mkdir.json")).unwrap();
        assert_eq!(
            made,
            MkdirOutput {
                id: 1002,
                created: true
            }
        );
        // The app's library folder, already there.
        let found = MkdirOutput::from_envelope(fixture("mkdir-exists.json")).unwrap();
        assert_eq!(
            found,
            MkdirOutput {
                id: 7,
                created: false
            }
        );
        // O2's folder limit: the run's error, for the caller (it has the
        // folder that was there, not the one asked for).
        let refused: Envelope<Item, serde_json::Value> = fixture("mkdir-folder-limit.json");
        let error = refused.error.as_ref().unwrap();
        assert_eq!(error.sapi_code.as_deref(), Some("FOL-1035"));
        assert!(error.message.contains("FOL-1035"));
        let none: Envelope<Item, serde_json::Value> = crate::cli_schema::parse_envelope(
            r#"{"schema":2,"command":"mkdir","run":"r","items":[],"summary":{}}"#,
        )
        .unwrap();
        assert!(MkdirOutput::from_envelope(none).is_err());
    }

    #[test]
    fn a_file_with_no_name_still_reads() {
        let files: Vec<RemoteFile> =
            serde_json::from_str(r#"[{"id":1,"name":null},{"id":2},{"id":3,"name":"a"}]"#).unwrap();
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

    #[test]
    fn settings_of_older_versions_still_load() {
        // A settings.json as 0.5.6 (and the first 1.x builds) wrote it: no
        // pinned folders, and it keeps everything else.
        let old: AppSettings = serde_json::from_str(
            r#"{"group_camera":false,"hash_non_media":true,"slideshow_music":"none",
                "upload_limit":2000000,"download_limit":null,"skip_empty_folders":false}"#,
        )
        .unwrap();
        assert!(old.pinned_folders.is_empty());
        assert!(!old.group_camera && old.hash_non_media && !old.skip_empty_folders);
        assert_eq!(old.slideshow_music, "none");
        assert_eq!(old.upload_limit, Some(2_000_000));
        // An even older one, with only the first setting.
        let oldest: AppSettings = serde_json::from_str(r#"{"group_camera":true}"#).unwrap();
        assert!(oldest.pinned_folders.is_empty() && oldest.skip_empty_folders);
    }

    #[test]
    fn the_theme_is_the_systems_unless_one_was_chosen() {
        assert_eq!(AppSettings::default().theme, "auto");
        assert_eq!(AppSettings::default().window_theme(), None);
        // Settings from before the theme: the system's.
        let old: AppSettings = serde_json::from_str(r#"{"group_camera":true}"#).unwrap();
        assert_eq!((old.theme.as_str(), old.window_theme()), ("auto", None));
        for (theme, window) in [
            ("light", Some(tauri::Theme::Light)),
            ("dark", Some(tauri::Theme::Dark)),
            ("auto", None),
        ] {
            let mut settings: AppSettings =
                serde_json::from_str(&format!(r#"{{"theme":"{theme}"}}"#)).unwrap();
            settings.normalize_theme();
            assert_eq!(settings.theme, theme);
            assert_eq!(settings.window_theme(), window, "{theme}");
        }
        // One the app doesn't know: the system's, and kept as such.
        let mut odd = AppSettings {
            theme: "Dark".into(),
            ..AppSettings::default()
        };
        assert_eq!(odd.window_theme(), None);
        odd.normalize_theme();
        assert_eq!(odd.theme, "auto");
    }

    #[test]
    fn pinned_folders_round_trip_in_order() {
        let settings = AppSettings {
            pinned_folders: vec![
                PinnedFolder {
                    id: 1002,
                    name: "Viajes".into(),
                    path: "/Viajes".into(),
                    service: None,
                },
                PinnedFolder {
                    id: 1007,
                    name: "Lisboa 2024".into(),
                    path: "/Viajes/Lisboa 2024".into(),
                    service: Some(crate::service::Service::Movistar),
                },
            ],
            ..AppSettings::default()
        };
        let raw = serde_json::to_string(&settings).unwrap();
        let back: AppSettings = serde_json::from_str(&raw).unwrap();
        assert_eq!(back.pinned_folders, settings.pinned_folders);
        // O2 Cloud's pins are written as before 1.1; another service's say it.
        assert!(raw.contains(r#""path":"/Viajes"}"#), "{raw}");
        assert!(raw.contains(r#""service":"movistar""#), "{raw}");
        // What the front sends: the same object, with its own fields.
        let sent: AppSettings = serde_json::from_str(
            r#"{"group_camera":true,"hash_non_media":false,"slideshow_music":"forget-me-not",
                "pinned_folders":[{"id":5,"name":"Trabajo","path":"/Trabajo"}]}"#,
        )
        .unwrap();
        assert_eq!(sent.pinned_folders[0].id, 5);
        assert_eq!(sent.pinned_folders[0].path, "/Trabajo");
    }
}
