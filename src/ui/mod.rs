//! The tray icon of each system. Each gives the same functions: `run`, `show`, `reset`, `say`,
//! `quit`, `open_url`, `ask_port`, `fail`, `print`, and the constant `AT_LOGIN`. macOS and Linux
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

#[cfg(unix)]
pub fn ask_port(name: &str, current: u16) -> Result<Option<u16>, String> {
    let title = format!("Change port - {name}");
    let prompt = "Port (1-65535). This updates tray.toml. Browser data stays on the old port.";
    let port = current.to_string();
    #[cfg(target_os = "linux")]
    let result = std::process::Command::new("zenity")
        .args([
            "--entry",
            "--title",
            &title,
            "--text",
            prompt,
            "--entry-text",
            &port,
        ])
        .output()
        .map_err(|e| format!("Cannot open the Zenity port dialog: {e}"))?;
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", "on run argv", "-e",
               "return text returned of (display dialog (item 1 of argv) with title (item 2 of argv) default answer (item 3 of argv))",
               "-e", "end run", "--", prompt, &title, &port])
        .output().map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Ok(None);
    }
    String::from_utf8_lossy(&result.stdout)
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|p| *p != 0)
        .map(Some)
        .ok_or_else(|| "Enter a port from 1 to 65535.".into())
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
