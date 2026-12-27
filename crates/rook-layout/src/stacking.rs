//! One positioned/opacity layer order for native paint and point hit testing.
use super::*;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Order {
    band: u8,
    z: i32,
    index: usize,
}
#[derive(Clone, Copy, Debug)]
struct Layer {
    owner: NodeId,
    order: Order,
}

#[derive(Debug, Default)]
pub(super) struct Layers {
    nodes: BTreeMap<NodeId, Layer>,
    groups: BTreeMap<NodeId, Vec<NodeId>>,
}
impl Layers {
    pub(super) fn build(
        doc: &Document,
        scene: &Scene,
        styles: &StyleCache,
        budget: &mut Budget,
    ) -> Result<Self> {
        let mut layers = Self::default();
        if scene.masks.is_empty()
            && !styles.values().any(|style| {
                style.get("position") != "static"
                    || style.get("opacity") != "1"
                    || style.get("z-index") != "auto"
            })
        {
            return Ok(layers);
        }
        let mut stack = vec![(0, 0)];
        let mut index = 0;
        let grid_items = scene
            .grid_paint_order
            .values()
            .flatten()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        while let Some((id, mut owner)) = stack.pop() {
            budget.work(1)?;
            let kind = scene.flat.kind(doc, id)?;
            index += 1;
            if scene.rects.contains_key(&id)
                && let Some(style) = styles.get(id)
                && matches!(kind, Kind::Element(_))
            {
                let position = style.get("position");
                let positioned = matches!(position, "relative" | "absolute" | "fixed" | "sticky");
                let item = grid_items.contains(&id)
                    || scene
                        .flat
                        .parent(doc, id)?
                        .and_then(|p| styles.get(p))
                        .is_some_and(|p| matches!(p.get("display"), "flex" | "inline-flex"));
                let level = (positioned || item)
                    .then(|| style.get("z-index").parse::<i32>().ok())
                    .flatten();
                let opacity = style.get("opacity") != "1";
                let masked = scene.masks.contains_key(&id);
                if positioned || level.is_some() || opacity || masked {
                    let z = level.unwrap_or(0);
                    let order = Order {
                        band: if z < 0 { 1 } else { 3 },
                        z,
                        index,
                    };
                    layers.nodes.insert(id, Layer { owner, order });
                    layers.groups.entry(owner).or_default().push(id);
                    if level.is_some()
                        || opacity
                        || masked
                        || matches!(position, "fixed" | "sticky")
                    {
                        owner = id;
                    }
                }
            }
            stack.extend(
                scene
                    .flat
                    .children(doc, id)?
                    .iter()
                    .rev()
                    .map(|&child| (child, owner)),
            );
        }
        for group in layers.groups.values_mut() {
            group.sort_by_key(|id| layers.nodes[id].order);
        }
        Ok(layers)
    }

    pub(super) fn retained_bytes(&self) -> usize {
        self.nodes.len() * (std::mem::size_of::<Layer>() + 128)
            + self
                .groups
                .values()
                .map(|g| g.capacity() * std::mem::size_of::<NodeId>() + 128)
                .sum::<usize>()
    }

    pub(super) fn contains(&self, id: NodeId) -> bool {
        self.nodes.contains_key(&id)
    }

    pub(super) fn groups(&self, owner: NodeId) -> (&[NodeId], &[NodeId]) {
        let group = self.groups.get(&owner).map(Vec::as_slice).unwrap_or(&[]);
        let split = group.partition_point(|id| self.nodes[id].order.z < 0);
        group.split_at(split)
    }

    pub(super) fn order_hits(
        &self,
        doc: &Document,
        flat: &RenderTree,
        hits: &mut Vec<(NodeId, Rect)>,
        budget: &mut Budget,
    ) -> Result<()> {
        if self.nodes.is_empty() {
            return Ok(());
        }
        let mut ordered = Vec::with_capacity(hits.len());
        let mut order_bytes = 0;
        for (index, hit) in hits.drain(..).enumerate() {
            let mut current = Some(hit.0);
            let mut path = Vec::new();
            let mut own_layer = false;
            while let Some(id) = current {
                budget.work(1)?;
                if let Some(layer) = self.nodes.get(&id) {
                    own_layer = id == hit.0;
                    let mut layer = *layer;
                    loop {
                        budget.work(1)?;
                        path.push(layer.order);
                        let Some(parent) = self.nodes.get(&layer.owner) else {
                            break;
                        };
                        layer = *parent;
                    }
                    break;
                }
                current = flat.parent(doc, id)?;
            }
            path.reverse();
            path.push(Order {
                band: if own_layer { 0 } else { 2 },
                z: 0,
                index,
            });
            order_bytes += path.capacity() * std::mem::size_of::<Order>();
            if order_bytes > 8 * 1024 * 1024 {
                return Err("layout stacking order memory budget exceeded".into());
            }
            ordered.push((path, hit));
        }
        ordered.sort_by(|a, b| a.0.cmp(&b.0));
        hits.extend(ordered.into_iter().map(|(_, hit)| hit));
        Ok(())
    }
}
