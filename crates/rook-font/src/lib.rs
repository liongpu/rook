//! Original bounded run assembly and metrics over pinned immutable OFL fonts.
//! OpenType shaping is rustybuzz; Unicode bidi resolution is unicode-bidi.
//! No IO, system font discovery, rasterizer, layout, or script authority.
use rustybuzz::{Direction, Face, Feature, UnicodeBuffer};
use std::cell::Cell;
use std::sync::OnceLock;
use unicode_bidi::{BidiInfo, Level};
use unicode_script::{Script, UnicodeScript};

mod latin_tokens;

pub const MAX_TEXT_BYTES: usize = 16 * 1024;
pub const MAX_CHARACTERS: usize = 4096;
pub const MAX_RUNS: usize = 256;
pub const MAX_GLYPHS: usize = 16_384;
const MAX_FEATURES: usize = 64;

#[derive(Debug, Default, PartialEq, Hash)]
pub struct Features(Vec<Feature>);
// The pinned shaper's Feature compares and hashes its integer tag, value and range.
impl Eq for Features {}
impl Features {
    pub fn new(settings: impl IntoIterator<Item = ([u8; 4], u32)>) -> Result<Self, String> {
        let mut features = Vec::new();
        for (tag, value) in settings {
            if features.len() == MAX_FEATURES {
                return Err("font shaping feature limit exceeded".into());
            }
            let tag = rustybuzz::ttf_parser::Tag::from_bytes(&tag);
            features.push(Feature::new(tag, value, ..));
        }
        Ok(Self(features))
    }

    pub fn measure(&self, text: &str, size: f64, options: Options) -> Result<Metrics, String> {
        measure_impl(text, size, options, Some(&self.0), true).map(|(m, _)| m)
    }

