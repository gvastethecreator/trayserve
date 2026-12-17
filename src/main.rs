#![windows_subsystem = "windows"]
//! trayserve: a tray icon that shows a local server's status, opens it on click and can start and stop it.
//!   trayserve [tray.toml]                      run
//!   trayserve --autostart on|off [tray.toml]   add or remove the start-with-Windows entry
//!   trayserve --startup <tray.toml>            what that entry runs: silent if the file is gone
//!   trayserve --check <tray.toml | icon>       for scripts: no icon, no dialog. Exit code 0 when
//!       the file is fine, 1 when it is not (why, on stderr), 2 when that icon already runs

use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use trayserve::config::{self, Config};
use trayserve::proc::{self, Child, Stop, wide};
use trayserve::status::{self, Phase};
use trayserve::{icon, shell};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, OpenMutexW};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const NIN_SELECT: u32 = 0x400;
const NIN_KEYSELECT: u32 = 0x401;
const START_GRACE: Duration = Duration::from_secs(60);
const OPEN: usize = 1;
const START: usize = 2;
const RESTART: usize = 3;
const STOP: usize = 4;
const QUIT: usize = 5;
const KILL: usize = 6;
const AT_LOGON: usize = 7;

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

/// What the menu needs from the worker: whether the server answers, and whether a server this
/// icon started is still running.
static UP: AtomicBool = AtomicBool::new(false);
static OURS: AtomicBool = AtomicBool::new(false);
/// The other process the open menu offers to close: PID and program name.
static FOREIGN: Mutex<Option<(u32, String)>> = Mutex::new(None);

/// What the icon shows now; kept so `TaskbarCreated` can put it back.
struct Shown {
    tip: String,
    icon: isize,
    size: usize,
    dot: Option<status::Dot>,
}

static CTX: OnceLock<Ctx> = OnceLock::new();
static SHOWN: Mutex<Shown> = Mutex::new(Shown {
    tip: String::new(),
    icon: 0,
    size: 0,
    dot: None,
});
static TASKBAR: AtomicU32 = AtomicU32::new(0);

fn fail(msg: &str) -> ! {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(msg).as_ptr(),
            wide("trayserve").as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };
    std::process::exit(1)
}

fn nid(h: HWND) -> NOTIFYICONDATAW {
    // SAFETY: all-zero is a valid NOTIFYICONDATAW.
    let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = h;
    n.uID = 1;
    n
}

fn put<const N: usize>(dst: &mut [u16; N], s: &str) {
    for (d, c) in dst.iter_mut().zip(s.encode_utf16().take(N - 1)) {
        *d = c;
    }
}

/// Puts the icon in the tray. Explorer may not take it (it is busy at sign-in): `show` tries again.
fn add(h: HWND) {
    let s = SHOWN.lock().unwrap();
    let mut n = nid(h);
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    n.uCallbackMessage = WM_TRAY;
    n.hIcon = s.icon as HICON;
    put(&mut n.szTip, &s.tip);
    // SAFETY: `n` is fully initialised; the shell copies it.
    unsafe {
        Shell_NotifyIconW(NIM_ADD, &n);
        n.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &n);
    }
}

/// Shows `phase`: a new icon only when the dot or the taskbar scale changed, a new tooltip always.
/// Adds the icon if it is not in the tray yet.
fn show(h: HWND, cfg: &Config, phase: &Phase) {
    let dot = status::dot(phase);
    let tip = status::tooltip(&cfg.name, phase);
    let mut s = SHOWN.lock().unwrap();
    let mut n = nid(h);
    n.uFlags = NIF_TIP;
    let size = shell::icon_size();
    let mut old = null_mut();
    if s.dot != Some(dot) || s.size != size {
        let mut px = shell::load_base(&cfg.icon, size).unwrap_or_else(|| shell::own_icon(size));
        icon::overlay(&mut px, size, dot);
        old = s.icon as HICON;
        s.icon = shell::make_icon(size, &px) as isize;
        s.dot = Some(dot);
        s.size = size;
        n.uFlags |= NIF_ICON;
        n.hIcon = s.icon as HICON;
    }
    put(&mut n.szTip, &tip);
    s.tip = tip;
    // SAFETY: `n` is fully initialised; the shell copies it.
    let there = unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) } != 0;
    // SAFETY: `old` was made by `make_icon`, and the shell now has the new icon.
    unsafe { shell::destroy(old) };
    drop(s);
    if !there {
        add(h);
    }
}

