//! Incremental table/select/template construction. No IO or host execution here.
use crate::{Document, MAX_DEPTH, MAX_HTML_BYTES, Namespace, NodeId, Result, Token};
// Keep the existing work allowance per arena slot as document capacity grows.
const MAX_TREE_WORK: usize = 512 * crate::MAX_NODES;
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Body,
    Table,
    Caption,
    Columns,
    TableBody,
    Row,
    Cell,
    Template,
}
#[derive(Debug, Default)]
pub(super) struct Tree {
    mode: Mode,
    pub(super) formatting: crate::formatting::Formatting,
    pub(super) forms: crate::parser_forms::Forms,
    templates: Vec<(NodeId, Mode)>,
    pub(super) declarative_templates: std::collections::BTreeMap<NodeId, NodeId>,
    pending: Option<String>,
    foster: bool,
    work: usize,
}
fn start(token: &Token) -> &str {
    if let Token::Start { name, .. } = token {
        name
    } else {
        ""
    }
}
fn end(token: &Token) -> &str {
    if let Token::End(name) = token {
        name
    } else {
        ""
    }
}
fn space(text: &str) -> bool {
    text.bytes()
        .all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 12))
}
fn structural(name: &str) -> bool {
    matches!(
        name,
        "caption" | "col" | "colgroup" | "tbody" | "td" | "tfoot" | "th" | "thead" | "tr"
    )
}
fn section(name: &str) -> bool {
    matches!(name, "tbody" | "thead" | "tfoot")
}
fn table_target(name: &str) -> bool {
    matches!(name, "table" | "tbody" | "thead" | "tfoot" | "tr")
}
impl Document {
    fn tree_charge(&mut self) -> Result<()> {
        // Lifetime accounting credit depends on open-element stack size; native deadlines remain separate.
        self.tree.work = self.tree.work.saturating_add(1 + 16 * self.stack.len());
        if self.tree.work > MAX_TREE_WORK {
            return Err("HTML tree construction work limit exceeded".into());
        }
        Ok(())
    }
    fn current_tag(&self) -> &str {
        self.tag(*self.stack.last().unwrap()).unwrap_or("")
    }
    fn table_scope(&self, name: &str) -> bool {
        for &id in self.stack.iter().rev() {
            if self.is_html(id, name) {
                return true;
            }
            if ["table", "template", "html"]
                .iter()
                .any(|n| self.is_html(id, n))
            {
                return false;
            }
        }
        false
    }
    pub(super) fn parser_scope(&self, name: &str) -> bool {
        for &id in self.stack.iter().rev() {
            if self.is_html(id, name) {
                return true;
            }
            let node = &self.nodes[id];
            if node.namespace == Namespace::Html
                && matches!(
                    self.tag(id).unwrap_or(""),
                    "applet"
                        | "caption"
                        | "html"
                        | "table"
                        | "td"
                        | "th"
                        | "marquee"
                        | "object"
                        | "template"
                )
                || node.namespace == Namespace::MathMl
                    && matches!(
                        self.tag(id).unwrap_or(""),
                        "mi" | "mo" | "mn" | "ms" | "mtext" | "annotation-xml"
                    )
                || node.namespace == Namespace::Svg
                    && matches!(
                        self.tag(id).unwrap_or(""),
                        "foreignObject" | "desc" | "title"
                    )
            {
                return false;
            }
        }
        false
    }
    fn pop_tree(&mut self, name: &str) {
        if let Some(at) = self.stack.iter().rposition(|&id| self.is_html(id, name)) {
            self.stack.truncate(at.max(1));
        }
    }
    fn clear_table_stack(&mut self, mode: Mode) {
        while self.stack.len() > 1 {
            let tag = self.current_tag();
            if matches!(tag, "html" | "template")
                || match mode {
                    Mode::Table => tag == "table",
                    Mode::TableBody => section(tag),
                    Mode::Row => tag == "tr",
                    _ => false,
                }
            {
                break;
            }
            self.stack.pop();
        }
    }
    fn reset_tree_mode(&mut self) {
        self.tree.mode = Mode::Body;
        for &id in self.stack.iter().rev() {
            if self.nodes[id].namespace != Namespace::Html {
                continue;
            }
            self.tree.mode = match self.tag(id).unwrap_or("") {
                "td" | "th" => Mode::Cell,
                "tr" => Mode::Row,
                "tbody" | "thead" | "tfoot" => Mode::TableBody,
                "caption" => Mode::Caption,
                "colgroup" => Mode::Columns,
                "table" => Mode::Table,
                "template" => self
                    .tree
                    .templates
                    .iter()
                    .rev()
                    .find(|(n, _)| *n == id)
                    .map_or(Mode::Template, |(_, m)| *m),
                _ => continue,
            };
            return;
        }
    }
    pub(super) fn parser_content(&self, id: NodeId) -> NodeId {
        self.tree
            .declarative_templates
            .get(&id)
            .copied()
            .or(self.nodes[id].template_content)
            .unwrap_or(id)
    }

