//! Decoding and scaling pictures.
use fast_image_resize as fir;
use std::io::Cursor;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::{
    bytestream::ZCursor,
    colorspace::ColorSpace,
    options::{DecoderOptions, JpegScale},
};

/// Straight RGBA, four bytes per pixel.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}
/// What the UI holds: the picture's bytes, shared with the renderer.
#[derive(Clone)]
pub struct Shared(pub std::sync::Arc<Pixels>);
impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0.data
    }
}

/// Larger pictures than this are refused rather than decoded.
const MAX_PIXELS: u64 = 400_000_000;

/// Decoded pixels in the layout the decoder gave.
struct Raw {
    width: u32,
    height: u32,
    kind: fir::PixelType,
    data: Vec<u8>,
}

/// A picture's size as it is shown (its orientation applied), from its
/// first bytes; `None` when they do not say.
pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let jpeg = reader.format() == Some(image::ImageFormat::Jpeg);
    let (w, h) = match reader.format() {
        Some(_) => reader.into_dimensions().ok(),
        None => None,
    }
    .or_else(|| wic::size(bytes))?;
    if w == 0 || h == 0 {
        return None;
    }
    Some(if jpeg && orientation(bytes) >= 5 { (h, w) } else { (w, h) })
}

/// Decodes `bytes` scaled to exactly `target`, on white paper where they are
/// transparent.
pub fn decode(bytes: &[u8], target: (u32, u32)) -> Result<Pixels, String> {
    let (w, h) = target;
    if w == 0 || h == 0 {
        return Err("empty target".into());
    }
    let turn = if is_jpeg(bytes) { orientation(bytes) } else { 1 };
    // Scaled before it is turned, so the turn moves fewer pixels.
    let (sw, sh) = if turn >= 5 { (h, w) } else { (w, h) };
    let raw = raw(bytes, Some((sw, sh)))?;
    let mut pixels = to_rgba(resize(raw, sw, sh)?);
    on_paper(&mut pixels.data);
    Ok(oriented(pixels, turn))
}

/// Decodes `bytes` to fit in `bounds`, never enlarged.
pub fn decode_within(bytes: &[u8], bounds: (u32, u32)) -> Result<Pixels, String> {
    let (w, h) = size(bytes).ok_or("unknown picture format")?;
    let k = (bounds.0 as f64 / w as f64)
        .min(bounds.1 as f64 / h as f64)
        .min(1.);
    let side = |v: u32| ((v as f64 * k).round() as u32).max(1);
    decode(bytes, (side(w), side(h)))
}

fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF])
}

fn raw(bytes: &[u8], target: Option<(u32, u32)>) -> Result<Raw, String> {
    if is_jpeg(bytes)
        && let Ok(raw) = jpeg(bytes, target)
    {
        return Ok(raw);
    }
    let general = || -> Result<Raw, String> {
        let reader = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        if reader.format().is_none() {
            return Err("unknown picture format".into());
        }
        let img = reader.decode().map_err(|e| e.to_string())?;
        let (width, height) = (img.width(), img.height());
        let (kind, data) = match img {
            image::DynamicImage::ImageLuma8(i) => (fir::PixelType::U8, i.into_raw()),
            image::DynamicImage::ImageRgb8(i) => (fir::PixelType::U8x3, i.into_raw()),
            i if !i.color().has_alpha() && !i.color().has_color() => {
                (fir::PixelType::U8, i.into_luma8().into_raw())
            }
            i if !i.color().has_alpha() => (fir::PixelType::U8x3, i.into_rgb8().into_raw()),
            i => (fir::PixelType::U8x4, i.into_rgba8().into_raw()),
        };
        Ok(Raw { width, height, kind, data })
    };
    // AVIF, HEIC and JPEG XL: whatever codecs this Windows has.
    general().or_else(|e| wic::decode(bytes).ok_or(e))
}

