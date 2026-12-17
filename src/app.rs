//! What the icon does, the same on every system: the checks, Start, Stop and the menu. The `ui`
//! module of each system only draws it.

use crate::ui;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use trayserve::config::{self, Config};
use trayserve::icon;
use trayserve::proc::{self, Child, Stop};
use trayserve::status::{self, Dot, Phase};

const START_GRACE: Duration = Duration::from_secs(60);

enum Cmd {
    Start,
    Restart,
    Stop,
    Kill(u32),
}

struct Ctx {
    cfg: Mutex<Config>,
    path: PathBuf,
    tx: Mutex<Sender<Cmd>>,
}

static CTX: OnceLock<Ctx> = OnceLock::new();
/// What the menu needs from the worker: whether the server answers, and whether a server this
/// icon started is still running.
static UP: AtomicBool = AtomicBool::new(false);
static OURS: AtomicBool = AtomicBool::new(false);
/// The other process the last menu offered to close: PID and program name.
static FOREIGN: Mutex<Option<(u32, String)>> = Mutex::new(None);

/// What a menu entry does. The numbers are the Windows command ids: scripts send Quit (5) to an
/// icon to close it cleanly, and the smoke test sends the others.
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Start,
    Restart,
    Stop,
    Quit,
    Kill(u32, String),
    AtLogin,
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
impl Action {
    pub fn id(&self) -> usize {
        match self {
            Action::Open => 1,
            Action::Start => 2,
            Action::Restart => 3,
            Action::Stop => 4,
            Action::Quit => 5,
            Action::Kill(..) => 6,
            Action::AtLogin => 7,
        }
    }

    pub fn from_id(id: usize) -> Option<Action> {
        Some(match id {
            1 => Action::Open,
            2 => Action::Start,
            3 => Action::Restart,
            4 => Action::Stop,
            5 => Action::Quit,
            6 => {
                let (pid, name) = FOREIGN.lock().unwrap().clone()?;
                Action::Kill(pid, name)
            }
            7 => Action::AtLogin,
            _ => return None,
        })
    }
}

pub enum Item {
    Line,
    Entry {
        label: String,
        /// None: a line of text that does nothing.
        action: Option<Action>,
        enabled: bool,
        /// Some: a check mark, on or off.
        checked: Option<bool>,
    },
}

fn entry(label: String, action: Action, enabled: bool) -> Item {
    Item::Entry {
        label,
        action: Some(action),
        enabled,
        checked: None,
    }
}

/// The menu as it should look now.
pub fn menu() -> Vec<Item> {
    let Some(ctx) = CTX.get() else {
        return Vec::new();
    };
    let cfg = ctx.cfg.lock().unwrap().clone();
    let (up, ours) = (UP.load(Relaxed), OURS.load(Relaxed));
    // While this icon's server runs, whatever listens is its own: Stop handles it.
    let foreign = if ours {
        None
    } else {
        proc::foreign(cfg.health.port)
    };
    *FOREIGN.lock().unwrap() = foreign.clone();
    let start = !cfg.start.is_empty();
    let mut m = vec![entry(format!("Open {}", cfg.name), Action::Open, true)];
    if start || foreign.is_some() {
        m.push(Item::Line);
    }
    if start {
        m.push(entry("Start".into(), Action::Start, !(up || ours)));
        m.push(entry("Restart".into(), Action::Restart, ours));
        m.push(entry("Stop".into(), Action::Stop, ours));
    }
    if let Some((pid, name)) = foreign {
        let label = format!("Close {name} (PID {pid})…");
        m.push(entry(label, Action::Kill(pid, name), true));
    }
    if start {
        let cmd: String = cfg.start.join(" ").chars().take(90).collect();
        m.push(Item::Entry {
            label: format!("Runs: {cmd}"),
            action: None,
            enabled: false,
            checked: None,
        });
    }
    m.push(Item::Line);
    m.push(Item::Entry {
        label: ui::AT_LOGIN.into(),
        action: Some(Action::AtLogin),
        enabled: true,
        checked: Some(proc::autostart_is_on(&ctx.path)),
    });
    m.push(Item::Line);
    m.push(entry(
        "Quit (the server keeps running)".into(),
        Action::Quit,
        true,
    ));
    m
}

