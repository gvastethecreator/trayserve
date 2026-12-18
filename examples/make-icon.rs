//! Writes the icons of this repository with the drawing code the tray uses.
//!   cargo run --example make-icon -- template/icon.ico         the neutral icon, BMP entries
//!   cargo run --example make-icon -- assets/trayserve.ico dot  the program's own, with its dot
//! The program's own icon has PNG entries: same pixels, 3 KB less in the exe.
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
            let rgba: Vec<u8> = bgra
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0], p[3]])
                .collect();
            let mut img = Vec::new();
            let mut e = png::Encoder::new(&mut img, s as u32, s as u32);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            e.set_compression(png::Compression::High);
            e.write_header().unwrap().write_image_data(&rgba).unwrap();
            images.push(img);
            continue;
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
