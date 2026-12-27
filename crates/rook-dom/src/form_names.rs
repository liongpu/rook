//! Native past-name state. No JS values, public getters or IO enter this map.
use crate::{Document, NodeId, Result};
use std::collections::{BTreeMap, BTreeSet};
const MAX_NAMES: usize = 8192;
const MAX_BYTES: usize = 1024 * 1024;
const MAX_WORK: usize = 4 * 1024 * 1024;
const FORM_BUCKET_BYTES: usize = 1024;
#[derive(Debug, Clone)]
struct Past {
    node: NodeId,
    age: u64,
}
#[derive(Debug, Default, Clone)]
pub(super) struct Names {
    past: BTreeMap<NodeId, BTreeMap<String, Past>>,
    entries: usize,
    bytes: usize,
    age: u64,
    pub epoch: u64,
    work: usize,
}
impl Names {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.work = self.work.saturating_add(n);
        if self.work > MAX_WORK {
            Err("form named property work limit exceeded".into())
        } else {
            Ok(())
        }
    }
    fn remember(&mut self, form: NodeId, name: &str, node: NodeId) -> Result<()> {
        self.charge(name.len() + 1)?;
        let old = self.past.get(&form).and_then(|m| m.get(name));
        if old.is_some_and(|p| p.node == node) {
            return Ok(());
        }
        let size = 96
            + name.len()
            + if self.past.contains_key(&form) {
                0
            } else {
                FORM_BUCKET_BYTES
            };
        if old.is_none() {
            if self.entries >= MAX_NAMES {
                return Err("form past-name entry limit exceeded".into());
            }
            if self.bytes.saturating_add(size) > MAX_BYTES {
                return Err("form past-name bytes limit exceeded".into());
            }
            self.entries += 1;
            self.bytes += size;
        }
        self.age += 1;
        self.epoch += 1;
        self.past.entry(form).or_default().insert(
            name.into(),
            Past {
                node,
                age: self.age,
            },
        );
        Ok(())
    }
}
impl Document {
    pub fn form_names_epoch(&self) -> u64 {
        self.form_names.epoch
    }
    pub(super) fn reserve_form_name_repairs(
        &mut self,
        count: usize,
        extra_nodes: usize,
    ) -> Result<()> {
        if self.form_names.entries == 0 || count == 0 {
            return Ok(());
        }
        let unique = self
            .form_names
            .past
            .values()
            .flat_map(|m| m.values().map(|p| p.node))
            .collect::<BTreeSet<_>>()
            .len();
        let cost = self
            .len()
            .saturating_add(extra_nodes)
            .saturating_add(unique.saturating_mul(5 * (crate::MAX_DEPTH + 1)))
            .saturating_add(self.form_names.entries.saturating_mul(8))
            .saturating_mul(count);
        self.form_names.charge(cost)
    }
    pub(super) fn reserve_form_name_growth(&mut self, n: usize) -> Result<()> {
        if self.form_names.entries != 0 {
            self.form_names.charge(n)?
        }
        Ok(())
    }
    pub(super) fn repair_form_names(&mut self) {
        if self.form_names.entries == 0 {
            return;
        }
        let targets = self
            .form_names
            .past
            .values()
            .flat_map(|m| m.values().map(|p| p.node))
            .collect::<BTreeSet<_>>();
        let mut ids = BTreeMap::new();
        let roots = targets
            .iter()
            .filter(|&&n| {
                self.form_associated(n) && self.attr_ns(n, "", "form").ok().flatten().is_some()
            })
            .map(|&n| self.tree_root(n))
            .filter(|&root| matches!(self.nodes[root].kind, crate::Kind::Document))
            .collect::<BTreeSet<_>>();
        for root in roots {
            for n in self.tree_order(root) {
                if let Some(id) = self.attr_ns(n, "", "id").ok().flatten() {
                    ids.entry((root, id)).or_insert(n);
                }
            }
        }
        let owners = targets
            .into_iter()
            .map(|n| {
                let owner = if let Some(f) = self.historical_owner(n) {
                    Some(f)
                } else if self.form_associated(n)
                    && matches!(self.nodes[self.tree_root(n)].kind, crate::Kind::Document)
                    && let Some(name) = self.attr_ns(n, "", "form").ok().flatten()
                {
                    ids.get(&(self.tree_root(n), name))
                        .copied()
                        .filter(|&f| self.is_html(f, "form"))
                } else {
                    self.ancestor_form(n, false)
                };
                (n, owner)
            })
            .collect::<BTreeMap<_, _>>();
        let names = &mut self.form_names;
        let mut removed = 0;
        names.past.retain(|&form, map| {
            map.retain(|name, p| {
                let keep = owners.get(&p.node).copied().flatten() == Some(form);
                if !keep {
                    removed += 1;
                    names.bytes -= 96 + name.len();
                }
                keep
            });
            if map.is_empty() {
                names.bytes -= FORM_BUCKET_BYTES;
                false
            } else {
                true
            }
        });
        names.entries -= removed;
        if removed != 0 {
            names.epoch += 1;
        }
    }
    pub(super) fn restore_form_names(&mut self, mut snapshot: Names) {
        snapshot.work = self.form_names.work;
        self.form_names = snapshot;
    }
    pub fn form_supported_names(&mut self, form: NodeId) -> Result<Vec<String>> {
        self.require_form(form)?;
        self.form_names
            .charge(self.len() + self.form_names.entries.saturating_mul(16))?;
        let order = self.tree_order(self.tree_root(form));
        let mut rank = vec![0; self.len()];
        for (i, &n) in order.iter().enumerate() {
            rank[n] = i;
        }
        let mut sourced = Vec::new();
        for n in self.form_name_candidates(form)? {
            for (source, key) in ["id", "name"].iter().enumerate() {
                if let Some(name) = self.attr_ns(n, "", key)?
                    && !name.is_empty()
                {
                    sourced.push((rank[n], source, 0, name.to_owned()));
                }
            }
        }
        if let Some(map) = self.form_names.past.get(&form) {
            for (name, p) in map {
                sourced.push((rank[p.node], 2, p.age, name.clone()));
            }
        }
        sourced.sort_by_key(|a| (a.0, a.1, a.2));
        let mut seen = BTreeSet::new();
        let mut result = Vec::new();
        let mut bytes = 0usize;
        for (_, _, _, name) in sourced {
            if seen.insert(name.clone()) {
                bytes = bytes.saturating_add(name.len());
                if bytes > 128 * 1024 {
                    return Err("form names metadata limit exceeded".into());
                }
                result.push(name)
            }
        }
        Ok(result)
    }
    /// source0 = listed controls,1 = images,2 = a remembered single element.
    pub fn form_named_property(&mut self, form: NodeId, name: &str) -> Result<(Vec<NodeId>, u8)> {
        self.require_form(form)?;
        self.form_names.charge(self.len() + name.len() + 1)?;
        if name.is_empty() {
            return Ok((Vec::new(), 0));
        }
        let mut ids = self.named_controls(form, name)?;
        let mut source = 0;
        if ids.is_empty() {
            ids = self.form_images_named(form, name)?;
            source = 1;
        }
        if ids.len() == 1 {
            self.form_names.remember(form, name, ids[0])?;
        } else if ids.is_empty()
            && let Some(p) = self.form_names.past.get(&form).and_then(|m| m.get(name))
        {
            ids.push(p.node);
            source = 2;
        }
        Ok((ids, source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mutation, MutationArg};
    fn setup() -> (Document, NodeId, NodeId) {
        let d = Document::parse(
            "<form id=f><input id=x name=old></form><form id=g></form><div id=host></div>",
        )
        .unwrap();
        let f = d.find_id("f").unwrap();
        let x = d.find_id("x").unwrap();
        (d, f, x)
    }
    #[test]
    fn aliases_survive_renames_but_not_transient_owner_changes() {
        let (mut d, f, x) = setup();
        assert_eq!(d.form_named_property(f, "old").unwrap().0, vec![x]);
        d.set_attr(x, "name", "new").unwrap();
        assert_eq!(d.form_named_property(f, "old").unwrap(), (vec![x], 2));
        d.remove(x).unwrap();
        d.append(f, x).unwrap();
        assert!(d.form_named_property(f, "old").unwrap().0.is_empty());
        assert_eq!(d.form_named_property(f, "new").unwrap().0, vec![x]);
        d.set_attr(x, "name", "again").unwrap();
        d.set_attr(x, "form", "g").unwrap();
        d.remove_attr(x, "form").unwrap();
        assert!(d.form_named_property(f, "new").unwrap().0.is_empty());
    }
    #[test]
    fn fresh_id_shadowing_and_id_replacement_invalidate_external_aliases() {
        let mut d = Document::parse("<input id=x name=old form=f><form id=f></form>").unwrap();
        let f = d.find_id("f").unwrap();
        let x = d.find_id("x").unwrap();
        d.form_named_property(f, "old").unwrap();
        d.set_attr(x, "name", "new").unwrap();
        let shadow = d.element("div").unwrap();
        d.set_attr(shadow, "id", "f").unwrap();
        d.insert_before(3, shadow, Some(f)).unwrap();
        d.remove(shadow).unwrap();
        assert_eq!(d.form_owner(x).unwrap(), Some(f));
        assert!(d.form_named_property(f, "old").unwrap().0.is_empty());
        d.form_named_property(f, "new").unwrap();
        d.set_attr(x, "name", "again").unwrap();
        d.set_attr(f, "id", "other").unwrap();
        d.set_attr(f, "id", "f").unwrap();
        assert!(d.form_named_property(f, "new").unwrap().0.is_empty());
    }
    #[test]
    fn shared_historical_tree_keeps_aliases_while_form_only_removal_revokes_them() {
        let mut d =
            Document::parse("<table id=t><form id=f><tr><td><input id=x name=old></table></form>")
                .unwrap();
        let (f, x, t) = (
            d.find_id("f").unwrap(),
            d.find_id("x").unwrap(),
            d.find_id("t").unwrap(),
        );
        d.form_named_property(f, "old").unwrap();
        d.set_attr(x, "name", "new").unwrap();
        d.remove(t).unwrap();
        d.append(3, t).unwrap();
        assert_eq!(d.form_named_property(f, "old").unwrap().0, vec![x]);
        d.remove(f).unwrap();
        d.append(t, f).unwrap();
        assert!(d.form_named_property(f, "old").unwrap().0.is_empty());
    }
    #[test]
    fn sourced_names_sort_by_tree_then_id_name_and_past_age() {
        let (mut d, f, x) = setup();
        d.form_named_property(f, "old").unwrap();
        d.set_attr(x, "name", "second").unwrap();
        d.form_named_property(f, "second").unwrap();
        d.set_attr(x, "name", "third").unwrap();
        assert_eq!(
            d.form_supported_names(f).unwrap(),
            vec!["x", "third", "old", "second"]
        );
        let y = d.element("input").unwrap();
        d.set_attr(y, "name", "first").unwrap();
        d.insert_before(f, y, Some(x)).unwrap();
        assert_eq!(
            d.form_supported_names(f).unwrap(),
            vec!["first", "x", "third", "old", "second"]
        );
    }
    #[test]
    fn alias_entry_and_byte_quotas_are_independent() {
        let (mut d, f, x) = setup();
        for i in 0..MAX_NAMES {
            let key = format!("n{i}");
            d.set_attr(x, "name", &key).unwrap();
            d.form_named_property(f, &key).unwrap();
        }
        d.set_attr(x, "name", "last").unwrap();
        assert!(
            d.form_named_property(f, "last")
                .unwrap_err()
                .contains("past-name entry limit")
        );
        assert_eq!(d.form_named_property(f, "n0").unwrap().0, vec![x]);
        let (mut d, f, x) = setup();
        let mut failed = false;
        for i in 0..32 {
            let key = format!("{i:02}{}", "v".repeat(65500));
            d.set_attr(x, "name", &key).unwrap();
            if let Err(e) = d.form_named_property(f, &key) {
                assert!(e.contains("past-name bytes limit"), "{e}");
                failed = true;
                break;
            }
        }
        assert!(failed);
    }
    #[test]
    fn repair_quota_reservation_and_batch_rollback_preserve_aliases() {
        let (mut d, f, x) = setup();
        d.form_named_property(f, "old").unwrap();
        d.set_attr(x, "name", "new").unwrap();
        let frag = d.fragment().unwrap();
        let a = d.text("a").unwrap();
        let b = d.text("b").unwrap();
        d.append(frag, a).unwrap();
        d.append(frag, b).unwrap();
        d.form_names.work = MAX_WORK - 1;
        let revision = d.revision();
        assert!(
            d.append(3, frag)
                .unwrap_err()
                .contains("form named property work limit")
        );
        assert_eq!(d.node(frag).unwrap().children, vec![a, b]);
        assert_eq!(d.revision(), revision);
        assert!(d.set_inner_html(f, "replacement").is_err());
        assert_eq!(d.node(x).unwrap().parent, Some(f));
        assert!(
            d.mutate(
                3,
                Mutation::ReplaceChildren,
                vec![MutationArg::Node { node: x }]
            )
            .is_err()
        );
        assert_eq!(d.node(x).unwrap().parent, Some(f));
        assert!(d.set_attr(f, "id", "away").is_err());
        assert_eq!(d.attr(f, "id").unwrap(), Some("f"));
        assert!(d.remove_attr(f, "id").is_err());
        assert_eq!(d.attr(f, "id").unwrap(), Some("f"));
        assert_eq!(d.form_names.past[&f]["old"].node, x);
    }
}
