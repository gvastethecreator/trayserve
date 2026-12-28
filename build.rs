//! On Windows: name, version, publisher, icon and manifest of the exe, as Task Manager and Settings show them.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // Windows DLLs only from System32, not from the folder of the exe (it may be Downloads).
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    println!("cargo:rerun-if-changed=assets");
    winresource::WindowsResource::new()
        .set("ProductName", "trayserve")
        .set("FileDescription", "trayserve")
        .set("CompanyName", "gvastethecreator")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 gvastethecreator. MIT License",
        )
        .set("OriginalFilename", "trayserve.exe")
        .set("InternalName", "trayserve")
        .set_icon("assets/trayserve.ico")
        .append_rc_content(include_str!("assets/port.rc"))
        .set_manifest_file("assets/trayserve.manifest")
        .compile()
        .expect("the Windows SDK resource compiler (rc.exe) is needed");
}
