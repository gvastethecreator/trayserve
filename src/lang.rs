//! Menu, tooltip and balloon texts: Spanish when Windows is in Spanish, English otherwise.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

static SPANISH: AtomicBool = AtomicBool::new(false);

/// Follows the display language of Windows. Until this runs the texts are in English.
pub fn detect() {
    // SAFETY: plain system query. The low ten bits are the primary language; 0x0a is Spanish.
    set_spanish(unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x0a);
}

pub fn set_spanish(on: bool) {
    SPANISH.store(on, Relaxed);
}

pub fn t(en: &'static str, es: &'static str) -> &'static str {
    if SPANISH.load(Relaxed) { es } else { en }
}