    pub fn advance(&self, text: &str, size: f64, options: Options) -> Result<f64, String> {
        Ok(advance_count(text, size, options, Some(self))?.0)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Options {
    pub bold: bool,
    pub italic: bool,
    pub arabic: bool,
    pub rtl: bool,
    pub disable_kerning: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub font: usize,
    pub id: u16,
    /// UTF-8 byte offset into the normalized input; not a UTF-16 caret index.
    pub cluster: usize,
    pub x: f64,
    pub y: f64,
    pub advance: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub width: f64,
    pub left: f64,
    pub right: f64,
    pub ascent: f64,
    pub descent: f64,
    pub font_ascent: f64,
    pub font_descent: f64,
    pub missing_glyphs: usize,
    pub has_ink: bool,
    pub glyphs: Vec<Glyph>,
}
const DATA: [&[u8]; 5] = [
    include_bytes!("../data/NotoSans-Regular.ttf"),
    include_bytes!("../data/NotoSans-Bold.ttf"),
    include_bytes!("../data/NotoSans-Italic.ttf"),
    include_bytes!("../data/NotoSans-BoldItalic.ttf"),
    include_bytes!("../data/NotoSansArabic-Regular.ttf"),
];
fn faces() -> &'static [Face<'static>; 5] {
    static FACES: OnceLock<[Face<'static>; 5]> = OnceLock::new();
    FACES.get_or_init(|| DATA.map(|data| Face::from_slice(data, 0).expect("pinned valid font")))
}
fn primary(o: Options) -> usize {
    if o.arabic {
        4
    } else {
        usize::from(o.bold) + 2 * usize::from(o.italic)
    }
}
fn font_for(c: char, script: Script, o: Options) -> usize {
    let preferred = if script == Script::Arabic {
        4
    } else {
        primary(o)
    };
    if faces()[preferred].glyph_index(c).is_some() {
        return preferred;
    }
    let fallback = if preferred == 4 {
        usize::from(o.bold) + 2 * usize::from(o.italic)
    } else {
        4
    };
    if faces()[fallback].glyph_index(c).is_some() {
        fallback
    } else {
        preferred
    }
}
fn weak_script(script: Script) -> bool {
    matches!(script, Script::Common | Script::Inherited | Script::Unknown)
}
/// One inline text measurement. ASCII canvas whitespace is normalized to U+0020.
/// Geometry is unhinted outline geometry in CSS px. No bitmap allocation occurs.
pub fn measure(text: &str, size: f64, options: Options) -> Result<Metrics, String> {
    measure_impl(text, size, options, None, true).map(|(m, _)| m)
}

/// Measure the same shaped advance without computing glyph extents or retaining glyphs.
pub fn advance(text: &str, size: f64, options: Options) -> Result<f64, String> {
    Ok(advance_count(text, size, options, None)?.0)
}

/// Fast table lookup for short printable ASCII runs (no rustybuzz allocation).
#[inline]
pub fn fast_ascii_advance_count(text: &str, size: f64, options: Options) -> Option<(f64, usize)> {
    if options.rtl
        || options.arabic
        || options.disable_kerning
        || !(0.0 < size && size <= 4096.)
        || text.len() > 256
    {
        return None;
    }
    let font = primary(options);
    let mut pairs = latin_pairs(text, font)?;
    let scale = size / f64::from(faces()[font].units_per_em());
    pairs.try_fold((0., 0), |(width, count), pair| {
        let (_, advance, _) = pair?;
        Some((width + f64::from(advance) * scale, count + 1))
    })
}

/// Geometry needs the actual output glyph count for the same quota as paint.
pub fn advance_count(
    text: &str,
    size: f64,
    options: Options,
    features: Option<&Features>,
) -> Result<(f64, usize), String> {
    if features.is_none()
        && let Some(result) = fast_ascii_advance_count(text, size, options)
    {
        return Ok(result);
    }
    let (m, count) = measure_impl(text, size, options, features.map(|f| f.0.as_slice()), false)?;
    Ok((m.width, count))
}

// The four pinned Latin faces use only the default f-ligatures for
// printable ASCII. Pairs with other interactions retain the full shaper.
fn latin_pairs(
    text: &str,
    font: usize,
) -> Option<impl Iterator<Item = Option<(usize, i16, bool)>> + '_> {
    use latin_tokens::{END, TABLE_BYTES, TOKEN_COUNT, first};

    const PAIRS: &[u8; TABLE_BYTES] = include_bytes!(concat!(env!("OUT_DIR"), "/latin.bin"));
    let bytes = text.as_bytes();
    if font >= 4 || !bytes.iter().all(|b| (b' '..=b'~').contains(b)) {
        return None;
    }
    let mut end = 0;
    let mut current = first(bytes);
    Some(std::iter::from_fn(move || {
        let (left, len) = current;
        if left == END {
            return None;
        }
        end += len;
        current = first(&bytes[end..]);
        let offset = 2 * ((font * TOKEN_COUNT + left) * (TOKEN_COUNT + 1) + current.0);
        let pair = u16::from_le_bytes([PAIRS[offset], PAIRS[offset + 1]]);
        Some((pair != u16::MAX).then_some((end, (pair >> 1) as i16, pair & 1 == 0)))
    }))
}

fn shape_run(font: usize, features: &[Feature], buffer: UnicodeBuffer) -> rustybuzz::GlyphBuffer {
    let face = &faces()[font];
    // The pinned faces are immutable. Only cache default plans for
    // Latin LTR runs, independently of text, size or page identity.
    static LATIN: [OnceLock<rustybuzz::ShapePlan>; DATA.len()] =
        [const { OnceLock::new() }; DATA.len()];
    if buffer.direction() == Direction::LeftToRight
        && features.is_empty()
        && buffer.script() == rustybuzz::script::LATIN
        && buffer.language().is_none()
    {
        let plan = LATIN[font].get_or_init(|| {
            rustybuzz::ShapePlan::new(
                face,
                Direction::LeftToRight,
                Some(rustybuzz::script::LATIN),
                None,
                &[],
            )
        });
        rustybuzz::shape_with_plan(face, plan, buffer)
    } else {
        rustybuzz::shape(face, features, buffer)
    }
}

/// A single short Latin run used to test multiple line breaks. The shaper
/// marks which clusters can be split without changing either side. Keep the
/// individual advances to preserve the exact order of floating point sums.
pub struct BreakAdvances {
    boundaries: Vec<u16>,
    data: BreakData,
    font: usize,
    scale: f64,
    compact_prefix: Cell<(usize, usize, f64)>,
}

enum BreakData {
    Glyphs(Vec<Glyph>),
    Units(Box<[i16]>),
}

impl BreakAdvances {
    pub fn new(text: &str, size: f64, options: Options) -> Option<Self> {
        Self::shape(text, size, options, false)
    }

    /// Keep the shaper's unscaled integer advances. Scaling each term at read
    /// time preserves the exact accumulation order of the glyph path.
    pub fn compact(text: &str, size: f64, options: Options) -> Option<Self> {
        Self::shape(text, size, options, true)
    }

    fn latin(text: &str, font: usize, size: f64) -> Option<Self> {
        let pairs = latin_pairs(text, font)?;
        let scale = size / f64::from(faces()[font].units_per_em());
        let mut boundaries = vec![u16::MAX; text.len() + 1];
        let mut units = Vec::with_capacity(text.len());
        boundaries[0] = 0;
        for pair in pairs {
            let (end, advance, safe) = pair?;
            units.push(advance);
            if safe {
                boundaries[end] = units.len() as u16;
            }
        }
        Some(Self {
            boundaries,
            data: BreakData::Units(units.into_boxed_slice()),
            font,
            scale,
            compact_prefix: Cell::default(),
        })
    }

