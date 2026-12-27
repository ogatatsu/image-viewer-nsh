//! Writes `assets/icon.ico` from `assets/icon.svg`, and from
//! `assets/icon-small.svg` for the sizes under 48 pixels:
//! `cargo run --example make_icon`
//! The build only embeds the `.ico`, so run this after changing an SVG.
use resvg::{tiny_skia, usvg};
use std::path::Path;

/// What Windows asks for from 100% to 400% scaling.
const SIDES: [u32; 11] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 192, 256];

fn draw(svg: &Path, side: u32) -> tiny_skia::Pixmap {
    let data = std::fs::read(svg).expect("read the SVG");
    let tree = usvg::Tree::from_data(&data, &usvg::Options::default(), &usvg::Resolvers::default())
        .expect("parse the SVG");
    let mut map = tiny_skia::Pixmap::new(side, side).expect("a size");
    let scale = side as f32 / tree.size().width();
    let scale = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, scale, &mut map.as_mut());
    map
}

/// The picture as an icon holds the smaller sizes: a bitmap header of twice
/// the height, BGRA rows from the bottom up, and a mask left empty, as the
/// alpha says it all.
fn bitmap(map: &tiny_skia::Pixmap) -> Vec<u8> {
    let side = map.width();
    let mut out = Vec::new();
    for v in [40, side, side * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    for y in (0..side).rev() {
        for x in 0..side {
            let c = map.pixel(x, y).expect("inside").demultiply();
            out.extend([c.blue(), c.green(), c.red(), c.alpha()]);
        }
    }
    let mask = side.div_ceil(32) * 4 * side;
    out.resize(out.len() + mask as usize, 0);
    out
}

fn main() {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let pictures = SIDES.map(|side| {
        let svg = if side < 48 { "icon-small.svg" } else { "icon.svg" };
        let map = draw(&assets.join(svg), side);
        if side < 256 { bitmap(&map) } else { map.encode_png().expect("encode") }
    });
    let mut ico = Vec::new();
    for v in [0, 1, SIDES.len() as u16] {
        ico.extend(v.to_le_bytes());
    }
    let mut at = 6 + 16 * SIDES.len() as u32;
    for (side, picture) in SIDES.iter().zip(&pictures) {
        // 256 is written as 0.
        ico.extend([*side as u8, *side as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((picture.len() as u32).to_le_bytes());
        ico.extend(at.to_le_bytes());
        at += picture.len() as u32;
    }
    ico.extend(pictures.concat());
    std::fs::write(assets.join("icon.ico"), ico).expect("write the icon");
}
