//! Native document identity, inert template owners and bounded adoption.
use crate::{Document, Kind, MAX_DEPTH, MAX_DOM_BYTES, MAX_NODES, Mode, NodeId, Result};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct DocumentMetadata {
    pub mode: Mode,
    pub encoding: String,
    pub url: String,
    pub base: String,
    pub template_owner: bool,
}
impl DocumentMetadata {
    pub(super) fn bytes(&self) -> usize {
        128 + self.encoding.len() + self.url.len() + self.base.len()
    }
    pub(super) fn inert() -> Self {
        Self {
            mode: Mode::NoQuirks,
            encoding: "UTF-8".into(),
            url: "about:blank".into(),
            base: "about:blank".into(),
            template_owner: true,
        }
    }
}

#[derive(Debug)]
pub struct CloneResult {
    pub root: NodeId,
    pub pairs: Vec<(NodeId, NodeId)>,
}

pub(super) struct Adoption {
    owners: Vec<(NodeId, NodeId)>,
    documents: Vec<(NodeId, DocumentMetadata)>,
    templates: BTreeMap<NodeId, NodeId>,
    bytes: usize,
}

impl Document {
    pub fn mode_for(&self, id: NodeId) -> Mode {
        self.nodes
            .get(id)
            .and_then(|n| {
                self.documents.get(&if matches!(n.kind, Kind::Document) {
                    id
                } else {
                    n.owner_document
                })
            })
            .map(|m| m.mode)
            .unwrap_or(self.mode)
    }
    pub fn node_document(&self, id: NodeId) -> Result<NodeId> {
        let node = self.node(id)?;
        Ok(if matches!(node.kind, Kind::Document) {
            id
        } else {
            node.owner_document
        })
    }
    pub fn document_metadata(&self, id: NodeId) -> Result<Option<&DocumentMetadata>> {
        if !matches!(self.node(id)?.kind, Kind::Document) {
            return Err("Illegal Document receiver".into());
        }
        Ok(self.documents.get(&id))
    }
    pub fn is_connected(&self, mut id: NodeId) -> bool {
        for _ in 0..=MAX_DEPTH {
            if let Some(parent) = self.shadow_including_parent(id) {
                id = parent;
            } else {
                return self
                    .nodes
                    .get(id)
                    .is_some_and(|n| matches!(n.kind, Kind::Document));
            }
        }
        false
    }
    pub(super) fn reserve_owner_work(&mut self, work: usize) -> Result<()> {
        self.owner_work = self.owner_work.saturating_add(work);
        if self.owner_work > 4 * 1024 * 1024 {
            return Err("DOM clone/adoption work budget exceeded".into());
        }
        Ok(())
    }
    pub(super) fn needs_template_document(&self, owner: NodeId) -> bool {
        !self.documents.get(&owner).is_some_and(|m| m.template_owner)
            && !self.template_documents.contains_key(&owner)
    }
    pub(super) fn template_document(&mut self, owner: NodeId) -> Result<NodeId> {
        if self.documents.get(&owner).is_some_and(|m| m.template_owner) {
            return Ok(owner);
        }
        if let Some(&id) = self.template_documents.get(&owner) {
            return Ok(id);
        }
        let meta = DocumentMetadata::inert();
        if self.nodes.len() >= MAX_NODES {
            return Err("DOM node limit exceeded".into());
        }
        self.charge(meta.bytes())?;
        let id = self.add(Kind::Document)?;
        self.nodes[id].owner_document = id;
        self.documents.insert(id, meta);
        self.template_documents.insert(owner, id);
        Ok(id)
    }
    pub(super) fn plan_adoption(&mut self, root: NodeId, owner: NodeId) -> Result<Adoption> {
        self.node(root)?;
        self.plan_adoptions(&[root], owner)
    }

