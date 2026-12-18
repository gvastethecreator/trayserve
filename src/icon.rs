//! Pixels of the tray icon: the project's own icon with a status dot on top.
//! Buffers are BGRA, top row first, straight (not premultiplied) alpha.

use crate::status::Dot;
use std::path::Path;

/// The project's `.ico` or `.png` at `size` px. Windows reads it with its own loader, the other
/// systems with `image`; both give the same pixels for `template/icon.ico`.
pub fn load_base(path: &Path, size: usize) -> Option<Vec<u8>> {
    #[cfg(windows)]
    return crate::shell::load_base(path, size);
    #[cfg(not(windows))]
    return crate::image::load(path, size);
}

/// trayserve's own icon, for a project icon that cannot be read. The status dot covers its dot.
pub fn own_icon(size: usize) -> Vec<u8> {
    #[cfg(windows)]
    return crate::shell::own_icon(size);
    #[cfg(not(windows))]
    return draw_base(size);
}

/// Dot colours: healthy, warning, failing, no data.
pub fn color(d: Dot) -> [u8; 3] {
    match d {
        Dot::Ok => [0xc4, 0xea, 0x2a],
        Dot::Warn => [0xf5, 0xa3, 0x2e],
        Dot::Fail => [0xff, 0x43, 0x57],
        Dot::Gray => [0x8b, 0x8f, 0x94],
    }
}

type Rgba = [f32; 4];

fn over(dst: Rgba, src: Rgba) -> Rgba {
    let a = src[3] + dst[3] * (1.0 - src[3]);
    if a <= 0.0 {
        return [0.0; 4];
    }
    let mix = |s: f32, d: f32| (s * src[3] + d * dst[3] * (1.0 - src[3])) / a;
    [
        mix(src[0], dst[0]),
        mix(src[1], dst[1]),
        mix(src[2], dst[2]),
        a,
    ]
}

fn rgb(c: [u8; 3]) -> [f32; 3] {
    [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
    ]
}

/// Averages `shade` over a 4x4 grid inside the pixel, in premultiplied space.
fn sample(x: usize, y: usize, shade: impl Fn(f32, f32) -> Rgba) -> Rgba {
    let mut acc = [0.0f32; 4];
    for j in 0..4 {
        for i in 0..4 {
            let p = shade(
                x as f32 + (i as f32 + 0.5) / 4.0,
                y as f32 + (j as f32 + 0.5) / 4.0,
            );
            for k in 0..3 {
                acc[k] += p[k] * p[3];
            }
            acc[3] += p[3];
        }
    }
    if acc[3] <= 0.0 {
        return [0.0; 4];
    }
    [
        acc[0] / acc[3],
        acc[1] / acc[3],
        acc[2] / acc[3],
        acc[3] / 16.0,
    ]
}

fn pack(px: Rgba) -> [u8; 4] {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    [q(px[2]), q(px[1]), q(px[0]), q(px[3])]
}

/// The neutral icon (`examples/make-icon.rs` writes it to a file): a dark disc with a light ring.
/// Dark disc and light ring read on both the dark and the light taskbar.
pub fn draw_base(size: usize) -> Vec<u8> {
    let s = size as f32;
    let (c, ink, disc, edge) = (
        s / 2.0,
        rgb([0xe8, 0xea, 0xed]),
        rgb([0x20, 0x21, 0x24]),
        rgb([0x77, 0x7c, 0x82]),
    );
    let ring = s * 0.32;
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let px = sample(x, y, |px, py| {
                let (dx, dy) = (px - c, py - c);
                let r = (dx * dx + dy * dy).sqrt();
                let mut p = [0.0; 4];
                if r <= s * 0.48 {
                    p = [disc[0], disc[1], disc[2], 1.0];
                }
                // A thin light edge so the dark disc also shows on a dark taskbar.
                if (r - s * 0.465).abs() <= s * 0.025 {
                    p = over(p, [edge[0], edge[1], edge[2], 1.0]);
                }
                if (r - ring).abs() <= (s * 0.03).max(0.6) {
                    p = over(p, [ink[0], ink[1], ink[2], 1.0]);
                }
                if r <= (s * 0.06).max(0.9) {
                    p = over(p, [ink[0], ink[1], ink[2], 1.0]);
                }
                p
            });
            out.extend_from_slice(&pack(px));
        }
    }
    out
}

