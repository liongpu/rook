//! Original shared active-formatting and adoption machinery. Native tree operations only.
use crate::{Document, MAX_DEPTH, Namespace, NodeId, Result, Token};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
pub(super) enum Input<'a> {
    Start(&'a str),
    End(&'a str),
    Text(&'a str),
    Other,
}
impl<'a> From<&'a Token> for Input<'a> {
    fn from(token: &'a Token) -> Self {
        match token {
            Token::Start { name, .. } => Self::Start(name),
            Token::End(name) => Self::End(name),
            Token::Text(text) => Self::Text(text),
            _ => Self::Other,
        }
    }
}
const MAX_ENTRIES: usize = 512;
const MAX_TOKEN_BYTES: usize = 256 * 1024;
const MAX_CLONES: usize = 1024;
const MAX_WORK: usize = 4 * 1024 * 1024;
#[derive(Debug)]
struct Original {
    name: String,
    attrs: Vec<(String, String)>,
    canonical: Vec<usize>,
    bytes: usize,
    signature: u64,
}
#[derive(Debug, Clone)]
struct Entry {
    node: NodeId,
    original: Arc<Original>,
}
#[derive(Debug, Default)]
pub(super) struct Formatting {
    entries: Vec<Option<Entry>>,
    clones: usize,
    work: usize,
}
pub(super) fn formatting(name: &str) -> bool {
    matches!(
        name,
        "a" | "b"
            | "big"
            | "code"
            | "em"
            | "font"
            | "i"
            | "nobr"
            | "s"
            | "small"
            | "strike"
            | "strong"
            | "tt"
            | "u"
    )
}
pub(super) fn scope_stop(doc: &Document, id: NodeId) -> bool {
    let node = &doc.nodes[id];
    let name = doc.tag(id).unwrap_or("");
    match node.namespace {
        Namespace::Html => matches!(
            name,
            "applet"
                | "caption"
                | "html"
                | "table"
                | "td"
                | "th"
                | "marquee"
                | "object"
                | "template"
        ),
        Namespace::MathMl => matches!(name, "mi" | "mo" | "mn" | "ms" | "mtext" | "annotation-xml"),
        Namespace::Svg => matches!(name, "foreignObject" | "desc" | "title"),
        _ => false,
    }
}
pub(super) fn in_scope(doc: &Document, stack: &[NodeId], target: NodeId) -> bool {
    for &id in stack.iter().rev() {
        if id == target {
            return true;
        }
        if scope_stop(doc, id) {
            return false;
        }
    }
    false
}
fn named_scope(doc: &Document, stack: &[NodeId], name: &str, extra: &[&str]) -> Option<NodeId> {
    for &id in stack.iter().rev() {
        if doc.is_html(id, name) {
            return Some(id);
        }
        if scope_stop(doc, id) || extra.iter().any(|n| doc.is_html(id, n)) {
            return None;
        }
    }
    None
}
fn special(doc: &Document, id: NodeId) -> bool {
    let node = &doc.nodes[id];
    let name = doc.tag(id).unwrap_or("");
    match node.namespace {
        Namespace::Html => matches!(
            name,
            "address"
                | "applet"
                | "area"
                | "article"
                | "aside"
                | "base"
                | "basefont"
                | "bgsound"
                | "blockquote"
                | "body"
                | "br"
                | "button"
                | "caption"
                | "center"
                | "col"
                | "colgroup"
                | "dd"
                | "details"
                | "dir"
                | "div"
                | "dl"
                | "dt"
                | "embed"
                | "fieldset"
                | "figcaption"
                | "figure"
                | "footer"
                | "form"
                | "frame"
                | "frameset"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "head"
                | "header"
                | "hgroup"
                | "hr"
                | "html"
                | "iframe"
                | "img"
                | "input"
                | "keygen"
                | "li"
                | "link"
                | "listing"
                | "main"
                | "marquee"
                | "menu"
                | "meta"
                | "nav"
                | "noembed"
                | "noframes"
                | "noscript"
                | "object"
                | "ol"
                | "p"
                | "param"
                | "plaintext"
                | "pre"
                | "script"
                | "search"
                | "section"
                | "select"
                | "source"
                | "style"
                | "summary"
                | "table"
                | "tbody"
                | "td"
                | "template"
                | "textarea"
                | "tfoot"
                | "th"
                | "thead"
                | "title"
                | "tr"
                | "track"
                | "ul"
                | "wbr"
                | "xmp"
        ),
        _ => scope_stop(doc, id),
    }
}
pub(super) fn implied(doc: &Document, stack: &mut Vec<NodeId>, except: &str) {
    while stack.len() > 1 {
        let id = *stack.last().unwrap();
        let tag = doc.tag(id).unwrap_or("");
        if doc.nodes[id].namespace != Namespace::Html
            || tag == except
            || !matches!(
                tag,
                "dd" | "dt" | "li" | "optgroup" | "option" | "p" | "rb" | "rp" | "rt" | "rtc"
            )
        {
            break;
        }
        stack.pop();
    }
}
fn pop_to(stack: &mut Vec<NodeId>, node: NodeId) {
    if let Some(at) = stack.iter().position(|&n| n == node) {
        stack.truncate(at.max(1))
    }
}
fn block_start(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "center"
            | "details"
            | "dialog"
            | "dir"
            | "div"
            | "dl"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "header"
            | "hgroup"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "p"
            | "search"
            | "section"
            | "summary"
            | "ul"
            | "pre"
            | "listing"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "xmp"
            | "plaintext"
    )
}
fn block_end(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "button"
            | "center"
            | "details"
            | "dialog"
            | "dir"
            | "div"
            | "dl"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "header"
            | "hgroup"
            | "listing"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "pre"
            | "search"
            | "section"
            | "select"
            | "summary"
            | "ul"
    )
}
pub(super) fn location(
    doc: &Document,
    stack: &[NodeId],
    target: NodeId,
    foster: bool,
) -> (NodeId, Option<NodeId>) {
    let name = doc.tag(target).unwrap_or("");
    if foster
        && doc.nodes[target].namespace == Namespace::Html
        && matches!(
            name,
            "table" | "tbody" | "tfoot" | "thead" | "tr" | "template"
        )
    {
        if let Some(at) = stack
            .iter()
            .rposition(|&id| doc.is_html(id, "table") || doc.is_html(id, "template"))
        {
            let id = stack[at];
            if doc.is_html(id, "template") {
                return (doc.parser_content(id), None);
            }
            if let Some(parent) = doc.nodes[id].parent {
                return (parent, Some(id));
            }
            if at > 0 {
                let parent = stack[at - 1];
                return (doc.parser_content(parent), None);
            }
        }
        return (stack[0], None);
    }
    (doc.parser_content(target), None)
}
pub(super) fn insert_text(
    doc: &mut Document,
    stack: &[NodeId],
    foster: bool,
    text: std::borrow::Cow<'_, str>,
) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let (parent, before) = location(doc, stack, *stack.last().unwrap(), foster);
    let previous = if let Some(before) = before {
        doc.nodes[parent]
            .children
            .iter()
            .position(|&id| id == before)
            .and_then(|at| at.checked_sub(1))
            .map(|at| doc.nodes[parent].children[at])
    } else {
        doc.nodes[parent].children.last().copied()
    };
    if let Some(id) = previous
        && matches!(doc.nodes[id].kind, crate::Kind::Text(_))
    {
        doc.charge(text.len())?;
        doc.observe_character_data(id);
        if let crate::Kind::Text(value) = &mut doc.nodes[id].kind {
            value.push_str(&text)
        }
        doc.changed();
        return Ok(());
    }
    let node = doc.add(crate::Kind::Text(text.into_owned()))?;
    if before.is_none()
        && !foster
        && doc.mutation_observers.is_none()
        && doc.shadow_roots.is_empty()
        && doc.template_documents.is_empty()
        && stack.len() + 2 <= crate::MAX_DEPTH
        && matches!(doc.nodes[parent].kind, crate::Kind::Element(_))
        && doc.nodes[parent].owner_document == doc.nodes[node].owner_document
    {
        doc.nodes[node].parent = Some(parent);
        doc.nodes[parent].children.push(node);
        doc.changed();
        doc.repair_form_names();
        if doc.has_textarea {
            doc.fix_selection_ancestors(parent);
        }
        return Ok(());
    }
    doc.insert_before(parent, node, before)
}
impl Formatting {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.work = self.work.saturating_add(n);
        if self.work > MAX_WORK {
            Err("HTML formatting work limit exceeded".into())
        } else {
            Ok(())
        }
    }
    pub fn marker(&mut self) -> Result<()> {
        if self.entries.len() >= MAX_ENTRIES {
            return Err("active formatting entry limit exceeded".into());
        }
        self.entries.push(None);
        Ok(())
    }
    pub fn clear(&mut self) {
        while self.entries.pop().is_some_and(|e| e.is_some()) {}
    }
    pub fn finish(&mut self) {
        self.entries = Vec::new();
    }
    fn find(&self, name: &str) -> Option<usize> {
        for at in (0..self.entries.len()).rev() {
            match &self.entries[at] {
                Some(e) if e.original.name == name => return Some(at),
                None => break,
                _ => {}
            }
        }
        None
    }
    fn entry(&self, node: NodeId) -> Option<usize> {
        self.entries
            .iter()
            .position(|e| e.as_ref().is_some_and(|e| e.node == node))
    }
    pub fn record(&mut self, doc: &Document, node: NodeId) -> Result<()> {
        self.charge(self.entries.len() + 1)?;
        let mut original = Original {
            name: doc.tag(node)?.into(),
            attrs: doc.nodes[node]
                .attributes
                .all()
                .iter()
                .map(|a| (a.name.clone(), a.value.clone()))
                .collect(),
            canonical: Vec::new(),
            bytes: 0,
            signature: 0,
        };
        let bytes = 128
            + original.name.len()
            + original
                .attrs
                .iter()
                .map(|(k, v)| k.len() + v.len() + 64)
                .sum::<usize>();
        original.bytes = bytes;
        original.canonical = (0..original.attrs.len()).collect();
        original
            .canonical
            .sort_by(|&a, &b| original.attrs[a].0.cmp(&original.attrs[b].0));
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        original.name.hash(&mut hash);
        for &at in &original.canonical {
            original.attrs[at].hash(&mut hash);
        }
        original.signature = hash.finish();
        self.charge(original.bytes)?;
        let mut family = Vec::new();
        let mut comparisons = 0usize;
        for (at, entry) in self.entries.iter().enumerate().rev() {
            let Some(entry) = entry else { break };
            let a = &entry.original;
            if a.signature == original.signature
                && a.name == original.name
                && a.attrs.len() == original.attrs.len()
            {
                comparisons = comparisons.saturating_add(a.bytes.saturating_add(original.bytes));
                if a.canonical
                    .iter()
                    .zip(&original.canonical)
                    .all(|(&i, &j)| a.attrs[i] == original.attrs[j])
                {
                    family.push(at);
                }
            }
        }
        self.charge(comparisons)?;
        if family.len() >= 3 {
            self.entries.remove(*family.last().unwrap());
        }
        if self.entries.len() >= MAX_ENTRIES {
            return Err("active formatting entry limit exceeded".into());
        }
        let retained = self
            .entries
            .iter()
            .flatten()
            .map(|e| e.original.bytes)
            .sum::<usize>();
        if retained.saturating_add(original.bytes) > MAX_TOKEN_BYTES {
            return Err("HTML formatting token bytes limit exceeded".into());
        }
        self.entries.push(Some(Entry {
            node,
            original: Arc::new(original),
        }));
        Ok(())
    }
    fn clone_node(&mut self, doc: &mut Document, original: &Original) -> Result<NodeId> {
        self.clones += 1;
        if self.clones > MAX_CLONES {
            return Err("HTML formatting clone limit exceeded".into());
        }
        self.charge(1 + original.attrs.len())?;
        let id = doc.element(&original.name)?;
        for (k, v) in &original.attrs {
            doc.set_attr(id, k, v)?
        }
        Ok(id)
    }
    pub fn reconstruct(
        &mut self,
        doc: &mut Document,
        stack: &mut Vec<NodeId>,
        foster: bool,
    ) -> Result<()> {
        self.charge(1 + self.entries.len() + stack.len())?;
        let mut at = self.entries.len();
        while at > 0 {
            match &self.entries[at - 1] {
                Some(e) if !stack.contains(&e.node) => at -= 1,
                _ => break,
            }
        }
        while at < self.entries.len() {
            if stack.len() >= MAX_DEPTH - 2 {
                return Err("parser depth limit exceeded".into());
            }
            let original = self.entries[at].as_ref().unwrap().original.clone();
            let node = self.clone_node(doc, &original)?;
            let (parent, before) = location(doc, stack, *stack.last().unwrap(), foster);
            doc.insert_before(parent, node, before)?;
            stack.push(node);
            self.entries[at].as_mut().unwrap().node = node;
            at += 1;
        }
        Ok(())
    }
    pub fn end_any(&mut self, doc: &Document, stack: &mut Vec<NodeId>, name: &str) -> Result<()> {
        self.charge(stack.len() + 1)?;
        for &id in stack.iter().rev() {
            if doc.is_html(id, name) {
                implied(doc, stack, name);
                pop_to(stack, id);
                return Ok(());
            }
            if special(doc, id) {
                return Ok(());
            }
        }
        Ok(())
    }
    fn adopt(
        &mut self,
        doc: &mut Document,
        stack: &mut Vec<NodeId>,
        subject: &str,
        foster: bool,
    ) -> Result<()> {
        self.charge(1 + self.entries.len() + stack.len())?;
        let current = *stack.last().unwrap();
        if doc.is_html(current, subject) && self.entry(current).is_none() {
            if stack.len() > 1 {
                stack.pop();
            }
            return Ok(());
        }
        for _ in 0..8 {
            self.charge(1 + self.entries.len() + stack.len())?;
            let Some(entry_at) = self.find(subject) else {
                return self.end_any(doc, stack, subject);
            };
            let entry = self.entries[entry_at].as_ref().unwrap().clone();
            let Some(format_at) = stack.iter().position(|&n| n == entry.node) else {
                self.entries.remove(entry_at);
                return Ok(());
            };
            if !in_scope(doc, stack, entry.node) {
                return Ok(());
            }
            let Some(furthest_at) =
                ((format_at + 1)..stack.len()).find(|&at| special(doc, stack[at]))
            else {
                stack.truncate(format_at.max(1));
                self.entries.remove(entry_at);
                return Ok(());
            };
            if format_at == 0 {
                return Err("invalid formatting ancestor".into());
            }
            let ancestor = stack[format_at - 1];
            let furthest = stack[furthest_at];
            let mut bookmark = entry_at;
            let mut cursor = furthest_at;
            let mut last = furthest;
            let mut inner = 0;
            loop {
                inner += 1;
                cursor -= 1;
                let node = stack[cursor];
                if node == entry.node {
                    break;
                }
                self.charge(1 + self.entries.len() + stack.len())?;
                if inner > 3
                    && let Some(at) = self.entry(node)
                {
                    self.entries.remove(at);
                    if at < bookmark {
                        bookmark -= 1
                    }
                }
                let Some(at) = self.entry(node) else {
                    stack.remove(cursor);
                    continue;
                };
                let original = self.entries[at].as_ref().unwrap().original.clone();
                let replacement = self.clone_node(doc, &original)?;
                self.entries[at].as_mut().unwrap().node = replacement;
                stack[cursor] = replacement;
                if last == furthest {
                    bookmark = at + 1
                }
                doc.append(replacement, last)?;
                last = replacement;
            }
            let (parent, before) = location(doc, stack, ancestor, foster);
            doc.insert_before(parent, last, before)?;
            let replacement = self.clone_node(doc, &entry.original)?;
            let children = doc.nodes[furthest].children.clone();
            self.charge(children.len().saturating_mul(MAX_DEPTH) + 1)?;
            for child in children {
                doc.append(replacement, child)?
            }
            doc.append(furthest, replacement)?;
            if let Some(at) = self.entry(entry.node) {
                self.entries.remove(at);
                if at < bookmark {
                    bookmark -= 1
                }
            }
            self.entries.insert(
                bookmark.min(self.entries.len()),
                Some(Entry {
                    node: replacement,
                    original: entry.original,
                }),
            );
            if let Some(at) = stack.iter().position(|&n| n == entry.node) {
                stack.remove(at);
            }
            let at = stack
                .iter()
                .position(|&n| n == furthest)
                .ok_or("lost adoption block")?;
            stack.insert(at + 1, replacement);
        }
        Ok(())
    }
    /// Returns true when this token has been fully processed.
    pub fn before(
        &mut self,
        doc: &mut Document,
        stack: &mut Vec<NodeId>,
        token: Input<'_>,
        foster: bool,
    ) -> Result<bool> {
        self.charge(1 + stack.len() + self.entries.len())?;
        match token {
            Input::Start(name) => {
                if name == "a"
                    && let Some(at) = self.find("a")
                {
                    let old = self.entries[at].as_ref().unwrap().node;
                    self.adopt(doc, stack, "a", foster)?;
                    if let Some(at) = self.entry(old) {
                        self.entries.remove(at);
                    }
                    if let Some(at) = stack.iter().position(|&n| n == old) {
                        stack.remove(at);
                    }
                }
                if (block_start(name) || (name == "table" && doc.mode() != crate::Mode::Quirks))
                    && let Some(p) = named_scope(doc, stack, "p", &["button"])
                {
                    implied(doc, stack, "p");
                    pop_to(stack, p);
                }
                if matches!(name, "li" | "dd" | "dt") {
                    for &id in stack.iter().rev() {
                        let tag = doc.tag(id).unwrap_or("");
                        if doc.nodes[id].namespace == Namespace::Html
                            && (tag == name
                                || (matches!(name, "dd" | "dt") && matches!(tag, "dd" | "dt")))
                        {
                            implied(doc, stack, tag);
                            pop_to(stack, id);
                            break;
                        }
                        if special(doc, id) && !matches!(tag, "address" | "div" | "p") {
                            break;
                        }
                    }
                }
                if matches!(name, "li" | "dd" | "dt")
                    && let Some(p) = named_scope(doc, stack, "p", &["button"])
                {
                    implied(doc, stack, "p");
                    pop_to(stack, p);
                }
                if matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
                    && stack.last().is_some_and(|&id| {
                        doc.nodes[id].namespace == Namespace::Html
                            && matches!(
                                doc.tag(id).unwrap_or(""),
                                "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                            )
                    })
                {
                    stack.pop();
                }
                if name == "button"
                    && let Some(button) = named_scope(doc, stack, "button", &[])
                {
                    implied(doc, stack, "");
                    pop_to(stack, button);
                }
                if matches!(name, "rb" | "rtc" | "rp" | "rt")
                    && named_scope(doc, stack, "ruby", &[]).is_some()
                {
                    implied(
                        doc,
                        stack,
                        if matches!(name, "rp" | "rt") {
                            "rtc"
                        } else {
                            ""
                        },
                    );
                }
                let reconstruct = (!block_start(name)
                    && !matches!(
                        name,
                        "li" | "dd"
                            | "dt"
                            | "table"
                            | "tbody"
                            | "tr"
                            | "td"
                            | "th"
                            | "thead"
                            | "tfoot"
                            | "caption"
                            | "col"
                            | "colgroup"
                            | "html"
                            | "head"
                            | "body"
                            | "base"
                            | "basefont"
                            | "bgsound"
                            | "link"
                            | "meta"
                            | "title"
                            | "style"
                            | "script"
                            | "template"
                            | "noframes"
                            | "noscript"
                            | "rb"
                            | "rtc"
                            | "rp"
                            | "rt"
                    ))
                    || matches!(name, "applet" | "marquee" | "object" | "xmp");
                if reconstruct {
                    self.reconstruct(doc, stack, foster)?
                }
                if name == "nobr" && named_scope(doc, stack, "nobr", &[]).is_some() {
                    self.adopt(doc, stack, "nobr", foster)?;
                    self.reconstruct(doc, stack, foster)?
                }
                Ok(false)
            }
            Input::End("h1" | "h2" | "h3" | "h4" | "h5" | "h6") => {
                let node = stack
                    .iter()
                    .rev()
                    .copied()
                    .take_while(|&id| !scope_stop(doc, id))
                    .find(|&id| {
                        doc.nodes[id].namespace == Namespace::Html
                            && matches!(
                                doc.tag(id).unwrap_or(""),
                                "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                            )
                    });
                if let Some(node) = node {
                    implied(doc, stack, "");
                    pop_to(stack, node);
                }
                Ok(true)
            }
            Input::End(name) if formatting(name) => {
                self.adopt(doc, stack, name, foster)?;
                Ok(true)
            }
            Input::End(name)
                if block_end(name)
                    || matches!(
                        name,
                        "p" | "li" | "dd" | "dt" | "applet" | "marquee" | "object"
                    ) =>
            {
                let extra = if name == "p" {
                    &["button"][..]
                } else if name == "li" {
                    &["ol", "ul"][..]
                } else {
                    &[]
                };
                if let Some(node) = named_scope(doc, stack, name, extra) {
                    implied(doc, stack, name);
                    pop_to(stack, node);
                    if matches!(name, "applet" | "marquee" | "object") {
                        self.clear()
                    }
                } else if name == "p" {
                    let node = doc.element("p")?;
                    let (parent, before) = location(doc, stack, *stack.last().unwrap(), foster);
                    doc.insert_before(parent, node, before)?;
                }
                Ok(true)
            }
            Input::End(name)
                if !matches!(
                    name,
                    "html" | "head" | "body" | "script" | "template" | "form"
                ) =>
            {
                self.end_any(doc, stack, name)?;
                Ok(true)
            }
            Input::Text(text) if !text.is_empty() => {
                self.reconstruct(doc, stack, foster)?;
                Ok(false)
            }
            _ => Ok(false),
        }
    }
    pub fn after(
        &mut self,
        doc: &Document,
        stack: &[NodeId],
        format: bool,
        marker: bool,
    ) -> Result<()> {
        if format {
            self.record(doc, *stack.last().ok_or("missing formatting node")?)?;
        }
        if marker {
            self.marker()?;
        }
        Ok(())
    }
}
impl Document {
    pub(super) fn formatting_before(&mut self, token: &Token, foster: bool) -> Result<bool> {
        let mut formats = std::mem::take(&mut self.tree.formatting);
        let mut stack = std::mem::take(&mut self.stack);
        let result = formats.before(self, &mut stack, Input::from(token), foster);
        self.stack = stack;
        self.tree.formatting = formats;
        result
    }
    pub(super) fn formatting_after(&mut self, format: bool, marker: bool) -> Result<()> {
        if !format && !marker {
            return Ok(());
        }
        let mut formats = std::mem::take(&mut self.tree.formatting);
        let result = formats.after(self, &self.stack, format, marker);
        self.tree.formatting = formats;
        result
    }
    pub(super) fn formatting_reconstruct(&mut self, foster: bool) -> Result<()> {
        let mut formats = std::mem::take(&mut self.tree.formatting);
        let mut stack = std::mem::take(&mut self.stack);
        let result = formats.reconstruct(self, &mut stack, foster);
        self.stack = stack;
        self.tree.formatting = formats;
        result
    }
}
