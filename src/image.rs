//! The project's `.ico` or `.png` as pixels, read without the system's help: macOS and Linux use
//! it. Buffers are BGRA, top row first, straight alpha, like the rest of the icon code.

use crate::icon::fit;
use std::path::Path;

pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// Limits for an icon file, checked before its pixels are made: a tray icon needs far less.
pub const FILE_MAX: u64 = 8 << 20;
pub const SIDE_MAX: u32 = 2048;

/// The icon at `path` fitted in `size` x `size`. The content decides, not the name: many
/// `favicon.ico` files are a renamed PNG.
pub fn load(path: &Path, size: usize) -> Option<Vec<u8>> {
    decode(&read(path)?, size)
}

/// The bytes of an icon file, if it is no larger than `FILE_MAX`.
pub fn read(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut data = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(FILE_MAX + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() as u64 <= FILE_MAX).then_some(data)
}

/// Whether a PNG says, in its header, a size up to `SIDE_MAX`.
pub fn png_fits(data: &[u8]) -> bool {
    let side = |i: usize| Some(u32::from_be_bytes(data.get(i..i + 4)?.try_into().ok()?));
    data.get(12..16) == Some(b"IHDR")
        && side(16).is_some_and(|w| (1..=SIDE_MAX).contains(&w))
        && side(20).is_some_and(|h| (1..=SIDE_MAX).contains(&h))
}

pub fn decode(data: &[u8], size: usize) -> Option<Vec<u8>> {
    let (w, h, px) = if data.starts_with(PNG) {
        png(data)?
    } else {
        ico(data, size)?
    };
    (w > 0 && h > 0).then(|| fit(&px, w, h, size))
}

fn png(data: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    if !png_fits(data) {
        return None;
    }
    let mut d = png::Decoder::new(std::io::Cursor::new(data));
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let n = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = &buf[y * info.line_size..][..w * n];
        for p in row.chunks_exact(n) {
            out.extend_from_slice(&match n {
                1 => [p[0], p[0], p[0], 255],
                2 => [p[0], p[0], p[0], p[1]],
                3 => [p[2], p[1], p[0], 255],
                _ => [p[2], p[1], p[0], p[3]],
            });
        }
    }
    Some((w, h, out))
}

fn u16_at(d: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(d.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn u32_at(d: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?) as usize)
}

/// The entry closest to `size`: the smallest that is not smaller, else the largest; then the one
/// with more colours.
fn ico(data: &[u8], size: usize) -> Option<(usize, usize, Vec<u8>)> {
    if u16_at(data, 0)? != 0 || u16_at(data, 2)? != 1 {
        return None;
    }
    let entries = (0..u16_at(data, 4)?).filter_map(|i| {
        let e = data.get(6 + i * 16..22 + i * 16)?;
        let side = if e[0] == 0 { 256 } else { e[0] as usize };
        Some((side, u16_at(e, 6)?, u32_at(e, 8)?, u32_at(e, 12)?))
    });
    let (_, _, len, at) = entries.max_by_key(|&(side, bpp, ..)| {
        let fits = side >= size;
        // Bigger is better below `size`, smaller is better above it.
        let closeness = if fits { usize::MAX - side } else { side };
        (fits, closeness, bpp)
    })?;
    let img = data.get(at..at.checked_add(len)?)?;
    if img.starts_with(PNG) {
        png(img)
    } else {
        bmp(img)
    }
}

