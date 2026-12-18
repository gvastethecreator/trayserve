//! Asking the server how it is, and turning the answer into a tooltip.
//!
//! Contract: any 2xx answer means "responding". If the body is JSON (4 KB at most) these
//! optional fields are read: `status` ("ok", "warn", "fail"), `text` (one line) and
//! `lines` (more lines). Everything else is ignored.

use crate::config::Url;
use std::io::{Read, Write};
use std::net::{Ipv6Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

pub const TIMEOUT: Duration = Duration::from_millis(1500);
/// Windows keeps retrying a closed loopback port for seconds; an open one accepts at once.
const FIRST_TRY: Duration = Duration::from_millis(300);
const BODY_MAX: usize = 4096;
const HEAD_MAX: usize = 16 * 1024;
const LINE_MAX: usize = 60;
/// `szTip` holds 128 UTF-16 units including the final NUL.
pub const TIP_MAX: usize = 127;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Fail,
    /// "unk" or any value we do not know: grey, never healthy.
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub level: Option<Level>,
    pub text: Option<String>,
    pub lines: Vec<String>,
}

#[derive(Debug)]
pub struct Probe {
    pub code: u16,
    pub body: String,
}

/// One `GET` over plain loopback TCP, bounded by `TIMEOUT` in total. `None`: nothing answered.
pub fn probe(url: &Url) -> Option<Probe> {
    let end = Instant::now() + TIMEOUT;
    let left = || {
        end.checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
    };
    let v4 = SocketAddr::from(([127, 0, 0, 1], url.port));
    let mut s = if url.host.eq_ignore_ascii_case("localhost") {
        // Like a browser: `localhost` is ::1 first. Some dev servers (Vite) listen only there.
        let v6 = SocketAddr::from((Ipv6Addr::LOCALHOST, url.port));
        TcpStream::connect_timeout(&v6, FIRST_TRY)
            .or_else(|e| TcpStream::connect_timeout(&v4, left().ok_or(e)?))
    } else {
        TcpStream::connect_timeout(&v4, left()?)
    }
    .ok()?;
    s.set_write_timeout(Some(left()?)).ok()?;
    // `*/*` too: dev servers with a page fallback answer 404 to a client that only wants JSON.
    let req = format!(
        "GET {} HTTP/1.0\r\nHost: {}:{}\r\nAccept: application/json, */*\r\nConnection: close\r\n\r\n",
        url.path, url.host, url.port
    );
    s.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 2048];
    // Where the head ends, and where the whole answer ends once its head says so.
    let mut head: Option<usize> = None;
    let mut end_at = HEAD_MAX;
    // Headers have their own room: long cookies must not push the JSON out.
    while raw.len() < end_at {
        // Out of time: what has arrived is the answer. Without a limit, `read` could wait for ever.
        let Some(wait) = left() else { break };
        s.set_read_timeout(Some(wait)).ok()?;
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
        }
        if head.is_none()
            && let Some(h) = raw.windows(4).position(|w| w == b"\r\n\r\n")
        {
            head = Some(h);
            // A server that keeps the connection open after a known length is done: stop there.
            let body = content_length(&raw[..h]).map_or(BODY_MAX, |n| n.min(BODY_MAX));
            end_at = h + 4 + body;
        }
    }
    let status_line = raw.split(|&b| b == b'\n').next()?;
    let code = String::from_utf8_lossy(&status_line[..status_line.len().min(256)])
        .strip_prefix("HTTP/")?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    let body = head.map_or(&[][..], |h| {
        &raw[(h + 4).min(raw.len())..raw.len().min(end_at)]
    });
    Some(Probe {
        code,
        body: String::from_utf8_lossy(body).into_owned(),
    })
}

/// The body length when the head names exactly one, and the body is not sent in chunks.
fn content_length(head: &[u8]) -> Option<usize> {
    let mut found = None;
    for line in head.split(|&b| b == b'\n').skip(1) {
        // Only these two names matter; a cookie in another encoding is skipped, not fatal.
        let Some((k, v)) = std::str::from_utf8(line)
            .ok()
            .and_then(|l| l.split_once(':'))
        else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        if k.eq_ignore_ascii_case("transfer-encoding") {
            return None;
        }
        if k.eq_ignore_ascii_case("content-length") {
            if found.is_some() || v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            found = Some(v.parse().ok()?);
        }
    }
    found
}

pub fn report(p: &Probe) -> Report {
    parse_body(&p.body)
}

