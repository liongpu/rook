//! Original bounded DOM and incremental HTML subset. Not yet an HTML5 parser.
mod backspace;
mod clone_node;
mod dataset;
mod doctype;
mod document_tree;
pub use doctype::{Doctype, Mode};
mod entities;
mod event_path;
pub use event_path::{EventPath, EventPathItem};
mod focus;
pub use focus::signed_integer as parse_html_integer;
mod foreign;
mod form;
mod form_names;
mod formatting;
mod fragment;
mod html;
mod html_lex;
mod label;
mod markdown;
pub use markdown::{MAX_MARKDOWN_BYTES, MarkdownExtraction};
mod metadata;
pub use metadata::{FeedLink, PageMetadata};
mod mutation;
mod mutation_observer;
mod namespace;
mod owner;
pub use owner::{CloneResult, DocumentMetadata};
mod parser_forms;
mod processing_instruction;
mod select;
mod selector;
pub use selector::GeneratedPseudo;
mod shadow;
pub use shadow::{FlatTree, ShadowMode};
mod snapshot;
mod style;
pub use style::{
    ComputedStyle, LayoutCascade, LonghandKey, ResolvedProperties, ResolvedStyleIdentity,
    StyleSource, Styles,
};
mod serialize;
mod text_control;
mod tree;
mod unicode_editing_table;

pub use form::{CheckedBackup, FormState, MAX_FORM_BYTES, MAX_FORM_ENTRIES, Validity};
pub use html::{Parser, Token};
pub use mutation::{Mutation, MutationArg};
pub use mutation_observer::{MutationObservers, ObserverOptions};
pub use namespace::{Attribute, Attributes, Namespace};
pub use snapshot::{ContactField, Snapshot, SnapshotNode};
use std::borrow::Cow;
use std::collections::BTreeMap;
pub use text_control::{Direction, Selection};

pub type NodeId = usize;
pub const MAX_HTML_BYTES: usize = 256 * 1024;
pub const MAX_DOCUMENT_BYTES: usize = 1024 * 1024;
pub const MAX_NODES: usize = 16_384;
pub const MAX_DEPTH: usize = 128;
pub const MAX_DOM_BYTES: usize = 4 * 1024 * 1024;
pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone)]
pub enum Kind {
    Document,
    Fragment,
    Doctype(Box<Doctype>),
    Element(String),
    Text(String),
    Comment(String),
    ProcessingInstruction(Box<(String, String)>),
}