/// JPEG through zune-jpeg, decoded straight at the smallest of its reduced
/// sizes that still covers the target: a phone-sized thumbnail of a scan
/// costs a fraction of the whole picture.
fn jpeg(bytes: &[u8], target: Option<(u32, u32)>) -> Result<Raw, String> {
    let options = DecoderOptions::default()
        .set_max_width(1 << 16)
        .set_max_height(1 << 16)
        .set_strict_mode(false);
    let mut head = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    head.decode_headers().map_err(|e| format!("{e:?}"))?;
    let info = head.info().ok_or("no header")?;
    let (w, h) = (info.width as u32, info.height as u32);
    if w as u64 * h as u64 > MAX_PIXELS {
        return Err("too large".into());
    }
    let gray = info.components == 1;
    let out = if gray { ColorSpace::Luma } else { ColorSpace::RGB };
    let mut options = options.jpeg_set_out_colorspace(out);
    if let Some((tw, th)) = target {
        // Some headroom keeps the final filter in charge of sharpness.
        let covers = |n: u32, d: u32| w * n / d >= tw * 5 / 4 && h * n / d >= th * 5 / 4;
        let scale = [
            (1, 8, JpegScale::Eighth),
            (1, 4, JpegScale::Quarter),
            (1, 2, JpegScale::Half),
        ]
        .into_iter()
        .find(|(n, d, _)| covers(*n, *d))
        .map(|(_, _, s)| s);
        options = options.jpeg_set_scale(scale);
    }
    let decode = |options| {
        let mut d = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
        let data = d.decode().map_err(|e| format!("{e:?}"))?;
        Ok::<_, String>((d, data))
    };
    let (d, data) = match decode(options) {
        Ok(v) => v,
        // A picture the reduced decoder does not take.
        Err(_) => decode(options.jpeg_set_scale(None))?,
    };
    let channels = if gray { 1 } else { 3 };
    let (width, height) = match options.jpeg_get_scale() {
        Some(s) if data.len() != w as usize * h as usize * channels => {
            let side = |v: u32| (v as usize * s.numerator()).div_ceil(s.denominator()) as u32;
            (side(w), side(h))
        }
        _ => (w, h),
    };
    drop(d);
    if data.len() != width as usize * height as usize * channels {
        return Err("unexpected picture data".into());
    }
    let kind = if gray { fir::PixelType::U8 } else { fir::PixelType::U8x3 };
    Ok(Raw { width, height, kind, data })
}

fn resize(raw: Raw, w: u32, h: u32) -> Result<Raw, String> {
    if (raw.width, raw.height) == (w, h) {
        return Ok(raw);
    }
    thread_local! {
        static RESIZER: std::cell::RefCell<fir::Resizer> = std::cell::RefCell::new(fir::Resizer::new());
    }
    let source = fir::images::Image::from_vec_u8(raw.width, raw.height, raw.data, raw.kind)
        .map_err(|e| e.to_string())?;
    let mut out = fir::images::Image::new(w, h, raw.kind);
    // Lanczos when shrinking keeps lines crisp and screentones free of moire;
    // enlarging, it would ring around the lines.
    let filter = if w < raw.width {
        fir::FilterType::Lanczos3
    } else {
        fir::FilterType::CatmullRom
    };
    let options = fir::ResizeOptions::new().resize_alg(fir::ResizeAlg::Convolution(filter));
    RESIZER
        .with_borrow_mut(|r| r.resize(&source, &mut out, &options))
        .map_err(|e| e.to_string())?;
    Ok(Raw { width: w, height: h, kind: raw.kind, data: out.into_vec() })
}

fn to_rgba(raw: Raw) -> Pixels {
    let data = match raw.kind {
        fir::PixelType::U8 => raw.data.iter().flat_map(|v| [*v, *v, *v, 255]).collect(),
        fir::PixelType::U8x3 => {
            let mut out = vec![255; raw.data.len() / 3 * 4];
            for (o, i) in out.as_chunks_mut::<4>().0.iter_mut().zip(raw.data.as_chunks::<3>().0) {
                o[..3].copy_from_slice(i);
            }
            out
        }
        _ => raw.data,
    };
    Pixels { width: raw.width, height: raw.height, data }
}

/// Black lines on nothing would be lost on a dark window.
fn on_paper(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[3] < 255) {
        let alpha = pixel[3] as u32;
        for v in &mut pixel[..3] {
            *v = ((*v as u32 * alpha + 255 * (255 - alpha)) / 255) as u8
        }
        pixel[3] = 255
    }
}