/// The question asked before closing a process this icon did not start.
pub fn kill_question(pid: u32, name: &str) -> String {
    format!(
        "Close {name} (PID {pid})?\n\nThis icon did not start it: it may be a server you opened in a terminal. The processes it created close too."
    )
}

/// Does what a menu entry says. Runs on the thread of the menu.
pub fn act(a: Action) {
    let Some(ctx) = CTX.get() else {
        return;
    };
    let cfg = ctx.cfg.lock().unwrap().clone();
    let send = |c: Cmd| {
        let _ = ctx.tx.lock().unwrap().send(c);
    };
    match a {
        Action::Open => ui::open_url(&cfg.url),
        Action::Start => send(Cmd::Start),
        Action::Restart => send(Cmd::Restart),
        Action::Stop => send(Cmd::Stop),
        Action::Kill(pid, name) => {
            if ui::CONFIRMS_IN_MENU || ui::confirm(&cfg.name, &kill_question(pid, &name)) {
                send(Cmd::Kill(pid))
            }
        }
        Action::AtLogin => {
            let r = if proc::autostart_is_on(&ctx.path) {
                proc::autostart_off(Some(&cfg.id), &ctx.path)
            } else {
                let exe = std::env::current_exe().unwrap_or_default();
                proc::autostart_on(&cfg.id, &exe, &ctx.path)
            };
            if let Err(e) = r {
                ui::say(&cfg.name, &e);
            }
        }
        Action::Quit => ui::quit(),
    }
}

/// The tray picture at `size` px, BGRA: the project's icon, or trayserve's own, with the dot.
pub fn picture(cfg: &Config, size: usize, dot: Dot) -> Vec<u8> {
    let mut px = ui::load_base(&cfg.icon, size).unwrap_or_else(|| ui::own_icon(size));
    icon::overlay(&mut px, size, dot);
    px
}

/// Shows the icon and runs until Quit.
pub fn run(cfg: Config, path: PathBuf) {
    let (tx, rx) = channel();
    let _ = CTX.set(Ctx {
        cfg: Mutex::new(cfg.clone()),
        path: path.clone(),
        tx: Mutex::new(tx),
    });
    let c = cfg.clone();
    ui::run(&cfg, move || {
        std::thread::spawn(move || worker(c, path, rx));
    });
}

/// When the config and the icon were last written.
type Stamp = [Option<SystemTime>; 2];

fn stamp(path: &Path, icon: &Path) -> Stamp {
    [path, icon].map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
}

struct Worker {
    cfg: Config,
    path: PathBuf,
    stamp: Stamp,
    record: PathBuf,
    child: Option<Child>,
    stopped: bool,
    seen_up: bool,
    starting_until: Option<Instant>,
    failed: Option<String>,
    phase: Phase,
}

impl Worker {
    fn set(&mut self, p: Phase) {
        UP.store(matches!(p, Phase::Up(_)), Relaxed);
        let ours = self.child.as_ref().is_some_and(|c| c.exited().is_none());
        OURS.store(ours, Relaxed);
        self.phase = p;
        ui::show(&self.cfg, &self.phase);
    }

    fn say(&self, text: &str) {
        ui::say(&self.cfg.name, text);
    }

    /// Takes an edited `tray.toml` or icon without a restart. The `id` stays: it names this copy.
    fn reload(&mut self) {
        let now = stamp(&self.path, &self.cfg.icon);
        // Only the config has to be there: the edit may be that the old icon was replaced.
        if now == self.stamp || now[0].is_none() {
            return;
        }
        self.stamp = now;
        match config::load(&self.path) {
            Ok(mut new) => {
                new.id = std::mem::take(&mut self.cfg.id);
                self.stamp = stamp(&self.path, &new.icon);
                if let Some(c) = CTX.get() {
                    *c.cfg.lock().unwrap() = new.clone();
                }
                self.cfg = new;
                ui::reset();
            }
            Err(e) => self.say(&format!("tray.toml, {e}")),
        }
    }