    fn shape(text: &str, size: f64, options: Options, compact: bool) -> Option<Self> {
        if text.len() > 256
            || !(0.0 < size && size <= 4096.)
            || options.rtl
            || options.arabic
            || options.disable_kerning
        {
            return None;
        }
        let font = primary(options);
        if compact && let Some(run) = Self::latin(text, font, size) {
            return Some(run);
        }
        if !text.bytes().any(|b| b.is_ascii_alphabetic()) {
            return None;
        }
        // Allow ordinary Latin prose with neutral punctuation. A fallback
        // face, combining mark, bidi control or script boundary requires the
        // full itemizer. Keep UTF-8 byte offsets, just like the shaper.
        if !text.chars().all(|c| match c {
            ' '..='~' => true,
            '\u{2010}'..='\u{2015}'
            | '\u{2018}'..='\u{201f}'
            | '\u{2026}'
            | 'À'..='Ö'
            | 'Ø'..='ö'
            | 'ø'..='ÿ' => faces()[font].glyph_index(c).is_some(),
            _ => false,
        }) {
            return None;
        }
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.set_direction(Direction::LeftToRight);
        buffer.guess_segment_properties();
        let shaped = shape_run(font, &[], buffer);
        if shaped.len() > text.len() {
            return None;
        }
        let scale = size / f64::from(faces()[font].units_per_em());
        let mut boundaries = vec![u16::MAX; text.len() + 1];
        let mut previous = None;
        for (index, info) in shaped.glyph_infos().iter().enumerate() {
            if previous != Some(info.cluster) && !info.unsafe_to_break() {
                boundaries[info.cluster as usize] = index as u16;
            }
            previous = Some(info.cluster);
        }
        boundaries[text.len()] = shaped.len() as u16;
        if compact {
            let units = shaped
                .glyph_positions()
                .iter()
                .map(|p| i16::try_from(p.x_advance).ok())
                .collect::<Option<Box<[i16]>>>()?;
            return Some(Self {
                boundaries,
                data: BreakData::Units(units),
                font,
                scale,
                compact_prefix: Cell::default(),
            });
        }
        let glyphs = shaped
            .glyph_infos()
            .iter()
            .zip(shaped.glyph_positions())
            .map(|(info, pos)| Glyph {
                font,
                id: info.glyph_id as u16,
                cluster: info.cluster as usize,
                x: f64::from(pos.x_offset) * scale,
                y: f64::from(pos.y_offset) * scale,
                advance: f64::from(pos.x_advance) * scale,
            })
            .collect();
        Some(Self {
            boundaries,
            data: BreakData::Glyphs(glyphs),
            font,
            scale,
            compact_prefix: Cell::default(),
        })
    }

    pub fn retained_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.boundaries.capacity() * std::mem::size_of::<u16>()
            + match &self.data {
                BreakData::Glyphs(g) => g.capacity() * std::mem::size_of::<Glyph>(),
                BreakData::Units(a) => std::mem::size_of_val(&**a),
            }
    }

    fn range(&self, start: usize, end: usize) -> Option<std::ops::Range<usize>> {
        Some(*self.boundaries.get(start)? as usize..*self.boundaries.get(end)? as usize)
    }

    pub fn advance(&self, start: usize, end: usize) -> Option<f64> {
        Some(self.advance_count(start, end)?.0)
    }

    pub fn advance_count(&self, start: usize, end: usize) -> Option<(f64, usize)> {
        let range = self.range(start, end)?;
        let n = range.len();
        let width = match &self.data {
            BreakData::Glyphs(g) => g.get(range)?.iter().map(|g| g.advance).sum(),
            BreakData::Units(a) => {
                let units = a.get(range.clone())?;
                let (start, end, prefix) = self.compact_prefix.get();
                let width = if start == range.start && end > start && end <= range.end {
                    // Extend the same left-to-right sum, so rounding at a
                    // break remains identical to summing from scratch.
                    units[end - start..]
                        .iter()
                        .fold(prefix, |width, &v| width + f64::from(v) * self.scale)
                } else {
                    units.iter().map(|&v| f64::from(v) * self.scale).sum()
                };
                self.compact_prefix.set((range.start, range.end, width));
                width
            }
        };
        Some((width, n))
    }

