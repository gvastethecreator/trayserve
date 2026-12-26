//! Processes, ports, the single copy per id and the start-at-login entry, on macOS and Linux.
//!
//! There are no process handles here: a process is its number plus its start time, and every
//! signal is sent only after checking that the time still matches.

use super::Entry;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

struct Info {
    parent: u32,
    start: u64,
    zombie: bool,
}

#[cfg(target_os = "linux")]
fn info(pid: u32) -> Option<Info> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name in parentheses may hold spaces: the fields start after the last `)`.
    let f: Vec<&str> = stat
        .get(stat.rfind(')')? + 1..)?
        .split_whitespace()
        .collect();
    Some(Info {
        zombie: matches!(f.first(), Some(&"Z" | &"X")),
        parent: f.get(1)?.parse().ok()?,
        start: f.get(19)?.parse().ok()?,
    })
}

#[cfg(target_os = "macos")]
fn info(pid: u32) -> Option<Info> {
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: all-zero is a valid proc_bsdinfo, and the size passed is its own.
    let mut i: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let n = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            (&raw mut i).cast(),
            size,
        )
    };
    (n == size).then(|| Info {
        parent: i.pbi_ppid,
        start: i.pbi_start_tvsec * 1_000_000 + i.pbi_start_tvusec,
        zombie: i.pbi_status == libc::SZOMB,
    })
}

/// A process by number and start time. One this icon started also keeps its `Child`, to read
/// its exit code and not leave a zombie behind.
pub struct Proc {
    pid: u32,
    born: Option<u64>,
    own: Option<Mutex<std::process::Child>>,
}

impl Proc {
    pub fn open(pid: u32) -> Option<Proc> {
        let i = info(pid).filter(|i| !i.zombie)?;
        Some(Proc {
            pid,
            born: Some(i.start),
            own: None,
        })
    }

    pub fn created(&self) -> Option<u64> {
        self.born
    }

    /// The exit code once the process has ended. For one this icon did not start the code is
    /// unknown and reads 0.
    pub fn exited(&self) -> Option<u32> {
        if let Some(own) = &self.own {
            return match own.lock().unwrap().try_wait() {
                Ok(None) => None,
                Ok(Some(s)) => Some(s.code().map_or(1, |c| c as u32)),
                Err(_) => Some(1),
            };
        }
        match info(self.pid) {
            Some(i) if Some(i.start) == self.born && !i.zombie => None,
            _ => Some(0),
        }
    }

    /// Asks the process to quit (SIGTERM), or ends it (SIGKILL) with `force`.
    pub fn end(&self, force: bool) {
        if self.exited().is_none() {
            let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
            // SAFETY: plain syscall; the start time was checked just above.
            unsafe { libc::kill(self.pid as libc::pid_t, sig) };
        }
    }
}