    fn poll(&mut self) {
        if let Some(p) = status::probe(&self.cfg.health)
            && (200..300).contains(&p.code)
        {
            self.stopped = false;
            self.seen_up = true;
            self.starting_until = None;
            self.failed = None;
            return self.set(Phase::Up(status::report(&p)));
        }
        if let Some(until) = self.starting_until {
            let code = self
                .child
                .as_ref()
                .and_then(|c| c.exited())
                .filter(|c| *c != 0);
            if let Some(c) = code {
                self.starting_until = None;
                self.failed = Some(format!("ended with code {c}"));
            } else if Instant::now() > until {
                self.starting_until = None;
                self.failed = Some("did not start in 60 s".into());
            } else {
                return self.set(Phase::Starting);
            }
        }
        let p = if let Some(why) = self.failed.clone() {
            Phase::Down {
                red: true,
                detail: Some(why),
            }
        } else if self.stopped {
            Phase::Stopped
        } else if self.seen_up {
            Phase::Down {
                red: true,
                detail: None,
            }
        } else {
            Phase::Down {
                red: false,
                detail: None,
            }
        };
        self.set(p);
    }

    fn start(&mut self) {
        if self.cfg.start.is_empty() {
            return;
        }
        if status::probe(&self.cfg.health).is_some_and(|p| (200..300).contains(&p.code)) {
            self.say("It is already responding.");
            return self.poll();
        }
        let running = self.child.as_ref().filter(|c| c.exited().is_none());
        let why = match running {
            Some(c) => Some(format!(
                "It was already started and still runs: process {}. Use Restart or Stop.",
                c.pid
            )),
            None => proc::taken(self.cfg.health.port),
        };
        if let Some(why) = why {
            self.say(&why);
            return self.poll();
        }
        match Child::spawn(&self.cfg.start, &self.cfg.cwd) {
            Ok(c) => {
                c.save(&self.record);
                self.child = Some(c);
                self.stopped = false;
                self.failed = None;
                self.starting_until = Some(Instant::now() + START_GRACE);
                self.set(Phase::Starting);
            }
            Err(e) => {
                self.failed = Some(e.clone());
                self.say(&e);
                self.poll();
            }
        }
    }

    /// Returns false when nothing was stopped because it was refused.
    fn stop(&mut self) -> bool {
        match proc::stop(&mut self.child, &self.record, self.cfg.health.port) {
            Stop::Killed(_) => {
                self.stopped = true;
                self.starting_until = None;
                self.failed = None;
                self.set(Phase::Stopped);
                true
            }
            Stop::Nothing => {
                self.say(&format!(
                    "Nothing is listening on port {}.",
                    self.cfg.health.port
                ));
                self.poll();
                true
            }
            Stop::Refused(why) => {
                self.say(&why);
                false
            }
        }
    }

    /// Closes a process this icon did not start, after the user confirmed it by name.
    fn kill(&mut self, pid: u32) {
        match proc::kill_listener(self.cfg.health.port, pid) {
            Ok(()) => {
                self.stopped = true;
                self.starting_until = None;
                self.failed = None;
                self.set(Phase::Stopped);
            }
            Err(why) => {
                self.say(&why);
                self.poll();
            }
        }
    }

    fn restart(&mut self) {
        if !self.stop() {
            return;
        }
        for _ in 0..25 {
            if proc::listeners(self.cfg.health.port).is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        self.start();
    }
}

fn worker(cfg: Config, path: PathBuf, rx: Receiver<Cmd>) {
    let record = proc::record(&path);
    let mut w = Worker {
        child: Child::recall(&record),
        record,
        stamp: stamp(&path, &cfg.icon),
        path,
        cfg,
        stopped: false,
        seen_up: false,
        starting_until: None,
        failed: None,
        phase: Phase::Unknown,
    };
    w.poll();
    if w.cfg.autostart && w.child.is_none() && !matches!(w.phase, Phase::Up(_)) {
        w.start();
    }
    loop {
        let wait = if w.starting_until.is_some() {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(w.cfg.interval)
        };
        let event = rx.recv_timeout(wait);
        w.reload();
        match event {
            Ok(Cmd::Start) => w.start(),
            Ok(Cmd::Stop) => {
                w.stop();
            }
            Ok(Cmd::Restart) => w.restart(),
            Ok(Cmd::Kill(pid)) => w.kill(pid),
            Err(RecvTimeoutError::Timeout) => w.poll(),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