    pub fn measure(&self, start: usize, end: usize) -> Option<Metrics> {
        let BreakData::Glyphs(glyphs) = &self.data else {
            return None;
        };
        let glyphs = glyphs.get(self.range(start, end)?)?;
        let face = &faces()[self.font];
        let mut m = Metrics {
            font_ascent: f64::from(face.ascender()) * self.scale,
            font_descent: -f64::from(face.descender()) * self.scale,
            glyphs: Vec::with_capacity(glyphs.len()),
            ..Default::default()
        };
        for glyph in glyphs {
            let mut g = glyph.clone();
            g.cluster -= start;
            m.push(g, self.scale);
        }
        Some(m)
    }
}

// Bounds in unscaled font units depend only on the pinned face and glyph.
// Limit the static table to the low glyph IDs shared by ordinary Latin text.
fn ink_box(font: usize, id: u16) -> Option<rustybuzz::ttf_parser::Rect> {
    type Bounds = OnceLock<Option<rustybuzz::ttf_parser::Rect>>;
    static BOXES: [[Bounds; 256]; DATA.len()] =
        [const { [const { OnceLock::new() }; 256] }; DATA.len()];
    let read = || faces()[font].glyph_bounding_box(rustybuzz::ttf_parser::GlyphId(id));
    match BOXES[font].get(usize::from(id)) {
        Some(cell) => *cell.get_or_init(read),
        None => read(),
    }
}

impl Metrics {
    fn push(&mut self, mut glyph: Glyph, scale: f64) {
        glyph.x += self.width;
        self.missing_glyphs += usize::from(glyph.id == 0);
        if let Some(bounds) = ink_box(glyph.font, glyph.id) {
            let left = -(glyph.x + f64::from(bounds.x_min) * scale);
            let right = glyph.x + f64::from(bounds.x_max) * scale;
            let ascent = glyph.y + f64::from(bounds.y_max) * scale;
            let descent = -(glyph.y + f64::from(bounds.y_min) * scale);
            if self.has_ink {
                self.left = self.left.max(left);
                self.right = self.right.max(right);
                self.ascent = self.ascent.max(ascent);
                self.descent = self.descent.max(descent);
            } else {
                self.has_ink = true;
                (self.left, self.right, self.ascent, self.descent) = (left, right, ascent, descent);
            }
        }
        self.width += glyph.advance;
        self.glyphs.push(glyph);
    }
}

