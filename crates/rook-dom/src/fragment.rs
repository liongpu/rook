//! Detached, bounded fragment staging. The live document changes only on commit.
use crate::{
    Document, Kind, MAX_DEPTH, MAX_DOM_BYTES, MAX_NODES, Node, NodeId, Parser, Result, Token,
};
use crate::{
    Namespace,
    foreign::{self, Context},
};
use std::collections::BTreeMap;
impl Document {
    pub fn inner_html(&self, id: NodeId) -> Result<String> {
        if self.shadow_host(id).is_none() {
            self.tag(id)?;
        }
        self.serialize_html(self.node(id)?.template_content.unwrap_or(id), false)
    }
    pub fn outer_html(&self, id: NodeId) -> Result<String> {
        self.tag(id)?;
        self.serialize_html(id, true)
    }
    pub fn set_inner_html(&mut self, id: NodeId, source: &str) -> Result<()> {
        let context = Context::node(self.node(self.shadow_host(id).unwrap_or(id))?);
        let parent = self.nodes[id].template_content.unwrap_or(id);
        let parsed = parse(
            context,
            source,
            self.ancestor_form(id, true).is_some(),
            self.mode,
            self.scripting_enabled,
        )?;
        self.commit_fragment(parent, None, true, parsed)?;
        Ok(())
    }
    pub fn insert_adjacent_html(&mut self, id: NodeId, position: &str, source: &str) -> Result<()> {
        self.tag(id)?;
        let (parent, before) = self.adjacent_location(id, position)?;
        let mut context = self.fragment_context(parent);
        if context.namespace == Namespace::Html && context.local == "html" {
            context.local = "body".into();
        }
        let parsed = parse(
            context,
            source,
            self.ancestor_form(parent, true).is_some(),
            self.mode,
            self.scripting_enabled,
        )?;
        self.commit_fragment(parent, before, false, parsed)?;
        Ok(())
    }
    pub fn set_outer_html(&mut self, id: NodeId, source: &str) -> Result<()> {
        self.tag(id)?;
        let Some(parent) = self.nodes[id].parent else {
            return Ok(());
        };
        if matches!(self.nodes[parent].kind, Kind::Document) {
            return Err("NoModificationAllowedError: document root cannot be replaced".into());
        }
        let parsed = parse(
            self.fragment_context(parent),
            source,
            self.ancestor_form(parent, true).is_some(),
            self.mode,
            self.scripting_enabled,
        )?;
        self.commit_fragment(parent, Some(id), false, parsed)?;
        self.remove(id)
    }
    fn fragment_context(&self, id: NodeId) -> Context {
        if matches!(self.nodes[id].kind, Kind::Element(_)) {
            Context::node(&self.nodes[id])
        } else {
            Context::html("body")
        }
    }
    fn adjacent_location(&self, id: NodeId, position: &str) -> Result<(NodeId, Option<NodeId>)> {
        match position.to_ascii_lowercase().as_str() {
            "beforebegin" | "afterend" => {
                let parent = self.nodes[id]
                    .parent
                    .ok_or("NoModificationAllowedError: detached target has no sibling location")?;
                if matches!(self.nodes[parent].kind, Kind::Document) {
                    return Err(
                        "NoModificationAllowedError: cannot insert beside document root".into(),
                    );
                }
                let before = if position.eq_ignore_ascii_case("beforebegin") {
                    Some(id)
                } else {
                    let children = &self.nodes[parent].children;
                    children
                        .iter()
                        .position(|&n| n == id)
                        .and_then(|at| children.get(at + 1))
                        .copied()
                };
                Ok((parent, before))
            }
            "afterbegin" => Ok((id, self.nodes[id].children.first().copied())),
            "beforeend" => Ok((id, None)),
            _ => Err("SyntaxError: invalid adjacent HTML position".into()),
        }
    }
    fn commit_fragment(
        &mut self,
        parent: NodeId,
        before: Option<NodeId>,
        replace: bool,
        mut parsed: Document,
    ) -> Result<Vec<NodeId>> {
        let owner = self.node_document(parent)?;
        let staged_template = parsed.template_documents.get(&0).copied();
        let count = parsed.nodes.len() - 1 - usize::from(staged_template.is_some());
        let new_template = staged_template.is_some() && self.needs_template_document(owner);
        if self
            .nodes
            .len()
            .saturating_add(count + usize::from(new_template))
            > MAX_NODES
        {
            return Err("DOM node limit exceeded".into());
        }
        let bytes = self
            .charged_bytes
            .checked_add(parsed.charged_bytes)
            .and_then(|n| {
                n.checked_add(if new_template {
                    crate::DocumentMetadata::inert().bytes()
                } else {
                    0
                })
            })
            .ok_or("DOM budget overflow")?;
        if bytes > MAX_DOM_BYTES {
            return Err("DOM allocation limit exceeded".into());
        }
        let mut ancestors = 0;
        let mut cursor = Some(parent);
        while let Some(id) = cursor {
            ancestors += 1;
            if ancestors > MAX_DEPTH {
                return Err("DOM depth limit exceeded".into());
            }
            cursor = self
                .shadow_including_parent(id)
                .or(self.nodes[id].template_host);
        }
        let roots = parsed.nodes[0].children.clone();
        let mut pending = roots.iter().map(|&id| (id, 0)).collect::<Vec<_>>();
        while let Some((id, depth)) = pending.pop() {
            if ancestors + depth > MAX_DEPTH {
                return Err("DOM depth limit exceeded".into());
            }
            pending.extend(parsed.nodes[id].children.iter().map(|&id| (id, depth + 1)));
            if let Some(content) = parsed.nodes[id].template_content {
                pending.push((content, depth + 1));
            }
        }
        self.reserve_parser_owner_repair()?;
        self.reserve_form_name_growth(count + usize::from(new_template))?;
        let template_owner = if staged_template.is_some() {
            Some(self.template_document(owner)?)
        } else {
            None
        };
        let base = self.nodes.len();
        let mut ids = vec![0; parsed.nodes.len()];
        ids[0] = parent;
        let mut offset = 0;
        for (id, slot) in ids.iter_mut().enumerate().skip(1) {
            if Some(id) == staged_template {
                *slot = template_owner.unwrap();
            } else {
                *slot = base + offset;
                offset += 1;
            }
        }
        let remap = |id: NodeId| ids[id];
        let children = roots.iter().map(|&id| remap(id)).collect::<Vec<_>>();
        for (source, node) in parsed.nodes.drain(1..).enumerate() {
            if Some(source + 1) == staged_template {
                continue;
            }
            self.nodes.push(Node {
                owner_document: if Some(node.owner_document) == staged_template {
                    template_owner.unwrap()
                } else {
                    owner
                },
                parent: node
                    .parent
                    .map(|id| if id == 0 { parent } else { remap(id) }),
                children: node.children.into_iter().map(remap).collect(),
                template_content: node.template_content.map(remap),
                template_host: node.template_host.map(remap),
                ..node
            });
        }
        let old_children = if replace {
            let old_children = std::mem::take(&mut self.nodes[parent].children);
            for &old in &old_children {
                self.retain_subtree_observers(parent, old);
                self.nodes[old].parent = None;
            }
            self.fix_selection_ancestors(parent);
            old_children
        } else {
            Vec::new()
        };
        let index = before
            .and_then(|anchor| {
                self.nodes[parent]
                    .children
                    .iter()
                    .position(|&id| id == anchor)
            })
            .unwrap_or(self.nodes[parent].children.len());
        if self.mutation_observers.is_some() {
            let (previous, next) = self.insertion_neighbors(parent, index);
            self.observe_tree_change(parent, &children, &old_children, previous, next);
        }
        self.nodes[parent]
            .children
            .splice(index..index, children.iter().copied());
        self.charged_bytes = bytes;
        self.changed();
        self.repair_parser_owners();
        self.fix_selection_ancestors(parent);
        Ok(children)
    }
    pub fn parser_in_template(&self) -> bool {
        self.stack.iter().any(|&id| self.is_html(id, "template"))
    }
}
fn staging() -> Document {
    Document {
        identity: crate::document_identity(),
        query_classes: Default::default(),
        documents: std::collections::BTreeMap::new(),
        template_documents: std::collections::BTreeMap::new(),
        owner_work: 0,
        shadow_roots: std::collections::BTreeMap::new(),
        shadow_hosts: std::collections::BTreeMap::new(),
        mode: crate::Mode::NoQuirks,
        prolog: crate::document_tree::Phase::Body,
        style_epochs: std::collections::BTreeMap::new(),
        canvas_epochs: std::collections::BTreeMap::new(),
        nodes: vec![Node {
            owner_document: 0,
            value_dirty: false,
            kind: Kind::Fragment,
            attributes: crate::Attributes::default(),
            namespace: crate::Namespace::None,
            prefix: None,
            parent: None,
            children: Vec::new(),
            value: None,
            selection: crate::Selection::default(),
            form_state: crate::FormState::default(),
            template_content: None,
            template_host: None,
            inert_script: false,
        }],
        revision: 0,
        base_free_prefix: Default::default(),
        mutation_observers: None,
        charged_bytes: 0,
        stack: vec![0],
        tree: crate::tree::Tree::default(),
        parser_owners: crate::parser_forms::Owners::default(),
        form_names: crate::form_names::Names::default(),
        parser_borrowed_head: false,
        frameset_ok: false,
        scripting_enabled: true,
        character_encoding: "UTF-8".into(),
        in_head: false,
        body_started: false,
        focused: None,
        focused_value: None,
        user_edited: false,
        warnings: Vec::new(),
    }
}
fn parse(
    context: Context,
    source: &str,
    form_context: bool,
    mode: crate::Mode,
    scripting_enabled: bool,
) -> Result<Document> {
    let mut doc = staging();
    doc.mode = mode;
    doc.scripting_enabled = scripting_enabled;
    if context.namespace == Namespace::Html
        && (context.local != "noscript" || scripting_enabled)
        && matches!(
            context.local.as_str(),
            "title"
                | "textarea"
                | "script"
                | "style"
                | "xmp"
                | "iframe"
                | "noembed"
                | "noframes"
                | "noscript"
                | "plaintext"
        )
    {
        // There is no appropriate end tag in the fragment context. Raw markup
        // remains text; only RCDATA decodes character references.
        if source.len() > crate::MAX_HTML_BYTES {
            return Err("HTML byte limit exceeded".into());
        }
        let source = source
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\0', "\u{fffd}");
        let text = if matches!(context.local.as_str(), "title" | "textarea") {
            crate::html::decode(&source)
        } else {
            source
        };
        if !text.is_empty() {
            let id = doc.text(&text)?;
            doc.append(0, id)?;
        }
        return Ok(doc);
    }
    let mut builder = Builder {
        doc,
        context,
        stack: vec![0],
        html_head: None,
        html_body: None,
        html_in_body: false,
        formatting: crate::formatting::Formatting::default(),
        forms: crate::parser_forms::Forms {
            context: form_context,
            ..Default::default()
        },
    };
    if builder.context.namespace == Namespace::Html && builder.context.local == "html" {
        let head = builder.doc.element("head")?;
        let body = builder.doc.element("body")?;
        builder.doc.append(0, head)?;
        builder.doc.append(0, body)?;
        builder.html_head = Some(head);
        builder.html_body = Some(body);
        builder.stack.push(head);
    }
    let mut parser = Parser::fragment(source)?;
    parser.configure_context(builder.current().namespace != Namespace::Html, true);
    while let Some(token) = parser.next() {
        let token = token?;
        let start = if let Token::Start { name, .. } = &token {
            Some(name.clone())
        } else {
            None
        };
        builder.push(token)?;
        let current = builder.current();
        if start.as_deref().is_some_and(|name| {
            matches!(name, "pre" | "listing" | "textarea")
                && current.namespace == Namespace::Html
                && current.local == name
        }) {
            parser.ignore_next_lf();
        }
        parser.configure_context(
            current.namespace != Namespace::Html,
            start.as_ref().is_none_or(|name| {
                current.namespace == Namespace::Html
                    && (name != "noscript" || scripting_enabled)
                    && current.local == *name
            }),
        );
    }
    Ok(builder.doc)
}
struct Builder {
    doc: Document,
    context: Context,
    stack: Vec<NodeId>,
    html_head: Option<NodeId>,
    html_body: Option<NodeId>,
    html_in_body: bool,
    formatting: crate::formatting::Formatting,
    forms: crate::parser_forms::Forms,
}
impl Builder {
    fn template(&self) -> bool {
        (self.context.namespace == Namespace::Html && self.context.local == "template")
            || self
                .stack
                .iter()
                .any(|&id| self.doc.is_html(id, "template"))
    }
    fn current(&self) -> Context {
        let id = *self.stack.last().unwrap();
        if id == 0 {
            self.context.clone()
        } else {
            Context::node(&self.doc.nodes[id])
        }
    }
    fn tag(&self) -> &str {
        let id = *self.stack.last().unwrap();
        if id == 0 {
            if self.context.namespace == Namespace::Html {
                &self.context.local
            } else {
                "#foreign"
            }
        } else if self.doc.nodes[id].namespace == Namespace::Html {
            self.doc.tag(id).unwrap_or("")
        } else {
            "#foreign"
        }
    }
    fn target(&self) -> NodeId {
        let id = *self.stack.last().unwrap();
        self.doc.nodes[id].template_content.unwrap_or(id)
    }
    fn pop(&mut self, name: &str) {
        if let Some(at) = self
            .stack
            .iter()
            .rposition(|&id| id != 0 && self.doc.is_html(id, name))
        {
            self.stack.truncate(at.max(1));
            if matches!(name, "td" | "th" | "caption" | "template") {
                self.formatting.clear();
            }
        }
    }
    fn pop_scoped(&mut self, name: &str, stops: &[&str]) {
        for at in (1..self.stack.len()).rev() {
            let tag = self.doc.tag(self.stack[at]).unwrap_or("");
            if tag == name {
                self.stack.truncate(at);
                if matches!(name, "td" | "th" | "caption") {
                    self.formatting.clear();
                }
                return;
            }
            if stops.contains(&tag) {
                return;
            }
        }
    }
    fn table_context(&self) -> bool {
        matches!(self.tag(), "table" | "tbody" | "thead" | "tfoot" | "tr")
    }
    fn foster_location(&self) -> (NodeId, Option<NodeId>) {
        if let Some(&table) = self
            .stack
            .iter()
            .rev()
            .find(|&&id| self.doc.tag(id).ok() == Some("table"))
            && let Some(parent) = self.doc.nodes[table].parent
        {
            return (parent, Some(table));
        }
        (0, None)
    }
    fn table_row_context(&mut self) {
        while self.stack.len() > 1
            && !matches!(
                self.tag(),
                "table" | "tbody" | "thead" | "tfoot" | "template"
            )
        {
            self.stack.pop();
        }
    }
    fn create(
        &mut self,
        name: &str,
        attrs: BTreeMap<String, String>,
        order: Vec<String>,
        void: bool,
    ) -> Result<()> {
        let ns = match name {
            "svg" => Namespace::Svg,
            "math" => Namespace::MathMl,
            _ => Namespace::Html,
        };
        let void = if ns == Namespace::Html { void } else { false };
        self.create_in(ns, name, attrs, order, void)
    }
    fn create_in(
        &mut self,
        ns: Namespace,
        name: &str,
        attrs: BTreeMap<String, String>,
        order: Vec<String>,
        void: bool,
    ) -> Result<()> {
        let html = ns == Namespace::Html;
        let node = if html {
            let id = self.doc.element(name)?;
            for key in &order {
                self.doc.parser_attribute(id, key, &attrs[key])?;
            }
            id
        } else {
            self.doc.foreign_element(ns, name, &attrs, &order)?
        };
        self.doc.nodes[node].inert_script = name == "script";
        if self.table_context()
            && !matches!(
                name,
                "tbody"
                    | "thead"
                    | "tfoot"
                    | "caption"
                    | "colgroup"
                    | "tr"
                    | "td"
                    | "th"
                    | "script"
                    | "style"
                    | "template"
                    | "form"
            )
        {
            let (parent, before) = self.foster_location();
            self.doc.insert_before(parent, node, before)?;
        } else {
            self.doc.append(self.target(), node)?;
        }
        if html && name == "form" {
            self.forms.opened(node, self.template());
        }
        if !void {
            if self.stack.len() >= MAX_DEPTH {
                return Err("fragment depth limit exceeded".into());
            }
            self.stack.push(node);
        }
        if html && crate::formatting::formatting(name) {
            self.formatting.record(&self.doc, node)?;
        }
        if html
            && matches!(
                name,
                "template" | "td" | "th" | "caption" | "applet" | "marquee" | "object"
            )
        {
            self.formatting.marker()?;
        }
        Ok(())
    }
    fn ensure(&mut self, name: &str) -> Result<()> {
        self.create(name, BTreeMap::new(), Vec::new(), false)
    }
    fn foreign(&mut self, token: &Token) -> Result<bool> {
        let context = self.current();
        if !context.foreign(token) {
            return Ok(false);
        }
        if foreign::breakout(token) {
            while self.stack.len() > 1 && !self.current().breakout() {
                self.stack.pop();
            }
            return Ok(false);
        }
        match token {
            Token::Start {
                name,
                attrs,
                order,
                self_closing,
                ..
            } => self.create_in(
                context.namespace,
                name,
                attrs.clone(),
                order.clone(),
                *self_closing,
            )?,
            Token::End(name) => {
                for at in (1..self.stack.len()).rev() {
                    let id = self.stack[at];
                    if self
                        .doc
                        .tag(id)
                        .is_ok_and(|tag| tag.eq_ignore_ascii_case(name))
                    {
                        self.stack.truncate(at);
                        return Ok(true);
                    }
                    if self.doc.nodes[id].namespace == Namespace::Html {
                        return Ok(false);
                    }
                }
            }
            Token::Text(text) => self
                .doc
                .append_text_token(self.target(), &text.replace('\0', "\u{fffd}"))?,
            Token::ProcessingInstruction(t, d) => {
                let n = self.doc.processing_instruction(t, d)?;
                self.doc.append(self.target(), n)?;
            }
            Token::Comment(text) => {
                let id = self.doc.comment(text)?;
                self.doc.append(self.target(), id)?;
            }
            Token::Doctype(_) => {}
        }
        Ok(true)
    }
    // Fragment parsing with a frameset context retains the fake HTML root.
    // Its end tag cannot close that root. These are inert DOM nodes, not frames.
    fn frameset_token(&mut self, token: &Token) -> Result<bool> {
        if self.context.namespace != Namespace::Html
            || self.context.local != "frameset"
            || self.tag() == "noframes"
        {
            return Ok(false);
        }
        match token {
            Token::Start {
                name,
                attrs,
                order,
                void,
                ..
            } if matches!(name.as_str(), "frameset" | "frame" | "noframes") => {
                self.create(name, attrs.clone(), order.clone(), *void)?
            }
            Token::End(name) if name == "frameset" && self.stack.len() > 1 => {
                self.stack.pop();
            }
            Token::Comment(data) => {
                let id = self.doc.comment(data)?;
                self.doc.append(self.target(), id)?;
            }
            Token::ProcessingInstruction(target, data) => {
                let id = self.doc.processing_instruction(target, data)?;
                self.doc.append(self.target(), id)?;
            }
            Token::Text(text) => {
                let text = text
                    .chars()
                    .filter(|&c| crate::html_lex::space(c))
                    .collect::<String>();
                self.doc.append_text_token(self.target(), &text)?;
            }
            _ => {}
        }
        Ok(true)
    }
    fn push(&mut self, token: Token) -> Result<()> {
        if self.frameset_token(&token)? {
            return Ok(());
        }
        if self.foreign(&token)? {
            return Ok(());
        }
        let token = match token {
            Token::Text(text) if text.contains('\0') => {
                let text = text.replace('\0', "");
                if text.is_empty() {
                    return Ok(());
                }
                Token::Text(text)
            }
            other => other,
        };
        let mut token = token;
        if let Token::Start { name, void, .. } = &mut token
            && name == "image"
        {
            *name = "img".into();
            *void = true;
        }
        if matches!(&token,Token::End(n) if n=="br") {
            token = Token::Start {
                name: "br".into(),
                attrs: Default::default(),
                order: vec![],
                void: true,
                self_closing: false,
            };
        }
        if self.context.namespace == Namespace::Html
            && self.context.local == "html"
            && !self.html_in_body
        {
            let head_token = matches!(&token,Token::Start {name,..} if matches!(name.as_str(),"html"|"head"|"base"|"basefont"|"bgsound"|"link"|"meta"|"title"|"noscript"|"noframes"|"style"|"script"|"template"))
                || matches!(&token,Token::Text(text) if html_whitespace(text))
                || matches!(
                    &token,
                    Token::Comment(_) | Token::ProcessingInstruction(_, _) | Token::Doctype(_)
                );
            if self.stack.last() == self.html_head.as_ref() && !head_token {
                self.stack = vec![0, self.html_body.unwrap()];
                self.html_in_body = true;
            }
        }
        match token {
            Token::Start {
                name,
                attrs,
                order,
                void,
                self_closing,
            } => {
                if matches!(
                    name.as_str(),
                    "html" | "head" | "body" | "frame" | "frameset"
                ) {
                    return Ok(());
                }
                if name == "form" && !self.forms.accepts(self.template()) {
                    return Ok(());
                }
                let table_form = name == "form" && self.table_context();
                // Current HTML permits ordinary select descendants. Option and
                // optgroup starts still close the corresponding open siblings.
                let select = (self.context.namespace == Namespace::Html
                    && self.context.local == "select")
                    || self
                        .stack
                        .iter()
                        .any(|&id| self.doc.tag(id).ok() == Some("select"));
                if select {
                    if name == "option" {
                        if self.tag() == "option" {
                            self.stack.pop();
                        }
                    } else if name == "optgroup" {
                        if self.tag() == "option" {
                            self.stack.pop();
                        }
                        if self.tag() == "optgroup" {
                            self.stack.pop();
                        }
                    } else if matches!(name.as_str(), "select" | "input" | "textarea")
                        && (self.context.namespace == Namespace::Html
                            && self.context.local == "select")
                    {
                        return Ok(());
                    }
                }
                let foster = self.table_context();
                if self.formatting.before(
                    &mut self.doc,
                    &mut self.stack,
                    crate::formatting::Input::Start(&name),
                    foster,
                )? {
                    return Ok(());
                }
                if matches!(
                    name.as_str(),
                    "caption"
                        | "col"
                        | "colgroup"
                        | "tbody"
                        | "thead"
                        | "tfoot"
                        | "tr"
                        | "td"
                        | "th"
                ) {
                    self.pop_scoped("caption", &["table", "template"]);
                }
                if matches!(name.as_str(), "td" | "th") {
                    self.pop_scoped("td", &["table", "template"]);
                    self.pop_scoped("th", &["table", "template"]);
                }
                if name == "tr" {
                    self.pop_scoped("td", &["table", "template"]);
                    self.pop_scoped("th", &["table", "template"]);
                    self.pop_scoped("tr", &["table", "template"]);
                    self.table_row_context();
                }
                if matches!(name.as_str(), "tbody" | "thead" | "tfoot") {
                    self.pop_scoped("td", &["table", "template"]);
                    self.pop_scoped("th", &["table", "template"]);
                    self.pop_scoped("tr", &["table", "template"]);
                    self.table_row_context();
                    if matches!(self.tag(), "tbody" | "thead" | "tfoot") && self.stack.len() > 1 {
                        self.stack.pop();
                    }
                }
                if self.tag() == "colgroup"
                    && name != "col"
                    && !matches!(name.as_str(), "template" | "script")
                {
                    if self.stack.len() > 1 {
                        self.stack.pop();
                    } else {
                        return Ok(());
                    }
                }

                let current = self.tag().to_string();
                if matches!(name.as_str(), "td" | "th" | "tr") && current == "table" {
                    self.ensure("tbody")?;
                }
                if matches!(name.as_str(), "td" | "th")
                    && matches!(self.tag(), "tbody" | "thead" | "tfoot")
                {
                    self.ensure("tr")?;
                }
                if name == "col" && self.tag() == "table" {
                    self.ensure("colgroup")?;
                }
                let allowed = self.tag() == "template"
                    || match name.as_str() {
                        "tbody" | "thead" | "tfoot" | "caption" | "colgroup" => {
                            self.tag() == "table"
                        }
                        "tr" => matches!(self.tag(), "tbody" | "thead" | "tfoot"),
                        "td" | "th" => self.tag() == "tr",
                        "col" => self.tag() == "colgroup",
                        _ => true,
                    };
                if !allowed {
                    return Ok(());
                }
                if matches!(name.as_str(), "svg" | "math") {
                    let ns = if name == "svg" {
                        Namespace::Svg
                    } else {
                        Namespace::MathMl
                    };
                    self.create_in(ns, &name, attrs, order, self_closing)?;
                } else {
                    self.create(&name, attrs, order, void)?;
                }
                if table_form {
                    self.stack.pop();
                }
            }
            Token::End(name) => {
                if name == "form" {
                    let template = self.template();
                    self.forms.end(&self.doc, &mut self.stack, template);
                    return Ok(());
                }
                let foster = self.table_context();
                if !matches!(
                    name.as_str(),
                    "table"
                        | "tbody"
                        | "thead"
                        | "tfoot"
                        | "tr"
                        | "td"
                        | "th"
                        | "caption"
                        | "colgroup"
                        | "col"
                ) && self.formatting.before(
                    &mut self.doc,
                    &mut self.stack,
                    crate::formatting::Input::End(&name),
                    foster,
                )? {
                    return Ok(());
                }
                if matches!(name.as_str(), "table" | "tbody" | "thead" | "tfoot" | "tr") {
                    self.pop_scoped("td", &["table", "template"]);
                    self.pop_scoped("th", &["table", "template"]);
                }
                if matches!(name.as_str(), "html" | "body") {
                    return Ok(());
                }
                if name == "head"
                    && (self.context.namespace == Namespace::Html && self.context.local == "html")
                {
                    self.html_in_body = true;
                    self.stack = vec![0, self.html_body.unwrap()];
                } else {
                    self.pop(&name);
                }
            }
            Token::Text(text) => {
                let text = if self.tag() == "colgroup" && self.stack.len() == 1 {
                    text.chars()
                        .filter(|&ch| matches!(ch, ' ' | '\t' | '\n' | '\r' | '\x0c'))
                        .collect::<String>()
                } else {
                    text
                };
                if !text.is_empty() {
                    if self.tag() == "colgroup" && !html_whitespace(&text) && self.stack.len() > 1 {
                        self.stack.pop();
                    }
                    let foster = self.table_context() && !html_whitespace(&text);
                    if !self.table_context() || foster {
                        self.formatting
                            .reconstruct(&mut self.doc, &mut self.stack, foster)?;
                    }
                    let foster = self.table_context() && !html_whitespace(&text);
                    crate::formatting::insert_text(&mut self.doc, &self.stack, foster, &text)?;
                }
            }
            Token::ProcessingInstruction(t, d) => {
                let n = self.doc.processing_instruction(&t, &d)?;
                self.doc.append(self.target(), n)?;
            }
            Token::Comment(text) => {
                let id = self.doc.add(Kind::Comment(text))?;
                self.doc.append(self.target(), id)?;
            }
            Token::Doctype(_) => {}
        }
        Ok(())
    }
}

fn html_whitespace(text: &str) -> bool {
    text.chars()
        .all(|ch| matches!(ch, ' ' | '\t' | '\n' | '\r' | '\x0c'))
}
