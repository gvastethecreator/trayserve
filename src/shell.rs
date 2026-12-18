//! Icon handles: reading the project's `.ico` or `.png` into pixels and turning pixels into an `HICON`.

use std::path::Path;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Graphics::Gdi::{
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIcon, CreateIconFromResourceEx, DestroyIcon, FindWindowW, GetIconInfo, HICON, ICONINFO,
    IMAGE_ICON, LR_LOADFROMFILE, LoadImageW, SM_CXSMICON,
};

/// Side of a notification area icon at a given DPI: 16 at 100 %, 20 at 125 %, 24 at 150 %, 32 at 200 %.
pub fn size_at(dpi: u32) -> usize {
    // SAFETY: plain system query.
    let n = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) };
    if n > 0 { n as usize } else { 16 }
}

/// The size the taskbar needs now. Its own DPI counts: the system's only changes at sign-in.
pub fn icon_size() -> usize {
    let class = super::proc::wide("Shell_TrayWnd");
    // SAFETY: NUL terminated class name; a missing window gives DPI 0.
    let dpi = unsafe { GetDpiForWindow(FindWindowW(class.as_ptr(), std::ptr::null())) };
    size_at(if dpi > 0 { dpi } else { 96 })
}

fn bits(dc: *mut std::ffi::c_void, bitmap: HANDLE, w: usize, h: usize) -> Option<Vec<u8>> {
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: -(h as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: 0,
        ..unsafe { std::mem::zeroed() }
    };
    let mut buf = vec![0u8; w * h * 4];
    // SAFETY: `buf` holds w*h 32-bit pixels, as `bmi` announces.
    let rows = unsafe {
        GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            buf.as_mut_ptr().cast(),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    (rows as usize == h).then_some(buf)
}

/// The size and the BGRA pixels of an icon.
fn pixels(icon: HICON) -> Option<(usize, usize, Vec<u8>)> {
    let mut out = None;
    // SAFETY: `icon` is valid; the bitmaps and the DC are released before returning.
    unsafe {
        let mut info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(icon, &mut info) == 0 {
            return None;
        }
        if !info.hbmColor.is_null() {
            let mut bm: BITMAP = std::mem::zeroed();
            GetObjectW(
                info.hbmColor,
                size_of::<BITMAP>() as i32,
                (&raw mut bm).cast(),
            );
            let (w, h) = (bm.bmWidth as usize, bm.bmHeight as usize);
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if let Some(mut px) = bits(dc, info.hbmColor, w, h) {
                if px.as_chunks::<4>().0.iter().all(|p| p[3] == 0)
                    && let Some(mask) = bits(dc, info.hbmMask, w, h)
                {
                    // No alpha channel: the AND mask says which pixels are see-through.
                    for (p, m) in px
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(mask.as_chunks::<4>().0)
                    {
                        p[3] = if m[0] == 0 { 255 } else { 0 };
                    }
                }
                out = Some((w, h, px));
            }
            DeleteDC(dc);
        }
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
    }
    out
}

/// The project's `.ico` or `.png` at `size` px, as BGRA pixels. The content decides, not the name:
/// many `favicon.ico` files are a renamed PNG.
pub fn load_base(path: &Path, size: usize) -> Option<Vec<u8>> {
    use crate::image::{PNG, png_fits};
    let data = crate::image::read(path)?;
    let icon = if data.starts_with(PNG) {
        if !png_fits(&data) {
            return None;
        }
        // At its own size: Windows would shrink it by dropping pixels, `fit` averages them.
        // SAFETY: the pointer and the length describe `data`; 0x30000 is the only valid version.
        unsafe { CreateIconFromResourceEx(data.as_ptr(), data.len() as u32, 1, 0x3_0000, 0, 0, 0) }
    } else if data.starts_with(&[0, 0, 1, 0]) {
        let file = super::proc::wide(&path.display().to_string());
        // Windows picks the closest entry of the .ico.
        // SAFETY: NUL terminated path.
        unsafe {
            LoadImageW(
                std::ptr::null_mut(),
                file.as_ptr(),
                IMAGE_ICON,
                size as i32,
                size as i32,
                LR_LOADFROMFILE,
            ) as HICON
        }
    } else {
        return None;
    };
    square(icon, size)
}

/// The program's own icon, for a project icon that cannot be read. The status dot covers its dot.
pub fn own_icon(size: usize) -> Vec<u8> {
    // SAFETY: loads resource 1 of this exe.
    let icon = unsafe {
        LoadImageW(
            GetModuleHandleW(std::ptr::null()),
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            size as i32,
            size as i32,
            0,
        ) as HICON
    };
    square(icon, size).unwrap_or_else(|| vec![0; size * size * 4])
}

/// Takes the pixels out of an icon, fits them in `size` x `size` and destroys it.
fn square(icon: HICON, size: usize) -> Option<Vec<u8>> {
    if icon.is_null() {
        return None;
    }
    let out = pixels(icon).map(|(w, h, px)| super::icon::fit(&px, w, h, size));
    // SAFETY: the caller hands the icon over.
    unsafe { DestroyIcon(icon) };
    out
}

/// An icon from BGRA pixels, top row first.
pub fn make_icon(size: usize, px: &[u8]) -> HICON {
    let and = vec![0u8; size * size.div_ceil(16) * 2];
    // SAFETY: `px` holds size*size 32-bit pixels and `and` the matching 1-bit mask.
    unsafe {
        CreateIcon(
            GetModuleHandleW(std::ptr::null()),
            size as i32,
            size as i32,
            1,
            32,
            and.as_ptr(),
            px.as_ptr(),
        )
    }
}

/// # Safety
/// `icon` must come from `make_icon` and not be used afterwards.
pub unsafe fn destroy(icon: HICON) {
    if !icon.is_null() {
        // SAFETY: guaranteed by the caller.
        unsafe { DestroyIcon(icon) };
    }
}
