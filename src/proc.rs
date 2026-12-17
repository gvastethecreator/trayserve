//! Starting and stopping the server, and the "start with Windows" entry.
//!
//! Stop only ends what this icon started. The icon remembers it in a small file, so that closing
//! and opening the icon again does not lose it. Another process on the port is only closed by
//! `kill_listener`, which the menu offers by name and after a confirmation.

use std::path::{Path, PathBuf};
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA, FILETIME,
    HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::Storage::FileSystem::SearchPathW;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_READ, REG_SZ, RegCloseKey, RegDeleteKeyValueW, RegEnumValueW,
    RegOpenKeyExW, RegSetKeyValueW,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, GetExitCodeProcess, GetProcessTimes, OpenProcess,
    PROCESS_INFORMATION, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, STARTUPINFOW, TerminateProcess,
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn from_wide(w: &[u16]) -> String {
    String::from_utf16_lossy(w)
}

/// `start[0]` as a full path: used as is when absolute, joined to `cwd` when it has folders,
/// searched in PATH when it is a bare name (first as `.exe`, then as `.cmd`, like npm).
pub fn resolve_exe(cwd: &Path, program: &str) -> PathBuf {
    let p = Path::new(program);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    if program.contains(['\\', '/']) {
        return cwd.join(p);
    }
    let name = wide(program);
    let mut buf = vec![0u16; 1024];
    for ext in [".exe", ".cmd"] {
        // SAFETY: both strings are NUL terminated and `buf` is as long as announced.
        let n = unsafe {
            SearchPathW(
                std::ptr::null(),
                name.as_ptr(),
                wide(ext).as_ptr(),
                buf.len() as u32,
                buf.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        } as usize;
        if n > 0 && n < buf.len() {
            return PathBuf::from(from_wide(&buf[..n]));
        }
    }
    cwd.join(p)
}

/// Command line quoting that programs undo exactly (the `CommandLineToArgvW` rules).
pub fn quote_args(args: &[String]) -> String {
    let mut out = String::new();
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if !a.is_empty() && !a.contains([' ', '\t', '"']) {
            out.push_str(a);
            continue;
        }
        out.push('"');
        let mut slashes = 0;
        for c in a.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                    out.push('"');
                    slashes = 0;
                }
                _ => {
                    out.extend(std::iter::repeat_n('\\', slashes));
                    out.push(c);
                    slashes = 0;
                }
            }
        }
        out.extend(std::iter::repeat_n('\\', slashes * 2));
        out.push('"');
    }
    out
}

/// An open process handle. What we ask about a process and the final kill go through the same
/// handle, so a PID that changes owner in between can never be hit by mistake.
pub struct Proc(HANDLE);

// SAFETY: a kernel handle is usable from any thread.
unsafe impl Send for Proc {}

impl Drop for Proc {
    fn drop(&mut self) {
        // SAFETY: closes the handle owned by `self` once.
        unsafe { CloseHandle(self.0) };
    }
}

const ACCESS: u32 = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;

impl Proc {
    pub fn open(pid: u32) -> Option<Proc> {
        // SAFETY: plain OpenProcess; the handle is owned (and closed) by the `Proc`.
        let h = unsafe { OpenProcess(ACCESS, 0, pid) };
        (!h.is_null()).then_some(Proc(h))
    }

    /// When the process was created (FILETIME ticks).
    pub fn created(&self) -> Option<u64> {
        // SAFETY: all-zero FILETIMEs are valid outputs for GetProcessTimes.
        let (mut c, mut e, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) =
            unsafe { std::mem::zeroed() };
        // SAFETY: `self.0` is a valid handle and the four outputs are valid.
        let ok = unsafe { GetProcessTimes(self.0, &mut c, &mut e, &mut k, &mut u) };
        (ok != 0).then(|| (u64::from(c.dwHighDateTime) << 32) | u64::from(c.dwLowDateTime))
    }

