//! Freeze dispatch ancestry and retargeting before running any page listeners.
use crate::{Document, MAX_DEPTH, Namespace, NodeId, Result, ShadowMode};
use serde::Serialize;

const MAX_EVENT_PATH: usize = MAX_DEPTH * 4;

#[derive(Debug, Serialize)]
pub struct EventPath {
    pub items: Vec<EventPathItem>,
    pub clear_targets: bool,
}

#[derive(Debug, Serialize)]
pub struct EventPathItem {
    pub node: NodeId,
    pub target: NodeId,
    pub related: Option<NodeId>,
    pub at_target: bool,
    pub closed_root: bool,
    pub closed_slot: bool,
}

impl Document {
    pub fn event_path(
        &self,
        id: NodeId,
        composed: bool,
        related: Option<NodeId>,
    ) -> Result<Option<EventPath>> {
        self.node(id)?;
        if let Some(related) = related {
            self.node(related)?;
            if related != id && self.retarget(related, id) == id {
                return Ok(None);
            }
        }

        let original_root = self.tree_root(id);
        let retarget = self.shadow_host(original_root).is_some();
        let mut previous_target = None;
        let mut cursor = Some(id);
        let mut closed_slot = false;
        let mut clear_targets = false;
        let mut items = Vec::new();
        let mut assignment_work = 0;
        while let Some(node) = cursor {
            if items.len() == MAX_EVENT_PATH {
                return Err("event path depth limit exceeded".into());
            }
            let target = if retarget {
                self.retarget(id, node)
            } else {
                id
            };
            let related = related.map(|id| self.retarget(id, node));
            let at_target = previous_target != Some(target);
            if previous_target.is_some() && at_target && related == Some(node) {
                break;
            }
            if at_target {
                clear_targets = self.shadow_host(self.tree_root(target)).is_some()
                    || related.is_some_and(|id| self.shadow_host(self.tree_root(id)).is_some());
            }
            items.push(EventPathItem {
                node,
                target,
                related,
                at_target,
                closed_root: self.shadow_mode(node) == Some(ShadowMode::Closed),
                closed_slot,
            });
            previous_target = Some(target);
            closed_slot = false;

            let parent = self.node(node)?.parent;
            cursor = if let Some(host) = self.shadow_host(node) {
                // An event from light DOM can enter and leave a slot's tree
                // even when it cannot leave the tree where it started.
                (composed || node != original_root).then_some(host)
            } else if let Some(root) = parent.and_then(|host| self.shadow_root(host))
                && let Some(slot) = self.named_slot_for(node, root, &mut assignment_work)?
            {
                closed_slot = self.shadow_mode(root) == Some(ShadowMode::Closed);
                Some(slot)
            } else {
                parent
            };
        }
        Ok(Some(EventPath {
            items,
            clear_targets,
        }))
    }

    pub fn default_click_target(&self, path: &EventPath) -> Option<NodeId> {
        for item in &path.items {
            let id = item.node;
            if self.node(id).ok()?.namespace != Namespace::Html {
                continue;
            }
            match self.tag(id) {
                Ok("label") => return None,
                Ok("button" | "input") => return Some(id),
                Ok("a") if self.attr_ns(id, "", "href").ok()?.is_some() => return Some(id),
                _ => {}
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_at_the_dispatch_limit_even_when_slotting_extends_ancestry() {
        let mut doc = Document::parse("<main id=mount></main>").unwrap();
        let mut host = doc.find_id("mount").unwrap();
        let slot = format!("{}<slot></slot>{}", "<div>".repeat(80), "</div>".repeat(80));
        for _ in 0..8 {
            let root = doc.attach_shadow(host, ShadowMode::Open).unwrap();
            doc.set_inner_html(root, &slot).unwrap();
            let child = doc.element("section").unwrap();
            doc.append(host, child).unwrap();
            host = child;
        }
        assert!(
            doc.event_path(host, true, None)
                .unwrap_err()
                .contains("event path depth")
        );
    }
}