pub fn parse_body(body: &str) -> Report {
    let mut p = Parser {
        // Some servers write a byte order mark first.
        s: body.trim_start_matches('\u{feff}').as_bytes(),
        i: 0,
        depth: 0,
    };
    let mut out = Report::default();
    let Some(J::Obj(fields)) = p.value() else {
        return out;
    };
    for (k, v) in fields {
        match (k.as_str(), v) {
            ("status", J::Str(s)) => {
                out.level = match s.as_str() {
                    "ok" => Some(Level::Ok),
                    "warn" => Some(Level::Warn),
                    "fail" => Some(Level::Fail),
                    _ => Some(Level::Unknown),
                }
            }
            // `false`, `null` or a number is no "ok" either.
            ("status", _) => out.level = Some(Level::Unknown),
            ("text", J::Str(s)) => out.text = Some(clip(&s, LINE_MAX)),
            ("lines", J::Arr(a)) => {
                out.lines = a
                    .into_iter()
                    .filter_map(|j| {
                        if let J::Str(s) = j {
                            Some(clip(&s, LINE_MAX))
                        } else {
                            None
                        }
                    })
                    .take(2)
                    .collect()
            }
            _ => {}
        }
    }
    out
}

enum J {
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
    Other,
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    depth: u32,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|b| b.is_ascii_whitespace()) {
            self.i += 1;
        }
    }
    fn eat(&mut self, b: u8) -> bool {
        self.ws();
        if self.s.get(self.i) == Some(&b) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn value(&mut self) -> Option<J> {
        self.ws();
        self.depth += 1;
        let r = if self.depth > 16 {
            None
        } else {
            self.value_inner()
        };
        self.depth -= 1;
        r
    }
    fn value_inner(&mut self) -> Option<J> {
        match *self.s.get(self.i)? {
            b'"' => self.string().map(J::Str),
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                if self.eat(b']') {
                    return Some(J::Arr(a));
                }
                loop {
                    a.push(self.value()?);
                    if self.eat(b']') {
                        return Some(J::Arr(a));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut o = Vec::new();
                if self.eat(b'}') {
                    return Some(J::Obj(o));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    if !self.eat(b':') {
                        return None;
                    }
                    o.push((k, self.value()?));
                    if self.eat(b'}') {
                        return Some(J::Obj(o));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            _ => {
                let start = self.i;
                while self
                    .s
                    .get(self.i)
                    .is_some_and(|b| !matches!(b, b',' | b']' | b'}') && !b.is_ascii_whitespace())
                {
                    self.i += 1;
                }
                (self.i > start).then_some(J::Other)
            }
        }
    }
    /// Four hexadecimal digits.
    fn hex(&mut self) -> Option<u32> {
        let digits = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(digits, 16).ok()
    }
    fn string(&mut self) -> Option<String> {
        if self.s.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let b = *self.s.get(self.i)?;
            self.i += 1;
            match b {
                b'"' => return Some(String::from_utf8_lossy(&out).into_owned()),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'n' | b't' | b'r' => out.push(b' '),
                        b'u' => {
                            let mut code = self.hex()?;
                            // An emoji comes as two escapes: \ud83d\ude80.
                            if (0xd800..0xdc00).contains(&code)
                                && self.s.get(self.i..self.i + 2) == Some(b"\\u")
                            {
                                let high = self.i;
                                self.i += 2;
                                match self.hex()? {
                                    low @ 0xdc00..0xe000 => {
                                        code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00)
                                    }
                                    _ => self.i = high,
                                }
                            }
                            let c = char::from_u32(code).unwrap_or('\u{fffd}');
                            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(b),
            }
        }
    }
}

/// Cuts to `max` characters, ending in `…` when something was dropped.
fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut t: String = s.chars().take(max - 1).collect();
    t.push('…');
    t
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    Ok,
    Warn,
    Fail,
    Gray,
}

/// What the icon and the tooltip show right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Before the first answer.
    Unknown,
    Starting,
    /// Stopped from the menu: on purpose, so not a failure.
    Stopped,
    /// No answer. `red` when it used to answer, or when starting it failed.
    Down {
        red: bool,
        detail: Option<String>,
    },
    Up(Report),
}

pub fn dot(p: &Phase) -> Dot {
    match p {
        Phase::Up(r) => match r.level {
            Some(Level::Warn) => Dot::Warn,
            Some(Level::Fail) => Dot::Fail,
            Some(Level::Unknown) => Dot::Gray,
            _ => Dot::Ok,
        },
        Phase::Down { red: true, .. } => Dot::Fail,
        _ => Dot::Gray,
    }
}

/// The state in words, so it never depends on colour alone.
pub fn word(p: &Phase) -> &'static str {
    match p {
        Phase::Unknown => "no data",
        Phase::Starting => "starting…",
        Phase::Stopped => "stopped",
        Phase::Down { .. } => "not responding",
        Phase::Up(r) => match r.level {
            Some(Level::Ok) => "ok",
            Some(Level::Warn) => "warning",
            Some(Level::Fail) => "failing",
            Some(Level::Unknown) => "no data",
            None => "responding",
        },
    }
}

