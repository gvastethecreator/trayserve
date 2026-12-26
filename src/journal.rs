//! What the icon did and who asked, one line each, in `trayserve.log` next to its records. All
//! icons share the file. It never holds commands, arguments or addresses: they may carry keys.
//! A line that cannot be written is lost, and nothing else happens.
//!
//! An icon that is killed cannot say so. While it runs it keeps a small mark with the last time it
//! was alive; a mark still there at the next opening means it ended without notice.

use crate::proc::{self, Child};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Past this size the file becomes `trayserve.old.log`, replacing the one before.
const MAX: u64 = 64 * 1024;
/// How often a running icon rewrites its mark.
const BEAT: Duration = Duration::from_secs(300);

struct Icon {
    /// `None` once it said goodbye.
    mark: Option<PathBuf>,
    /// The PID and creation time of this process, as the mark starts.
    me: String,
    beat: Instant,
    closing: Option<&'static str>,
}

static ICON: Mutex<Option<Icon>> = Mutex::new(None);
/// Apart from `ICON`: a line, the panic hook's too, never waits for a lock.
static ID: OnceLock<String> = OnceLock::new();

/// One line for the icon of `id`.
pub fn note(id: &str, text: &str) {
    let dir = proc::data_dir();
    proc::make_dir(&dir);
    let file = dir.join("trayserve.log");
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > MAX) {
        let _ = std::fs::rename(&file, dir.join("trayserve.old.log"));
    }
    let line = format!("{} pid {} [{id}] {text}", proc::now(), std::process::id());
    let line = line.replace(char::is_control, " ") + "\n";
    // One write at the end of the file: lines of two icons do not mix.
    let out = std::fs::File::options()
        .append(true)
        .create(true)
        .open(file);
    let _ = out.and_then(|mut f| f.write_all(line.as_bytes()));
}

fn mark(path: &Path, me: &str) {
    let _ = std::fs::write(path, format!("{me} {}", proc::now()));
}

/// Call once this process is the icon of `config`: says how the last one ended, if it could not,
/// then `text`.
pub fn open(config: &Path, id: &str, text: &str) {
    let path = proc::data_dir().join(format!("{}.alive", proc::path_hash(config)));
    let born = proc::Proc::open(std::process::id()).and_then(|p| p.created());
    let me = format!("{} {}", std::process::id(), born.unwrap_or(0));
    if let Ok(old) = std::fs::read_to_string(&path)
        // An icon of this file that still runs, under an `id` it no longer has, did not end.
        && Child::recall(&path).is_none()
    {
        let mut old = old.splitn(3, ' ');
        let (pid, last) = (old.next().unwrap_or("?"), old.nth(1).unwrap_or("unknown"));
        let why = "killed, crashed, or Windows stopped without asking; which one is unknown";
        note(
            id,
            &format!(
                "the icon before (pid {pid}) ended without notice: {why}. Last sign of life {last}, marked every 5 minutes"
            ),
        );
    }
    let _ = ID.set(id.into());
    note(id, text);
    mark(&path, &me);
    *ICON.lock().unwrap() = Some(Icon {
        mark: Some(path),
        me,
        beat: Instant::now(),
        closing: None,
    });
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        if let Some(at) = p.location() {
            log(&format!("crashed at {}:{}", at.file(), at.line()));
        }
        before(p);
    }));
}

/// One line for this icon. Nothing before `open`.
pub fn log(text: &str) {
    if let Some(id) = ID.get() {
        note(id, text);
    }
}

/// Rewrites the mark, every 5 minutes at most.
pub fn beat() {
    if let Some(i) = ICON.lock().unwrap().as_mut()
        && i.beat.elapsed() >= BEAT
        && let Some(path) = &i.mark
    {
        i.beat = Instant::now();
        mark(path, &i.me);
    }
}

/// Who is about to close the icon, for `closed`.
pub fn closing(why: &'static str) {
    if let Some(i) = ICON.lock().unwrap().as_mut() {
        i.closing = Some(why);
    }
}

/// The icon ends and can still say so. Only the first call counts.
pub fn closed() {
    let mut icon = ICON.lock().unwrap();
    let Some(i) = icon.as_mut() else { return };
    if let Some(path) = i.mark.take() {
        let why = i.closing.unwrap_or("who asked is unknown");
        log(&format!("icon closed: {why}"));
        let _ = std::fs::remove_file(path);
    }
}
