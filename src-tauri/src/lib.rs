mod cache;
mod camera;
mod cli;
mod commands;
mod download_dir;
mod library;
mod local_cache;
mod people;
mod photos;
mod queue;
mod sync_dir;
mod transfer;
mod types;
mod zipper;

use tauri::Manager;

/// macOS may put a background app into App Nap. That suspends timers and can
/// leave the window on «Cargando…» after a listing has already finished.
/// Keep a user-initiated activity for the whole process lifetime; system sleep
/// is still allowed.
#[cfg(target_os = "macos")]
fn prevent_app_nap() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

    let reason = NSString::from_str("O2 Cloud listing and transfers");
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &reason,
    );
    std::mem::forget(activity);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "macos")]
    prevent_app_nap();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // Updates of the app itself, from the GitHub release's latest.json,
        // checked against the public key in tauri.conf.json; and the restart
        // after one.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let state = commands::AppState::new(app.handle());
            commands::apply_theme(app.handle(), &state.settings.read().unwrap());
            app.manage(state);
            // Zips of folders no job will upload any more go.
            commands::prune_zip_cache(app.handle());
            // Parts and photos of jobs no longer in the queue, old manifests.
            local_cache::prune_on_start(app.handle());
            // The transfer queue carries on where it was, by itself.
            for lane in [queue::Lane::Upload, queue::Lane::Download] {
                tauri::async_runtime::spawn(queue::run_lane(app.handle().clone(), lane));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_cli_info,
            commands::get_settings,
            commands::save_settings,
            commands::get_session_status,
            commands::login,
            commands::logout,
            commands::list_dir,
            commands::label_slides,
            commands::music_tracks,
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
            commands::video_urls,
            commands::queue_view,
            commands::queue_add,
            commands::queue_pause,
            commands::queue_resume,
            commands::queue_retry,
            commands::queue_clear_finished,
            commands::queue_remove,
            commands::queue_conflicts_answered,
            commands::delete_entries,
            commands::rename_entry,
            commands::move_entries,
            commands::copy_entries,
            commands::search_account,
            commands::home_overview,
            commands::recent_account_files,
            local_cache::cache_usage,
            local_cache::clear_cache,
            people::rename_person,
            people::merge_people,
            people::remove_from_label,
            people::move_to_person,
            people::set_label_cover,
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
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            // Quitting stops the CLI's transfers: the queue starts them again
            // on the next launch, and two at once would send a file twice.
            if let tauri::RunEvent::Exit = event {
                queue::shut_down();
                cli::stop_children();
            }
        });
}