fn measure_impl(
    text: &str,
    size: f64,
    options: Options,
    features: Option<&[Feature]>,
    with_ink: bool,
) -> Result<(Metrics, usize), String> {
    if text.len() > MAX_TEXT_BYTES || text.chars().count() > MAX_CHARACTERS {
        return Err("font text limit exceeded".into());
    }
    if !size.is_finite() || size <= 0.0 || size > 4096.0 {
        return Err("font size is outside supported range".into());
    }
    let text = if text
        .bytes()
        .any(|b| matches!(b, b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
    {
        std::borrow::Cow::Owned(
            text.chars()
                .map(|c| match c {
                    '\t' | '\n' | '\x0b' | '\x0c' | '\r' => ' ',
                    _ => c,
                })
                .collect::<String>(),
        )
    } else {
        std::borrow::Cow::Borrowed(text)
    };
    const NO_KERNING: [Feature; 1] = [Feature {
        tag: rustybuzz::ttf_parser::Tag::from_bytes(b"kern"),
        value: 0,
        start: 0,
        end: u32::MAX,
    }];
    let features = features.unwrap_or(if options.disable_kerning {
        &NO_KERNING
    } else {
        &[]
    });
    let mut metrics = Metrics::default();
    let base = &faces()[primary(options)];
    let scale = size / f64::from(base.units_per_em());
    metrics.font_ascent = f64::from(base.ascender()) * scale;
    metrics.font_descent = -f64::from(base.descender()) * scale;
    if text.is_empty() {
        return Ok((metrics, 0));
    }
    let mut visual_runs = Vec::new();
    // Printable ASCII in an LTR paragraph is one Latin-direction run.
    let printable = !options.rtl && text.bytes().all(|byte| (b' '..=b'~').contains(&byte));
    if printable {
        visual_runs.push((0..text.len(), false));
    } else {
        let bidi = BidiInfo::new(
            &text,
            Some(if options.rtl {
                Level::rtl()
            } else {
                Level::ltr()
            }),
        );
        for paragraph in &bidi.paragraphs {
            let (levels, runs) = bidi.visual_runs(paragraph, paragraph.range.clone());
            visual_runs.extend(runs.into_iter().map(|range| {
                let rtl = levels[range.start].is_rtl();
                (range, rtl)
            }));
        }
    }
    let mut count = 0;
    let mut glyphs = 0;
    for (range, rtl) in visual_runs {
        let mut pieces = Vec::new();
        // All four pinned Latin faces cover printable ASCII (tested below).
        if printable && !options.arabic {
            pieces.push((range.start, range.end, primary(options), Script::Latin));
        } else {
            let chars: Vec<_> = text[range.clone()].char_indices().collect();
            let mut scripts: Vec<_> = chars.iter().map(|(_, c)| c.script()).collect();
            let mut next = Script::Latin;
            for script in scripts.iter_mut().rev() {
                if weak_script(*script) {
                    *script = next;
                } else {
                    next = *script;
                }
            }
            let mut previous = None;
            for (i, (_, c)) in chars.iter().enumerate() {
                if weak_script(c.script()) {
                    if let Some(script) = previous {
                        scripts[i] = script;
                    }
                } else {
                    previous = Some(scripts[i]);
                }
            }

            for (i, (offset, c)) in chars.iter().enumerate() {
                let start = range.start + offset;
                let end = start + c.len_utf8();
                let font = font_for(*c, scripts[i], options);
                if let Some(last) = pieces.last_mut()
                    && last.2 == font
                    && last.3 == scripts[i]
                {
                    last.1 = end;
                } else {
                    pieces.push((start, end, font, scripts[i]));
                }
            }
            if rtl {
                pieces.reverse();
            }
        }
        for (start, end, font, _) in pieces {
            count += 1;
            if count > MAX_RUNS {
                return Err("font run limit exceeded".into());
            }
            let face = &faces()[font];
            let scale = size / f64::from(face.units_per_em());
            let mut buffer = UnicodeBuffer::new();
            buffer.push_str(&text[start..end]);
            buffer.set_direction(if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            });
            buffer.guess_segment_properties();
            let shaped = shape_run(font, features, buffer);
            glyphs += shaped.len();
            if glyphs > MAX_GLYPHS {
                return Err("font glyph limit exceeded".into());
            }
            if !with_ink {
                for position in shaped.glyph_positions() {
                    metrics.width += f64::from(position.x_advance) * scale;
                }
                continue;
            }
            for (info, position) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                metrics.push(
                    Glyph {
                        font,
                        id: info.glyph_id as u16,
                        cluster: start + info.cluster as usize,
                        x: f64::from(position.x_offset) * scale,
                        y: f64::from(position.y_offset) * scale,
                        advance: f64::from(position.x_advance) * scale,
                    },
                    scale,
                );
            }
        }
    }
    Ok((metrics, glyphs))
}

/// Trusted immutable-font outline export for native painters, not a font loader.
/// SVG commands contain only font coordinates; page text is never interpolated.
pub fn svg_outline(font: usize, glyph: u16) -> Result<(i32, String), String> {
    use std::fmt::Write;
    struct Outline {
        data: String,
        overflow: bool,
    }
    impl Outline {
        fn add(&mut self, args: std::fmt::Arguments<'_>) {
            if self.data.len() > 16 * 1024 {
                self.overflow = true;
                return;
            }
            let _ = self.data.write_fmt(args);
        }
    }
    impl rustybuzz::ttf_parser::OutlineBuilder for Outline {
        fn move_to(&mut self, x: f32, y: f32) {
            self.add(format_args!("M{x} {y}"));
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.add(format_args!("L{x} {y}"));
        }
        fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
            self.add(format_args!("Q{x1} {y1} {x} {y}"));
        }
        fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
            self.add(format_args!("C{x1} {y1} {x2} {y2} {x} {y}"));
        }
        fn close(&mut self) {
            self.add(format_args!("Z"));
        }
    }
    let face = faces().get(font).ok_or("Invalid native font index")?;
    let mut outline = Outline {
        data: String::new(),
        overflow: false,
    };
    face.outline_glyph(rustybuzz::ttf_parser::GlyphId(glyph), &mut outline);
    if outline.overflow || outline.data.len() > 16 * 1024 {
        return Err("glyph outline byte limit exceeded".into());
    }
    Ok((face.units_per_em(), outline.data))
}

