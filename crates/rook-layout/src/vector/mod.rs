//! Native static inline SVG scene: typed paths, local references and bounded expansion.
mod dash;
mod effects;
mod path;
use super::*;
use rook_dom::ComputedStyle;
use std::sync::Arc;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Path, PathBuilder, Point, Shader, Stroke, Transform,
};
pub fn is_root(doc: &Document, id: NodeId) -> bool {
    doc.node(id).is_ok_and(|n| {
        n.namespace == Namespace::Svg && matches!(&n.kind,Kind::Element(t) if t=="svg")
    })
}
#[derive(Debug)]
pub struct Shape {
    pub path: Arc<Path>,
    pub fill: Shader<'static>,
    pub rule: FillRule,
    pub visible: bool,
    pub bounds: Rect,
}
#[derive(Debug)]
pub enum Item {
    Shape(Shape),
    Group {
        opacity: f32,
        items: Vec<Item>,
    },
    Clip {
        geometry: Arc<Clip>,
        items: Vec<Item>,
    },
    Mask {
        source: Mask,
        items: Vec<Item>,
    },
}
#[derive(Debug)]
pub struct Clip {
    pub shapes: Vec<(Arc<Path>, FillRule)>,
}
#[derive(Debug)]
pub struct Mask {
    pub items: Vec<Item>,
    pub region: Option<Path>,
    pub luminance: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum WalkMode {
    Scene,
    Mask,
    Clip,
}
#[derive(Default)]
struct Bounds {
    world: Option<Rect>,
    parent: Option<Rect>,
}
#[derive(Debug, Clone)]
pub struct Hit {
    pub path: Arc<Path>,
    pub stroke: Option<Arc<Path>>,
    pub fill: bool,
    pub rule: FillRule,
    pub visible: bool,
    pub box_only: bool,
    clips: Vec<Arc<Clip>>,
}
impl Hit {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        if !self.visible {
            return false;
        }
        let mut mask = match tiny_skia::Mask::new(1, 1) {
            Some(m) => m,
            None => return false,
        };
        let t = Transform::from_translate((0.5 - x) as f32, (0.5 - y) as f32);
        for clip in &self.clips {
            mask.clear();
            for (path, rule) in &clip.shapes {
                mask.fill_path(path, *rule, false, t);
            }
            if mask.data()[0] == 0 {
                return false;
            }
        }
        if self.box_only {
            return rect(&self.path).contains(x, y);
        }
        mask.clear();
        if self.fill {
            mask.fill_path(&self.path, self.rule, false, t);
        }
        if let Some(stroke) = &self.stroke {
            mask.fill_path(stroke, FillRule::Winding, false, t);
        }
        mask.data()[0] != 0
    }
}
#[derive(Debug, Default)]
pub struct Vector {
    pub items: Vec<Item>,
    pub bounds: BTreeMap<NodeId, Rect>,
    pub hits: BTreeMap<NodeId, Vec<Hit>>,
    pub retained: usize,
    pub hit_order: Vec<(NodeId, Hit)>,
}
struct Builder<'a> {
    doc: &'a Document,
    styles: &'a mut Styles,
    ids: BTreeMap<String, NodeId>,
    view: (f64, f64),
    out: Vector,
    visits: usize,
    segments: usize,
    dash_intervals: usize,
    source: usize,
    refs: Vec<NodeId>,
}
fn value<'a>(s: &'a ComputedStyle, k: &str) -> &'a str {
    s.values.get(k).map(String::as_str).unwrap_or("")
}
fn numeric(s: &str) -> Result<f64> {
    let n = s.parse::<f64>().map_err(|_| unsupported("SVG number"))?;
    if !n.is_finite() || n.abs() > 1_000_000. {
        return Err("SVG length limit exceeded".into());
    }
    Ok(n)
}
fn len(s: &str, base: f64, font: f64) -> Result<f64> {
    if s.is_empty() {
        return Ok(0.);
    }
    if let Some(s) = s.strip_suffix('%') {
        return Ok(numeric(s)? * base / 100.);
    }
    if let Some(s) = s.strip_suffix("px") {
        return numeric(s);
    }
    if let Some(s) = s.strip_suffix("em") {
        return Ok(numeric(s)? * font);
    }
    numeric(s)
}
fn solid(s: &str, opacity: f32) -> Result<Option<Shader<'static>>> {
    if s == "none" {
        return Ok(None);
    }
    let mut color = crate::raster::color(s)?;
    color.set_alpha((color.alpha() * opacity).clamp(0., 1.));
    Ok(Some(Shader::SolidColor(color)))
}
fn union(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.union(b)),
        _ => a.or(b),
    }
}
fn map_rect(r: Rect, t: Transform) -> Rect {
    let x = r.x as f32;
    let y = r.y as f32;
    let right = (r.x + r.width) as f32;
    let bottom = (r.y + r.height) as f32;
    let mut points = [
        Point::from_xy(x, y),
        Point::from_xy(right, y),
        Point::from_xy(x, bottom),
        Point::from_xy(right, bottom),
    ];
    t.map_points(&mut points);
    let left = points.iter().map(|p| p.x).reduce(f32::min).unwrap();
    let top = points.iter().map(|p| p.y).reduce(f32::min).unwrap();
    let right = points.iter().map(|p| p.x).reduce(f32::max).unwrap();
    let bottom = points.iter().map(|p| p.y).reduce(f32::max).unwrap();
    Rect {
        x: f64::from(left),
        y: f64::from(top),
        width: f64::from(right - left),
        height: f64::from(bottom - top),
    }
}
fn rect(path: &Path) -> Rect {
    let b = path.compute_tight_bounds().unwrap_or_else(|| path.bounds());
    Rect {
        x: f64::from(b.x()),
        y: f64::from(b.y()),
        width: f64::from(b.width()),
        height: f64::from(b.height()),
    }
}
// Intrinsic dimensions and ratio are separate: a lone width without a
// viewBox does not create a 2:1 intrinsic ratio from the default object size.
pub fn natural(doc: &Document, id: NodeId) -> (Option<f64>, Option<f64>, Option<f64>) {
    let parse = |key| {
        doc.attr_ns(id, "", key)
            .ok()
            .flatten()
            .and_then(|s| s.strip_suffix("px").unwrap_or(s).parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n >= 0. && *n <= 1_000_000.)
    };
    let w = parse("width");
    let h = parse("height");
    let mut ratio = w
        .zip(h)
        .filter(|(w, h)| *w > 0. && *h > 0.)
        .map(|(w, h)| w / h);
    if ratio.is_none()
        && let Ok(Some(s)) = doc.attr_ns(id, "", "viewBox")
        && let Ok(mut p) = path::Numbers::new(s)
    {
        let parsed = (|| -> Result<(f64, f64)> {
            let _ = p.number()?;
            let _ = p.number()?;
            let w = p.number()?;
            let h = p.number()?;
            if p.more() {
                return Err(unsupported("SVG viewBox"));
            }
            Ok((w, h))
        })();
        if let Ok((vw, vh)) = parsed
            && vw > 0.
            && vh > 0.
        {
            ratio = Some(vw / vh);
        }
    }
    (w, h, ratio)
}
pub fn build(
    doc: &Document,
    styles: &mut Styles,
    id: NodeId,
    w: f64,
    h: f64,
) -> Result<Arc<Vector>> {
    if w <= 0. || h <= 0. {
        return Ok(Arc::new(Vector::default()));
    }
    let mut b = Builder {
        doc,
        styles,
        ids: BTreeMap::new(),
        view: (w, h),
        out: Vector::default(),
        visits: 0,
        segments: 0,
        source: 0,
        refs: vec![],
        dash_intervals: 0,
    };
    let mut nodes = vec![id];
    let mut at = 0;
    while at < nodes.len() {
        let n = nodes[at];
        if let Some(key) = doc.attr_ns(n, "", "id")? {
            b.ids.entry(key.into()).or_insert(n);
        }
        nodes.extend(&doc.node(n)?.children);
        at += 1;
        if nodes.len() > 512 {
            return Err("SVG source node budget exceeded".into());
        }
    }
    let mut t = Transform::identity();
    if let Some(raw) = doc.attr_ns(id, "", "viewBox")? {
        let mut p = path::Numbers::new(raw)?;
        let x = p.number()?;
        let y = p.number()?;
        let vw = p.number()?;
        let vh = p.number()?;
        if p.more() || vw <= 0. || vh <= 0. {
            return Err(unsupported("SVG viewBox"));
        }
        b.view = (vw, vh);
        let aspect = doc
            .attr_ns(id, "", "preserveAspectRatio")?
            .unwrap_or("xMidYMid meet");
        let words: Vec<_> = aspect.split_whitespace().collect();
        let sx = w / vw;
        let sy = h / vh;
        let (sx, sy, dx, dy) = if words == ["none"] {
            (sx, sy, 0., 0.)
        } else {
            let align = words.first().copied().unwrap_or("xMidYMid");
            let mode = words.get(1).copied().unwrap_or("meet");
            if words.len() > 2
                || !matches!(mode, "meet" | "slice")
                || !matches!(
                    align,
                    "xMinYMin"
                        | "xMidYMin"
                        | "xMaxYMin"
                        | "xMinYMid"
                        | "xMidYMid"
                        | "xMaxYMid"
                        | "xMinYMax"
                        | "xMidYMax"
                        | "xMaxYMax"
                )
            {
                return Err(unsupported("SVG aspect ratio"));
            }
            let scale = if mode == "slice" {
                sx.max(sy)
            } else {
                sx.min(sy)
            };
            let ax = if align.starts_with("xMin") {
                0.
            } else if align.starts_with("xMax") {
                1.
            } else {
                0.5
            };
            let ay = if align.ends_with("YMin") {
                0.
            } else if align.ends_with("YMax") {
                1.
            } else {
                0.5
            };
            (scale, scale, (w - vw * scale) * ax, (h - vh * scale) * ay)
        };
        t = Transform::from_row(
            sx as f32,
            0.,
            0.,
            sy as f32,
            (dx - x * sx) as f32,
            (dy - y * sy) as f32,
        );
    }
    let (items, _) = b.walk(id, t, None, None, 0, true, WalkMode::Scene)?;
    b.out.items = items;
    for (target, hit) in &b.out.hit_order {
        b.out.hits.entry(*target).or_default().push(hit.clone());
    }
    b.out.retained = b
        .out
        .retained
        .saturating_add(b.visits * 256 + b.out.hit_order.len() * 128 + b.out.bounds.len() * 128);
    if b.out.retained > 4 * 1024 * 1024 {
        return Err("SVG retained scene budget exceeded".into());
    }
    Ok(Arc::new(b.out))
}
impl Builder<'_> {
    fn attribute(&self, id: NodeId, key: &str, base: f64, font: f64) -> Result<f64> {
        len(self.doc.attr_ns(id, "", key)?.unwrap_or("0"), base, font)
    }
    fn bounds(&mut self, id: NodeId, r: Rect) {
        self.out
            .bounds
            .entry(id)
            .and_modify(|v| *v = v.union(r))
            .or_insert(r);
    }
    #[allow(clippy::too_many_arguments)]
    fn walk(
        &mut self,
        id: NodeId,
        mut t: Transform,
        parent: Option<ComputedStyle>,
        target: Option<NodeId>,
        depth: usize,
        root: bool,
        mode: WalkMode,
    ) -> Result<(Vec<Item>, Bounds)> {
        self.visits += 1;
        if self.visits > 1024 || depth > 32 || self.refs.len() > 16 {
            return Err("SVG expansion/depth budget exceeded".into());
        }
        let n = self.doc.node(id)?;
        let Kind::Element(tag) = &n.kind else {
            return Ok((vec![], Bounds::default()));
        };
        let tag = tag.clone();
        if n.namespace != Namespace::Svg {
            return Err(unsupported("SVG foreign content"));
        }
        let shadow = parent.is_some();
        let style = if let Some(parent) = parent {
            self.styles.computed_with_parent(self.doc, id, parent)?
        } else {
            self.styles.computed(self.doc, id)?
        };
        if value(&style, "display") == "none" {
            return Ok((vec![], Bounds::default()));
        }
        if matches!(
            tag.as_str(),
            "defs"
                | "title"
                | "desc"
                | "metadata"
                | "script"
                | "style"
                | "clipPath"
                | "mask"
                | "linearGradient"
                | "radialGradient"
                | "stop"
                | "pattern"
        ) {
            return Ok((vec![], Bounds::default()));
        }
        for key in [
            "filter",
            "marker-start",
            "marker-mid",
            "marker-end",
            "vector-effect",
        ] {
            if self.doc.attr_ns(id, "", key)?.is_some_and(|s| s != "none") {
                return Err(unsupported("SVG advanced paint"));
            }
        }
        let mut local = Transform::identity();
        if let Some(s) = self.doc.attr_ns(id, "", "transform")? {
            if root {
                return Err(unsupported("SVG root transform / CSS transform box"));
            }
            local = path::transform(s)?;
            t = t.pre_concat(local);
        }
        let font = value(&style, "font-size")
            .trim_end_matches("px")
            .parse::<f64>()
            .unwrap_or(16.);
        let mut items = Vec::new();
        let mut bounds: Option<Rect> = None;
        let mut local_bounds: Option<Rect> = None;
        let first_hit = self.out.hit_order.len();
        if tag == "use" {
            let href = self
                .doc
                .attr_ns(id, "", "href")?
                .or(self
                    .doc
                    .attr_ns(id, "http://www.w3.org/1999/xlink", "href")?)
                .unwrap_or("");
            let Some(key) = href.strip_prefix('#') else {
                return Err(unsupported("SVG external use reference"));
            };
            if let Some(&source) = self.ids.get(key) {
                if self.refs.contains(&source) {
                    return Err("SVG use cycle rejected".into());
                }
                self.refs.push(source);
                let x = self.attribute(id, "x", self.view.0, font)?;
                let y = self.attribute(id, "y", self.view.1, font)?;
                let result = self.walk(
                    source,
                    t.pre_translate(x as f32, y as f32),
                    Some(style.clone()),
                    Some(target.unwrap_or(id)),
                    depth + 1,
                    false,
                    mode,
                );
                self.refs.pop();
                let (child, r) = result?;
                items = child;
                bounds = r.world;
                local_bounds = r.parent.map(|r| r.offset(x, y));
            }
        } else if matches!(tag.as_str(), "svg" | "g" | "a") {
            if tag == "svg" && !root {
                return Err(unsupported("SVG nested viewport"));
            }
            for child in self.doc.node(id)?.children.clone() {
                let (child, r) = self.walk(
                    child,
                    t,
                    shadow.then(|| style.clone()),
                    target,
                    depth + 1,
                    false,
                    mode,
                )?;
                items.extend(child);
                bounds = union(bounds, r.world);
                local_bounds = union(local_bounds, r.parent);
            }
        } else {
            let mut pb = PathBuilder::new();
            let number = |key: &str, base: f64| self.attribute(id, key, base, font);
            let path = match tag.as_str() {
                "path" => {
                    let source = self.doc.attr_ns(id, "", "d")?.unwrap_or("");
                    self.source += source.len();
                    if self.source > 65536 {
                        return Err("SVG path source budget exceeded".into());
                    }
                    path::data(source)?
                }
                "rect" => {
                    let x = number("x", self.view.0)?;
                    let y = number("y", self.view.1)?;
                    let width = if value(&style, "width") != "auto" {
                        len(value(&style, "width"), self.view.0, font)?
                    } else {
                        number("width", self.view.0)?
                    };
                    let height = if value(&style, "height") != "auto" {
                        len(value(&style, "height"), self.view.1, font)?
                    } else {
                        number("height", self.view.1)?
                    };
                    if self.doc.attr_ns(id, "", "rx")?.is_some()
                        || self.doc.attr_ns(id, "", "ry")?.is_some()
                    {
                        return Err(unsupported("SVG rounded rectangle"));
                    }
                    if width <= 0. || height <= 0. {
                        None
                    } else {
                        tiny_skia::Rect::from_xywh(x as f32, y as f32, width as f32, height as f32)
                            .map(PathBuilder::from_rect)
                    }
                }
                "circle" => PathBuilder::from_circle(
                    number("cx", self.view.0)? as f32,
                    number("cy", self.view.1)? as f32,
                    number("r", self.view.0.hypot(self.view.1) / 2_f64.sqrt())? as f32,
                ),
                "ellipse" => {
                    let x = number("cx", self.view.0)?;
                    let y = number("cy", self.view.1)?;
                    let rx = number("rx", self.view.0)?;
                    let ry = number("ry", self.view.1)?;
                    tiny_skia::Rect::from_xywh(
                        (x - rx) as f32,
                        (y - ry) as f32,
                        (rx * 2.) as f32,
                        (ry * 2.) as f32,
                    )
                    .and_then(PathBuilder::from_oval)
                }
                "line" => {
                    pb.move_to(
                        number("x1", self.view.0)? as f32,
                        number("y1", self.view.1)? as f32,
                    );
                    pb.line_to(
                        number("x2", self.view.0)? as f32,
                        number("y2", self.view.1)? as f32,
                    );
                    pb.finish()
                }
                "polyline" | "polygon" => {
                    let mut p =
                        path::Numbers::new(self.doc.attr_ns(id, "", "points")?.unwrap_or(""))?;
                    let mut first = true;
                    let mut count = 0;
                    while p.more() {
                        let x = p.number()? as f32;
                        let y = p.number()? as f32;
                        if first {
                            pb.move_to(x, y);
                            first = false;
                        } else {
                            pb.line_to(x, y);
                        }
                        count += 1;
                        if count > 8192 {
                            return Err("SVG polygon point budget exceeded".into());
                        }
                    }
                    if tag == "polygon" {
                        pb.close();
                    }
                    pb.finish()
                }
                _ => return Err(unsupported("SVG element")),
            };
            if let Some(path) = path {
                let object = rect(&path);
                local_bounds = Some(object);
                let added = path.segments().count();
                self.segments += added;
                if self.segments > 8192 {
                    return Err("SVG scene segment budget exceeded".into());
                }
                let width = len(
                    value(&style, "stroke-width"),
                    self.view.0.hypot(self.view.1) / 2_f64.sqrt(),
                    font,
                )? as f32;
                if width > 4096. {
                    return Err("SVG stroke width budget exceeded".into());
                }
                let stroke = Stroke {
                    width,
                    line_cap: match value(&style, "stroke-linecap") {
                        "round" => LineCap::Round,
                        "square" => LineCap::Square,
                        _ => LineCap::Butt,
                    },
                    line_join: match value(&style, "stroke-linejoin") {
                        "round" => LineJoin::Round,
                        "bevel" => LineJoin::Bevel,
                        _ => LineJoin::Miter,
                    },
                    miter_limit: value(&style, "stroke-miterlimit").parse().unwrap_or(4.),
                    ..Default::default()
                };
                let fill = if mode == WalkMode::Clip {
                    Some(Shader::SolidColor(Color::WHITE))
                } else {
                    self.shape_paint(id, &style, "fill", t, object)?
                };
                let stroke_color = if mode == WalkMode::Clip {
                    None
                } else {
                    self.shape_paint(id, &style, "stroke", t, object)?
                };
                let outline = if width > 0. && mode != WalkMode::Clip {
                    self.stroke_outline(id, &path, &stroke, &style, font)?
                        .and_then(|p| p.transform(t))
                        .map(Arc::new)
                } else {
                    None
                };
                if let Some(path) = path.transform(t) {
                    let r = rect(&path);
                    if [r.x, r.y, r.width, r.height]
                        .iter()
                        .any(|x| !x.is_finite() || x.abs() > 10_000_000.)
                    {
                        return Err("SVG transformed coordinate limit exceeded".into());
                    }
                    let outline_segments = outline.as_ref().map_or(0, |p| p.segments().count());
                    if outline_segments > 32768 {
                        return Err("SVG stroke outline segment budget exceeded".into());
                    }
                    self.out.retained = self
                        .out
                        .retained
                        .saturating_add((added * 2 + outline_segments) * 64 + 512);
                    if self.out.retained > 4 * 1024 * 1024 {
                        return Err("SVG retained path budget exceeded".into());
                    }
                    let path = Arc::new(path);
                    let rule_property = if mode == WalkMode::Clip {
                        "clip-rule"
                    } else {
                        "fill-rule"
                    };
                    let rule = if value(&style, rule_property) == "evenodd" {
                        FillRule::EvenOdd
                    } else {
                        FillRule::Winding
                    };
                    let visible = value(&style, "visibility") == "visible";
                    if mode == WalkMode::Scene {
                        let pe = value(&style, "pointer-events");
                        let require_visible = pe == "auto" || pe.starts_with("visible");
                        let only_fill = matches!(pe, "fill" | "visiblefill");
                        let only_stroke = matches!(pe, "stroke" | "visiblestroke");
                        let painted = matches!(pe, "auto" | "painted" | "visiblepainted");
                        let hit = Hit {
                            path: path.clone(),
                            stroke: if only_fill || painted && stroke_color.is_none() {
                                None
                            } else {
                                outline.clone()
                            },
                            fill: !only_stroke && (!painted || fill.is_some()),
                            rule,
                            visible: pe != "none" && (!require_visible || visible),
                            box_only: pe == "bounding-box",
                            clips: Vec::new(),
                        };
                        self.out.hit_order.push((target.unwrap_or(id), hit));
                    }
                    if let Some(fill) = fill {
                        items.push(Item::Shape(Shape {
                            bounds: r,
                            path,
                            fill,
                            rule,
                            visible,
                        }));
                    }
                    // Strokes are expanded in user space before affine transformation.
                    if let Some(outline) = outline
                        && let Some(color) = stroke_color
                    {
                        items.push(Item::Shape(Shape {
                            bounds: rect(&outline),
                            path: outline,
                            fill: color,
                            rule: FillRule::Winding,
                            visible,
                        }));
                    }
                    bounds = Some(r);
                }
            }
        }
        if mode == WalkMode::Scene
            && let Some(r) = bounds
        {
            self.bounds(target.unwrap_or(id), r);
        }
        let clip = self.effect_reference(id, &style, "clip-path", "clipPath")?;
        let mask = self.effect_reference(id, &style, "mask", "mask")?;
        if mode == WalkMode::Clip && (clip.is_some() || mask.is_some()) {
            return Err(unsupported("nested SVG clipping resources"));
        }
        if let Some(clip) = clip {
            let geometry = Arc::new(self.clip_resource(clip, t, local_bounds, depth + 1)?);
            for (_, hit) in &mut self.out.hit_order[first_hit..] {
                hit.clips.push(geometry.clone());
                self.out.retained = self.out.retained.saturating_add(32);
            }
            items = vec![Item::Clip { geometry, items }];
        }
        if let Some(mask) = mask {
            let source = self.mask_resource(mask, t, local_bounds, depth + 1)?;
            items = vec![Item::Mask { source, items }];
        }
        let opacity = if root || mode == WalkMode::Clip {
            1.
        } else {
            value(&style, "opacity").parse::<f32>().unwrap_or(1.)
        };
        if opacity < 1. {
            items = vec![Item::Group { opacity, items }];
        }
        Ok((
            items,
            Bounds {
                world: bounds,
                parent: local_bounds.map(|r| map_rect(r, local)),
            },
        ))
    }
}