fn executable(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// `start[0]` as a full path: used as is when absolute, joined to `cwd` when it has folders,
/// searched in PATH when it is a bare name.
pub fn resolve_exe(cwd: &Path, program: &str) -> PathBuf {
    let p = Path::new(program);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    if program.contains('/') {
        return cwd.join(p);
    }
    std::env::var_os("PATH")
        .and_then(|path| {
            std::env::split_paths(&path)
                .map(|d| d.join(program))
                .find(|f| executable(f))
        })
        .unwrap_or_else(|| cwd.join(p))
}

/// Starts `start` in `cwd`, without input or output, in its own process group: closing the
/// terminal or the icon does not end it.
pub fn spawn(start: &[String], cwd: &Path) -> Result<(u32, Proc), String> {
    let exe = resolve_exe(cwd, &start[0]);
    if !exe.is_file() {
        return Err(format!("not found: {}", exe.display()));
    }
    let child = Command::new(&exe)
        .args(&start[1..])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", exe.display()))?;
    let pid = child.id();
    Ok((
        pid,
        Proc {
            pid,
            born: info(pid).map(|i| i.start),
            own: Some(Mutex::new(child)),
        },
    ))
}

#[cfg(target_os = "linux")]
fn pids() -> Vec<u32> {
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .collect()
}

#[cfg(target_os = "macos")]
fn pids() -> Vec<u32> {
    // SAFETY: a null buffer asks for the count; the second call fills at most `buf.len()` numbers.
    unsafe {
        let n = libc::proc_listallpids(std::ptr::null_mut(), 0);
        if n <= 0 {
            return Vec::new();
        }
        let mut buf = vec![0 as libc::pid_t; n as usize + 64];
        let bytes = (buf.len() * size_of::<libc::pid_t>()) as libc::c_int;
        let n = libc::proc_listallpids(buf.as_mut_ptr().cast(), bytes);
        buf.truncate(n.max(0) as usize);
        buf.into_iter()
            .filter(|p| *p > 0)
            .map(|p| p as u32)
            .collect()
    }
}

pub fn snapshot() -> Vec<Entry> {
    pids()
        .into_iter()
        .filter_map(|pid| {
            let i = info(pid)?;
            Some(Entry {
                pid,
                parent: i.parent,
                created: Some(i.start),
            })
        })
        .collect()
}

/// Processes listening on a TCP port: the sockets in LISTEN state from `/proc/net`, then the
/// processes that hold them. Only the user's own processes can be seen, which is enough.
#[cfg(target_os = "linux")]
pub fn listeners(port: u16) -> Vec<u32> {
    let mut sockets = Vec::new();
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let text = std::fs::read_to_string(table).unwrap_or_default();
        for line in text.lines().skip(1) {
            let c: Vec<&str> = line.split_whitespace().collect();
            let local = c.get(1).and_then(|a| a.rsplit_once(':'));
            if c.get(3) == Some(&"0A")
                && local.is_some_and(|(_, p)| u16::from_str_radix(p, 16) == Ok(port))
                && let Some(inode) = c.get(9)
            {
                sockets.push(format!("socket:[{inode}]"));
            }
        }
    }
    let mut out = Vec::new();
    if sockets.is_empty() {
        return out;
    }
    for pid in pids() {
        let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
            continue;
        };
        let holds = fds.flatten().any(|fd| {
            std::fs::read_link(fd.path())
                .is_ok_and(|l| l.to_str().is_some_and(|l| sockets.iter().any(|s| s == l)))
        });
        if holds && !out.contains(&pid) {
            out.push(pid);
        }
    }
    out
}

/// Processes listening on a TCP port, as `lsof` (part of macOS) sees them.
#[cfg(target_os = "macos")]
pub fn listeners(port: u16) -> Vec<u32> {
    let out = Command::new("/usr/sbin/lsof")
        .args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-Fp"])
        .stderr(Stdio::null())
        .output();
    let text = out.map(|o| o.stdout).unwrap_or_default();
    let mut pids = Vec::new();
    for pid in String::from_utf8_lossy(&text)
        .lines()
        .filter_map(|l| l.strip_prefix('p')?.parse().ok())
    {
        if !pids.contains(&pid) {
            pids.push(pid);
        }
    }
    pids
}

/// The program name of `pid`, such as `node`.
#[cfg(target_os = "linux")]
pub fn image_name(pid: u32) -> Option<String> {
    if let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe"))
        && let Some(name) = exe.file_name().and_then(|n| n.to_str())
    {
        return Some(name.into());
    }
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(comm.trim().to_string()).filter(|n| !n.is_empty())
}

#[cfg(target_os = "macos")]
pub fn image_name(pid: u32) -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: `buf` is as long as announced.
    let n = unsafe { libc::proc_name(pid as libc::c_int, buf.as_mut_ptr().cast(), 256) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
}

/// `$XDG_<name>` when it is an absolute path, else `~/<fallback>`.
#[cfg(target_os = "linux")]
fn xdg(name: &str, fallback: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(fallback))
}

/// The local date and time, to the second.
pub fn now() -> String {
    // SAFETY: `localtime_r` fills the struct it is given.
    let t = unsafe {
        let secs = libc::time(std::ptr::null_mut());
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut t);
        t
    };
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min,
        t.tm_sec
    )
}

/// Where trayserve keeps its records and the shared copy of the program.
#[cfg(target_os = "linux")]
pub fn data_dir() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("trayserve")
}

#[cfg(target_os = "macos")]
pub fn data_dir() -> PathBuf {
    home().join("Library/Application Support/trayserve")
}

/// The lock file of `id`, locked: `Err` when it cannot be opened at all.
fn lock(id: &str) -> std::io::Result<Option<std::fs::File>> {
    use std::os::fd::AsRawFd;
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(format!("{id}.lock")))?;
    // SAFETY: plain syscall on a descriptor that `f` owns.
    let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    Ok((r == 0).then_some(f))
}

