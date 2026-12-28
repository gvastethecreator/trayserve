//! The tray icon on Windows: a notification area icon owned by a hidden window.

use crate::app::{self, Action, Item};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use trayserve::config::Config;
use trayserve::journal;
use trayserve::proc::wide;
use trayserve::shell;
use trayserve::status;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const AT_LOGIN: &str = "Show when Windows starts";

const WM_TRAY: u32 = WM_APP + 1;
const NIN_SELECT: u32 = 0x400;
const NIN_KEYSELECT: u32 = 0x401;

/// What the icon shows now; kept so `TaskbarCreated` can put it back.
struct Shown {
    tip: String,
    icon: isize,
    size: usize,
    dot: Option<status::Dot>,
}

static SHOWN: Mutex<Shown> = Mutex::new(Shown {
    tip: String::new(),
    icon: 0,
    size: 0,
    dot: None,
});
static TASKBAR: AtomicU32 = AtomicU32::new(0);
static HWND_: AtomicUsize = AtomicUsize::new(0);

fn h() -> HWND {
    HWND_.load(Relaxed) as HWND
}

pub fn fail(msg: &str) -> ! {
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

/// Prints to a pipe or a file if there is one, else to the console this was started from: a
/// windowless program is not attached to that one by itself.
pub fn print(text: &str) {
    // SAFETY: plain calls; attaching fails harmlessly when there is no console.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    println!("{text}");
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

/// Shows `dot` and `tip`: a new icon only when the dot or the taskbar scale changed, a new
/// tooltip always. Adds the icon if it is not in the tray yet.
pub fn show(cfg: &Config, dot: status::Dot, tip: &str) {
    let h = h();
    let tip = tip.to_string();
    let mut s = SHOWN.lock().unwrap();
    let mut n = nid(h);
    n.uFlags = NIF_TIP;
    let size = shell::icon_size();
    let mut old = null_mut();
    if s.dot != Some(dot) || s.size != size {
        let px = app::picture(cfg, size, dot);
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

/// The icon file may have changed: draw it again at the next `show`.
pub fn reset() {
    SHOWN.lock().unwrap().dot = None;
}

/// A balloon next to the icon.
pub fn say(title: &str, text: &str) {
    let mut n = nid(h());
    n.uFlags = NIF_INFO;
    n.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND;
    put(&mut n.szInfoTitle, title);
    put(&mut n.szInfo, text);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) };
}

pub fn open_url(url: &str) {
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

pub fn quit() {
    // SAFETY: the window belongs to this thread, where menus and commands run.
    unsafe { DestroyWindow(h()) };
}

/// The owner thread runs the native modal loop. The worker keeps polling.
pub fn ask_port(name: &str, current: u16) -> Result<Option<u16>, String> {
    unsafe extern "system" fn dialog(d: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
        // SAFETY: DialogBoxParamW is synchronous. Its init parameter lives until it returns.
        unsafe {
            match msg {
                WM_INITDIALOG => {
                    let (title, port) = &*(lp as *const (Vec<u16>, u16));
                    SetWindowTextW(d, title.as_ptr());
                    SetDlgItemInt(d, 202, u32::from(*port), 0);
                }
                WM_COMMAND if wp as u16 == IDOK as u16 => {
                    // ES_NUMBER still allows pasted text. Read one extra character so
                    // an overlong entry can never be accepted as a five-digit prefix.
                    let mut buf = [0u16; 7];
                    let len = GetDlgItemTextW(d, 202, buf.as_mut_ptr(), buf.len() as i32);
                    let value = String::from_utf16_lossy(&buf[..len as usize]);
                    if let Ok(port) = trayserve::config::port::number(&value) {
                        EndDialog(d, port as isize);
                    } else {
                        MessageBoxW(
                            d,
                            wide("Enter a port from 1 to 65535 using digits only.").as_ptr(),
                            wide("Change port").as_ptr(),
                            MB_OK | MB_ICONWARNING,
                        );
                    }
                }
                WM_CLOSE => {
                    EndDialog(d, 0);
                }
                WM_COMMAND if wp as u16 == IDCANCEL as u16 => {
                    EndDialog(d, 0);
                }
                _ => return 0,
            }
            1
        }
    }
    let args = (wide(&format!("Change port - {name}")), current);
    // SAFETY: 201 is the dialog resource in this module, owned by the tray window.
    match unsafe {
        DialogBoxParamW(
            GetModuleHandleW(null()),
            201 as *const u16,
            h(),
            Some(dialog),
            &raw const args as isize,
        )
    } {
        -1 => Err(std::io::Error::last_os_error().to_string()),
        0 => Ok(None),
        port => Ok(Some(port as u16)),
    }
}

/// A popup menu with `items`. Destroying it destroys its submenus too.
///
/// SAFETY: call on the window's thread.
unsafe fn build(items: Vec<Item>) -> HMENU {
    // A single `&` would underline the next letter and disappear.
    let text = |label: &str| wide(&label.replace('&', "&&"));
    unsafe {
        let m = CreatePopupMenu();
        for it in items {
            match it {
                Item::Line => {
                    AppendMenuW(m, MF_SEPARATOR, 0, null());
                }
                Item::Sub { label, items } => {
                    let sub = build(items);
                    AppendMenuW(m, MF_POPUP, sub as usize, text(&label).as_ptr());
                }
                Item::Entry {
                    label,
                    action,
                    enabled,
                    checked,
                } => {
                    let mut flags = MF_STRING;
                    if !enabled {
                        flags |= MF_GRAYED;
                    }
                    if checked == Some(true) {
                        flags |= MF_CHECKED;
                    }
                    let id = action.map_or(0, |a| a.id());
                    AppendMenuW(m, flags, id, text(&label).as_ptr());
                }
            }
        }
        m
    }
}

fn menu(h: HWND) {
    let Some((items, cfg)) = app::menu() else {
        return;
    };
    // SAFETY: a popup menu built, shown and destroyed on the window's own thread.
    let id = unsafe {
        let m = build(items);
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(h);
        // It returns the id instead of sending it, so that it stays with the config it belongs to.
        let flags = TPM_RIGHTBUTTON | TPM_RETURNCMD;
        let id = TrackPopupMenu(m, flags, p.x, p.y, 0, h, null());
        PostMessageW(h, WM_NULL, 0, 0);
        DestroyMenu(m);
        id
    };
    if let Some(a) = Action::from_id(id as usize) {
        app::act(a, Some(&cfg), "from the menu");
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_TRAY => {
            match (lp & 0xffff) as u32 {
                NIN_SELECT => app::act(Action::Open(0), None, "click on the icon"),
                NIN_KEYSELECT => app::act(Action::Open(0), None, "keyboard on the icon"),
                WM_CONTEXTMENU => menu(h),
                _ => {}
            }
            0
        }
        // Only from scripts: the menu does not send its ids.
        WM_COMMAND => {
            if let Some(a) = Action::from_id(wp & 0xffff) {
                app::act(
                    a,
                    None,
                    "message from another program (WM_COMMAND), which one is unknown",
                );
            }
            0
        }
        // `taskkill` without `/F` and Task Manager ask this way; the default then closes.
        WM_CLOSE => {
            journal::closing("close request (WM_CLOSE) from another program, which one is unknown");
            unsafe { DefWindowProcW(h, m, wp, lp) }
        }
        // Windows may end the process as soon as this returns: written now.
        WM_ENDSESSION => {
            if wp != 0 {
                journal::closing(if lp as u32 & ENDSESSION_LOGOFF != 0 {
                    "Windows is signing out"
                } else if lp as u32 & ENDSESSION_CLOSEAPP != 0 {
                    "Windows asked it to close, as installers and updates do"
                } else {
                    "Windows is shutting down or restarting"
                });
                journal::closed();
            }
            0
        }
        WM_DESTROY => {
            journal::closed();
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &nid(h));
                PostQuitMessage(0);
            }
            0
        }
        _ if m != 0 && m == TASKBAR.load(Relaxed) => {
            // Explorer restarted: its icons are gone, put ours back.
            journal::log("Explorer restarted, the icon was put back: Windows message");
            add(h);
            0
        }
        _ => unsafe { DefWindowProcW(h, m, wp, lp) },
    }
}

/// Shows the icon in its first state, calls `started` and runs the message loop until Quit.
pub fn run(cfg: &Config, started: impl FnOnce()) {
    // SAFETY: Win32 start-up on the main thread; every pointer passed outlives its call.
    unsafe {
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
        HWND_.store(h as usize, Relaxed);
        let (dot, tip) = app::first_look(cfg);
        show(cfg, dot, &tip);
        started();
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Already said, unless the loop was ended without closing the window.
        journal::closed();
    }
}
