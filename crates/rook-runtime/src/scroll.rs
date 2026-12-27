//! Native per-document camera/scrollport state. Page overrides cannot choose its values.
use super::dom::Host;
use rook_dom::NodeId;
use rook_layout::view::Point;
use rook_protocol::HistoryScroll;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
#[derive(Default)]
pub(crate) struct Scrolls {
    pub positions: BTreeMap<NodeId, Point>,
    pub serial: u64,
    pub pending: VecDeque<NodeId>,
    changes: usize,
    stamps: BTreeMap<NodeId, u64>,
}
impl Scrolls {
    pub fn history_offset(&self) -> HistoryScroll {
        let point = self.positions.get(&0).copied().unwrap_or_default();
        HistoryScroll {
            x: point.x,
            y: point.y,
        }
    }
    fn changed(&mut self, n: NodeId) -> Result<(), String> {
        self.changes = self.changes.saturating_add(1);
        if self.changes > 4096 {
            return Err("document scroll change budget exceeded".into());
        }
        self.serial += 1;
        if !self.stamps.contains_key(&n) && self.stamps.len() >= 512 {
            return Err("scroll lifetime target budget exceeded".into());
        }
        self.stamps.insert(n, self.serial);
        if !self.pending.contains(&n) {
            if self.pending.len() >= 512 {
                return Err("pending scroll event budget exceeded".into());
            }
            self.pending.push_back(n);
        }
        Ok(())
    }
    pub fn reconcile(&mut self, next: BTreeMap<NodeId, Point>) -> Result<(), String> {
        let changed: Vec<_> = self
            .positions
            .keys()
            .chain(next.keys())
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter(|n| self.positions.get(n) != next.get(n))
            .collect();
        for n in changed {
            self.changed(n)?;
        }
        self.positions = next;
        Ok(())
    }
    fn set(&mut self, n: NodeId, p: Point) -> Result<(), String> {
        let old = self.positions.get(&n).copied().unwrap_or_default();
        if old == p {
            return Ok(());
        }
        if !self.positions.contains_key(&n) && self.positions.len() >= 512 {
            return Err("scroll state target budget exceeded".into());
        }
        self.changed(n)?;
        if p == Point::default() {
            self.positions.remove(&n);
        } else {
            self.positions.insert(n, p);
        }
        Ok(())
    }
}
pub(crate) fn restore_history_offset(
    host: &mut Host,
    offset: HistoryScroll,
) -> Result<bool, String> {
    if !offset.is_valid()
        || !host.history.restores_scroll()
        || host.scrolls.history_offset() == offset
    {
        return Ok(false);
    }
    let result = operation(
        host,
        "scroll_to",
        0,
        &offset.x.to_string(),
        &offset.y.to_string(),
    )?;
    Ok(result["changed"] == true)
}
fn target(host: &Host, id: NodeId) -> Result<NodeId, String> {
    if id == 0 || host.document.is_html(id, "html") {
        return Ok(0);
    }
    if !matches!(host.document.node(id)?.kind, rook_dom::Kind::Element(_)) {
        return Err("Illegal Element scroll receiver".into());
    }
    Ok(id)
}
fn scroll_info(c: rook_layout::view::ScrollBox, old: Point, [top, _, _, left]: [f64; 4]) -> Value {
    json!({"left":old.x,"top":old.y,"width":c.width.round(),"height":c.height.round(),"client_width":c.client_width.round(),"client_height":c.client_height.round(),"client_top":top.round(),"client_left":left.round()})
}
pub(super) fn operation(
    host: &mut Host,
    op: &str,
    id: NodeId,
    a: &str,
    b: &str,
) -> Result<Value, String> {
    let element = id;
    let id = target(host, id)?;
    if op == "scroll_stamp" {
        return Ok(json!(host.scrolls.stamps.get(&id).copied().unwrap_or(0)));
    }
    if op == "scroll_position" && host.scrolls.positions.is_empty() {
        return Ok(json!({"left":0,"top":0}));
    }
    host.layout.read()?;
    host.sync_sheets()?;
    if op == "scroll_info"
        && host.scrolls.positions.is_empty()
        && let Some(metrics) =
            host.layout
                .scroll_metrics(&host.document, &mut host.styles, &host.images.rasters)?
    {
        let (port, borders) = metrics.info(id, element);
        return Ok(scroll_info(port, Point::default(), borders));
    }
    let (scene, view) = host.layout.get_geometry_view(
        &host.document,
        &mut host.styles,
        &host.images.rasters,
        &mut host.scrolls,
    )?;
    let c = view.scroll_boxes.get(&id).copied().unwrap_or_default();
    let old = view.positions.get(&id).copied().unwrap_or_default();
    if op == "scroll_info" || op == "scroll_position" {
        let borders = scene
            .boxes
            .get(&element)
            .map_or([0.; 4], |b| b.border_widths);
        return Ok(scroll_info(c, old, borders));
    }
    if op != "scroll_to" && op != "scroll_by" {
        return Err("Unknown native scroll operation".into());
    }
    let parse = |s: &str| {
        let n = s.parse::<f64>().unwrap_or(0.);
        if n.is_finite() { n } else { 0. }
    };
    let relative = op == "scroll_by";
    let x = if a.is_empty() {
        if relative { 0. } else { old.x }
    } else {
        parse(a)
    };
    let y = if b.is_empty() {
        if relative { 0. } else { old.y }
    } else {
        parse(b)
    };
    if c.unsupported_origin && (c.width > c.client_width || c.height > c.client_height) {
        return Err(
            "NotSupportedError: native RTL/reverse scroll origins are not implemented".into(),
        );
    }
    let x = x + if relative { old.x } else { 0. };
    let y = y + if relative { old.y } else { 0. };
    let p = Point {
        x: if c.x {
            x.max(0.).min((c.width - c.client_width).max(0.))
        } else {
            0.
        },
        y: if c.y {
            y.max(0.).min((c.height - c.client_height).max(0.))
        } else {
            0.
        },
    };
    let p = Point {
        x: p.x.round(),
        y: p.y.round(),
    };
    host.scrolls.set(id, p)?;
    Ok(
        json!({"target":id,"changed":old!=p,"stamp":host.scrolls.stamps.get(&id).copied().unwrap_or(0)}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_epoch_changes_without_mutating_the_dom_and_events_are_coalesced() {
        let mut s = Scrolls::default();
        s.set(3, Point { x: 1., y: 20. }).unwrap();
        s.set(3, Point { x: 2., y: 30. }).unwrap();
        assert_eq!(s.serial, 2);
        assert_eq!(s.pending.len(), 1);
        s.set(3, Point { x: 2., y: 30. }).unwrap();
        assert_eq!(s.serial, 2);
        s.reconcile(BTreeMap::new()).unwrap();
        assert_eq!(s.serial, 3);
        assert!(s.positions.is_empty());
    }
    #[test]
    fn scroll_credits_are_bounded_and_a_failed_change_never_publishes_an_offset() {
        let mut s = Scrolls {
            changes: 4096,
            ..Default::default()
        };
        assert!(s.set(0, Point { x: 1., y: 1. }).is_err());
        assert!(s.positions.is_empty());
        let mut s = Scrolls::default();
        for n in 0..512 {
            s.set(n, Point { x: 1., y: 1. }).unwrap();
        }
        assert!(s.set(512, Point { x: 1., y: 1. }).is_err());
        assert_eq!(s.positions.len(), 512);
    }
}
