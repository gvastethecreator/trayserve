#![cfg_attr(windows, windows_subsystem = "windows")]
//! trayserve: a tray icon that shows a local server's status, opens it on click and can start and stop it.
//!   trayserve [tray.toml]                      run
//!   trayserve --autostart on|off [tray.toml]   add or remove the start-at-login entry
//!   trayserve --startup <tray.toml>            what that entry runs: silent if the file is gone
//!   trayserve --check <tray.toml | icon>       for scripts: no icon, no dialog. Exit code 0 when
//!       the file is fine, 1 when it is not (why, on stderr), 2 when that icon already runs

mod app;
mod ui;

use std::path::{Path, PathBuf};
use trayserve::config;
use trayserve::proc;
use ui::fail;

fn config_path(arg: Option<String>) -> PathBuf {
    if let Some(a) = arg {
        return PathBuf::from(a);
    }
    let exe = std::env::current_exe().unwrap_or_default();
    config::find(exe.parent().unwrap_or(Path::new("."))).unwrap_or_else(|| {
        fail("tray.toml not found. Pass its path, or leave it next to the program.")
    })
}

const HELP: &str = "trayserve [tray.toml]                      show the icon
trayserve --autostart on|off [tray.toml]   show it, or stop showing it, when you sign in
trayserve --check <tray.toml | icon>       say what is wrong with a file, without showing anything
trayserve --version";

/// `--check`: says on stderr what is wrong with a config or an icon, and never opens a dialog.
fn check(path: &Path) -> i32 {
    let readable = |icon: &Path| {
        let ok = ui::load_base(icon, 16).is_some();
        if !ok {
            eprintln!(
                "{} is not an .ico or .png that trayserve can read",
                icon.display()
            );
        }
        ok
    };
    if path
        .extension()
        .is_some_and(|e| !e.eq_ignore_ascii_case("toml"))
    {
        return !readable(path) as i32;
    }
    let cfg = match config::load(path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}: {e}", path.display());
            return 1;
        }
    };
    if !readable(&cfg.icon) {
        return 1;
    }
    if let Some(program) = cfg.start.first()
        && !proc::resolve_exe(&cfg.cwd, program).is_file()
    {
        eprintln!("start: the program {program} was not found");
        return 1;
    }
    if proc::running(&cfg.id) {
        eprintln!("an icon with id {} is already running", cfg.id);
        return 2;
    }
    0
}

fn main() {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    match first.as_deref() {
        Some("--check") => std::process::exit(check(Path::new(&args.next().unwrap_or_default()))),
        Some("--version") => return ui::print(concat!("trayserve ", env!("CARGO_PKG_VERSION"))),
        Some("--help") => return ui::print(HELP),
        _ => {}
    }
    let autostart = first.as_deref() == Some("--autostart");
    let mode = if autostart { args.next() } else { None };
    let startup = first.as_deref() == Some("--startup");
    let path = config_path(if autostart || startup {
        args.next()
    } else {
        first
    });
    let path = std::path::absolute(&path).unwrap_or(path);
    if startup && !path.is_file() {
        return;
    }
    let cfg = config::load(&path);
    if mode.as_deref() == Some("off") {
        let id = cfg.as_ref().ok().map(|c| c.id.as_str());
        return proc::autostart_off(id, &path).unwrap_or_else(|e| fail(&e));
    }
    let cfg = cfg.unwrap_or_else(|e| fail(&format!("{}\n\n{e}", path.display())));
    let exe = std::env::current_exe().unwrap_or_default();
    if autostart {
        if mode.as_deref() != Some("on") {
            fail("Usage: trayserve --autostart on|off [tray.toml]");
        }
        return proc::autostart_on(&cfg.id, &exe, &path).unwrap_or_else(|e| fail(&e));
    }
    if !cfg.icon.is_file() {
        fail(&format!("Icon not found: {}", cfg.icon.display()));
    }
    // One copy per server id.
    if !proc::claim(&cfg.id) {
        #[cfg(target_os = "linux")]
        ui::report_startup("already running");
        return;
    }
    // After an update the start-at-login entry still names the old version.
    let _ = proc::autostart_refresh(&cfg.id, &exe, &path);
    app::run(cfg, path);
}
