//! Label associations and activation ownership use native tree/attribute identity.
use crate::{Document, Namespace, NodeId, Result};
use std::collections::BTreeMap;

impl Document {
    pub fn collection_root(&self, id: NodeId) -> Result<NodeId> {
        self.node(id)?;
        Ok(self.tree_root(id))
    }

    /// Build all built-in label associations in one tree. Work is bounded by
    /// the native node/depth limits; callers can also charge the visit count.
    pub fn label_index(&self, id: NodeId) -> Result<(BTreeMap<NodeId, Vec<NodeId>>, usize)> {
        self.node(id)?;
        let order = self.tree_order(self.tree_root(id));
        let mut visits = order.len();
        let mut ids = BTreeMap::new();
        let mut implicit = BTreeMap::new();
        for &n in &order {
            if self.tag(n).is_ok()
                && let Some(name) = self.attr_ns(n, "", "id")?
                && !name.is_empty()
            {
                ids.entry(name).or_insert(n);
            }
            if self.labelable(n) {
                let mut parent = self.nodes[n].parent;
                while let Some(p) = parent {
                    visits += 1;
                    if self.is_html(p, "label") && self.attr_ns(p, "", "for")?.is_none() {
                        implicit.entry(p).or_insert(n);
                    }
                    parent = self.nodes[p].parent;
                }
            }
        }
        let mut labels: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
        for n in order {
            visits += 1;
            if !self.is_html(n, "label") {
                continue;
            }
            let control = match self.attr_ns(n, "", "for")? {
                Some(name) => ids.get(name).copied().filter(|&n| self.labelable(n)),
                None => implicit.get(&n).copied(),
            };
            if let Some(control) = control {
                labels.entry(control).or_default().push(n);
            }
        }
        Ok((labels, visits))
    }
    pub fn labelable(&self, id: NodeId) -> bool {
        self.nodes
            .get(id)
            .is_some_and(|n| n.namespace == Namespace::Html)
            && (matches!(
                self.tag(id),
                Ok("button" | "meter" | "output" | "progress" | "select" | "textarea")
            ) || self.is_html(id, "input") && self.input_type(id) != "hidden")
    }

    pub fn label_control(&self, id: NodeId) -> Result<Option<NodeId>> {
        if !self.is_html(id, "label") {
            return Err("Illegal HTMLLabelElement receiver".into());
        }
        if let Some(name) = self.attr_ns(id, "", "for")? {
            if name.is_empty() {
                return Ok(None);
            }
            // The first matching ID wins even if that element is not labelable.
            return Ok(self
                .tree_order(self.tree_root(id))
                .into_iter()
                .find(|&n| {
                    self.tag(n).is_ok() && self.attr_ns(n, "", "id").ok().flatten() == Some(name)
                })
                .filter(|&n| self.labelable(n)));
        }
        Ok(self
            .tree_order(id)
            .into_iter()
            .skip(1)
            .find(|&n| self.labelable(n)))
    }

    fn interactive(&self, id: NodeId) -> bool {
        if self.nodes[id].namespace != Namespace::Html {
            return false;
        }
        match self.tag(id) {
            Ok("button" | "details" | "embed" | "iframe" | "select" | "textarea") => true,
            Ok("input") => self.input_type(id) != "hidden",
            Ok("a") => self.attr_ns(id, "", "href").ok().flatten().is_some(),
            Ok("audio" | "video") => self.attr_ns(id, "", "controls").ok().flatten().is_some(),
            Ok("img") => self.attr_ns(id, "", "usemap").ok().flatten().is_some(),
            _ => false,
        }
    }

    /// Resolve before dispatch so page mutations cannot manufacture a new event
    /// ancestor. Resolve the associated control separately after cancellation.
    pub fn activation_label(&self, id: NodeId) -> Result<Option<NodeId>> {
        self.node(id)?;
        let mut at = Some(id);
        while let Some(n) = at {
            if self.is_html(n, "label") {
                return Ok(Some(n));
            }
            if self.interactive(n) {
                return Ok(None);
            }
            at = self.nodes[n].parent;
        }
        Ok(None)
    }
}
