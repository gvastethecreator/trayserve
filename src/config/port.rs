//! Change one server's port without reformatting the file or guessing how a script works.
use super::{Server, Url, header, parse, string};
use std::fs;
use std::io::Write;
use std::path::Path;

/// Match the input field, URLs and command arguments exactly, including pasted text.
pub fn number(text: &str) -> Result<u16, &'static str> {
    if text.len() <= 5
        && text.bytes().all(|b| b.is_ascii_digit())
        && let Ok(n @ 1..) = text.parse::<u16>()
    {
        return Ok(n);
    }
    Err("Enter a port from 1 to 65535 using digits only.")
}

/// Only offer the edit when all the places that use the port can be kept in step.
pub fn editable(s: &Server) -> bool {
    s.open_port == s.health.port
        && (s.start.is_empty() || s.port_arg.is_some_and(|(_, p)| p == s.open_port))
}

fn flags(start: &[String]) -> impl Iterator<Item = (usize, &str)> {
    start.iter().enumerate().skip(1).filter_map(|(i, flag)| {
        if flag == "--port" {
            Some((i + 1, start.get(i + 1).map_or("", String::as_str)))
        } else {
            flag.strip_prefix("--port=").map(|value| (i, value))
        }
    })
}

pub(super) fn argument(start: &[String]) -> Result<Option<(usize, u16)>, &'static str> {
    let mut single = None;
    for (count, (i, value)) in flags(start).enumerate() {
        let port = number(value)?;
        single = (count == 0).then_some((i, port));
    }
    Ok(single)
}

/// Keep the quoting, trailing comments and all other arguments intact.
fn replace(raw: &str, key: &str, index: Option<usize>, port: u16) -> Result<String, String> {
    let value = raw.split_once('=').unwrap().1.trim_start();
    let (begin, end, prefix) = if key == "start" {
        let mut rest = value[1..].trim_start();
        for _ in 0..index.ok_or("The start command needs an explicit --port.")? {
            rest = string(rest)?
                .1
                .trim_start()
                .strip_prefix(',')
                .ok_or("Invalid start")?
                .trim_start();
        }
        let end = raw.len() - string(rest)?.1.len() - 1;
        (
            raw.len() - rest.len()
                + 1
                + if rest[1..].starts_with("--port=") {
                    7
                } else {
                    0
                },
            end,
            "",
        )
    } else {
        let (url, _) = string(value)?;
        let host = Url::parse(&url)?.host;
        let begin = raw.len() - value.len() + 1 + "http://".len() + host.len();
        let mut end = begin;
        if let Some(digits) = raw[begin..].strip_prefix(':') {
            end += 1 + digits.bytes().take_while(u8::is_ascii_digit).count();
        }
        (begin, end, ":")
    };
    Ok(format!("{}{prefix}{port}{}", &raw[..begin], &raw[end..]))
}

fn edited(original: &str, dir: &Path, s: &Server, port: u16) -> Result<String, String> {
    let text = original.trim_start_matches('\u{feff}');
    let before = parse(text, dir)?;
    if !before.servers.contains(s) {
        return Err("The server changed. Open the menu again.".into());
    }
    if port == 0 || !editable(s) {
        return Err("Use a port from 1 to 65535 and an explicit --port in start.".into());
    }
    let index = s.port_arg.map(|(i, _)| i);
    let mut section = None;
    let mut out = String::with_capacity(original.len());
    for (i, raw) in text.split_inclusive('\n').enumerate() {
        let line = raw.trim();
        if line.starts_with('[') {
            section = Some(header(line, i + 1)?);
        }
        if section.as_deref() == s.key()
            && let Some((key, _)) = line.split_once('=')
            && matches!(key.trim(), "url" | "health" | "start")
        {
            out.push_str(&replace(raw, key.trim(), index, port)?);
        } else {
            out.push_str(raw);
        }
    }
    // Keep the single-instance and login key when it used to come from the URL.
    if parse(&out, dir)?.id != before.id {
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        out.insert_str(0, &format!("id = \"{}\"{eol}", before.id));
    }
    if original.starts_with('\u{feff}') {
        out.insert(0, '\u{feff}');
    }
    Ok(out)
}

/// Validate before writing, and expose only the complete file to the reload loop.
pub fn save(path: &Path, server: &Server, port: u16) -> Result<(), String> {
    let dir = path.parent().ok_or("Missing folder")?;
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    // Serialize tray edits through the list until the atomic replacement is complete.
    let projects = super::projects::Projects::for_edit(&path)?;
    projects.available(port)?;
    let original = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let updated = edited(&original, dir, server, port)?;
    if crate::proc::taken(port).is_some() {
        return Err(format!(
            "Port {port} is already in use. Choose another port."
        ));
    }
    // Catch ports reserved by the OS as well as listeners.
    let _check = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
        .map_err(|_| format!("Port {port} is unavailable. Choose another port."))?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let write = || -> std::io::Result<()> {
        file.set_permissions(fs::metadata(&path)?.permissions())?;
        file.write_all(updated.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if fs::read_to_string(&path)? != original {
            return Err(std::io::Error::other(
                "The file changed. Open the menu again.",
            ));
        }
        fs::rename(&tmp, &path)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_selected_port_changes() {
        let dir = Path::new("project/tray");
        let text = "icon='i.ico'\r\n[web]\r\nurl='http://localhost:4555/p:4555#x' # :4555\r\nhealth='http://127.0.0.1:4555/ok'\r\nstart=['vite', '--port', '4555', '4555']\r\n[api]\r\nurl='http://localhost:4556/'\r\nstart=['tool','--port=4556']\r\n";
        let c = parse(text, dir).unwrap();
        let web = &c.servers[0];
        let api = &c.servers[1];
        let result = edited(text, dir, web, 65432).unwrap();
        let next = parse(&result, dir).unwrap();
        assert_eq!(next.id, c.id);
        assert_eq!(next.servers[0].health.port, 65432);
        assert!(result.contains("localhost:65432/p:4555#x' # :4555\r\n"));
        assert_eq!(next.servers[0].start, ["vite", "--port", "65432", "4555"]);
        assert_eq!(&next.servers[1], api);
        assert!(edited(text, dir, api, 4555).is_err());
        assert!(edited(&result, dir, web, 4444).is_err());
        assert!(
            edited(text, dir, api, 4567)
                .unwrap()
                .contains("'--port=4567'")
        );
        let separate = text.replace("127.0.0.1:4555", "127.0.0.1:4599");
        let separate = parse(&separate, dir).unwrap();
        assert!(separate.servers[0].port_warning().is_none());
        assert!(!editable(&separate.servers[0]));
        let mismatch = text.replace("--port=4556", "--port=4567");
        let mismatch = parse(&mismatch, dir).unwrap();
        let warning = mismatch.servers[1].port_warning().unwrap();
        assert!(warning.contains("4556") && warning.contains("4567"));
        assert!(!editable(&mismatch.servers[1]));
        let fixed = text.replace("'--port', ", "");
        assert!(!editable(&parse(&fixed, dir).unwrap().servers[0]));
    }
}
