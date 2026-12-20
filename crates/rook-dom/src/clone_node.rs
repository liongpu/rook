//! Clone native state without serialization, JS getters or insertion side effects.
use crate::{
    CloneResult, Document, DocumentMetadata, FormState, Kind, MAX_DEPTH, MAX_DOM_BYTES, MAX_NODES,
    Node, NodeId, Result, Selection,
};
use std::collections::BTreeMap;

fn copied_bytes(n: &Node) -> usize {
    n.kind.data_bytes()
        + n.prefix.as_ref().map_or(0, String::len)
        + n.namespace.uri().map_or(0, str::len)
        + n.attributes
            .all()
            .iter()
            .map(|a| {
                a.name.len()
                    + a.local.len()
                    + a.prefix.as_ref().map_or(0, String::len)
                    + a.namespace.uri().map_or(0, str::len)
                    + a.value.len()
            })
            .sum::<usize>()
}
fn blank(kind: Kind, owner: NodeId) -> Node {
    Node {
        owner_document: owner,
        value_dirty: false,
        kind,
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
    }
}
struct Plan {
    base: usize,
    nodes: Vec<Node>,
    documents: BTreeMap<NodeId, DocumentMetadata>,
    templates: BTreeMap<NodeId, NodeId>,
    pairs: Vec<(NodeId, NodeId)>,
    bytes: usize,
}
impl Plan {
    fn reserve(&mut self, doc: &Document, bytes: usize) -> Result<()> {
        if self.base + self.nodes.len() >= MAX_NODES {
            return Err("DOM node limit exceeded".into());
        }
        self.bytes = self.bytes.checked_add(bytes).ok_or("DOM budget overflow")?;
        if doc.charged_bytes.saturating_add(self.bytes) > MAX_DOM_BYTES {
            return Err("DOM allocation limit exceeded".into());
        }
        Ok(())
    }
    fn template_owner(&mut self, doc: &Document, owner: NodeId) -> Result<NodeId> {
        if self
            .documents
            .get(&owner)
            .or_else(|| doc.documents.get(&owner))
            .is_some_and(|m| m.template_owner)
        {
            return Ok(owner);
        }
        if let Some(&id) = self
            .templates
            .get(&owner)
            .or_else(|| doc.template_documents.get(&owner))
        {
            return Ok(id);
        }
        let meta = DocumentMetadata::inert();
        self.reserve(doc, meta.bytes())?;
        let id = self.base + self.nodes.len();
        self.nodes.push(blank(Kind::Document, id));
        self.documents.insert(id, meta);
        self.templates.insert(owner, id);
        Ok(id)
    }
}
impl Document {
    pub fn clone_node(
        &mut self,
        root: NodeId,
        deep: bool,
        url: &str,
        base: &str,
    ) -> Result<CloneResult> {
        if url.len() > 4096 || base.len() > 4096 {
            return Err("document URL metadata limit exceeded".into());
        }
        self.node(root)?;
        if self.shadow_host(root).is_some() {
            return Err("NotSupportedError: cannot clone a shadow root".into());
        }
        let mut plan = Plan {
            base: self.nodes.len(),
            nodes: Vec::new(),
            documents: BTreeMap::new(),
            templates: BTreeMap::new(),
            pairs: Vec::new(),
            bytes: 0,
        };
        let mut stack = vec![(root, self.node_document(root)?, None, 0usize)];
        while let Some((source, owner, parent, depth)) = stack.pop() {
            if depth > MAX_DEPTH {
                return Err("DOM depth limit exceeded".into());
            }
            self.reserve_owner_work(1)?;
            let node = self.node(source)?;
            let document = matches!(node.kind, Kind::Document);
            let mut metadata = if document {
                Some(
                    self.documents
                        .get(&source)
                        .cloned()
                        .unwrap_or_else(|| DocumentMetadata {
                            mode: self.mode,
                            encoding: self.character_encoding.clone(),
                            url: url.into(),
                            base: base.into(),
                            template_owner: false,
                        }),
                )
            } else {
                None
            };
            if let Some(meta) = metadata.as_mut() {
                meta.template_owner = false;
            }
            let value = if self.is_html(source, "textarea") {
                Some(self.value_units(source)?)
            } else if self.is_html(source, "input") {
                node.value.clone()
            } else {
                None
            };
            let bytes = copied_bytes(node)
                + value.as_ref().map_or(0, |v| v.len() * 2)
                + metadata.as_ref().map_or(0, DocumentMetadata::bytes);
            plan.reserve(self, bytes)?;
            let id = plan.base + plan.nodes.len();
            let mut copy = node.clone();
            copy.owner_document = if document { id } else { owner };
            copy.parent = parent;
            copy.children = Vec::new();
            copy.template_content = None;
            copy.template_host = None;
            copy.selection = Selection::default();
            copy.form_state = FormState::default();
            copy.value = value;
            copy.value_dirty = node.value_dirty;
            if self.is_html(source, "input") {
                copy.form_state.checked_dirty = node.form_state.checked_dirty;
                copy.form_state.indeterminate = node.form_state.indeterminate;
            }
            plan.nodes.push(copy);
            plan.pairs.push((source, id));
            if let Some(meta) = metadata {
                plan.documents.insert(id, meta);
            }
            if let Some(parent) = parent {
                plan.nodes[parent - plan.base].children.push(id);
            }
            if deep {
                for &child in node.children.iter().rev() {
                    stack.push((
                        child,
                        if document { id } else { owner },
                        Some(id),
                        depth + 1,
                    ));
                }
            }
            if let Some(content) = node.template_content {
                let content_owner = plan.template_owner(self, owner)?;
                plan.reserve(self, 0)?;
                let fragment = plan.base + plan.nodes.len();
                let mut fresh = blank(Kind::Fragment, content_owner);
                fresh.template_host = Some(id);
                plan.nodes.push(fresh);
                plan.nodes[id - plan.base].template_content = Some(fragment);
                plan.pairs.push((content, fragment));
                if deep {
                    for &child in self.node(content)?.children.iter().rev() {
                        stack.push((child, content_owner, Some(fragment), depth + 2));
                    }
                }
            }
        }
        let inputs = plan
            .pairs
            .iter()
            .filter_map(|&(source, _)| self.is_html(source, "input").then_some(source))
            .collect::<Vec<_>>();
        let checked = self.clone_checked_values(&inputs)?;
        for &(source, id) in &plan.pairs {
            if let Some(&value) = checked.get(&source) {
                plan.nodes[id - plan.base].form_state.checked = Some(value);
            }
        }
        let root = plan.base;
        self.nodes.extend(plan.nodes);
        self.documents.extend(plan.documents);
        self.template_documents.extend(plan.templates);
        self.charged_bytes += plan.bytes;
        self.changed();
        Ok(CloneResult {
            root,
            pairs: plan.pairs,
        })
    }
}
