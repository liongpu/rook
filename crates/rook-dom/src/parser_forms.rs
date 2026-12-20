//! Parser form pointer and historical, native-only non-ancestor associations.
use crate::{Document, NodeId, Result};
use std::collections::BTreeMap;
const MAX_OWNER_WORK: usize = 4 * 1024 * 1024;
#[derive(Debug, Default)]
pub(super) struct Forms {
    pub pointer: Option<NodeId>,
    pub context: bool,
}
impl Forms {
    pub fn accepts(&self, template: bool) -> bool {
        template || (self.pointer.is_none() && !self.context)
    }
    pub fn opened(&mut self, id: NodeId, template: bool) {
        if !template {
            self.pointer = Some(id);
        }
    }
    pub fn end(&mut self, doc: &Document, stack: &mut Vec<NodeId>, template: bool) {
        let node = if template {
            stack
                .iter()
                .rev()
                .copied()
                .take_while(|&n| !crate::formatting::scope_stop(doc, n))
                .find(|&n| doc.is_html(n, "form"))
        } else {
            self.context = false;
            self.pointer.take()
        };
        let Some(node) = node.filter(|&n| crate::formatting::in_scope(doc, stack, n)) else {
            return;
        };
        crate::formatting::implied(doc, stack, "");
        if let Some(at) = stack.iter().position(|&n| n == node) {
            if template {
                stack.truncate(at.max(1));
            } else {
                stack.remove(at);
            }
        }
    }
}
#[derive(Debug, Default, Clone)]
pub(super) struct Owners {
    pub entries: BTreeMap<NodeId, NodeId>,
    work: usize,
}
impl Document {
    pub(super) fn ancestor_form(&self, id: NodeId, include: bool) -> Option<NodeId> {
        let mut at = if include {
            Some(id)
        } else {
            self.nodes[id].parent
        };
        while let Some(n) = at {
            if self.is_html(n, "form") {
                return Some(n);
            }
            at = self.nodes[n].parent;
        }
        None
    }
    pub(super) fn parser_associate(&mut self, id: NodeId) {
        if !(self.form_associated(id) || self.is_html(id, "img")) || self.parser_in_template() {
            return;
        }
        if self.form_associated(id) && self.attr_ns(id, "", "form").ok().flatten().is_some() {
            return;
        }
        let Some(form) = self.tree.forms.pointer else {
            return;
        };
        if self.tree_root(id) == self.tree_root(form) && self.ancestor_form(id, false) != Some(form)
        {
            // Only exceptional owners need storage; ordinary associations remain live.
            self.parser_owners.entries.insert(id, form);
        }
    }
    pub(super) fn historical_owner(&self, id: NodeId) -> Option<NodeId> {
        self.parser_owners
            .entries
            .get(&id)
            .copied()
            .filter(|&f| self.tree_root(id) == self.tree_root(f))
    }
    pub fn form_name_candidates(&self, form: NodeId) -> Result<Vec<NodeId>> {
        let controls = self
            .form_controls(form)?
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
        Ok(self
            .tree_order(self.tree_root(form))
            .into_iter()
            .filter(|&id| {
                controls.contains(&id)
                    || (self.is_html(id, "img")
                        && self
                            .historical_owner(id)
                            .or_else(|| self.ancestor_form(id, false))
                            == Some(form))
            })
            .collect())
    }
    pub fn named_form_elements(&self, form: NodeId, name: &str) -> Result<Vec<NodeId>> {
        let controls = self.named_controls(form, name)?;
        if !controls.is_empty() || name.is_empty() {
            return Ok(controls);
        }
        self.form_images_named(form, name)
    }
    pub fn form_images_named(&self, form: NodeId, name: &str) -> Result<Vec<NodeId>> {
        self.require_form(form)?;
        Ok(self
            .tree_order(self.tree_root(form))
            .into_iter()
            .filter(|&id| {
                !name.is_empty()
                    && self.is_html(id, "img")
                    && self
                        .historical_owner(id)
                        .or_else(|| self.ancestor_form(id, false))
                        == Some(form)
                    && (self.attr_ns(id, "", "id").ok().flatten() == Some(name)
                        || self.attr_ns(id, "", "name").ok().flatten() == Some(name))
            })
            .collect())
    }
    pub(super) fn reserve_parser_owner_repair(&mut self) -> Result<()> {
        self.reserve_parser_owner_repairs(1)
    }
    pub(super) fn reserve_parser_owner_repairs(&mut self, count: usize) -> Result<()> {
        let cost = self
            .parser_owners
            .entries
            .len()
            .saturating_mul(2 * (crate::MAX_DEPTH + 1))
            .saturating_mul(count);
        self.parser_owners.work = self.parser_owners.work.saturating_add(cost);
        if self.parser_owners.work > MAX_OWNER_WORK {
            return Err("parser form association work limit exceeded".into());
        }
        self.reserve_form_name_repairs(count, 0)
    }
    pub(super) fn repair_parser_owners(&mut self) {
        fn root(nodes: &[crate::Node], mut id: NodeId) -> NodeId {
            while let Some(parent) = nodes[id].parent {
                id = parent;
            }
            id
        }
        let nodes = &self.nodes;
        self.parser_owners
            .entries
            .retain(|&id, form| root(nodes, id) == root(nodes, *form));
        self.repair_form_names();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragment_node_insertion_reserves_all_repairs_before_detaching_any_child() {
        let mut d =
            Document::parse("<table><form id=f><tr><td><input id=x></table></form>").unwrap();
        let f = d.find_id("f").unwrap();
        let x = d.find_id("x").unwrap();
        let frag = d.fragment().unwrap();
        let a = d.text("a").unwrap();
        let b = d.text("b").unwrap();
        d.append(frag, a).unwrap();
        d.append(frag, b).unwrap();
        // Exactly one repair could still run; two must reject before the first detach.
        d.parser_owners.work = MAX_OWNER_WORK - 2 * (crate::MAX_DEPTH + 1);
        let revision = d.revision();
        assert!(
            d.append(3, frag)
                .unwrap_err()
                .contains("parser form association work limit")
        );
        assert_eq!(d.node(frag).unwrap().children, vec![a, b]);
        assert_eq!(d.node(a).unwrap().parent, Some(frag));
        assert_eq!(d.node(b).unwrap().parent, Some(frag));
        assert_eq!(d.form_owner(x).unwrap(), Some(f));
        assert_eq!(d.revision(), revision);
    }
}