    pub(super) fn plan_adoptions(&mut self, roots: &[NodeId], owner: NodeId) -> Result<Adoption> {
        self.node(owner)?;
        let mut plan = Adoption {
            owners: Vec::new(),
            documents: Vec::new(),
            templates: BTreeMap::new(),
            bytes: 0,
        };
        let mut stack = roots
            .iter()
            .copied()
            .filter(|&root| self.nodes[root].owner_document != owner)
            .map(|root| (root, owner, 0usize))
            .collect::<Vec<_>>();
        while let Some((id, target, depth)) = stack.pop() {
            if depth > MAX_DEPTH {
                return Err("DOM depth limit exceeded".into());
            }
            self.reserve_owner_work(1)?;
            let node = self.node(id)?;
            if matches!(node.kind, Kind::Document) {
                return Err("NotSupportedError: cannot adopt a document".into());
            }
            plan.owners.push((id, target));
            stack.extend(
                node.children
                    .iter()
                    .map(|&child| (child, target, depth + 1)),
            );
            if let Some(root) = self.shadow_root(id) {
                stack.push((root, target, depth + 1));
            }
            if let Some(content) = node.template_content {
                let content_owner = if self
                    .documents
                    .get(&target)
                    .is_some_and(|m| m.template_owner)
                    || plan
                        .documents
                        .iter()
                        .any(|(id, m)| *id == target && m.template_owner)
                {
                    target
                } else if let Some(&owner) = self
                    .template_documents
                    .get(&target)
                    .or_else(|| plan.templates.get(&target))
                {
                    owner
                } else {
                    let meta = DocumentMetadata::inert();
                    let next = self.nodes.len() + plan.documents.len();
                    plan.bytes += meta.bytes();
                    plan.documents.push((next, meta));
                    plan.templates.insert(target, next);
                    next
                };
                stack.push((content, content_owner, depth + 1));
            }
        }
        if self.nodes.len() + plan.documents.len() > MAX_NODES {
            return Err("DOM node limit exceeded".into());
        }
        if self.charged_bytes.saturating_add(plan.bytes) > MAX_DOM_BYTES {
            return Err("DOM allocation limit exceeded".into());
        }
        Ok(plan)
    }
    pub(super) fn commit_adoption(&mut self, plan: Adoption) {
        // All resource and topology checks precede this commit; no fallible DOM operations.
        for (id, meta) in plan.documents {
            debug_assert_eq!(id, self.nodes.len());
            self.nodes.push(crate::Node {
                owner_document: id,
                value_dirty: false,
                kind: Kind::Document,
                attributes: Default::default(),
                namespace: Default::default(),
                prefix: None,
                parent: None,
                children: Vec::new(),
                value: None,
                selection: Default::default(),
                form_state: Default::default(),
                template_content: None,
                template_host: None,
                inert_script: false,
            });
            self.documents.insert(id, meta);
        }
        self.template_documents.extend(plan.templates);
        self.charged_bytes += plan.bytes;
        for (id, owner) in plan.owners {
            self.nodes[id].owner_document = owner;
        }
    }
    pub fn adopt_into(&mut self, root: NodeId, owner: NodeId) -> Result<()> {
        if self.shadow_host(root).is_some() {
            return Err("HierarchyRequestError: cannot adopt a shadow root".into());
        }
        if owner != 0 && !matches!(self.node(owner)?.kind, Kind::Document) {
            return Err("Illegal Document receiver".into());
        }
        let plan = self.plan_adoption(root, owner)?;
        self.commit_adoption(plan);
        Ok(())
    }
    pub fn adopt_node(&mut self, root: NodeId, owner: NodeId) -> Result<()> {
        self.document_metadata(owner)?;
        let node = self.node(root)?;
        if matches!(node.kind, Kind::Document) {
            return Err("NotSupportedError: cannot adopt a document".into());
        }
        if self.shadow_host(root).is_some() {
            return Err("HierarchyRequestError: cannot adopt a shadow root".into());
        }
        let attached = node.parent.is_some();
        let plan = self.plan_adoption(root, owner)?;
        if attached {
            self.reserve_parser_owner_repair()?;
            self.reserve_form_name_repairs(1, 0)?;
            self.detach_reserved(root);
        }
        self.commit_adoption(plan);
        self.changed();
        if attached {
            self.repair_form_names();
        }
        Ok(())
    }

    pub fn created_in(&mut self, root: NodeId, owner: NodeId) -> Result<NodeId> {
        self.document_metadata(owner)?;
        self.adopt_into(root, owner)?;
        Ok(root)
    }
}
