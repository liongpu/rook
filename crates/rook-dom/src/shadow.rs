//! Native shadow trees and the flat tree used by CSS, layout and paint.
use crate::{Document, Kind, MAX_DEPTH, Namespace, NodeId, Result};
use rook_css::check_execution_deadline;
use std::collections::BTreeMap;
use std::mem::size_of;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShadowMode {
    Open,
    Closed,
}

impl ShadowMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ShadowHost {
    host: NodeId,
    mode: ShadowMode,
    declarative: bool,
}

impl Document {
    pub(super) fn declarative_shadow_mode(
        &self,
        host: NodeId,
        template: NodeId,
    ) -> Result<Option<ShadowMode>> {
        if self.shadow_roots.contains_key(&host) || !self.shadow_host_eligible(host) {
            return Ok(None);
        }
        Ok(match self.attr_ns(template, "", "shadowrootmode")? {
            Some(mode) if mode.eq_ignore_ascii_case("open") => Some(ShadowMode::Open),
            Some(mode) if mode.eq_ignore_ascii_case("closed") => Some(ShadowMode::Closed),
            _ => None,
        })
    }

    pub(crate) fn attach_declarative_shadow(
        &mut self,
        host: NodeId,
        template: NodeId,
    ) -> Result<Option<NodeId>> {
        let Some(parent) = self.node(template)?.parent else {
            return Ok(None);
        };
        let Some(mode) = self.declarative_shadow_mode(host, template)? else {
            return Ok(None);
        };
        let root = self.template_content(template)?;
        let owner = self.node_document(host)?;
        self.charge(128)?;
        // Keep the detached template on the parser stack as its insertion marker.
        let children = &mut self.nodes[parent].children;
        if children.last() == Some(&template) {
            children.pop();
        } else {
            children.retain(|&child| child != template);
        }
        self.nodes[template].parent = None;
        self.nodes[template].template_content = None;
        self.nodes[root].template_host = None;
        self.nodes[root].owner_document = owner;
        self.register_shadow(host, root, mode, true);
        Ok(Some(root))
    }

    pub fn attach_shadow(&mut self, host: NodeId, mode: ShadowMode) -> Result<NodeId> {
        self.node(host)?;
        if !self.shadow_host_eligible(host) {
            return Err("NotSupportedError: invalid shadow host".into());
        }
        if let Some(root) = self.shadow_root(host) {
            let info = self.shadow_hosts[&root];
            if !info.declarative || info.mode != mode {
                return Err("NotSupportedError: host already has a shadow root".into());
            }
            self.mutate(root, crate::Mutation::ReplaceChildren, Vec::new())?;
            self.shadow_hosts.get_mut(&root).unwrap().declarative = false;
            return Ok(root);
        }

        let mut cursor = Some(host);
        let mut ancestors = 0;
        while let Some(id) = cursor {
            ancestors += 1;
            if ancestors > MAX_DEPTH {
                return Err("DOM depth limit exceeded".into());
            }
            cursor = self
                .shadow_including_parent(id)
                .or(self.nodes[id].template_host);
        }
        if self.nodes.len() >= crate::MAX_NODES {
            return Err("DOM node limit exceeded".into());
        }
        let owner = self.node_document(host)?;
        self.charge(128)?;
        let root = self.fragment()?;
        self.nodes[root].owner_document = owner;
        self.register_shadow(host, root, mode, false);
        Ok(root)
    }

    fn register_shadow(&mut self, host: NodeId, root: NodeId, mode: ShadowMode, declarative: bool) {
        self.shadow_roots.insert(host, root);
        self.shadow_hosts.insert(
            root,
            ShadowHost {
                host,
                mode,
                declarative,
            },
        );
        self.changed();
    }

    pub fn open_shadow_root(&self, host: NodeId) -> Option<NodeId> {
        self.shadow_root(host)
            .filter(|root| self.shadow_mode(*root) == Some(ShadowMode::Open))
    }

    pub fn shadow_mode(&self, root: NodeId) -> Option<ShadowMode> {
        self.shadow_hosts.get(&root).map(|info| info.mode)
    }

