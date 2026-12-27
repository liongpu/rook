//! Presentational boxes share the layout pipeline and have no DOM handles.
use super::*;
use rook_dom::{GeneratedPseudo, MAX_NODES};
use std::borrow::Cow;

const MAX_GENERATED_NODES: usize = 1024;
const MAX_CONTENT_BYTES: usize = 256 * 1024;

#[derive(Debug, Default)]
pub(super) struct RenderTree {
    base: std::rc::Rc<FlatTree>,
    nodes: Vec<GeneratedNode>,
    children: BTreeMap<NodeId, Vec<NodeId>>,
    text_bytes: usize,
}

#[derive(Debug)]
struct GeneratedNode {
    kind: Kind,
    parent: NodeId,
    origin: NodeId,
    text_child: Option<NodeId>,
}

impl RenderTree {
    pub(super) fn new(base: std::rc::Rc<FlatTree>) -> Self {
        Self {
            base,
            ..Self::default()
        }
    }

    // Generated nodes follow the reserved DOM arena, even for short pages.
    pub(super) fn index_len(&self, doc: &Document) -> usize {
        if self.nodes.is_empty() {
            doc.len()
        } else {
            MAX_NODES + self.nodes.len()
        }
    }

    fn generated(&self, id: NodeId) -> Option<&GeneratedNode> {
        id.checked_sub(MAX_NODES).and_then(|n| self.nodes.get(n))
    }

    pub(super) fn kind<'a>(&'a self, doc: &'a Document, id: NodeId) -> Result<&'a Kind> {
        match self.generated(id) {
            Some(node) => Ok(&node.kind),
            None => Ok(&doc.node(id)?.kind),
        }
    }

    pub(super) fn namespace<'a>(&self, doc: &'a Document, id: NodeId) -> Result<&'a Namespace> {
        match self.generated(id) {
            Some(_) => Ok(&Namespace::Html),
            None => Ok(&doc.node(id)?.namespace),
        }
    }

    pub(super) fn children<'a>(&'a self, doc: &'a Document, id: NodeId) -> Result<&'a [NodeId]> {
        if let Some(node) = self.generated(id) {
            Ok(node.text_child.as_slice())
        } else if let Some(children) = self.children.get(&id) {
            Ok(children)
        } else {
            self.base.children(doc, id)
        }
    }

    fn children_for_traversal<'a>(
        &self,
        doc: &'a Document,
        id: NodeId,
    ) -> Result<Cow<'a, [NodeId]>> {
        // Descending can mutate the render tree by adding generated boxes.
        // Only a list owned by the immutable DOM can stay borrowed.
        if id < MAX_NODES
            && !self.children.contains_key(&id)
            && let Some(children) = self.base.dom_children(doc, id)?
        {
            return Ok(Cow::Borrowed(children));
        }
        self.children(doc, id)
            .map(|children| Cow::Owned(children.to_vec()))
    }

    pub(super) fn parent(&self, doc: &Document, id: NodeId) -> Result<Option<NodeId>> {
        if let Some(node) = self.generated(id) {
            Ok(Some(node.parent))
        } else {
            self.base.parent(doc, id)
        }
    }

    pub(super) fn origin(&self, id: NodeId) -> NodeId {
        self.generated(id).map_or(id, |node| node.origin)
    }

    pub(super) fn retained_bytes(&self) -> usize {
        self.base.retained_bytes()
            + self.nodes.capacity() * size_of::<GeneratedNode>()
            + self.text_bytes
            + self
                .children
                .values()
                .map(|c| c.capacity() * size_of::<NodeId>() + 128)
                .sum::<usize>()
    }

    fn insert(
        &mut self,
        doc: &Document,
        origin: NodeId,
        pseudo: GeneratedPseudo,
        text: String,
    ) -> Result<NodeId> {
        if self.nodes.len() + 1 + usize::from(!text.is_empty()) > MAX_GENERATED_NODES {
            return Err("layout generated node limit exceeded".into());
        }
        self.text_bytes += text.capacity();
        if self.text_bytes > MAX_CONTENT_BYTES {
            return Err("layout generated content byte budget exceeded".into());
        }
        let children = match self.children.entry(origin) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(self.base.children(doc, origin)?.to_vec())
            }
        };
        let id = MAX_NODES + self.nodes.len();
        let text_child = (!text.is_empty()).then_some(id + 1);
        self.nodes.push(GeneratedNode {
            kind: Kind::Element(String::new()),
            parent: origin,
            origin,
            text_child,
        });
        if text_child.is_some() {
            self.nodes.push(GeneratedNode {
                kind: Kind::Text(text),
                parent: id,
                origin,
                text_child: None,
            });
        }
        match pseudo {
            GeneratedPseudo::Before => children.insert(0, id),
            GeneratedPseudo::After => children.push(id),
        }
        Ok(id)
    }
}