    pub fn exited(&self) -> Option<u32> {
        let mut code = 0u32;
        // SAFETY: `self.0` is a valid handle.
        let ok = unsafe { GetExitCodeProcess(self.0, &mut code) };
        (ok != 0 && code != 259).then_some(code)
    }

    pub fn terminate(&self) {
        // SAFETY: `self.0` is a valid handle with PROCESS_TERMINATE.
        unsafe { TerminateProcess(self.0, 1) };
    }
}

/// The server this icon started, now or before it was last closed.
pub struct Child {
    pub pid: u32,
    proc: Proc,
}

impl Child {
    pub fn spawn(start: &[String], cwd: &Path) -> Result<Child, String> {
        let exe = resolve_exe(cwd, &start[0]);
        if !exe.is_file() {
            return Err(format!("not found: {}", exe.display()));
        }
        let mut args = start.to_vec();
        args[0] = exe.display().to_string();
        let mut line = quote_args(&args);
        let mut app = exe.clone();
        if exe
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
        {
            // With /s, cmd drops the outer quotes and keeps the rest of the line as it is.
            app = resolve_exe(cwd, "cmd");
            line = format!("cmd.exe /d /s /c \"{line}\"");
        }
        let mut cmd = wide(&line);
        let (app, dir) = (
            wide(&app.display().to_string()),
            wide(&cwd.display().to_string()),
        );
        // SAFETY: all-zero is a valid STARTUPINFOW / PROCESS_INFORMATION before `cb` is set.
        let (mut si, mut pi): (STARTUPINFOW, PROCESS_INFORMATION) =
            unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
        si.cb = size_of::<STARTUPINFOW>() as u32;
        // SAFETY: the buffers outlive the call; `cmd` is mutable as CreateProcessW requires.
        let ok = unsafe {
            CreateProcessW(
                app.as_ptr(),
                cmd.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_NO_WINDOW,
                std::ptr::null(),
                dir.as_ptr(),
                &si,
                &mut pi,
            )
        };
        if ok == 0 {
            return Err(format!(
                "could not start {}: {}",
                exe.display(),
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: `pi` holds the handles CreateProcessW just returned. CREATE_PROCESS gave full access.
        unsafe { CloseHandle(pi.hThread) };
        Ok(Child {
            pid: pi.dwProcessId,
            proc: Proc(pi.hProcess),
        })
    }

    /// The exit code once the process has ended.
    pub fn exited(&self) -> Option<u32> {
        self.proc.exited()
    }

    /// Writes down which process this is: its number and when it was born.
    pub fn save(&self, record: &Path) {
        if let (Some(dir), Some(born)) = (record.parent(), self.proc.created()) {
            let _ = std::fs::create_dir(dir);
            let _ = std::fs::write(record, format!("{} {born}", self.pid));
        }
    }

    /// The process of `record` if it still runs. Windows reuses numbers, so the birth must match.
    pub fn recall(record: &Path) -> Option<Child> {
        let text = std::fs::read_to_string(record).ok()?;
        let (pid, born) = text.split_once(' ')?;
        let pid = pid.parse().ok()?;
        let proc = Proc::open(pid)?;
        (proc.created() == born.parse().ok() && proc.exited().is_none())
            .then_some(Child { pid, proc })
    }
}

/// Where the icon of `config` (a full path) writes down the server it started. By path and not by
/// `id`: two projects on the same port share the default `id`, but never the server.
pub fn record(config: &Path) -> PathBuf {
    let path = config.display().to_string().to_ascii_lowercase();
    // FNV-1a.
    let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    let base = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    base.join("trayserve").join(format!("{hash:016x}.server"))
}

/// One process of the snapshot, for `descendants`.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub pid: u32,
    pub parent: u32,
    pub created: Option<u64>,
}

/// The processes that really descend from `root`, in discovery order (the root excluded).
/// Windows never clears a parent PID when the parent dies, so a recycled PID can make an old,
/// unrelated process look like a child. A child only counts if it was created after its parent;
/// when either time is unknown it is left alone.
pub fn descendants(root: u32, all: &[Entry]) -> Vec<u32> {
    let mut found = vec![root];
    let mut i = 0;
    while i < found.len() {
        let parent = all.iter().find(|e| e.pid == found[i]);
        if let Some(par) = parent.and_then(|e| e.created.map(|c| (e.pid, c))) {
            let kids: Vec<u32> = all
                .iter()
                .filter(|e| {
                    e.parent == par.0
                        && e.pid != par.0
                        && !found.contains(&e.pid)
                        && e.created.is_some_and(|c| c > par.1)
                })
                .map(|e| e.pid)
                .collect();
            found.extend(kids);
        }
        i += 1;
    }
    found.remove(0);
    found
}

fn snapshot() -> Vec<Entry> {
    let mut raw: Vec<(u32, u32)> = Vec::new();
    // SAFETY: standard ToolHelp walk; `entry.dwSize` is set before the first call.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap != INVALID_HANDLE_VALUE {
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snap, &mut e) != 0;
            while more {
                raw.push((e.th32ProcessID, e.th32ParentProcessID));
                more = Process32NextW(snap, &mut e) != 0;
            }
            CloseHandle(snap);
        }
    }
    raw.into_iter()
        .map(|(pid, parent)| Entry {
            pid,
            parent,
            created: Proc::open(pid).and_then(|p| p.created()),
        })
        .collect()
}

