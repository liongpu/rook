//! Bounded original normal-flow layout over the native DOM/CSS and real fonts.
//! No IO, JS callbacks or OS authority. The CPU paint module allocates bounded pixels.
//! Unsupported formatting modes fail
//! explicitly instead of manufacturing a browser geometry result.
mod flex;
mod generated;
use generated::{GeneratedStyles, RenderTree};
mod grid;
mod inline;
mod intrinsic;
mod list;
mod mask;
pub use mask::MaskBitmap;
mod positioned;
pub mod raster;
mod replaced;
mod stacking;
mod sticky;
pub mod svg;
mod table;
mod text_transform;
pub mod vector;
pub mod view;
pub mod widgets;
use rook_dom::{Document, FlatTree, Kind, Namespace, NodeId, ResolvedStyleIdentity, Styles};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap},
    rc::Rc,
    time::Instant,
};
pub type Result<T> = std::result::Result<T, String>;
pub const MAX_WORK: usize = 4_000_000;
pub const MAX_GLYPHS: usize = 65_536;
pub const MAX_FRAGMENTS: usize = 16_384;
pub const MAX_LINES: usize = 4096;
pub const MAX_SHAPED_BYTES: usize = 4 * 1024 * 1024;
// Eight short shaped runs use at most 256 glyphs each plus boundary
// offsets, source and keys. Reserve space within the existing 256 KiB.
const MAX_ADVANCE_CACHE_BYTES: usize = 256 * 1024 - 8 * 14 * 1024;
const MAX_METRICS_CACHE_BYTES: usize = 256 * 1024;
const MAX_CACHED_SHAPING_TEXT: usize = 256;
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Rect {
    pub fn offset(self, x: f64, y: f64) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            ..self
        }
    }
    pub fn contains(self, x: f64, y: f64) -> bool {
        self.width > 0.
            && self.height > 0.
            && x >= self.x
            && y >= self.y
            && x < self.x + self.width
            && y < self.y + self.height
    }
}
#[derive(Clone, Copy, Debug, Default)]
struct Margin {
    positive: f64,
    negative: f64,
}
impl Margin {
    fn new(v: f64) -> Self {
        Self {
            positive: v.max(0.),
            negative: v.min(0.),
        }
    }
    fn merge(self, b: Self) -> Self {
        Self {
            positive: self.positive.max(b.positive),
            negative: self.negative.min(b.negative),
        }
    }
    fn value(self) -> f64 {
        self.positive + self.negative
    }
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Font {
    size: f64,
    height: f64,
    ascent: f64,
    descent: f64,
    baseline: f64,
    options: rook_font::Options,
    features: Option<std::rc::Rc<rook_font::Features>>,
}
#[derive(Clone, Debug)]
struct Style {
    shared: Rc<SharedStyle>,
    transform: text_transform::Transform,
}
type StyleValues = BTreeMap<String, String>;
const PADDING: [&str; 4] = [
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
];
const MARGINS: [&str; 4] = ["margin-top", "margin-right", "margin-bottom", "margin-left"];

// A span needs only a reference to its formatting and a node-local transform.
// Resolve fixed edges once per interned style. Percentages and calc() still
// consult the actual containing block, including during intrinsic sizing.
#[derive(Debug)]
struct SharedStyle {
    values: Rc<StyleValues>,
    font: Font,
    padding: Option<[f64; 4]>,
    border: [f64; 4],
    margins: Option<[f64; 4]>,
    ordinary_text: bool,
    visible: bool,
    static_position: bool,
    inline: bool,
    normal_space: bool,
    untransformed: bool,
}
impl SharedStyle {
    fn new(values: Rc<StyleValues>, font: Font) -> Rc<Self> {
        let get = |k: &str| values.get(k).map(String::as_str).unwrap_or("");
        let fixed = |names: [&str; 4]| {
            let mut result = [0.; 4];
            for (out, name) in result.iter_mut().zip(names) {
                *out = get(name).strip_suffix("px")?.parse::<f64>().ok()?;
            }
            Some(result)
        };
        Rc::new(Self {
            padding: fixed(PADDING).map(|v| v.map(|n| n.max(0.))),
            margins: fixed(MARGINS),
            border: [
                "border-top-width",
                "border-right-width",
                "border-bottom-width",
                "border-left-width",
            ]
            .map(|name| length(get(name), None).unwrap_or(0.).max(0.)),
            visible: get("visibility") == "visible",
            static_position: get("position") == "static",
            inline: get("display") == "inline",
            normal_space: get("white-space") == "normal",
            untransformed: get("text-transform") == "none",
            ordinary_text: get("font-variant-caps") == "normal"
                && get("font-variation-settings") == "normal",
            values,
            font,
        })
    }
}
impl std::ops::Deref for Style {
    type Target = SharedStyle;
    fn deref(&self) -> &Self::Target {
        &self.shared
    }
}
impl Style {
    #[inline]
    fn get(&self, k: &str) -> &str {
        match k {
            "visibility" if self.visible => "visible",
            "position" if self.static_position => "static",
            "display" if self.inline => "inline",
            "white-space" if self.normal_space => "normal",
            _ => self.values.get(k).map(String::as_str).unwrap_or(""),
        }
    }
    fn length(&self, k: &str, base: Option<f64>) -> Option<f64> {
        length(self.get(k), base)
    }
    fn padding(&self, width: Option<f64>) -> [f64; 4] {
        self.shared
            .padding
            .unwrap_or_else(|| PADDING.map(|name| self.length(name, width).unwrap_or(0.).max(0.)))
    }
    fn margins(&self, width: Option<f64>) -> [f64; 4] {
        self.shared
            .margins
            .unwrap_or_else(|| MARGINS.map(|name| self.length(name, width).unwrap_or(0.)))
    }
    fn border_widths(&self) -> [f64; 4] {
        self.border
    }
}
fn combine_edges(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    std::array::from_fn(|i| a[i] + b[i])
}
fn length(s: &str, base: Option<f64>) -> Option<f64> {
    if s.starts_with("calc(") {
        rook_css::resolve_calc(s, base)
    } else if let Some(s) = s.strip_suffix("px") {
        s.parse().ok()
    } else if let Some(s) = s.strip_suffix('%') {
        s.parse::<f64>().ok().zip(base).map(|(n, b)| n * b / 100.)
    } else {
        None
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct BoxMetrics {
    pub border: Rect,
    pub content: Rect,
    pub padding: [f64; 4],
    pub border_widths: [f64; 4],
}
impl BoxMetrics {
    pub fn padding_box(self) -> Rect {
        let [top, right, bottom, left] = self.padding;
        Rect {
            x: self.content.x - left,
            y: self.content.y - top,
            width: self.content.width + left + right,
            height: self.content.height + top + bottom,
        }
    }
}
#[derive(Debug)]
pub struct TextRun {
    pub node: NodeId,
    pub text: String,
    pub x: f64,
    pub baseline: f64,
    pub size: f64,
    pub glyphs: Vec<rook_font::Glyph>,
    ink: Option<Rect>,
    pub color: String,
    pub visible: bool,
    pub clip: Option<Rect>,
    inside_marker: bool,
    marker_symbol: Option<list::Symbol>,
}
impl TextRun {
    fn ink_bounds(metrics: &rook_font::Metrics) -> Option<Rect> {
        // Relative to the run origin. Use a conservative pixel margin for float rounding.
        metrics.has_ink.then_some(Rect {
            x: -metrics.left - 1.,
            y: -metrics.ascent - 1.,
            width: metrics.left + metrics.right + 2.,
            height: metrics.ascent + metrics.descent + 2.,
        })
    }
}
#[derive(Debug)]
pub struct ImageRun {
    pub node: NodeId,
    pub rect: Rect,
    pub bitmap: std::sync::Arc<rook_image::Bitmap>,
}
#[derive(Debug)]
pub struct VectorRun {
    pub node: NodeId,
    pub rect: Rect,
    pub data: std::sync::Arc<vector::Vector>,
}
#[derive(Debug, Default)]
pub struct Scene {
    flat: RenderTree,
    grid_paint_order: BTreeMap<NodeId, Vec<NodeId>>,
    anchors: BTreeMap<NodeId, positioned::Anchor>,
    layers: stacking::Layers,
    pub rects: BTreeMap<NodeId, Vec<Rect>>,
    overflow_rects: Vec<Option<Rect>>,
    geometry_only: BTreeMap<NodeId, Vec<usize>>,
    inline_borders: BTreeMap<NodeId, Vec<(Rect, [f64; 4])>>,
    table_wrappers: BTreeMap<NodeId, Rect>,
    collapsed_box_borders: std::collections::BTreeSet<NodeId>,
    collapsed_borders: BTreeMap<NodeId, Vec<table::BorderRun>>,
    pub boxes: BTreeMap<NodeId, BoxMetrics>,
    scroll_styles: BTreeMap<NodeId, view::ScrollStyle>,
    sticky_boxes: BTreeMap<NodeId, sticky::Sticky>,
    paint_styles: BTreeMap<NodeId, Result<raster::PaintStyle>>,
    masks: BTreeMap<NodeId, mask::MaskStyle>,
    style_key: Option<(u64, u64, rook_css::Environment)>,
    pub text: Vec<TextRun>,
    pub width: f64,
    pub height: f64,
    hits: Vec<(NodeId, Rect)>,
    pub shaped_bytes: usize,
    pub lines: usize,
    pub images: Vec<ImageRun>,
    pub vectors: Vec<VectorRun>,
    pub widgets: Vec<widgets::Widget>,
    pub non_pointer: std::collections::BTreeSet<NodeId>,
}
impl Scene {
    // Preserve the left-to-right fragment union used by View. Do not
    // combine child overflow until every fragment of this node is known.
    fn add_overflow(&mut self, id: NodeId, rect: Rect) -> Result<()> {
        let slot = self
            .overflow_rects
            .get_mut(id)
            .ok_or("invalid overflow node")?;
        *slot = Some(slot.map_or(rect, |old| old.union(rect)));
        Ok(())
    }

    fn scroll_parent(&self, doc: &Document, id: NodeId) -> Result<Option<NodeId>> {
        Ok(match self.anchors.get(&id) {
            Some(positioned::Anchor::Block(parent)) => Some(*parent),
            Some(positioned::Anchor::Viewport) => None,
            None => self.flat.parent(doc, id)?,
        })
    }
    pub fn retained_bytes(&self) -> usize {
        self.flat.retained_bytes()
            + self.overflow_rects.capacity() * std::mem::size_of::<Option<Rect>>()
            + self.layers.retained_bytes()
            + self.anchors.len() * (std::mem::size_of::<positioned::Anchor>() + 128)
            + self
                .grid_paint_order
                .values()
                .map(|order| order.capacity() * std::mem::size_of::<NodeId>() + 128)
                .sum::<usize>()
            + self
                .rects
                .values()
                .map(|r| r.capacity() * std::mem::size_of::<Rect>() + 128)
                .sum::<usize>()
            + self
                .geometry_only
                .values()
                .map(|v| v.capacity() * std::mem::size_of::<usize>() + 128)
                .sum::<usize>()
            + self
                .inline_borders
                .values()
                .map(|b| b.capacity() * std::mem::size_of::<(Rect, [f64; 4])>() + 128)
                .sum::<usize>()
            + self.boxes.len() * (std::mem::size_of::<BoxMetrics>() + 128)
            + self.scroll_styles.len() * (std::mem::size_of::<view::ScrollStyle>() + 128)
            + self
                .sticky_boxes
                .values()
                .map(sticky::Sticky::retained_bytes)
                .sum::<usize>()
            + self
                .masks
                .values()
                .map(mask::MaskStyle::retained_bytes)
                .sum::<usize>()
            + self
                .paint_styles
                .values()
                .map(raster::retained_style_bytes)
                .sum::<usize>()
            + self.table_wrappers.len() * (std::mem::size_of::<Rect>() + 128)
            + self.collapsed_box_borders.len() * (std::mem::size_of::<NodeId>() + 64)
            + self
                .collapsed_borders
                .values()
                .map(|runs| runs.capacity() * std::mem::size_of::<table::BorderRun>() + 128)
                .sum::<usize>()
            + self.hits.capacity() * std::mem::size_of::<(NodeId, Rect)>()
            + self.text.capacity() * std::mem::size_of::<TextRun>()
            + self.images.capacity() * std::mem::size_of::<ImageRun>()
            + self.widgets.capacity() * std::mem::size_of::<widgets::Widget>()
            + self.non_pointer.len() * (std::mem::size_of::<NodeId>() + 64)
            + self
                .vectors
                .iter()
                .map(|v| v.data.retained + 256)
                .sum::<usize>()
            + self
                .text
                .iter()
                .map(|t| {
                    t.text.capacity()
                        + t.color.capacity()
                        + t.glyphs.capacity() * std::mem::size_of::<rook_font::Glyph>()
                })
                .sum::<usize>()
    }
    pub fn bounds(&self, id: NodeId) -> Rect {
        let Some(rects) = self.rects.get(&id) else {
            return Rect::default();
        };
        if rects.iter().all(|r| r.width == 0. || r.height == 0.) {
            return rects.first().copied().unwrap_or_default();
        }
        let mut meaningful = rects.iter().filter(|r| r.width != 0. || r.height != 0.);
        let Some(first) = meaningful.next() else {
            return Rect::default();
        };
        meaningful.fold(*first, |a, b| {
            let x = a.x.min(b.x);
            let y = a.y.min(b.y);
            Rect {
                x,
                y,
                width: (a.x + a.width).max(b.x + b.width) - x,
                height: (a.y + a.height).max(b.y + b.height) - y,
            }
        })
    }
    fn paint_rects(&self, id: NodeId) -> impl Iterator<Item = &Rect> {
        let excluded = self.geometry_only.get(&id);
        self.rects
            .get(&id)
            .into_iter()
            .flatten()
            .enumerate()
            .filter(move |(i, _)| excluded.is_none_or(|indices| indices.binary_search(i).is_err()))
            .map(|(_, rect)| rect)
    }
    pub fn hit(&self, x: f64, y: f64) -> Option<NodeId> {
        self.hits.iter().rev().find_map(|(id, r)| {
            (!self.non_pointer.contains(id) && r.contains(x, y)).then_some(self.flat.origin(*id))
        })
    }
}
type BreakRun = (String, ShapingFont, Option<Rc<rook_font::BreakAdvances>>);

#[derive(Default)]
struct Budget {
    deadline: Option<Instant>,
    work: usize,
    shaped: usize,
    glyphs: usize,
    fragments: usize,
    lines: usize,
    break_runs: std::collections::VecDeque<BreakRun>,
    scroll_only: bool,
    widths: WidthCache,
    metrics: HashMap<ShapingFont, HashMap<String, rook_font::Metrics>>,
    metrics_cache_bytes: usize,
}

/// Widths are pure functions of text and exact pinned font settings.
/// This cache never stores DOM or style handles.
#[derive(Default)]
struct WidthCache {
    runs: HashMap<ShapingFont, HashMap<String, Rc<rook_font::BreakAdvances>>>,
    run_bytes: usize,
    advances: HashMap<ShapingFont, HashMap<String, (f64, usize)>>,
    bytes: usize,
}

#[derive(Clone, Eq, PartialEq, Hash)]
struct ShapingFont {
    size: u64,
    options: rook_font::Options,
    features: Option<Rc<rook_font::Features>>,
}

impl ShapingFont {
    fn cache_key(text: &str, font: &Font, options: rook_font::Options) -> Option<Self> {
        (text.len() <= MAX_CACHED_SHAPING_TEXT).then(|| Self {
            size: font.size.to_bits(),
            options,
            features: font.features.clone(),
        })
    }
}

fn check_deadline(deadline: Option<Instant>) -> Result<()> {
    if deadline.is_some_and(|end| Instant::now() >= end) {
        return Err("execution deadline exceeded".into());
    }
    Ok(())
}

impl Budget {
    fn work(&mut self, n: usize) -> Result<()> {
        // Poll on crossings, including a single large charge. Native work
        // cannot be interrupted by V8's termination request.
        let previous = self.work;
        self.work = self.work.saturating_add(n);
        if self.work / 256 != previous / 256 {
            check_deadline(self.deadline)?;
        }
        if self.work > MAX_WORK {
            return Err("layout work budget exceeded".into());
        }
        Ok(())
    }
    fn charge_shaping(&mut self, text: &str) -> Result<()> {
        self.shaped = self.shaped.saturating_add(text.len().max(1));
        if self.shaped > MAX_SHAPED_BYTES {
            return Err("layout shaping work budget exceeded".into());
        }
        Ok(())
    }
    // The short FIFO determines when to charge a complete span, even on
    // reuse. Scroll-only runs share the normal metrics cache's byte cap.
    fn break_run(
        &mut self,
        span: &str,
        key: &ShapingFont,
        font: &Font,
    ) -> Option<Rc<rook_font::BreakAdvances>> {
        if !self.scroll_only {
            return rook_font::BreakAdvances::new(span, font.size, font.options).map(Rc::new);
        }
        if let Some(run) = self.widths.runs.get(key).and_then(|runs| runs.get(span)) {
            return Some(run.clone());
        }
        let run = Rc::new(rook_font::BreakAdvances::compact(
            span,
            font.size,
            font.options,
        )?);
        let bytes = span.len()
            + run.retained_bytes()
            + 128
            + 128 * usize::from(!self.widths.runs.contains_key(key));
        if self.metrics_cache_bytes + self.widths.run_bytes + bytes <= MAX_METRICS_CACHE_BYTES {
            self.widths.run_bytes += bytes;
            self.widths
                .runs
                .entry(key.clone())
                .or_default()
                .insert(span.into(), run.clone());
        }
        Some(run)
    }

    fn break_advance(&mut self, span: &str, start: usize, end: usize, font: &Font) -> Result<f64> {
        let text = &span[start..end];
        if span.len() >= 12
            && font.features.is_none()
            && let Some(key) = ShapingFont::cache_key(span, font, font.options)
            && text.bytes().any(|b| b.is_ascii_alphabetic())
        {
            // Keep the last few runs so line placement reuses exactly the
            // same shaping as the width probes. Text and font must both match.
            let index = match self
                .break_runs
                .iter()
                .position(|(saved, k, _)| *k == key && saved == span)
            {
                Some(index) => index,
                None => {
                    self.charge_shaping(span)?;
                    let advances = self.break_run(span, &key, font);
                    if self.break_runs.len() == 8 {
                        self.break_runs.pop_back();
                    }
                    self.break_runs.push_front((span.into(), key, advances));
                    0
                }
            };
            if let Some(width) = self.break_runs[index]
                .2
                .as_ref()
                .and_then(|run| run.advance(start, end))
            {
                self.charge_shaping(text)?;
                return Ok((width * 64.).ceil() / 64.);
            }
        }
        self.advance(text, font)
    }
    fn line_metrics(
        &mut self,
        span: &str,
        start: usize,
        end: usize,
        font: &Font,
        rtl: bool,
    ) -> Result<rook_font::Metrics> {
        let text = &span[start..end];
        if self.scroll_only {
            let from_run = (!rtl && span.len() >= 12 && font.features.is_none())
                .then(|| ShapingFont::cache_key(span, font, font.options))
                .flatten()
                .and_then(|key| {
                    self.break_runs
                        .iter()
                        .find(|(saved, k, _)| *k == key && saved == span)
                })
                .and_then(|(_, _, run)| run.as_ref()?.advance_count(start, end));
            let (width, count) = if let Some((w, n)) = from_run {
                self.charge_shaping(text)?;
                ((w * 64.).ceil() / 64., n)
            } else {
                self.advance_count(
                    text,
                    font,
                    rook_font::Options {
                        rtl,
                        ..font.options
                    },
                )?
            };
            self.glyphs += count;
            if self.glyphs > MAX_GLYPHS {
                return Err("layout glyph limit exceeded".into());
            }
            return Ok(rook_font::Metrics {
                width,
                ..Default::default()
            });
        }
        if !rtl
            && span.len() >= 12
            && font.features.is_none()
            && let Some(key) = ShapingFont::cache_key(span, font, font.options)
            && text.bytes().any(|b| b.is_ascii_alphabetic())
            && let Some((_, _, Some(run))) = self
                .break_runs
                .iter()
                .find(|(saved, k, _)| *k == key && saved == span)
            && let Some(mut m) = run.measure(start, end)
        {
            self.charge_shaping(text)?;
            m.width = (m.width * 64.).ceil() / 64.;
            return Ok(m);
        }
        self.shape(text, font, rtl)
    }
    fn advance(&mut self, text: &str, font: &Font) -> Result<f64> {
        Ok(self.advance_count(text, font, font.options)?.0)
    }
    fn advance_count(
        &mut self,
        text: &str,
        font: &Font,
        options: rook_font::Options,
    ) -> Result<(f64, usize)> {
        self.charge_shaping(text)?;
        // A scroll measurement can outlive the style table. Avoid retaining
        // page-defined feature lists in that cache.
        let key = if self.scroll_only && font.features.is_some() {
            None
        } else {
            ShapingFont::cache_key(text, font, options)
        };
        if let Some(&width) = key
            .as_ref()
            .and_then(|k| self.widths.advances.get(k))
            .and_then(|m| m.get(text))
        {
            return Ok(width);
        }
        let (width, count) =
            rook_font::advance_count(text, font.size, options, font.features.as_deref())?;
        let result = ((width * 64.).ceil() / 64., count);
        if let Some(key) = key {
            let bytes =
                text.len() + 104 + 128 * usize::from(!self.widths.advances.contains_key(&key));
            if self.widths.bytes + bytes <= MAX_ADVANCE_CACHE_BYTES {
                self.widths.bytes += bytes;
                self.widths
                    .advances
                    .entry(key)
                    .or_default()
                    .insert(text.into(), result);
            }
        }
        Ok(result)
    }
    fn shape(&mut self, text: &str, font: &Font, rtl: bool) -> Result<rook_font::Metrics> {
        self.charge_shaping(text)?;
        let options = rook_font::Options {
            rtl,
            ..font.options
        };
        let key = ShapingFont::cache_key(text, font, options);
        if let Some(metrics) = key
            .as_ref()
            .and_then(|key| self.metrics.get(key))
            .and_then(|measurements| measurements.get(text))
        {
            return Ok(metrics.clone());
        }
        let mut m = match &font.features {
            Some(features) => features.measure(text, font.size, options)?,
            None => rook_font::measure(text, font.size, options)?,
        };
        m.width = (m.width * 64.).ceil() / 64.;
        if let Some(key) = key {
            let bytes = text.len()
                + m.glyphs.capacity() * std::mem::size_of::<rook_font::Glyph>()
                + std::mem::size_of::<rook_font::Metrics>()
                + 96
                + 128 * usize::from(!self.metrics.contains_key(&key));
            if self.metrics_cache_bytes + self.widths.run_bytes + bytes <= MAX_METRICS_CACHE_BYTES {
                self.metrics_cache_bytes += bytes;
                self.metrics
                    .entry(key)
                    .or_default()
                    .insert(text.into(), m.clone());
            }
        }
        Ok(m)
    }
    fn rect(&mut self) -> Result<()> {
        self.fragments += 1;
        if self.fragments > MAX_FRAGMENTS {
            return Err("layout fragment limit exceeded".into());
        }
        Ok(())
    }
}
struct Fragment {
    id: NodeId,
    rect: Rect,
    visible: bool,
    kind: FragmentKind,
}
#[derive(PartialEq)]
enum FragmentKind {
    Normal,
    GeometryOnly,
    HitOnly,
    InlineBorder([f64; 4]),
}
struct Tree {
    id: NodeId,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    border_override: Option<Rect>,
    content: Rect,
    padding: [f64; 4],
    border_widths: [f64; 4],
    before: Margin,
    position_before: Margin,
    after: Margin,
    through: bool,
    visible: bool,
    children: Vec<Tree>,
    fragments: Vec<Fragment>,
    text: Vec<TextRun>,
    baseline: Option<f64>,
    first_baseline: Option<f64>,
    image: Option<std::sync::Arc<rook_image::Bitmap>>,
    vector: Option<std::sync::Arc<vector::Vector>>,
    widget: Option<widgets::Widget>,
}
#[derive(Clone, Copy, Default)]
struct Sizing<'a> {
    width: Option<f64>,
    height: Option<f64>,
    item: bool,
    content_height: bool,
    unconstrained_height: bool,
    table_part: bool,
    collapsed_cell_borders: Option<&'a [f64; 4]>,
    positioned: bool,
}
type FeatureCache = BTreeMap<[String; 5], Rc<rook_font::Features>>;
// The DOM arena is fixed for a build. Keep generated IDs in their own
// range so a single pseudo-element never expands a short page to MAX_NODES.
struct StyleCache {
    nodes: Vec<Option<Style>>,
    generated: Vec<Option<Style>>,
}
impl StyleCache {
    fn new(nodes: usize) -> Self {
        Self {
            nodes: vec![None; nodes],
            generated: Vec::new(),
        }
    }
    fn get(&self, id: NodeId) -> Option<&Style> {
        if id < rook_dom::MAX_NODES {
            self.nodes.get(id)?.as_ref()
        } else {
            self.generated.get(id - rook_dom::MAX_NODES)?.as_ref()
        }
    }
    fn insert(&mut self, id: NodeId, style: Style) {
        if id < rook_dom::MAX_NODES {
            self.nodes[id] = Some(style);
        } else {
            let index = id - rook_dom::MAX_NODES;
            if index >= self.generated.len() {
                self.generated.resize(index + 1, None);
            }
            self.generated[index] = Some(style);
        }
    }
    fn values(&self) -> impl Iterator<Item = &Style> {
        self.nodes.iter().chain(&self.generated).flatten()
    }
}

struct Builder<'a> {
    flat: RenderTree,
    doc: &'a Document,
    styles: &'a mut Styles,
    generated: GeneratedStyles,
    budget: Budget,
    viewport: rook_css::Environment,
    style_cache: StyleCache,
    shared_styles: HashMap<rook_dom::LonghandKey, Rc<SharedStyle>>,
    cascade: rook_dom::LayoutCascade,
    resolved_styles: HashMap<ResolvedStyleIdentity, Rc<SharedStyle>>,
    font_features: FeatureCache,
    grid_paint_order: BTreeMap<NodeId, Vec<NodeId>>,
    positioned: BTreeMap<NodeId, Vec<positioned::Pending>>,
    anchors: BTreeMap<NodeId, positioned::Anchor>,
    collapsed_box_borders: std::collections::BTreeSet<NodeId>,
    collapsed_borders: BTreeMap<NodeId, Vec<table::BorderRun>>,
    style_bytes: usize,
    intrinsic_cache: BTreeMap<NodeId, (f64, f64)>,
    list_ordinals: BTreeMap<NodeId, i32>,
    images: &'a BTreeMap<NodeId, std::sync::Arc<rook_image::Bitmap>>,
}
fn unsupported(detail: &str) -> String {
    format!("NotSupportedError: layout {detail} is not implemented")
}
fn coordinate(n: f64) -> Result<f64> {
    if !n.is_finite() || n.abs() > 10_000_000. {
        Err("layout coordinate limit exceeded".into())
    } else {
        Ok(n)
    }
}
fn charge_style(used: &mut usize, cascade: &rook_dom::LayoutCascade, bytes: usize) -> Result<()> {
    *used = used.saturating_add(bytes);
    if used.saturating_add(cascade.retained_bytes()) > 16 * 1024 * 1024 {
        return Err("layout style memory budget exceeded".into());
    }
    Ok(())
}
impl Builder<'_> {
    fn charge_style_bytes(&mut self, bytes: usize) -> Result<()> {
        charge_style(&mut self.style_bytes, &self.cascade, bytes)
    }

