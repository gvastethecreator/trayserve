//! `tray.toml`: a small subset of TOML read by hand (no parser dependency).
//! Plain `key = value` lines; values are "strings", 'literal strings', a one-line
//! list of strings, `true`/`false` or a whole number. `#` starts a comment.
//! A `[name]` line starts the keys of one more server of the project.

use std::path::{Path, PathBuf};

pub mod port;
pub mod projects;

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
            .get(..7)
            .filter(|p| p.eq_ignore_ascii_case("http://"))
            .map(|_| &s[7..])
            .ok_or_else(|| format!("{s} must start with http://"))?;
        // The `#` part stays in the browser: a server never gets it.
        let rest = rest.split('#').next().unwrap_or_default();
        let (auth, path) = match rest.find(['/', '?']) {
            Some(i) if rest[i..].starts_with('?') => (&rest[..i], format!("/{}", &rest[i..])),
            Some(i) => (&rest[..i], rest[i..].to_string()),
            None => (rest, "/".to_string()),
        };
        let (host, port) = match auth.rsplit_once(':') {
            Some((h, p)) => (
                h,
                port::number(p).map_err(|e| format!("invalid port in {s}. {e}"))?,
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
            path,
        })
    }
}

/// One server of the project: what the icon checks, opens, starts and stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    /// The name of its `[section]`, or the project's name for the keys at the top.
    pub name: String,
    /// Whether it has a section of its own.
    pub section: bool,
    pub url: String,
    pub open_port: u16,
    /// The single explicit --port argument (value index and port), when unambiguous.
    pub port_arg: Option<(usize, u16)>,
    pub health: Url,
    pub cwd: PathBuf,
    pub start: Vec<String>,
    pub autostart: bool,
}

impl Server {
    /// What tells it apart in its file, whatever its place there: the name of its `[section]`, or
    /// `None` for the keys at the top.
    pub fn key(&self) -> Option<&str> {
        self.section.then_some(self.name.as_str())
    }

    pub fn port_warning(&self) -> Option<String> {
        let (_, port) = self.port_arg?;
        (port != self.open_port).then(|| {
            format!(
                "Warning: start uses --port {port} but the URL uses {}.",
                self.open_port
            )
        })
    }

    /// Each server owns its browser, probe and explicit command ports.
    pub fn ports(&self) -> impl Iterator<Item = u16> + '_ {
        let open = self.open_port;
        let health = self.health.port;
        [
            Some(open),
            (open != health).then_some(health),
            self.port_arg
                .map(|(_, p)| p)
                .filter(|p| *p != open && *p != health),
        ]
        .into_iter()
        .flatten()
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub id: String,
    pub name: String,
    pub icon: PathBuf,
    pub interval: u64,
    /// System notifications when a server starts, stops, goes down or comes back.
    pub notify: bool,
    /// At least one, each on its own port. A click opens the first.
    pub servers: Vec<Server>,
}

/// More would not fit in a tooltip.
pub const SERVERS_MAX: usize = 6;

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

const KEYS: &str = "url, icon, health, interval, name, id, notify, start, cwd, autostart";
const SERVER_KEYS: &str = "url, health, start, cwd, autostart";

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

/// The keys of one `[section]`: its name and the line of its header.
struct Section {
    name: String,
    line: usize,
    keys: Lines,
}

/// A name in brackets, maybe followed by a comment.
fn header(line: &str, n: usize) -> Result<String, String> {
    let bad = || format!("line {n}: a section is a name in brackets, for example [api]");
    let (name, rest) = line[1..].split_once(']').ok_or_else(bad)?;
    let (name, rest) = (name.trim(), rest.trim());
    if !(rest.is_empty() || rest.starts_with('#')) || name.is_empty() {
        return Err(bad());
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(format!(
            "line {n}: a section name only accepts letters, numbers, - _ and ."
        ));
    }
    Ok(name.to_string())
}

