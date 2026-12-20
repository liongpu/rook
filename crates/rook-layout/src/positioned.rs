//! Deferred out-of-flow layout over finalized containing blocks.
use super::{view::Point, *};

#[derive(Clone, Copy, Debug)]
pub(super) enum Anchor {
    Block(NodeId),
    Viewport,
}
#[derive(Clone, Copy)]
struct ContainingBlock {
    anchor: Anchor,
    rect: Rect,
    rtl: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Pending {
    pub id: NodeId,
    pub static_rect: Rect,
    inline: Option<(f64, bool)>,
    pub inline_owner: Option<NodeId>,
    // Physical offsets measured from the formatting parent's border box.
    pub grid: [[Option<f64>; 2]; 2],
    pub align: [Alignment; 2],
}
#[derive(Clone, Copy)]
pub(super) enum Alignment {
    Start,
    Center,
    End,
}
impl Alignment {
    pub fn new(value: &str, inherited: &str) -> Self {
        let v = if value == "auto" { inherited } else { value };
        match v {
            "center" | "safe center" | "unsafe center" => Self::Center,
            "end" | "self-end" | "flex-end" | "right" => Self::End,
            _ => Self::Start,
        }
    }
    fn start(self, edge: f64, available: f64, size: f64, rtl: bool) -> f64 {
        let free = available - size;
        match self {
            Self::Center => edge + free / 2.,
            Self::Start if rtl => edge + free,
            Self::End if !rtl => edge + free,
            _ => edge,
        }
    }
}
impl Pending {
    pub fn flow(id: NodeId, rect: Rect) -> Self {
        Self {
            id,
            static_rect: rect,
            inline: None,
            inline_owner: None,
            grid: [[None; 2]; 2],
            align: [Alignment::Start; 2],
        }
    }

    pub fn inline(
        id: NodeId,
        owner: Option<NodeId>,
        x: f64,
        y: f64,
        width: f64,
        rtl: bool,
    ) -> Self {
        let mut pending = Self::flow(
            id,
            Rect {
                x,
                y,
                width: 0.,
                height: 0.,
            },
        );
        pending.inline = Some((if rtl { x } else { width - x }.max(0.), rtl));
        pending.inline_owner = owner;
        pending
    }
}

impl Style {
    pub(super) fn out_of_flow(&self) -> bool {
        matches!(self.get("position"), "absolute" | "fixed")
    }
    pub(super) fn containing_block(&self) -> bool {
        matches!(
            self.get("position"),
            "relative" | "absolute" | "fixed" | "sticky"
        )
    }
}
#[derive(Clone, Copy)]
struct Axis {
    size: f64,
    start: Option<f64>,
    end: Option<f64>,
    margins: [Option<f64>; 2],
    rtl: bool,
}
impl Axis {
    fn available(self, edges: f64) -> f64 {
        (self.size
            - self.start.unwrap_or(0.)
            - self.end.unwrap_or(0.)
            - self.margins.iter().flatten().sum::<f64>()
            - edges)
            .max(0.)
    }
    fn stretch(self, edges: f64) -> Option<f64> {
        self.start.zip(self.end).map(|_| self.available(edges))
    }
    fn place(
        self,
        size: f64,
        cb: f64,
        static_start: f64,
        static_size: f64,
        align: Alignment,
    ) -> f64 {
        let [a, b] = self.margins;
        let mut leading = a.unwrap_or(0.);
        let mut trailing = b.unwrap_or(0.);
        if let (Some(l), Some(r)) = (self.start, self.end) {
            let free = self.size - l - r - size - leading - trailing;
            match (a, b) {
                (None, None) if free >= 0. => {
                    leading = free / 2.;
                    trailing = leading;
                }
                (None, None) if self.rtl => leading = free,
                (None, None) => trailing = free,
                (None, Some(_)) => leading = free,
                (Some(_), None) => trailing = free,
                _ => {}
            }
        }
        if let Some(left) = self.start
            && (!self.rtl || self.end.is_none())
        {
            return cb + left + leading;
        }
        if let Some(right) = self.end {
            return cb + self.size - right - size - trailing;
        }
        align.start(
            static_start,
            static_size,
            size + leading + trailing,
            self.rtl,
        ) + leading
    }
}
impl Builder<'_> {
    pub(super) fn defer_positioned(&mut self, parent: NodeId, child: Pending) -> Result<()> {
        self.budget.work(1)?;
        self.positioned.entry(parent).or_default().push(child);
        Ok(())
    }