/// Up to three lines, never more than `TIP_MAX` UTF-16 units.
pub fn tooltip(name: &str, p: &Phase) -> String {
    let mut lines = vec![format!("{name} · {}", word(p))];
    match p {
        Phase::Up(r) => {
            lines.extend(r.text.iter().cloned());
            lines.extend(r.lines.iter().cloned());
        }
        Phase::Down {
            detail: Some(d), ..
        } => lines.push(clip(d, LINE_MAX)),
        _ => {}
    }
    lines.truncate(3);
    fit(&lines.join("\n"), TIP_MAX)
}

/// The dot of an icon with several servers: the worst of theirs. One that is not running is not
/// "all fine", so gray outranks green.
pub fn worst(dots: impl IntoIterator<Item = Dot>) -> Dot {
    let rank = |d: &Dot| match d {
        Dot::Ok => 0,
        Dot::Gray => 1,
        Dot::Warn => 2,
        Dot::Fail => 3,
    };
    dots.into_iter().max_by_key(rank).unwrap_or(Dot::Gray)
}

/// The tooltip of an icon with several servers: the project's name, then one line per server with
/// its state and, if there is one, why.
pub fn tooltip_all<'a>(
    name: &str,
    servers: impl IntoIterator<Item = (&'a str, &'a Phase)>,
) -> String {
    let mut lines = vec![name.to_string()];
    for (server, p) in servers {
        let why = match p {
            Phase::Up(r) => r.text.clone(),
            Phase::Down { detail, .. } => detail.clone(),
            _ => None,
        };
        let line = match why {
            Some(w) => format!("{server} · {} · {w}", word(p)),
            None => format!("{server} · {}", word(p)),
        };
        lines.push(clip(&line, LINE_MAX));
    }
    fit(&lines.join("\n"), TIP_MAX)
}

