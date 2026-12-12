//! Windows: the app's exe as the signaler (`<exe> --cumulo-ctrl-c <pid>`,
//! see `cli::signaler`), which asks a CLI to stop by sending Ctrl+C to its
//! console. `ping` stands in for the CLI, started as the app starts it.
#![cfg(windows)]

use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Whether `child` ends within `limit`.
fn ends_within(child: &mut Child, limit: Duration) -> bool {
    let started = Instant::now();
    while started.elapsed() < limit {
        if child.try_wait().unwrap().is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn signaler(pid: u32) -> Option<i32> {
    Command::new(env!("CARGO_BIN_EXE_o2cloud-app"))
        .args(["--cumulo-ctrl-c", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .unwrap()
        .code()
}

#[test]
fn the_signaler_stops_a_console_program_with_ctrl_c() {
    // As the app does as it starts: the test may have been started ignoring
    // Ctrl+C, and `ping` would inherit that.
    // SAFETY: a plain Win32 call.
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(None, 0);
    }
    // A 30-second ping, in a console of its own with no window, as the app
    // runs the CLI: Ctrl+C ends it.
    let mut child = Command::new("ping")
        .args(["-n", "30", "127.0.0.1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let code = signaler(child.id());
    let ended = ends_within(&mut child, Duration::from_secs(5));
    if !ended {
        let _ = child.kill();
    }
    assert_eq!(code, Some(0), "the signaler failed");
    assert!(ended, "Ctrl+C didn't end it");
}

#[test]
fn the_signaler_says_when_there_is_no_console_to_reach() {
    // A process that has ended has no console to attach to.
    let mut child = Command::new("cmd")
        .args(["/c", "exit"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .unwrap();
    let pid = child.id();
    child.wait().unwrap();
    // Its handle is still open (`child`), so the PID is still its own.
    assert_eq!(signaler(pid), Some(2), "not NOT_ATTACHED");
    drop(child);
}