/// Makes this process the only icon of `id`, for as long as it runs. False if one already runs.
pub fn claim(id: &str) -> Result<bool, String> {
    match lock(id) {
        Ok(Some(f)) => {
            // The lock lasts as long as the descriptor: until the process ends.
            std::mem::forget(f);
            Ok(true)
        }
        Ok(None) => Ok(false),
        Err(e) => Err(format!("could not check for another icon: {e}")),
    }
}

/// Whether an icon of `id` runs now.
pub fn running(id: &str) -> bool {
    matches!(lock(id), Ok(None))
}

/// The entry that shows the icon of `config` at login. Named after its path, like the record.
#[cfg(target_os = "linux")]
fn entry_file(config: &Path) -> PathBuf {
    let name = format!("trayserve-{}.desktop", super::path_hash(config));
    xdg("XDG_CONFIG_HOME", ".config")
        .join("autostart")
        .join(name)
}

#[cfg(target_os = "macos")]
fn entry_file(config: &Path) -> PathBuf {
    let name = format!("dev.trayserve.{}.plist", super::path_hash(config));
    home().join("Library/LaunchAgents").join(name)
}

/// The PATH of now goes into the entry: at login it is much shorter, and `npm` or `bun` would not
/// be found.
fn path_now() -> String {
    std::env::var("PATH").unwrap_or_else(|_| "/usr/local/bin:/usr/bin:/bin".into())
}

/// One argument of a desktop entry's `Exec`: quoted, then escaped again as a string value.
#[cfg(target_os = "linux")]
fn exec_arg(s: &str) -> String {
    let mut q = String::from("\"");
    for c in s.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            q.push('\\');
        }
        q.push(c);
    }
    q.push('"');
    q.replace('\\', "\\\\").replace('%', "%%")
}

#[cfg(target_os = "linux")]
fn entry_text(id: &str, exe: &Path, config: &Path) -> String {
    let exec = [
        "env".to_string(),
        format!("PATH={}", path_now()),
        exe.display().to_string(),
        "--startup".into(),
        config.display().to_string(),
    ]
    .iter()
    .map(|a| exec_arg(a))
    .collect::<Vec<_>>()
    .join(" ");
    format!(
        "[Desktop Entry]\nType=Application\nName=trayserve {id}\nComment=Tray icon of {}\nExec={exec}\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        config.display().to_string().replace(['\n', '\r'], " ")
    )
}

#[cfg(target_os = "macos")]
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(target_os = "macos")]
fn entry_text(_id: &str, exe: &Path, config: &Path) -> String {
    let label = format!("dev.trayserve.{}", super::path_hash(config));
    let (exe, config) = (
        xml(&exe.display().to_string()),
        xml(&config.display().to_string()),
    );
    let path = xml(&path_now());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{label}</string>
  <key>ProgramArguments</key>
  <array><string>{exe}</string><string>--startup</string><string>{config}</string></array>
  <key>EnvironmentVariables</key>
  <dict><key>PATH</key><string>{path}</string></dict>
  <key>RunAtLoad</key><true/>
  <key>ProcessType</key><string>Interactive</string>
  <key>LimitLoadToSessionType</key><string>Aqua</string>
</dict>
</plist>
"#
    )
}

/// Adds the entry that shows the icon of `config` at login. Its `--startup` makes a project that
/// is gone silent.
pub fn autostart_on(id: &str, exe: &Path, config: &Path) -> Result<(), String> {
    let file = entry_file(config);
    let fail = |e: std::io::Error| format!("{}: {e}", file.display());
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    std::fs::write(&file, entry_text(id, exe, config)).map_err(fail)
}

/// Removes the entry of `config`. It is found by path, so a gone or broken file is no problem.
pub fn autostart_off(config: &Path) -> Result<(), String> {
    let file = entry_file(config);
    match std::fs::remove_file(&file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("{}: {e}", file.display()))
        }
        _ => Ok(()),
    }
}

pub fn autostart_is_on(config: &Path) -> bool {
    entry_file(config).is_file()
}

/// Rewrites the entry of `config`, if there is one, when it names another program or PATH:
/// after an update it still names the old version's folder.
pub fn autostart_refresh(id: &str, exe: &Path, config: &Path) -> Result<(), String> {
    match std::fs::read_to_string(entry_file(config)) {
        Ok(text) if text != entry_text(id, exe, config) => autostart_on(id, exe, config),
        _ => Ok(()),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn exec_arguments_survive_both_escapes() {
        assert_eq!(super::exec_arg("a b"), r#""a b""#);
        assert_eq!(super::exec_arg(r#"a"$\%"#), r#""a\\"\\$\\\\%%""#);
    }
}