    pub fn root_node(&self, id: NodeId, composed: bool) -> Result<NodeId> {
        self.node(id)?;
        let mut root = self.tree_root(id);
        if composed {
            while let Some(host) = self.shadow_host(root) {
                root = self.tree_root(host);
            }
        }
        Ok(root)
    }

    pub fn shadow_active_element(&self, root: NodeId) -> Result<Option<NodeId>> {
        if !self.shadow_hosts.contains_key(&root) {
            return Err("Illegal ShadowRoot receiver".into());
        }
        Ok(self
            .focused()
            .map(|id| self.retarget(id, root))
            .filter(|&id| self.tree_root(id) == root))
    }

    fn shadow_host_eligible(&self, id: NodeId) -> bool {
        let node = &self.nodes[id];
        if node.namespace != Namespace::Html {
            return false;
        }
        let Kind::Element(tag) = &node.kind else {
            return false;
        };
        matches!(
            tag.as_str(),
            "article"
                | "aside"
                | "blockquote"
                | "body"
                | "div"
                | "footer"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "header"
                | "main"
                | "nav"
                | "p"
                | "section"
                | "span"
        ) || (tag.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && tag.contains('-')
            && tag
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"-_.".contains(&c))
            && !matches!(
                tag.as_str(),
                "annotation-xml"
                    | "color-profile"
                    | "font-face"
                    | "font-face-src"
                    | "font-face-uri"
                    | "font-face-format"
                    | "font-face-name"
                    | "missing-glyph"
            ))
    }

    pub(crate) fn shadow_root(&self, host: NodeId) -> Option<NodeId> {
        self.shadow_roots.get(&host).copied()
    }

    pub fn shadow_host(&self, root: NodeId) -> Option<NodeId> {
        self.shadow_hosts.get(&root).map(|info| info.host)
    }

    pub(crate) fn shadow_scopes(&self) -> impl Iterator<Item = (NodeId, NodeId)> + '_ {
        self.shadow_roots
            .iter()
            .filter_map(|(&host, &root)| self.connected(host).then_some((host, root)))
    }

    fn slottable_name(&self, id: NodeId) -> Result<Option<&str>> {
        Ok(match self.node(id)?.kind {
            Kind::Text(_) => Some(""),
            Kind::Element(_) => Some(self.attr_ns(id, "", "slot")?.unwrap_or("")),
            _ => None,
        })
    }

    fn named_assignments(
        &self,
        root: NodeId,
        host: NodeId,
        deadline: Option<Instant>,
    ) -> Result<BTreeMap<NodeId, Vec<NodeId>>> {
        let mut first = BTreeMap::new();
        for (index, id) in self.descendant_ids(root).enumerate() {
            if index.is_multiple_of(256) {
                check_execution_deadline(deadline)?;
            }
            if self.is_html(id, "slot") {
                first
                    .entry(self.attr_ns(id, "", "name")?.unwrap_or(""))
                    .or_insert(id);
            }
        }
        let mut assigned: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
        for (index, &child) in self.node(host)?.children.iter().enumerate() {
            if index.is_multiple_of(256) {
                check_execution_deadline(deadline)?;
            }
            if let Some(name) = self.slottable_name(child)?
                && let Some(&slot) = first.get(name)
            {
                assigned.entry(slot).or_default().push(child);
            }
        }
        Ok(assigned)
    }

    pub fn assigned_slot(&self, id: NodeId) -> Result<Option<NodeId>> {
        let node = self.node(id)?;
        let Some(root) = node.parent.and_then(|host| self.open_shadow_root(host)) else {
            return Ok(None);
        };
        self.named_slot_for(id, root, &mut 0)
    }

    pub(super) fn named_slot_for(
        &self,
        id: NodeId,
        root: NodeId,
        work: &mut usize,
    ) -> Result<Option<NodeId>> {
        let Some(name) = self.slottable_name(id)? else {
            return Ok(None);
        };
        let candidates = self.descendants(root);
        *work += candidates.len();
        if *work > crate::MAX_NODES * 4 {
            return Err("slot lookup work limit exceeded".into());
        }
        Ok(candidates.into_iter().find(|&slot| {
            self.is_html(slot, "slot")
                && self.attr_ns(slot, "", "name").ok().flatten().unwrap_or("") == name
        }))
    }

    pub fn assigned_nodes(&self, slot: NodeId, flatten: bool) -> Result<Vec<NodeId>> {
        if !self.is_html(slot, "slot") {
            return Err("Illegal HTMLSlotElement receiver".into());
        }
        let root = self.tree_root(slot);
        let Some(host) = self.shadow_host(root) else {
            return Ok(Vec::new());
        };
        let mut assignments = BTreeMap::from([(root, self.named_assignments(root, host, None)?)]);
        if !flatten {
            return Ok(assignments
                .get_mut(&root)
                .unwrap()
                .remove(&slot)
                .unwrap_or_default());
        }
        let mut output = Vec::new();
        let mut stack = vec![(slot, Some((root, host)))];
        let mut work = 0;
        while let Some((id, scope)) = stack.pop() {
            work += 1;
            if work > crate::MAX_NODES {
                return Err("slot flattening work limit exceeded".into());
            }
            let Some((root, host)) = scope else {
                output.push(id);
                continue;
            };
            let assigned = match assignments.entry(root) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(self.named_assignments(root, host, None)?)
                }
            };
            let children = assigned
                .get(&id)
                .map_or(self.node(id)?.children.as_slice(), |nodes| nodes.as_slice());
            for &child in children.iter().rev() {
                if self.slottable_name(child)?.is_none() {
                    continue;
                }
                let scope = if self.is_html(child, "slot") {
                    let root = self.tree_root(child);
                    self.shadow_host(root).map(|host| (root, host))
                } else {
                    None
                };
                stack.push((child, scope));
            }
        }
        Ok(output)
    }

    pub(crate) fn shadow_including_parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes.get(id)?.parent.or_else(|| self.shadow_host(id))
    }

    /// Retarget page-facing hit and focus results across shadow boundaries.
    pub fn document_target(&self, id: NodeId) -> NodeId {
        self.retarget(id, 0)
    }

    pub fn retarget(&self, mut id: NodeId, mut observer: NodeId) -> NodeId {
        if self.shadow_hosts.is_empty() {
            return id;
        }
        let mut observers = Vec::new();
        for _ in 0..MAX_DEPTH {
            let root = self.tree_root(observer);
            let Some(host) = self.shadow_host(root) else {
                break;
            };
            observers.push(root);
            observer = host;
        }
        for _ in 0..MAX_DEPTH {
            let root = self.tree_root(id);
            let Some(host) = self.shadow_host(root) else {
                break;
            };
            if observers.contains(&root) {
                break;
            }
            id = host;
        }
        id
    }
}

