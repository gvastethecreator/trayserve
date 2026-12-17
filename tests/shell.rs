//! Icons at every display scale, checked by drawing the real HICON into an off-screen bitmap:
//! nothing appears on the desktop.
#![cfg(windows)]

use std::path::Path;
use trayserve::{icon, shell, status::Dot};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, HICON};

fn drawn(hicon: HICON, size: usize) -> Vec<u8> {
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..std::mem::zeroed()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let old = SelectObject(dc, bmp);
        std::ptr::write_bytes(bits as *mut u8, 0, size * size * 4);
        let px = size as i32;
        DrawIconEx(dc, 0, 0, hicon, px, px, 0, std::ptr::null_mut(), DI_NORMAL);
        let out = std::slice::from_raw_parts(bits as *const u8, size * size * 4).to_vec();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        out
    }
}

#[test]
fn the_icon_is_right_at_every_scale() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (dpi, size) in [(96, 16), (120, 20), (144, 24), (192, 32)] {
        assert_eq!(shell::size_at(dpi), size, "{dpi} dpi");
        // corner.png: 64x64, see-through except an orange square on the top left quarter.
        for (file, corner) in [
            ("template/icon.ico", [0, 0, 0]),
            ("tests/corner.png", [0x30, 0x80, 0xd0]),
        ] {
            let mut px = shell::load_base(&root.join(file), size).expect(file);
            icon::overlay(&mut px, size, Dot::Fail);
            let hicon = shell::make_icon(size, &px);
            let out = drawn(hicon, size);
            unsafe { shell::destroy(hicon) };
            let at = |x: usize, y: usize| &out[(y * size + x) * 4..][..3];
            let dot = size * 7 / 10;
            assert_eq!(at(dot, dot), [0x57, 0x43, 0xff], "{file} {size}: red dot");
            assert_eq!(at(0, 0), corner, "{file} {size}: top left corner");
            assert_eq!(
                at(size - 1, 0),
                [0, 0, 0],
                "{file} {size}: top right corner"
            );
        }
    }
}