/// Typed immutable-font contours for native rasterization. No SVG parsing/IO.
#[derive(Clone, Copy, Debug)]
pub enum Contour {
    Move(f32, f32),
    Line(f32, f32),
    Quad(f32, f32, f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}
pub fn contours(font: usize, glyph: u16) -> Result<(i32, Vec<Contour>), String> {
    struct Outline {
        commands: Vec<Contour>,
        overflow: bool,
    }
    impl Outline {
        fn add(&mut self, c: Contour) {
            if self.commands.len() >= 2048 {
                self.overflow = true;
            } else {
                self.commands.push(c);
            }
        }
    }
    impl rustybuzz::ttf_parser::OutlineBuilder for Outline {
        fn move_to(&mut self, x: f32, y: f32) {
            self.add(Contour::Move(x, y));
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.add(Contour::Line(x, y));
        }
        fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
            self.add(Contour::Quad(a, b, x, y));
        }
        fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
            self.add(Contour::Cubic(a, b, c, d, x, y));
        }
        fn close(&mut self) {
            self.add(Contour::Close);
        }
    }
    let face = faces().get(font).ok_or("Invalid native font index")?;
    let mut out = Outline {
        commands: Vec::new(),
        overflow: false,
    };
    face.outline_glyph(rustybuzz::ttf_parser::GlyphId(glyph), &mut out);
    if out.overflow {
        return Err("native glyph contour budget exceeded".into());
    }
    Ok((face.units_per_em(), out.commands))
}