/// Turns the pixels the way EXIF orientation `turn` (1 to 8) asks.
fn oriented(p: Pixels, turn: u8) -> Pixels {
    if !(2..=8).contains(&turn) {
        return p;
    }
    let (w, h) = (p.width as usize, p.height as usize);
    let (nw, nh) = if turn >= 5 { (h, w) } else { (w, h) };
    let mut data = Vec::with_capacity(p.data.len());
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = match turn {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let at = (sy * w + sx) * 4;
            data.extend_from_slice(&p.data[at..at + 4]);
        }
    }
    Pixels { width: nw as u32, height: nh as u32, data }
}

/// The EXIF orientation of a JPEG, 1 when it has none.
fn orientation(bytes: &[u8]) -> u8 {
    exif_orientation(bytes).filter(|v| (1..=8).contains(v)).unwrap_or(1)
}
fn exif_orientation(b: &[u8]) -> Option<u8> {
    let mut at = 2;
    loop {
        let marker = *b.get(at + 1)?;
        if *b.get(at)? != 0xFF || marker == 0xDA {
            return None;
        }
        let len = u16::from_be_bytes([*b.get(at + 2)?, *b.get(at + 3)?]) as usize;
        let body = b.get(at + 4..at + 2 + len)?;
        if marker == 0xE1 && body.starts_with(b"Exif\0\0") {
            let t = &body[6..];
            let little = t.starts_with(b"II");
            let u16_at = |i: usize| {
                let v = [*t.get(i)?, *t.get(i + 1)?];
                Some(if little { u16::from_le_bytes(v) } else { u16::from_be_bytes(v) })
            };
            let u32_at = |i: usize| {
                let (a, b) = (u16_at(i)? as u32, u16_at(i + 2)? as u32);
                Some(if little { a | b << 16 } else { a << 16 | b })
            };
            let ifd = u32_at(4)? as usize;
            return (0..u16_at(ifd)? as usize).find_map(|i| {
                let entry = ifd + 2 + i * 12;
                (u16_at(entry)? == 0x0112).then(|| u16_at(entry + 8))?.map(|v| v as u8)
            });
        }
        at += 2 + len;
    }
}

/// Windows' own codecs, for the formats the crates above do not read.
mod wic {
    use super::{MAX_PIXELS, Raw, fir};
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;

    /// Keeps the process in COM's multithreaded apartment for good: every
    /// thread without one of its own is in it then, and none has to enter and
    /// leave it, which would load the codecs anew each time.
    fn enter() {
        static ENTERED: std::sync::Once = std::sync::Once::new();
        ENTERED.call_once(|| {
            // SAFETY: a plain call.
            if let Err(e) = unsafe { CoIncrementMTAUsage() } {
                log::warn!("no codecs of Windows: {e}")
            }
        })
    }
    fn frame(bytes: &[u8]) -> windows::core::Result<(IWICImagingFactory, IWICBitmapFrameDecode)> {
        enter();
        // SAFETY: plain COM calls; the stream borrows `bytes`, which outlives
        // both returned objects in the two callers below.
        unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = factory.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = factory.CreateDecoderFromStream(
                &stream,
                std::ptr::null(),
                WICDecodeMetadataCacheOnDemand,
            )?;
            let frame = decoder.GetFrame(0)?;
            Ok((factory, frame))
        }
    }
    pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
        let (_factory, frame) = frame(bytes).ok()?;
        let (mut w, mut h) = (0, 0);
        // SAFETY: both pointers are to live locals.
        unsafe { frame.GetSize(&mut w, &mut h).ok()? };
        (w > 0 && h > 0).then_some((w, h))
    }
    pub fn decode(bytes: &[u8]) -> Option<Raw> {
        let (factory, frame) = frame(bytes).ok()?;
        // SAFETY: the buffer is exactly `stride * h` bytes.
        unsafe {
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h).ok()?;
            if w == 0 || h == 0 || w as u64 * h as u64 > MAX_PIXELS {
                return None;
            }
            let converter = factory.CreateFormatConverter().ok()?;
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppRGBA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            let mut data = vec![0; w as usize * h as usize * 4];
            converter.CopyPixels(std::ptr::null(), w * 4, &mut data).ok()?;
            Some(Raw { width: w, height: h, kind: fir::PixelType::U8x4, data })
        }
    }
}

