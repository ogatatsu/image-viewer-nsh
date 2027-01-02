//! Writes a library of made-up books to try the app with:
//! `cargo run --release --example sample_library -- <folder>`
//! RAR archives are added where WinRAR's `Rar.exe` is installed.
use nsh_app_image_viewer_nsh::data::picture::{Pixels, to_jpeg};
use std::io::Write;
use std::path::Path;

/// A page of panels, with its number in big digits.
fn page(book: usize, number: usize, w: u32, h: u32) -> Vec<u8> {
    let mut data = vec![250u8; (w * h * 4) as usize];
    let mut fill = |x0: u32, y0: u32, x1: u32, y1: u32, shade: &dyn Fn(u32, u32) -> [u8; 3]| {
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                let i = ((y * w + x) * 4) as usize;
                data[i..i + 3].copy_from_slice(&shade(x, y));
            }
        }
    };
    let (m, rows) = (w / 20, 3);
    for row in 0..rows {
        let (y0, y1) = (m + row * (h - m) / rows, (row + 1) * (h - m) / rows);
        let split = m + (w - 3 * m) * (30 + (number as u32 * 17 + row * 23) % 40) / 100;
        for (x0, x1) in [(m, split), (split + m, w - m)] {
            fill(x0, y0, x1, y1, &|_, _| [20; 3]);
            let tone = (number as u32 * 7 + row * 3 + x0) % 5 + 3;
            // Screentone, which shows bad scaling at once.
            fill(x0 + 6, y0 + 6, x1 - 6, y1 - 6, &|x, y| {
                let (dx, dy) = ((x % 10) as i32 - 5, (y % 10) as i32 - 5);
                if dx * dx + dy * dy < tone as i32 * 2 { [70; 3] } else { [245; 3] }
            });
        }
    }
    let hue =
        [[214, 73, 51], [48, 99, 142], [0, 121, 140], [237, 174, 73], [120, 80, 160]][book % 5];
    // Seven segments: a b c d e f g.
    const DIGITS: [u8; 10] = [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f];
    let text = number.to_string();
    let (dw, dh, t) = (w / 8, w / 4, w / 40);
    let left = w / 2 - text.len() as u32 * (dw + t) / 2;
    fill(left - t * 2, h / 2 - dh, left + text.len() as u32 * (dw + t) + t, h / 2 + dh, &|_, _| {
        [255; 3]
    });
    for (n, c) in text.bytes().enumerate() {
        let (x, y) = (left + n as u32 * (dw + t), h / 2 - dh + t);
        let on = DIGITS[(c - b'0') as usize];
        let (hh, x1) = (dh - t, x + dw - t);
        let segments = [
            (x, y, x1, y + t),
            (x1 - t, y, x1, y + hh),
            (x1 - t, y + hh, x1, y + 2 * hh),
            (x, y + 2 * hh - t, x1, y + 2 * hh),
            (x, y + hh, x + t, y + 2 * hh),
            (x, y, x + t, y + hh),
            (x, y + hh - t / 2, x1, y + hh + t / 2),
        ];
        for (i, s) in segments.into_iter().enumerate() {
            if on >> i & 1 == 1 {
                fill(s.0, s.1, s.2, s.3, &|_, _| hue)
            }
        }
    }
    to_jpeg(&Pixels { width: w, height: h, data }, 88).unwrap()
}
fn pages(book: usize, count: usize) -> Vec<(String, Vec<u8>)> {
    let make = |n: usize| {
        let (w, h) = if n == 8 { (2800, 2000) } else { (1400, 2000) };
        (format!("{n:03}.jpg"), page(book, n, w, h))
    };
    let mut out = vec![];
    std::thread::scope(|s| {
        let threads: Vec<_> = (0..8)
            .map(|t| {
                s.spawn(move || (1..=count).filter(|n| n % 8 == t).map(make).collect::<Vec<_>>())
            })
            .collect();
        threads.into_iter().for_each(|t| out.extend(t.join().unwrap()));
    });
    out.sort();
    out
}
fn folder(dir: &Path, pages: &[(String, Vec<u8>)]) {
    std::fs::create_dir_all(dir).unwrap();
    pages.iter().for_each(|(name, bytes)| std::fs::write(dir.join(name), bytes).unwrap());
}
fn main() {
    let root = std::env::args().nth(1).expect("a folder to write to");
    let root = Path::new(&root);
    std::fs::create_dir_all(root.join("連載")).unwrap();
    for book in 0..12 {
        let file =
            std::fs::File::create(root.join(format!("連載/星降る街の物語 第{}巻.zip", book + 1)));
        let mut zip = zip::ZipWriter::new(file.unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, bytes) in pages(book, if book == 0 { 200 } else { 24 }) {
            zip.start_file(name, options).unwrap();
            zip.write_all(&bytes).unwrap();
        }
        zip.finish().unwrap();
    }
    folder(&root.join("画像フォルダの本"), &pages(3, 20));
    std::fs::write(root.join("壊れた本.zip"), "not a zip").unwrap();
    let rar = Path::new(r"C:\Program Files\WinRAR\Rar.exe");
    if rar.exists() {
        let temp = tempfile::tempdir().unwrap();
        folder(temp.path(), &pages(4, 60));
        for (name, solid) in [("短編集 RAR版.rar", "-s-"), ("短編集 ソリッドRAR版.cbr", "-s")]
        {
            let done = std::process::Command::new(rar)
                .current_dir(temp.path())
                .args(["a", "-idq", solid, "-m3"])
                .arg(root.join(name))
                .arg("*.jpg")
                .status()
                .unwrap();
            assert!(done.success());
        }
    }
}
