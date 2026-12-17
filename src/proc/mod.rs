//! Starting and stopping the server, and the "start with the system" entry.
//!
//! Stop only ends what this icon started. The icon remembers it in a small file, so that closing
//! and opening the icon again does not lose it. Another process on the port is only closed by
//! `kill_listener`, which the menu offers by name and after a confirmation.
//!
//! Each system gives the same functions: `Proc`, `spawn`, `snapshot`, `listeners`, `image_name`,
//! `resolve_exe`, `data_dir`, `claim`, `running` and the `autostart_*` entry.

use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

fn make_dir(dir: &Path) {
    // `create_dir` is smaller in the Windows exe, and its folder always exists there.
    let _ = if cfg!(windows) {
        std::fs::create_dir(dir)
    } else {
        std::fs::create_dir_all(dir)
    };
}

/// The server this icon started, now or before it was last closed.
pub struct Child {
    pub pid: u32,
    proc: Proc,
}

impl Child {
    pub fn spawn(start: &[String], cwd: &Path) -> Result<Child, String> {
        let (pid, proc) = spawn(start, cwd)?;
        Ok(Child { pid, proc })
    }

    /// The exit code once the process has ended.
    pub fn exited(&self) -> Option<u32> {
        self.proc.exited()
    }

    /// Writes down which process this is: its number and when it was born.
    pub fn save(&self, record: &Path) {
        if let (Some(dir), Some(born)) = (record.parent(), self.proc.created()) {
            make_dir(dir);
            let _ = std::fs::write(record, format!("{} {born}", self.pid));
        }
    }

    /// The process of `record` if it still runs. Systems reuse numbers, so the birth must match.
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
    data_dir().join(format!("{}.server", path_hash(config)))
}

/// A short name for the path of `config`: FNV-1a of its lowercase text.
pub fn path_hash(config: &Path) -> String {
    let path = config.display().to_string().to_ascii_lowercase();
    let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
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

/// Ends `root` (a handle the caller already has) and its real descendants, deepest first.
/// Each descendant is opened once and its creation time must still match the snapshot. On Windows
/// the end is immediate; elsewhere each one is asked to quit first, and forced after 2 seconds.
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
    let tree: Vec<Proc> = descendants(pid, &all)
        .into_iter()
        .rev()
        .filter_map(|p| {
            let want = all.iter().find(|e| e.pid == p).and_then(|e| e.created);
            Proc::open(p).filter(|h| h.created() == want)
        })
        .collect();
    for h in tree.iter().chain([root]) {
        h.end(false);
    }
    if cfg!(windows) {
        return;
    }
    for _ in 0..20 {
        if tree.iter().chain([root]).all(|h| h.exited().is_some()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    for h in tree.iter().chain([root]) {
        h.end(true);
    }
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

/// A process this icon did not start that listens on `port`: its PID and program name. PIDs 0
/// to 4 are the system (Windows `http.sys` servers show as 4) and never offered.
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
