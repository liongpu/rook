//! Native CPU paint from Rust scene/DOM/font contours/RGBA, with no SVG or OS renderer.
use super::table::BorderKind;
use super::*;
use std::sync::Arc;
use tiny_skia::{Color, IntRect, Paint, PathBuilder, Pixmap, Transform};
pub const MAX_PIXELS: u64 = 4_194_304;
const MAX_WORK: u64 = 64 * 1024 * 1024;
#[derive(Clone, Copy, Debug)]
struct State {
    color: Color,
    visible: bool,
    hidden: bool,
    inline: bool,
    atomic: bool,
    flex: bool,
    order: i32,
    opacity: f32,
}
#[derive(Clone, Copy, Debug)]
struct BorderPaint {
    colors: [Color; 4],
    kinds: [BorderKind; 4],
}
struct Painter<'a> {
    scene: &'a Scene,
    mask_images: &'a BTreeMap<String, Arc<MaskBitmap>>,
    embedded_frames: &'a BTreeMap<NodeId, rook_image::Bitmap>,
    view: &'a crate::view::View,
    clip: Rect,
    mask: Option<tiny_skia::Mask>,
    mask_clip: Option<[u64; 4]>,
    use_mask: bool,
    doc: &'a Document,
    states: BTreeMap<NodeId, State>,
    borders: BTreeMap<NodeId, BorderPaint>,
    canvas: Option<NodeId>,
    deferred_canvas: bool,
    pixmap: Pixmap,
    work: u64,
    glyphs: BTreeMap<(usize, u16), Option<tiny_skia::Path>>,
    contours: usize,
    text_nodes: BTreeMap<NodeId, Vec<usize>>,
    image_nodes: BTreeMap<NodeId, Vec<usize>>,
    layer_bytes: usize,
    layer_depth: usize,
}
pub(crate) fn color(s: &str) -> Result<Color> {
    let inner = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))
        .and_then(|s| s.strip_suffix(')'))
        .ok_or_else(|| unsupported("native paint color"))?;
    let mut values = inner.split(',').map(|s| s.trim().parse::<f32>());
    let [Some(Ok(r)), Some(Ok(g)), Some(Ok(b))] = std::array::from_fn(|_| values.next()) else {
        return Err(unsupported("native paint color"));
    };
    let alpha = match (values.next(), values.next()) {
        (None, None) => 1.,
        (Some(Ok(value)), None) => value,
        _ => return Err(unsupported("native paint color")),
    };
    Color::from_rgba(r / 255., g / 255., b / 255., alpha)
        .ok_or_else(|| unsupported("native paint color"))
}
impl<'a> Painter<'a> {
    fn new(
        scene: &'a Scene,
        doc: &'a Document,
        view: &'a crate::view::View,
        mask_images: &'a BTreeMap<String, Arc<MaskBitmap>>,
        embedded_frames: &'a BTreeMap<NodeId, rook_image::Bitmap>,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        Ok(Self {
            scene,
            doc,
            view,
            mask_images,
            embedded_frames,
            clip: Rect {
                width: f64::from(width),
                height: f64::from(height),
                ..Rect::default()
            },
            mask: None,
            mask_clip: None,
            use_mask: false,
            states: BTreeMap::new(),
            borders: BTreeMap::new(),
            canvas: None,
            deferred_canvas: false,
            pixmap: Pixmap::new(width, height).ok_or("native pixel allocation failed")?,
            work: u64::from(width) * u64::from(height),
            glyphs: BTreeMap::new(),
            contours: 0,
            text_nodes: BTreeMap::new(),
            image_nodes: BTreeMap::new(),
            layer_bytes: 0,
            layer_depth: 0,
        })
    }

    fn prepare(&mut self, id: NodeId) -> Result<()> {
        self.set_clip(self.view.visual(id).clip)
    }
    fn set_clip(&mut self, clip: Rect) -> Result<()> {
        self.clip = clip;
        let r = self.clip;
        if r.width <= 0. || r.height <= 0. {
            self.use_mask = false;
            return Ok(());
        }
        self.use_mask = r.x != 0.
            || r.y != 0.
            || r.width != f64::from(self.pixmap.width())
            || r.height != f64::from(self.pixmap.height());
        if !self.use_mask {
            return Ok(());
        }
        let key = [
            r.x.to_bits(),
            r.y.to_bits(),
            r.width.to_bits(),
            r.height.to_bits(),
        ];
        if self.mask_clip == Some(key) {
            return Ok(());
        }
        self.work = self
            .work
            .saturating_add(u64::from(self.pixmap.width()) * u64::from(self.pixmap.height()));
        if self.work > MAX_WORK {
            return Err("native paint clip work budget exceeded".into());
        }
        if self.mask.is_none() {
            self.mask = Some(
                tiny_skia::Mask::new(self.pixmap.width(), self.pixmap.height())
                    .ok_or("native clip allocation failed")?,
            );
        }
        let mask = self.mask.as_mut().ok_or("Missing native clip")?;
        mask.clear();
        if let Some(rect) =
            tiny_skia::Rect::from_xywh(r.x as f32, r.y as f32, r.width as f32, r.height as f32)
        {
            let mut path = PathBuilder::new();
            path.push_rect(rect);
            if let Some(path) = path.finish() {
                mask.fill_path(
                    &path,
                    tiny_skia::FillRule::Winding,
                    false,
                    Transform::identity(),
                );
            }
        }
        self.mask_clip = Some(key);
        Ok(())
    }

    fn children(&self, id: NodeId) -> Result<Vec<NodeId>> {
        if let Some(order) = self.scene.grid_paint_order.get(&id) {
            return Ok(order.clone());
        }
        let mut c = self.scene.flat.children(self.doc, id)?.to_vec();
        if self.states.get(&id).is_some_and(|s| s.flex) {
            c.sort_by_key(|n| self.states.get(n).map_or(0, |s| s.order));
        }
        Ok(c)
    }
    fn charge(&mut self, r: Rect) -> Result<bool> {
        let clipped = r.intersection(self.clip);
        let w = clipped.width;
        let h = clipped.height;
        if w <= 0. || h <= 0. {
            return Ok(false);
        }
        self.work = self.work.saturating_add(w.ceil() as u64 * h.ceil() as u64);
        if self.work > MAX_WORK {
            return Err("native paint pixel work budget exceeded".into());
        }
        Ok(true)
    }
    fn rect(&mut self, r: Rect, c: Color) -> Result<()> {
        if c.alpha() == 0. || !self.charge(r)? {
            return Ok(());
        }
        if let Some(r) =
            tiny_skia::Rect::from_xywh(r.x as f32, r.y as f32, r.width as f32, r.height as f32)
        {
            let mut p = Paint::default();
            p.set_color(c);
            self.pixmap.fill_rect(
                r,
                &p,
                Transform::identity(),
                if self.use_mask {
                    self.mask.as_ref()
                } else {
                    None
                },
            );
        }
        Ok(())
    }
    fn background(&mut self, id: NodeId) -> Result<()> {
        if self.scene.flat.namespace(self.doc, id)? == &Namespace::Svg
            && !vector::is_root(self.doc, id)
        {
            return Ok(());
        }
        let Some(s) = self.states.get(&id) else {
            return Ok(());
        };
        if !s.visible || s.hidden {
            return Ok(());
        }
        let c = if self.canvas == Some(id) {
            Color::TRANSPARENT
        } else if s.color.alpha() == 0.
            && self.scene.widgets.iter().any(|w| w.node == id && w.themed)
        {
            Color::WHITE
        } else {
            s.color
        };
        let border_colors = self.borders.get(&id).copied();
        if c.alpha() == 0. && border_colors.is_none() {
            return Ok(());
        }
        self.prepare(id)?;
        for r in self.scene.paint_rects(id) {
            self.rect(self.view.rect(id, *r), c)?;
        }
        if let Some(colors) = border_colors {
            if let Some(b) = self.scene.boxes.get(&id) {
                let outer = self.view.rect(id, b.border);
                let inner = self.view.rect(id, b.padding_box());
                self.paint_border(outer, inner, b.border_widths, colors)?;
            }
            for &(rect, widths) in self.scene.inline_borders.get(&id).into_iter().flatten() {
                let outer = self.view.rect(id, rect);
                let [top, right, bottom, left] = widths;
                let inner = Rect {
                    x: outer.x + left,
                    y: outer.y + top,
                    width: (outer.width - left - right).max(0.),
                    height: (outer.height - top - bottom).max(0.),
                };
                self.paint_border(outer, inner, widths, colors)?;
            }
        }
        Ok(())
    }
    fn paint_border(
        &mut self,
        outer: Rect,
        inner: Rect,
        widths: [f64; 4],
        paint: BorderPaint,
    ) -> Result<()> {
        let [top, right, bottom, left] = widths;
        let BorderPaint { colors, kinds } = paint;
        let [color, ..] = colors;
        if kinds == [BorderKind::Solid; 4] && colors.iter().all(|side| *side == color) {
            // Same-color edges share the corners without antialiased seams.
            for rect in [
                Rect {
                    height: top,
                    ..outer
                },
                Rect {
                    y: inner.y + inner.height,
                    height: bottom,
                    ..outer
                },
                Rect {
                    x: outer.x,
                    width: left,
                    ..inner
                },
                Rect {
                    x: inner.x + inner.width,
                    width: right,
                    ..inner
                },
            ] {
                self.rect(rect, color)?;
            }
            return Ok(());
        }
        let corners = |r: Rect| {
            [
                (r.x, r.y),
                (r.x + r.width, r.y),
                (r.x + r.width, r.y + r.height),
                (r.x, r.y + r.height),
            ]
        };
        let out = corners(outer);
        let inside = corners(inner);
        for (i, (width, color)) in widths.into_iter().zip(colors).enumerate() {
            if width == 0. || color.alpha() == 0. {
                continue;
            }
            let next = (i + 1) % 4;
            let (x, y) = out[i];
            let (right, bottom) = out[next];
            let charged = if i % 2 == 0 {
                Rect {
                    x: x.min(right),
                    y: y.min(inside[i].1),
                    width: outer.width,
                    height: width,
                }
            } else {
                Rect {
                    x: x.min(inside[i].0),
                    y: y.min(bottom),
                    width,
                    height: outer.height,
                }
            };
            if kinds[i] != BorderKind::Solid {
                self.paint_rule(charged, i % 2 == 0, color, kinds[i])?;
                continue;
            }
            if !self.charge(charged)? {
                continue;
            }
            let mut path = PathBuilder::new();
            path.move_to(x as f32, y as f32);
            for (x, y) in [out[next], inside[next], inside[i]] {
                path.line_to(x as f32, y as f32);
            }
            path.close();
            if let Some(path) = path.finish() {
                let mut paint = Paint::default();
                paint.set_color(color);
                paint.anti_alias = false;
                self.pixmap.fill_path(
                    &path,
                    &paint,
                    tiny_skia::FillRule::Winding,
                    Transform::identity(),
                    if self.use_mask {
                        self.mask.as_ref()
                    } else {
                        None
                    },
                );
            }
        }
        Ok(())
    }
    fn backgrounds(&mut self, id: NodeId, root: NodeId) -> Result<()> {
        if vector::is_root(self.doc, id) {
            if id == root {
                self.background(id)?;
            }
            return Ok(());
        }
        if let Some(s) = self.states.get(&id).copied() {
            if s.hidden {
                return Ok(());
            }
            if id != root && (s.atomic || self.scene.layers.contains(id)) {
                return Ok(());
            }
            if id == root || !s.inline {
                self.background(id)?;
            }
        }
        for c in self.children(id)? {
            self.backgrounds(c, root)?;
        }
        self.collapsed_table_borders(id)
    }

    fn collapsed_table_borders(&mut self, id: NodeId) -> Result<()> {
        let Some(runs) = self.scene.collapsed_borders.get(&id) else {
            return Ok(());
        };
        self.prepare(id)?;
        for run in runs {
            self.paint_rule(
                self.view.rect(id, run.rect),
                run.horizontal,
                run.color,
                run.kind,
            )?;
        }
        Ok(())
    }
    fn paint_rule(
        &mut self,
        rect: Rect,
        horizontal: bool,
        color: Color,
        kind: BorderKind,
    ) -> Result<()> {
        // Snap the two ends independently so adjacent segments share a pixel edge.
        let x = rect.x.round();
        let y = rect.y.round();
        let rect = Rect {
            x,
            y,
            width: (rect.x + rect.width).round() - x,
            height: (rect.y + rect.height).round() - y,
        };
        let thickness = if horizontal { rect.height } else { rect.width };
        if thickness <= 0.
            || rect.intersection(self.clip).width <= 0.
            || rect.intersection(self.clip).height <= 0.
        {
            return Ok(());
        }
        let stripe = |offset: f64, width: f64| {
            if horizontal {
                Rect {
                    y: rect.y + offset,
                    height: width,
                    ..rect
                }
            } else {
                Rect {
                    x: rect.x + offset,
                    width,
                    ..rect
                }
            }
        };
        match kind {
            BorderKind::Double if thickness >= 3. => {
                let width = (thickness / 3.).round();
                self.rect(stripe(0., width), color)?;
                self.rect(stripe(thickness - width, width), color)?;
            }
            BorderKind::Dashed | BorderKind::Dotted => {
                let start = if horizontal { rect.x } else { rect.y };
                let length = if horizontal { rect.width } else { rect.height };
                let clipped = rect.intersection(self.clip);
                let (visible_start, visible_length) = if horizontal {
                    (clipped.x, clipped.width)
                } else {
                    (clipped.y, clipped.height)
                };
                let dash = if kind == BorderKind::Dashed {
                    thickness * 3.
                } else {
                    thickness
                };
                let step = dash + thickness;
                let mut at = ((visible_start - start) / step).floor().max(0.) * step;
                let end = (visible_start + visible_length - start).min(length);
                while at < end {
                    let size = dash.min(length - at);
                    let part = if horizontal {
                        Rect {
                            x: start + at,
                            width: size,
                            ..rect
                        }
                    } else {
                        Rect {
                            y: start + at,
                            height: size,
                            ..rect
                        }
                    };
                    if kind == BorderKind::Dotted && thickness > 1. {
                        if self.charge(part)?
                            && let Some(dot) = PathBuilder::from_circle(
                                (part.x + part.width * 0.5) as f32,
                                (part.y + part.height * 0.5) as f32,
                                (part.width.min(part.height) * 0.5) as f32,
                            )
                        {
                            let mut paint = Paint::default();
                            paint.set_color(color);
                            self.pixmap.fill_path(
                                &dot,
                                &paint,
                                tiny_skia::FillRule::Winding,
                                Transform::identity(),
                                if self.use_mask {
                                    self.mask.as_ref()
                                } else {
                                    None
                                },
                            );
                        }
                    } else {
                        self.rect(part, color)?;
                    }
                    at += step;
                }
            }
            BorderKind::Groove | BorderKind::Ridge | BorderKind::Inset | BorderKind::Outset
                if thickness >= 2. =>
            {
                let dark_first = matches!(kind, BorderKind::Groove | BorderKind::Outset);
                let tone = |dark| {
                    let shade = |value| {
                        if dark {
                            value * 0.55
                        } else {
                            value * 0.55 + 0.45
                        }
                    };
                    Color::from_rgba(
                        shade(color.red()),
                        shade(color.green()),
                        shade(color.blue()),
                        color.alpha(),
                    )
                    .unwrap_or(color)
                };
                let first = (thickness * 0.5).round();
                self.rect(stripe(0., first), tone(dark_first))?;
                self.rect(stripe(first, thickness - first), tone(!dark_first))?;
            }
            _ => self.rect(rect, color)?,
        }
        Ok(())
    }
    fn image(&mut self, index: usize) -> Result<()> {
        self.prepare(self.scene.images[index].node)?;
        let image = &self.scene.images[index];
        let r = self.view.rect(image.node, image.rect);
        self.bitmap(r, &image.bitmap)
    }
    fn bitmap(&mut self, r: Rect, b: &rook_image::Bitmap) -> Result<()> {
        if !self.charge(r)? {
            return Ok(());
        }
        self.work = self
            .work
            .saturating_add(u64::from(b.width) * u64::from(b.height));
        if self.work > MAX_WORK {
            return Err("native paint pixel work budget exceeded".into());
        }
        let mut data = b.rgba.to_vec();
        // Decoder pixels are straight RGBA; the CPU painter uses premultiplied RGBA.
        for p in data.as_chunks_mut::<4>().0 {
            for n in 0..3 {
                p[n] = ((u16::from(p[n]) * u16::from(p[3]) + 127) / 255) as u8;
            }
        }
        let size =
            tiny_skia::IntSize::from_wh(b.width, b.height).ok_or("native image dimensions")?;
        let source = Pixmap::from_vec(data, size).ok_or("native image pixels")?;
        let transform = Transform::from_row(
            (r.width / f64::from(b.width)) as f32,
            0.,
            0.,
            (r.height / f64::from(b.height)) as f32,
            r.x as f32,
            r.y as f32,
        );
        let paint = Paint {
            shader: tiny_skia::Pattern::new(
                source.as_ref(),
                tiny_skia::SpreadMode::Pad,
                tiny_skia::FilterQuality::Bilinear,
                1.,
                transform,
            ),
            ..Paint::default()
        };
        if let Some(rect) =
            tiny_skia::Rect::from_xywh(r.x as f32, r.y as f32, r.width as f32, r.height as f32)
        {
            self.pixmap.fill_rect(
                rect,
                &paint,
                Transform::identity(),
                if self.use_mask {
                    self.mask.as_ref()
                } else {
                    None
                },
            );
        }
        Ok(())
    }
    fn text(&mut self, index: usize) -> Result<()> {
        let text = &self.scene.text[index];
        if !text.visible || text.size == 0. {
            return Ok(());
        }
        let visual = if text.inside_marker {
            self.view.content_visual(text.node)
        } else {
            self.view.visual(text.node)
        };
        let offset = visual.offset;
        let clip = text.clip.map_or(visual.clip, |clip| {
            visual.clip.intersection(clip.offset(offset.x, offset.y))
        });
        let ink = text
            .marker_symbol
            .map(|symbol| symbol.bounds(text).offset(offset.x, offset.y))
            .or_else(|| {
                text.ink
                    .map(|ink| ink.offset(text.x + offset.x, text.baseline + offset.y))
            });
        if ink.is_none_or(|ink| {
            let visible = ink.intersection(clip);
            visible.width <= 0. || visible.height <= 0.
        }) {
            return Ok(());
        }
        self.set_clip(clip)?;
        let c = color(&text.color)?;
        if c.alpha() == 0. {
            return Ok(());
        }
        let mut p = Paint::default();
        p.set_color(c);
        if let Some(symbol) = text.marker_symbol {
            let rect = symbol.bounds(text).offset(offset.x, offset.y);
            if self.charge(rect)?
                && let Some(path) = symbol.path(rect)
            {
                self.pixmap.fill_path(
                    &path,
                    &p,
                    tiny_skia::FillRule::EvenOdd,
                    Transform::identity(),
                    if self.use_mask {
                        self.mask.as_ref()
                    } else {
                        None
                    },
                );
            }
            return Ok(());
        }
        for g in &text.glyphs {
            let (units, bounds) = rook_font::glyph_bounds(g.font, g.id)?;
            let Some(b) = bounds else {
                continue;
            };
            let scale = text.size / f64::from(units);
            let r = Rect {
                x: text.x + offset.x + g.x + f64::from(b[0]) * scale,
                y: text.baseline + offset.y - g.y - f64::from(b[3]) * scale,
                width: (f64::from(b[2]) - f64::from(b[0])) * scale,
                height: (f64::from(b[3]) - f64::from(b[1])) * scale,
            };
            if !self.charge(r)? {
                continue;
            }
            let key = (g.font, g.id);
            if !self.glyphs.contains_key(&key) {
                if self.glyphs.len() >= 2048 {
                    return Err("native paint glyph cache budget exceeded".into());
                }
                let (_, commands) = rook_font::contours(g.font, g.id)?;
                self.contours = self
                    .contours
                    .saturating_add(commands.len() * std::mem::size_of::<rook_font::Contour>());
                if self.contours > 4 * 1024 * 1024 {
                    return Err("native paint contour budget exceeded".into());
                }
                let mut path = PathBuilder::new();
                for command in commands {
                    use rook_font::Contour::*;
                    match command {
                        Move(x, y) => path.move_to(x, y),
                        Line(x, y) => path.line_to(x, y),
                        Quad(a, b, x, y) => path.quad_to(a, b, x, y),
                        Cubic(a, b, c, d, x, y) => path.cubic_to(a, b, c, d, x, y),
                        Close => path.close(),
                    }
                }
                self.glyphs.insert(key, path.finish());
            }
            if let Some(path) = &self.glyphs[&key] {
                self.pixmap.fill_path(
                    path,
                    &p,
                    tiny_skia::FillRule::Winding,
                    Transform::from_row(
                        scale as f32,
                        0.,
                        0.,
                        -scale as f32,
                        (text.x + offset.x + g.x) as f32,
                        (text.baseline + offset.y - g.y) as f32,
                    ),
                    if self.use_mask {
                        self.mask.as_ref()
                    } else {
                        None
                    },
                );
            }
        }
        Ok(())
    }
    fn foreground(&mut self, id: NodeId, root: NodeId) -> Result<()> {
        if let Some(s) = self.states.get(&id).copied() {
            if s.hidden {
                return Ok(());
            }
            if id != root && self.scene.layers.contains(id) {
                return Ok(());
            }
            if id != root && s.atomic {
                return self.format(id);
            }
            if id != root && s.inline {
                self.background(id)?;
            }
            if vector::is_root(self.doc, id) {
                self.vector(id)?;
                return Ok(());
            }
            if s.visible {
                self.widget(id)?;
                if let Some(surface) = self.embedded_frames.get(&self.scene.flat.origin(id))
                    && let Some(metrics) = self.scene.boxes.get(&id)
                {
                    self.prepare(id)?;
                    self.bitmap(self.view.rect(id, metrics.content), surface)?;
                }
            }
            if s.visible
                && let Some(indices) = self.image_nodes.get(&id).cloned()
            {
                for i in indices {
                    self.image(i)?;
                }
            }
        }
        if let Some(indices) = self.text_nodes.get(&id).cloned() {
            for i in indices {
                self.text(i)?;
            }
        }
        for c in self.children(id)? {
            self.foreground(c, root)?;
        }
        Ok(())
    }
    fn widget(&mut self, id: NodeId) -> Result<()> {
        let Some(w) = self.scene.widgets.iter().find(|w| w.node == id).copied() else {
            return Ok(());
        };
        if !w.themed {
            return Ok(());
        }
        self.prepare(id)?;
        let r = self.view.rect(id, w.rect);
        let c = if w.disabled {
            Color::from_rgba8(170, 175, 182, 255)
        } else if w.focused {
            Color::from_rgba8(23, 105, 224, 255)
        } else {
            Color::from_rgba8(100, 110, 122, 255)
        };
        if matches!(w.kind, widgets::Kind::Radio) {
            let radius = (r.width.min(r.height) / 2. - 1.).max(0.);
            if let Some(path) = PathBuilder::from_circle(
                (r.x + r.width / 2.) as f32,
                (r.y + r.height / 2.) as f32,
                radius as f32,
            ) && self.charge(r)?
            {
                let mut p = Paint::default();
                p.set_color(c);
                self.pixmap.stroke_path(
                    &path,
                    &p,
                    &tiny_skia::Stroke {
                        width: 1.,
                        ..Default::default()
                    },
                    Transform::identity(),
                    if self.use_mask {
                        self.mask.as_ref()
                    } else {
                        None
                    },
                );
            }
        } else {
            for b in [
                Rect {
                    x: r.x,
                    y: r.y,
                    width: r.width,
                    height: 1.,
                },
                Rect {
                    x: r.x,
                    y: r.y + r.height - 1.,
                    width: r.width,
                    height: 1.,
                },
                Rect {
                    x: r.x,
                    y: r.y,
                    width: 1.,
                    height: r.height,
                },
                Rect {
                    x: r.x + r.width - 1.,
                    y: r.y,
                    width: 1.,
                    height: r.height,
                },
            ] {
                self.rect(b, c)?;
            }
        }
        if w.checked {
            let mut p = PathBuilder::new();
            if w.kind == widgets::Kind::Radio {
                if let Some(path) = PathBuilder::from_circle(
                    (r.x + r.width / 2.) as f32,
                    (r.y + r.height / 2.) as f32,
                    (r.width.min(r.height) * 0.22) as f32,
                ) {
                    self.widget_path(&path, c, false, r)?;
                }
            } else {
                p.move_to((r.x + r.width * 0.2) as f32, (r.y + r.height * 0.5) as f32);
                p.line_to(
                    (r.x + r.width * 0.43) as f32,
                    (r.y + r.height * 0.75) as f32,
                );
                p.line_to((r.x + r.width * 0.8) as f32, (r.y + r.height * 0.25) as f32);
                if let Some(path) = p.finish() {
                    self.widget_path(&path, c, true, r)?;
                }
            }
        }
        if w.kind == widgets::Kind::Select {
            let n = r.width.min(r.height) * 0.2;
            let mut p = PathBuilder::new();
            p.move_to(
                (r.x + r.width - n * 2.) as f32,
                (r.y + r.height * 0.4) as f32,
            );
            p.line_to(
                (r.x + r.width - n * 1.5) as f32,
                (r.y + r.height * 0.6) as f32,
            );
            p.line_to((r.x + r.width - n) as f32, (r.y + r.height * 0.4) as f32);
            if let Some(path) = p.finish() {
                self.widget_path(&path, c, true, r)?;
            }
        }
        Ok(())
    }
    fn widget_path(
        &mut self,
        path: &tiny_skia::Path,
        c: Color,
        stroke: bool,
        r: Rect,
    ) -> Result<()> {
        if !self.charge(r)? {
            return Ok(());
        }
        let mut p = Paint::default();
        p.set_color(c);
        let mask = if self.use_mask {
            self.mask.as_ref()
        } else {
            None
        };
        if stroke {
            self.pixmap.stroke_path(
                path,
                &p,
                &tiny_skia::Stroke {
                    width: 1.5,
                    line_cap: tiny_skia::LineCap::Round,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Default::default()
                },
                Transform::identity(),
                mask,
            );
        } else {
            self.pixmap.fill_path(
                path,
                &p,
                tiny_skia::FillRule::Winding,
                Transform::identity(),
                mask,
            );
        }
        Ok(())
    }
    fn vector(&mut self, id: NodeId) -> Result<()> {
        self.prepare(id)?;
        let run = self
            .scene
            .vectors
            .iter()
            .find(|v| v.node == id)
            .ok_or("Missing SVG scene")?;
        let origin = self.view.rect(id, run.rect);
        let clip = self.clip;
        if let Some(c) = self.view.scroll_boxes.get(&id) {
            let projected = self.clip.intersection(origin);
            self.clip = Rect {
                x: if c.clip_x { projected.x } else { clip.x },
                y: if c.clip_y { projected.y } else { clip.y },
                width: if c.clip_x {
                    projected.width
                } else {
                    clip.width
                },
                height: if c.clip_y {
                    projected.height
                } else {
                    clip.height
                },
            };
        }

        // Use the same bounded mask builder as native HTML ancestor clipping.
        let projected = self.clip;
        self.paint_vector(&run.data.items, origin.x, origin.y, projected)?;
        self.clip = clip;
        Ok(())
    }
    fn paint_vector(&mut self, items: &[vector::Item], x: f64, y: f64, clip: Rect) -> Result<()> {
        for item in items {
            match item {
                vector::Item::Group { opacity, items } => {
                    if *opacity == 0. {
                        continue;
                    }
                    self.layer(*opacity, |p| p.paint_vector(items, x, y, clip))?;
                }
                vector::Item::Clip { geometry, items } => {
                    if geometry.shapes.is_empty() {
                        continue;
                    }
                    self.svg_effect(
                        1,
                        geometry.shapes.len() + 1,
                        |p| {
                            let mut mask =
                                tiny_skia::Mask::new(p.pixmap.width(), p.pixmap.height())
                                    .ok_or("SVG clip allocation failed")?;
                            let offset = Transform::from_translate(x as f32, y as f32);
                            for (path, rule) in &geometry.shapes {
                                mask.fill_path(path, *rule, true, offset);
                            }
                            Ok(mask)
                        },
                        |p| p.paint_vector(items, x, y, clip),
                    )?;
                }
                vector::Item::Mask { source, items } => {
                    let Some(region) = &source.region else {
                        continue;
                    };
                    self.svg_effect(
                        2,
                        4,
                        |p| {
                            let surface =
                                p.capture_layer(|p| p.paint_vector(&source.items, x, y, clip))?;
                            let mask_type = if source.luminance {
                                tiny_skia::MaskType::Luminance
                            } else {
                                tiny_skia::MaskType::Alpha
                            };
                            let mut mask =
                                tiny_skia::Mask::from_pixmap(surface.as_ref(), mask_type);
                            drop(surface);
                            mask.intersect_path(
                                region,
                                tiny_skia::FillRule::Winding,
                                true,
                                Transform::from_translate(x as f32, y as f32),
                            );
                            Ok(mask)
                        },
                        |p| p.paint_vector(items, x, y, clip),
                    )?;
                }
                vector::Item::Shape(s) => {
                    if !s.visible {
                        continue;
                    }
                    self.set_clip(clip)?;
                    if !self.charge(s.bounds.offset(x, y))? {
                        continue;
                    }
                    let paint = Paint {
                        shader: s.fill.clone(),
                        ..Paint::default()
                    };
                    self.pixmap.fill_path(
                        &s.path,
                        &paint,
                        s.rule,
                        Transform::from_translate(x as f32, y as f32),
                        if self.use_mask {
                            self.mask.as_ref()
                        } else {
                            None
                        },
                    );
                }
            }
        }
        Ok(())
    }
    fn format(&mut self, id: NodeId) -> Result<()> {
        self.backgrounds(id, id)?;
        self.foreground(id, id)
    }
    fn context(&mut self, id: NodeId) -> Result<()> {
        let opacity = self.states.get(&id).map_or(1., |s| s.opacity);
        let canvas = if self.deferred_canvas && self.doc.is_html(id, "html") {
            self.canvas.map(|i| self.states[&i].color)
        } else {
            None
        };
        let render = |p: &mut Self| {
            if let Some(color) = canvas {
                p.pixmap.fill(color);
            }
            let (negative, positive) = p.scene.layers.groups(id);
            if negative.is_empty() {
                p.format(id)?;
            } else {
                p.background(id)?;
                for &child in negative {
                    p.context(child)?;
                }
                for child in p.children(id)? {
                    p.backgrounds(child, id)?;
                }
                p.collapsed_table_borders(id)?;
                p.foreground(id, id)?;
            }
            for &child in positive {
                p.context(child)?;
            }
            Ok(())
        };
        if opacity == 0. {
            return Ok(());
        }
        if let Some(mask) = self.scene.masks.get(&id) {
            self.image_mask(id, mask, opacity, render)
        } else if opacity < 1. {
            self.layer(opacity, render)
        } else {
            render(self)
        }
    }
    fn image_mask(
        &mut self,
        id: NodeId,
        mask: &super::mask::MaskStyle,
        opacity: f32,
        render: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let Some(image) = mask
            .url
            .as_ref()
            .and_then(|url| self.mask_images.get(url))
            .cloned()
        else {
            return Ok(());
        };
        let Some(area) = self.scene.boxes.get(&id).map(|b| b.border).or_else(|| {
            self.scene
                .rects
                .get(&id)?
                .iter()
                .copied()
                .reduce(Rect::union)
        }) else {
            return Ok(());
        };
        let area = self.view.rect(id, area);
        let clipped = area
            .intersection(self.view.visual(id).clip)
            .intersection(Rect {
                width: f64::from(self.pixmap.width()),
                height: f64::from(self.pixmap.height()),
                ..Rect::default()
            });
        if clipped.width <= 0. || clipped.height <= 0. {
            return Ok(());
        }
        let (left, top) = (clipped.x.floor() as i32, clipped.y.floor() as i32);
        let Some(bounds) = IntRect::from_ltrb(
            left,
            top,
            (clipped.x + clipped.width).ceil() as i32,
            (clipped.y + clipped.height).ceil() as i32,
        ) else {
            return Ok(());
        };
        let (width, height) = (bounds.width(), bounds.height());
        self.work = self
            .work
            .saturating_add(u64::from(width) * u64::from(height) * 3);
        if self.work > MAX_WORK {
            return Err("native CSS mask pixel work budget exceeded".into());
        }

        let mut layer = if self.scene.flat.origin(id) != id
            && self.scene.flat.children(self.doc, id)?.is_empty()
            && !self.text_nodes.contains_key(&id)
            && !self.borders.contains_key(&id)
            && self.scene.layers.groups(id).0.is_empty()
            && self.scene.layers.groups(id).1.is_empty()
            && let Some(state) = self.states.get(&id)
        {
            // A generated icon with empty content has only its colored border box.
            if !state.visible || state.hidden {
                return Ok(());
            }
            let mut pixels = Pixmap::new(width, height).ok_or("CSS mask icon allocation failed")?;
            pixels.fill(state.color);
            pixels
        } else {
            self.capture_layer(render)?
                .clone_rect(bounds)
                .ok_or("CSS mask crop allocation failed")?
        };
        let geometry = mask.geometry(&image, area);
        for (index, pixel) in layer
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let x = f64::from(left) + (index % width as usize) as f64;
            let y = f64::from(top) + (index / width as usize) as f64;
            let cover_x =
                ((x + 1.).min(clipped.x + clipped.width) - x.max(clipped.x)).clamp(0., 1.);
            let cover_y =
                ((y + 1.).min(clipped.y + clipped.height) - y.max(clipped.y)).clamp(0., 1.);
            let a = (f64::from(mask.alpha(&image, geometry, x + 0.5, y + 0.5)) * cover_x * cover_y)
                .round() as u16;
            for channel in pixel {
                *channel = ((u16::from(*channel) * a + 127) / 255) as u8;
            }
        }
        self.pixmap.draw_pixmap(
            left,
            top,
            layer.as_ref(),
            &tiny_skia::PixmapPaint {
                opacity,
                ..Default::default()
            },
            Transform::identity(),
            None,
        );
        Ok(())
    }

    fn layer(&mut self, opacity: f32, render: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        self.composite_layer(opacity, None, render)
    }
    fn svg_effect(
        &mut self,
        buffers: usize,
        passes: usize,
        prepare: impl FnOnce(&mut Self) -> Result<tiny_skia::Mask>,
        render: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let pixels = self.pixmap.data().len() / 4;
        let bytes = pixels * buffers;
        if self.layer_bytes.saturating_add(bytes) > 32 * 1024 * 1024 {
            return Err("native SVG mask memory budget exceeded".into());
        }
        self.work = self.work.saturating_add((pixels * passes) as u64);
        if self.work > MAX_WORK {
            return Err("native SVG mask work budget exceeded".into());
        }
        self.layer_bytes += bytes;
        let result = prepare(self).and_then(|mask| self.composite_layer(1., Some(&mask), render));
        self.layer_bytes -= bytes;
        result
    }
    fn capture_layer(&mut self, render: impl FnOnce(&mut Self) -> Result<()>) -> Result<Pixmap> {
        let bytes = self.pixmap.data().len();
        if self.layer_depth >= 8 || self.layer_bytes.saturating_add(bytes) > 32 * 1024 * 1024 {
            return Err("native paint live layer budget exceeded".into());
        }
        self.work = self.work.saturating_add((bytes / 4 * 2) as u64);
        if self.work > MAX_WORK {
            return Err("native paint layer work budget exceeded".into());
        }
        let mut parent = Pixmap::new(self.pixmap.width(), self.pixmap.height())
            .ok_or("native opacity layer allocation failed")?;
        std::mem::swap(&mut self.pixmap, &mut parent);
        self.layer_depth += 1;
        self.layer_bytes += bytes;
        let result = render(self);
        std::mem::swap(&mut self.pixmap, &mut parent);
        self.layer_depth -= 1;
        self.layer_bytes -= bytes;
        result?;
        Ok(parent)
    }
    fn composite_layer(
        &mut self,
        opacity: f32,
        mask: Option<&tiny_skia::Mask>,
        render: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let parent = self.capture_layer(render)?;
        self.pixmap.draw_pixmap(
            0,
            0,
            parent.as_ref(),
            &tiny_skia::PixmapPaint {
                opacity,
                ..Default::default()
            },
            Transform::identity(),
            mask,
        );
        Ok(())
    }
}
pub fn render(scene: &Scene, doc: &Document, styles: &mut Styles) -> Result<Vec<u8>> {
    let view = crate::view::View::new(scene, doc, styles, &BTreeMap::new())?;
    render_view(scene, doc, styles, &view)
}
#[derive(Clone, Copy, Debug)]
pub(super) struct PaintStyle {
    state: State,
    borders: Option<BorderPaint>,
}