/// A `w` x `h` picture averaged into a `size` x `size` square, centred, keeping its proportions.
pub fn fit(px: &[u8], w: usize, h: usize, size: usize) -> Vec<u8> {
    if (w, h) == (size, size) {
        return px.to_vec();
    }
    // Source pixels per output pixel. The short side starts outside the picture: see-through.
    let step = w.max(h) as f32 / size as f32;
    let start = |len: usize, i: usize| (len as f32 - size as f32 * step) / 2.0 + i as f32 * step;
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (x0, y0) = (start(w, x), start(h, y));
            let (x1, y1) = (x0 + step, y0 + step);
            let mut acc = [0.0f32; 4];
            for sy in y0.max(0.0) as usize..(y1.max(0.0).ceil() as usize).min(h) {
                for sx in x0.max(0.0) as usize..(x1.max(0.0).ceil() as usize).min(w) {
                    let side =
                        |s: usize, lo: f32, hi: f32| hi.min(s as f32 + 1.0) - lo.max(s as f32);
                    let p = &px[(sy * w + sx) * 4..][..4];
                    let a = side(sx, x0, x1).max(0.0) * side(sy, y0, y1).max(0.0) * p[3] as f32;
                    for k in 0..3 {
                        acc[k] += p[k] as f32 * a;
                    }
                    acc[3] += a;
                }
            }
            let colour = |k: usize| {
                if acc[3] > 0.0 {
                    (acc[k] / acc[3] + 0.5) as u8
                } else {
                    0
                }
            };
            let alpha = (acc[3] / (step * step) + 0.5) as u8;
            out.extend_from_slice(&[colour(0), colour(1), colour(2), alpha]);
        }
    }
    out
}

/// Draws the status dot in the bottom right corner, with a dark rim so it stands out on any icon.
pub fn overlay(px: &mut [u8], size: usize, dot: Dot) {
    let s = size as f32;
    let inner = (s * 0.2).max(3.0);
    let outer = inner + (s / 16.0).max(1.0);
    let (cx, cy) = (s - outer, s - outer);
    let (fill, rim) = (rgb(color(dot)), rgb([0x10, 0x10, 0x10]));
    for y in 0..size {
        for x in 0..size {
            let top = sample(x, y, |px, py| {
                let r = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                if r <= inner {
                    [fill[0], fill[1], fill[2], 1.0]
                } else if r <= outer {
                    [rim[0], rim[1], rim[2], 0.92]
                } else {
                    [0.0; 4]
                }
            });
            if top[3] <= 0.0 {
                continue;
            }
            let i = (y * size + x) * 4;
            let d = [
                px[i + 2] as f32 / 255.0,
                px[i + 1] as f32 / 255.0,
                px[i] as f32 / 255.0,
                px[i + 3] as f32 / 255.0,
            ];
            px[i..i + 4].copy_from_slice(&pack(over(d, top)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_picture_is_shrunk_and_centred() {
        // 8x4, opaque orange on the left half and see-through on the right.
        let px: Vec<u8> = (0..32)
            .flat_map(|i| {
                if i % 8 < 4 {
                    [10, 120, 240, 255]
                } else {
                    [0, 0, 0, 0]
                }
            })
            .collect();
        let out = fit(&px, 8, 4, 4);
        let at = |x: usize, y: usize| &out[(y * 4 + x) * 4..][..4];
        assert_eq!(
            (at(0, 1), at(1, 2)),
            (&[10, 120, 240, 255][..], &[10, 120, 240, 255][..])
        );
        assert_eq!((at(3, 1)[3], at(0, 0)[3], at(0, 3)[3]), (0, 0, 0));
    }

    #[test]
    fn dot_sits_in_the_corner_and_has_its_colour() {
        for size in [16, 20, 24, 32] {
            let mut px = draw_base(size);
            assert_eq!(px[3], 0, "corner of the base is transparent");
            overlay(&mut px, size, Dot::Fail);
            let at = size * 7 / 10;
            let i = (at * size + at) * 4;
            assert_eq!(&px[i..i + 4], &[0x57, 0x43, 0xff, 0xff]);
            let c = (size / 2 * size + size / 2) * 4;
            assert!(px[c + 3] > 200, "centre of the base is opaque");
        }
    }
}
