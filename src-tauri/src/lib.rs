// What only the desktop uses stays compiled in for the phones, unused.
#![cfg_attr(mobile, allow(dead_code, unused_imports))]

#[cfg(desktop)]
mod app_menu;
mod audio_meta;
mod cache;
mod camera;
mod cli;
mod cli_schema;
mod commands;
mod download_dir;
// The phones' (`ios_*`: the iPhone's came first, and Android's uses them
// too): what doesn't need one is tested on any system.
#[cfg(any(mobile, test))]
#[cfg_attr(desktop, allow(dead_code))]
mod embedded;
mod file_types;
mod home;
#[cfg(any(mobile, test))]
#[cfg_attr(desktop, allow(dead_code))]
mod ios_app;
#[cfg(any(mobile, test))]
#[cfg_attr(desktop, allow(dead_code))]
mod ios_backup;
#[cfg(any(mobile, test))]
#[cfg_attr(desktop, allow(dead_code))]
mod ios_login;
#[cfg(any(mobile, test))]
#[cfg_attr(desktop, allow(dead_code))]
mod ios_uploads;
mod keep_alive;
mod library;
mod listenbrainz;
mod local_cache;
mod media_proxy;
mod photo_cache;
mod move_parts;
mod people;
#[cfg(target_os = "android")]
mod phone_android;
mod photos;
mod playlists;
mod queue;
mod rename;
mod same_photo;
mod service;
mod song_notes;
mod song_pictures;
mod sync_dir;
mod target;
mod transfer;
mod types;
mod viewer;
mod winamp_skin;
mod zipper;

use tauri::Manager;

/// macOS may put a background app into App Nap. That suspends timers and can
/// leave the window on «Cargando…» after a listing has already finished.
/// Keep a user-initiated activity for the whole process lifetime; system sleep
/// is still allowed.
#[cfg(target_os = "macos")]
fn prevent_app_nap() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

    let reason = NSString::from_str("Cúmulo listing and transfers");
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &reason,
    );
    std::mem::forget(activity);
}

/// Show and raise the main window (a second launch asked for it).
#[cfg(desktop)]
fn focus_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Windows: whether this process is the app's exe started only to send a CLI
/// Ctrl+C (`cli::signaler`), and then its exit code, the Ctrl+C sent. `main`
/// asks first of all, before anything of the app starts.
#[cfg(windows)]
pub fn ctrl_c_signaler() -> Option<i32> {
    cli::signaler::run()
}

/// What the messages call the phone the app is in.
pub(crate) const PHONE: &str = if cfg!(target_os = "android") {
    "teléfono"
} else {
    "iPhone"
};