fn balloon(h: HWND, cfg: &Config, text: &str) {
    let mut n = nid(h);
    n.uFlags = NIF_INFO;
    n.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND;
    put(&mut n.szInfoTitle, &cfg.name);
    put(&mut n.szInfo, text);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) };
}

fn open_url(url: &str) {
    unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(url).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
}

fn menu(h: HWND, cfg: &Config, path: &Path) {
    let (up, ours) = (UP.load(Relaxed), OURS.load(Relaxed));
    // While this icon's server runs, whatever listens is its own: Stop handles it.
    let foreign = if ours {
        None
    } else {
        proc::foreign(cfg.health.port)
    };
    let gray = |off: bool| if off { MF_GRAYED } else { 0 };
    // SAFETY: a popup menu built, shown and destroyed on the window's own thread.
    unsafe {
        let m = CreatePopupMenu();
        let item = |id: usize, text: &str, flags: u32| {
            AppendMenuW(m, MF_STRING | flags, id, wide(text).as_ptr())
        };
        item(OPEN, &format!("Open {}", cfg.name), 0);
        if !cfg.start.is_empty() || foreign.is_some() {
            AppendMenuW(m, MF_SEPARATOR, 0, null());
        }
        if !cfg.start.is_empty() {
            item(START, "Start", gray(up || ours));
            item(RESTART, "Restart", gray(!ours));
            item(STOP, "Stop", gray(!ours));
        }
        if let Some((pid, name)) = &foreign {
            item(KILL, &format!("Close {name} (PID {pid})…"), 0);
        }
        if !cfg.start.is_empty() {
            let cmd: String = cfg.start.join(" ").chars().take(90).collect();
            item(0, &format!("Runs: {cmd}"), MF_GRAYED);
        }
        *FOREIGN.lock().unwrap() = foreign;
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        let on = proc::autostart_is_on(path);
        item(
            AT_LOGON,
            "Show when Windows starts",
            if on { MF_CHECKED } else { 0 },
        );
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        item(QUIT, "Quit (the server keeps running)", 0);
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(h);
        TrackPopupMenu(m, TPM_RIGHTBUTTON, p.x, p.y, 0, h, null());
        PostMessageW(h, WM_NULL, 0, 0);
        DestroyMenu(m);
    }
}

/// Asks before closing a process this icon did not start. No is the default button.
fn confirm_kill(h: HWND, cfg: &Config, pid: u32, name: &str) -> bool {
    let text = format!(
        "Close {name} (PID {pid})?\n\nThis icon did not start it: it may be a server you opened in a terminal. The processes it created close too."
    );
    // SAFETY: NUL terminated strings; the dialog runs its own message loop on this thread.
    unsafe {
        MessageBoxW(
            h,
            wide(&text).as_ptr(),
            wide(&cfg.name).as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) == IDYES
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let cfg = || CTX.get().map(|c| c.cfg.lock().unwrap().clone());
    match m {
        WM_TRAY => {
            match (lp & 0xffff) as u32 {
                NIN_SELECT | NIN_KEYSELECT => {
                    if let Some(c) = cfg() {
                        open_url(&c.url)
                    }
                }
                WM_CONTEXTMENU => {
                    if let (Some(c), Some(x)) = (cfg(), CTX.get()) {
                        menu(h, &c, &x.path)
                    }
                }
                _ => {}
            }
            0
        }
        WM_COMMAND => {
            let send = |c: Cmd| {
                if let Some(x) = CTX.get() {
                    let _ = x.tx.lock().unwrap().send(c);
                }
            };
            match wp & 0xffff {
                OPEN => {
                    if let Some(c) = cfg() {
                        open_url(&c.url)
                    }
                }
                START => send(Cmd::Start),
                RESTART => send(Cmd::Restart),
                STOP => send(Cmd::Stop),
                KILL => {
                    let foreign = FOREIGN.lock().unwrap().take();
                    if let (Some((pid, name)), Some(c)) = (foreign, cfg())
                        && confirm_kill(h, &c, pid, &name)
                    {
                        send(Cmd::Kill(pid))
                    }
                }
                AT_LOGON => {
                    if let (Some(c), Some(x)) = (cfg(), CTX.get()) {
                        let r = if proc::autostart_is_on(&x.path) {
                            proc::autostart_off(Some(&c.id), &x.path)
                        } else {
                            let exe = std::env::current_exe().unwrap_or_default();
                            proc::autostart_on(&c.id, &exe, &x.path)
                        };
                        if let Err(e) = r {
                            balloon(h, &c, &e);
                        }
                    }
                }
                QUIT => {
                    unsafe { DestroyWindow(h) };
                }
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &nid(h));
                PostQuitMessage(0);
            }
            0
        }
        _ if m != 0 && m == TASKBAR.load(Relaxed) => {
            // Explorer restarted: its icons are gone, put ours back.
            add(h);
            0
        }
        _ => unsafe { DefWindowProcW(h, m, wp, lp) },
    }
}

