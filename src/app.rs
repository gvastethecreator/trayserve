//! What the icon does, the same on every system: the checks, Start, Stop and the menu. The `ui`
//! module of each system only draws it.

use crate::ui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use trayserve::config::{self, Config, Server};
use trayserve::icon;
use trayserve::journal;
use trayserve::proc::{self, Child, Stop};
use trayserve::status::{self, Dot, Phase};

const START_GRACE: Duration = Duration::from_secs(60);

/// The servers a menu entry meant, by key: an edit of `tray.toml` may move them before the worker
/// gets to the command, and Stop must never end another one.
struct Who {
    /// The entry was for all of them.
    all: bool,
    keys: Vec<Option<String>>,
}

impl Who {
    /// Server `i` of `cfg`, or all of its servers.
    fn new(cfg: &Config, i: Option<usize>) -> Who {
        let keys = cfg.servers.iter().map(|s| s.key().map(String::from));
        Who {
            all: i.is_none(),
            keys: match i {
                Some(i) => keys.skip(i).take(1).collect(),
                None => keys.collect(),
            },
        }
    }

    fn has(&self, s: &Server) -> bool {
        self.keys.iter().any(|k| k.as_deref() == s.key())
    }
}

/// What to do, to which servers, and who asked, for the log.
enum Cmd {
    Port(Box<Server>, u16),
    Start(Who, &'static str),
    Restart(Who, &'static str),
    Stop(Who, &'static str),
}

struct Ctx {
    cfg: Mutex<Config>,
    path: PathBuf,
    tx: Mutex<Sender<Cmd>>,
}

static CTX: OnceLock<Ctx> = OnceLock::new();

/// What the menu needs from the worker about each server.
#[derive(Clone, Copy, Default)]
struct Seen {
    /// It answers with a 2xx.
    up: bool,
    /// The server this icon started still runs.
    ours: bool,
    /// Its state in words.
    word: &'static str,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// What a menu entry does: to one server (its index) or to all (`None`). The numbers are the
/// Windows command ids: scripts send Quit (5) to an icon to close it cleanly, and the smoke test
/// sends the others.
#[derive(Clone, Copy, Debug)]
pub enum Action {
    Open(usize),
    Port(usize),
    Start(Option<usize>),
    Restart(Option<usize>),
    Stop(Option<usize>),
    Quit,
    AtLogin,
}

/// The ids of one server's entries start here, four per server.
const SERVER_IDS: usize = 16;

#[cfg_attr(target_os = "linux", allow(dead_code))]
impl Action {
    pub fn id(&self) -> usize {
        let one = |i: usize, k: usize| SERVER_IDS + 4 * i + k;
        match *self {
            Action::Open(0) => 1,
            Action::Start(None) => 2,
            Action::Restart(None) => 3,
            Action::Stop(None) => 4,
            Action::Quit => 5,
            Action::AtLogin => 7,
            Action::Port(i) => 8 + i,
            Action::Open(i) => one(i, 0),
            Action::Start(Some(i)) => one(i, 1),
            Action::Restart(Some(i)) => one(i, 2),
            Action::Stop(Some(i)) => one(i, 3),
        }
    }

    pub fn from_id(id: usize) -> Option<Action> {
        Some(match id {
            1 => Action::Open(0),
            2 => Action::Start(None),
            3 => Action::Restart(None),
            4 => Action::Stop(None),
            5 => Action::Quit,
            7 => Action::AtLogin,
            8..=13 => Action::Port(id - 8),
            n if n >= SERVER_IDS => {
                let i = Some((n - SERVER_IDS) / 4);
                match (n - SERVER_IDS) % 4 {
                    0 => Action::Open((n - SERVER_IDS) / 4),
                    1 => Action::Start(i),
                    2 => Action::Restart(i),
                    _ => Action::Stop(i),
                }
            }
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
    /// A submenu: one server of several.
    Sub {
        label: String,
        items: Vec<Item>,
    },
}

fn entry(label: impl Into<String>, action: Action, enabled: bool) -> Item {
    Item::Entry {
        label: label.into(),
        action: Some(action),
        enabled,
        checked: None,
    }
}

fn text(label: String) -> Item {
    Item::Entry {
        label,
        action: None,
        enabled: false,
        checked: None,
    }
}

/// One server as the menu sees it.
#[derive(Clone, Copy)]
struct View {
    up: bool,
    /// Something runs on its port: the server this icon started, or one started elsewhere.
    running: bool,
    start: bool,
}

/// Start, Restart and Stop of one server, and what it runs.
fn controls(s: &Server, v: View, i: Option<usize>) -> Vec<Item> {
    let mut m = Vec::new();
    if v.start {
        m.push(entry("Start", Action::Start(i), !(v.up || v.running)));
        m.push(entry("Restart", Action::Restart(i), v.running));
    }
    if v.start || v.running {
        m.push(entry("Stop", Action::Stop(i), v.running));
    }
    if v.start {
        let cmd: String = s.start.join(" ").chars().take(90).collect();
        m.push(text(format!("Runs: {cmd}")));
    }
    if config::port::editable(s) {
        m.push(entry(
            format!("Change port ({})...", s.health.port),
            Action::Port(i.unwrap_or(0)),
            !(v.running || v.up),
        ));
    }
    m
}

/// The menu as it should look now, and the config it shows: `act` needs it.
pub fn menu() -> Option<(Vec<Item>, Config)> {
    let ctx = CTX.get()?;
    let cfg = ctx.cfg.lock().unwrap().clone();
    let seen = SEEN.lock().unwrap().clone();
    let views: Vec<View> = cfg
        .servers
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let seen = seen.get(i).copied().unwrap_or_default();
            // A server started in a terminal listens too, and Stop ends it as well.
            let running = seen.ours || proc::listeners(s.health.port).iter().any(|p| *p > 4);
            View {
                up: seen.up,
                running,
                start: !s.start.is_empty(),
            }
        })
        .collect();
    let mut m = Vec::new();
    if let [s] = &cfg.servers[..] {
        m.push(entry(format!("Open {}", cfg.name), Action::Open(0), true));
        let c = controls(s, views[0], None);
        if !c.is_empty() {
            m.push(Item::Line);
        }
        m.extend(c);
    } else {
        for (i, s) in cfg.servers.iter().enumerate() {
            m.push(entry(format!("Open {}", s.name), Action::Open(i), true));
        }
        m.push(Item::Line);
        if views.iter().any(|v| v.start) {
            let can_start = views.iter().any(|v| v.start && !(v.up || v.running));
            let can_restart = views.iter().any(|v| v.start && v.running);
            m.push(entry("Start all", Action::Start(None), can_start));
            m.push(entry("Restart all", Action::Restart(None), can_restart));
        }
        m.push(entry(
            "Stop all",
            Action::Stop(None),
            views.iter().any(|v| v.running),
        ));
        for (i, (s, v)) in cfg.servers.iter().zip(&views).enumerate() {
            let mut items = controls(s, *v, Some(i));
            if items.is_empty() {
                items.push(text("Add start to tray.toml to start it here".into()));
            }
            let word = seen.get(i).map_or("no data", |s| s.word);
            m.push(Item::Sub {
                label: format!("{} · {word}", s.name),
                items,
            });
        }
    }
    m.push(Item::Line);
    m.push(Item::Entry {
        label: ui::AT_LOGIN.into(),
        action: Some(Action::AtLogin),
        enabled: true,
        checked: Some(proc::autostart_is_on(&ctx.path)),
    });
    m.push(Item::Line);
    m.push(entry("Close trayserve", Action::Quit, true));
    Some((m, cfg))
}

/// Does what a menu entry says. Runs on the thread of the menu. `shown` is the config that menu
/// came with; without a menu (a click on the icon, an id sent by a script) the current one counts.
/// `by` is who asked, as the log says it.
pub fn act(a: Action, shown: Option<&Config>, by: &'static str) {
    let Some(ctx) = CTX.get() else {
        return;
    };
    let cfg = shown
        .cloned()
        .unwrap_or_else(|| ctx.cfg.lock().unwrap().clone());
    let send = |c: Cmd| {
        let _ = ctx.tx.lock().unwrap().send(c);
    };
    match a {
        Action::Open(i) => {
            if let Some(s) = cfg.servers.get(i) {
                journal::log(&format!("open [{}] in the browser: {by}", s.name));
                ui::open_url(&s.url);
            }
        }
        Action::Port(i) => {
            let Some(s) = cfg.servers.get(i).filter(|s| config::port::editable(s)) else {
                return;
            };
            match ui::ask_port(&s.name, s.health.port) {
                Ok(Some(port)) if port != s.health.port => {
                    send(Cmd::Port(Box::new(s.clone()), port))
                }
                Ok(_) => {}
                Err(e) => ui::say(&s.name, &e),
            }
        }
        Action::Start(i) => send(Cmd::Start(Who::new(&cfg, i), by)),
        Action::Restart(i) => send(Cmd::Restart(Who::new(&cfg, i), by)),
        Action::Stop(i) => send(Cmd::Stop(Who::new(&cfg, i), by)),
        Action::AtLogin => {
            let r = if proc::autostart_is_on(&ctx.path) {
                proc::autostart_off(&ctx.path)
            } else {
                let exe = std::env::current_exe().unwrap_or_default();
                proc::autostart_on(&cfg.id, &exe, &ctx.path)
            };
            if let Err(e) = r {
                ui::say(&cfg.name, &e);
            }
        }
        Action::Quit => {
            journal::closing(by);
            // Windows writes it when the window goes; elsewhere the program may end inside `quit`.
            if cfg!(unix) {
                journal::closed();
            }
            ui::quit();
        }
    }
}

/// The tray picture at `size` px, BGRA: the project's icon, or trayserve's own, with the dot.
pub fn picture(cfg: &Config, size: usize, dot: Dot) -> Vec<u8> {
    let mut px = icon::load_base(&cfg.icon, size).unwrap_or_else(|| icon::own_icon(size));
    icon::overlay(&mut px, size, dot);
    px
}

/// The dot and the tooltip of `cfg` before the first check.
pub fn first_look(cfg: &Config) -> (Dot, String) {
    look(cfg, &vec![Phase::Unknown; cfg.servers.len()])
}

/// The dot and the tooltip for the phase of each server.
fn look(cfg: &Config, phases: &[Phase]) -> (Dot, String) {
    match phases {
        [p] => (status::dot(p), status::tooltip(&cfg.name, p)),
        _ => (
            status::worst(phases.iter().map(status::dot)),
            status::tooltip_all(
                &cfg.name,
                cfg.servers.iter().map(|s| s.name.as_str()).zip(phases),
            ),
        ),
    }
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

/// One server and what the icon knows about it.
struct Run {
    cfg: Server,
    /// The title of its messages: the project, and the server when there are several.
    title: String,
    notify: bool,
    record: PathBuf,
    child: Option<Child>,
    /// The server of `child` that the log already says has ended.
    gone: Option<u32>,
    stopped: bool,
    seen_up: bool,
    starting_until: Option<Instant>,
    /// Set by Restart, so that the next answer says "restarted" and not "started".
    restarting: bool,
    failed: Option<String>,
    phase: Phase,
}

impl Run {
    fn new(cfg: Server, path: &Path) -> Run {
        let record = proc::record(path, cfg.key());
        Run {
            child: Child::recall(&record),
            record,
            cfg,
            gone: None,
            title: String::new(),
            notify: true,
            stopped: false,
            seen_up: false,
            starting_until: None,
            restarting: false,
            failed: None,
            phase: Phase::Unknown,
        }
    }

    fn port(&self) -> u16 {
        self.cfg.health.port
    }

    fn ours(&self) -> bool {
        self.child.as_ref().is_some_and(|c| c.exited().is_none())
    }

    fn say(&self, text: &str) {
        ui::say(&self.title, text);
    }

    /// A line about this server, named when it has a section: else the `id` of the line says it.
    fn log(&self, text: &str) {
        match self.cfg.key() {
            Some(name) => journal::log(&format!("[{name}] {text}")),
            None => journal::log(text),
        }
    }

    /// Writes down, once, that the server this icon started has ended and this icon did not stop it.
    fn notice_exit(&mut self) {
        if let Some(c) = &self.child
            && self.gone != Some(c.pid)
            && let Some(code) = c.exited()
        {
            self.gone = Some(c.pid);
            self.log(&format!(
                "server (pid {}) ended without this icon stopping it, exit code {code}: by itself or ended by another program, unknown which",
                c.pid
            ));
        }
    }

    /// A notification about a change, unless `notify = false`.
    fn note(&self, text: &str) {
        if self.notify {
            self.say(text);
        }
    }

    /// Takes the new phase, and says what changed if it matters.
    fn set(&mut self, p: Phase) {
        let report = |p: &Phase| match p {
            Phase::Up(r) => r.text.clone().map(|t| format!(": {t}")).unwrap_or_default(),
            _ => String::new(),
        };
        let note = match (&self.phase, &p) {
            (Phase::Starting, Phase::Up(_)) if self.restarting => Some("Restarted.".to_string()),
            (Phase::Starting, Phase::Up(_)) => Some("Started.".to_string()),
            (Phase::Down { red: true, .. }, Phase::Up(_)) => Some("Answers again.".to_string()),
            (Phase::Up(_), Phase::Down { .. }) => Some("Stopped answering.".to_string()),
            // The server's own status changed: ok, warning, failing.
            (Phase::Up(_), Phase::Up(_)) if status::dot(&self.phase) != status::dot(&p) => {
                Some(format!("Now {}{}", status::word(&p), report(&p)))
            }
            _ => None,
        };
        if matches!(p, Phase::Up(_) | Phase::Down { .. }) {
            self.restarting = false;
        }
        self.phase = p;
        if let Some(n) = note {
            self.note(&n);
        }
    }

    /// The state that follows from `probe`, an answer that has just arrived.
    fn show(&mut self, probe: Option<status::Probe>) {
        if let Some(p) = &probe
            && (200..300).contains(&p.code)
        {
            self.stopped = false;
            self.seen_up = true;
            self.starting_until = None;
            self.failed = None;
            return self.set(Phase::Up(status::report(p)));
        }
        if let Some(until) = self.starting_until {
            let code = self
                .child
                .as_ref()
                .and_then(|c| c.exited())
                .filter(|c| *c != 0);
            // Said once, when it fails: the tooltip alone is easy to miss.
            if let Some(c) = code {
                self.starting_until = None;
                self.failed = Some(format!("ended with code {c}"));
                self.say(&format!(
                    "Start ended with code {c}. To see why, run {} in {}",
                    self.cfg.start.join(" "),
                    self.cfg.cwd.display()
                ));
            } else if Instant::now() > until {
                self.starting_until = None;
                self.failed = Some("did not start in 60 s".into());
                self.say(&format!(
                    "Started, but nothing answered on port {} in 60 s. Is that the port in tray.toml?",
                    self.port()
                ));
            } else {
                return self.set(Phase::Starting);
            }
        }
        // Something answers, but not with a 2xx: say which code, or it looks dead.
        let http = probe.map(|p| format!("answers HTTP {}, only 2xx counts", p.code));
        let p = if let Some(why) = self.failed.clone() {
            Phase::Down {
                red: true,
                detail: Some(why),
            }
        } else if self.stopped {
            Phase::Stopped
        } else {
            Phase::Down {
                red: self.seen_up,
                detail: http,
            }
        };
        self.set(p);
    }

    fn start(&mut self, by: &str) {
        if self.cfg.start.is_empty() {
            return;
        }
        self.notice_exit();
        // One request serves both: the check here and the state shown after it.
        let probe = status::probe(&self.cfg.health);
        if probe.as_ref().is_some_and(|p| (200..300).contains(&p.code)) {
            self.log(&format!("Start: not needed, it already responds: {by}"));
            self.say("It is already responding.");
            return self.show(probe);
        }
        let running = self.child.as_ref().filter(|c| c.exited().is_none());
        let why = match running {
            Some(c) => Some(format!(
                "It was already started and still runs: process {}. Use Restart or Stop.",
                c.pid
            )),
            None => proc::taken(self.port()),
        };
        if let Some(why) = why {
            self.log(&format!("Start: not started. {why}: {by}"));
            self.say(&why);
            return self.show(probe);
        }
        match Child::spawn(&self.cfg.start, &self.cfg.cwd) {
            Ok(c) => {
                c.save(&self.record);
                self.log(&format!("Start: server started (pid {}): {by}", c.pid));
                self.gone = None;
                self.child = Some(c);
                self.stopped = false;
                self.failed = None;
                self.starting_until = Some(Instant::now() + START_GRACE);
                self.set(Phase::Starting);
            }
            Err(e) => {
                // Not the message: it can quote an argument of `start`.
                self.log(&format!("Start: the program could not be run: {by}"));
                self.failed = Some(e.clone());
                self.say(&e);
                self.show(probe);
            }
        }
    }

    /// Ends the server, whoever started it. False when it would not end.
    fn stop(&mut self, quiet: bool, by: &str) -> bool {
        let port = self.port();
        self.notice_exit();
        let own = self.child.as_ref().filter(|c| c.exited().is_none());
        let own = own.map(|c| c.pid);
        match proc::stop(&mut self.child, &self.record, port) {
            Stop::Killed => {
                self.log(&match own {
                    Some(pid) => {
                        format!("Stop: ended the server this icon started (pid {pid}): {by}")
                    }
                    None => format!("Stop: ended a server this icon did not start: {by}"),
                });
                // On purpose, so gray, not red.
                self.stopped = true;
                self.starting_until = None;
                self.failed = None;
                self.set(Phase::Stopped);
                if !quiet {
                    self.note("Stopped.");
                }
                true
            }
            Stop::Nothing => {
                self.log(&format!("Stop: nothing to stop: {by}"));
                if !quiet {
                    self.say(&format!("Nothing is listening on port {port}."));
                }
                self.show(status::probe(&self.cfg.health));
                true
            }
            Stop::Refused(why) => {
                self.log(&format!("Stop: failed. {why}: {by}"));
                self.say(&why);
                false
            }
        }
    }

    /// Waits up to 5 s for the port to be free after a stop.
    fn wait_free(&self) {
        for _ in 0..25 {
            if proc::listeners(self.port()).is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

struct Worker {
    cfg: Config,
    path: PathBuf,
    stamp: Stamp,
    runs: Vec<Run>,
}

impl Worker {
    fn change_port(&mut self, old: &Server, port: u16) -> Result<(), String> {
        let run = self
            .runs
            .iter()
            .find(|r| r.cfg == *old)
            .ok_or("The server changed. Open the menu again.")?;
        if run.ours() || run.starting_until.is_some() || proc::taken(run.port()).is_some() {
            return Err("Stop this server before changing its port.".into());
        }
        if proc::taken(port).is_some() {
            return Err(format!(
                "Port {port} is already in use. Choose another port."
            ));
        }
        // Catch ports reserved by the OS as well as listeners.
        let check = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
            .map_err(|_| format!("Port {port} is unavailable. Choose another port."))?;
        config::port::save(&self.path, old, port)?;
        journal::log(&format!(
            "changed [{}] port {} to {port} from the menu",
            old.name, old.health.port
        ));
        drop(check);
        self.stamp[0] = None;
        self.reload();
        self.poll();
        Ok(())
    }

    /// Shows the state of every server, and tells the menu.
    fn draw(&self) {
        let phases: Vec<Phase> = self.runs.iter().map(|r| r.phase.clone()).collect();
        let (dot, tip) = look(&self.cfg, &phases);
        *SEEN.lock().unwrap() = self
            .runs
            .iter()
            .map(|r| Seen {
                up: matches!(r.phase, Phase::Up(_)),
                ours: r.ours(),
                word: status::word(&r.phase),
            })
            .collect();
        ui::show(&self.cfg, dot, &tip);
    }

    /// Gives every server the title and the notify choice of the current config.
    fn label(&mut self) {
        let several = self.runs.len() > 1;
        for r in &mut self.runs {
            r.title = if several {
                format!("{} · {}", self.cfg.name, r.cfg.name)
            } else {
                self.cfg.name.clone()
            };
            r.notify = self.cfg.notify;
        }
    }

    /// Takes an edited `tray.toml` or icon without a restart. The `id` stays: it names this copy.
    /// A server keeps what the icon knows about it while its section keeps its name.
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
                let mut old = std::mem::take(&mut self.runs);
                for s in &new.servers {
                    let same = |r: &Run| r.cfg.key() == s.key();
                    self.runs.push(match old.iter().position(same) {
                        Some(i) => {
                            let mut r = old.swap_remove(i);
                            r.cfg = s.clone();
                            r
                        }
                        None => Run::new(s.clone(), &self.path),
                    });
                }
                if let Some(c) = CTX.get() {
                    *c.cfg.lock().unwrap() = new.clone();
                }
                self.cfg = new;
                self.label();
                ui::reset();
            }
            Err(e) => ui::say(&self.cfg.name, &format!("tray.toml, {e}")),
        }
    }

    /// Checks every server at once: each may take up to its timeout.
    fn poll(&mut self) {
        let urls: Vec<_> = self.runs.iter().map(|r| r.cfg.health.clone()).collect();
        let probes: Vec<_> = std::thread::scope(|s| {
            let jobs: Vec<_> = urls.iter().map(|u| s.spawn(|| status::probe(u))).collect();
            jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
        });
        for (r, p) in self.runs.iter_mut().zip(probes) {
            r.show(p);
        }
    }

    fn start(&mut self, who: &Who, by: &str) {
        for r in self.runs.iter_mut().filter(|r| who.has(&r.cfg)) {
            // "Start all" leaves alone the servers that already run.
            if who.all && (matches!(r.phase, Phase::Up(_)) || r.ours()) {
                continue;
            }
            r.start(by);
        }
    }

    fn stop(&mut self, who: &Who, by: &str) {
        for r in self.runs.iter_mut().filter(|r| who.has(&r.cfg)) {
            // "Stop all" skips, without a word, the servers that are not running.
            if who.all && !r.ours() && proc::listeners(r.port()).is_empty() {
                continue;
            }
            r.stop(false, by);
        }
    }

    /// Stops, then starts again, the servers that have a start command.
    fn restart(&mut self, who: &Who, by: &str) {
        let mut stopped = Vec::new();
        for r in self.runs.iter_mut().filter(|r| who.has(&r.cfg)) {
            if r.cfg.start.is_empty() {
                continue;
            }
            r.log(&format!("Restart: {by}"));
            if r.stop(true, by) {
                stopped.push(r);
            }
        }
        for r in stopped {
            r.wait_free();
            r.restarting = true;
            r.start(by);
        }
    }
}

fn worker(cfg: Config, path: PathBuf, rx: Receiver<Cmd>) {
    let mut w = Worker {
        runs: cfg
            .servers
            .iter()
            .map(|s| Run::new(s.clone(), &path))
            .collect(),
        stamp: stamp(&path, &cfg.icon),
        path,
        cfg,
    };
    w.label();
    w.poll();
    for r in &mut w.runs {
        if r.cfg.autostart && r.child.is_none() && !matches!(r.phase, Phase::Up(_)) {
            r.start("autostart in tray.toml");
        }
    }
    w.draw();
    let opened = Instant::now();
    loop {
        // The icon often opens just before its server (`trayserve && vite`): until it answers
        // once, check every 2 s for the first minute instead of waiting a whole interval.
        let early =
            opened.elapsed() < START_GRACE && w.runs.iter().any(|r| !r.seen_up && !r.stopped);
        let wait = if early || w.runs.iter().any(|r| r.starting_until.is_some()) {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(w.cfg.interval)
        };
        // In short steps, to write down soon that a server ended, without checking more often.
        let due = Instant::now() + wait;
        let event = loop {
            let left = due.saturating_duration_since(Instant::now());
            let event = rx.recv_timeout(left.min(Duration::from_secs(2)));
            w.runs.iter_mut().for_each(Run::notice_exit);
            journal::beat();
            if !matches!(event, Err(RecvTimeoutError::Timeout)) || Instant::now() >= due {
                break event;
            }
        };
        w.reload();
        match event {
            Ok(Cmd::Port(server, port)) => {
                if let Err(e) = w.change_port(&server, port) {
                    ui::say(&server.name, &e);
                }
            }
            Ok(Cmd::Start(who, by)) => w.start(&who, by),
            Ok(Cmd::Stop(who, by)) => w.stop(&who, by),
            Ok(Cmd::Restart(who, by)) => w.restart(&who, by),
            Err(RecvTimeoutError::Timeout) => w.poll(),
            Err(RecvTimeoutError::Disconnected) => return,
        }
        w.draw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_keeps_its_server_when_the_file_changes() {
        let load = |sections: &[(&str, u16)]| {
            let mut t = "url = 'http://localhost:1/'\nicon = 'a.ico'\n".to_string();
            for (name, port) in sections {
                t += &format!("[{name}]\nurl = 'http://localhost:{port}/'\n");
            }
            config::parse(&t, Path::new("proj")).unwrap()
        };
        let shown = load(&[("web", 2), ("api", 3)]);
        // The same servers in another order, and a new one in the middle.
        let now = load(&[("api", 3), ("jobs", 4), ("web", 2)]);
        let ports = |i| {
            let who = Who::new(&shown, i);
            let hit = now.servers.iter().filter(|s| who.has(s));
            hit.map(|s| s.health.port).collect::<Vec<_>>()
        };
        assert_eq!(ports(Some(0)), [1]);
        assert_eq!(ports(Some(1)), [2]);
        assert_eq!(ports(Some(2)), [3]);
        assert!(ports(Some(3)).is_empty());
        // All that the menu showed: not the server it did not have.
        assert_eq!(ports(None), [1, 3, 2]);
    }
}
