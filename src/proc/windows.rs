//! Processes, ports, the single copy per id and the "start with Windows" entry, on Windows.

use super::Entry;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA, FILETIME,
    HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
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
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateMutexW, CreateProcessW, GetExitCodeProcess, GetProcessTimes,
    OpenMutexW, OpenProcess, PROCESS_INFORMATION, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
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

/// The same for a `.cmd` or `.bat`, which runs through `cmd.exe`. There `&`, `|`, `<`, `>`, `^`
/// and parentheses are commands unless quoted, and `%` expands even inside quotes: it is written as
/// `%%cd:~,%`, which cmd turns back into `%`. Quotes and line breaks cannot pass at all.
pub fn quote_batch(args: &[String]) -> Result<String, String> {
    let mut out = String::new();
    for (i, a) in args.iter().enumerate() {
        if a.contains(['"', '\r', '\n', '\0']) {
            return Err(format!(
                "start: {a} cannot be passed to a .cmd or .bat: it has quotes or a line break"
            ));
        }
        if i > 0 {
            out.push(' ');
        }
        if !a.is_empty()
            && !a.contains([
                ' ', '\t', '&', '|', '<', '>', '^', '(', ')', '%', '!', ',', ';', '=',
            ])
        {
            out.push_str(a);
            continue;
        }
        out.push('"');
        out.push_str(&a.replace('%', "%%cd:~,%"));
        // The script hands it on to a program, where a final `\` would eat the closing quote.
        let slashes = a.len() - a.trim_end_matches('\\').len();
        out.extend(std::iter::repeat_n('\\', slashes));
        out.push('"');
    }
    Ok(out)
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

const ACCESS: u32 = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE;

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

    /// The exit code once the process is really gone. While it is still ending, Windows already
    /// gives a code, but its files and its port may not be free yet.
    pub fn exited(&self) -> Option<u32> {
        // SAFETY: `self.0` is a valid handle with PROCESS_SYNCHRONIZE; 0 ms: it does not wait.
        if unsafe { WaitForSingleObject(self.0, 0) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0u32;
        // SAFETY: `self.0` is a valid handle.
        let ok = unsafe { GetExitCodeProcess(self.0, &mut code) };
        (ok != 0).then_some(code)
    }

    /// Ends the process at once. `force` changes nothing: Windows has no polite request.
    pub fn end(&self, _force: bool) {
        // SAFETY: `self.0` is a valid handle with PROCESS_TERMINATE.
        unsafe { TerminateProcess(self.0, 1) };
    }
}

/// Starts `start` hidden, in `cwd`. A `.cmd` (like `npm.cmd`) runs through `cmd.exe`.
pub fn spawn(start: &[String], cwd: &Path) -> Result<(u32, Proc), String> {
    let exe = resolve_exe(cwd, &start[0]);
    if !exe.is_file() {
        return Err(format!("not found: {}", exe.display()));
    }
    let mut args = start.to_vec();
    args[0] = exe.display().to_string();
    let (app, line) = if exe
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
    {
        // With /s, cmd drops the outer quotes and keeps the rest of the line as it is.
        let line = format!("cmd.exe /d /s /c \"{}\"", quote_batch(&args)?);
        (resolve_exe(cwd, "cmd"), line)
    } else {
        (exe.clone(), quote_args(&args))
    };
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
    Ok((pi.dwProcessId, Proc(pi.hProcess)))
}

/// The local date and time, to the second.
pub fn now() -> String {
    // SAFETY: fills the struct it is given.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

/// Where trayserve keeps its records: `%LOCALAPPDATA%\trayserve`.
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    base.join("trayserve")
}

fn mutex_name(id: &str) -> Vec<u16> {
    wide(&format!("Local\\trayserve-{id}"))
}

/// Makes this process the only icon of `id`, for as long as it runs. False if one already runs.
pub fn claim(id: &str) -> Result<bool, String> {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    // SAFETY: NUL terminated name; the handle stays open until the process ends.
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, mutex_name(id).as_ptr());
        let e = GetLastError();
        if h.is_null() {
            return Err(format!("could not check for another icon (error {e})"));
        }
        Ok(e != ERROR_ALREADY_EXISTS)
    }
}

/// Whether an icon of `id` runs now.
pub fn running(id: &str) -> bool {
    // SAFETY: NUL terminated name; the handle goes away with the process. 0x100000 is SYNCHRONIZE.
    !unsafe { OpenMutexW(0x10_0000, 0, mutex_name(id).as_ptr()) }.is_null()
}

pub fn snapshot() -> Vec<Entry> {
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

/// The program file name of `pid`, such as `node.exe`.
pub fn image_name(pid: u32) -> Option<String> {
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

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Adds the per-user "start with Windows" entry `trayserve:<id>`. Its `--startup` makes a project
/// that is gone (deleted, or on a disconnected drive) silent.
pub fn autostart_on(id: &str, exe: &Path, config: &Path) -> Result<(), String> {
    autostart_off(config)?;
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

/// Removes every trayserve entry that opens `config`, found by its path: the file may be gone or
/// broken, and an entry with the same `id` may belong to another project.
pub fn autostart_off(config: &Path) -> Result<(), String> {
    let key = wide(RUN_KEY);
    for (name, _) in entries(config) {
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