#[derive(Debug, Default)]
pub struct FlatTree {
    projection: Option<Projection>,
}

#[derive(Debug)]
struct Projection {
    children: Vec<Vec<NodeId>>,
    parents: Vec<Option<NodeId>>,
}

impl FlatTree {
    pub fn build(doc: &Document) -> Result<Self> {
        Self::build_with_deadline(doc, None)
    }

    pub(crate) fn build_with_deadline(doc: &Document, deadline: Option<Instant>) -> Result<Self> {
        check_execution_deadline(deadline)?;
        if doc.shadow_roots.is_empty() {
            return Ok(Self::default());
        }
        let mut assigned = BTreeMap::new();
        for (host, root) in doc.shadow_scopes() {
            check_execution_deadline(deadline)?;
            assigned.extend(doc.named_assignments(root, host, deadline)?);
        }
        let mut children = vec![Vec::new(); doc.len()];
        let mut parents = vec![None; doc.len()];
        let mut stack = vec![(0, 0)];
        let mut projected: usize = 0;
        while let Some((id, depth)) = stack.pop() {
            if projected.is_multiple_of(256) {
                check_execution_deadline(deadline)?;
            }
            projected += 1;
            let content = doc.shadow_root(id).unwrap_or(id);
            let slots = assigned
                .remove(&id)
                .unwrap_or_else(|| doc.nodes[content].children.clone());
            for &child in slots.iter().rev() {
                if depth >= MAX_DEPTH {
                    return Err("flat tree depth limit exceeded".into());
                }
                debug_assert!(child != 0 && parents[child].is_none());
                parents[child] = Some(id);
                stack.push((child, depth + 1));
            }
            children[id] = slots;
        }
        check_execution_deadline(deadline)?;
        Ok(Self {
            projection: Some(Projection { children, parents }),
        })
    }

