//! Stop ends the server: the one this icon started, and whatever else listens on its port.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child as Std, Command};
use std::time::{Duration, Instant};
use trayserve::proc::{self, Child, Stop};

struct Guard(Std);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn wait(port: u16, listening: bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while proc::listeners(port).is_empty() == listening {
        assert!(
            Instant::now() < end,
            "port {port} never became listening={listening}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn answers(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500))
        .is_ok()
}

/// A directory with a space in its name, to check quoting too.
fn scratch() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".scratch")
        .join("stop test");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn script() -> (PathBuf, PathBuf) {
    let dir = scratch();
    let js = dir.join("server.cjs");
    std::fs::write(
        &js,
        "require('http').createServer((q,r)=>r.end('ok')).listen(+process.argv[3],'127.0.0.1')",
    )
    .unwrap();
    (dir, js)
}

fn run(exe: &Path, args: &[String], dir: &Path) -> Guard {
    Guard({
        let mut c = Command::new(exe);
        c.args(args).current_dir(dir);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        c.spawn().unwrap()
    })
}

#[test]
fn stop_ends_the_server_whoever_started_it() {
    let (dir, js) = script();
    let node = proc::resolve_exe(&dir, "node");
    if !node.is_file() {
        eprintln!("skipped: node not found");
        return;
    }
    let port = free_port();
    let args = [js.display().to_string(), "x".into(), port.to_string()];
    let mut start = vec![node.display().to_string()];
    start.extend(args.clone());
    let record = dir.join("test.server");
    let _ = std::fs::remove_file(&record);

    assert_eq!(proc::stop(&mut None, &record, port), Stop::Nothing);

    // Started in a terminal: Start names it, and Stop ends it all the same.
    let mut other = run(&node, &args, &dir);
    wait(port, true);
    let why = proc::taken(port).unwrap();
    assert!(
        why.contains(&port.to_string()) && why.contains(&other.0.id().to_string()),
        "{why}"
    );
    // A broken record, or one whose number now belongs to another process, is ignored.
    for text in ["", "x y", &format!("{} 1", other.0.id())] {
        std::fs::write(&record, text).unwrap();
        assert!(Child::recall(&record).is_none(), "{text}");
    }
    assert_eq!(proc::stop(&mut None, &record, port), Stop::Killed);
    wait(port, false);
    assert!(
        other.0.try_wait().unwrap().is_some(),
        "the other server must be gone"
    );
    assert!(!answers(port));

    // Started by this icon, which then closes and opens again: still its own.
    Child::spawn(&start, &dir).unwrap().save(&record);
    wait(port, true);
    let mut child = Child::recall(&record);
    let r = proc::stop(&mut child, &record, port);
    assert_eq!(r, Stop::Killed);
    wait(port, false);
    assert!(child.is_none() && !record.exists());
}

#[cfg(windows)]
#[test]
fn quoting_round_trips_through_the_command_line() {
    let args: Vec<String> = ["a b", "c\"d", "e\\", "f\\\\ g", "", "plain"]
        .map(String::from)
        .to_vec();
    let line = proc::quote_args(&args);
    assert_eq!(line, r#""a b" "c\"d" e\ "f\\ g" "" plain"#);
    // Through cmd.exe for a .cmd such as npm.cmd: its operators and `%` stay text.
    let args = [
        r"C:\R&D\npm.cmd",
        "run",
        "http://localhost/?a=1&b=2",
        "50%",
        r"C:\a b\",
        "",
    ]
    .map(String::from);
    assert_eq!(
        proc::quote_batch(&args).unwrap(),
        r#""C:\R&D\npm.cmd" run "http://localhost/?a=1&b=2" "50%%cd:~,%" "C:\a b\\" """#
    );
    assert!(proc::quote_batch(&["a\"b".into()]).is_err());
}

#[test]
fn stop_ends_the_server_and_the_children_it_started() {
    // Not script(): the other test may be starting node on that file right now.
    let dir = scratch();
    let node = proc::resolve_exe(&dir, "node");
    if !node.is_file() {
        return;
    }
    let js = dir.join("parent.cjs");
    let pidfile = dir.join("child.pid");
    let _ = std::fs::remove_file(&pidfile);
    std::fs::write(
        &js,
        "const c=require('child_process').spawn(process.execPath,['-e','setInterval(()=>{},1000)'],{stdio:'ignore',windowsHide:true});\
         require('fs').writeFileSync(process.argv[4],String(c.pid));\
         require('http').createServer((q,r)=>r.end('ok')).listen(+process.argv[3],'127.0.0.1')",
    )
    .unwrap();
    let port = free_port();
    let start = vec![
        node.display().to_string(),
        js.display().to_string(),
        "x".into(),
        port.to_string(),
        pidfile.display().to_string(),
    ];
    let mut child = Some(Child::spawn(&start, &dir).unwrap());
    wait(port, true);
    let end = Instant::now() + Duration::from_secs(10);
    while !pidfile.exists() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(100));
    }
    let grandchild: u32 = std::fs::read_to_string(&pidfile)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        proc::Proc::open(grandchild).is_some_and(|p| p.exited().is_none()),
        "grandchild alive"
    );
    assert_eq!(
        proc::stop(&mut child, &dir.join("none.server"), port),
        Stop::Killed
    );
    wait(port, false);
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        proc::Proc::open(grandchild).is_none_or(|p| p.exited().is_some()),
        "grandchild must be gone"
    );
}