impl Kind {
    fn data_bytes(&self) -> usize {
        match self {
            Self::Text(text) | Self::Element(text) | Self::Comment(text) => text.len(),
            Self::ProcessingInstruction(data) => {
                size_of::<(String, String)>() + data.0.len() + data.1.len()
            }
            Self::Doctype(data) => {
                size_of::<Doctype>()
                    + data.name.len()
                    + data.public_id.as_deref().map_or(0, str::len)
                    + data.system_id.as_deref().map_or(0, str::len)
            }
            Self::Document | Self::Fragment => 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Node {
    pub owner_document: NodeId,
    pub value_dirty: bool,
    pub kind: Kind,
    pub attributes: Attributes,
    pub namespace: Namespace,
    pub prefix: Option<String>,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub value: Option<Vec<u16>>,
    pub selection: Selection,
    pub form_state: FormState,
    pub template_content: Option<NodeId>,
    pub template_host: Option<NodeId>,
    pub inert_script: bool,
}

#[derive(Debug)]
pub struct Document {
    identity: u64,
    documents: BTreeMap<NodeId, DocumentMetadata>,
    template_documents: BTreeMap<NodeId, NodeId>,
    owner_work: usize,
    shadow_roots: BTreeMap<NodeId, NodeId>,
    shadow_hosts: BTreeMap<NodeId, shadow::ShadowHost>,
    mode: Mode,
    prolog: document_tree::Phase,
    style_epochs: BTreeMap<NodeId, u64>,
    canvas_epochs: BTreeMap<NodeId, u64>,
    nodes: Vec<Node>,
    // Arena entries keep their tag and namespace. A failed insertion can
    // truncate the arena, in which case rollback also clears this prefix.
    base_free_prefix: std::sync::atomic::AtomicUsize,
    stylesheet_elements: std::sync::Mutex<style::StylesheetElements>,
    first_class_query: std::sync::OnceLock<selector::FirstClassQuery>,
    query_classes: std::sync::OnceLock<Option<Box<selector::QueryClasses>>>,
    mutation_observers: Option<Box<MutationObservers>>,
    revision: u64,
    charged_bytes: usize,
    stack: Vec<NodeId>,
    tree: tree::Tree,
    parser_owners: parser_forms::Owners,
    form_names: form_names::Names,
    parser_borrowed_head: bool,
    frameset_ok: bool,
    scripting_enabled: bool,
    character_encoding: String,
    in_head: bool,
    body_started: bool,
    focused: Option<NodeId>,
    focused_value: Option<Vec<u16>>,
    hovered: Option<NodeId>,
    user_edited: bool,
    has_textarea: bool,
    pub warnings: Vec<String>,
}

static DOCUMENT_IDENTITIES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
fn document_identity() -> u64 {
    DOCUMENT_IDENTITIES
        .try_update(
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
            |v| v.checked_add(1),
        )
        .expect("document identity space exhausted")
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    pub fn new() -> Self {
        Self::with_scripting(true)
    }
    /// HTML parser flag, distinct from CSP execution permission.
    pub fn with_scripting(scripting_enabled: bool) -> Self {
        let mut document = Self {
            identity: document_identity(),
            documents: BTreeMap::new(),
            template_documents: BTreeMap::new(),
            owner_work: 0,
            shadow_roots: BTreeMap::new(),
            shadow_hosts: BTreeMap::new(),
            mode: Mode::NoQuirks,
            prolog: document_tree::Phase::Initial,
            style_epochs: BTreeMap::new(),
            canvas_epochs: BTreeMap::new(),
            nodes: Vec::new(),
            base_free_prefix: Default::default(),
            stylesheet_elements: Default::default(),
            first_class_query: Default::default(),
            query_classes: Default::default(),
            mutation_observers: None,
            revision: 0,
            charged_bytes: 0,
            stack: vec![0],
            tree: tree::Tree::default(),
            parser_owners: parser_forms::Owners::default(),
            form_names: form_names::Names::default(),
            parser_borrowed_head: false,
            frameset_ok: true,
            scripting_enabled,
            character_encoding: "UTF-8".into(),
            in_head: false,
            body_started: false,
            focused: None,
            focused_value: None,
            hovered: None,
            user_edited: false,
            has_textarea: false,
            warnings: vec![
                "HTML5 tokenizer and tree construction are not fully implemented".into(),
            ],
        };
        for (kind, parent) in [
            (Kind::Document, None),
            (Kind::Element("html".into()), None),
            (Kind::Element("head".into()), None),
            (Kind::Element("body".into()), None),
        ] {
            let id = document.nodes.len();
            document.nodes.push(Node {
                owner_document: 0,
                value_dirty: false,
                namespace: if matches!(kind, Kind::Element(_)) {
                    Namespace::Html
                } else {
                    Namespace::None
                },
                kind,
                attributes: Attributes::default(),
                prefix: None,
                parent,
                children: Vec::new(),
                value: None,
                selection: Selection::default(),
                form_state: FormState::default(),
                template_content: None,
                template_host: None,
                inert_script: false,
            });
            if let Some(parent) = parent {
                document.nodes[parent].children.push(id);
            }
        }
        document
    }
    pub fn character_encoding(&self) -> &str {
        &self.character_encoding
    }
    pub fn set_character_encoding(&mut self, value: &str) -> Result<()> {
        if self.prolog != document_tree::Phase::Initial
            || value.is_empty()
            || value.len() > 63
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err("invalid document encoding metadata".into());
        }
        self.character_encoding = value.into();
        Ok(())
    }
    pub fn parse(source: &str) -> Result<Self> {
        Self::parse_with_scripting(source, true)
    }
    pub fn parse_with_scripting(source: &str, scripting_enabled: bool) -> Result<Self> {
        let mut document = Self::with_scripting(scripting_enabled);
        let mut parser = Parser::new(source)?;
        while let Some(token) = parser.next() {
            let token = token?;
            let start = if let Token::Start { name, .. } = &token {
                Some(name.clone())
            } else {
                None
            };
            document.push(token)?;
            document.configure_parser(&mut parser, start.as_deref());
        }
        document.finish()?;
        Ok(document)
    }
    fn start_body(&mut self) -> Result<()> {
        if !self.connected(3) {
            self.append(1, 3)?;
        }
        self.body_started = true;
        self.in_head = false;
        Ok(())
    }
    pub fn finish(&mut self) -> Result<()> {
        self.flush_table_text()?;
        self.finish_document()?;
        self.tree.formatting.finish();
        self.tree.declarative_templates.clear();
        Ok(())
    }
    pub fn node(&self, id: NodeId) -> Result<&Node> {
        self.nodes.get(id).ok_or_else(|| "unknown node".into())
    }
    pub(crate) fn style_epoch(&self, id: NodeId) -> u64 {
        self.style_epochs.get(&id).copied().unwrap_or(0)
    }
    fn style_changed(&mut self, id: NodeId) {
        let n = self.style_epochs.entry(id).or_default();
        *n = n.saturating_add(1);
    }
    pub fn identity(&self) -> u64 {
        self.identity
    }
    pub fn canvas_epoch(&self, id: NodeId) -> u64 {
        self.canvas_epochs.get(&id).copied().unwrap_or(0)
    }
    fn canvas_attribute_changed(&mut self, id: NodeId, name: &str) {
        if matches!(name, "width" | "height") && self.is_html(id, "canvas") {
            let n = self.canvas_epochs.entry(id).or_default();
            *n = n.saturating_add(1);
        }
    }
    pub fn notify_style_changed(&mut self) {
        // Styles do not change class membership or DOM tree order.
        self.notify_metadata_changed();
        self.fix_focus();
    }
    /// Native document metadata can change without a DOM tree mutation. URL
    /// and session-history commits must also expire semantic refs and frames.
    pub fn notify_metadata_changed(&mut self) {
        self.revision = self.revision.saturating_add(1);
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    fn changed(&mut self) {
        self.first_class_query.take();
        self.query_classes.take();
        // Every document has bounded allocations and a bounded execution life.
        // Saturating here also fails closed when checking a reference below.
        self.notify_metadata_changed();
        self.fix_focus();
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn has_new_html_iframe(&self, scanned: usize) -> bool {
        self.nodes.get(scanned..).is_some_and(|nodes| {
            nodes.iter().any(|node| {
                node.namespace == Namespace::Html
                    && matches!(&node.kind, Kind::Element(tag) if tag == "iframe")
            })
        })
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    fn charge(&mut self, bytes: usize) -> Result<()> {
        let next = self
            .charged_bytes
            .checked_add(bytes)
            .ok_or("DOM budget overflow")?;
        if next > MAX_DOM_BYTES {
            return Err("DOM allocation limit exceeded".into());
        }
        self.charged_bytes = next;
        self.changed();
        Ok(())
    }
    pub fn element(&mut self, tag: &str) -> Result<NodeId> {
        self.html_element(Cow::Borrowed(tag))
    }
    fn html_element(&mut self, tag: Cow<'_, str>) -> Result<NodeId> {
        if tag.len() > 256 {
            return Err("element name limit exceeded".into());
        }
        if !Self::valid_element_local(&tag) {
            return Err("InvalidCharacterError: invalid element name".into());
        }
        let mut local = tag.into_owned();
        local.make_ascii_lowercase();
        self.make_element(Namespace::Html, None, local)
    }
    pub fn comment(&mut self, text: &str) -> Result<NodeId> {
        self.add(Kind::Comment(text.into()))
    }
    pub fn text(&mut self, text: &str) -> Result<NodeId> {
        self.add(Kind::Text(text.into()))
    }
    fn add(&mut self, kind: Kind) -> Result<NodeId> {
        if self.nodes.len() >= MAX_NODES {
            return Err("DOM node limit exceeded".into());
        }
        self.charge(kind.data_bytes())?;
        let id = self.nodes.len();
        self.nodes.push(Node {
            owner_document: 0,
            value_dirty: false,
            kind,
            attributes: Attributes::default(),
            namespace: Namespace::None,
            prefix: None,
            parent: None,
            children: Vec::new(),
            value: None,
            selection: Selection::default(),
            form_state: FormState::default(),
            template_content: None,
            template_host: None,
            inert_script: false,
        });
        Ok(id)
    }
    pub fn tag(&self, id: NodeId) -> Result<&str> {
        match &self.node(id)?.kind {
            Kind::Element(tag) => Ok(tag),
            _ => Err("node is not an element".into()),
        }
    }
    pub fn attr(&self, id: NodeId, name: &str) -> Result<Option<&str>> {
        let node = self.node(id)?;
        let name = if node.namespace == Namespace::Html {
            name.to_ascii_lowercase()
        } else {
            name.into()
        };
        Ok(node
            .attributes
            .entries
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.value.as_str()))
    }
    pub fn set_attr(&mut self, id: NodeId, name: &str, value: &str) -> Result<()> {
        self.tag(id)?;
        if name.len() > 256 {
            return Err("attribute name limit exceeded".into());
        }
        if !Self::valid_attribute_local(name) {
            return Err("InvalidCharacterError: invalid attribute name".into());
        }
        let name = if self.nodes[id].namespace == Namespace::Html {
            name.to_ascii_lowercase()
        } else {
            name.into()
        };
        self.put_attribute(
            id,
            Attribute {
                namespace: Namespace::None,
                prefix: None,
                local: name.clone(),
                name,
                value: value.into(),
            },
            false,
        )
    }
    pub fn remove_attr(&mut self, id: NodeId, name: &str) -> Result<()> {
        self.tag(id)?;
        let name = if self.nodes[id].namespace == Namespace::Html {
            name.to_ascii_lowercase()
        } else {
            name.into()
        };
        let mut form_change = false;
        if let Some(at) = self.nodes[id]
            .attributes
            .entries
            .iter()
            .position(|a| a.name == name)
        {
            form_change = self.nodes[id].attributes.entries[at].namespace == Namespace::None;
            if form_change && matches!(name.as_str(), "id" | "form") {
                self.reserve_form_name_repairs(1, 0)?;
            }
            self.observe_attribute(id, Some(at), None);
            self.nodes[id].attributes.entries.remove(at);
        }
        self.changed();
        self.fix_selection(id);
        if form_change && name == "style" {
            self.style_changed(id);
        }
        if form_change {
            self.canvas_attribute_changed(id, &name);
            self.form_attribute_changed(id, &name, true);
            if matches!(name.as_str(), "id" | "form") {
                self.repair_form_names();
            }
        }
        Ok(())
    }
    pub fn value(&self, id: NodeId) -> Result<String> {
        Ok(String::from_utf16_lossy(&self.value_units(id)?))
    }
    pub fn set_value(&mut self, id: NodeId, value: &str) -> Result<()> {
        self.set_value_units(id, value.encode_utf16().collect())
    }
    /// Membership in the active document0, used by IO/AI policy. Web-facing
    /// Node.isConnected uses is_connected(), including inactive Document trees.
    pub fn connected(&self, mut id: NodeId) -> bool {
        for _ in 0..=MAX_DEPTH {
            if id == 0 {
                return true;
            }
            let Some(parent) = self.shadow_including_parent(id) else {
                return false;
            };
            id = parent;
        }
        false
    }
    pub fn fragment(&mut self) -> Result<NodeId> {
        self.add(Kind::Fragment)
    }
    pub fn template_content(&self, id: NodeId) -> Result<NodeId> {
        self.node(id)?
            .template_content
            .ok_or("element is not a template".into())
    }
    pub fn append(&mut self, parent: NodeId, child: NodeId) -> Result<()> {
        self.insert_before(parent, child, None)
    }
    pub fn insert_before(
        &mut self,
        parent: NodeId,
        child: NodeId,
        before: Option<NodeId>,
    ) -> Result<()> {
        self.insert_before_observed(parent, &child, before, true)
            .map(drop)
    }
    fn insert_before_observed<'a>(
        &mut self,
        parent: NodeId,
        node: &'a NodeId,
        before: Option<NodeId>,
        report_insertion: bool,
    ) -> Result<Cow<'a, [NodeId]>> {
        let child = *node;
        let children = self.ensure_insert(parent, node, before, &[])?;
        let before = if before == Some(child) {
            let siblings = &self.nodes[parent].children;
            siblings
                .iter()
                .position(|&id| id == child)
                .and_then(|index| siblings.get(index + 1))
                .copied()
        } else {
            before
        };
        let owner = self.node_document(parent)?;
        let adoption = if self.shadow_host(child).is_some() {
            self.plan_adoptions(&children, owner)?
        } else {
            self.plan_adoption(child, owner)?
        };
        // Reserve the complete fragment/batch before detaching its first child.
        self.reserve_parser_owner_repairs(
            children
                .iter()
                .filter(|&&id| self.nodes[id].parent.is_some())
                .count(),
        )?;
        self.reserve_form_name_repairs(1, 0)?;
        self.commit_adoption(adoption);
        let fragment = matches!(self.nodes[child].kind, Kind::Fragment);
        // All pre-insertion checks precede detachment, including every fragment child.
        for &node in children.iter() {
            self.detach_observed(node, !fragment);
        }
        if fragment {
            self.observe_tree_change(child, &[], &children, None, None);
        }
        let index = before
            .and_then(|id| self.nodes[parent].children.iter().position(|&n| n == id))
            .unwrap_or(self.nodes[parent].children.len());
        for &child in children.iter() {
            self.nodes[child].parent = Some(parent);
        }
        if report_insertion && self.mutation_observers.is_some() {
            let (previous, next) = self.insertion_neighbors(parent, index);
            self.observe_tree_change(parent, &children, &[], previous, next);
        }
        let siblings = &mut self.nodes[parent].children;
        if index == siblings.len() {
            siblings.extend_from_slice(&children);
        } else {
            siblings.splice(index..index, children.iter().copied());
        }
        self.changed();
        self.repair_form_names();
        self.fix_selection_ancestors(parent);
        Ok(children)
    }
    fn insertion_depth(&self, parent: NodeId, child: NodeId) -> Result<usize> {
        let mut cursor = Some(parent);
        let mut ancestors = 0;
        let simple = self.shadow_roots.is_empty() && self.template_documents.is_empty();
        while let Some(id) = cursor {
            if id == child {
                return Err("HierarchyRequestError: cyclic DOM mutation".into());
            }
            ancestors += 1;
            if ancestors > MAX_DEPTH {
                return Err("DOM depth limit exceeded".into());
            }
            cursor = if simple {
                self.nodes[id].parent
            } else {
                self.shadow_including_parent(id)
                    .or(self.nodes[id].template_host)
            };
        }
        Ok(ancestors)
    }
    fn ensure_insert<'a>(
        &self,
        parent: NodeId,
        node: &'a NodeId,
        before: Option<NodeId>,
        removed: &[NodeId],
    ) -> Result<Cow<'a, [NodeId]>> {
        let child = *node;
        self.node(parent)?;
        self.node(child)?;
        if !matches!(
            self.nodes[parent].kind,
            Kind::Document | Kind::Fragment | Kind::Element(_)
        ) {
            return Err("HierarchyRequestError: invalid insertion parent".into());
        }
        let ancestors = self.insertion_depth(parent, child)?;
        if let Some(anchor) = before
            && self.node(anchor)?.parent != Some(parent)
        {
            return Err("NotFoundError: reference is not a child".into());
        }
        if matches!(self.nodes[child].kind, Kind::Document) {
            return Err("HierarchyRequestError: invalid insertion node".into());
        }
        let children = if matches!(self.nodes[child].kind, Kind::Fragment) {
            // Detaching a fragment's children mutates its list.
            Cow::Owned(self.nodes[child].children.clone())
        } else {
            Cow::Borrowed(std::slice::from_ref(node))
        };
        if children
            .iter()
            .any(|&n| matches!(self.nodes[n].kind, Kind::Doctype(_)))
            && !matches!(self.nodes[parent].kind, Kind::Document)
        {
            return Err("HierarchyRequestError: doctype requires a document parent".into());
        }
        if matches!(self.nodes[parent].kind, Kind::Document) {
            let old = &self.nodes[parent].children;
            let existing = |doctype| {
                old.iter()
                    .filter(|&&n| {
                        let matching = if doctype {
                            matches!(self.nodes[n].kind, Kind::Doctype(_))
                        } else {
                            matches!(self.nodes[n].kind, Kind::Element(_))
                        };
                        matching && !removed.contains(&n)
                    })
                    .count()
            };
            let elements = children
                .iter()
                .filter(|&&n| matches!(self.nodes[n].kind, Kind::Element(_)))
                .count();
            let doctypes = children
                .iter()
                .filter(|&&n| matches!(self.nodes[n].kind, Kind::Doctype(_)))
                .count();
            if elements + existing(false) > 1
                || doctypes + existing(true) > 1
                || children
                    .iter()
                    .any(|&n| matches!(self.nodes[n].kind, Kind::Text(_)))
            {
                return Err("HierarchyRequestError: invalid document children".into());
            }
            let anchor = before.and_then(|n| old.iter().position(|&v| v == n));
            if elements != 0
                && anchor.is_some_and(|at| {
                    old[at..].iter().any(|&n| {
                        matches!(self.nodes[n].kind, Kind::Doctype(_))
                            && (Some(n) != before || !removed.contains(&n))
                    })
                })
            {
                return Err("HierarchyRequestError: element before doctype".into());
            }
            if doctypes != 0
                && (anchor.is_some_and(|at| {
                    old[..at]
                        .iter()
                        .any(|&n| matches!(self.nodes[n].kind, Kind::Element(_)))
                }) || (anchor.is_none() && existing(false) != 0))
            {
                return Err("HierarchyRequestError: doctype after element".into());
            }
        }

        for &child in children.iter() {
            // The ancestor walk checked depth zero. Only descendants,
            // including template and shadow trees, need a walk of their own.
            let root = &self.nodes[child];
            if root.children.is_empty()
                && root.template_content.is_none()
                && self.shadow_root(child).is_none()
            {
                continue;
            }
            let mut pending = vec![(child, 0usize)];
            while let Some((id, depth)) = pending.pop() {
                if ancestors + depth > MAX_DEPTH {
                    return Err("DOM depth limit exceeded".into());
                }
                pending.extend(self.nodes[id].children.iter().map(|&id| (id, depth + 1)));
                if let Some(content) = self.nodes[id].template_content.or(self.shadow_root(id)) {
                    pending.push((content, depth + 1));
                }
            }
        }
        Ok(children)
    }
    pub fn remove(&mut self, id: NodeId) -> Result<()> {
        self.remove_observed(id, true)
    }
    fn remove_observed(&mut self, id: NodeId, report_removal: bool) -> Result<()> {
        let parent = self.node(id)?.parent;
        if parent.is_some() {
            self.reserve_parser_owner_repair()?;
        }
        self.detach_observed(id, report_removal);
        Ok(())
    }
    fn detach_reserved(&mut self, id: NodeId) {
        self.detach_observed(id, true);
    }
    fn insertion_neighbors(
        &self,
        parent: NodeId,
        index: usize,
    ) -> (Option<NodeId>, Option<NodeId>) {
        let siblings = &self.nodes[parent].children;
        (
            index.checked_sub(1).map(|previous| siblings[previous]),
            siblings.get(index).copied(),
        )
    }
    fn detach_observed(&mut self, id: NodeId, report_removal: bool) {
        let parent = self.nodes[id].parent;
        if let Some(parent) = parent {
            if self.mutation_observers.is_some() {
                self.retain_subtree_observers(parent, id);
                if report_removal
                    && let Some(index) = self.nodes[parent]
                        .children
                        .iter()
                        .position(|&node| node == id)
                {
                    let previous = index
                        .checked_sub(1)
                        .map(|at| self.nodes[parent].children[at]);
                    let next = self.nodes[parent].children.get(index + 1).copied();
                    self.observe_tree_change(parent, &[], &[id], previous, next);
                }
            }
            self.nodes[parent].children.retain(|&child| child != id);
        }
        self.nodes[id].parent = None;
        self.changed();
        if parent.is_some() {
            self.repair_parser_owners();
        }
        if let Some(parent) = parent {
            self.fix_selection_ancestors(parent);
        }
    }
    pub fn text_content(&self, id: NodeId) -> Result<String> {
        match &self.node(id)?.kind {
            Kind::Comment(text) => return Ok(text.clone()),
            Kind::ProcessingInstruction(data) => return Ok(data.1.clone()),
            _ => {}
        }
        let mut output = String::new();
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            let node = &self.nodes[id];
            match &node.kind {
                Kind::Text(text) => output.push_str(text),
                Kind::Comment(_) | Kind::ProcessingInstruction(_) => {}
                _ => stack.extend(node.children.iter().rev()),
            }
        }
        Ok(output)
    }
    pub fn set_text(&mut self, id: NodeId, value: &str) -> Result<()> {
        self.node(id)?;
        if matches!(self.nodes[id].kind, Kind::Document | Kind::Doctype(_)) {
            return Ok(());
        }
        if matches!(self.nodes[id].kind, Kind::ProcessingInstruction(_)) {
            self.charge(value.len())?;
            self.observe_character_data(id);
            let Kind::ProcessingInstruction(data) = &mut self.nodes[id].kind else {
                unreachable!()
            };
            data.1 = value.into();
            return Ok(());
        }
        if matches!(self.nodes[id].kind, Kind::Text(_) | Kind::Comment(_)) {
            self.charge(value.len())?;
            self.observe_character_data(id);
            self.nodes[id].kind = if matches!(self.nodes[id].kind, Kind::Comment(_)) {
                Kind::Comment(value.into())
            } else {
                Kind::Text(value.into())
            };
            self.fix_selection_ancestors(id);
            return Ok(());
        }
        self.reserve_parser_owner_repair()?;
        // Allocate before clearing so a budget failure preserves the old tree.
        let child = if value.is_empty() {
            None
        } else {
            Some(self.text(value)?)
        };
        if child.is_some() || !self.nodes[id].children.is_empty() {
            self.reserve_form_name_repairs(1, 0)?;
        }
        if let Some(child) = child {
            self.ensure_insert(id, &child, None, &self.nodes[id].children)?;
            let plan = self.plan_adoption(child, self.node_document(id)?)?;
            self.commit_adoption(plan);
        }
        let old_children = std::mem::take(&mut self.nodes[id].children);
        for &old in &old_children {
            self.retain_subtree_observers(id, old);
            self.nodes[old].parent = None;
        }
        self.changed();
        self.repair_parser_owners();
        self.fix_selection_ancestors(id);
        if let Some(child) = child {
            self.nodes[child].parent = Some(id);
            self.nodes[id].children.push(child);
            self.changed();
        }
        self.repair_form_names();
        self.observe_tree_change(id, child.as_slice(), &old_children, None, None);
        self.fix_selection_ancestors(id);
        Ok(())
    }
    fn append_text_token(&mut self, parent: NodeId, text: &str) -> Result<()> {
        if let Some(&id) = self.nodes[parent].children.last()
            && matches!(self.nodes[id].kind, Kind::Text(_))
        {
            self.charge(text.len())?;
            self.observe_character_data(id);
            if let Kind::Text(value) = &mut self.nodes[id].kind {
                value.push_str(text);
            }
            return Ok(());
        }
        let node = self.text(text)?;
        self.append(parent, node)
    }
    pub fn find_id(&self, value: &str) -> Option<NodeId> {
        self.find_id_in(0, value)
    }
    /// First matching null-namespace ID in the subtree, excluding the root.
    pub fn find_id_in(&self, root: NodeId, value: &str) -> Option<NodeId> {
        self.descendant_ids(root).find(|&id| {
            self.nodes[id]
                .attributes
                .entries
                .iter()
                .find(|attr| attr.namespace == Namespace::None && attr.local == "id")
                .is_some_and(|attr| attr.value == value)
        })
    }
    /// Descendants in DOM tree order, excluding the root and shadow trees.
    /// An unknown root yields an empty iterator, just like `descendants`.
    pub fn descendant_ids(&self, root: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        // Borrow unvisited sibling runs. An early match need not copy the
        // remaining children of a wide node. Only branching adds stack entries.
        let mut siblings = self
            .nodes
            .get(root)
            .map_or(&[][..], |node| node.children.as_slice());
        let mut pending = Vec::new();
        std::iter::from_fn(move || {
            if siblings.is_empty() {
                siblings = pending.pop()?;
            }
            let (&id, rest) = siblings.split_first()?;
            let children = self.nodes[id].children.as_slice();
            if children.is_empty() {
                siblings = rest;
            } else {
                if !rest.is_empty() {
                    pending.push(rest);
                }
                siblings = children;
            }
            Some(id)
        })
    }

    pub fn descendants(&self, root: NodeId) -> Vec<NodeId> {
        self.descendant_ids(root).collect()
    }
    pub fn query(&self, root: NodeId, selector: &str) -> Result<Vec<NodeId>> {
        self.node(root)?;
        selector::query(self, root, selector)
    }
    pub fn query_first(&self, root: NodeId, selector: &str) -> Result<Option<NodeId>> {
        self.node(root)?;
        selector::query_first(self, root, selector)
    }
    pub fn matches_selector(&self, element: NodeId, selector: &str) -> Result<bool> {
        selector::matches(self, element, selector)
    }
    pub fn closest(&self, element: NodeId, selector: &str) -> Result<Option<NodeId>> {
        selector::closest(self, element, selector)
    }
    pub fn base_attribute(&self, root: NodeId, name: &str) -> Result<Option<&str>> {
        use std::sync::atomic::Ordering::Relaxed;
        let children = &self.node(root)?.children;
        // Resource resolution is frequent during parsing. Check only new
        // arena entries while the document contains no HTML base element.
        // Once one exists, always respect live tree order and attributes.
        let start = self.base_free_prefix.load(Relaxed);
        let first = (start..self.nodes.len()).find(|&id| self.is_html(id, "base"));
        if start != self.nodes.len() {
            self.base_free_prefix
                .store(first.unwrap_or(self.nodes.len()), Relaxed);
        }
        if first.is_none() {
            return Ok(None);
        }
        let mut pending: Vec<_> = children.iter().rev().copied().collect();
        while let Some(id) = pending.pop() {
            if self.is_html(id, "base")
                && let Some(value) = self.attr_ns(id, "", name)?
            {
                return Ok(Some(value));
            }
            pending.extend(self.nodes[id].children.iter().rev());
        }
        Ok(None)
    }
    pub fn title(&self) -> String {
        self.title_for(0)
    }
    pub fn title_for(&self, document: NodeId) -> String {
        self.descendant_ids(document)
            .find(|&id| self.is_html(id, "title"))
            .and_then(|id| self.text_content(id).ok())
            .unwrap_or_default()
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }
    pub fn set_title(&mut self, value: &str) -> Result<()> {
        self.set_title_for(0, value)
    }
    pub fn set_title_for(&mut self, document: NodeId, value: &str) -> Result<()> {
        self.document_metadata(document)?;
        let id = if let Some(id) = self
            .descendant_ids(document)
            .find(|&id| self.is_html(id, "title"))
        {
            id
        } else {
            let Some(head) = self
                .descendant_ids(document)
                .find(|&id| self.is_html(id, "head"))
            else {
                return Ok(());
            };
            let id = self.element("title")?;
            self.append(head, id)?;
            id
        };
        self.set_text(id, value)
    }
    /// Apply a parser token; return the completed script node for host execution.
    fn push_body(&mut self, token: Token) -> Result<Option<NodeId>> {
        match token {
            Token::Start {
                name,
                attrs,
                void,
                self_closing,
            } => {
                if name == "form" && !self.tree.forms.accepts(self.parser_in_template()) {
                    return Ok(None);
                }
                // Document-only tokens cannot change the live root or escape
                // an inert template's parser stack.
                if self.parser_in_template() && matches!(name.as_str(), "html" | "head" | "body") {
                    return Ok(None);
                }
                // Common optional-end-tag recovery; full insertion modes remain pending.
                if name == "li" && self.tag(*self.stack.last().unwrap())? == "li" {
                    self.stack.pop();
                }
                if name == "p" && self.tag(*self.stack.last().unwrap())? == "p" {
                    self.stack.pop();
                }
                let foreign_ns = match name.as_str() {
                    "svg" => Some(Namespace::Svg),
                    "math" => Some(Namespace::MathMl),
                    _ => None,
                };
                let is_form = name == "form";
                let id = if let Some(ns) = foreign_ns.clone() {
                    self.foreign_element(ns, &name, &attrs)?
                } else {
                    let id = self.html_element(Cow::Owned(name))?;
                    self.parser_attributes(id, attrs)?;
                    id
                };
                self.insert_parser_node(id)?;
                self.parser_associate(id);
                if is_form {
                    self.tree.forms.opened(id, self.parser_in_template());
                }
                if if foreign_ns.is_some() {
                    !self_closing
                } else {
                    !void
                } {
                    if self.stack.len() >= MAX_DEPTH - 2 {
                        return Err("parser depth limit exceeded".into());
                    }
                    self.stack.push(id);
                }
            }
            Token::End(name) => {
                if name == "head" && (self.parser_in_template() || self.body_started) {
                    return Ok(None);
                }
                if name == "head" {
                    self.in_head = false;
                    self.stack = vec![3];
                    return Ok(None);
                }
                if matches!(name.as_str(), "body" | "html") {
                    return Ok(None);
                }
                if !self.parser_scope(&name) {
                    return Ok(None);
                }
                if let Some(index) = self.stack.iter().rposition(|&id| self.is_html(id, &name)) {
                    let id = self.stack[index];
                    self.stack.truncate(index.max(1));
                    if name == "script"
                        && !self.stack.iter().any(|&id| self.is_html(id, "template"))
                    {
                        return Ok(Some(id));
                    }
                }
            }
            Token::Text(text) => {
                if text.is_empty()
                    || (!self.body_started
                        && !self.in_head
                        && self.stack.len() == 1
                        && text.chars().all(crate::html_lex::space))
                {
                    return Ok(None);
                }
                if !self.body_started && !self.in_head && self.stack.len() == 1 {
                    self.start_body()?;
                    self.stack[0] = 3;
                }
                self.insert_parser_text(text)?;
            }
            Token::ProcessingInstruction(target, data) => {
                let id = self.processing_instruction(&target, &data)?;
                let parent = *self.stack.last().unwrap();
                let parent = self.parser_content(parent);
                self.append(parent, id)?;
            }
            Token::Comment(text) => {
                let parent = *self.stack.last().unwrap();
                let parent = self.parser_content(parent);
                let id = self.add(Kind::Comment(text))?;
                self.append(parent, id)?;
            }
            Token::Doctype(_) => {}
        }
        Ok(None)
    }
}
