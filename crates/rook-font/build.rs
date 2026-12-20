//! Generate advances for the pinned Noto Sans Latin faces. No page data.
use rustybuzz::{Direction, Face, UnicodeBuffer, script};
use std::{fs, path::PathBuf, process::Command};

// Printable ASCII, followed by a sentinel for the end of the run.
const LAST: u8 = 127;
fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for path in [
        "data",
        "../../scripts/verify_fonts.py",
        "../../build/fonts.json",
        "../../build/font-dependencies.json",
        "../../Cargo.lock",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    assert!(
        Command::new("python3")
            .arg(root.join("scripts/verify_fonts.py"))
            .arg("--check")
            .status()
            .expect("font verifier")
            .success()
    );
    let mut table = Vec::new();
    for style in ["Regular", "Bold", "Italic", "BoldItalic"] {
        let data = fs::read(format!("data/NotoSans-{style}.ttf")).unwrap();
        let face = Face::from_slice(&data, 0).unwrap();
        let plan = rustybuzz::ShapePlan::new(
            &face,
            Direction::LeftToRight,
            Some(script::LATIN),
            None,
            &[],
        );
        for a in b' '..LAST {
            let mut widths = Vec::new();
            for b in b' '..=LAST {
                let mut buffer = UnicodeBuffer::new();
                buffer.push_str(
                    std::str::from_utf8(&[a, b][..if b == LAST { 1 } else { 2 }]).unwrap(),
                );
                buffer.set_direction(Direction::LeftToRight);
                buffer.set_script(script::LATIN);
                let run = rustybuzz::shape_with_plan(&face, &plan, buffer);
                let glyphs = run.glyph_infos();
                let positions = run.glyph_positions();
                if b != LAST && glyphs.len() != 2 {
                    assert!(a == b'f' && matches!(b, b'f' | b'i' | b'l'));
                    widths.push(u16::MAX);
                    continue;
                }
                assert_eq!(glyphs[0].cluster, 0);
                let mut encoded = u16::try_from(positions[0].x_advance)
                    .unwrap()
                    .checked_mul(2)
                    .unwrap();
                if b != LAST {
                    assert_eq!(glyphs[1].cluster, 1);
                    let glyph = face.glyph_index(char::from(b)).unwrap();
                    assert_eq!(
                        positions[1].x_advance,
                        i32::from(face.glyph_hor_advance(glyph).unwrap())
                    );
                    encoded |= u16::from(glyphs[1].unsafe_to_break());
                }
                widths.push(encoded);
            }
            for item in widths {
                table.extend(item.to_le_bytes());
            }
        }
    }
    fs::write(
        PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("latin.bin"),
        table,
    )
    .unwrap();
}