    pub fn children<'a>(&'a self, doc: &'a Document, id: NodeId) -> Result<&'a [NodeId]> {
        let node = doc.node(id)?;
        Ok(match &self.projection {
            Some(tree) => &tree.children[id],
            None => &node.children,
        })
    }

    /// Borrow from the document alone when no shadow projection owns the list.
    pub fn dom_children<'a>(&self, doc: &'a Document, id: NodeId) -> Result<Option<&'a [NodeId]>> {
        let node = doc.node(id)?;
        Ok(self
            .projection
            .is_none()
            .then_some(node.children.as_slice()))
    }

    pub fn parent(&self, doc: &Document, id: NodeId) -> Result<Option<NodeId>> {
        let node = doc.node(id)?;
        Ok(match &self.projection {
            Some(tree) => tree.parents[id],
            None => node.parent,
        })
    }

    pub fn retained_bytes(&self) -> usize {
        self.projection.as_ref().map_or(0, |tree| {
            tree.parents.capacity() * size_of::<Option<NodeId>>()
                + tree.children.capacity() * size_of::<Vec<NodeId>>()
                + tree
                    .children
                    .iter()
                    .map(|list| list.capacity() * size_of::<NodeId>())
                    .sum::<usize>()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Styles;

    #[test]
    fn projects_slots_and_keeps_dom_and_styles_scoped() {
        let mut doc = Document::parse(r#"<!doctype html>
            <style>x-menu { color: purple } .inner { display: none }</style>
            <x-menu id=host><template shadowrootmode=open>
                <style>
                    :host { display: contents; color: black; }
                    :host(:not([loaded], :focus-within)) slot[name=panel] { display: none; }
                    .inner { color: red; }
                    body .inner { color: green; }
                    slot { font-weight: bold; }
                </style>
                <b class=inner>Inside</b>
                <slot name=trigger></slot>
                <slot name=panel><i class=fallback>Fallback</i></slot>
                <slot name=panel><i class=duplicate>Second slot</i></slot>
                <slot><i class=default>Default fallback</i></slot>
            </template><button slot=trigger>Menu</button><div slot=panel>Links</div>Default text<i slot=unassigned class=outside>Outside</i></x-menu>
            <b class=inner>Outside</b>"#).unwrap();
        let host = doc.query(0, "#host").unwrap()[0];
        let root = doc.shadow_root(host).unwrap();
        let button = doc.query(host, "button").unwrap()[0];
        let panel = doc.query(host, "[slot=panel]").unwrap()[0];
        let inside = doc.query(root, ".inner").unwrap()[0];
        let outside = doc.query(0, ".inner").unwrap()[0];
        let slots = doc.query(root, "slot").unwrap();
        assert!(doc.query(0, "template").unwrap().is_empty());
        assert!(doc.query(root, "x-menu .inner").unwrap().is_empty());
        assert_eq!(doc.query(0, ".inner").unwrap(), [outside]);
        assert_eq!(doc.node(root).unwrap().parent, None);
        assert_eq!(doc.node_document(inside).unwrap(), 0);
        assert!(doc.is_connected(inside));
        assert_eq!(doc.document_target(inside), host);

        let mut styles = Styles::default();
        let flat = styles.flat_tree(&doc).unwrap();
        assert_eq!(flat.children(&doc, slots[0]).unwrap(), [button]);
        assert_eq!(flat.children(&doc, slots[1]).unwrap(), [panel]);
        assert_eq!(
            flat.children(&doc, slots[2]).unwrap(),
            doc.query(root, ".duplicate").unwrap()
        );
        assert_eq!(flat.children(&doc, slots[3]).unwrap().len(), 1);
        assert!(matches!(
            doc.node(flat.children(&doc, slots[3]).unwrap()[0])
                .unwrap()
                .kind,
            Kind::Text(_)
        ));
        assert_eq!(
            flat.parent(&doc, doc.query(host, ".outside").unwrap()[0])
                .unwrap(),
            None
        );
        assert_eq!(
            styles.computed_property(&doc, host, "color").unwrap(),
            "rgb(128, 0, 128)"
        );
        assert_eq!(
            styles.computed_property(&doc, host, "display").unwrap(),
            "contents"
        );
        assert_eq!(
            styles.computed_property(&doc, inside, "color").unwrap(),
            "rgb(255, 0, 0)"
        );
        assert_eq!(
            styles.computed_property(&doc, inside, "display").unwrap(),
            "inline"
        );
        assert_eq!(
            styles
                .computed_property(&doc, button, "font-weight")
                .unwrap(),
            "700"
        );
        assert_eq!(
            styles.computed_property(&doc, slots[1], "display").unwrap(),
            "none"
        );

        assert!(doc.focusable_with_styles(&mut styles, button).unwrap());
        doc.set_focus(Some(button)).unwrap();
        assert_eq!(
            styles.computed_property(&doc, slots[1], "display").unwrap(),
            "contents"
        );
        doc.set_focus(None).unwrap();
        assert_eq!(
            styles.computed_property(&doc, slots[1], "display").unwrap(),
            "none"
        );

        styles.set_inline_permissions(&mut doc, false, false);
        assert_eq!(
            styles.computed_property(&doc, slots[1], "display").unwrap(),
            "contents"
        );
        assert_eq!(
            styles.computed_property(&doc, host, "display").unwrap(),
            "inline"
        );
    }

    #[test]
    fn keeps_templates_inert_and_moves_fragments_without_detaching_shadow_roots() {
        let mut doc = Document::parse(
            r#"<!doctype html><div id=a>
            <template shadowrootmode=closed><div class=inside></div></template>
            <template shadowrootmode=open><b>Second</b></template></div>
            <button><template shadowrootmode=open>Ineligible</template></button>
            <div id=b></div>"#,
        )
        .unwrap();
        let host = doc.query(0, "#a").unwrap()[0];
        let other = doc.query(0, "#b").unwrap()[0];
        let root = doc.shadow_root(host).unwrap();
        let inside = doc.query(root, ".inside").unwrap()[0];
        assert_eq!(doc.query(0, "template").unwrap().len(), 2);
        assert!(doc.adopt_node(root, 0).is_err());
        assert!(doc.append(inside, host).is_err());
        assert_eq!(doc.node(inside).unwrap().parent, Some(root));
        doc.set_inner_html(
            other,
            "<template shadowrootmode=open><p>Fragment</p></template>",
        )
        .unwrap();
        assert_eq!(doc.shadow_root(other), None);
        assert_eq!(doc.query(other, "template").unwrap().len(), 1);
        doc.remove(host).unwrap();
        assert!(!doc.connected(inside));
        assert!(!doc.is_connected(inside));
        doc.append(other, host).unwrap();
        assert!(doc.connected(inside));
        doc.append(other, root).unwrap();
        assert!(doc.node(root).unwrap().children.is_empty());
        assert_eq!(doc.shadow_root(host), Some(root));
        assert_eq!(doc.node(root).unwrap().parent, None);
        assert_eq!(doc.node(inside).unwrap().parent, Some(other));
    }

    #[test]
    fn unclosed_declarative_template_has_no_template_content_alias() {
        let doc = Document::parse(
            "<!doctype html><div id=host><template shadowrootmode=open><table>Text<tr><td>Cell",
        )
        .unwrap();
        let host = doc.find_id("host").unwrap();
        let root = doc.open_shadow_root(host).unwrap();
        assert!(doc.text_content(root).unwrap().contains("Text"));
        assert!(doc.text_content(root).unwrap().contains("Cell"));
        for id in 0..doc.len() {
            assert_ne!(doc.node(id).unwrap().template_content, Some(root));
        }
    }
}