/// Encodes a thumbnail.
pub fn to_jpeg(p: &Pixels, quality: u8) -> Result<Vec<u8>, String> {
    let mut data = p.data.clone();
    on_paper(&mut data);
    let rgb: Vec<u8> = data.as_chunks::<4>().0.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode(&rgb, p.width, p.height, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Left half black, right half white.
    fn halves(w: u32, h: u32) -> Pixels {
        let data = (0..h)
            .flat_map(|_| (0..w).flat_map(|x| if x < w / 2 { [0, 0, 0, 255] } else { [255; 4] }))
            .collect();
        Pixels { width: w, height: h, data }
    }
    fn at(p: &Pixels, x: u32, y: u32) -> u8 {
        p.data[((y * p.width + x) * 4) as usize]
    }
    #[test]
    fn jpegs_decode_at_every_reduction() {
        let bytes = to_jpeg(&halves(1000, 1501), 90).unwrap();
        assert_eq!(size(&bytes), Some((1000, 1501)));
        for target in [(1000, 1501), (1300, 1951), (700, 1051), (333, 500), (90, 135), (20, 30)] {
            let p = decode(&bytes, target).unwrap();
            assert_eq!((p.width, p.height), target);
            assert_eq!(p.data.len(), (target.0 * target.1 * 4) as usize);
            assert!(at(&p, target.0 / 8, target.1 / 2) < 30, "{target:?}");
            assert!(at(&p, target.0 * 7 / 8, target.1 - 1) > 225, "{target:?}");
        }
    }
    #[test]
    fn windows_codecs_work_on_every_thread() {
        let bytes = to_jpeg(&halves(40, 30), 90).unwrap();
        for _ in 0..2 {
            std::thread::scope(|s| {
                for _ in 0..4 {
                    s.spawn(|| {
                        assert_eq!(wic::size(&bytes), Some((40, 30)));
                        assert_eq!(wic::decode(&bytes).unwrap().data.len(), 40 * 30 * 4);
                    });
                }
            })
        }
    }
    #[test]
    fn exif_orientation_turns_the_picture() {
        let plain = to_jpeg(&halves(400, 200), 90).unwrap();
        // APP1 with one entry: orientation 6 (turn it a quarter clockwise).
        let mut exif = b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE1];
        bytes.extend(((exif.len() + 2) as u16).to_be_bytes());
        bytes.append(&mut exif);
        bytes.extend(&plain[2..]);
        assert_eq!(size(&bytes), Some((200, 400)));
        let p = decode(&bytes, (100, 200)).unwrap();
        // The left half ends up on top.
        assert!(at(&p, 50, 20) < 30 && at(&p, 50, 180) > 225);
    }
    #[test]
    fn thumbnails_keep_proportions_and_never_grow() {
        let bytes = to_jpeg(&halves(1000, 500), 90).unwrap();
        let p = decode_within(&bytes, (400, 600)).unwrap();
        assert_eq!((p.width, p.height), (400, 200));
        let p = decode_within(&bytes, (4000, 6000)).unwrap();
        assert_eq!((p.width, p.height), (1000, 500));
    }
    #[test]
    fn transparent_pages_are_on_white_paper() {
        // Clear on the left, black on the right, in between half of each.
        let line = [[0, 0, 0, 0], [0, 0, 0, 128], [0, 0, 0, 255]].concat();
        let mut png = Cursor::new(vec![]);
        image::RgbaImage::from_raw(3, 1, line).unwrap().write_to(&mut png, image::ImageFormat::Png).unwrap();
        let p = decode(png.get_ref(), (3, 1)).unwrap();
        assert_eq!(p.data, [[255; 4], [127, 127, 127, 255], [0, 0, 0, 255]].concat());
    }
    #[test]
    fn broken_pictures_are_errors() {
        assert!(decode(b"not a picture", (10, 10)).is_err());
        assert!(size(b"").is_none());
    }
}