    fn style(&mut self, id: NodeId) -> Result<Style> {
        if let Some(s) = self.style_cache.get(id) {
            return Ok(s.clone());
        }
        // Each node keeps its own transform, whose locale depends on the DOM.
        self.charge_style_bytes(std::mem::size_of::<(NodeId, Style)>() + 128)?;
        let shared = {
            let resolved = match self.generated.take(id) {
                Some(v) => v,
                None => self
                    .styles
                    .layout_properties(self.doc, id, &mut self.cascade)?,
            };
            self.charge_style_bytes(0)?;
            let identity = resolved.identity();
            if let Some(style) = self.resolved_styles.get(&identity) {
                style.clone()
            } else {
                self.charge_style_bytes(
                    std::mem::size_of::<(ResolvedStyleIdentity, Rc<SharedStyle>)>() + 128,
                )?;
                let style = self.intern_style(&resolved)?;
                self.resolved_styles.insert(identity, style.clone());
                style
            }
        };
        let values = &shared.values;
        self.budget.work(values.len())?;
        let transform = if shared.untransformed
            || values
                .get("display")
                .is_some_and(|display| display == "none")
        {
            text_transform::Transform::default()
        } else {
            text_transform::Transform::new(
                values.get("text-transform").map_or("", String::as_str),
                self.doc,
                self.flat.origin(id),
                &mut self.budget,
            )?
        };
        let style = Style { shared, transform };
        self.style_cache.insert(id, style.clone());
        Ok(style)
    }

