//! The tray icon of each system. Each gives the same functions: `run`, `show`, `reset`, `say`,
//! `quit`, `open_url`, `fail`, `print`, and the constant `AT_LOGIN`. macOS and Linux
//! share the ones below.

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

#[cfg(unix)]
pub fn fail(msg: &str) -> ! {
    eprintln!("trayserve: {msg}");
    say("trayserve", msg);
    std::process::exit(1)
}

#[cfg(unix)]
pub fn print(text: &str) {
    println!("{text}");
}

/// The dot of the picture on screen. `None`: draw it again, as after an edit of the icon.
#[cfg(unix)]
static DRAWN: std::sync::Mutex<Option<trayserve::status::Dot>> = std::sync::Mutex::new(None);

#[cfg(unix)]
pub fn reset() {
    *DRAWN.lock().unwrap() = None;
}

/// Whether the picture must be made again for `dot`: most checks change only the tooltip.
#[cfg(unix)]
fn redraw(dot: trayserve::status::Dot) -> bool {
    DRAWN.lock().unwrap().replace(dot) != Some(dot)
}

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