/// Ends `root` (a handle the caller already has) and its real descendants, deepest first.
/// Each descendant is opened once and its creation time must still match the snapshot.
pub fn kill_tree(root: &Proc, pid: u32) {
    let mut all = snapshot();
    // The root's time comes from that handle, not from a second open by number.
    match all.iter_mut().find(|e| e.pid == pid) {
        Some(e) => e.created = root.created(),
        None => all.push(Entry {
            pid,
            parent: 0,
            created: root.created(),
        }),
    }
    for p in descendants(pid, &all).into_iter().rev() {
        let want = all.iter().find(|e| e.pid == p).and_then(|e| e.created);
        if let Some(h) = Proc::open(p)
            && h.created() == want
        {
            h.terminate();
        }
    }
    root.terminate();
}

/// Processes listening on a TCP port (IPv4 and IPv6), from the IP Helper table.
pub fn listeners(port: u16) -> Vec<u32> {
    let mut pids = Vec::new();
    for (family, row, addr_len) in [(AF_INET as u32, 24usize, 4usize), (AF_INET6 as u32, 56, 16)] {
        let mut size = 0u32;
        let mut buf: Vec<u8> = Vec::new();
        for _ in 0..4 {
            // SAFETY: `buf` is `size` bytes long (or null with size 0 on the first call).
            let r = unsafe {
                GetExtendedTcpTable(
                    if buf.is_empty() {
                        std::ptr::null_mut()
                    } else {
                        buf.as_mut_ptr().cast()
                    },
                    &mut size,
                    0,
                    family,
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            if r == 0 {
                break;
            }
            if r != ERROR_INSUFFICIENT_BUFFER {
                size = 0;
                break;
            }
            buf = vec![0u8; size as usize + 512];
        }
        if size == 0 || buf.len() < 4 {
            continue;
        }
        let rows = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
        for n in 0..rows {
            let at = 4 + n * row;
            let Some(r) = buf.get(at..at + row) else {
                break;
            };
            // v4 row: state, addr, port, remote addr, remote port, pid. v6 row: addr, scope, port, remote, state, pid.
            let (p_at, pid_at) = if addr_len == 4 { (8, 20) } else { (20, 52) };
            if u16::from_be_bytes([r[p_at], r[p_at + 1]]) == port {
                let pid =
                    u32::from_le_bytes([r[pid_at], r[pid_at + 1], r[pid_at + 2], r[pid_at + 3]]);
                if !pids.contains(&pid) {
                    pids.push(pid);
                }
            }
        }
    }
    pids
}

#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    Killed(u32),
    /// Nothing was running (or nothing is listening on the port).
    Nothing,
    /// Something is there but this icon did not start it, or it would not end.
    Refused(String),
}

/// Why `port` is not ours to touch, if something listens on it.
pub fn taken(port: u16) -> Option<String> {
    let pid = *listeners(port).first()?;
    Some(format!(
        "Port {port} is used by process {pid}, which this icon did not start. Nothing was touched."
    ))
}

/// Stops the server this icon started, with the processes it created, and forgets it. Whatever
/// else is on the port stays untouched.
pub fn stop(child: &mut Option<Child>, record: &Path, port: u16) -> Stop {
    if let Some(c) = child
        && c.exited().is_none()
    {
        kill_tree(&c.proc, c.pid);
        for _ in 0..50 {
            if c.exited().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let pid = c.pid;
        if c.exited().is_none() {
            return Stop::Refused(format!("Could not stop process {pid}."));
        }
        *child = None;
        let _ = std::fs::remove_file(record);
        return Stop::Killed(pid);
    }
    taken(port).map_or(Stop::Nothing, Stop::Refused)
}

/// The program file name of `pid`, such as `node.exe`.
fn image_name(pid: u32) -> Option<String> {
    // SAFETY: query-only handle, closed right after; `buf` is as long as announced.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let path = PathBuf::from(from_wide(&buf[..len as usize]));
        path.file_name()?.to_str().map(String::from)
    }
}

/// A process this icon did not start that listens on `port`: its PID and program name. PIDs 0
/// and 4 are Windows itself (`http.sys` servers show as 4) and never offered.
pub fn foreign(port: u16) -> Option<(u32, String)> {
    let pid = *listeners(port).iter().find(|p| **p > 4)?;
    Some((pid, image_name(pid).unwrap_or_else(|| "process".into())))
}

/// Ends `pid` and the processes it created, only if it still listens on `port`: between the menu
/// and the click its number may have gone to another process.
pub fn kill_listener(port: u16, pid: u32) -> Result<(), String> {
    let gone = || format!("Process {pid} no longer listens on port {port}.");
    if !listeners(port).contains(&pid) {
        return Err(gone());
    }
    let cannot = format!("Could not close process {pid}.");
    let p = Proc::open(pid).ok_or_else(|| cannot.clone())?;
    if !listeners(port).contains(&pid) {
        return Err(gone());
    }
    kill_tree(&p, pid);
    for _ in 0..50 {
        if p.exited().is_some() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(cannot)
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Adds the per-user "start with Windows" entry `trayserve:<id>`. Its `--startup` makes a project
/// that is gone (deleted, or on a disconnected drive) silent.
pub fn autostart_on(id: &str, exe: &Path, config: &Path) -> Result<(), String> {
    autostart_off(None, config)?;
    let (key, name) = (wide(RUN_KEY), wide(&format!("trayserve:{id}")));
    let cmd = wide(&startup_cmd(exe, config));
    // SAFETY: NUL terminated strings; the size counts bytes including the final NUL.
    registry(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            cmd.as_ptr().cast(),
            (cmd.len() * 2) as u32,
        )
    })
}

/// Removes the entry of `id`, if known, and any trayserve entry that opens `config`: the file may
/// be gone or broken, and then nobody can tell its id.
pub fn autostart_off(id: Option<&str>, config: &Path) -> Result<(), String> {
    let key = wide(RUN_KEY);
    let mut names: Vec<String> = id.iter().map(|id| format!("trayserve:{id}")).collect();
    names.extend(entries(config).into_iter().map(|(name, _)| name));
    for name in names {
        // SAFETY: NUL terminated strings.
        let r =
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), wide(&name).as_ptr()) };
        // Removing what is not there is fine.
        if r != ERROR_FILE_NOT_FOUND {
            registry(r)?;
        }
    }
    Ok(())
}