    pub(super) fn resolve_positioned(&mut self, tree: &mut Tree) -> Result<()> {
        if self.positioned.is_empty() {
            return Ok(());
        }
        let viewport = Rect {
            width: f64::from(self.viewport.width),
            height: f64::from(self.viewport.height),
            ..Default::default()
        };
        let initial = ContainingBlock {
            anchor: Anchor::Block(0),
            rect: viewport,
            rtl: self.style(tree.id)?.font.options.rtl,
        };
        self.resolve_descendants(tree, Point::default(), initial, viewport)
    }

    fn resolve_descendants(
        &mut self,
        tree: &mut Tree,
        parent: Point,
        containing: ContainingBlock,
        viewport: Rect,
    ) -> Result<()> {
        self.budget.work(1)?;
        let origin = Point {
            x: coordinate(parent.x + tree.x)?,
            y: coordinate(parent.y + tree.y)?,
        };
        let block = if matches!(self.flat.kind(self.doc, tree.id)?, Kind::Element(_))
            && self.style(tree.id)?.containing_block()
        {
            let [top, right, bottom, left] = tree.border_widths;
            ContainingBlock {
                anchor: Anchor::Block(tree.id),
                rect: Rect {
                    x: origin.x + left,
                    y: origin.y + top,
                    width: (tree.width - left - right).max(0.),
                    height: (tree.height - top - bottom).max(0.),
                },
                rtl: self.style(tree.id)?.font.options.rtl,
            }
        } else {
            containing
        };
        if let Some(pending) = self.positioned.remove(&tree.id) {
            let inline_blocks = self.inline_blocks(tree, &pending, origin)?;
            for entry in pending {
                let style = self.style(entry.id)?;
                let cb = if style.get("position") == "fixed" {
                    ContainingBlock {
                        anchor: Anchor::Viewport,
                        rect: viewport,
                        rtl: containing.rtl,
                    }
                } else {
                    entry
                        .inline_owner
                        .and_then(|id| inline_blocks.get(&id).copied())
                        .unwrap_or(block)
                };
                let mut rect = cb.rect;
                if matches!(cb.anchor, Anchor::Block(id) if id == tree.id) {
                    let [[left, right], [top, bottom]] = entry.grid;
                    let x = left.map_or(rect.x, |v| origin.x + v);
                    let y = top.map_or(rect.y, |v| origin.y + v);
                    let r = right.map_or(rect.x + rect.width, |v| origin.x + v);
                    let b = bottom.map_or(rect.y + rect.height, |v| origin.y + v);
                    rect = Rect {
                        x: x.min(r),
                        y: y.min(b),
                        width: (r - x).abs(),
                        height: (b - y).abs(),
                    };
                }
                let child =
                    self.positioned_box(entry, &style, origin, ContainingBlock { rect, ..cb })?;
                self.anchors.insert(entry.id, cb.anchor);
                tree.children.push(child);
            }
        }
        for child in &mut tree.children {
            self.resolve_descendants(child, origin, block, viewport)?;
        }
        Ok(())
    }

