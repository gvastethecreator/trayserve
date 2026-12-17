//! `tray.toml`: a small subset of TOML read by hand (no parser dependency).
//! Plain `key = value` lines; values are "strings", 'literal strings', a one-line
//! list of strings, `true`/`false` or a whole number. `#` starts a comment.

use std::path::{Path, PathBuf};

/// A loopback `http://` address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Url {
    pub fn parse(s: &str) -> Result<Url, String> {
        // They would end up inside the request, or split the address in two for the browser.
        if s.contains(|c: char| c.is_whitespace() || c.is_control() || c == '"' || c == '\'') {
            return Err(
                "an address cannot have spaces, quotes or line breaks. Write them as %20, %22 or %27"
                    .into(),
            );
        }
        let rest = s
            .strip_prefix("http://")
            .ok_or_else(|| format!("{s} must start with http://"))?;
        let (auth, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let (host, port) = match auth.rsplit_once(':') {
            Some((h, p)) => (
                h,
                p.parse::<u16>()
                    .map_err(|_| format!("invalid port in {s}"))?,
            ),
            None => (auth, 80),
        };
        if host != "127.0.0.1" && !host.eq_ignore_ascii_case("localhost") {
            return Err(format!(
                "only 127.0.0.1 or localhost is accepted, not {host}"
            ));
        }
        Ok(Url {
            host: host.to_string(),
            port,
            path: path.to_string(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub id: String,
    pub name: String,
    pub url: String,
    pub health: Url,
    pub icon: PathBuf,
    pub interval: u64,
    pub cwd: PathBuf,
    pub start: Vec<String>,
    pub autostart: bool,
}

#[derive(Debug, PartialEq)]
enum Value {
    Str(String),
    List(Vec<String>),
    Bool(bool),
    Int(u64),
}

/// Looks for `tray.toml` next to the exe, then one folder up (`tray/.bin/` layout).
pub fn find(exe_dir: &Path) -> Option<PathBuf> {
    [
        exe_dir.join("tray.toml"),
        exe_dir.join("..").join("tray.toml"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

pub fn load(path: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    parse(text.trim_start_matches('\u{feff}'), &dir)
}

/// Just looking at a network path makes Windows sign in to that computer.
fn local(key: &str, (path, line): (String, usize)) -> Result<String, String> {
    if path.starts_with(['\\', '/']) && path[1..].starts_with(['\\', '/']) {
        return Err(format!(
            "line {line}: {key} cannot be a network path. Use a file or folder on this PC"
        ));
    }
    Ok(path)
}

/// The project folder: the config folder, or its parent when the folder is called `tray`.
fn project_dir(dir: &Path) -> PathBuf {
    match dir.file_name() {
        Some(n) if n.eq_ignore_ascii_case("tray") => dir.parent().unwrap_or(dir).to_path_buf(),
        _ => dir.to_path_buf(),
    }
}

const KEYS: &str = "url, icon, health, interval, name, id, start, cwd, autostart";

/// What the file says, with the line each key is on. Errors name the line and the way out.
struct Lines(Vec<(String, Value, usize)>);

impl Lines {
    fn take(&mut self, key: &str) -> Option<(Value, usize)> {
        let i = self.0.iter().position(|(k, ..)| k == key)?;
        let (_, value, line) = self.0.remove(i);
        Some((value, line))
    }

    fn text(&mut self, key: &str) -> Result<Option<(String, usize)>, String> {
        match self.take(key) {
            None => Ok(None),
            Some((Value::Str(s), n)) if !s.is_empty() => Ok(Some((s, n))),
            Some((_, n)) => Err(format!("line {n}: {key} must be a text in quotes")),
        }
    }
}

pub fn parse(text: &str, dir: &Path) -> Result<Config, String> {
    let mut map = Lines(Vec::new());
    for (n, raw) in text.lines().enumerate() {
        let (n, line) = (n + 1, raw.trim());
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, rest) = line
            .split_once('=')
            .ok_or_else(|| format!("line {n}: expected key = value"))?;
        let key = key.trim();
        if !KEYS.split(", ").any(|k| k == key) {
            return Err(format!("line {n}: unknown key {key}. Valid keys: {KEYS}"));
        }
        let value = value(rest.trim()).map_err(|m| format!("line {n}: {m}"))?;
        if map.0.iter().any(|(k, ..)| k == key) {
            return Err(format!("line {n}: {key} is already set above"));
        }
        map.0.push((key.to_string(), value, n));
    }
    let needed = |v: Option<(String, usize)>, example: &str| {
        v.ok_or_else(|| format!("a line is missing. Add: {example}"))
    };
    let url = needed(map.text("url")?, "url = \"http://localhost:3000/\"")?;
    let icon = local("icon", needed(map.text("icon")?, "icon = \"icon.ico\"")?)?;
    let health = map.text("health")?;
    let name = map.text("name")?.map(|(s, _)| s);
    let id = map.text("id")?;
    let cwd = map.text("cwd")?.map(|v| local("cwd", v)).transpose()?;
    let interval = match map.take("interval") {
        None => 30,
        Some((Value::Int(n), _)) => n.clamp(5, 3600),
        Some((_, n)) => {
            return Err(format!(
                "line {n}: interval must be a number of seconds, for example: interval = 30"
            ));
        }
    };
    let start = match map.take("start") {
        None => Vec::new(),
        Some((Value::List(l), n)) if !l.is_empty() && !l[0].is_empty() => {
            local("the program of start", (l[0].clone(), n))?;
            l
        }
        Some((_, n)) => {
            return Err(format!(
                "line {n}: start must be a list, for example: start = [\"npm\", \"run\", \"dev\"]"
            ));
        }
    };
    let autostart = match map.take("autostart") {
        None => false,
        Some((Value::Bool(true), n)) if start.is_empty() => {
            return Err(format!(
                "line {n}: autostart needs start, for example: start = [\"npm\", \"run\", \"dev\"]"
            ));
        }
        Some((Value::Bool(b), _)) => b,
        Some((_, n)) => return Err(format!("line {n}: autostart must be true or false")),
    };

    let address = |(s, n): &(String, usize)| Url::parse(s).map_err(|m| format!("line {n}: {m}"));
    let open = address(&url)?;
    let health = address(health.as_ref().unwrap_or(&url))?;
    let project = project_dir(dir);
    let name = name.unwrap_or_else(|| {
        project
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("{}:{}", open.host, open.port))
    });
    let id = match id {
        None => format!("{}-{}", open.host.to_ascii_lowercase(), open.port),
        Some((s, _))
            if s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) =>
        {
            // Windows does not tell upper from lower case in the start-with-Windows entries.
            s.to_ascii_lowercase()
        }
        Some((_, n)) => {
            return Err(format!(
                "line {n}: id only accepts letters, numbers, - _ and ."
            ));
        }
    };
    let join = |p: &str| {
        if Path::new(p).is_absolute() {
            PathBuf::from(p)
        } else {
            dir.join(p)
        }
    };
    Ok(Config {
        id,
        name,
        url: url.0,
        health,
        icon: join(&icon),
        interval,
        cwd: cwd.map(|c| join(&c)).unwrap_or(project),
        start,
        autostart,
    })
}

fn value(s: &str) -> Result<Value, String> {
    let (v, rest) = one(s)?;
    let rest = rest.trim();
    if !rest.is_empty() && !rest.starts_with('#') {
        return Err(format!("unexpected text after the value: {rest}"));
    }
    Ok(v)
}

fn one(s: &str) -> Result<(Value, &str), String> {
    let s = s.trim_start();
    match s.chars().next() {
        Some('"') | Some('\'') => string(s).map(|(t, r)| (Value::Str(t), r)),
        Some('[') => {
            let mut rest = s[1..].trim_start();
            let mut items = Vec::new();
            loop {
                if let Some(r) = rest.strip_prefix(']') {
                    return Ok((Value::List(items), r));
                }
                let (t, r) = string(rest).map_err(|m| format!("in the list: {m}"))?;
                items.push(t);
                rest = r.trim_start();
                if let Some(r) = rest.strip_prefix(',') {
                    rest = r.trim_start();
                } else if !rest.starts_with(']') {
                    return Err("in the list: expected , or ] on the same line".into());
                }
            }
        }
        _ => {
            let end = s
                .find(|c: char| c.is_whitespace() || c == '#')
                .unwrap_or(s.len());
            let (word, rest) = s.split_at(end);
            match word {
                "true" => Ok((Value::Bool(true), rest)),
                "false" => Ok((Value::Bool(false), rest)),
                _ => word
                    .parse::<u64>()
                    .map(|n| (Value::Int(n), rest))
                    .map_err(|_| format!("{word} is not valid here. Put texts in quotes: \"...\"")),
            }
        }
    }
}

fn string(s: &str) -> Result<(String, &str), String> {
    let quote = s
        .chars()
        .next()
        .filter(|c| *c == '"' || *c == '\'')
        .ok_or("expected a text in quotes")?;
    let mut out = String::new();
    let mut chars = s[1..].char_indices();
    while let Some((i, c)) = chars.next() {
        if c == quote {
            return Ok((out, &s[1 + i + 1..]));
        }
        if c == '\\' && quote == '"' {
            match chars.next().map(|(_, e)| e) {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                _ => {
                    return Err(
                        "unknown escape. Write \\\\ for a backslash, or use single quotes".into(),
                    );
                }
            }
        } else {
            out.push(c);
        }
    }
    Err("the closing quote is missing".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        PathBuf::from(if cfg!(windows) {
            r"C:\work\proj\tray"
        } else {
            "/work/proj/tray"
        })
    }

    #[test]
    fn two_lines_are_enough() {
        let c = parse(
            "url = \"http://127.0.0.1:4100/\"\nicon = \"icon.ico\"\n",
            &dir(),
        )
        .unwrap();
        assert_eq!(c.name, "proj");
        assert_eq!(c.id, "127.0.0.1-4100");
        assert_eq!(c.health.path, "/");
        assert_eq!((c.interval, c.autostart), (30, false));
        assert_eq!(c.icon, dir().join("icon.ico"));
        assert!(c.start.is_empty());
    }

    #[test]
    fn the_template_and_a_full_file_parse() {
        let c = parse(include_str!("../template/tray.toml"), &dir()).unwrap();
        assert_eq!(c.url, "http://127.0.0.1:3000/");
        let full = "url = \"http://127.0.0.1:4100/\"\nicon = \"icon.ico\"\nhealth = \"http://127.0.0.1:4100/api/health\"\nname = \"Acme Notes\"\ncwd = \"..\"\nstart = [\"bun\", \"run\", \"server.ts\", \"--no-open\"]\nautostart = true\n";
        let c = parse(full, &dir()).unwrap();
        assert_eq!(c.health.path, "/api/health");
        assert_eq!(c.start[1..], ["run", "server.ts", "--no-open"]);
        assert!(c.autostart && c.cwd.ends_with(".."));
    }

    #[test]
    fn bad_files_say_the_line_and_the_fix() {
        let ok = "url = \"http://localhost:1/\"\nicon = \"a.ico\"\n";
        for (text, line, fix) in [
            ("icon = \"a.ico\"".to_string(), "", "Add: url = "),
            (
                "url = \"http://example.com/\"\nicon = \"a.ico\"".into(),
                "line 1:",
                "127.0.0.1",
            ),
            (
                "url = \"https://localhost/\"\nicon = \"a.ico\"".into(),
                "line 1:",
                "http://",
            ),
            ("url = http://localhost/".into(), "line 1:", "quotes"),
            (format!("{ok}title = \"x\""), "line 3:", "Valid keys"),
            (format!("{ok}start = [\"a\", "), "line 3:", "quotes"),
            (
                format!("{ok}start = \"npm run dev\""),
                "line 3:",
                "[\"npm\"",
            ),
            (format!("{ok}\nautostart = true"), "line 4:", "needs start"),
            (format!("{ok}url = \"x\""), "line 3:", "already"),
            (
                format!("{ok}health = \"http://localhost:1/\\nSET a\""),
                "line 3:",
                "%20",
            ),
            (
                "url = 'http://localhost:1/\"a'\nicon = 'a'".into(),
                "line 1:",
                "%22",
            ),
            (
                "url = 'http://localhost:1/'\nicon = '\\\\pc\\a.ico'".into(),
                "line 2:",
                "network",
            ),
            (format!("{ok}cwd = \"//pc/a\""), "line 3:", "network"),
        ] {
            let e = parse(&text, &dir()).unwrap_err();
            assert!(e.starts_with(line) && e.contains(fix), "{text} -> {e}");
        }
    }

    #[test]
    fn literal_strings_keep_windows_paths() {
        let t = "url = 'http://localhost:5/'\nicon = 'a.ico'\nstart = ['C:\\bun.exe', \"run\"]  # comment\n";
        assert_eq!(parse(t, &dir()).unwrap().start, [r"C:\bun.exe", "run"]);
    }
}
