//! The start-with-Windows entry is written under a test id and removed again.
use std::path::Path;
use std::process::Command;
use trayserve::proc::{autostart_off, autostart_on};

#[test]
fn run_entry_round_trips() {
    let id = format!("test-{}", std::process::id());
    let query = || {
        Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                &format!("trayserve:{id}"),
            ])
            .output()
            .unwrap()
    };
    let exe = Path::new(r"C:\x y\trayserve.exe");
    let config = format!(r"C:\{id}\tray.toml");
    let on = || {
        autostart_on(&id, exe, Path::new(&config)).unwrap();
        let out = String::from_utf8_lossy(&query().stdout).into_owned();
        let want = format!(r#""C:\x y\trayserve.exe" --startup {config}"#);
        assert!(out.contains(&want), "{out}");
    };
    on();
    autostart_off(Some(&id), Path::new("y")).unwrap();
    assert!(!query().status.success(), "removed by its id");
    // A deleted or broken tray.toml has no id: its path finds the entry, and only that one.
    on();
    autostart_off(None, Path::new(r"C:\other\tray.toml")).unwrap();
    assert!(query().status.success(), "another project's stays");
    autostart_off(None, Path::new(&config.to_uppercase())).unwrap();
    assert!(!query().status.success(), "removed by its path");
    autostart_off(Some(&id), Path::new(&config)).unwrap(); // removing twice is fine
}