pub fn parse(text: &str, dir: &Path) -> Result<Config, String> {
    let mut top = Lines(Vec::new());
    let mut sections: Vec<Section> = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let (n, line) = (n + 1, raw.trim());
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            let name = header(line, n)?;
            if sections.iter().any(|s| s.name == name) {
                return Err(format!("line {n}: [{name}] is already above"));
            }
            sections.push(Section {
                name,
                line: n,
                keys: Lines(Vec::new()),
            });
            continue;
        }
        let (key, rest) = line
            .split_once('=')
            .ok_or_else(|| format!("line {n}: expected key = value"))?;
        let key = key.trim();
        let map = match sections.last_mut() {
            None if KEYS.split(", ").any(|k| k == key) => &mut top,
            None => return Err(format!("line {n}: unknown key {key}. Valid keys: {KEYS}")),
            Some(s) if SERVER_KEYS.split(", ").any(|k| k == key) => &mut s.keys,
            Some(_) if KEYS.split(", ").any(|k| k == key) => {
                return Err(format!(
                    "line {n}: {key} is for the whole project. Move it above the first section, [{}]",
                    sections[0].name
                ));
            }
            Some(s) => {
                return Err(format!(
                    "line {n}: unknown key {key}. Valid keys in [{}]: {SERVER_KEYS}",
                    s.name
                ));
            }
        };
        let value = value(rest.trim()).map_err(|m| format!("line {n}: {m}"))?;
        if map.0.iter().any(|(k, ..)| k == key) {
            return Err(format!("line {n}: {key} is already set above"));
        }
        map.0.push((key.to_string(), value, n));
    }
    let needed = |v: Option<(String, usize)>, example: &str| {
        v.ok_or_else(|| format!("a line is missing. Add: {example}"))
    };
    let icon = local("icon", needed(top.text("icon")?, "icon = \"icon.ico\"")?)?;
    let name = top.text("name")?.map(|(s, _)| s);
    let id = top.text("id")?;
    let interval = match top.take("interval") {
        None => 30,
        Some((Value::Int(n), _)) => n.clamp(5, 3600),
        Some((_, n)) => {
            return Err(format!(
                "line {n}: interval must be a number of seconds, for example: interval = 30"
            ));
        }
    };
    let notify = match top.take("notify") {
        None => true,
        Some((Value::Bool(b), _)) => b,
        Some((_, n)) => return Err(format!("line {n}: notify must be true or false")),
    };
    // A url at the top is a server too, so it counts against the limit.
    let top_server = usize::from(top.0.iter().any(|(k, ..)| k == "url"));
    if let Some(s) = sections.get(SERVERS_MAX - top_server) {
        return Err(format!(
            "line {}: one icon shows at most {SERVERS_MAX} servers",
            s.line
        ));
    }
    let project = project_dir(dir);
    let join = |p: &str| {
        if Path::new(p).is_absolute() {
            PathBuf::from(p)
        } else {
            dir.join(p)
        }
    };
    let name = name.unwrap_or_else(|| {
        project
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "project".into())
    });

    // The keys at the top are a server too, unless the file has only sections.
    let mut servers = Vec::new();
    match top.text("url")? {
        Some(url) => servers.push(server(name.clone(), false, url, top, &join, &project)?),
        None if sections.is_empty() => {
            needed(None, "url = \"http://localhost:3000/\"")?;
        }
        None => {
            if let Some((key, _, n)) = top.0.first() {
                return Err(format!(
                    "line {n}: {key} belongs to a server. Add url above it, or move it into a section"
                ));
            }
        }
    }
    for mut s in sections {
        let url = s.keys.text("url")?.ok_or_else(|| {
            format!(
                "line {}: [{}] needs its address, for example: url = \"http://localhost:3000/\"",
                s.line, s.name
            )
        })?;
        servers.push(server(s.name, true, url, s.keys, &join, &project)?);
    }
    // Stop ends what listens on the port: two servers on one port would stop each other.
    for (i, s) in servers.iter().enumerate() {
        for port in s.ports() {
            if let Some(o) = servers[..i].iter().find(|o| o.ports().any(|p| p == port)) {
                return Err(format!(
                    "{} and {} both use port {}. Each server needs its own port",
                    o.name, s.name, port
                ));
            }
        }
    }
    let first = &servers[0];
    let open = Url::parse(&first.url)?;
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
    Ok(Config {
        id,
        name,
        icon: join(&icon),
        interval,
        notify,
        servers,
    })
}

