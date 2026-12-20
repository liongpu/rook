//! Original synthetic checker fixtures. Reproduce with `cargo run -p rook-image --example fixtures -- DIR`.
use image::{ImageEncoder, RgbImage, RgbaImage};
use std::{fs, io::Cursor, path::PathBuf};
fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("output directory"));
    fs::create_dir_all(&out).unwrap();
    for (name, w, h) in [("checker", 40, 24), ("portrait", 24, 40)] {
        let rgba = RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba(if (x / 4 + y / 4) % 2 == 0 {
                [240, 100, 32, 255]
            } else {
                [16, 120, 220, 255]
            })
        });
        for (ext, format) in [
            ("png", image::ImageFormat::Png),
            ("gif", image::ImageFormat::Gif),
            ("webp", image::ImageFormat::WebP),
        ] {
            let mut buf = Cursor::new(Vec::new());
            rgba.write_to(&mut buf, format).unwrap();
            fs::write(out.join(format!("{name}.{ext}")), buf.into_inner()).unwrap();
        }
        let rgb = RgbImage::from_fn(w, h, |x, y| {
            let p = rgba.get_pixel(x, y);
            image::Rgb([p[0], p[1], p[2]])
        });
        let mut buf = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 95)
            .write_image(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .unwrap();
        fs::write(out.join(format!("{name}.jpg")), buf).unwrap();
    }
    let mut seed = 0x5eed1234u32;
    let noise = RgbImage::from_fn(512, 512, |_, _| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let b = seed.to_le_bytes();
        image::Rgb([b[1], b[2], b[3]])
    });
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 30)
        .write_image(noise.as_raw(), 512, 512, image::ExtendedColorType::Rgb8)
        .unwrap();
    assert!(
        bytes.len() <= 192 * 1024,
        "JPEG fixture exceeds the broker input budget"
    );
    fs::write(out.join("noise.jpg"), bytes).unwrap();
    let alpha = RgbaImage::from_fn(4, 4, |_, _| image::Rgba([255, 0, 0, 128]));
    let mut buf = Cursor::new(Vec::new());
    alpha.write_to(&mut buf, image::ImageFormat::Png).unwrap();
    fs::write(out.join("alpha.png"), buf.into_inner()).unwrap();
}
