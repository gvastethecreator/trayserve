//! trayserve: a tiny tray icon for a local server. Windows, macOS and Linux.
pub mod config;
pub mod icon;
pub mod image;
pub mod journal;
pub mod proc;
#[cfg(windows)]
pub mod shell;
pub mod status;