pub(super) fn retained_style_bytes(style: &Result<PaintStyle>) -> usize {
    std::mem::size_of::<Result<PaintStyle>>()
        + 128
        + style.as_ref().err().map_or(0, |err| err.capacity())
}

pub(super) fn prepare_style(
    scene: &Scene,
    doc: &Document,
    id: NodeId,
    s: &BTreeMap<String, String>,
) -> Result<PaintStyle> {
    let mut widths = if scene.collapsed_box_borders.contains(&id) {
        [0.; 4]
    } else {
        scene.boxes.get(&id).map_or([0.; 4], |b| b.border_widths)
    };
    for (_, fragment_widths) in scene.inline_borders.get(&id).into_iter().flatten() {
        for (width, fragment_width) in widths.iter_mut().zip(fragment_widths) {
            *width = width.max(*fragment_width);
        }
    }
    let borders = if widths != [0.; 4] {
        let mut colors = [Color::TRANSPARENT; 4];
        let mut kinds = [BorderKind::Solid; 4];
        for (i, (style, color_key)) in [
            ("border-top-style", "border-top-color"),
            ("border-right-style", "border-right-color"),
            ("border-bottom-style", "border-bottom-color"),
            ("border-left-style", "border-left-color"),
        ]
        .into_iter()
        .enumerate()
        {
            if widths[i] == 0. {
                continue;
            }
            let c = color(&s[color_key])?;
            colors[i] = match s[style].as_str() {
                "solid" => c,
                "dotted" => {
                    kinds[i] = BorderKind::Dotted;
                    c
                }
                "dashed" => {
                    kinds[i] = BorderKind::Dashed;
                    c
                }
                "double" => {
                    kinds[i] = BorderKind::Double;
                    c
                }
                "inset" | "outset" => {
                    let dark = matches!(i, 0 | 3) == (s[style] == "inset");
                    let shade = |v: f32| if dark { v * 0.55 } else { 0.45 + v * 0.55 };
                    Color::from_rgba(shade(c.red()), shade(c.green()), shade(c.blue()), c.alpha())
                        .ok_or("Invalid native border color")?
                }
                _ => return Err(unsupported("native border paint style")),
            };
        }
        Some(BorderPaint { colors, kinds })
    } else {
        None
    };
    let display = s.get("display").map(String::as_str).unwrap_or("inline");
    Ok(PaintStyle {
        borders,
        state: State {
            color: color(
                s.get("background-color")
                    .map(String::as_str)
                    .unwrap_or("rgba(0, 0, 0, 0)"),
            )?,
            visible: s.get("visibility").is_none_or(|v| v == "visible"),
            hidden: s.get("opacity").is_some_and(|v| v == "0"),
            inline: display == "inline",
            atomic: vector::is_root(doc, id)
                || matches!(display, "inline-block" | "inline-flex" | "inline-grid")
                || s.get("opacity").is_some_and(|v| v != "1"),
            flex: matches!(display, "flex" | "inline-flex"),
            order: s.get("order").and_then(|s| s.parse().ok()).unwrap_or(0),
            opacity: s.get("opacity").and_then(|s| s.parse().ok()).unwrap_or(1.),
        },
    })
}