/// The phone's window, without the bar iOS puts above the keyboard in a web
/// view (arrows and a tick): an app's keyboard has none.
#[cfg(mobile)]
fn open_phone_window(app: &tauri::AppHandle) -> tauri::Result<()> {
    let config = app.config().app.windows[0].clone();
    let window = tauri::WebviewWindowBuilder::from_config(app, &config)?;
    #[cfg(target_os = "ios")]
    let window = window.with_input_accessory_view_builder(|_webview| None);
    ios_app::prepare(app, &window.build()?);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // The CLIs inherit it: an app started ignoring Ctrl+C would leave them
    // deaf to the one that asks them to stop (`cli::ctrl_c`).
    #[cfg(windows)]
    cli::signaler::heed_ctrl_c();

    // «O2 Cloud.app» becomes «Cúmulo.app» and opens again: before anything
    // starts (setup() starts the queue), so two copies never share it.
    #[cfg(target_os = "macos")]
    if rename::rename_and_relaunch() {
        return;
    }

    #[cfg(target_os = "macos")]
    prevent_app_nap();

    // What iOS may wake the app for has to be said before it is open.
    #[cfg(mobile)]
    ios_backup::register();

    let builder = tauri::Builder::default();
    // The menu bar, in Spanish (Tauri's default is in English); Windows and
    // Linux keep none.
    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(app_menu::build)
        .on_menu_event(app_menu::on_menu_event);

    // A second launch doesn't start: it raises the window of the first.
    // Two copies would share queue.json and each start the queue's lanes.
    // Registered first, as the plugin asks. The updater's restart releases
    // the lock (`cleanup_before_exit`) before it spawns the new copy, so
    // that one isn't taken for a second launch.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        focus_main_window(app);
    }));

    // Updates of the app itself, from the GitHub release's latest.json,
    // checked against the public key in tauri.conf.json; and the restart
    // after one. iOS doesn't let an app do either.
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init());

    // iOS may end the page's process while the app is behind (it wants the
    // memory): the web view would stay blank. Loaded again, the page goes
    // back to where it was (src-ios/where.ts).
    #[cfg(target_os = "ios")]
    let builder = builder.on_web_content_process_terminate(|webview| {
        let _ = webview.reload();
    });

    // On the phones the page draws its own dialogs. Android's would need the
    // app's window from the start.
    #[cfg(not(target_os = "android"))]
    let builder = builder.plugin(tauri_plugin_dialog::init());

    builder
        // The player's songs through the app for the Winamp view (its
        // equalizer and spectrum need them with CORS headers).
        .register_asynchronous_uri_scheme_protocol(media_proxy::SCHEME, |_ctx, request, responder| {
            tauri::async_runtime::spawn(async move {
                responder.respond(media_proxy::serve(request).await);
            });
        })
        .setup(|app| {
            // The phone's window is made here and not from the config
            // (`create: false` there). First of all, as the config's would be.
            // Android may open the app with none (`phone_android::prepare`).
            #[cfg(target_os = "ios")]
            open_phone_window(app.handle())?;
            #[cfg(target_os = "android")]
            phone_android::prepare(app.handle())?;
            let state = commands::AppState::new(app.handle());
            // The theme chosen in Ajustes, as the window first shows: a
            // light one doesn't start dark (nor a dark one light).
            if state.settings.read().unwrap().window_theme().is_some() {
                commands::apply_theme(app.handle(), &state.settings.read().unwrap());
            }
            app.manage(state);
            // What no job will need any more goes: zips of folders, parts
            // and photos left by a transfer (the app closed halfway).
            local_cache::prune_on_start(app.handle());
            // Whether the uploads may start, before the queue does.
            #[cfg(mobile)]
            {
                // First, as the uploads say at once if iOS woke the app.
                ios_backup::prepare(app.handle());
                ios_uploads::prepare(app.handle());
                tauri::async_runtime::spawn(ios_uploads::run(app.handle().clone()));
                tauri::async_runtime::spawn(ios_backup::run(app.handle().clone()));
            }
            // The transfer queue carries on where it was, by itself.
            for lane in queue::Lane::ALL {
                tauri::async_runtime::spawn(queue::run_lane(app.handle().clone(), lane));
            }
            // A web session is kept alive while the app is open.
            tauri::async_runtime::spawn(keep_alive::run(app.handle().clone()));
            // ListenBrainz listens waiting for the network go out by
            // themselves.
            tauri::async_runtime::spawn(listenbrainz::run_worker(app.handle().clone()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_cli_info,
            commands::get_settings,
            commands::save_settings,
            listenbrainz::listenbrainz_status,
            listenbrainz::listenbrainz_connect,
            listenbrainz::listenbrainz_disconnect,
            listenbrainz::listenbrainz_now_playing,
            listenbrainz::listenbrainz_listen,
            listenbrainz::listenbrainz_flush,
            listenbrainz::listenbrainz_open_settings,
            commands::get_session_status,
            commands::login,
            commands::logout,
            commands::get_faces,
            commands::set_faces,
            commands::list_dir,
            commands::home_overview,
            commands::home_folders,
            commands::home_du,
            commands::label_slides,
            people::rename_person,
            people::merge_people,
            people::remove_from_person,
            people::move_to_person,
            people::set_person_cover,
            commands::music_tracks,
            commands::track_quality,
            song_notes::song_cover,
            song_notes::song_quality,
            playlists::playlist_read_file,
            playlists::playlist_write_file,
            commands::video_durations,
            commands::video_links,
            viewer::viewer_pdf,
            winamp_skin::winamp_skin_get,
            winamp_skin::winamp_skin_set,
            winamp_skin::winamp_skin_clear,
            commands::create_folder,
            commands::photos_access_status,
            commands::photos_request_access,
            commands::photos_list,
            commands::photos_albums,
            commands::photos_thumbnail,
            commands::photos_cancel_export,
            commands::library_status,
            commands::library_sync,
            commands::library_reconcile,
            commands::library_forget,
            commands::library_index_manifests,
            commands::library_match_photos,
            commands::library_check_paths,
            commands::file_thumbnails,
            commands::queue_view,
            commands::queue_add,
            commands::queue_pause,
            commands::queue_resume,
            commands::queue_retry,
            commands::queue_clear_finished,
            commands::queue_remove,
            commands::queue_remove_many,
            commands::queue_conflicts_answered,
            commands::delete_entries,
            commands::download_plan,
            commands::rename_entry,
            commands::move_entries,
            commands::copy_entries,
            commands::search_account,
            commands::share_entry,
            commands::list_shares,
            commands::unshare_link,
            commands::trash_list,
            commands::trash_restore,
            commands::trash_delete,
            commands::trash_empty,
            commands::get_quota,
            commands::check_cli_update,
            commands::cli_debug_report,
            commands::check_local_files,
            commands::sync_plan,
            commands::install_cli_update,
            local_cache::cache_usage,
            local_cache::clear_cache,
            rename::app_copy_status,
            #[cfg(desktop)]
            app_menu::sync_view_menu,
            #[cfg(mobile)]
            ios_login::ios_logins,
            #[cfg(mobile)]
            ios_app::ios_about,
            #[cfg(mobile)]
            ios_app::ios_file,
            #[cfg(mobile)]
            ios_app::ios_file_cancel,
            #[cfg(mobile)]
            ios_app::ios_update,
            #[cfg(mobile)]
            ios_app::ios_open_page,
            #[cfg(mobile)]
            ios_uploads::ios_pick_photos,
            #[cfg(mobile)]
            ios_uploads::ios_pick_files,
            #[cfg(mobile)]
            ios_uploads::ios_discard_files,
            #[cfg(mobile)]
            ios_uploads::ios_open_settings,
            #[cfg(mobile)]
            ios_uploads::ios_uploads,
            #[cfg(mobile)]
            ios_uploads::ios_uploads_mobile_data,
            #[cfg(mobile)]
            ios_backup::ios_backup,
            #[cfg(mobile)]
            ios_backup::ios_backup_set,
            #[cfg(mobile)]
            ios_backup::ios_backup_earlier,
            #[cfg(mobile)]
            ios_backup::ios_backup_send_earlier,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            // Android has taken the window, not the user.
            #[cfg(target_os = "android")]
            if let tauri::RunEvent::ExitRequested { api, code: None, .. } = &event
                && phone_android::comes_back()
            {
                api.prevent_exit();
            }
            // Quitting stops the CLI's transfers: the queue starts them again
            // on the next launch, and two at once would send a file twice.
            if let tauri::RunEvent::Exit = event {
                queue::shut_down();
                cli::stop_children();
            }
        });
}
