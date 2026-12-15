//! Draws the README picture: the four states on a dark and a light taskbar, with the real icon
//! code (the .ico read through Windows, then the same dot). Every icon pixel becomes a square, so
//! nothing is smoothed. Nothing is shown on screen.
//!   cargo run --example states -- template/icon.ico docs/states.svg
use std::fmt::Write;
use trayserve::{icon, shell, status::Dot};

const ICON: usize = 24;
const ZOOM: usize = 5;
const CELL: usize = 200;
const BAR: usize = 160;
const TOP: usize = 44;

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: states <icon.ico> <out.svg>";
    let (ico, out) = (args.next().expect(usage), args.next().expect(usage));
    let states = [
        (Dot::Ok, "responding"),
        (Dot::Warn, "warning"),
        (Dot::Fail, "failing"),
        (Dot::Gray, "stopped / no data"),
    ];
    let (w, h) = (CELL * states.len(), TOP + 2 * BAR);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\">\n\
         <rect width=\"{w}\" height=\"{h}\" fill=\"#111\"/>\n"
    );
    for (col, (_, word)) in states.iter().enumerate() {
        let x = col * CELL + CELL / 2;
        let _ = writeln!(
            svg,
            "<text x=\"{x}\" y=\"28\" fill=\"#d6d6d6\" font-family=\"Segoe UI,system-ui,sans-serif\" font-size=\"17\" text-anchor=\"middle\">{word}</text>"
        );
    }
    svg.push_str("<g shape-rendering=\"crispEdges\">\n");
    for (row, bar) in [0x20u8, 0xf3].into_iter().enumerate() {
        let y0 = TOP + row * BAR;
        let _ = writeln!(
            svg,
            "<rect y=\"{y0}\" width=\"{w}\" height=\"{BAR}\" fill=\"#{bar:02x}{bar:02x}{bar:02x}\"/>"
        );
        for (col, (dot, _)) in states.iter().enumerate() {
            let mut px =
                shell::load_base(std::path::Path::new(&ico), ICON).expect("unreadable .ico");
            icon::overlay(&mut px, ICON, *dot);
            let left = col * CELL + (CELL - ICON * ZOOM) / 2;
            let top = y0 + (BAR - ICON * ZOOM) / 2;
            let colour = |x: usize, y: usize| {
                let p = &px[(y * ICON + x) * 4..][..4];
                let a = p[3] as f32 / 255.0;
                [p[2], p[1], p[0]].map(|c| (c as f32 * a + bar as f32 * (1.0 - a)) as u8)
            };
            for y in 0..ICON {
                let mut x = 0;
                while x < ICON {
                    let c = colour(x, y);
                    let run = (x..ICON).take_while(|&i| colour(i, y) == c).count();
                    if c != [bar; 3] {
                        let _ = writeln!(
                            svg,
                            "<path fill=\"#{:02x}{:02x}{:02x}\" d=\"M{} {}h{}v{ZOOM}h-{}z\"/>",
                            c[0],
                            c[1],
                            c[2],
                            left + x * ZOOM,
                            top + y * ZOOM,
                            run * ZOOM,
                            run * ZOOM
                        );
                    }
                    x += run;
                }
            }
        }
    }
    svg.push_str("</g>\n</svg>\n");
    std::fs::write(&out, svg).unwrap();
    println!("{out}");
}
