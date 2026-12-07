//! The app was called «O2 Cloud» up to 0.5.6 and is «Cúmulo» from 1.0. On
//! macOS the updater replaces the bundle's contents but keeps its path, so an
//! update leaves Cúmulo in `/Applications/O2 Cloud.app`, and Finder, the Dock,
//! Launchpad and Spotlight show the file's name. The first time the new app
//! starts from «O2 Cloud.app» it renames the bundle to «Cúmulo.app» and opens
//! it again (`design/renombre/PLAN.md` §3).
//!
//! Nothing here may stop the app from starting: if the bundle can't be
//! renamed (another user's, a read-only volume, App Translocation) it runs
//! under the old name, and Settings says so. Never in a debug build: those run
//! from `target/`, and the owner's `tauri dev` must not touch an installed app.
//!
//! The identifier (`es.dabi.o2cloud`) and the signature don't change, so the
//! data folder, the WebView's storage, the Photos permission and the keychain
//! items carry on. Keep this while a 0.5.x install may be around: it can jump
//! straight to any later version.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// The bundle's name up to 0.5.6.
pub const OLD_BUNDLE: &str = "O2 Cloud.app";
/// Its name now, in NFC as the bundler writes `productName` («ú» is U+00FA).
pub const NEW_BUNDLE: &str = "C\u{fa}mulo.app";
/// Passed to the renamed copy, so it can say the app has a new name.
const RENAMED_ARG: &str = "--renamed-from-o2-cloud";
/// The app's identifier, as written in its `Info.plist`.
const IDENTIFIER: &[u8] = b"es.dabi.o2cloud";

/// The `.app` that holds `exe`, if the app runs from one
/// (`<bundle>.app/Contents/MacOS/<exe>`).
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app")
        .then(|| bundle.to_path_buf())
}

/// The bundle this process runs from.
fn current_bundle() -> Option<PathBuf> {
    bundle_of(&std::env::current_exe().ok()?)
}

/// Whether `bundle` is this app (any version): its `Info.plist` names our
/// identifier. Read as bytes, so an XML or a binary plist both do.
fn is_this_app(bundle: &Path) -> bool {
    std::fs::read(bundle.join("Contents").join("Info.plist"))
        .is_ok_and(|plist| plist.windows(IDENTIFIER.len()).any(|w| w == IDENTIFIER))
}

/// Whether something is at `path`. APFS and HFS+ find a name in either
/// Unicode form, so «Cúmulo.app» written in NFD counts too.
#[cfg(any(target_os = "macos", test))]
fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Rename `bundle` («…/O2 Cloud.app») to «…/Cúmulo.app» and open the renamed
/// copy with `launch`. True when that's done: this process must end without
/// starting anything (the queue, the CLI), or two copies would share
/// `queue.json`. False, with nothing changed, when it isn't «O2 Cloud.app»,
/// «Cúmulo.app» is already there (two copies: Settings says so), the rename
/// fails, or the renamed copy can't be opened (the rename is undone).
#[cfg(any(target_os = "macos", test))]
fn rename_with(bundle: &Path, launch: impl FnOnce(&Path) -> bool) -> bool {
    if bundle.file_name() != Some(OLD_BUNDLE.as_ref()) {
        return false;
    }
    let target = bundle.with_file_name(NEW_BUNDLE);
    if exists(&target) {
        return false;
    }
    if std::fs::rename(bundle, &target).is_err() {
        return false;
    }
    if launch(&target) {
        return true;
    }
    let _ = std::fs::rename(&target, bundle);
    false
}

/// At start, before anything else: true if the app renamed its bundle and
/// opened the renamed copy, and this process must exit.
#[cfg(target_os = "macos")]
pub fn rename_and_relaunch() -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    let Some(bundle) = current_bundle() else {
        return false;
    };
    rename_with(&bundle, |target| {
        // Through LaunchServices, as Tauri restarts an app: launchd owns the
        // new process. `open` returns once it has started.
        std::process::Command::new("/usr/bin/open")
            .arg("-n")
            .arg(target)
            .arg("--args")
            .arg(RENAMED_ARG)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    })
}

/// What the front says about the app's copies.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct AppCopy {
    /// This launch follows the rename from «O2 Cloud.app».
    pub renamed: bool,
    /// The app still runs from «O2 Cloud.app»: it couldn't rename itself.
    pub old_name: bool,
    /// Another copy of the app next to this one: the old «O2 Cloud.app» next
    /// to «Cúmulo.app», or «Cúmulo.app» next to this «O2 Cloud.app».
    pub other_copy: Option<String>,
}