pub fn render_view(
    scene: &Scene,
    doc: &Document,
    styles: &mut Styles,
    view: &crate::view::View,
) -> Result<Vec<u8>> {
    render_view_with_masks(scene, doc, styles, view, &BTreeMap::new())
}

pub fn render_view_with_masks(
    scene: &Scene,
    doc: &Document,
    styles: &mut Styles,
    view: &crate::view::View,
    masks: &BTreeMap<String, Arc<MaskBitmap>>,
) -> Result<Vec<u8>> {
    render_view_with_frames(scene, doc, styles, view, masks, &BTreeMap::new(), true)
}

pub fn render_view_with_frames(
    scene: &Scene,
    doc: &Document,
    styles: &mut Styles,
    view: &crate::view::View,
    masks: &BTreeMap<String, Arc<MaskBitmap>>,
    embedded_frames: &BTreeMap<NodeId, rook_image::Bitmap>,
    opaque: bool,
) -> Result<Vec<u8>> {
    let env = styles.environment();
    let pixels = u64::from(env.width) * u64::from(env.height);
    if pixels > MAX_PIXELS {
        return Err("native paint viewport pixel budget exceeded".into());
    }
    let mut states = BTreeMap::new();
    let mut borders = BTreeMap::new();
    let use_scene_style = scene.style_key == Some((doc.identity(), doc.revision(), env));
    for id in scene.rects.keys() {
        if !matches!(scene.flat.kind(doc, *id)?, Kind::Element(_)) {
            continue;
        }
        let paint = if (use_scene_style || scene.flat.origin(*id) != *id)
            && let Some(paint) = scene.paint_styles.get(id)
        {
            paint.as_ref().copied().map_err(String::clone)?
        } else {
            let s = styles.computed_properties(doc, *id)?;
            prepare_style(scene, doc, *id, &s)?
        };
        states.insert(*id, paint.state);
        if let Some(colors) = paint.borders {
            borders.insert(*id, colors);
        }
    }
    for id in states.keys().copied().collect::<Vec<_>>() {
        let mut p = scene.flat.parent(doc, id)?;
        let mut hidden = false;
        while let Some(parent) = p {
            if states.get(&parent).is_some_and(|s| s.hidden) {
                hidden = true;
                break;
            }
            p = scene.flat.parent(doc, parent)?;
        }
        if hidden {
            states.get_mut(&id).unwrap().hidden = true;
        }
        if scene
            .flat
            .parent(doc, id)?
            .is_some_and(|p| states.get(&p).is_some_and(|s| s.flex))
        {
            states.get_mut(&id).unwrap().atomic = true;
        }
    }
    let canvas = ["html", "body"]
        .iter()
        .filter_map(|tag| doc.query(0, tag).ok()?.first().copied())
        .find(|id| {
            states
                .get(id)
                .is_some_and(|s| s.color.alpha() != 0. && s.visible && !s.hidden)
        });
    let mut text_nodes: BTreeMap<NodeId, Vec<usize>> = BTreeMap::new();
    let mut image_nodes: BTreeMap<NodeId, Vec<usize>> = BTreeMap::new();
    for (i, t) in scene.text.iter().enumerate() {
        text_nodes.entry(t.node).or_default().push(i);
    }
    for (i, t) in scene.images.iter().enumerate() {
        image_nodes.entry(t.node).or_default().push(i);
    }
    let deferred_canvas = doc
        .query(0, "html")?
        .first()
        .is_some_and(|id| states.get(id).is_some_and(|s| s.opacity < 1.));
    let mut painter = Painter::new(
        scene,
        doc,
        view,
        masks,
        embedded_frames,
        env.width,
        env.height,
    )?;
    painter.states = states;
    painter.borders = borders;
    painter.canvas = canvas;
    painter.deferred_canvas = deferred_canvas;
    painter.text_nodes = text_nodes;
    painter.image_nodes = image_nodes;
    if opaque {
        painter.pixmap.fill(Color::WHITE);
    }
    if !deferred_canvas && let Some(id) = canvas {
        painter.pixmap.fill(painter.states[&id].color);
    }
    painter.context(0)?;
    let mut rgba = painter.pixmap.take();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let a = pixel[3];
        if opaque && a != 255 {
            for c in &mut pixel[..3] {
                *c = c.saturating_add(255 - a);
            }
            pixel[3] = 255;
        } else if !opaque && a != 0 && a != 255 {
            // PNG samples are straight RGBA even though the painter uses
            // premultiplied channels. Preserve child canvas transparency.
            for c in &mut pixel[..3] {
                *c = ((u16::from(*c) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8;
            }
        }
    }
    rook_image::encode_frame(env.width, env.height, &rgba)
}

/// Decode an isolated static image used by an already-authorized CSS mask.
pub fn decode_mask(bytes: &[u8], mime: &str, budget: usize) -> Result<MaskBitmap> {
    if mime != "image/svg+xml" {
        let image = rook_image::decode_with_budget(bytes, mime, budget)?;
        return Ok(MaskBitmap::from_rgba(
            image.width,
            image.height,
            (f64::from(image.width), f64::from(image.height)),
            &image.rgba,
            false,
        ));
    }
    let source = std::str::from_utf8(bytes).map_err(|_| "SVG mask must be UTF-8")?;
    let mut source = source.trim_start_matches('\u{feff}').trim_start();
    if source.starts_with("<?xml ") {
        source = source
            .split_once("?>")
            .ok_or("unterminated SVG declaration")?
            .1
            .trim_start();
    }
    if !source.strip_prefix("<svg").is_some_and(|suffix| {
        suffix.starts_with(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
    }) {
        return Err("SVG mask root missing".into());
    }
    let mut doc = Document::parse_with_scripting(source, false)?;
    let root = doc
        .query(0, "svg")?
        .first()
        .copied()
        .filter(|&id| vector::is_root(&doc, id))
        .ok_or("SVG mask root missing")?;
    let (w, h, ratio) = vector::natural(&doc, root);
    let (w, h) = match (w, h, ratio) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some(r)) => (w, w / r),
        (None, Some(h), Some(r)) => (h * r, h),
        (None, None, Some(r)) if r >= 2. => (300., 300. / r),
        (None, None, Some(r)) => (150. * r, 150.),
        (w, h, _) => (w.unwrap_or(300.), h.unwrap_or(150.)),
    };
    if !(w > 0. && h > 0. && w.is_finite() && h.is_finite()) {
        return Err("invalid SVG mask dimensions".into());
    }
    // Bound the decoded icon surface independently of the CSS destination box.
    let scale = (192. / w.max(h)).min(2.);
    let (width, height) = ((w * scale).ceil() as u32, (h * scale).ceil() as u32);
    if width as usize * height as usize * 4 > budget {
        return Err("CSS mask decoded byte budget exceeded".into());
    }
    // External SVG without a viewBox still scales when used as a CSS image.
    // Preserve its original viewport for supersampling.
    if doc.attr_ns(root, "", "viewBox")?.is_none() {
        doc.set_attr_ns(root, "", "viewBox", &format!("0 0 {w} {h}"))?;
    }
    let svg = vector::build(
        &doc,
        &mut Styles::default(),
        root,
        f64::from(width),
        f64::from(height),
    )?;
    let scene = Scene::default();
    let view = view::View::default();
    let masks = BTreeMap::default();
    let frames = BTreeMap::new();
    let mut painter = Painter::new(&scene, &doc, &view, &masks, &frames, width, height)?;
    let clip = painter.clip;
    painter.paint_vector(&svg.items, 0., 0., clip)?;
    Ok(MaskBitmap::from_rgba(
        width,
        height,
        (w, h),
        painter.pixmap.data(),
        true,
    ))
}
