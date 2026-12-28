//! An opt-in list of local config paths. Read their current ports, even for stopped projects.
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Projects {
    // Keep the list locked through the last check and rename, across tray processes.
    _list: Option<File>,
    entries: Vec<(u16, String)>,
}

pub fn path() -> PathBuf {
    crate::proc::data_dir().join("projects.txt")
}

impl Projects {
    pub fn load(except: Option<&Path>) -> Result<Self, String> {
        Self::open(except, false)
    }

    pub(super) fn for_edit(current: &Path) -> Result<Self, String> {
        Self::open(Some(current), true)
    }

    fn open(except: Option<&Path>, editing: bool) -> Result<Self, String> {
        let list = path();
        Self::read(&list, except, editing).map_err(|e| format!("{}: {e}", list.display()))
    }

    fn read(list: &Path, except: Option<&Path>, editing: bool) -> Result<Self, String> {
        let mut file = match File::open(list) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.to_string()),
        };
        if editing {
            file.try_lock()
        } else {
            file.try_lock_shared()
        }
        .map_err(|e| format!("cannot lock the project list: {e}. Try again."))?;
        let mut text = String::new();
        file.read_to_string(&mut text).map_err(|e| e.to_string())?;
        let mut entries = Vec::new();
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let n = i + 1;
            let path = Path::new(line);
            if !path.is_absolute() {
                return Err(format!("line {n}: use an absolute path to tray.toml"));
            }
            super::local("project", (line.to_owned(), n))?;
            let real = path
                .canonicalize()
                .map_err(|e| format!("line {n}: {line}: {e}"))?;
            if Some(real.as_path()) == except {
                continue;
            }
            let cfg = super::load(path).map_err(|e| format!("line {n}: {line}: {e}"))?;
            for server in &cfg.servers {
                let name = match server.key() {
                    None => cfg.name.clone(),
                    Some(key) => format!("{} [{key}]", cfg.name),
                };
                for port in server.ports() {
                    entries.push((port, name.clone()));
                }
            }
        }
        entries.sort_unstable();
        Ok(Self {
            _list: Some(file),
            entries,
        })
    }

    pub fn available(&self, port: u16) -> Result<(), String> {
        if let Some((_, owner)) = self.entries.iter().find(|(p, _)| *p == port) {
            return Err(format!(
                "Port {port} belongs to {owner} in projects.txt. Choose another port."
            ));
        }
        Ok(())
    }

    pub fn listing(&self) -> Result<String, String> {
        let mut out = format!("Projects: {}", path().display());
        let mut previous = None;
        for (port, owner) in &self.entries {
            if let Some((p, other)) = previous
                && p == port
            {
                return Err(format!(
                    "Port {port} belongs to both {other} and {owner}. Check projects.txt."
                ));
            }
            out.push_str(&format!("\n{port}  {owner}"));
            previous = Some((port, owner));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn stopped_projects_keep_their_current_ports() {
        let dir = std::env::temp_dir().join(format!("trayserve-list-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let other = dir.join("offline server.toml");
        let list = dir.join("projects.txt");
        fs::write(&list, format!("# Local projects\n{}\n", other.display())).unwrap();
        for (reserved, free) in [(8001, 8002), (8002, 8001)] {
            fs::write(
                &other,
                format!("name='Studio'\nicon='i'\n[api]\nurl='http://localhost:{reserved}'\n"),
            )
            .unwrap();
            let projects = Projects::read(&list, None, true).unwrap();
            assert!(
                projects
                    .available(reserved)
                    .unwrap_err()
                    .contains("Studio [api]")
            );
            assert!(projects.available(free).is_ok());
        }
        let current = other.canonicalize().unwrap();
        assert!(
            Projects::read(&list, Some(&current), true)
                .unwrap()
                .available(8002)
                .is_ok()
        );
        fs::remove_file(other).unwrap();
        assert!(Projects::read(&list, None, true).is_err());
        fs::remove_file(list).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
