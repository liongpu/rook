//! Sticky boxes keep their normal-flow geometry and move during view projection.
use super::{
    view::{Point, View, Visual},
    *,
};

#[derive(Debug)]
pub(super) struct Sticky {
    containing_node: NodeId,
    containing_rect: Rect,
    margins: [f64; 4],
    insets: [String; 4],
}

impl Sticky {
    pub fn new(
        scene: &Scene,
        doc: &Document,
        id: NodeId,
        style: &StyleValues,
        budget: &mut Budget,
    ) -> Result<Option<Self>> {
        use rook_css::prop;
        let sides = [prop::TOP, prop::RIGHT, prop::BOTTOM, prop::LEFT];
        if sides.iter().all(|&side| style.at(side) == "auto") {
            return Ok(None);
        }
        if !scene.boxes.contains_key(&id) || scene.flat.namespace(doc, id)? != &Namespace::Html {
            return Err(unsupported("sticky non-atomic inline or foreign box"));
        }
        if style.at(prop::DISPLAY).starts_with("table-") {
            return Err(unsupported("sticky internal table box"));
        }
        let mut ancestor = scene.flat.parent(doc, id)?;
        let mut container = None;
        while let Some(node) = ancestor {
            budget.work(1)?;
            if let Some(b) = scene.boxes.get(&node) {
                // A grid area sizes the item. Both reference engines constrain
                // its sticky movement to the grid container's content box.
                container = Some((node, b.content));
                break;
            }
            ancestor = scene.flat.parent(doc, node)?;
        }
        let (containing_node, containing_rect) =
            container.ok_or_else(|| unsupported("sticky initial containing block"))?;
        let margins = [
            prop::MARGIN_TOP,
            prop::MARGIN_RIGHT,
            prop::MARGIN_BOTTOM,
            prop::MARGIN_LEFT,
        ]
        .map(|pid| length(style.at(pid), Some(containing_rect.width)).unwrap_or(0.));
        Ok(Some(Self {
            containing_node,
            containing_rect,
            margins,
            insets: sides.map(|pid| style.at(pid).to_owned()),
        }))
    }

    pub fn retained_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + 128 + self.insets.iter().map(String::capacity).sum::<usize>()
    }

    pub fn project(
        &self,
        scene: &Scene,
        doc: &Document,
        view: &View,
        id: NodeId,
        normal: Visual,
        budget: &mut Budget,
    ) -> Result<Point> {
        let mut ancestor = scene.scroll_parent(doc, id)?;
        let mut scroll_node = 0;
        while let Some(node) = ancestor {
            budget.work(1)?;
            if view
                .scroll_boxes
                .get(&node)
                .is_some_and(|port| port.x || port.y)
            {
                scroll_node = node;
                break;
            }
            ancestor = scene.scroll_parent(doc, node)?;
        }
        let scrollbox = view.scroll_boxes[&scroll_node];
        let scroll_offset = view.visual(scroll_node).offset;
        let port = scrollbox.port.offset(scroll_offset.x, scroll_offset.y);
        let containing_offset = view.content_visual(self.containing_node).offset;
        let mut containing = self
            .containing_rect
            .offset(containing_offset.x, containing_offset.y);
        if scroll_node == self.containing_node {
            // A block that is itself the scroll container contains its scrollable
            // contents beyond the visible padding box.
            let [top, right, bottom, left] = scene.boxes[&self.containing_node].padding;
            containing.width = containing.width.max(scrollbox.width - left - right);
            containing.height = containing.height.max(scrollbox.height - top - bottom);
        }
        let border = scene.boxes[&id]
            .border
            .offset(normal.offset.x, normal.offset.y);
        let bases = [port.height, port.width, port.height, port.width];
        let [top, right, bottom, left] =
            std::array::from_fn(|i| length(&self.insets[i], Some(bases[i])));
        let [mt, mr, mb, ml] = self.margins;
        let rtl = scene
            .scroll_styles
            .get(&self.containing_node)
            .is_some_and(|style| style.rtl);
        Ok(Point {
            x: coordinate(axis_shift(
                [border.x, border.width],
                [port.x, port.width],
                [containing.x, containing.width],
                [left, right],
                [ml, mr],
                rtl,
            ))?,
            y: coordinate(axis_shift(
                [border.y, border.height],
                [port.y, port.height],
                [containing.y, containing.height],
                [top, bottom],
                [mt, mb],
                false,
            ))?,
        })
    }
}

fn axis_shift(
    [start, size]: [f64; 2],
    [port_start, port_size]: [f64; 2],
    [container_start, container_size]: [f64; 2],
    [inset_start, inset_end]: [Option<f64>; 2],
    [margin_start, margin_end]: [f64; 2],
    rtl: bool,
) -> f64 {
    let mut lower = port_start + inset_start.unwrap_or(0.);
    let mut upper = port_start + port_size - inset_end.unwrap_or(0.);
    if upper - lower < size {
        if rtl {
            lower = upper - size;
        } else {
            upper = lower + size;
        }
    }
    let end = start + size;
    if inset_start.is_some() && start < lower {
        let room = (container_start + container_size - end - margin_end).max(0.);
        (lower - start).min(room)
    } else if inset_end.is_some() && end > upper {
        let room = (start - container_start - margin_start).max(0.);
        (upper - end).max(-room)
    } else {
        0.
    }
}
