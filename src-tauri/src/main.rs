// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Windows: the app's exe started only to send a CLI Ctrl+C does that and
    // ends, before anything of the app (its window, the single-instance
    // check) starts.
    #[cfg(windows)]
    if let Some(code) = o2cloud_app_lib::ctrl_c_signaler() {
        std::process::exit(code);
    }
    o2cloud_app_lib::run()
}
