//! Native batch tree algorithms. A small topology journal rolls back resource
//! faults; ordinary hierarchy errors keep their specified conversion effects.
use crate::{Document, Kind, NodeId, Result};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum MutationArg {
    Node { node: NodeId },
    Text(String),
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mutation {
    Append,
    Prepend,
    ReplaceChildren,
    Before,
    After,
    ReplaceWith,
}
impl Document {
    pub fn mutate(
        &mut self,
        target: NodeId,
        kind: Mutation,
        args: Vec<MutationArg>,
    ) -> Result<Vec<NodeId>> {
        if args.len() > 4096 {
            return Err("DOM argument count limit exceeded".into());
        }
        self.node(target)?;
        for arg in &args {
            if let MutationArg::Node { node } = arg {
                self.node(*node)?;
            }
        }
        if matches!(
            kind,
            Mutation::Append | Mutation::Prepend | Mutation::ReplaceChildren
        ) {
            if !matches!(
                self.nodes[target].kind,
                Kind::Element(_) | Kind::Fragment | Kind::Document
            ) {
                return Err("HierarchyRequestError: invalid batch parent".into());
            }
            // One existing node needs no conversion or prior removal. Native
            // insertion reserves all repairs before changing any tree links.
            if kind != Mutation::ReplaceChildren
                && let [MutationArg::Node { node }] = args.as_slice()
            {
                let before = self.batch_anchor(target, kind);
                return self
                    .insert_before_observed(target, node, before, true)
                    .map(std::borrow::Cow::into_owned);
            }
        }
        let mut edit = Edit::new(self);
        let result = edit.run(target, kind, args);
        edit.finish(result)
    }
    fn batch_anchor(&self, target: NodeId, kind: Mutation) -> Option<NodeId> {
        if kind == Mutation::Prepend {
            self.nodes[target].children.first().copied()
        } else {
            None
        }
    }
    pub fn replace_child(
        &mut self,
        parent: NodeId,
        node: NodeId,
        child: NodeId,
    ) -> Result<Vec<NodeId>> {
        let mut edit = Edit::new(self);
        let result = edit.replace(parent, node, child);
        edit.finish(result)
    }
}

struct Edit<'a> {
    doc: &'a mut Document,
    links: BTreeMap<NodeId, (Option<NodeId>, Vec<NodeId>)>,
    len: usize,
    bytes: usize,
    revision: u64,
    focused: Option<NodeId>,
    focused_value: Option<Vec<u16>>,
    hovered: Option<NodeId>,
    user_edited: bool,
    selections: Vec<(NodeId, crate::Selection)>,
    parser_owners: BTreeMap<NodeId, NodeId>,
    form_names: crate::form_names::Names,
    owners: Vec<NodeId>,
    documents: BTreeMap<NodeId, crate::DocumentMetadata>,
    template_documents: BTreeMap<NodeId, NodeId>,
    nondirty_values: Vec<(NodeId, Vec<u16>)>,
    mutation_checkpoint: Option<crate::mutation_observer::ObserverCheckpoint>,
}
impl<'a> Edit<'a> {
    fn new(doc: &'a mut Document) -> Self {
        Self {
            mutation_checkpoint: doc
                .mutation_observers
                .as_ref()
                .map(|state| state.checkpoint()),
            owners: doc.nodes.iter().map(|n| n.owner_document).collect(),
            documents: doc.documents.clone(),
            template_documents: doc.template_documents.clone(),
            nondirty_values: doc
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| !n.value_dirty)
                .filter_map(|(id, n)| n.value.as_ref().map(|v| (id, v.clone())))
                .collect(),
            parser_owners: doc.parser_owners.entries.clone(),
            form_names: doc.form_names.clone(),
            len: doc.nodes.len(),
            bytes: doc.charged_bytes,
            revision: doc.revision,
            focused: doc.focused,
            focused_value: doc.focused_value.clone(),
            hovered: doc.hovered,
            user_edited: doc.user_edited,
            selections: doc
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.selection != crate::Selection::default())
                .map(|(id, n)| (id, n.selection))
                .collect(),
            doc,
            links: BTreeMap::new(),
        }
    }
    fn save(&mut self, node: NodeId) {
        if node < self.len {
            self.links.entry(node).or_insert_with(|| {
                let n = &self.doc.nodes[node];
                (n.parent, n.children.clone())
            });
        }
    }
    fn remove(&mut self, node: NodeId, observe: bool) -> Result<()> {
        self.doc.node(node)?;
        self.save(node);
        if let Some(parent) = self.doc.nodes[node].parent {
            self.save(parent);
        }
        self.doc.remove_observed(node, observe)
    }
    fn insert(
        &mut self,
        parent: NodeId,
        node: NodeId,
        before: Option<NodeId>,
        observe: bool,
    ) -> Result<Vec<NodeId>> {
        let roots = self.doc.ensure_insert(parent, &node, before, &[])?;
        self.save(parent);
        for &root in roots.iter() {
            self.save(root);
            if let Some(old) = self.doc.nodes[root].parent {
                self.save(old);
            }
        }
        self.doc
            .insert_before_observed(parent, &node, before, observe)
            .map(std::borrow::Cow::into_owned)
    }
    fn convert(&mut self, args: Vec<MutationArg>) -> Result<NodeId> {
        let mut nodes = Vec::with_capacity(args.len());
        // Allocate every Text before moving any node; WebIDL string conversion
        // has already completed, without a native DOM borrow, in the JS wrapper.
        for arg in args {
            nodes.push(match arg {
                MutationArg::Node { node } => node,
                MutationArg::Text(text) => self.doc.text(&text)?,
            });
        }
        if nodes.len() == 1 {
            return Ok(nodes[0]);
        }
        let fragment = self.doc.fragment()?;
        for node in nodes {
            self.insert(fragment, node, None, true)?;
        }
        Ok(fragment)
    }
    fn sibling(&self, node: NodeId, next: bool) -> Option<NodeId> {
        let siblings = &self.doc.nodes[self.doc.nodes[node].parent?].children;
        let at = siblings.iter().position(|&id| id == node)?;
        let index = if next {
            at.checked_add(1)?
        } else {
            at.checked_sub(1)?
        };
        siblings.get(index).copied()
    }
    fn replace(&mut self, parent: NodeId, node: NodeId, child: NodeId) -> Result<Vec<NodeId>> {
        self.doc
            .ensure_insert(parent, &node, Some(child), &[child])?;
        let mut before = self.sibling(child, true);
        if before == Some(node) {
            before = self.sibling(node, true);
        }
        // Adoption removes node even when node == child; native owner changes
        // are planned by insert after the conversion/removal steps.
        if self.doc.nodes[node].parent.is_some() {
            self.remove(node, true)?;
        }
        let removed = (self.doc.nodes[child].parent == Some(parent)).then_some(child);
        if let Some(removed) = removed {
            self.remove(removed, false)?;
        }
        let siblings = &self.doc.nodes[parent].children;
        let index = before
            .and_then(|anchor| siblings.iter().position(|&id| id == anchor))
            .unwrap_or(siblings.len());
        let (previous, next) = self.doc.insertion_neighbors(parent, index);
        let added = self.insert(parent, node, before, false)?;
        self.doc
            .observe_tree_change(parent, &added, removed.as_slice(), previous, next);
        Ok(added)
    }
    fn run(
        &mut self,
        target: NodeId,
        kind: Mutation,
        args: Vec<MutationArg>,
    ) -> Result<Vec<NodeId>> {
        if matches!(
            kind,
            Mutation::Append | Mutation::Prepend | Mutation::ReplaceChildren
        ) {
            let node = self.convert(args)?;
            if kind == Mutation::ReplaceChildren {
                let old = self.doc.nodes[target].children.clone();
                self.doc.ensure_insert(target, &node, None, &old)?;
                for &child in &old {
                    self.remove(child, false)?;
                }
                let added = self.insert(target, node, None, false)?;
                self.doc
                    .observe_tree_change(target, &added, &old, None, None);
                return Ok(added);
            }
            let before = self.doc.batch_anchor(target, kind);
            return self.insert(target, node, before, true);
        }
        if !matches!(
            self.doc.nodes[target].kind,
            Kind::Element(_)
                | Kind::Text(_)
                | Kind::Comment(_)
                | Kind::ProcessingInstruction(_)
                | Kind::Doctype(_)
        ) {
            return Err("HierarchyRequestError: invalid batch child".into());
        }
        let Some(parent) = self.doc.nodes[target].parent else {
            return Ok(Vec::new());
        };
        let mut viable = self.sibling(target, kind != Mutation::Before);
        while let Some(node) = viable {
            if !args
                .iter()
                .any(|arg| matches!(arg, MutationArg::Node { node: id } if *id == node))
            {
                break;
            }
            viable = self.sibling(node, kind != Mutation::Before);
        }
        let node = self.convert(args)?;
        if kind == Mutation::Before {
            viable = match viable {
                Some(previous) => self.sibling(previous, true),
                None => self.doc.nodes[parent].children.first().copied(),
            };
        }
        if kind == Mutation::ReplaceWith && self.doc.nodes[target].parent == Some(parent) {
            self.replace(parent, node, target)
        } else {
            self.insert(parent, node, viable, true)
        }
    }
    fn finish(mut self, result: Result<Vec<NodeId>>) -> Result<Vec<NodeId>> {
        if result.as_ref().is_err_and(|e| {
            e.contains("limit exceeded")
                || e.contains("budget overflow")
                || e.contains("budget exceeded")
        }) {
            if let Some(checkpoint) = self.mutation_checkpoint
                && let Some(state) = self.doc.mutation_observers.as_mut()
            {
                state.rollback(checkpoint);
            }
            for (id, (parent, children)) in std::mem::take(&mut self.links) {
                self.doc.nodes[id].parent = parent;
                self.doc.nodes[id].children = children;
            }
            self.doc.parser_owners.entries = self.parser_owners;
            self.doc.restore_form_names(self.form_names);
            self.doc.nodes.truncate(self.len);
            *self.doc.base_free_prefix.get_mut() = 0;
            self.doc.stylesheet_elements = Default::default();
            for (id, owner) in self.owners.into_iter().enumerate() {
                self.doc.nodes[id].owner_document = owner;
            }
            self.doc.documents = self.documents;
            self.doc.template_documents = self.template_documents;
            for (id, value) in self.nondirty_values {
                self.doc.nodes[id].value = Some(value);
            }
            self.doc.charged_bytes = self.bytes;
            self.doc.revision = self.revision;
            self.doc.focused = self.focused;
            self.doc.focused_value = self.focused_value;
            self.doc.hovered = self.hovered;
            self.doc.user_edited = self.user_edited;
            for (id, selection) in self.selections {
                self.doc.nodes[id].selection = selection;
            }
        }
        result
    }
}
