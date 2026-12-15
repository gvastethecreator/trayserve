//! Writes the icons of this repository (BMP entries) with the drawing code the tray uses.
//!   cargo run --example make-icon -- template/icon.ico         the neutral icon
//!   cargo run --example make-icon -- assets/trayserve.ico dot  the program's own, with its dot
use trayserve::{icon, status::Dot};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("usage: make-icon <icon.ico> [dot]");
    let dot = args.next().is_some();
    // Two sizes are enough for the program's own icon, and keep the exe small.
    let sizes: &[usize] = if dot {
        &[16, 32]
    } else {
        &[16, 20, 24, 32, 48]
    };
    let mut images = Vec::new();
    for &s in sizes {
        let mut bgra = icon::draw_base(s);
        if dot {
            icon::overlay(&mut bgra, s, Dot::Ok);
        }
        let mut img = Vec::new();
        for v in [40u32, s as u32, 2 * s as u32] {
            img.extend_from_slice(&v.to_le_bytes());
        }
        img.extend_from_slice(&1u16.to_le_bytes()); // planes
        img.extend_from_slice(&32u16.to_le_bytes()); // bits
        img.extend_from_slice(&[0u8; 24]); // compression, size, resolution, colours
        for row in (0..s).rev() {
            img.extend_from_slice(&bgra[row * s * 4..(row + 1) * s * 4]);
        }
        img.extend(std::iter::repeat_n(0u8, s * s.div_ceil(32) * 4)); // AND mask: all opaque, alpha rules
        images.push(img);
    }
    let mut ico = vec![0, 0, 1, 0];
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len();
    for (s, img) in sizes.iter().zip(&images) {
        ico.extend_from_slice(&[*s as u8, *s as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(img.len() as u32).to_le_bytes());
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += img.len();
    }
    for img in images {
        ico.extend(img);
    }
    std::fs::write(&out, ico).unwrap();
    println!("{out}");
}
