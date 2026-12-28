#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::Command;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn launcher_reports_missing_tray_host() {
    for program in ["node", "dbus-run-session"] {
        if Command::new(program).arg("--version").output().is_err() {
            eprintln!("skipped: {program} not found");
            return;
        }
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("trayserve-launcher-{}", std::process::id()));
    match std::fs::remove_dir_all(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => panic!("could not clear {}: {e}", path.display()),
    }
    let scratch = Scratch(path);
    let dir = &scratch.0;
    for folder in ["bin", "dist", "tray"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    for (src, dst) in [
        (root.join("package.json"), "package.json"),
        (root.join("bin/trayserve.js"), "bin/trayserve.js"),
        (root.join("template/icon.ico"), "tray/icon.ico"),
        (
            PathBuf::from(env!("CARGO_BIN_EXE_trayserve")),
            "dist/trayserve-linux-x64",
        ),
    ] {
        std::fs::copy(src, dir.join(dst)).unwrap();
    }
    std::fs::write(
        dir.join("tray/tray.toml"),
        "url = 'http://localhost:3000'\nicon = 'icon.ico'\n",
    )
    .unwrap();

    let output = Command::new("dbus-run-session")
        .args(["--", "node", "bin/trayserve.js"])
        .current_dir(dir)
        .env("XDG_DATA_HOME", dir.join("data"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(
        stderr.contains("no StatusNotifierWatcher is available"),
        "{stderr}"
    );
    assert!(stderr.contains("AppIndicator extension"), "{stderr}");
}
