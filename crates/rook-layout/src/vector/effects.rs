//! Local SVG paint resources. Resolution stays inside the current SVG tree.
use super::*;
use tiny_skia::{GradientStop, LinearGradient, SpreadMode};

const MAX_GRADIENT_STOPS: usize = 64;

fn object_space(t: Transform, bounds: Option<Rect>) -> Option<Transform> {
    let b = bounds.filter(|b| b.width > 0. && b.height > 0.)?;
    Some(t.pre_concat(Transform::from_row(
        b.width as f32,
        0.,
        0.,
        b.height as f32,
        b.x as f32,
        b.y as f32,
    )))
}

fn coordinate(value: &str, base: f64) -> Result<f64> {
    len(value.trim(), base, 16.)
}

fn starts_with_url(value: &str) -> bool {
    value
        .trim_start()
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("url("))
}

impl Builder<'_> {
    fn svg_tag(&self, id: NodeId, expected: &str) -> bool {
        self.doc.node(id).is_ok_and(|node| {
            node.namespace == Namespace::Svg
                && matches!(&node.kind, Kind::Element(tag) if tag == expected)
        })
    }

    fn href(&self, id: NodeId) -> Result<Option<&str>> {
        Ok(self.doc.attr_ns(id, "", "href")?.or(self.doc.attr_ns(
            id,
            "http://www.w3.org/1999/xlink",
            "href",
        )?))
    }

    pub(super) fn effect_reference(
        &self,
        id: NodeId,
        style: &ComputedStyle,
        property: &str,
        definition: &str,
    ) -> Result<Option<NodeId>> {
        let source = value(style, property);
        if source == "none" {
            if let Some(raw) = self.doc.attr_ns(id, "", property)?
                && raw.trim() != "none"
                && rook_css::fragment_url(&rook_css::tokenize(raw)?).is_none()
            {
                return Err(unsupported("SVG non-local effect reference"));
            }
            return Ok(None);
        }
        let tokens = rook_css::tokenize(source)?;
        let (fragment, fallback) =
            rook_css::fragment_url(&tokens).ok_or_else(|| unsupported("SVG effect syntax"))?;
        if !fallback.is_empty() {
            return Err(unsupported("SVG effect syntax"));
        }
        let target = self
            .ids
            .get(fragment)
            .copied()
            .filter(|id| self.svg_tag(*id, definition));
        if target.is_none() && property == "mask" {
            return Err(unsupported("unresolved SVG mask reference"));
        }
        Ok(target)
    }

    pub(super) fn shape_paint(
        &mut self,
        id: NodeId,
        style: &ComputedStyle,
        property: &str,
        t: Transform,
        object: Rect,
    ) -> Result<Option<Shader<'static>>> {
        let source = value(style, property);
        let opacity = value(
            style,
            if property == "fill" {
                "fill-opacity"
            } else {
                "stroke-opacity"
            },
        )
        .parse()
        .unwrap_or(1.);
        if !starts_with_url(source) {
            if let Some(raw) = self.doc.attr_ns(id, "", property)?
                && starts_with_url(raw)
                && rook_css::fragment_url(&rook_css::tokenize(raw)?).is_none()
            {
                return Err(unsupported("SVG non-local paint reference"));
            }
            return solid(source, opacity);
        }
        let tokens = rook_css::tokenize(source)?;
        let (fragment, fallback) =
            rook_css::fragment_url(&tokens).ok_or_else(|| unsupported("SVG paint reference"))?;
        if let Some(id) = self.ids.get(fragment).copied() {
            if !self.svg_tag(id, "linearGradient") {
                return Err(unsupported("SVG paint server type"));
            }
            if let Some(shader) = self.linear_gradient(id, t, object, opacity)? {
                return Ok(Some(shader));
            }
        }
        if fallback.is_empty() {
            return Ok(None);
        }
        let color = rook_css::serialize(fallback);
        solid(
            &rook_css::computed_color(&color, value(style, "color")),
            opacity,
        )
    }

    fn gradient_attribute(&self, chain: &[NodeId], property: &str) -> Result<Option<&str>> {
        for &id in chain {
            if let Some(value) = self.doc.attr_ns(id, "", property)? {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }

    fn linear_gradient(
        &mut self,
        id: NodeId,
        target: Transform,
        object: Rect,
        opacity: f32,
    ) -> Result<Option<Shader<'static>>> {
        let mut chain = vec![id];
        while let Some(href) = self.href(*chain.last().unwrap())? {
            let fragment = href
                .strip_prefix('#')
                .ok_or_else(|| unsupported("SVG external gradient reference"))?;
            let Some(next) = self.ids.get(fragment).copied() else {
                break;
            };
            if chain.len() >= 16 || chain.contains(&next) {
                return Err("SVG gradient reference cycle or depth budget exceeded".into());
            }
            if !self.svg_tag(next, "linearGradient") {
                return Err(unsupported("SVG gradient reference type"));
            }
            chain.push(next);
        }
        self.visits += chain.len();
        if self.visits > 1024 {
            return Err("SVG expansion/depth budget exceeded".into());
        }
        let (mut space, base) = match self
            .gradient_attribute(&chain, "gradientUnits")?
            .unwrap_or("objectBoundingBox")
        {
            "userSpaceOnUse" => (target, self.view),
            "objectBoundingBox" => {
                let Some(space) = object_space(target, Some(object)) else {
                    return Ok(None);
                };
                (space, (1., 1.))
            }
            _ => return Err(unsupported("SVG gradient coordinate units")),
        };
        if let Some(value) = self.gradient_attribute(&chain, "gradientTransform")? {
            space = space.pre_concat(path::transform(value)?);
        }
        let spread = match self
            .gradient_attribute(&chain, "spreadMethod")?
            .unwrap_or("pad")
        {
            "pad" => SpreadMode::Pad,
            "reflect" => SpreadMode::Reflect,
            "repeat" => SpreadMode::Repeat,
            _ => return Err(unsupported("SVG gradient spread")),
        };
        let at = |name, fallback, base| -> Result<f32> {
            Ok(coordinate(
                self.gradient_attribute(&chain, name)?.unwrap_or(fallback),
                base,
            )? as f32)
        };
        let start = Point::from_xy(at("x1", "0%", base.0)?, at("y1", "0%", base.1)?);
        let end = Point::from_xy(at("x2", "100%", base.0)?, at("y2", "0%", base.1)?);
        let mut stops = Vec::new();
        let mut previous = 0_f64;
        for id in chain {
            for child in self.doc.node(id)?.children.clone() {
                if !self.svg_tag(child, "stop") {
                    continue;
                }
                if stops.len() == MAX_GRADIENT_STOPS || self.visits >= 1024 {
                    return Err("SVG gradient stop budget exceeded".into());
                }
                self.visits += 1;
                let offset = self.doc.attr_ns(child, "", "offset")?.unwrap_or("0");
                let offset = if let Some(percent) = offset.trim().strip_suffix('%') {
                    numeric(percent)? / 100.
                } else {
                    numeric(offset.trim())?
                };
                previous = previous.max(offset.clamp(0., 1.));
                let style = self.styles.computed(self.doc, child)?;
                let mut color = crate::raster::color(value(&style, "stop-color"))?;
                let alpha: f32 = value(&style, "stop-opacity").parse().unwrap_or(1.);
                color.set_alpha((color.alpha() * alpha * opacity).clamp(0., 1.));
                stops.push(GradientStop::new(previous as f32, color));
            }
            if !stops.is_empty() {
                break;
            }
        }
        self.out.retained = self.out.retained.saturating_add(stops.len() * 64 + 256);
        Ok(LinearGradient::new(start, end, stops, spread, space))
    }

    fn resource_items(
        &mut self,
        id: NodeId,
        t: Transform,
        view: (f64, f64),
        depth: usize,
        mode: WalkMode,
    ) -> Result<Vec<Item>> {
        if self.refs.contains(&id) {
            return Err("SVG effect reference cycle rejected".into());
        }
        self.refs.push(id);
        let saved_view = std::mem::replace(&mut self.view, view);
        let result = (|| {
            let mut items = Vec::new();
            for child in self.doc.node(id)?.children.clone() {
                let (content, _) = self.walk(child, t, None, None, depth, false, mode)?;
                items.extend(content);
            }
            Ok(items)
        })();
        self.view = saved_view;
        self.refs.pop();
        result
    }

    pub(super) fn clip_resource(
        &mut self,
        id: NodeId,
        target: Transform,
        object: Option<Rect>,
        depth: usize,
    ) -> Result<Clip> {
        let (mut t, base) = match self
            .doc
            .attr_ns(id, "", "clipPathUnits")?
            .unwrap_or("userSpaceOnUse")
        {
            "userSpaceOnUse" => (target, self.view),
            "objectBoundingBox" => {
                let Some(t) = object_space(target, object) else {
                    return Ok(Clip { shapes: Vec::new() });
                };
                (t, (1., 1.))
            }
            _ => return Err(unsupported("SVG clip coordinate units")),
        };
        if let Some(raw) = self.doc.attr_ns(id, "", "transform")? {
            t = t.pre_concat(path::transform(raw)?);
        }
        let items = self.resource_items(id, t, base, depth, WalkMode::Clip)?;
        let mut shapes = Vec::new();
        for item in items {
            let Item::Shape(shape) = item else {
                return Err(unsupported("nested SVG clipping resources"));
            };
            if shape.visible {
                shapes.push((shape.path, shape.rule));
            }
        }
        Ok(Clip { shapes })
    }

    pub(super) fn mask_resource(
        &mut self,
        id: NodeId,
        target: Transform,
        object: Option<Rect>,
        depth: usize,
    ) -> Result<Mask> {
        let style = self.styles.computed(self.doc, id)?;
        let luminance = value(&style, "mask-type") != "alpha";
        let empty = || Mask {
            items: Vec::new(),
            region: None,
            luminance,
        };
        let box_space = object_space(target, object);
        let (region_t, base) = match self
            .doc
            .attr_ns(id, "", "maskUnits")?
            .unwrap_or("objectBoundingBox")
        {
            "userSpaceOnUse" => (target, self.view),
            "objectBoundingBox" => {
                let Some(t) = box_space else {
                    return Ok(empty());
                };
                (t, (1., 1.))
            }
            _ => return Err(unsupported("SVG mask region coordinate units")),
        };
        let size = |name, default, base| -> Result<f32> {
            Ok(coordinate(self.doc.attr_ns(id, "", name)?.unwrap_or(default), base)? as f32)
        };
        let bounds = tiny_skia::Rect::from_xywh(
            size("x", "-10%", base.0)?,
            size("y", "-10%", base.1)?,
            size("width", "120%", base.0)?,
            size("height", "120%", base.1)?,
        );
        let Some(region) = bounds
            .map(PathBuilder::from_rect)
            .and_then(|path| path.transform(region_t))
        else {
            return Ok(empty());
        };
        let (t, base) = match self
            .doc
            .attr_ns(id, "", "maskContentUnits")?
            .unwrap_or("userSpaceOnUse")
        {
            "userSpaceOnUse" => (target, self.view),
            "objectBoundingBox" => {
                let Some(t) = box_space else {
                    return Ok(empty());
                };
                (t, (1., 1.))
            }
            _ => return Err(unsupported("SVG mask content coordinate units")),
        };
        let items = self.resource_items(id, t, base, depth, WalkMode::Mask)?;
        Ok(Mask {
            items,
            region: Some(region),
            luminance,
        })
    }
}