fn fit(s: &str, max_units: usize) -> String {
    if s.encode_utf16().count() <= max_units {
        return s.to_string();
    }
    let mut out = String::new();
    let mut units = 0;
    for c in s.chars() {
        if units + c.len_utf16() > max_units - 1 {
            break;
        }
        units += c.len_utf16();
        out.push(c);
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn serve(reply: &'static [u8], hold: bool) -> u16 {
        serve_on("127.0.0.1:0", reply, hold)
    }
    fn serve_on(addr: &str, reply: &'static [u8], hold: bool) -> u16 {
        let l = TcpListener::bind(addr).unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = l.accept() {
                let mut b = [0u8; 512];
                let _ = s.read(&mut b);
                let _ = s.write_all(reply);
                if hold {
                    std::thread::sleep(Duration::from_secs(5));
                }
            }
        });
        port
    }
    fn url(port: u16) -> Url {
        Url {
            host: "127.0.0.1".into(),
            port,
            path: "/api/health".into(),
        }
    }

    #[test]
    fn answers_with_and_without_json() {
        // A server that keeps the connection open: its Content-Length says the answer is complete.
        let t = Instant::now();
        let p = probe(&url(serve(b"HTTP/1.0 200 OK\r\nContent-Length: 95\r\n\r\n{\"app\":\"x\",\"runs\":{\"a\":[1,2]},\"status\":\"warn\",\"text\":\"1 failing\",\"lines\":[\"one\",\"two\",\"three\"]}", true))).unwrap();
        assert!(t.elapsed() < Duration::from_millis(1000));
        assert_eq!(p.code, 200);
        let r = report(&p);
        assert_eq!(
            (r.level, r.text.as_deref(), r.lines.len()),
            (Some(Level::Warn), Some("1 failing"), 2)
        );
        let p = probe(&url(serve(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<html>",
            false,
        )))
        .unwrap();
        assert_eq!(report(&p), Report::default());
        assert_eq!(
            probe(&url(serve(b"HTTP/1.0 500 Oops\r\n\r\n", false)))
                .unwrap()
                .code,
            500
        );
        // `localhost` reaches a server on either loopback address.
        for addr in ["[::1]:0", "127.0.0.1:0"] {
            let mut u = url(serve_on(addr, b"HTTP/1.0 200 OK\r\n\r\n", false));
            u.host = "localhost".into();
            assert_eq!(probe(&u).map(|p| p.code), Some(200), "{addr}");
        }
    }

    #[test]
    fn silence_is_cut_at_the_timeout() {
        let t = Instant::now();
        assert!(probe(&url(serve(b"", true))).is_none());
        assert!(t.elapsed() < Duration::from_millis(2500));
    }

    #[test]
    fn an_answer_in_drips_that_goes_silent_does_not_hang() {
        // Whether the time runs out between two reads is luck: several at once make it certain.
        let (tx, rx) = std::sync::mpsc::channel();
        for _ in 0..12 {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let _ = s.read(&mut [0u8; 512]);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
                let t = Instant::now();
                while t.elapsed() < Duration::from_secs(2) {
                    std::thread::sleep(Duration::from_millis(20));
                    let _ = s.write_all(b": x\n");
                }
                std::thread::sleep(Duration::from_secs(20));
            });
            let tx = tx.clone();
            std::thread::spawn(move || tx.send(probe(&url(port)).map(|p| p.code)));
        }
        let end = Instant::now() + Duration::from_secs(4);
        for _ in 0..12 {
            let left = end.saturating_duration_since(Instant::now());
            assert_eq!(rx.recv_timeout(left), Ok(Some(200)));
        }
    }

    #[test]
    fn nothing_listening_is_none() {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert!(probe(&url(port)).is_none());
    }

    #[test]
    fn tooltip_fits_and_says_the_state() {
        let up = Phase::Up(Report {
            level: Some(Level::Fail),
            text: Some("1 failing · 2 warnings".into()),
            lines: vec!["Last backup: yesterday".into()],
        });
        assert_eq!(
            tooltip("Acme Notes", &up),
            "Acme Notes · failing\n1 failing · 2 warnings\nLast backup: yesterday"
        );
        let long = Phase::Up(Report {
            level: None,
            text: Some("x".repeat(500)),
            lines: vec!["y".repeat(500), "z".repeat(500)],
        });
        let t = tooltip(&"N".repeat(40), &long);
        assert!(
            t.encode_utf16().count() <= TIP_MAX && t.ends_with('…'),
            "{}",
            t.len()
        );
        assert_eq!(tooltip("A", &Phase::Stopped), "A · stopped");
        // Several servers: a line each, and the worst dot.
        let down = Phase::Down {
            red: true,
            detail: Some("answers HTTP 500, only 2xx counts".into()),
        };
        assert_eq!(
            tooltip_all(
                "shop",
                [("front", &up), ("api", &down), ("jobs", &Phase::Stopped)]
            ),
            "shop\nfront · failing · 1 failing · 2 warnings\napi · not responding · answers HTTP 500, only 2xx counts\njobs · stopped"
        );
        assert_eq!(worst([Dot::Ok, Dot::Gray]), Dot::Gray);
        assert_eq!(worst([Dot::Warn, Dot::Fail, Dot::Ok]), Dot::Fail);
        let unk = Phase::Up(parse_body("{\"status\":\"unk\",\"text\":\"loading…\"}"));
        assert_eq!(
            (dot(&unk), tooltip("A", &unk).as_str()),
            (Dot::Gray, "A · no data\nloading…")
        );
        assert_eq!(
            dot(&Phase::Up(parse_body("{\"status\":\"odd\"}"))),
            Dot::Gray
        );
        assert_eq!(dot(&Phase::Stopped), Dot::Gray);
        assert_eq!(
            dot(&Phase::Down {
                red: true,
                detail: None
            }),
            Dot::Fail
        );
        assert_eq!(
            dot(&Phase::Down {
                red: false,
                detail: None
            }),
            Dot::Gray
        );
        assert_eq!(dot(&Phase::Starting), Dot::Gray);
    }

    #[test]
    fn json_edge_cases_do_not_panic() {
        for b in [
            "",
            "[",
            "{\"text\":",
            "{\"a\":{\"b\":{\"c\":[[[[]]]]}}}",
            &"[".repeat(100),
        ] {
            let _ = parse_body(b);
        }
        assert_eq!(
            parse_body("{\"text\":\"a\\u00e1\\\"b\"}").text.as_deref(),
            Some("aá\"b")
        );
        // A byte order mark, or a status that is not text, never reads as healthy.
        assert_eq!(
            parse_body("\u{feff}{\"status\":\"fail\"}").level,
            Some(Level::Fail)
        );
        assert_eq!(parse_body("{\"status\":false}").level, Some(Level::Unknown));
        // An emoji is two escapes; a half one is a replacement mark and spoils nothing after it.
        assert_eq!(
            parse_body(r#"{"text":"\ud83d\ude80 \ud83d\u0061 \ud83d"}"#)
                .text
                .as_deref(),
            Some("🚀 \u{fffd}a \u{fffd}")
        );
    }
}
