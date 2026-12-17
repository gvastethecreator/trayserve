//! The tray icon on Linux: a StatusNotifierItem over D-Bus. KDE shows it as it is; GNOME needs
//! the AppIndicator extension, shows no tooltip and opens the menu on a left click.

use crate::app::{self, Action, Item};
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, StandardItem, SubMenu};
use ksni::{Icon, MenuItem, ToolTip};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use trayserve::config::Config;
use trayserve::status::{self, Phase};

pub const AT_LOGIN: &str = "Show at login";
/// There are no dialogs here: Close asks in a submenu.
pub const CONFIRMS_IN_MENU: bool = true;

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
    fn set(&mut self, cfg: &Config, phase: &Phase) {
        let dot = status::dot(phase);
        self.name = cfg.name.clone();
        self.tip = status::tooltip(&cfg.name, phase);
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

    fn activate(&mut self, _x: i32, _y: i32) {
        app::act(Action::Open);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        app::menu().into_iter().map(item).collect()
    }
}

/// Underscores mark access keys in a menu label: a real one is written twice.
fn label(s: &str) -> String {
    s.replace('_', "__")
}

fn item(it: Item) -> MenuItem<Tray> {
    let Item::Entry {
        label: text,
        action,
        enabled,
        checked,
    } = it
    else {
        return MenuItem::Separator;
    };
    if let Some(Action::Kill(pid, name)) = action {
        return SubMenu {
            label: label(&text),
            submenu: vec![
                StandardItem {
                    label: "This icon did not start it".into(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Yes, close it and what it started".into(),
                    activate: Box::new(move |_| app::act(Action::Kill(pid, name.clone()))),
                    ..Default::default()
                }
                .into(),
            ],
            ..Default::default()
        }
        .into();
    }
    let activate: Box<dyn Fn(&mut Tray) + Send> = Box::new(move |_| {
        if let Some(a) = &action {
            app::act(a.clone());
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

pub fn show(cfg: &Config, phase: &Phase) {
    if let Some(h) = HANDLE.get() {
        h.update(|t| t.set(cfg, phase));
    }
}

/// Every `show` draws the icon again: nothing to forget.
pub fn reset() {}

/// A desktop notification, if `notify-send` is there.
pub fn say(title: &str, text: &str) {
    super::detached("notify-send", &["--app-name=trayserve", title, text]);
}

/// Never called: `CONFIRMS_IN_MENU`.
pub fn confirm(_title: &str, _text: &str) -> bool {
    true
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

pub fn fail(msg: &str) -> ! {
    eprintln!("trayserve: {msg}");
    say("trayserve", msg);
    std::process::exit(1)
}

pub fn print(text: &str) {
    println!("{text}");
}

pub fn load_base(path: &Path, size: usize) -> Option<Vec<u8>> {
    trayserve::image::load(path, size)
}

pub fn own_icon(size: usize) -> Vec<u8> {
    trayserve::icon::draw_base(size)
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
    tray.set(cfg, &Phase::Unknown);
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
