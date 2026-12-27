//! View projection is independent of layout: native scroll offsets and ancestor clips.
use super::*;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct Visual {
    pub offset: Point,
    pub clip: Rect,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollBox {
    pub width: f64,
    pub height: f64,
    pub client_width: f64,
    pub client_height: f64,
    pub x: bool,
    pub y: bool,
    pub clip_x: bool,
    pub clip_y: bool,
    pub port: Rect,
    pub unsupported_origin: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Overflow {
    Visible,
    Clip,
    Scroll,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ScrollStyle {
    overflow: [Overflow; 2],
    margins: [f64; 2],
    block: bool,
    pub(super) rtl: bool,
    reverse: bool,
}

const SCROLL_MARGIN_SIDES: [usize; 2] =
    [rook_css::prop::MARGIN_RIGHT, rook_css::prop::MARGIN_BOTTOM];

#[derive(Clone, Copy, Debug)]
pub(super) struct ScrollStyleSpec {
    overflow: [Overflow; 2],
    fixed_margins: [Option<f64>; 2],
    inline: bool,
    rtl: bool,
    reverse: bool,
}

impl ScrollStyleSpec {
    pub(super) fn new(values: &StyleValues) -> Self {
        use rook_css::prop;
        Self {
            overflow: [prop::OVERFLOW_X, prop::OVERFLOW_Y].map(|axis| match values.at(axis) {
                "visible" => Overflow::Visible,
                "hidden" | "auto" | "scroll" => Overflow::Scroll,
                _ => Overflow::Clip,
            }),
            fixed_margins: SCROLL_MARGIN_SIDES.map(|side| {
                let value = values.at(side);
                (!value.contains('%')).then(|| length(value, None).unwrap_or(0.))
            }),
            inline: values.at(prop::DISPLAY) == "inline",
            rtl: values.at(prop::DIRECTION) == "rtl",
            reverse: matches!(
                values.at(prop::FLEX_DIRECTION),
                "row-reverse" | "column-reverse"
            ),
        }
    }

    pub(super) fn for_node(
        &self,
        scene: &Scene,
        doc: &Document,
        node: NodeId,
        values: &StyleValues,
        width: f64,
    ) -> Result<ScrollStyle> {
        let margins = if let [Some(right), Some(bottom)] = self.fixed_margins {
            [right, bottom]
        } else {
            let mut parent = scene.flat.parent(doc, node)?;
            let mut base = width;
            while let Some(id) = parent {
                if let Some(metrics) = scene.boxes.get(&id) {
                    base = metrics.content.width;
                    break;
                }
                parent = scene.flat.parent(doc, id)?;
            }
            std::array::from_fn(|axis| {
                self.fixed_margins[axis].unwrap_or_else(|| {
                    length(values.at(SCROLL_MARGIN_SIDES[axis]), Some(base)).unwrap_or(0.)
                })
            })
        };
        Ok(ScrollStyle {
            overflow: self.overflow,
            margins,
            block: !self.inline || vector::is_root(doc, node),
            rtl: self.rtl,
            reverse: self.reverse,
        })
    }
}

#[derive(Default, Debug)]
pub struct View {
    pub scroll_boxes: BTreeMap<NodeId, ScrollBox>,
    pub positions: BTreeMap<NodeId, Point>,
    pub visuals: BTreeMap<NodeId, Visual>,
}
impl Rect {
    pub fn intersection(self, b: Self) -> Self {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        Self {
            x,
            y,
            width: ((self.x + self.width).min(b.x + b.width) - x).max(0.),
            height: ((self.y + self.height).min(b.y + b.height) - y).max(0.),
        }
    }
    pub fn union(self, b: Self) -> Self {
        let x = self.x.min(b.x);
        let y = self.y.min(b.y);
        Self {
            x,
            y,
            width: (self.x + self.width).max(b.x + b.width) - x,
            height: (self.y + self.height).max(b.y + b.height) - y,
        }
    }
}
impl View {
    pub fn new(
        scene: &Scene,
        doc: &Document,
        styles: &mut Styles,
        requested: &BTreeMap<NodeId, Point>,
    ) -> Result<Self> {
        Self::new_with_deadline(scene, doc, styles, requested, None)
    }

    pub fn new_with_deadline(
        scene: &Scene,
        doc: &Document,
        styles: &mut Styles,
        requested: &BTreeMap<NodeId, Point>,
        deadline: Option<Instant>,
    ) -> Result<Self> {
        Self::project(scene, doc, styles, requested, true, deadline)
    }

    pub(super) fn scroll_metrics(
        scene: &Scene,
        doc: &Document,
        styles: &mut Styles,
        deadline: Option<Instant>,
    ) -> Result<Self> {
        Self::project(scene, doc, styles, &BTreeMap::new(), false, deadline)
    }

    fn project(
        scene: &Scene,
        doc: &Document,
        styles: &mut Styles,
        requested: &BTreeMap<NodeId, Point>,
        visuals: bool,
        deadline: Option<Instant>,
    ) -> Result<Self> {
        check_deadline(deadline)?;
        let env = styles.environment();
        let viewport = Rect {
            x: 0.,
            y: 0.,
            width: f64::from(env.width),
            height: f64::from(env.height),
        };
        let root = doc
            .node(0)?
            .children
            .iter()
            .copied()
            .find(|&n| doc.is_html(n, "html"));
        let body = doc.query_first(0, "body")?;
        let use_scene_style = scene.style_key == Some((doc.identity(), doc.revision(), env));
        let mut style_for = |id| {
            if (use_scene_style || scene.flat.origin(id) != id)
                && let Some(style) = scene.scroll_styles.get(&id)
            {
                return Ok(*style);
            }
            let values = styles.computed_properties(doc, id)?;
            ScrollStyleSpec::new(&values).for_node(scene, doc, id, &values, viewport.width)
        };
        let root_style = root.map(&mut style_for).transpose()?;
        let propagate_body = root_style.is_some_and(|s| s.overflow == [Overflow::Visible; 2]);
        let mut nodes = vec![0];
        let mut at = 0usize;
        while at < nodes.len() {
            if at.is_multiple_of(256) {
                check_deadline(deadline)?;
            }
            let n = nodes[at];
            nodes.extend(scene.flat.children(doc, n)?);
            at += 1;
            if nodes.len() > MAX_FRAGMENTS * 2 {
                return Err("view node budget exceeded".into());
            }
        }
        struct Projection<'a> {
            node: NodeId,
            metrics: &'a BoxMetrics,
            port: ScrollBox,
            margins: [f64; 2],
        }
        let mut extents: Vec<Option<Rect>> = vec![None; scene.flat.index_len(doc)];
        // Scene boxes are sparse. Keep their data dense and use the same
        // checked DOM/generated-node indices as the overflow extent table.
        let mut slots = vec![usize::MAX; extents.len()];
        let mut projections = Vec::with_capacity(scene.boxes.len());
        for (index, (&n, b)) in scene.boxes.iter().enumerate() {
            if index.is_multiple_of(256) {
                check_deadline(deadline)?;
            }
            let style = style_for(n)?;
            let replaced_frame = doc.is_html(n, "iframe");
            let padding_box = b.padding_box();
            let client = scene.table_wrappers.get(&n).copied().unwrap_or(padding_box);
            let special = Some(n) == root || (propagate_body && Some(n) == body);
            let [ox, oy] = if special {
                [Overflow::Visible; 2]
            } else {
                style.overflow
            };
            let can_clip = style.block && !replaced_frame;
            let can_scroll = can_clip && scene.flat.namespace(doc, n)? != &Namespace::Svg;
            let c = ScrollBox {
                unsupported_origin: style.rtl || style.reverse,
                client_width: client.width,
                client_height: client.height,
                port: if vector::is_root(doc, n) {
                    b.content
                } else {
                    padding_box
                },
                x: can_scroll && ox == Overflow::Scroll,
                y: can_scroll && oy == Overflow::Scroll,
                clip_x: can_clip && ox != Overflow::Visible,
                clip_y: can_clip && oy != Overflow::Visible,
                ..Default::default()
            };
            *slots.get_mut(n).ok_or("invalid scroll box node")? = projections.len();
            projections.push(Projection {
                node: n,
                metrics: b,
                port: c,
                margins: style.margins,
            });
        }
        // Bottom-up overflow propagation stops at each axis' clip/scrollport.
        for (index, &n) in nodes.iter().rev().enumerate() {
            if index.is_multiple_of(256) {
                check_deadline(deadline)?;
            }
            let mut extent = extents.get_mut(n).ok_or("invalid view node")?.take();
            let projection = projections.get_mut(slots[n]);
            if projection.is_none()
                && let Some(r) = if visuals {
                    scene
                        .rects
                        .get(&n)
                        .and_then(|rs| rs.iter().copied().reduce(Rect::union))
                } else {
                    scene.overflow_rects.get(n).copied().flatten()
                }
            {
                extent = Some(extent.map_or(r, |v| v.union(r)));
            }
            if extent.is_some() || projection.is_some() {
                let mut r = extent.unwrap_or_default();
                if let Some(projection) = projection {
                    let c = &mut projection.port;
                    let b = projection.metrics;
                    let p = b.padding;
                    c.width = c.client_width.max(if extent.is_some() {
                        r.x + r.width + if c.x { p[1] } else { 0. } - c.port.x
                    } else {
                        0.
                    });
                    c.height = c.client_height.max(if extent.is_some() {
                        r.y + r.height + if c.y { p[2] } else { 0. } - c.port.y
                    } else {
                        0.
                    });
                    r = c.port.union(if extent.is_some() { r } else { c.port });
                    if c.clip_x {
                        r.x = c.port.x;
                        r.width = c.port.width;
                    }
                    if c.clip_y {
                        r.y = c.port.y;
                        r.height = c.port.height;
                    }
                    r = r.union(b.border);
                    let [right, bottom] = projection.margins;
                    r = r.union(Rect {
                        width: (b.border.width + right).max(0.),
                        height: (b.border.height + bottom).max(0.),
                        ..b.border
                    });
                }
                if n == 0 {
                    extents[n] = Some(r);
                } else if let Some(parent) = scene.scroll_parent(doc, n)? {
                    let slot = extents.get_mut(parent).ok_or("invalid scroll parent")?;
                    *slot = Some(slot.map_or(r, |old| old.union(r)));
                }
            }
        }
        let extent = extents[0].unwrap_or_default();
        let page = ScrollBox {
            width: viewport.width.max(extent.x + extent.width),
            height: viewport
                .height
                .max(scene.height)
                .max(extent.y + extent.height),
            client_width: viewport.width,
            client_height: viewport.height,
            unsupported_origin: root_style.is_some_and(|s| s.rtl),
            x: true,
            y: true,
            port: viewport,
            ..Default::default()
        };
        let mut out = Self {
            scroll_boxes: projections
                .into_iter()
                .map(|projection| (projection.node, projection.port))
                .collect(),
            ..Self::default()
        };
        out.scroll_boxes.insert(0, page);
        if visuals {
            for (index, (&n, &p)) in requested.iter().enumerate() {
                if index.is_multiple_of(256) {
                    check_deadline(deadline)?;
                }
                let Some(c) = out.scroll_boxes.get(&n) else {
                    continue;
                };
                if c.unsupported_origin
                    && p != Point::default()
                    && (c.width > c.client_width || c.height > c.client_height)
                {
                    return Err(
                        "NotSupportedError: native RTL/reverse scroll origins are not implemented"
                            .into(),
                    );
                }
                let p = Point {
                    x: if c.x {
                        p.x.round()
                            .max(0.)
                            .min((c.width - c.client_width).max(0.).round())
                    } else {
                        0.
                    },
                    y: if c.y {
                        p.y.round()
                            .max(0.)
                            .min((c.height - c.client_height).max(0.).round())
                    } else {
                        0.
                    },
                };
                if p.x != 0. || p.y != 0. {
                    out.positions.insert(n, p);
                }
            }
            let mut sticky_work = Budget {
                deadline,
                ..Budget::default()
            };
            for (index, &n) in nodes.iter().enumerate() {
                if index.is_multiple_of(256) {
                    check_deadline(deadline)?;
                }
                let mut visual = Visual {
                    offset: Point::default(),
                    clip: viewport,
                };
                if let Some(parent) = scene.scroll_parent(doc, n)? {
                    visual = out.content_visual(parent);
                }
                if let Some(sticky) = scene.sticky_boxes.get(&n) {
                    let offset = sticky.project(scene, doc, &out, n, visual, &mut sticky_work)?;
                    visual.offset.x = coordinate(visual.offset.x + offset.x)?;
                    visual.offset.y = coordinate(visual.offset.y + offset.y)?;
                }
                out.visuals.insert(n, visual);
            }
        }
        if out.visuals.len() * (std::mem::size_of::<Visual>() + 128)
            + out.scroll_boxes.len() * (std::mem::size_of::<ScrollBox>() + 128)
            + out.positions.len() * (std::mem::size_of::<Point>() + 128)
            > 16 * 1024 * 1024
        {
            return Err("native view memory budget exceeded".into());
        }
        check_deadline(deadline)?;
        Ok(out)
    }
    pub fn visual(&self, n: NodeId) -> Visual {
        self.visuals.get(&n).copied().unwrap_or(Visual {
            offset: Point::default(),
            clip: Rect::default(),
        })
    }
    pub(super) fn content_visual(&self, n: NodeId) -> Visual {
        let mut visual = self.visual(n);
        if let Some(c) = self.scroll_boxes.get(&n) {
            let port = c.port.offset(visual.offset.x, visual.offset.y);
            let clip = visual.clip;
            if c.clip_x {
                visual.clip.x = clip.x.max(port.x);
                visual.clip.width =
                    ((clip.x + clip.width).min(port.x + port.width) - visual.clip.x).max(0.);
            }
            if c.clip_y {
                visual.clip.y = clip.y.max(port.y);
                visual.clip.height =
                    ((clip.y + clip.height).min(port.y + port.height) - visual.clip.y).max(0.);
            }
        }
        if let Some(p) = self.positions.get(&n) {
            visual.offset.x -= p.x;
            visual.offset.y -= p.y;
        }
        visual
    }
    pub fn rect(&self, n: NodeId, r: Rect) -> Rect {
        let v = self.visual(n);
        r.offset(v.offset.x, v.offset.y)
    }
    pub fn hit(&self, scene: &Scene, x: f64, y: f64) -> Option<NodeId> {
        scene.hits.iter().rev().find_map(|&(n, r)| {
            let v = self.visual(n);
            (!scene.non_pointer.contains(&n)
                && v.clip.contains(x, y)
                && r.offset(v.offset.x, v.offset.y).contains(x, y)
                && scene
                    .vectors
                    .iter()
                    .filter_map(|run| run.data.hits.get(&n).map(|h| (run, h)))
                    .all(|(run, hits)| {
                        let offset = self.visual(run.node).offset;
                        hits.iter().any(|h| {
                            h.contains(x - run.rect.x - offset.x, y - run.rect.y - offset.y)
                        })
                    }))
            .then_some(scene.flat.origin(n))
        })
    }
}