#[derive(Default)]
pub(super) struct GeneratedStyles {
    visited: Vec<bool>,
    work: usize,
    values: BTreeMap<NodeId, rook_dom::ResolvedProperties>,
}

impl GeneratedStyles {
    pub(super) fn new(enabled: bool, len: usize) -> Self {
        Self {
            visited: if enabled {
                vec![false; len]
            } else {
                Vec::new()
            },
            ..Self::default()
        }
    }

    pub(super) fn take(&mut self, id: NodeId) -> Option<rook_dom::ResolvedProperties> {
        self.values.remove(&id)
    }
}

impl<'a> Builder<'a> {
    pub(super) fn children(&mut self, id: NodeId) -> Result<&[NodeId]> {
        self.prepare_children(id)?;
        self.flat.children(self.doc, id)
    }

    pub(super) fn children_for_traversal(&mut self, id: NodeId) -> Result<Cow<'a, [NodeId]>> {
        self.prepare_children(id)?;
        self.flat.children_for_traversal(self.doc, id)
    }

    fn prepare_children(&mut self, id: NodeId) -> Result<()> {
        if let Some(seen) = self.generated.visited.get_mut(id)
            && !std::mem::replace(seen, true)
            && let mut matches = self.styles.matched_generated_pseudos(self.doc, id)
            && let Some(first) = matches.next()
            && self.doc.node(id)?.namespace == Namespace::Html
            && !self.is_replaced(id)
        {
            for pseudo in std::iter::once(first).chain(matches) {
                let generated = self.styles.generated_layout(
                    self.doc,
                    id,
                    pseudo,
                    &mut self.generated.work,
                    &mut self.cascade,
                )?;
                self.charge_style_bytes(0)?;
                let Some(resolved) = generated else {
                    continue;
                };
                let text = rook_css::tokenize(&resolved.values()["content"])?
                    .into_iter()
                    .filter_map(|token| match token.kind {
                        rook_css::Kind::String(text) => Some(text),
                        _ => None,
                    })
                    .collect::<String>();
                let id = self.flat.insert(self.doc, id, pseudo, text)?;
                self.generated.values.insert(id, resolved);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_nodes_cannot_allocate_dom_handles_or_exceed_the_render_limit() {
        let doc = Document::parse("<!doctype html><div>original</div>").unwrap();
        let origin = doc.query(0, "div").unwrap()[0];
        let mut tree = RenderTree::new(std::rc::Rc::new(FlatTree::build(&doc).unwrap()));
        let child = tree.children(&doc, origin).unwrap()[0];
        let plain = tree.children_for_traversal(&doc, origin).unwrap();
        assert!(matches!(plain, Cow::Borrowed(_)));
        let count = doc.len();
        for n in 0..MAX_GENERATED_NODES / 2 {
            let id = tree
                .insert(&doc, origin, GeneratedPseudo::Before, "x".into())
                .unwrap();
            assert_eq!(id, MAX_NODES + n * 2);
            assert_eq!(tree.origin(id + 1), origin);
            assert_eq!(tree.parent(&doc, id + 1).unwrap(), Some(id));
            assert!(doc.node(id).is_err());
        }
        assert!(
            tree.insert(&doc, origin, GeneratedPseudo::After, String::new())
                .is_err()
        );
        assert_eq!(doc.len(), count);
        assert_eq!(tree.children(&doc, origin).unwrap().last(), Some(&child));
        let generated = tree.children_for_traversal(&doc, origin).unwrap();
        assert!(matches!(generated, Cow::Owned(_)));
        assert_eq!(generated.as_ref(), tree.children(&doc, origin).unwrap());
        assert_eq!(plain.as_ref(), &[child]);
        assert_eq!(doc.node(origin).unwrap().children, [child]);
    }
}