/// Whether `config` has a start-with-Windows entry.
pub fn autostart_is_on(config: &Path) -> bool {
    !entries(config).is_empty()
}

/// Points the entry of `config`, if there is one, at `exe` and `id`. After an update the entry
/// still names the old version's folder: the icon fixes it when it opens.
pub fn autostart_refresh(id: &str, exe: &Path, config: &Path) -> Result<(), String> {
    let want = (format!("trayserve:{id}"), startup_cmd(exe, config));
    match entries(config).as_slice() {
        [] => Ok(()),
        [(name, cmd)]
            if name.eq_ignore_ascii_case(&want.0) && cmd.eq_ignore_ascii_case(&want.1) =>
        {
            Ok(())
        }
        _ => autostart_on(id, exe, config),
    }
}

fn startup_cmd(exe: &Path, config: &Path) -> String {
    quote_args(&[
        exe.display().to_string(),
        "--startup".into(),
        config.display().to_string(),
    ])
}

/// The trayserve entries (name, command) that open `config`.
fn entries(config: &Path) -> Vec<(String, String)> {
    let key = wide(RUN_KEY);
    let ours = format!(" {}", quote_args(&[config.display().to_string()])).to_ascii_lowercase();
    let mut found = Vec::new();
    // SAFETY: the buffers are as long as announced and the key is closed at the end.
    unsafe {
        let mut run = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_READ, &mut run) == 0 {
            let (mut name, mut data) = ([0u16; 512], [0u16; 4096]);
            for i in 0.. {
                let mut name_len = name.len() as u32;
                let mut bytes = size_of_val(&data) as u32;
                let r = RegEnumValueW(
                    run,
                    i,
                    name.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    data.as_mut_ptr().cast(),
                    &mut bytes,
                );
                // An entry too long for the buffers is not ours.
                if r == ERROR_MORE_DATA {
                    continue;
                }
                if r != 0 {
                    break;
                }
                let name = from_wide(&name[..name_len as usize]);
                let cmd = from_wide(&data[..bytes as usize / 2]);
                let cmd = cmd.trim_end_matches('\0');
                if name.starts_with("trayserve:") && cmd.to_ascii_lowercase().ends_with(&ours) {
                    found.push((name, cmd.to_string()));
                }
            }
            RegCloseKey(run);
        }
    }
    found
}