    pub(super) fn parser_location(&self) -> (NodeId, Option<NodeId>) {
        let current = *self.stack.last().unwrap();
        let current = self.parser_content(current);
        if !self.tree.foster || !table_target(self.current_tag()) {
            return (current, None);
        }
        let boundary = self
            .stack
            .iter()
            .rposition(|&id| self.is_html(id, "table") || self.is_html(id, "template"));
        if let Some(at) = boundary {
            let id = self.stack[at];
            if self.is_html(id, "template") {
                return (self.parser_content(id), None);
            }
            if let Some(parent) = self.nodes[id].parent {
                return (parent, Some(id));
            }
            if at > 0 {
                let parent = self.stack[at - 1];
                return (self.parser_content(parent), None);
            }
        }
        (self.stack[0], None)
    }
    pub(super) fn insert_parser_node(&mut self, node: NodeId) -> Result<()> {
        let (parent, before) = self.parser_location();
        // Fast path for appending a newly parsed detached leaf element during
        // normal HTML parsing when no mutation observers, shadow roots, or
        // templates are active. A script can move an open element, so the
        // parser stack alone does not bound the actual insertion depth.
        if before.is_none()
            && self.mutation_observers.is_none()
            && !self.tree.foster
            && self.shadow_roots.is_empty()
            && self.template_documents.is_empty()
            && matches!(self.nodes[parent].kind, crate::Kind::Element(_))
            && matches!(self.nodes[node].kind, crate::Kind::Element(_))
            && self.nodes[node].parent.is_none()
            && self.nodes[node].children.is_empty()
            && self.nodes[node].template_content.is_none()
            && self.nodes[parent].owner_document == self.nodes[node].owner_document
        {
            self.insertion_depth(parent, node)?;
            self.reserve_form_name_repairs(1, 0)?;
            self.nodes[node].parent = Some(parent);
            self.nodes[parent].children.push(node);
            self.changed();
            self.repair_form_names();
            if self.has_textarea {
                self.fix_selection_ancestors(parent);
            }
            return Ok(());
        }
        // The parser briefly uses a template node as an insertion marker for
        // declarative shadow roots. It is never a child in the observable tree.
        let marker = self.mutation_observers.is_some()
            && self.is_html(node, "template")
            && self
                .declarative_shadow_mode(*self.stack.last().unwrap(), node)?
                .is_some();
        self.insert_before_observed(parent, &node, before, !marker)
            .map(drop)
    }
    pub(super) fn insert_parser_text<'a>(
        &mut self,
        text: impl Into<std::borrow::Cow<'a, str>>,
    ) -> Result<()> {
        let stack = std::mem::take(&mut self.stack);
        let result = crate::formatting::insert_text(self, &stack, self.tree.foster, text.into());
        self.stack = stack;
        result
    }
    fn implied(&mut self, name: &str) -> Result<()> {
        let node = self.element(name)?;
        self.insert_parser_node(node)?;
        if self.stack.len() >= MAX_DEPTH - 2 {
            return Err("parser depth limit exceeded".into());
        }
        self.stack.push(node);
        Ok(())
    }
    fn tree_body(&mut self, token: Token, foster: bool) -> Result<Option<NodeId>> {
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
                attrs: Vec::new(),
                void: true,
                self_closing: false,
            };
        }
        let s = start(&token);
        if s == "select" && self.parser_scope("select") {
            self.pop_tree("select");
            return Ok(None);
        }
        if s == "input" && self.parser_scope("select") {
            self.pop_tree("select");
        }
        if matches!(s, "option" | "optgroup" | "hr") {
            if self.parser_scope("select") {
                while matches!(
                    self.current_tag(),
                    "dd" | "dt" | "li" | "optgroup" | "option" | "p" | "rb" | "rp" | "rt" | "rtc"
                ) {
                    if s == "option" && self.current_tag() == "optgroup" {
                        break;
                    }
                    self.stack.pop();
                }
            } else if self.current_tag() == "option" && s != "hr" {
                self.stack.pop();
            }
        }
        if start(&token) == "form" && !self.tree.forms.accepts(self.parser_in_template()) {
            return Ok(None);
        }
        if end(&token) == "form" {
            let template = self.parser_in_template();
            let mut forms = std::mem::take(&mut self.tree.forms);
            let mut stack = std::mem::take(&mut self.stack);
            forms.end(self, &mut stack, template);
            self.stack = stack;
            self.tree.forms = forms;
            return Ok(None);
        }
        let table = start(&token) == "table";
        if end(&token) == "p"
            && !self.body_started
            && self.stack.len() == 1
            && !self.parser_in_template()
        {
            self.start_body()?;
            self.stack[0] = 3;
        }
        if self.formatting_before(&token, foster)? {
            return Ok(None);
        }
        let (format, marker) = match &token {
            Token::Start { name, .. } => (
                crate::formatting::formatting(name),
                matches!(name.as_str(), "applet" | "marquee" | "object"),
            ),
            _ => (false, false),
        };
        self.tree.foster = foster;
        let result = self.push_body(token);
        self.tree.foster = false;
        let result = result?;
        self.formatting_after(format, marker)?;
        if table {
            self.tree.mode = Mode::Table
        }
        Ok(result)
    }
    pub(super) fn flush_table_text(&mut self) -> Result<()> {
        if let Some(text) = self.tree.pending.take() {
            self.tree.foster = !space(&text);
            if self.tree.foster {
                self.formatting_reconstruct(true)?;
            }
            let result = self.insert_parser_text(&text);
            self.tree.foster = false;
            result?;
        }
        Ok(())
    }
    /// The caller can suspend after a returned script, then resume with this exact state.
    pub fn push(&mut self, token: Token) -> Result<Option<NodeId>> {
        self.tree_charge()?;
        let token = match self.document_token(token)? {
            crate::document_tree::Step::Consumed(result) => return Ok(result),
            crate::document_tree::Step::Body(token) => token,
        };
        if self.tree.pending.is_some() {
            if let Token::Text(text) = token {
                let text = text.replace('\0', "");
                let buffer = self.tree.pending.as_mut().unwrap();
                if buffer.len().saturating_add(text.len()) > MAX_HTML_BYTES {
                    return Err("pending HTML table text limit exceeded".into());
                }
                buffer.push_str(&text);
                return Ok(None);
            }
            self.flush_table_text()?;
        }
        if let Some(script) = self.push_foreign(&token)? {
            return Ok(script);
        }
        if matches!(&token, Token::Start {name,..} if name == "frame") {
            return Ok(None);
        }
        let token = match token {
            Token::Text(text) if text.contains('\0') => {
                let text = text.replace('\0', "");
                if text.is_empty() {
                    return Ok(None);
                }
                Token::Text(text)
            }
            other => other,
        };
        if (self.current_tag() != "noscript" || self.scripting_enabled)
            && matches!(
                self.current_tag(),
                "script"
                    | "style"
                    | "title"
                    | "textarea"
                    | "xmp"
                    | "iframe"
                    | "noembed"
                    | "noframes"
                    | "noscript"
                    | "plaintext"
            )
        {
            return self.push_body(token);
        }
        for _ in 0..16 {
            let s = start(&token);
            let e = end(&token);
            if s == "template" {
                let host = *self.stack.last().unwrap();
                self.push_body(token)?;
                if self.parser_borrowed_head {
                    self.stack.retain(|&n| n != 2);
                    self.parser_borrowed_head = false;
                }
                let id = *self.stack.last().unwrap();
                self.tree.formatting.marker()?;
                if let Some(root) = self.attach_declarative_shadow(host, id)? {
                    self.tree.declarative_templates.insert(id, root);
                }
                self.tree.templates.push((id, Mode::Template));
                self.tree.mode = Mode::Template;
                return Ok(None);
            }
            if e == "template" {
                if let Some(at) = self
                    .stack
                    .iter()
                    .rposition(|&id| self.is_html(id, "template"))
                {
                    let id = self.stack[at];
                    self.tree.formatting.clear();
                    self.tree.declarative_templates.remove(&id);
                    self.stack.truncate(at.max(1));
                    if let Some(at) = self.tree.templates.iter().rposition(|(n, _)| *n == id) {
                        self.tree.templates.truncate(at)
                    }
                    self.reset_tree_mode();
                }
                return Ok(None);
            }
            match self.tree.mode {
                Mode::Body => {
                    if structural(s)
                        || matches!(
                            e,
                            "caption"
                                | "col"
                                | "colgroup"
                                | "tbody"
                                | "td"
                                | "tfoot"
                                | "th"
                                | "thead"
                                | "tr"
                                | "table"
                        )
                    {
                        return Ok(None);
                    }
                    return self.tree_body(token, false);
                }
                Mode::Template => {
                    if matches!(
                        s,
                        "base"
                            | "basefont"
                            | "bgsound"
                            | "link"
                            | "meta"
                            | "noframes"
                            | "script"
                            | "style"
                            | "title"
                    ) {
                        return self.push_body(token);
                    }
                    if !e.is_empty() {
                        return Ok(None);
                    }
                    let mode = match s {
                        "caption" | "colgroup" | "tbody" | "tfoot" | "thead" => Mode::Table,
                        "col" => Mode::Columns,
                        "tr" => Mode::TableBody,
                        "td" | "th" => Mode::Row,
                        _ => Mode::Body,
                    };
                    if let Some((_, m)) = self.tree.templates.last_mut() {
                        *m = mode
                    }
                    self.tree.mode = mode;
                }
                Mode::Cell => {
                    if matches!(e, "td" | "th") {
                        if self.table_scope(e) {
                            self.pop_tree(e);
                            self.tree.formatting.clear();
                            self.tree.mode = Mode::Row
                        }
                        return Ok(None);
                    }
                    if structural(s) || matches!(e, "table" | "tbody" | "tfoot" | "thead" | "tr") {
                        if !e.is_empty() && !self.table_scope(e) {
                            return Ok(None);
                        }
                        if self.table_scope("td") {
                            self.pop_tree("td")
                        } else if self.table_scope("th") {
                            self.pop_tree("th")
                        } else {
                            return Ok(None);
                        }
                        self.tree.formatting.clear();
                        self.tree.mode = Mode::Row;
                        continue;
                    }
                    if matches!(e, "body" | "caption" | "col" | "colgroup" | "html") {
                        return Ok(None);
                    }
                    return self.tree_body(token, false);
                }
                Mode::Caption => {
                    if e == "caption" || structural(s) || e == "table" {
                        if !self.table_scope("caption") {
                            return Ok(None);
                        }
                        self.pop_tree("caption");
                        self.tree.formatting.clear();
                        self.tree.mode = Mode::Table;
                        if e == "caption" {
                            return Ok(None);
                        }
                        continue;
                    }
                    if matches!(
                        e,
                        "body"
                            | "col"
                            | "colgroup"
                            | "html"
                            | "tbody"
                            | "td"
                            | "tfoot"
                            | "th"
                            | "thead"
                            | "tr"
                    ) {
                        return Ok(None);
                    }
                    return self.tree_body(token, false);
                }
                Mode::Columns => {
                    if let Token::Text(text) = &token {
                        let prefix = text
                            .bytes()
                            .take_while(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 12))
                            .count();
                        if prefix == text.len() {
                            self.insert_parser_text(text)?;
                            return Ok(None);
                        }
                        if prefix > 0 {
                            self.insert_parser_text(&text[..prefix])?;
                            if self.current_tag() != "colgroup" {
                                return Ok(None);
                            }
                            self.stack.pop();
                            self.tree.mode = Mode::Table;
                            return self.push(Token::Text(text[prefix..].into()));
                        }
                    }
                    if matches!(
                        token,
                        Token::Comment(_) | Token::ProcessingInstruction(_, _) | Token::Doctype(_)
                    ) || s == "html"
                    {
                        return self.push_body(token);
                    }
                    if s == "col" {
                        return self.push_body(token);
                    }
                    if e == "colgroup" {
                        if self.current_tag() == "colgroup" {
                            self.stack.pop();
                            self.tree.mode = Mode::Table
                        }
                        return Ok(None);
                    }
                    if e == "col" {
                        return Ok(None);
                    }
                    if self.current_tag() != "colgroup" {
                        return Ok(None);
                    }
                    self.stack.pop();
                    self.tree.mode = Mode::Table;
                }
                Mode::Row => {
                    if matches!(s, "td" | "th") {
                        self.clear_table_stack(Mode::Row);
                        self.push_body(token)?;
                        self.tree.mode = Mode::Cell;
                        self.tree.formatting.marker()?;
                        return Ok(None);
                    }
                    if e == "tr"
                        || matches!(
                            s,
                            "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead" | "tr"
                        )
                        || e == "table"
                        || section(e)
                    {
                        if !self.table_scope("tr") || section(e) && !self.table_scope(e) {
                            return Ok(None);
                        }
                        self.clear_table_stack(Mode::Row);
                        self.stack.pop();
                        self.tree.mode = Mode::TableBody;
                        if e == "tr" {
                            return Ok(None);
                        }
                        continue;
                    }
                    if matches!(
                        e,
                        "body" | "caption" | "col" | "colgroup" | "html" | "td" | "th"
                    ) {
                        return Ok(None);
                    }
                    return self.in_table(token);
                }
                Mode::TableBody => {
                    if s == "tr" {
                        self.clear_table_stack(Mode::TableBody);
                        self.push_body(token)?;
                        self.tree.mode = Mode::Row;
                        return Ok(None);
                    }
                    if matches!(s, "td" | "th") {
                        self.clear_table_stack(Mode::TableBody);
                        self.implied("tr")?;
                        self.tree.mode = Mode::Row;
                        continue;
                    }
                    if section(e) {
                        if self.table_scope(e) {
                            self.clear_table_stack(Mode::TableBody);
                            self.stack.pop();
                            self.tree.mode = Mode::Table
                        }
                        return Ok(None);
                    }
                    if matches!(
                        s,
                        "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead"
                    ) || e == "table"
                    {
                        if !["tbody", "thead", "tfoot"]
                            .iter()
                            .any(|n| self.table_scope(n))
                        {
                            return Ok(None);
                        }
                        self.clear_table_stack(Mode::TableBody);
                        self.stack.pop();
                        self.tree.mode = Mode::Table;
                        continue;
                    }
                    if matches!(
                        e,
                        "body" | "caption" | "col" | "colgroup" | "html" | "td" | "th" | "tr"
                    ) {
                        return Ok(None);
                    }
                    return self.in_table(token);
                }
                Mode::Table => return self.in_table(token),
            }
        }
        Err("HTML insertion mode reprocess limit exceeded".into())
    }
    fn in_table(&mut self, token: Token) -> Result<Option<NodeId>> {
        let s = start(&token);
        let e = end(&token);
        if let Token::Text(text) = &token
            && table_target(self.current_tag())
        {
            let text = text.replace('\0', "");
            if text.len() > MAX_HTML_BYTES {
                return Err("pending HTML table text limit exceeded".into());
            }
            self.tree.pending = Some(text);
            return Ok(None);
        }
        if matches!(
            token,
            Token::Comment(_) | Token::ProcessingInstruction(_, _) | Token::Doctype(_)
        ) {
            return self.push_body(token);
        }
        if matches!(s, "caption" | "colgroup" | "tbody" | "tfoot" | "thead") {
            let mode = if s == "caption" {
                Mode::Caption
            } else if s == "colgroup" {
                Mode::Columns
            } else {
                Mode::TableBody
            };
            self.clear_table_stack(Mode::Table);
            self.push_body(token)?;
            self.tree.mode = mode;
            if mode == Mode::Caption {
                self.tree.formatting.marker()?;
            }
            return Ok(None);
        }
        if matches!(s, "col" | "td" | "th" | "tr") {
            self.clear_table_stack(Mode::Table);
            if s == "col" {
                self.implied("colgroup")?;
                self.tree.mode = Mode::Columns
            } else {
                self.implied("tbody")?;
                self.tree.mode = Mode::TableBody
            }
            return self.push(token);
        }
        if s == "table" || e == "table" {
            if !self.table_scope("table") {
                return Ok(None);
            }
            self.pop_tree("table");
            self.reset_tree_mode();
            if s == "table" {
                return self.push(token);
            }
            return Ok(None);
        }
        if matches!(
            e,
            "body"
                | "caption"
                | "col"
                | "colgroup"
                | "html"
                | "tbody"
                | "td"
                | "tfoot"
                | "th"
                | "thead"
                | "tr"
        ) {
            return Ok(None);
        }
        if matches!(s, "style" | "script") {
            return self.push_body(token);
        }
        if s == "form" {
            if self.tree.forms.accepts(self.parser_in_template()) {
                self.push_body(token)?;
                self.stack.pop();
            }
            return Ok(None);
        }
        if s == "input"
            && let Token::Start { attrs, .. } = &token
            && attrs
                .iter()
                .find(|(k, _)| k == "type")
                .is_some_and(|(_, s)| s.eq_ignore_ascii_case("hidden"))
        {
            return self.push_body(token);
        }
        self.tree_body(token, true)
    }
}