    fn intern_style(&mut self, resolved: &rook_dom::ResolvedProperties) -> Result<Rc<SharedStyle>> {
        use std::collections::hash_map::Entry;
        let entry = match self.shared_styles.entry(resolved.longhand_key()) {
            Entry::Occupied(e) => return Ok(e.get().clone()),
            Entry::Vacant(e) => e,
        };
        let values = resolved.shared_values();
        let entries_bytes = values
            .iter()
            .map(|(key, value)| key.capacity() + value.capacity() + 96)
            .sum::<usize>();
        charge_style(
            &mut self.style_bytes,
            &self.cascade,
            entries_bytes + std::mem::size_of::<(StyleValues, SharedStyle)>() + 128,
        )?;
        let font = if values
            .get("display")
            .is_some_and(|display| display == "none")
        {
            Font::default()
        } else {
            Self::style_font(&values, &mut self.font_features)?
        };
        let shared = SharedStyle::new(values, font);
        entry.insert(shared.clone());
        Ok(shared)
    }

    fn style_font(values: &StyleValues, font_features: &mut FeatureCache) -> Result<Font> {
        let get = |k: &str| values.get(k).map(String::as_str).unwrap_or("");
        let size = length(get("font-size"), None).unwrap_or(16.);
        if !(0.0..=4096.).contains(&size) || !size.is_finite() {
            return Err("layout font size limit exceeded".into());
        }
        let mut arabic = false;
        let tokens = rook_css::tokenize(get("font-family"))?;
        for family in tokens.split(|t| t.kind == rook_css::Kind::Comma) {
            let n = family
                .iter()
                .filter_map(|t| match &t.kind {
                    rook_css::Kind::Ident(n) | rook_css::Kind::String(n) => Some(n.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
                .to_ascii_lowercase();
            if n == "noto sans arabic" {
                arabic = true;
                break;
            }
            if matches!(
                n.as_str(),
                "noto sans"
                    | "serif"
                    | "sans-serif"
                    | "monospace"
                    | "system-ui"
                    | "cursive"
                    | "fantasy"
            ) {
                break;
            }
        }
        let options = rook_font::Options {
            bold: get("font-weight").parse::<f64>().unwrap_or(400.) > 500.,
            italic: get("font-style") != "normal",
            arabic,
            rtl: get("direction") == "rtl",
            disable_kerning: get("font-kerning") == "none",
        };
        let shaping = [
            get("font-kerning"),
            get("font-variant-ligatures"),
            get("font-variant-numeric"),
            get("font-variant-east-asian"),
            get("font-feature-settings"),
        ];
        let features = if shaping == ["auto", "normal", "normal", "normal", "normal"] {
            None
        } else {
            let key = shaping.map(str::to_owned);
            Some(match font_features.entry(key) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.get().clone(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let [kerning, ligatures, numeric, east_asian, explicit] = shaping;
                    let tags = rook_css::shaping_features(
                        kerning, ligatures, numeric, east_asian, explicit,
                    )?;
                    entry
                        .insert(std::rc::Rc::new(rook_font::Features::new(tags)?))
                        .clone()
                }
            })
        };
        let m = rook_font::measure("", size.max(0.0001), options)?;
        let ascent = if size == 0. {
            0.
        } else {
            m.font_ascent.round()
        };
        let descent = if size == 0. {
            0.
        } else {
            m.font_descent.round()
        };
        let height = length(get("line-height"), None).unwrap_or(ascent + descent);
        Ok(Font {
            size,
            height,
            ascent,
            descent,
            baseline: ascent + ((height - ascent - descent) / 2.).floor(),
            options,
            features,
        })
    }
    fn block(
        &mut self,
        id: NodeId,
        available: f64,
        containing_height: Option<f64>,
        root: bool,
        containing_rtl: bool,
    ) -> Result<Tree> {
        self.sized_block(
            id,
            available,
            containing_height,
            root,
            containing_rtl,
            Sizing::default(),
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn sized_block(
        &mut self,
        id: NodeId,
        available: f64,
        containing_height: Option<f64>,
        root: bool,
        containing_rtl: bool,
        sizing: Sizing<'_>,
    ) -> Result<Tree> {
        self.budget.work(1)?;
        self.budget.rect()?;
        self.positioned.remove(&id);
        if self.is_replaced(id) {
            return self.replaced(id, available, containing_height, sizing);
        }
        if self.doc.is_html(id, "canvas") {
            return Err(unsupported("block replaced elements"));
        }
        if self.flat.namespace(self.doc, id)? != &Namespace::Html {
            return Err(unsupported("foreign elements"));
        }
        let style = self.style(id)?;
        let display = match (style.get("display"), sizing.item) {
            ("inline" | "inline-block", true) => "block",
            ("inline-grid", true) => "grid",
            ("inline-flex", true) => "flex",
            ("inline-table", true) => "table",
            (display, true) if rook_css::table_display_is_internal(display) => "block",
            (display, _) => display,
        };
        let table = matches!(display, "table" | "inline-table");
        if !matches!(
            display,
            "block"
                | "list-item"
                | "inline-block"
                | "flex"
                | "inline-flex"
                | "grid"
                | "inline-grid"
                | "flow-root"
        ) && !table
            && !(sizing.table_part && matches!(display, "table-cell" | "table-caption"))
        {
            return Err(unsupported(display));
        }
        if style.out_of_flow() && !sizing.positioned {
            return Err(unsupported("out-of-flow positioning"));
        }
        let specified = style.length("width", Some(available));
        let fixed_table = table
            && style.get("table-layout") == "fixed"
            && (specified.is_some() || sizing.width.is_some());
        let grid = if table {
            Some(self.measure_table(id, &style, fixed_table)?)
        } else {
            None
        };
        let collapsed_table = grid.as_ref().and_then(table::Grid::collapsed_widths);
        let collapsed_borders = collapsed_table.or(sizing.collapsed_cell_borders.copied());
        if collapsed_borders.is_some() {
            self.collapsed_box_borders.insert(id);
        }
        let padding = if collapsed_table.is_some() {
            [0.; 4]
        } else {
            style.padding(Some(available))
        };
        let border_widths = collapsed_borders.unwrap_or_else(|| style.border_widths());
        let [top, right, bottom, left_edge] = combine_edges(padding, border_widths);
        let margins = style.margins(Some(available));
        let px = right + left_edge;
        let py = top + bottom;
        let border_box = style.get("box-sizing") == "border-box";
        let content_size = |n: f64, extra: f64| {
            if border_box {
                (n - extra).max(0.)
            } else {
                n.max(0.)
            }
        };
        let atomic = matches!(
            display,
            "inline-block" | "inline-flex" | "inline-grid" | "inline-table"
        );
        let available_content = (available - px - margins[1] - margins[3]).max(0.);
        let natural = if let Some(n) = sizing.width {
            n
        } else if let Some(n) = specified {
            content_size(n, px)
        } else if let Some(grid) = &grid {
            available_content.min(grid.maximum())
        } else if atomic && !sizing.item {
            let (min, max) = self.intrinsic_content(id, &style)?;
            available_content.max(min).min(max)
        } else {
            available_content
        };
        let min = style
            .length("min-width", Some(available))
            .map(|n| content_size(n, px))
            .unwrap_or(0.);
        let max = style
            .length("max-width", Some(available))
            .map(|n| content_size(n, px))
            .unwrap_or(f64::INFINITY);
        let mut width = coordinate(natural.min(max).max(min))?;
        let column_widths = if let Some(grid) = &grid {
            width = width.max(grid.minimum());
            let columns = grid.column_widths(width)?;
            width = coordinate(width.max(grid.occupied_width(&columns)))?;
            columns
        } else {
            Vec::new()
        };
        let mut left = margins[3];
        let remainder = available - width - px - margins[1] - margins[3];
        let auto_left = style.get("margin-left") == "auto";
        let auto_right = style.get("margin-right") == "auto";
        if !atomic && !sizing.item && remainder > 0. && auto_left {
            left += if auto_right {
                remainder / 2.
            } else {
                remainder
            };
        }
        if !atomic
            && !sizing.item
            && containing_rtl
            && (remainder < 0. || !auto_left && !auto_right)
        {
            left += remainder;
        }
        let explicit_height = sizing.height.or_else(|| {
            if sizing.content_height {
                None
            } else {
                style
                    .length("height", containing_height)
                    .map(|n| content_size(n, py))
            }
        });
        let min_height = if sizing.unconstrained_height {
            0.
        } else {
            style
                .length("min-height", containing_height)
                .map(|n| content_size(n, py))
                .unwrap_or(0.)
        };
        let max_height = if sizing.unconstrained_height {
            f64::INFINITY
        } else {
            style
                .length("max-height", containing_height)
                .map(|n| content_size(n, py))
                .unwrap_or(f64::INFINITY)
        };
        let bfc = root
            || sizing.item
            || table
            || sizing.table_part
            || matches!(
                display,
                "inline-block" | "inline-flex" | "flex" | "grid" | "inline-grid" | "flow-root"
            )
            || matches!(style.get("overflow-x"), "hidden" | "auto" | "scroll")
            || matches!(style.get("overflow-y"), "hidden" | "auto" | "scroll");
        let top_collapse = !bfc && top == 0.;
        let bottom_collapse = !bfc && bottom == 0. && explicit_height.is_none() && min_height == 0.;
        let mut tree = Tree {
            id,
            x: left,
            y: 0.,
            width: width + px,
            height: 0.,
            border_override: None,
            content: Rect {
                x: left_edge,
                y: top,
                width,
                height: 0.,
            },
            padding,
            border_widths,
            before: Margin::new(margins[0]),
            position_before: Margin::new(margins[0]),
            after: Margin::new(margins[2]),
            through: false,
            visible: style.get("visibility") == "visible",
            children: Vec::new(),
            fragments: Vec::new(),
            text: Vec::new(),
            baseline: None,
            first_baseline: None,
            image: None,
            vector: None,
            widget: None,
        };
        if let Some(grid) = grid {
            self.layout_table(
                &style,
                &mut tree,
                grid,
                &column_widths,
                explicit_height.map(|n| n.min(max_height).max(min_height)),
                py,
                min_height,
            )?;
            self.relative(&style, &mut tree, available, containing_height)?;
            return Ok(tree);
        }
        if matches!(display, "flex" | "inline-flex") {
            tree.content.height =
                self.flex_children(&style, &mut tree, explicit_height, min_height, max_height)?;
            tree.height = tree.content.height + py;
            self.relative(&style, &mut tree, available, containing_height)?;
            return Ok(tree);
        }
        if matches!(display, "grid" | "inline-grid") {
            tree.content.height =
                self.grid_children(&style, &mut tree, explicit_height, min_height, max_height)?;
            tree.height = tree.content.height + py;
            self.relative(&style, &mut tree, available, containing_height)?;
            return Ok(tree);
        }
        let mut cursor = top;
        let mut pending = Margin::default();
        let mut at_start = true;
        let mut inline = inline::Content::default();
        let mut outside_marker = self.list_marker(id, &style)?;
        if style.get("list-style-position") == "inside"
            && let Some(marker) = outside_marker.take()
        {
            let (run, advance) = self.marker_run(id, marker, &style, true)?;
            inline.marker(run, advance, style.clone());
        }
        let children = self.children(id)?.to_vec();
        for child in children {
            self.flow(
                child,
                &style,
                &style,
                &mut inline,
                &mut tree,
                &mut cursor,
                &mut pending,
                &mut at_start,
                width,
                explicit_height,
                top_collapse,
            )?;
        }
        self.flush(
            &style,
            &mut inline,
            &mut tree,
            &mut cursor,
            &mut pending,
            &mut at_start,
            width,
        )?;
        if let Some(marker) = outside_marker {
            let baseline = tree.first_baseline.unwrap_or(top + style.font.baseline);
            if at_start {
                tree.first_baseline = Some(baseline);
                tree.baseline = Some(baseline);
                cursor += style.font.height;
                at_start = false;
            }
            if tree.visible
                && style.get("overflow-x") == "visible"
                && style.get("overflow-y") == "visible"
            {
                let (mut run, advance) = self.marker_run(id, marker, &style, false)?;
                run.x = if style.font.options.rtl {
                    tree.width
                } else {
                    -advance
                };
                run.baseline = baseline;
                self.budget.rect()?;
                tree.fragments.push(Fragment {
                    id,
                    rect: Rect {
                        x: run.x,
                        y: baseline - style.font.ascent,
                        width: advance,
                        height: style.font.ascent + style.font.descent,
                    },
                    visible: true,
                    kind: FragmentKind::HitOnly,
                });
                tree.text.insert(0, run);
            }
        }
        let empty = at_start;
        if bottom_collapse {
            tree.after = tree.after.merge(pending);
        } else {
            cursor += pending.value();
        }
        let intrinsic = (cursor - top).max(0.);
        let content_height = coordinate(
            explicit_height
                .unwrap_or(intrinsic)
                .min(max_height)
                .max(min_height),
        )?;
        tree.content.height = content_height;
        tree.height = content_height + py;
        tree.through = !bfc && py == 0. && content_height == 0. && empty && min_height == 0.;
        tree.position_before = tree.before;
        if tree.through {
            tree.before = tree.before.merge(tree.after);
            tree.after = tree.before;
        }
        self.relative(&style, &mut tree, available, containing_height)?;
        Ok(tree)
    }
    fn anonymous_inline_tree(
        &mut self,
        id: NodeId,
        content: inline::Content,
        style: &Style,
        width: f64,
        height: Option<f64>,
    ) -> Result<Tree> {
        self.budget.rect()?;
        let result = inline::layout(content, style, width, &mut self.budget)?;
        let h = height.unwrap_or(result.height);
        Ok(Tree {
            id,
            x: 0.,
            y: 0.,
            width,
            height: h,
            border_override: None,
            content: Rect {
                x: 0.,
                y: 0.,
                width,
                height: h,
            },
            padding: [0.; 4],
            border_widths: [0.; 4],
            before: Margin::default(),
            position_before: Margin::default(),
            after: Margin::default(),
            through: false,
            visible: style.get("visibility") == "visible",
            children: result.children,
            fragments: result.fragments,
            text: result.text,
            baseline: result.baseline,
            first_baseline: result.first_baseline,
            image: None,
            vector: None,
            widget: None,
        })
    }
    fn relative(
        &self,
        style: &Style,
        tree: &mut Tree,
        available: f64,
        containing_height: Option<f64>,
    ) -> Result<()> {
        if style.get("position") == "relative" {
            tree.x += style
                .length("left", Some(available))
                .or_else(|| style.length("right", Some(available)).map(|n| -n))
                .unwrap_or(0.);
            tree.y += style
                .length("top", containing_height)
                .or_else(|| style.length("bottom", containing_height).map(|n| -n))
                .unwrap_or(0.);
        }
        coordinate(tree.x)?;
        coordinate(tree.y)?;
        coordinate(tree.height)?;
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn flow(
        &mut self,
        id: NodeId,
        parent: &Style,
        container: &Style,
        content: &mut inline::Content,
        tree: &mut Tree,
        cursor: &mut f64,
        pending: &mut Margin,
        at_start: &mut bool,
        width: f64,
        height: Option<f64>,
        top_collapse: bool,
    ) -> Result<()> {
        self.budget.work(1)?;
        match self.flat.kind(self.doc, id)? {
            Kind::Text(text) => {
                if !parent.ordinary_text {
                    return Err(unsupported("font caps or variation"));
                }
                if matches!(
                    parent.get("white-space"),
                    "pre" | "pre-wrap" | "break-spaces"
                ) && text.contains('\t')
                {
                    return Err(unsupported("preserved tab stops"));
                }
                content.push(text, id, parent.clone());
            }
            Kind::Element(tag) => {
                let (line_break, media) = (
                    tag == "br",
                    matches!(tag.as_str(), "canvas" | "video" | "audio"),
                );
                let style = self.style(id)?;
                match style.get("display") {
                    "none" => {}
                    "contents" if !self.is_replaced(id) => {
                        for child in self.children(id)?.to_vec() {
                            self.flow(
                                child,
                                &style,
                                container,
                                content,
                                tree,
                                cursor,
                                pending,
                                at_start,
                                width,
                                height,
                                top_collapse,
                            )?;
                        }
                    }
                    "contents" => {}
                    _ if style.out_of_flow() => {
                        let inline_owner = if style.get("position") == "absolute" {
                            content
                                .owners()
                                .filter(|id| {
                                    self.style_cache
                                        .get(*id)
                                        .is_some_and(Style::containing_block)
                                })
                                .last()
                        } else {
                            None
                        };
                        if !content.is_empty()
                            && (style.get("left") == "auto" && style.get("right") == "auto"
                                || style.get("top") == "auto" && style.get("bottom") == "auto")
                        {
                            content.positioned(
                                id,
                                inline_owner,
                                parent.clone(),
                                &mut self.budget,
                            )?;
                            return Ok(());
                        }
                        let area = Rect {
                            y: *cursor + pending.value(),
                            height: 0.,
                            ..tree.content
                        };
                        let mut child = positioned::Pending::flow(id, area);
                        child.inline_owner = inline_owner;
                        self.defer_positioned(tree.id, child)?;
                    }
                    "inline" if self.is_replaced(id) => {
                        let child = self.replaced(id, width, height, Sizing::default())?;
                        let margins = style.margins(Some(width));
                        content.atom(child, style, margins);
                    }
                    "inline" if line_break => content.newline(id, style),
                    "inline" => {
                        if self.flat.namespace(self.doc, id)? != &Namespace::Html {
                            return Err(unsupported("foreign inline elements"));
                        }
                        if media {
                            return Err(unsupported("inline replaced elements"));
                        }
                        if style.get("position") == "relative"
                            && ["left", "right", "top", "bottom"]
                                .iter()
                                .any(|name| style.get(name) != "auto")
                        {
                            return Err(unsupported("relative inline offsets"));
                        }
                        content.open(id, style.clone(), Some(width), &mut self.budget)?;
                        for child in self.children(id)?.to_vec() {
                            self.flow(
                                child,
                                &style,
                                container,
                                content,
                                tree,
                                cursor,
                                pending,
                                at_start,
                                width,
                                height,
                                top_collapse,
                            )?;
                        }
                        content.close(id, &mut self.budget)?;
                    }
                    "inline-block" | "inline-flex" | "inline-grid" | "inline-table" => {
                        let child =
                            self.block(id, width, height, false, parent.font.options.rtl)?;
                        let margins = style.margins(Some(width));
                        content.atom(child, style, margins);
                    }
                    _ => {
                        self.flush(container, content, tree, cursor, pending, at_start, width)?;
                        let mut child =
                            self.block(id, width, height, false, container.font.options.rtl)?;
                        let joined = pending.merge(child.before);
                        let shift = if *at_start && top_collapse {
                            tree.before = tree.before.merge(joined);
                            0.
                        } else {
                            joined.value()
                        };
                        child.x += tree.content.x;
                        let position_shift = if child.through && !(*at_start && top_collapse) {
                            pending.merge(child.position_before).value()
                        } else {
                            shift
                        };
                        child.y += *cursor + position_shift;
                        for owner in content.owners() {
                            self.budget.rect()?;
                            tree.fragments.push(Fragment {
                                id: owner,
                                rect: Rect {
                                    x: child.x,
                                    y: child.y,
                                    width: child.width,
                                    height: child.height,
                                },
                                visible: false,
                                kind: FragmentKind::GeometryOnly,
                            });
                        }
                        if let Some(baseline) = child.baseline {
                            // Relative visual offsets do not move the line's flow baseline.
                            tree.baseline = Some(*cursor + position_shift + baseline);
                        }
                        if let Some(baseline) = child.first_baseline {
                            tree.first_baseline
                                .get_or_insert(*cursor + position_shift + baseline);
                        }
                        if child.through {
                            if *at_start && top_collapse {
                                tree.before = tree.before.merge(child.after);
                            } else {
                                *pending = joined.merge(child.after);
                            }
                        } else {
                            *cursor += shift + child.height;
                            *pending = child.after;
                            *at_start = false;
                        }
                        tree.children.push(child);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn flush(
        &mut self,
        style: &Style,
        content: &mut inline::Content,
        tree: &mut Tree,
        cursor: &mut f64,
        pending: &mut Margin,
        at_start: &mut bool,
        width: f64,
    ) -> Result<()> {
        if content.is_empty() {
            return Ok(());
        }
        let segment = content.take_segment(&mut self.budget)?;
        let result = inline::layout(segment, style, width, &mut self.budget)?;
        let y = *cursor + pending.value();
        for mut entry in result.positioned {
            entry.static_rect = entry.static_rect.offset(tree.content.x, y);
            self.defer_positioned(tree.id, entry)?;
        }
        if result.height == 0. && result.fragments.is_empty() && result.children.is_empty() {
            return Ok(());
        }
        if let Some(baseline) = result.baseline {
            tree.baseline = Some(y + baseline);
        }
        if let Some(baseline) = result.first_baseline {
            tree.first_baseline.get_or_insert(y + baseline);
        }
        for mut child in result.children {
            child.x += tree.content.x;
            child.y += y;
            tree.children.push(child);
        }
        for mut f in result.fragments {
            f.rect = f.rect.offset(tree.content.x, y);
            tree.fragments.push(f);
        }
        for mut t in result.text {
            t.x += tree.content.x;
            t.baseline += y;
            tree.text.push(t);
        }
        if result.height > 0. {
            *cursor = y + result.height;
            *pending = Margin::default();
            *at_start = false;
        }
        Ok(())
    }
}
fn flatten(
    tree: Tree,
    doc: &Document,
    x: f64,
    y: f64,
    scene: &mut Scene,
    budget: &mut Budget,
) -> Result<()> {
    budget.work(1)?;
    let x = coordinate(x + tree.x)?;
    let y = coordinate(y + tree.y)?;
    let rect = tree.border_override.map_or(
        Rect {
            x,
            y,
            width: tree.width,
            height: tree.height,
        },
        |rect| rect.offset(x, y),
    );
    if let Some(borders) = scene.collapsed_borders.get_mut(&tree.id) {
        for border in borders {
            border.rect = border.rect.offset(x, y);
        }
    }
    if let Some(mut widget) = tree.widget {
        widget.rect = rect;
        widget.content = tree.content.offset(x, y);
        scene.widgets.push(widget);
    }
    if let Some(data) = &tree.vector {
        let rect = tree.content.offset(x, y);
        for (&node, b) in &data.bounds {
            if node != tree.id {
                let bounds = b.offset(rect.x, rect.y);
                if budget.scroll_only {
                    scene.add_overflow(node, bounds)?;
                } else {
                    scene.rects.entry(node).or_default().push(bounds);
                }
            }
        }
        scene.vectors.push(VectorRun {
            node: tree.id,
            rect,
            data: data.clone(),
        });
    }
    if let Some(bitmap) = &tree.image {
        scene.images.push(ImageRun {
            node: tree.id,
            rect: tree.content.offset(x, y),
            bitmap: bitmap.clone(),
        });
    }
    if matches!(scene.flat.kind(doc, tree.id)?, Kind::Element(_)) {
        if tree.border_override.is_some() {
            scene.table_wrappers.insert(
                tree.id,
                Rect {
                    x,
                    y,
                    width: tree.width,
                    height: tree.height,
                },
            );
        }
        if !budget.scroll_only {
            scene.rects.entry(tree.id).or_default().push(rect);
        }
        scene.boxes.insert(
            tree.id,
            BoxMetrics {
                border: rect,
                content: tree.content.offset(x, y),
                padding: tree.padding,
                border_widths: tree.border_widths,
            },
        );
        if !budget.scroll_only && tree.visible {
            scene.hits.push((tree.id, rect));
        }
    }
    for f in tree.fragments {
        let rect = f.rect.offset(x, y);
        if !budget.scroll_only
            && let FragmentKind::InlineBorder(widths) = f.kind
        {
            scene
                .inline_borders
                .entry(f.id)
                .or_default()
                .push((rect, widths));
        }
        if f.kind != FragmentKind::HitOnly {
            if budget.scroll_only {
                scene.add_overflow(f.id, rect)?;
                continue;
            }
            let rects = scene.rects.entry(f.id).or_default();
            if f.kind == FragmentKind::GeometryOnly {
                scene
                    .geometry_only
                    .entry(f.id)
                    .or_default()
                    .push(rects.len());
            }
            rects.push(rect);
        }
        if !budget.scroll_only && f.visible {
            let target = if matches!(scene.flat.kind(doc, f.id)?, Kind::Text(_)) {
                scene.flat.parent(doc, f.id)?.unwrap_or(f.id)
            } else {
                f.id
            };
            scene.hits.push((target, rect));
        }
    }
    if !budget.scroll_only
        && let Some(data) = &tree.vector
    {
        let rect = tree.content.offset(x, y);
        for (node, hit) in &data.hit_order {
            if hit.visible {
                let a = hit.path.bounds();
                let r = hit.stroke.as_ref().map_or(a, |p| {
                    let b = p.bounds();
                    tiny_skia::Rect::from_ltrb(
                        a.left().min(b.left()),
                        a.top().min(b.top()),
                        a.right().max(b.right()),
                        a.bottom().max(b.bottom()),
                    )
                    .unwrap_or(a)
                });
                scene.hits.push((
                    *node,
                    Rect {
                        x: rect.x + f64::from(r.x()),
                        y: rect.y + f64::from(r.y()),
                        width: f64::from(r.width()),
                        height: f64::from(r.height()),
                    },
                ));
            }
        }
    }
    for mut text in tree.text {
        text.x += x;
        text.baseline += y;
        text.clip = text.clip.map(|r| r.offset(x, y));
        scene.text.push(text);
    }
    for child in tree.children {
        flatten(child, doc, x, y, scene, budget)?;
    }
    Ok(())
}
pub fn build(doc: &Document, styles: &mut Styles) -> Result<Scene> {
    build_with_images(doc, styles, &BTreeMap::new())
}
pub fn build_with_images(
    doc: &Document,
    styles: &mut Styles,
    images: &BTreeMap<NodeId, std::sync::Arc<rook_image::Bitmap>>,
) -> Result<Scene> {
    build_with_deadline(doc, styles, images, None)
}

/// Keep the runtime's absolute command deadline across all layout stages.
pub fn build_with_deadline(
    doc: &Document,
    styles: &mut Styles,
    images: &BTreeMap<NodeId, std::sync::Arc<rook_image::Bitmap>>,
    deadline: Option<Instant>,
) -> Result<Scene> {
    build_scene(doc, styles, images, None, deadline)
}

/// The measurement result deliberately exposes no scene to painters or hit testing.
#[derive(Default)]
pub struct ScrollMeasurements {
    cascade: rook_dom::LayoutCascade,
    document: Option<u64>,
    key: Option<(u64, rook_css::Environment)>,
    widths: WidthCache,
    boxes: BTreeMap<NodeId, BoxMetrics>,
    ports: BTreeMap<NodeId, view::ScrollBox>,
}
impl ScrollMeasurements {
    pub fn is_current(&self, doc: &Document, styles: &Styles) -> bool {
        self.document == Some(doc.identity())
            && self.key == Some((doc.revision(), styles.environment()))
    }
    pub fn invalidate(&mut self, doc: &Document) {
        if self.document != Some(doc.identity()) {
            *self = Self {
                document: Some(doc.identity()),
                ..Default::default()
            };
        } else if self
            .key
            .is_some_and(|(revision, _)| revision != doc.revision())
        {
            self.key = None;
            self.boxes.clear();
            self.ports.clear();
        }
    }
    pub fn measure(
        &mut self,
        doc: &Document,
        styles: &mut Styles,
        images: &BTreeMap<NodeId, std::sync::Arc<rook_image::Bitmap>>,
    ) -> Result<usize> {
        self.measure_with_deadline(doc, styles, images, None)
    }

    pub fn measure_with_deadline(
        &mut self,
        doc: &Document,
        styles: &mut Styles,
        images: &BTreeMap<NodeId, std::sync::Arc<rook_image::Bitmap>>,
        deadline: Option<Instant>,
    ) -> Result<usize> {
        self.invalidate(doc);
        self.key = None;
        self.boxes.clear();
        self.ports.clear();
        let scene = build_scene(doc, styles, images, Some(self), deadline)?;
        let view = view::View::scroll_metrics(&scene, doc, styles)?;
        check_deadline(deadline)?;
        self.boxes = scene.boxes;
        self.ports = view.scroll_boxes;
        self.key = Some((doc.revision(), styles.environment()));
        Ok(scene.shaped_bytes)
    }
    pub fn info(&self, target: NodeId, element: NodeId) -> (view::ScrollBox, [f64; 4]) {
        (
            self.ports.get(&target).copied().unwrap_or_default(),
            self.boxes
                .get(&element)
                .map_or([0.; 4], |b| b.border_widths),
        )
    }
}

fn build_scene(
    doc: &Document,
    styles: &mut Styles,
    images: &BTreeMap<NodeId, std::sync::Arc<rook_image::Bitmap>>,
    mut reuse: Option<&mut ScrollMeasurements>,
    deadline: Option<Instant>,
) -> Result<Scene> {
    check_deadline(deadline)?;
    let viewport = styles.environment();
    let Some(root) = doc
        .node(0)?
        .children
        .iter()
        .copied()
        .find(|&id| matches!(doc.node(id).map(|n| &n.kind), Ok(Kind::Element(_))))
    else {
        return Ok(Scene::default());
    };
    let flat = styles.flat_tree(doc)?;
    check_deadline(deadline)?;
    let mut builder = Builder {
        doc,
        flat: RenderTree::new(flat),
        generated: GeneratedStyles::new(styles.has_generated_rules(), doc.len()),
        styles,
        budget: Budget {
            deadline,
            scroll_only: reuse.is_some(),
            widths: reuse
                .as_deref_mut()
                .map(|m| std::mem::take(&mut m.widths))
                .unwrap_or_default(),
            ..Default::default()
        },
        viewport,
        style_cache: StyleCache::new(doc.len()),
        shared_styles: HashMap::new(),
        cascade: reuse
            .as_deref_mut()
            .map(|m| std::mem::take(&mut m.cascade))
            .unwrap_or_default(),
        resolved_styles: HashMap::new(),
        font_features: BTreeMap::new(),
        grid_paint_order: BTreeMap::new(),
        positioned: BTreeMap::new(),
        anchors: BTreeMap::new(),
        collapsed_box_borders: std::collections::BTreeSet::new(),
        collapsed_borders: BTreeMap::new(),
        style_bytes: 0,
        intrinsic_cache: BTreeMap::new(),
        list_ordinals: BTreeMap::new(),
        images,
    };
    if builder.style(root)?.get("display") == "none" {
        return Ok(Scene::default());
    }
    let mut tree = builder.block(
        root,
        f64::from(builder.viewport.width),
        Some(f64::from(builder.viewport.height)),
        true,
        false,
    )?;
    check_deadline(deadline)?;
    tree.y += tree.before.value();
    builder.resolve_positioned(&mut tree)?;
    let height = tree.y + tree.height + tree.after.value();
    let mut scene = Scene {
        flat: std::mem::take(&mut builder.flat),
        width: f64::from(viewport.width),
        height,
        style_key: Some((doc.identity(), doc.revision(), viewport)),
        grid_paint_order: std::mem::take(&mut builder.grid_paint_order),
        anchors: std::mem::take(&mut builder.anchors),
        collapsed_box_borders: std::mem::take(&mut builder.collapsed_box_borders),
        collapsed_borders: std::mem::take(&mut builder.collapsed_borders),
        ..Default::default()
    };
    if builder.budget.scroll_only {
        scene.overflow_rects = vec![None; scene.flat.index_len(doc)];
    }
    flatten(tree, doc, 0., 0., &mut scene, &mut builder.budget)?;

    if let Some(measurement) = reuse {
        // Overflow depends on every fragment, but only block boxes need
        // scroll styles. Do not build display lists for a scroll extent read.
        for &id in scene.boxes.keys() {
            let Some(style) = builder.style_cache.get(id) else {
                continue;
            };
            let scroll = view::ScrollStyle::for_node(&scene, doc, id, &style.values, scene.width)?;
            scene.scroll_styles.insert(id, scroll);
        }
        builder.cascade.finish_measurement();
        measurement.widths = std::mem::take(&mut builder.budget.widths);
        measurement.cascade = std::mem::take(&mut builder.cascade);
    } else {
        for &id in scene.rects.keys() {
            if matches!(scene.flat.kind(doc, id)?, Kind::Element(_))
                && (scene.flat.namespace(doc, id)? != &Namespace::Svg || vector::is_root(doc, id))
            {
                let computed;
                let v = if let Some(style) = builder.style_cache.get(id) {
                    style.values.as_ref()
                } else {
                    computed = builder.styles.resolved_properties(doc, id)?;
                    computed.values()
                };
                if v.get("pointer-events").is_some_and(|v| v == "none") {
                    scene.non_pointer.insert(id);
                }
                if scene.boxes.contains_key(&id) {
                    let scroll = view::ScrollStyle::for_node(&scene, doc, id, v, scene.width)?;
                    scene.scroll_styles.insert(id, scroll);
                }
                if v.get("position").is_some_and(|p| p == "sticky")
                    && let Some(sticky) =
                        sticky::Sticky::new(&scene, doc, id, v, &mut builder.budget)?
                {
                    scene.sticky_boxes.insert(id, sticky);
                }
                if let Some(mask) = mask::MaskStyle::from_values(v) {
                    scene.masks.insert(id, mask);
                }
                let paint = raster::prepare_style(&scene, doc, id, v);
                scene.paint_styles.insert(id, paint);
            }
        }
        scene.layers =
            stacking::Layers::build(doc, &scene, &builder.style_cache, &mut builder.budget)?;
        scene
            .layers
            .order_hits(doc, &scene.flat, &mut scene.hits, &mut builder.budget)?;
    }
    if scene.retained_bytes() > 16 * 1024 * 1024 {
        return Err("layout scene memory budget exceeded".into());
    }
    scene.shaped_bytes = builder.budget.shaped;
    check_deadline(deadline)?;
    scene.lines = builder.budget.lines;
    Ok(scene)
}

#[cfg(test)]
mod deadline_tests {
    use super::*;

    #[test]
    fn native_work_checks_the_same_cutoff_even_when_skipping_a_boundary() {
        let mut budget = Budget {
            deadline: Some(Instant::now()),
            ..Default::default()
        };
        assert_eq!(budget.work(517).unwrap_err(), "execution deadline exceeded");
        assert_eq!(budget.work, 517);
        budget.deadline = None;
        assert_eq!(
            budget.work(MAX_WORK).unwrap_err(),
            "layout work budget exceeded"
        );
    }
}