fn registry(r: u32) -> Result<(), String> {
    if r == 0 {
        Ok(())
    } else {
        Err(format!("registry error {r}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(pid: u32, parent: u32, created: Option<u64>) -> Entry {
        Entry {
            pid,
            parent,
            created,
        }
    }

    #[test]
    fn a_recycled_parent_pid_does_not_make_a_stranger_a_child() {
        // Server 100 (created at 50). 200 is its real child, 300 its grandchild.
        // 900 claims parent 100 but is older than 100: it belonged to a dead process that had the
        // same PID. 901 has no readable time. 902 is the grandchild of a stranger.
        let all = [
            e(100, 1, Some(50)),
            e(200, 100, Some(60)),
            e(300, 200, Some(70)),
            e(900, 100, Some(10)),
            e(901, 100, None),
            e(902, 900, Some(80)),
            e(500, 400, Some(1)),
        ];
        assert_eq!(descendants(100, &all), [200, 300]);
        // Unknown time for the root: nothing below it is touched.
        let all = [e(100, 1, None), e(200, 100, Some(60))];
        assert!(descendants(100, &all).is_empty());
        // A parent loop cannot hang it.
        let all = [e(1, 2, Some(1)), e(2, 1, Some(2))];
        assert_eq!(descendants(1, &all), [2]);
    }
}