/// The bitmap of an `.ico` entry: a BITMAPINFOHEADER, a palette below 16 bits, the colour rows
/// bottom-up, then a 1-bit AND mask. Its height counts both halves.
fn bmp(d: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let head = u32_at(d, 0)?;
    let w = i32::from_le_bytes(d.get(4..8)?.try_into().ok()?).unsigned_abs() as usize;
    let h = i32::from_le_bytes(d.get(8..12)?.try_into().ok()?).unsigned_abs() as usize / 2;
    let bpp = u16_at(d, 14)?;
    if u32_at(d, 16)? != 0 || w == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let colors = match (bpp, u32_at(d, 32)?) {
        (1 | 4 | 8, 0) => 1 << bpp,
        (1 | 4 | 8, n) => n,
        (24 | 32, _) => 0,
        _ => return None,
    };
    let palette = d.get(head..head + colors * 4)?;
    let pixels = head + colors * 4;
    let stride = (w * bpp).div_ceil(32) * 4;
    let mask_at = pixels + stride * h;
    let mask_stride = w.div_ceil(32) * 4;
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let row = d.get(pixels + (h - 1 - y) * stride..)?.get(..stride)?;
        for x in 0..w {
            let p = match bpp {
                32 => [row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]],
                24 => [row[x * 3], row[x * 3 + 1], row[x * 3 + 2], 255],
                _ => {
                    let bit = x * bpp;
                    let i = (row[bit / 8] >> (8 - bpp - bit % 8)) as usize & ((1 << bpp) - 1);
                    let c = palette.get(i * 4..i * 4 + 3)?;
                    [c[0], c[1], c[2], 255]
                }
            };
            out[(y * w + x) * 4..][..4].copy_from_slice(&p);
        }
    }
    // Without an alpha channel, the AND mask says which pixels are see-through.
    if bpp != 32 || out.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        for y in 0..h {
            let Some(row) = d.get(mask_at + (h - 1 - y) * mask_stride..) else {
                break;
            };
            for x in 0..w {
                let clear = row.get(x / 8).is_some_and(|b| b >> (7 - x % 8) & 1 == 1);
                out[(y * w + x) * 4 + 3] = if clear { 0 } else { 255 };
            }
        }
    }
    Some((w, h, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(rgba).unwrap();
        out
    }

    /// One `.ico` entry of `side` px, 32 bits, every pixel `bgra`.
    fn ico_of(entries: &[(u8, [u8; 4])]) -> Vec<u8> {
        let mut head = vec![0, 0, 1, 0, entries.len() as u8, 0];
        let mut body = Vec::new();
        let start = 6 + 16 * entries.len();
        for &(side, bgra) in entries {
            let s = side as usize;
            let mut img = Vec::new();
            img.extend_from_slice(&40u32.to_le_bytes());
            img.extend_from_slice(&(s as i32).to_le_bytes());
            img.extend_from_slice(&(2 * s as i32).to_le_bytes());
            img.extend_from_slice(&[1, 0, 32, 0]);
            img.extend_from_slice(&[0; 24]);
            for _ in 0..s * s {
                img.extend_from_slice(&bgra);
            }
            img.extend(std::iter::repeat_n(0, s.div_ceil(32) * 4 * s));
            head.extend_from_slice(&[side, side, 0, 0, 1, 0, 32, 0]);
            head.extend_from_slice(&(img.len() as u32).to_le_bytes());
            head.extend_from_slice(&((start + body.len()) as u32).to_le_bytes());
            body.extend(img);
        }
        head.extend(body);
        head
    }

    #[test]
    fn a_png_becomes_bgra() {
        let px = png_of(1, 1, &[10, 20, 30, 40]);
        assert_eq!(decode(&px, 1).unwrap(), [30, 20, 10, 40]);
    }

    #[test]
    fn an_ico_gives_its_closest_entry() {
        let ico = ico_of(&[
            (1, [1, 2, 3, 255]),
            (2, [4, 5, 6, 255]),
            (4, [7, 8, 9, 255]),
        ]);
        assert_eq!(&decode(&ico, 2).unwrap()[..4], [4, 5, 6, 255]);
        assert_eq!(&decode(&ico, 3).unwrap()[..4], [7, 8, 9, 255]);
        assert_eq!(&decode(&ico, 8).unwrap()[..4], [7, 8, 9, 255]);
        // A PNG renamed to .ico is still read.
        assert!(decode(&png_of(1, 1, &[0; 4]), 1).is_some());
        assert!(decode(b"not an icon", 1).is_none());
        // A header that announces a huge image is refused before any pixel is made.
        let wide = SIDE_MAX as usize + 1;
        assert!(decode(&png_of(wide as u32, 1, &vec![0; wide * 4]), 1).is_none());
    }

    #[test]
    fn the_template_icon_reads_at_every_size() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("template/icon.ico");
        for size in [16, 22, 32, 36, 48] {
            let px = load(&path, size).unwrap();
            let centre = (size / 2 * size + size / 2) * 4;
            assert!(px[3] == 0 && px[centre + 3] > 200, "size {size}");
        }
    }
}