/// The server whose address is `url`, from the rest of its keys.
fn server(
    name: String,
    section: bool,
    url: (String, usize),
    mut map: Lines,
    join: &dyn Fn(&str) -> PathBuf,
    project: &Path,
) -> Result<Server, String> {
    let health = map.text("health")?;
    let cwd = map.text("cwd")?.map(|v| local("cwd", v)).transpose()?;
    let (start, port_arg) = match map.take("start") {
        None => (Vec::new(), None),
        Some((Value::List(l), n)) if !l.is_empty() && !l[0].is_empty() => {
            local("the program of start", (l[0].clone(), n))?;
            let arg = port::argument(&l).map_err(|e| format!("line {n}: start: {e}"))?;
            (l, arg)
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
    Ok(Server {
        name,
        section,
        url: url.0,
        open_port: open.port,
        port_arg,
        health,
        cwd: cwd
            .map(|c| join(&c))
            .unwrap_or_else(|| project.to_path_buf()),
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
                if rest.is_empty() || rest.starts_with('#') {
                    return Err("a list must be on one line: [\"npm\", \"run\", \"dev\"]".into());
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
        assert_eq!((c.interval, c.notify), (30, true));
        assert_eq!(c.icon, dir().join("icon.ico"));
        let [s] = &c.servers[..] else { panic!() };
        assert_eq!((s.name.as_str(), s.section), ("proj", false));
        assert_eq!((s.health.path.as_str(), s.autostart), ("/", false));
        assert!(s.start.is_empty());
    }

    #[test]
    fn the_template_and_a_full_file_parse() {
        let c = parse(include_str!("../template/tray.toml"), &dir()).unwrap();
        assert_eq!(c.servers[0].url, "http://127.0.0.1:3000/");
        let full = "url = \"http://127.0.0.1:4100/\"\nicon = \"icon.ico\"\nhealth = \"http://127.0.0.1:4100/api/health\"\nname = \"Acme Notes\"\ncwd = \"..\"\nstart = [\"bun\", \"run\", \"server.ts\", \"--no-open\"]\nautostart = true\n";
        let c = parse(full, &dir()).unwrap();
        let s = &c.servers[0];
        assert_eq!(s.health.path, "/api/health");
        // What a browser sends for an address typed in any case, with a query and a hash route.
        let u = Url::parse("HTTP://localhost:5?lang=en#/page").unwrap();
        assert_eq!((u.port, u.path.as_str()), (5, "/?lang=en"));
        assert_eq!(s.start[1..], ["run", "server.ts", "--no-open"]);
        assert!(s.autostart && s.cwd.ends_with(".."));
    }

    #[test]
    fn sections_add_servers() {
        let t = "icon = 'a.ico'\nnotify = false\n\n[front]  # the site\nurl = 'http://localhost:5173/'\n\n[api]\nurl = 'http://localhost:3000/'\nhealth = 'http://localhost:3000/health'\nstart = ['npm', 'run', 'api']\ncwd = '../api'\n";
        let c = parse(t, &dir()).unwrap();
        assert_eq!(
            (c.name.as_str(), c.id.as_str(), c.notify),
            ("proj", "localhost-5173", false)
        );
        let names: Vec<_> = c
            .servers
            .iter()
            .map(|s| (s.name.as_str(), s.section))
            .collect();
        assert_eq!(names, [("front", true), ("api", true)]);
        let api = &c.servers[1];
        assert_eq!(
            (api.health.port, api.health.path.as_str()),
            (3000, "/health")
        );
        assert!(api.cwd.ends_with("api") && c.servers[0].cwd.ends_with("proj"));
        // Keys at the top make a server too, named after the project.
        let t = "url = 'http://localhost:1/'\nicon = 'a.ico'\n[api]\nurl = 'http://localhost:2/'\n";
        let c = parse(t, &dir()).unwrap();
        assert_eq!(
            c.servers
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            ["proj", "api"]
        );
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
            (
                "url = 'http://localhost:0/'\nicon = 'i'".into(),
                "line 1:",
                "65535",
            ),
            (
                format!("{ok}health = 'http://localhost:65536'"),
                "line 3:",
                "65535",
            ),
            (
                format!("{ok}start = ['vite', '--port=0']"),
                "line 3: start:",
                "65535",
            ),
            (
                format!("{ok}start = ['vite', '--port', '1234abc']"),
                "line 3: start:",
                "digits",
            ),
            ("url = http://localhost/".into(), "line 1:", "quotes"),
            (format!("{ok}title = \"x\""), "line 3:", "Valid keys"),
            (format!("{ok}start = [\"a\", "), "line 3:", "one line"),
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
            (format!("{ok}notify = 1"), "line 3:", "true or false"),
            (
                format!("{ok}[api\nurl = 'http://localhost:2/'"),
                "line 3:",
                "[api]",
            ),
            (format!("{ok}[a b]"), "line 3:", "letters"),
            (
                format!("{ok}[api]\nhealth = 'http://localhost:2/'"),
                "line 3:",
                "needs its address",
            ),
            (
                format!("{ok}[api]\nurl = 'http://localhost:2/'\nicon = 'b.ico'"),
                "line 5:",
                "Move it above",
            ),
            (
                format!("{ok}[api]\nurl = 'http://localhost:2/'\n[api]"),
                "line 5:",
                "already",
            ),
            (
                "icon = 'a.ico'\nstart = ['x']\n[api]\nurl = 'http://localhost:2/'".into(),
                "line 2:",
                "Add url",
            ),
            (
                format!("{ok}[api]\nurl = 'http://localhost:1/x'"),
                "proj and api",
                "own port",
            ),
            (
                format!(
                    "{ok}{}",
                    (1..=6)
                        .map(|i| format!("[s{i}]\nurl = 'http://localhost:{}/'\n", i + 1))
                        .collect::<String>()
                ),
                "line 13:",
                "at most 6",
            ),
        ] {
            let e = parse(&text, &dir()).unwrap_err();
            assert!(e.starts_with(line) && e.contains(fix), "{text} -> {e}");
        }
    }

    #[test]
    fn literal_strings_keep_windows_paths() {
        let t = "url = 'http://localhost:5/'\nicon = 'a.ico'\nstart = ['C:\\bun.exe', \"run\"]  # comment\n";
        assert_eq!(
            parse(t, &dir()).unwrap().servers[0].start,
            [r"C:\bun.exe", "run"]
        );
    }
}