fn copy_status(bundle: Option<&Path>, renamed: bool) -> AppCopy {
    let Some(bundle) = bundle else {
        return AppCopy::default();
    };
    let old_name = bundle.file_name() == Some(OLD_BUNDLE.as_ref());
    let other = if old_name {
        Some(bundle.with_file_name(NEW_BUNDLE))
    } else if bundle.file_name() == Some(NEW_BUNDLE.as_ref()) {
        Some(bundle.with_file_name(OLD_BUNDLE))
    } else {
        None
    };
    AppCopy {
        renamed,
        old_name,
        other_copy: other
            .filter(|other| is_this_app(other))
            .map(|other| other.to_string_lossy().into_owned()),
    }
}

/// Whether this copy was just renamed, still has the old name, or has another
/// copy next to it. Nothing on Windows and Linux, or in a debug build.
#[tauri::command]
pub fn app_copy_status() -> AppCopy {
    if cfg!(debug_assertions) {
        return AppCopy::default();
    }
    let renamed = std::env::args_os().any(|arg| arg == RENAMED_ARG);
    copy_status(current_bundle().as_deref(), renamed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A folder standing in for /Applications, removed when dropped.
    struct Apps(PathBuf);

    impl Apps {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("cumulo-rename-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Apps(dir)
        }

        /// A bundle named `name` with an executable and an `Info.plist` with
        /// `identifier`; returns its path.
        fn bundle(&self, name: &str, identifier: &str) -> PathBuf {
            let bundle = self.0.join(name);
            let macos = bundle.join("Contents").join("MacOS");
            std::fs::create_dir_all(&macos).unwrap();
            std::fs::write(macos.join("o2cloud-app"), b"binary").unwrap();
            std::fs::write(
                bundle.join("Contents").join("Info.plist"),
                format!(
                    "<plist><dict><key>CFBundleIdentifier</key><string>{identifier}</string></dict></plist>"
                ),
            )
            .unwrap();
            bundle
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Apps {
        fn drop(&mut self) {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
            }
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn new_name_is_nfc() {
        assert_eq!(NEW_BUNDLE, "Cúmulo.app");
        assert_eq!(NEW_BUNDLE.chars().nth(1), Some('\u{fa}'));
        assert_eq!(NEW_BUNDLE.chars().count(), 10);
    }

    #[test]
    fn finds_the_bundle_of_the_executable() {
        let exe = Path::new("/Applications/O2 Cloud.app/Contents/MacOS/o2cloud-app");
        assert_eq!(
            bundle_of(exe),
            Some(PathBuf::from("/Applications/O2 Cloud.app"))
        );
        // `tauri dev` and `cargo run`: no bundle.
        assert_eq!(
            bundle_of(Path::new("/repo/src-tauri/target/debug/o2cloud-app")),
            None
        );
        assert_eq!(
            bundle_of(Path::new(
                "/Applications/O2 Cloud/Contents/MacOS/o2cloud-app"
            )),
            None
        );
        assert_eq!(
            bundle_of(Path::new(
                "/Applications/O2 Cloud.app/Contents/Resources/o2cloud"
            )),
            None
        );
        assert_eq!(bundle_of(Path::new("o2cloud-app")), None);
    }

    #[test]
    fn renames_the_old_bundle_and_opens_the_new_one() {
        let apps = Apps::new();
        let old = apps.bundle(OLD_BUNDLE, "es.dabi.o2cloud");
        let opened = std::cell::RefCell::new(None);
        let done = rename_with(&old, |target| {
            *opened.borrow_mut() = Some(target.to_path_buf());
            true
        });
        assert!(done);
        let new = apps.0.join(NEW_BUNDLE);
        assert_eq!(opened.into_inner(), Some(new.clone()));
        assert_eq!(apps.names(), vec![NEW_BUNDLE.to_string()]);
        // The contents moved with it.
        assert!(new.join("Contents/MacOS/o2cloud-app").is_file());
        assert!(is_this_app(&new));
    }

    #[test]
    fn leaves_any_other_bundle_alone() {
        let apps = Apps::new();
        let launched = Cell::new(false);
        for name in [NEW_BUNDLE, "O2 Cloud copia.app", "Otra.app"] {
            let bundle = apps.bundle(name, "es.dabi.o2cloud");
            assert!(!rename_with(&bundle, |_| {
                launched.set(true);
                true
            }));
        }
        assert!(!launched.get());
        assert_eq!(apps.names().len(), 3);
    }

    #[test]
    fn does_not_rename_over_an_existing_cumulo() {
        let apps = Apps::new();
        let old = apps.bundle(OLD_BUNDLE, "es.dabi.o2cloud");
        apps.bundle(NEW_BUNDLE, "es.dabi.o2cloud");
        let launched = Cell::new(false);
        assert!(!rename_with(&old, |_| {
            launched.set(true);
            true
        }));
        assert!(!launched.get());
        assert_eq!(
            apps.names(),
            vec![NEW_BUNDLE.to_string(), OLD_BUNDLE.to_string()]
        );
        // And the old copy says so.
        let status = copy_status(Some(&old), false);
        assert!(status.old_name);
        assert_eq!(
            status.other_copy,
            Some(apps.0.join(NEW_BUNDLE).to_string_lossy().into_owned())
        );
    }

    /// APFS and HFS+ don't tell NFC from NFD: a «Cúmulo.app» copied from
    /// somewhere that wrote it decomposed is still «there».
    #[cfg(target_os = "macos")]
    #[test]
    fn does_not_rename_over_an_nfd_cumulo() {
        let apps = Apps::new();
        let old = apps.bundle(OLD_BUNDLE, "es.dabi.o2cloud");
        apps.bundle("Cu\u{301}mulo.app", "es.dabi.o2cloud");
        assert!(!rename_with(&old, |_| true));
        assert!(old.is_dir());
    }

    #[test]
    fn undoes_the_rename_if_the_new_copy_does_not_open() {
        let apps = Apps::new();
        let old = apps.bundle(OLD_BUNDLE, "es.dabi.o2cloud");
        assert!(!rename_with(&old, |_| false));
        assert_eq!(apps.names(), vec![OLD_BUNDLE.to_string()]);
        assert!(old.join("Contents/MacOS/o2cloud-app").is_file());
    }

    /// Another user's /Applications, a read-only volume: it carries on, quietly,
    /// with the old name.
    #[cfg(unix)]
    #[test]
    fn carries_on_if_the_rename_fails() {
        use std::os::unix::fs::PermissionsExt;
        let apps = Apps::new();
        let old = apps.bundle(OLD_BUNDLE, "es.dabi.o2cloud");
        std::fs::set_permissions(&apps.0, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(apps.0.join("probe"), b"").is_ok() {
            // Running as root: permissions don't stop it, nothing to check.
            return;
        }
        let launched = Cell::new(false);
        assert!(!rename_with(&old, |_| {
            launched.set(true);
            true
        }));
        assert!(!launched.get());
        assert!(old.is_dir());
        let status = copy_status(Some(&old), false);
        assert!(status.old_name);
        assert_eq!(status.other_copy, None);
    }

    #[test]
    fn reports_the_old_copy_next_to_the_new_one() {
        let apps = Apps::new();
        let new = apps.bundle(NEW_BUNDLE, "es.dabi.o2cloud");
        assert_eq!(
            copy_status(Some(&new), true),
            AppCopy {
                renamed: true,
                ..AppCopy::default()
            }
        );

        apps.bundle(OLD_BUNDLE, "es.dabi.o2cloud");
        assert_eq!(
            copy_status(Some(&new), false),
            AppCopy {
                renamed: false,
                old_name: false,
                other_copy: Some(apps.0.join(OLD_BUNDLE).to_string_lossy().into_owned()),
            }
        );
    }

    #[test]
    fn ignores_an_unrelated_app_with_the_old_name() {
        let apps = Apps::new();
        let new = apps.bundle(NEW_BUNDLE, "es.dabi.o2cloud");
        apps.bundle(OLD_BUNDLE, "com.example.other");
        assert_eq!(copy_status(Some(&new), false), AppCopy::default());
    }

    #[test]
    fn nothing_to_say_outside_a_bundle() {
        assert_eq!(copy_status(None, false), AppCopy::default());
        let apps = Apps::new();
        let other = apps.bundle("Otra.app", "es.dabi.o2cloud");
        assert_eq!(copy_status(Some(&other), false), AppCopy::default());
    }
}
