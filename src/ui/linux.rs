//! The tray icon on Linux: a StatusNotifierItem over D-Bus. KDE shows it as it is; GNOME needs
//! the AppIndicator extension, shows no tooltip and opens the menu on a left click.

use super::fail;
use crate::app::{self, Action, Item};
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, StandardItem, Submenu};
use ksni::{Icon, MenuItem, ToolTip};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use trayserve::config::Config;
use trayserve::status::Dot;

pub const AT_LOGIN: &str = "Show at login";

/// Panels pick the size they need from these.
const SIZES: [usize; 3] = [22, 32, 48];

static HANDLE: OnceLock<Handle<Tray>> = OnceLock::new();
static MAIN: OnceLock<std::thread::Thread> = OnceLock::new();
static QUIT: AtomicBool = AtomicBool::new(false);

struct Tray {
    id: String,
    name: String,
    tip: String,
    icons: Vec<Icon>,
}

impl Tray {
    fn set(&mut self, cfg: &Config, dot: Dot, tip: &str) {
        self.name = cfg.name.clone();
        self.tip = tip.to_string();
        if !super::redraw(dot) {
            return;
        }
        self.icons = SIZES
            .iter()
            .map(|&size| Icon {
                width: size as i32,
                height: size as i32,
                // BGRA to ARGB, byte by byte.
                data: app::picture(cfg, size, dot)
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| [p[3], p[2], p[1], p[0]])
                    .collect(),
            })
            .collect();
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        format!("trayserve-{}", self.id)
    }

    fn title(&self) -> String {
        self.name.clone()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icons.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        let (title, rest) = self.tip.split_once('\n').unwrap_or((&self.tip, ""));
        ToolTip {
            title: title.into(),
            description: rest.into(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        app::act(Action::Open(0), None, "click on the icon");
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let Some((items, cfg)) = app::menu() else {
            return Vec::new();
        };
        let cfg = Arc::new(cfg);
        items.into_iter().map(|it| item(it, &cfg)).collect()
    }

    /// Being here is enough: `ksni` then builds the menu again when it opens, not only at each
    /// check, so a server started in a terminal can be stopped at once.
    fn menu_about_to_show(&mut self) {}
}

/// Underscores mark access keys in a menu label: a real one is written twice.
fn label(s: &str) -> String {
    s.replace('_', "__")
}

/// `cfg` is the config the menu shows.
fn item(it: Item, cfg: &Arc<Config>) -> MenuItem<Tray> {
    let (text, action, enabled, checked) = match it {
        Item::Line => return MenuItem::Separator,
        Item::Sub { label: text, items } => {
            return Submenu {
                label: label(&text),
                submenu: items.into_iter().map(|it| item(it, cfg)).collect(),
                ..Default::default()
            }
            .into();
        }
        Item::Entry {
            label,
            action,
            enabled,
            checked,
        } => (label, action, enabled, checked),
    };
    let cfg = cfg.clone();
    let activate = Box::new(move |_: &mut Tray, _: Option<String>| {
        if let Some(a) = action {
            app::act(a, Some(&cfg), "from the menu");
        }
    });
    match checked {
        Some(checked) => CheckmarkItem {
            label: label(&text),
            enabled,
            checked,
            activate,
            ..Default::default()
        }
        .into(),
        None => StandardItem {
            label: label(&text),
            enabled,
            activate,
            ..Default::default()
        }
        .into(),
    }
}

pub fn show(cfg: &Config, dot: Dot, tip: &str) {
    if let Some(h) = HANDLE.get() {
        h.update(|t| t.set(cfg, dot, tip));
    }
}

/// A desktop notification, if `notify-send` is there.
pub fn say(title: &str, text: &str) {
    super::detached("notify-send", &["--app-name=trayserve", title, text]);
}

pub fn quit() {
    QUIT.store(true, Relaxed);
    if let Some(t) = MAIN.get() {
        t.unpark();
    }
}

pub fn open_url(url: &str) {
    super::detached("xdg-open", &[url]);
}

pub fn report_startup(status: &str) {
    if std::env::var_os("TRAYSERVE_REPORT_STARTUP").as_deref() != Some("1".as_ref()) {
        return;
    }
    let null = std::fs::File::options()
        .write(true)
        .open("/dev/null")
        .unwrap_or_else(|e| fail(&format!("could not open /dev/null: {e}")));
    let mut stdout = io::stdout().lock();
    if writeln!(stdout, "{status}")
        .and_then(|()| stdout.flush())
        .is_err()
    {
        std::process::exit(1);
    }
    for fd in [libc::STDOUT_FILENO, libc::STDERR_FILENO] {
        // SAFETY: null owns an open descriptor and the launcher closes its pipes after the status.
        while unsafe { libc::dup2(null.as_raw_fd(), fd) } == -1 {
            if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                std::process::exit(1);
            }
        }
    }
}

/// Shows the icon in its first state, calls `started` and waits until Quit.
pub fn run(cfg: &Config, started: impl FnOnce()) {
    let mut tray = Tray {
        id: cfg.id.clone(),
        name: String::new(),
        tip: String::new(),
        icons: Vec::new(),
    };
    let (dot, tip) = app::first_look(cfg);
    tray.set(cfg, dot, &tip);
    let handle = tray.spawn().unwrap_or_else(|e| {
        fail(&format!(
            "could not show the icon in the system tray ({e}). On GNOME, install the AppIndicator extension."
        ))
    });
    let _ = MAIN.set(std::thread::current());
    let _ = HANDLE.set(handle);
    report_startup("ready");
    started();
    while !QUIT.load(Relaxed) {
        std::thread::park();
    }
    if let Some(h) = HANDLE.get() {
        h.shutdown().wait();
    }
}
