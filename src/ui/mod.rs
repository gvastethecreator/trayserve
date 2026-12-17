//! The tray icon of each system. Each module gives the same functions: `run`, `show`, `reset`,
//! `say`, `confirm`, `quit`, `open_url`, `fail`, `print`, `load_base`, `own_icon`, and the
//! constants `AT_LOGIN` and `CONFIRMS_IN_MENU`.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

/// Runs a helper program without waiting for it, and reaps it when it ends.
#[cfg(unix)]
fn detached(program: &str, args: &[&str]) {
    use std::process::{Command, Stdio};
    let child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut c) = child {
        std::thread::spawn(move || {
            let _ = c.wait();
        });
    }
}
