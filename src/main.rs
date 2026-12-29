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
use trayserve::config::{self, projects::Projects};
use trayserve::journal;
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
trayserve --projects [port]               list local project ports or test a reservation
  projects.txt: one absolute config path per line in the trayserve data folder.
  Use ports 1-65535. Change port checks stopped projects before saving.
trayserve --version";

/// `--check`: says on stderr what is wrong with a config or an icon, and never opens a dialog.
fn check(path: &Path, launching: bool) -> i32 {
    let readable = |icon: &Path| {
        let ok = trayserve::icon::load_base(icon, 16).is_some();
        if !icon.is_file() {
            eprintln!("{} not found", icon.display());
        } else if icon
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
        {
            eprintln!(
                "{}: SVG is not supported, use an .ico or a square .png",
                icon.display()
            );
        } else if !ok {
            eprintln!(
                "{} is not an .ico or .png that trayserve can read (at most {} MB and {} px a side)",
                icon.display(),
                trayserve::image::FILE_MAX >> 20,
                trayserve::image::SIDE_MAX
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
    for s in &cfg.servers {
        let Some(program) = s.start.first() else {
            continue;
        };
        // The keys at the top have no section to name.
        let at = if s.section {
            format!("[{}] ", s.name)
        } else {
            String::new()
        };
        if !s.cwd.is_dir() {
            eprintln!("{at}cwd: the folder {} does not exist", s.cwd.display());
            return 1;
        }
        if !proc::resolve_exe(&s.cwd, program).is_file() {
            eprintln!("{at}start: the program {program} was not found");
            return 1;
        }
    }
    let reservations = || -> Result<(), String> {
        let canonical = path.canonicalize().map_err(|e| e.to_string())?;
        let others = Projects::load(Some(&canonical))?;
        for server in &cfg.servers {
            if let Some(warning) = server.port_warning() {
                eprintln!("{}: {warning}", server.name);
            }
        }
        let mut ports = cfg.servers.iter().flat_map(config::Server::ports);
        if !launching {
            return others.check_ports(ports);
        }
        // Showing an existing icon does not allocate a port. Still reject known collisions.
        for error in others.errors() {
            eprintln!("Warning: {error}");
        }
        if let Some(conflict) = ports.find_map(|port| others.conflict(port)) {
            return Err(conflict);
        }
        Ok(())
    };
    if let Err(e) = reservations() {
        eprintln!("{e}");
        return 1;
    }
    if proc::running(&cfg.id) {
        eprintln!("an icon with id {} is already running", cfg.id);
        return 2;
    }
    0
}

/// The program that opened this one, by name only: its arguments may carry keys.
fn parent() -> String {
    let all = proc::snapshot();
    let me = all.iter().find(|e| e.pid == std::process::id());
    let Some(me) = me else {
        return "parent unknown".into();
    };
    let older = |e: &&proc::Entry| !matches!((e.created, me.created), (Some(p), Some(c)) if p > c);
    match all.iter().find(|e| e.pid == me.parent).filter(older) {
        Some(p) => {
            let name = proc::image_name(p.pid).unwrap_or_else(|| "name unknown".into());
            format!("parent {name}, pid {}", p.pid)
        }
        None => format!("parent pid {} already gone", me.parent),
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    match first.as_deref() {
        Some("--check") => {
            let file = args.next().unwrap_or_default();
            std::process::exit(check(
                Path::new(&file),
                args.next().as_deref() == Some("--for-tray"),
            ))
        }
        Some("--projects") => {
            let result = Projects::load(None).and_then(|projects| match args.next() {
                Some(port) => projects.available(config::port::number(&port)?),
                None => {
                    let (listing, status) = projects.listing();
                    ui::print(&listing);
                    status
                }
            });
            if let Err(e) = result {
                eprintln!("{e}");
                std::process::exit(1);
            }
            return;
        }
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
    // Off needs only the path: the file may be gone or broken.
    if mode.as_deref() == Some("off") {
        return proc::autostart_off(&path).unwrap_or_else(|e| fail(&e));
    }
    let cfg = config::load(&path).unwrap_or_else(|e| fail(&format!("{}\n\n{e}", path.display())));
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
    let how = if startup {
        "with --startup, as the sign-in entry does"
    } else {
        "from the command line or another program"
    };
    // One copy per server id.
    if !proc::claim(&cfg.id).unwrap_or_else(|e| fail(&e)) {
        #[cfg(target_os = "linux")]
        ui::report_startup("already running");
        journal::note(
            &cfg.id,
            &format!(
                "another copy was opened {how} ({}) and left: this icon already runs",
                parent()
            ),
        );
        return;
    }
    // After an update the start-at-login entry still names the old version.
    let _ = proc::autostart_refresh(&cfg.id, &exe, &path);
    journal::open(
        &path,
        &cfg.id,
        &format!(
            "icon opened for {}, trayserve {}: {how} ({})",
            cfg.name,
            env!("CARGO_PKG_VERSION"),
            parent()
        ),
    );
    app::run(cfg, path);
}
