//! Generate advances for the pinned Noto Sans Latin faces. No page data.
#[path = "src/latin_tokens.rs"]
mod latin_tokens;

use latin_tokens::{ASCII_COUNT, END, LIGATURES, TABLE_BYTES, TOKEN_COUNT, first};
use rustybuzz::{Direction, Face, UnicodeBuffer, script};
use std::{fs, path::PathBuf, process::Command};

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for path in [
        "data",
        "src/latin_tokens.rs",
        "../../scripts/verify_fonts.py",
        "../../build/fonts.json",
        "../../build/font-dependencies.json",
        "../../Cargo.lock",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-env-changed=ROOK_SKIP_PYTHON_VERIFY");
    if std::env::var_os("ROOK_SKIP_PYTHON_VERIFY").is_none() {
        let script = root.join("scripts/verify_fonts.py");
        let ok = ["python3", "python"].iter().any(|bin| {
            Command::new(bin)
                .arg(&script)
                .arg("--check")
                .status()
                .is_ok_and(|s| s.success())
        });
        assert!(
            ok,
            "font verifier failed (install python3 or set ROOK_SKIP_PYTHON_VERIFY=1 for pre-verified trees)"
        );
    }

    let alphabet: Vec<_> = (b' '..=b'~').map(|ascii| [ascii]).collect();
    assert_eq!(alphabet.len(), ASCII_COUNT);
    let labels: Vec<&[u8]> = alphabet
        .iter()
        .map(|ascii| ascii.as_slice())
        .chain(LIGATURES)
        .chain([&[][..]])
        .collect();
    let mut table = Vec::with_capacity(TABLE_BYTES);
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
        let shape = |source: &[u8]| {
            let mut buffer = UnicodeBuffer::new();
            buffer.push_str(std::str::from_utf8(source).unwrap());
            buffer.set_direction(Direction::LeftToRight);
            buffer.set_script(script::LATIN);
            rustybuzz::shape_with_plan(&face, &plan, buffer)
        };
        let singles: Vec<_> = labels[..TOKEN_COUNT]
            .iter()
            .map(|label| {
                let shaped = shape(label);
                let [glyph] = shaped.glyph_infos() else {
                    panic!("pinned Latin token must shape to one glyph");
                };
                assert_eq!(glyph.cluster, 0);
                (glyph.glyph_id, shaped.glyph_positions()[0].x_advance)
            })
            .collect();
        for (left, label) in labels[..TOKEN_COUNT].iter().enumerate() {
            assert_eq!(first(label), (left, label.len()));
            for (right, next) in labels.iter().enumerate() {
                let mut input = [0; 6];
                input[..label.len()].copy_from_slice(label);
                input[label.len()..label.len() + next.len()].copy_from_slice(next);
                let run = shape(&input[..label.len() + next.len()]);
                let glyphs = run.glyph_infos();
                let positions = run.glyph_positions();
                let left_matches = glyphs
                    .first()
                    .is_some_and(|glyph| glyph.cluster == 0 && glyph.glyph_id == singles[left].0);
                let right_matches = if right == END {
                    glyphs.len() == 1
                } else {
                    glyphs.len() == 2
                        && glyphs[1].cluster as usize == label.len()
                        && glyphs[1].glyph_id == singles[right].0
                        && positions[1].x_advance == singles[right].1
                };
                let encoded = if left_matches && right_matches {
                    let advance = u16::try_from(positions[0].x_advance)
                        .unwrap()
                        .checked_mul(2)
                        .unwrap();
                    advance | u16::from(right != END && glyphs[1].unsafe_to_break())
                } else {
                    // An interaction that cannot be represented as a pair
                    // keeps this whole run on the normal shaper.
                    u16::MAX
                };
                table.extend(encoded.to_le_bytes());
            }
        }
    }
    assert_eq!(table.len(), TABLE_BYTES);
    fs::write(
        PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("latin.bin"),
        table,
    )
    .unwrap();
}
