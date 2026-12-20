//! Bounded raster decode from bytes only. No file/network/system font authority.
use image::{ImageDecoder, ImageEncoder};
use std::{
    io::{Cursor, Write},
    sync::Arc,
};
pub const MAX_INPUT: usize = 192 * 1024;
pub const MAX_PIXELS: u64 = 2_097_152;
pub const MAX_DIMENSION: u32 = 4096;
pub const MAX_PNG: usize = 192 * 1024;
#[derive(Debug)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
    pub png: Option<Arc<[u8]>>,
}
struct Bounded(Vec<u8>);
impl Write for Bounded {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.0.len().saturating_add(b.len()) > MAX_PNG {
            return Err(std::io::Error::other(
                "normalized image PNG output budget exceeded",
            ));
        }
        self.0.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub fn decode(bytes: &[u8], mime: &str) -> Result<Bitmap, String> {
    decode_with_budget(bytes, mime, MAX_PIXELS as usize * 4)
}
pub fn decode_with_budget(bytes: &[u8], mime: &str, budget: usize) -> Result<Bitmap, String> {
    if bytes.is_empty() || bytes.len() > MAX_INPUT {
        return Err("image encoded byte budget exceeded".into());
    }
    let format = match mime {
        "image/png" => image::ImageFormat::Png,
        "image/jpeg" => image::ImageFormat::Jpeg,
        "image/gif" => image::ImageFormat::Gif,
        "image/webp" => image::ImageFormat::WebP,
        _ => return Err("unsupported raster image MIME".into()),
    };
    if image::guess_format(bytes).map_err(|e| e.to_string())? != format {
        return Err("image MIME/signature mismatch".into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(16 * 1024 * 1024);
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let decoder = reader
        .into_decoder()
        .map_err(|e| format!("image header/limit rejected: {e}"))?;
    let (w, h) = decoder.dimensions();
    if w == 0
        || h == 0
        || w > MAX_DIMENSION
        || h > MAX_DIMENSION
        || u64::from(w) * u64::from(h) > MAX_PIXELS
        || u64::from(w) * u64::from(h) * 4 > budget as u64
    {
        return Err("image pixel/dimension budget exceeded".into());
    }
    let rgba = image::DynamicImage::from_decoder(decoder)
        .map_err(|e| format!("image decode failed: {e}"))?
        .into_rgba8();
    if rgba.as_raw().len() != w as usize * h as usize * 4 {
        return Err("image decoded size mismatch".into());
    }
    let mut output = Bounded(Vec::new());
    let encoded = image::codecs::png::PngEncoder::new(&mut output)
        .write_image(rgba.as_raw(), w, h, image::ExtendedColorType::Rgba8)
        .is_ok();
    Ok(Bitmap {
        width: w,
        height: h,
        rgba: rgba.into_raw().into(),
        png: encoded.then(|| output.0.into()),
    })
}
/// Bounded RGBA8 frame encoding for the native renderer; no file authority.
pub fn encode_frame(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    const PIXELS: u64 = 4_194_304;
    if width == 0
        || height == 0
        || width > 16384
        || height > 16384
        || u64::from(width) * u64::from(height) > PIXELS
        || rgba.len() as u64 != u64::from(width) * u64::from(height) * 4
    {
        return Err("PNG frame pixel/dimension budget exceeded".into());
    }
    struct Output(Vec<u8>);
    impl Write for Output {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            if self.0.len().saturating_add(b.len()) > 16 * 1024 * 1024 + 65536 {
                return Err(std::io::Error::other("PNG frame byte budget exceeded"));
            }
            self.0
                .try_reserve_exact(b.len())
                .map_err(std::io::Error::other)?;
            self.0.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut output = Output(Vec::new());
    image::codecs::png::PngEncoder::new(&mut output)
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(output.0)
}

/// Read a native screenshot from another sandboxed worker. Only the native
/// RGBA8 wire shape is accepted and dimensions must match broker metadata.
pub fn decode_frame(bytes: &[u8], width: u32, height: u32) -> Result<Bitmap, String> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0
        || pixels > 4_194_304
        || width > 16384
        || height > 16384
        || bytes.len() as u64 > pixels * 4 + 65536
    {
        return Err("embedded frame PNG bounds exceeded".into());
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(width);
    limits.max_image_height = Some(height);
    limits.max_alloc = Some(pixels * 4 + 256 * 1024);
    reader.limits(limits);
    let decoder = reader
        .into_decoder()
        .map_err(|e| format!("invalid embedded PNG: {e}"))?;
    if decoder.dimensions() != (width, height) || decoder.color_type() != image::ColorType::Rgba8 {
        return Err("embedded PNG metadata differs from native surface".into());
    }
    let mut rgba = vec![0; pixels as usize * 4];
    decoder
        .read_image(&mut rgba)
        .map_err(|e| format!("invalid embedded PNG pixels: {e}"))?;
    Ok(Bitmap {
        width,
        height,
        rgba: rgba.into(),
        png: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png(w: u32, h: u32) -> Vec<u8> {
        let data = vec![127; w as usize * h as usize * 4];
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(&data, w, h, image::ExtendedColorType::Rgba8)
            .unwrap();
        out
    }
    #[test]
    fn decodes_real_pixels_and_normalizes_without_source_metadata() {
        let p = png(3, 2);
        let b = decode(&p, "image/png").unwrap();
        assert_eq!(decode_frame(&p, 3, 2).unwrap().rgba, b.rgba);
        assert!(decode_frame(&p, 2, 3).is_err());
        assert_eq!((b.width, b.height), (3, 2));
        assert_eq!(b.rgba.len(), 24);
        assert!(b.png.is_some());
        assert_eq!(
            decode(b.png.as_ref().unwrap(), "image/png").unwrap().rgba,
            b.rgba
        );
    }
    #[test]
    fn invalid_formats_signatures_and_dimensions_fail_before_output() {
        assert!(
            decode(&png(2, 2), "image/jpeg")
                .unwrap_err()
                .contains("signature")
        );
        assert!(decode(&png(4097, 1), "image/png").is_err());
        assert!(decode(b"<svg/>", "image/svg+xml").is_err());
        assert!(decode(&vec![0; MAX_INPUT + 1], "image/png").is_err());
    }
    #[test]
    fn real_png_jpeg_gif_webp_pixels_and_document_budget() {
        let fixtures: &[(&[u8], &str)] = &[
            (
                include_bytes!("../../../benchmarks/fixtures/images/checker.png"),
                "image/png",
            ),
            (
                include_bytes!("../../../benchmarks/fixtures/images/checker.jpg"),
                "image/jpeg",
            ),
            (
                include_bytes!("../../../benchmarks/fixtures/images/checker.gif"),
                "image/gif",
            ),
            (
                include_bytes!("../../../benchmarks/fixtures/images/checker.webp"),
                "image/webp",
            ),
        ];
        for (data, mime) in fixtures {
            let b = decode(data, mime).unwrap();
            assert_eq!((b.width, b.height), (40, 24));
            let p = &b.rgba[..4];
            assert!(
                (i32::from(p[0]) - 240).abs() < 20 && p[3] == 255,
                "{mime}: {p:?}"
            );
            assert!(decode_with_budget(data, mime, 40 * 24 * 4 - 1).is_err());
            assert_eq!(
                decode(b.png.as_ref().unwrap(), "image/png").unwrap().rgba,
                b.rgba
            );
        }
    }
    #[test]
    fn frame_encoding_uses_separate_viewport_limits_and_exact_straight_rgba() {
        assert!(encode_frame(0, 1, &[]).is_err());
        assert!(encode_frame(4096, 4096, &[]).is_err());
        assert!(encode_frame(10, 10, &[]).is_err());
        let bytes = encode_frame(1, 1, &[20, 30, 40, 128]).unwrap();
        assert_eq!(
            image::load_from_memory(&bytes)
                .unwrap()
                .into_rgba8()
                .as_raw(),
            &[20, 30, 40, 128]
        );
        let bytes = encode_frame(8192, 1, &vec![255; 8192 * 4]).unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 8192);
    }
    #[test]
    fn malformed_decode_smoke_is_bounded() {
        let p = png(8, 8);
        for n in 0..p.len() {
            if n < 33 {
                assert!(decode(&p[..n], "image/png").is_err());
            } else {
                let _ = decode(&p[..n], "image/png");
            }
        }
        for i in 0..128 {
            let mut b = p.clone();
            let n = i % b.len();
            b[n] ^= 0xff;
            let _ = decode(&b, "image/png");
        }
    }
}