pub fn glyph_bounds(font: usize, glyph: u16) -> Result<(i32, Option<[i16; 4]>), String> {
    let face = faces().get(font).ok_or("Invalid native font index")?;
    Ok((
        face.units_per_em(),
        face.glyph_bounding_box(rustybuzz::ttf_parser::GlyphId(glyph))
            .map(|r| [r.x_min, r.y_min, r.x_max, r.y_max]),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_prefix_keeps_exact_width_when_line_breaks_move() {
        let text = "A fine office with AV and café";
        let size = 16.37;
        let options = Options::default();
        let glyphs = BreakAdvances::new(text, size, options).unwrap();
        let compact = BreakAdvances::compact(text, size, options).unwrap();
        for start in 0..text.len() {
            for end in (start..=text.len()).chain((start..=text.len()).rev()) {
                let bits = |(width, count): (f64, usize)| (width.to_bits(), count);
                assert_eq!(
                    compact.advance_count(start, end).map(bits),
                    glyphs.advance_count(start, end).map(bits),
                    "{start}..{end}",
                );
            }
        }
    }
    #[test]
    fn safe_breaks_match_independent_shaping_with_pinned_latin_coverage() {
        for font in 0..4 {
            let options = Options {
                bold: font & 1 != 0,
                italic: font & 2 != 0,
                ..Default::default()
            };
            assert!((b' '..=b'~').all(|b| faces()[font].glyph_index(char::from(b)).is_some()));
            let text = "AV a fine office To. Vo (path-1) “café” isn’t naïve…";
            let run = BreakAdvances::new(text, 15.75, options).unwrap();
            let compact = BreakAdvances::compact(text, 15.75, options).unwrap();
            assert!(compact.retained_bytes() < run.retained_bytes());
            assert!(compact.measure(0, text.len()).is_none());
            let mut checked = 0;
            for a in 0..text.len() {
                for b in a + 1..=text.len() {
                    assert_eq!(run.advance_count(a, b), compact.advance_count(a, b));
                    if let Some(width) = run.advance(a, b) {
                        assert_eq!(
                            width,
                            advance(&text[a..b], 15.75, options).unwrap(),
                            "{}",
                            &text[a..b]
                        );
                        assert_eq!(
                            run.measure(a, b).unwrap(),
                            measure(&text[a..b], 15.75, options).unwrap()
                        );
                        checked += 1;
                    }
                }
            }
            assert!(checked > 30);
        }
        for text in ["a\u{301}", "abc العربية", "a\u{202e}b", "a\nb", "a🙂b"] {
            assert!(BreakAdvances::new(text, 16., Options::default()).is_none());
        }
    }

    #[test]
    fn counted_advances_include_ligatures_bidi_and_feature_variants() {
        let f = Features::new([(*b"liga", 0)]).unwrap();
        for t in ["", "office ffi AV café", "foo\tbar", "123 العربية", "👩‍💻a"] {
            for rtl in [true, false] {
                let o = Options {
                    rtl,
                    ..Default::default()
                };
                for features in [None, Some(&f)] {
                    let actual = advance_count(t, 14.5, o, features).unwrap();
                    let full = match features {
                        None => measure(t, 14.5, o).unwrap(),
                        Some(f) => f.measure(t, 14.5, o).unwrap(),
                    };
                    assert_eq!(actual, (full.width, full.glyphs.len()));
                }
            }
        }
    }

    #[test]
    fn advance_matches_full_metrics_across_shared_shaping_paths() {
        for options in [
            Options::default(),
            Options {
                bold: true,
                disable_kerning: true,
                ..Options::default()
            },
            Options {
                italic: true,
                arabic: true,
                rtl: true,
                ..Options::default()
            },
        ] {
            for text in [
                "",
                "A\tV office",
                "Tiếng Việt",
                "abc السَّلَام 123",
                "a\u{10FFFF}b",
            ] {
                assert_eq!(
                    advance(text, 15.5, options),
                    measure(text, 15.5, options).map(|m| m.width)
                );
            }
        }
    }
    #[test]
    fn feature_advances_and_glyphs_share_a_bounded_shaper() {
        let options = Options::default();
        let features = Features::new([(*b"liga", 0), (*b"kern", 0)]).unwrap();
        let normal = measure("AV ffi", 32., options).unwrap();
        let changed = features.measure("AV ffi", 32., options).unwrap();
        assert_eq!(
            changed.width,
            features.advance("AV ffi", 32., options).unwrap()
        );
        assert!(changed.width > normal.width && changed.glyphs.len() > normal.glyphs.len());
        assert!(Features::new(std::iter::repeat_n((*b"////", 1), MAX_FEATURES + 1)).is_err());
    }
    #[test]
    fn real_proportional_advances_and_whitespace() {
        let o = Options::default();
        assert!(measure("WWW", 16., o).unwrap().width > measure("iii", 16., o).unwrap().width * 3.);
        assert_eq!(
            measure("a\tb\nc", 16., o).unwrap().width,
            measure("a b c", 16., o).unwrap().width
        );
        let empty = measure("", 16., o).unwrap();
        assert_eq!(empty.width, 0.);
        assert!(empty.font_ascent > 0.);
        assert!(empty.glyphs.is_empty());
        let a = measure("Hello", 16., o).unwrap();
        let b = measure("Hello", 32., o).unwrap();
        assert!((b.width - a.width * 2.).abs() < 1e-10);
    }
    #[test]
    fn shaping_is_not_character_summation() {
        let o = Options::default();
        assert!(measure("ffi", 20., o).unwrap().glyphs.len() < 3);
        assert!(
            measure("AV", 20., o).unwrap().width
                < measure(
                    "AV",
                    20.,
                    Options {
                        disable_kerning: true,
                        ..o
                    }
                )
                .unwrap()
                .width
        );
        let a = measure("Tiếng Việt", 20., o).unwrap();
        let b = measure("Tie\u{0302}\u{0301}ng Vie\u{0323}\u{0302}t", 20., o).unwrap();
        assert!((a.width - b.width).abs() < 1e-10);
        assert_eq!(a.missing_glyphs, 0);
        let arabic = measure("سلام", 20., Options { rtl: true, ..o }).unwrap();
        assert_eq!(
            arabic.font_ascent,
            measure("Hello", 20., o).unwrap().font_ascent
        );
        assert!(arabic.glyphs.len() < 4);
        assert_eq!(arabic.missing_glyphs, 0);
        assert!(
            arabic
                .glyphs
                .windows(2)
                .all(|v| v[0].cluster >= v[1].cluster)
        );
        assert!(arabic.glyphs.iter().all(|g| g.font == 4));
    }
    #[test]
    fn malformed_unicode_shaping_smoke_stays_finite_and_bounded() {
        let alphabet: Vec<char> = "ab\u{0301}\u{0323}αЖسلام\u{200d}\u{200c}\u{202a}\u{202c}\u{2067}\u{2069}\u{fe0f}😀中文 ()".chars().collect();
        let mut seed = 0x726f6f6b_u64;
        for n in 0..2000 {
            let text: String = (0..n % 96)
                .map(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    alphabet[(seed >> 32) as usize % alphabet.len()]
                })
                .collect();
            let m = measure(
                &text,
                17.25,
                Options {
                    rtl: n % 2 == 0,
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(
                m.width.is_finite()
                    && m.width >= 0.
                    && m.left.is_finite()
                    && m.right.is_finite()
                    && m.ascent.is_finite()
                    && m.descent.is_finite()
            );
            assert!(m.glyphs.len() <= MAX_GLYPHS);
            assert!(
                m.glyphs.iter().all(|g| text.is_char_boundary(g.cluster)
                    && g.x.is_finite()
                    && g.y.is_finite())
            );
        }
    }
    #[test]
    fn fonts_bidi_missing_and_bounds() {
        let o = Options::default();
        assert_ne!(
            measure("Hello", 20., o).unwrap().width,
            measure("Hello", 20., Options { bold: true, ..o })
                .unwrap()
                .width
        );
        assert!(measure("中文", 20., o).unwrap().missing_glyphs > 0);
        let bidi = measure("abc سلام 123", 20., o).unwrap();
        assert_eq!(bidi.missing_glyphs, 0);
        assert!(bidi.width > 0.);
        for g in bidi.glyphs {
            assert!(g.cluster < "abc سلام 123".len());
            assert!(g.x.is_finite() && g.y.is_finite() && g.advance.is_finite());
            assert_ne!(g.id, 0);
        }
        assert!(measure(&"x".repeat(MAX_CHARACTERS + 1), 16., o).is_err());
        assert!(measure(&"aα".repeat(MAX_RUNS), 16., o).is_err());
        for size in [0., -1., f64::NAN, f64::INFINITY, 4097.] {
            assert!(measure("a", size, o).is_err());
        }
    }
}

#[cfg(test)]
mod latin_tests {
    use super::*;

    fn verify(text: &str, options: Options) {
        let size = 15.375;
        let full = BreakAdvances::new(text, size, options).unwrap();
        let compact = BreakAdvances::compact(text, size, options).unwrap();
        assert_eq!(full.boundaries, compact.boundaries, "{text:?} {options:?}");
        let BreakData::Glyphs(g) = full.data else {
            panic!()
        };
        let BreakData::Units(u) = compact.data else {
            panic!()
        };
        assert_eq!(g.len(), u.len());
        for (item, unit) in g.iter().zip(u.iter()) {
            assert_eq!(
                item.advance,
                f64::from(*unit) * compact.scale,
                "{text:?} {options:?}"
            );
        }
        let (metrics, n) = measure_impl(text, size, options, None, false).unwrap();
        assert_eq!(
            (metrics.width, n),
            advance_count(text, size, options, None).unwrap(),
            "{text:?} {options:?}"
        );
    }

    #[test]
    fn latin_ligatures_match_full_shaping_with_neighbor_tokens() {
        let mut covered = 0;
        for face in 0..4 {
            let options = Options {
                bold: face & 1 != 0,
                italic: face & 2 != 0,
                ..Default::default()
            };
            for text in ["office", "open file", "flow", "staff", "afflict"] {
                assert!(BreakAdvances::latin(text, face, 15.375).is_some(), "{text}");
                verify(text, options);
            }
            for ligature in latin_tokens::LIGATURES {
                for left in b' '..=b'~' {
                    for right in b' '..=b'~' {
                        let mut input = [0; 7];
                        input[..2].copy_from_slice(&[b'A', left]);
                        input[2..2 + ligature.len()].copy_from_slice(ligature);
                        input[2 + ligature.len()..4 + ligature.len()]
                            .copy_from_slice(&[right, b'V']);
                        let text = std::str::from_utf8(&input[..4 + ligature.len()]).unwrap();
                        covered += usize::from(BreakAdvances::latin(text, face, 15.375).is_some());
                        verify(text, options);
                    }
                }
            }
            for text in [
                "fffifflffffiffl",
                "fill file affine off flap",
                "a ffiligature AV fL fl",
                "f",
            ] {
                verify(text, options);
            }
        }
        assert!(covered > 175_000);
    }

    #[test]
    fn latin_pairs_match_shaper_at_every_boundary() {
        for face in 0..4 {
            let options = Options {
                bold: face & 1 != 0,
                italic: face & 2 != 0,
                ..Default::default()
            };
            for a in b' '..=b'~' {
                for b in b' '..=b'~' {
                    verify(std::str::from_utf8(&[b'A', a, b, b'V']).unwrap(), options);
                }
            }
            for text in [
                "fi fl ff ffi ffl office",
                "AVATAR VA-1.5 / python (FAQ)!",
                "lower ij IT",
                "Ti À é ø",
                "AV\u{2014}ij",
            ] {
                verify(text, options);
            }
        }
    }

    #[test]
    fn non_letter_ascii_pairs_match_full_shaper_bit_for_bit() {
        let non_letters: Vec<u8> = (b' '..=b'~').filter(|b| !b.is_ascii_alphabetic()).collect();
        for face in 0..4 {
            let options = Options {
                bold: face & 1 != 0,
                italic: face & 2 != 0,
                ..Default::default()
            };
            for &a in &non_letters {
                let single = [a];
                let s = std::str::from_utf8(&single).unwrap();
                let (m, n) = measure_impl(s, 15.375, options, None, false).unwrap();
                assert_eq!(
                    (m.width, n),
                    advance_count(s, 15.375, options, None).unwrap(),
                    "single {s:?} face={face}"
                );
                for &b in &non_letters {
                    let pair = [a, b];
                    let s = std::str::from_utf8(&pair).unwrap();
                    let (m, n) = measure_impl(s, 15.375, options, None, false).unwrap();
                    assert_eq!(
                        (m.width, n),
                        advance_count(s, 15.375, options, None).unwrap(),
                        "pair {s:?} face={face}"
                    );
                }
            }
        }
    }
}