/// When the config and the icon were last written.
type Stamp = [Option<SystemTime>; 2];

fn stamp(path: &Path, icon: &Path) -> Stamp {
    [path, icon].map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
}

struct Worker {
    hwnd: usize,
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
    fn h(&self) -> HWND {
        self.hwnd as HWND
    }

    fn set(&mut self, p: Phase) {
        UP.store(matches!(p, Phase::Up(_)), Relaxed);
        let ours = self.child.as_ref().is_some_and(|c| c.exited().is_none());
        OURS.store(ours, Relaxed);
        self.phase = p;
        show(self.h(), &self.cfg, &self.phase);
    }

    fn say(&self, text: &str) {
        balloon(self.h(), &self.cfg, text);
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
                SHOWN.lock().unwrap().dot = None;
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

fn worker(hwnd: usize, cfg: Config, path: PathBuf, rx: Receiver<Cmd>) {
    let record = proc::record(&path);
    let mut w = Worker {
        hwnd,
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
trayserve --autostart on|off [tray.toml]   show it, or stop showing it, when Windows starts
trayserve --check <tray.toml | icon>       say what is wrong with a file, without showing anything
trayserve --version";

/// Prints to a pipe or a file if there is one, else to the console this was started from: a
/// windowless program is not attached to that one by itself.
fn print(text: &str) {
    // SAFETY: plain calls; attaching fails harmlessly when there is no console.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    println!("{text}");
}

fn mutex_name(id: &str) -> Vec<u16> {
    wide(&format!("Local\\trayserve-{id}"))
}

/// `--check`: says on stderr what is wrong with a config or an icon, and never opens a dialog.
fn check(path: &Path) -> i32 {
    let readable = |icon: &Path| {
        let ok = shell::load_base(icon, 16).is_some();
        if !ok {
            eprintln!(
                "{} is not an .ico or .png that Windows can read",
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
    // SAFETY: NUL terminated name; the handle goes away with the process. 0x100000 is SYNCHRONIZE.
    if !unsafe { OpenMutexW(0x10_0000, 0, mutex_name(&cfg.id).as_ptr()) }.is_null() {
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
        Some("--version") => return print(concat!("trayserve ", env!("CARGO_PKG_VERSION"))),
        Some("--help") => return print(HELP),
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
    if autostart {
        let exe = std::env::current_exe().unwrap_or_default();
        if mode.as_deref() != Some("on") {
            fail("Usage: trayserve --autostart on|off [tray.toml]");
        }
        return proc::autostart_on(&cfg.id, &exe, &path).unwrap_or_else(|e| fail(&e));
    }
    if !cfg.icon.is_file() {
        fail(&format!("Icon not found: {}", cfg.icon.display()));
    }

    // SAFETY: Win32 start-up on the main thread; every pointer passed outlives its call.
    unsafe {
        // One copy per server id; the handle lives as long as the process.
        CreateMutexW(null(), 0, mutex_name(&cfg.id).as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        // After an update the start-with-Windows entry still names the old version.
        let exe = std::env::current_exe().unwrap_or_default();
        let _ = proc::autostart_refresh(&cfg.id, &exe, &path);
        TASKBAR.store(
            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            Relaxed,
        );
        let (class, title) = (wide("trayserve"), wide(&cfg.id));
        let hi = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = hi;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // A hidden top-level window: message-only windows do not get the TaskbarCreated broadcast.
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hi,
            null(),
        );
        let (tx, rx) = channel();
        let _ = CTX.set(Ctx {
            cfg: Mutex::new(cfg.clone()),
            path: path.clone(),
            tx: Mutex::new(tx),
        });
        show(h, &cfg, &Phase::Unknown);
        let hv = h as usize;
        std::thread::spawn(move || worker(hv, cfg, path, rx));
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