    fn inline_blocks(
        &mut self,
        tree: &Tree,
        pending: &[Pending],
        origin: Point,
    ) -> Result<BTreeMap<NodeId, ContainingBlock>> {
        let mut edges: BTreeMap<NodeId, Option<(Rect, Rect)>> = pending
            .iter()
            .filter_map(|entry| entry.inline_owner.map(|id| (id, None)))
            .collect();
        if edges.is_empty() {
            return Ok(BTreeMap::new());
        }
        for fragment in &tree.fragments {
            self.budget.work(1)?;
            let Some(edge) = edges.get_mut(&fragment.id) else {
                continue;
            };
            let widths = match fragment.kind {
                FragmentKind::InlineBorder(widths) => widths,
                FragmentKind::Normal => [0.; 4],
                _ => continue,
            };
            let rect = Rect {
                x: fragment.rect.x + widths[3],
                y: fragment.rect.y + widths[0],
                width: (fragment.rect.width - widths[1] - widths[3]).max(0.),
                height: (fragment.rect.height - widths[0] - widths[2]).max(0.),
            };
            match edge {
                Some((_, last)) => *last = rect,
                None => *edge = Some((rect, rect)),
            }
        }
        let mut blocks = BTreeMap::new();
        for (id, edge) in edges {
            let Some((first, last)) = edge else {
                continue;
            };
            let rtl = self.style(id)?.font.options.rtl;
            let (left, right) = if rtl {
                (last.x, first.x + first.width)
            } else {
                (first.x, last.x + last.width)
            };
            let rect = Rect {
                x: left,
                y: first.y,
                width: (right - left).max(0.),
                height: (last.y + last.height - first.y).max(0.),
            }
            .offset(origin.x, origin.y);
            blocks.insert(
                id,
                ContainingBlock {
                    anchor: Anchor::Block(id),
                    rect,
                    rtl,
                },
            );
        }
        Ok(blocks)
    }

    fn positioned_box(
        &mut self,
        entry: Pending,
        style: &Style,
        parent: Point,
        cb: ContainingBlock,
    ) -> Result<Tree> {
        let area = cb.rect;
        let width = area.width;
        let height = area.height;
        let axis = |w, start, end, m1, m2, rtl| Axis {
            size: w,
            start: style.length(start, Some(w)),
            end: style.length(end, Some(w)),
            margins: [style.length(m1, Some(width)), style.length(m2, Some(width))],
            rtl,
        };
        let horizontal = axis(
            width,
            "left",
            "right",
            "margin-left",
            "margin-right",
            cb.rtl,
        );
        let vertical = axis(
            height,
            "top",
            "bottom",
            "margin-top",
            "margin-bottom",
            false,
        );
        let [top, right, bottom, left] =
            combine_edges(style.padding(Some(width)), style.border_widths());
        let (px, py) = (left + right, top + bottom);
        let replaced = self.is_replaced(entry.id);
        let x_size = if replaced || style.get("width") != "auto" {
            None
        } else if let Some(stretch) = horizontal.stretch(px) {
            Some(stretch)
        } else {
            let (min, max) = self.intrinsic_content(entry.id, style)?;
            let static_space = if horizontal.start.is_none() && horizontal.end.is_none() {
                let space = entry
                    .inline
                    .map_or(entry.static_rect.width, |(width, _)| width);
                Some((space - px - horizontal.margins.iter().flatten().sum::<f64>()).max(0.))
            } else {
                None
            };
            Some(
                static_space
                    .unwrap_or(horizontal.available(px))
                    .max(min)
                    .min(max),
            )
        };
        let y_size = if !replaced && style.get("height") == "auto" {
            vertical.stretch(py)
        } else {
            None
        };
        let mut tree = self.sized_block(
            entry.id,
            width,
            Some(height),
            false,
            cb.rtl,
            Sizing {
                width: x_size,
                height: y_size,
                item: true,
                positioned: true,
                ..Default::default()
            },
        )?;
        let fallback = entry.static_rect.offset(parent.x, parent.y);
        let placement = if horizontal.start.is_none()
            && horizontal.end.is_none()
            && let Some((_, rtl)) = entry.inline
        {
            Axis { rtl, ..horizontal }
        } else {
            horizontal
        };
        tree.x = coordinate(
            placement.place(
                tree.width,
                area.x,
                fallback.x,
                fallback.width,
                entry.align[0],
            ) - parent.x,
        )?;
        tree.y = coordinate(
            vertical.place(
                tree.height,
                area.y,
                fallback.y,
                fallback.height,
                entry.align[1],
            ) - parent.y,
        )?;
        Ok(tree)
    }
}

impl Tree {
    pub(super) fn static_content(&self, height: f64) -> Rect {
        Rect {
            height,
            ..self.content
        }
    }
}
