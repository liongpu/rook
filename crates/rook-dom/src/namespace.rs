//! Namespace identity and ordered attributes. Common URIs require no allocation.
use crate::{Document, Kind, MAX_NODES, NodeId, Result};
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Namespace {
    #[default]
    None,
    Html,
    Svg,
    MathMl,
    Xml,
    Xlink,
    Xmlns,
    Other(String),
}
impl Namespace {
    pub fn new(uri: &str) -> Self {
        match uri {
            "" => Self::None,
            "http://www.w3.org/1999/xhtml" => Self::Html,
            "http://www.w3.org/2000/svg" => Self::Svg,
            "http://www.w3.org/1998/Math/MathML" => Self::MathMl,
            "http://www.w3.org/XML/1998/namespace" => Self::Xml,
            "http://www.w3.org/1999/xlink" => Self::Xlink,
            "http://www.w3.org/2000/xmlns/" => Self::Xmlns,
            value => Self::Other(value.into()),
        }
    }
    pub fn uri(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::Html => Some("http://www.w3.org/1999/xhtml"),
            Self::Svg => Some("http://www.w3.org/2000/svg"),
            Self::MathMl => Some("http://www.w3.org/1998/Math/MathML"),
            Self::Xml => Some("http://www.w3.org/XML/1998/namespace"),
            Self::Xlink => Some("http://www.w3.org/1999/xlink"),
            Self::Xmlns => Some("http://www.w3.org/2000/xmlns/"),
            Self::Other(uri) => Some(uri),
        }
    }
}
#[derive(Debug, Clone)]
pub struct Attribute {
    pub namespace: Namespace,
    pub prefix: Option<String>,
    pub local: String,
    pub name: String,
    pub value: String,
}
#[derive(Debug, Clone, Default)]
pub struct Attributes {
    pub(crate) entries: Vec<Attribute>,
}
impl Attributes {
    // Internal HTML IDL, policy and ID/class selectors read null namespace only.
    pub fn get(&self, name: &str) -> Option<&String> {
        self.entries
            .iter()
            .find(|a| a.namespace == Namespace::None && a.name == name)
            .map(|a| &a.value)
    }
    pub fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &String)> {
        self.entries
            .iter()
            .filter(|a| a.namespace == Namespace::None)
            .map(|a| (&a.name, &a.value))
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.iter().map(|(k, _)| k)
    }
    pub fn all(&self) -> &[Attribute] {
        &self.entries
    }
}
fn invalid(c: char) -> bool {
    matches!(c, '\0' | '\t' | '\n' | '\x0c' | '\r' | ' ' | '/' | '>')
}
fn valid_local(name: &str, attribute: bool) -> bool {
    if name.is_empty() || name.chars().any(invalid) {
        return false;
    }
    if attribute {
        return !name.contains('=');
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap();
    first.is_ascii_alphabetic()
        || ((first == ':' || first == '_' || first as u32 >= 128)
            && chars.all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':' | '_') || c as u32 >= 128
            }))
}
fn extract(uri: &str, name: &str, attribute: bool) -> Result<(Namespace, Option<String>, String)> {
    if name.len() > 256 || uri.len() > 4096 {
        return Err("namespace/name limit exceeded".into());
    }
    let (prefix, local) = match name.split_once(':') {
        Some((p, l)) => (Some(p), l),
        None => (None, name),
    };
    if prefix.is_some_and(|p| p.is_empty() || p.chars().any(invalid))
        || !valid_local(local, attribute)
    {
        return Err("InvalidCharacterError: invalid qualified name".into());
    }
    let ns = Namespace::new(uri);
    if (prefix.is_some() && ns == Namespace::None)
        || (prefix == Some("xml") && ns != Namespace::Xml)
        || ((name == "xmlns" || prefix == Some("xmlns")) && ns != Namespace::Xmlns)
        || (ns == Namespace::Xmlns && name != "xmlns" && prefix != Some("xmlns"))
    {
        return Err("NamespaceError: reserved or missing namespace".into());
    }
    Ok((ns, prefix.map(str::to_owned), local.into()))
}
impl Document {
    pub fn is_html(&self, id: NodeId, name: &str) -> bool {
        self.nodes.get(id).is_some_and(|n| {
            n.namespace == Namespace::Html && matches!(&n.kind,Kind::Element(local) if local==name)
        })
    }
    pub fn qualified_name(&self, id: NodeId) -> Result<String> {
        let local = self.tag(id)?;
        Ok(match &self.nodes[id].prefix {
            Some(prefix) => format!("{prefix}:{local}"),
            None => local.into(),
        })
    }
    pub fn element_ns(&mut self, uri: &str, name: &str) -> Result<NodeId> {
        let (ns, prefix, local) = extract(uri, name, false)?;
        self.make_element(ns, prefix, local)
    }
    pub(super) fn make_element(
        &mut self,
        ns: Namespace,
        prefix: Option<String>,
        local: String,
    ) -> Result<NodeId> {
        let template = ns == Namespace::Html && local == "template";
        let template_document = template && self.needs_template_document(0);
        if self.nodes.len() + 1 + usize::from(template) + usize::from(template_document) > MAX_NODES
        {
            return Err("DOM node limit exceeded".into());
        }
        let metadata = prefix.as_ref().map_or(0, String::len) + ns.uri().map_or(0, str::len);
        let owner_bytes = if template_document {
            crate::DocumentMetadata::inert().bytes()
        } else {
            0
        };
        if self
            .charged_bytes
            .saturating_add(local.len())
            .saturating_add(metadata)
            .saturating_add(owner_bytes)
            > crate::MAX_DOM_BYTES
        {
            return Err("DOM allocation limit exceeded".into());
        }
        self.charge(
            local
                .len()
                .checked_add(metadata)
                .ok_or("DOM budget overflow")?,
        )?;
        let id = self.add(Kind::Element(String::new()))?;
        if ns == Namespace::Html && local == "textarea" {
            self.has_textarea = true;
        }
        self.nodes[id].kind = Kind::Element(local);
        self.nodes[id].namespace = ns;
        self.nodes[id].prefix = prefix;
        if template {
            let owner = self.template_document(0)?;
            let content = self.fragment()?;
            self.nodes[content].owner_document = owner;
            self.nodes[id].template_content = Some(content);
            self.nodes[content].template_host = Some(id);
        }
        Ok(id)
    }
    pub fn attr_ns(&self, id: NodeId, uri: &str, local: &str) -> Result<Option<&str>> {
        let ns = Namespace::new(uri);
        Ok(self
            .node(id)?
            .attributes
            .entries
            .iter()
            .find(|a| a.namespace == ns && a.local == local)
            .map(|a| a.value.as_str()))
    }
    pub fn set_attr_ns(&mut self, id: NodeId, uri: &str, name: &str, value: &str) -> Result<()> {
        self.tag(id)?;
        let (ns, prefix, local) = extract(uri, name, true)?;
        self.put_attribute(
            id,
            Attribute {
                namespace: ns,
                prefix,
                local,
                name: name.into(),
                value: value.into(),
            },
            true,
        )
    }
    pub fn remove_attr_ns(&mut self, id: NodeId, uri: &str, local: &str) -> Result<()> {
        self.tag(id)?;
        let ns = Namespace::new(uri);
        if ns == Namespace::None && local == "style" {
            self.style_changed(id);
        }
        let existing = self.nodes[id]
            .attributes
            .entries
            .iter()
            .position(|attribute| attribute.namespace == ns && attribute.local == local);
        let form_change = ns == Namespace::None && existing.is_some();
        if form_change && matches!(local, "id" | "form") {
            self.reserve_form_name_repairs(1, 0)?;
        }
        if form_change {
            self.canvas_attribute_changed(id, local);
        }
        if let Some(index) = existing {
            self.observe_attribute(id, Some(index), None);
            self.nodes[id].attributes.entries.remove(index);
        }
        self.changed();
        self.fix_selection(id);
        if form_change {
            self.form_attribute_changed(id, local, true);
            if matches!(local, "id" | "form") {
                self.repair_form_names();
            }
        }
        Ok(())
    }
    // Move tokenizer attributes into the null-namespace attribute list while
    // retaining the usual accounting and side effects.
    pub(super) fn parser_attributes(
        &mut self,
        id: NodeId,
        attrs: Vec<(String, String)>,
    ) -> Result<()> {
        if attrs.is_empty() {
            return Ok(());
        }
        self.nodes[id]
            .attributes
            .entries
            .reserve_exact(attrs.len().min(128));
        for (local, value) in attrs {
            let name = local.clone();
            self.put_parser_attribute(id, name, local, value)?;
        }
        Ok(())
    }
    pub(super) fn parser_attribute(&mut self, id: NodeId, name: &str, value: &str) -> Result<()> {
        self.put_parser_attribute(id, name.into(), name.into(), value.into())
    }
    fn put_parser_attribute(
        &mut self,
        id: NodeId,
        name: String,
        local: String,
        value: String,
    ) -> Result<()> {
        if name.len() > 256 {
            return Err("attribute name limit exceeded".into());
        }
        self.put_attribute(
            id,
            Attribute {
                namespace: Namespace::None,
                prefix: None,
                local,
                name,
                value,
            },
            true,
        )
    }
    pub(super) fn put_attribute(
        &mut self,
        id: NodeId,
        attribute: Attribute,
        by_ns: bool,
    ) -> Result<()> {
        let old = self.nodes[id].attributes.entries.iter().position(|a| {
            if by_ns {
                a.namespace == attribute.namespace && a.local == attribute.local
            } else {
                a.name == attribute.name
            }
        });
        if old.is_none() && self.nodes[id].attributes.entries.len() >= 128 {
            return Err("attribute count limit exceeded".into());
        }
        let actual = old
            .map(|at| &self.nodes[id].attributes.entries[at])
            .unwrap_or(&attribute);
        let style_change = actual.namespace == Namespace::None && actual.local == "style";
        let none_ns = actual.namespace == Namespace::None;
        let is_id_or_form = none_ns && matches!(actual.local.as_str(), "id" | "form");
        let bytes = attribute.name.len() * 2
            + attribute.local.len()
            + attribute.prefix.as_ref().map_or(0, String::len)
            + attribute.namespace.uri().map_or(0, str::len)
            + attribute.value.len();
        if is_id_or_form {
            self.reserve_form_name_repairs(1, 0)?;
        }
        self.charge(bytes)?;
        self.observe_attribute(id, old, Some(&attribute));
        if style_change {
            self.style_changed(id);
        }
        let slot = if let Some(at) = old {
            self.nodes[id].attributes.entries[at].value = attribute.value;
            at
        } else {
            let at = self.nodes[id].attributes.entries.len();
            self.nodes[id].attributes.entries.push(attribute);
            at
        };
        if self.focused.is_some() {
            self.fix_focus();
        }
        if matches!(
            &self.nodes[id].kind,
            Kind::Element(tag) if self.nodes[id].namespace == Namespace::Html && matches!(tag.as_str(), "input" | "textarea")
        ) {
            self.fix_selection(id);
        }
        if none_ns {
            let attr_kind: Option<&'static str> =
                match self.nodes[id].attributes.entries[slot].local.as_str() {
                    "width" => Some("width"),
                    "height" => Some("height"),
                    "value" => Some("value"),
                    "form" => Some("form"),
                    "checked" => Some("checked"),
                    "type" => Some("type"),
                    "name" => Some("name"),
                    "selected" => Some("selected"),
                    "id" => Some("id"),
                    _ => None,
                };
            if let Some(name) = attr_kind {
                if matches!(name, "width" | "height") && self.is_html(id, "canvas") {
                    self.canvas_attribute_changed(id, name);
                }
                if matches!(
                    name,
                    "value" | "form" | "checked" | "type" | "name" | "selected"
                ) {
                    self.form_attribute_changed(id, name, old.is_none());
                }
                if is_id_or_form {
                    self.repair_form_names();
                }
            }
        }
        Ok(())
    }
    pub(super) fn valid_element_local(name: &str) -> bool {
        valid_local(name, false)
    }
    pub(super) fn valid_attribute_local(name: &str) -> bool {
        valid_local(name, true)
    }
}

impl Document {
    fn namespace_element(&self, id: NodeId) -> Option<NodeId> {
        let node = self.nodes.get(id)?;
        match node.kind {
            Kind::Element(_) => Some(id),
            Kind::Document => node
                .children
                .iter()
                .copied()
                .find(|&n| matches!(self.nodes[n].kind, Kind::Element(_))),
            Kind::Text(_) | Kind::Comment(_) | Kind::ProcessingInstruction(_) => node
                .parent
                .filter(|&id| matches!(self.nodes[id].kind, Kind::Element(_))),
            Kind::Fragment | Kind::Doctype(_) => None,
        }
    }
    pub fn lookup_namespace(&self, id: NodeId, prefix: &str) -> Option<String> {
        let mut current = self.namespace_element(id);
        while let Some(node) = current {
            if prefix == "xml" {
                return Namespace::Xml.uri().map(str::to_owned);
            }
            if prefix == "xmlns" {
                return Namespace::Xmlns.uri().map(str::to_owned);
            }
            let n = &self.nodes[node];
            if n.prefix.as_deref().unwrap_or("") == prefix
                && let Some(uri) = n.namespace.uri()
            {
                return Some(uri.into());
            }
            for a in &n.attributes.entries {
                if a.namespace == Namespace::Xmlns
                    && ((prefix.is_empty() && a.name == "xmlns")
                        || (a.prefix.as_deref() == Some("xmlns") && a.local == prefix))
                {
                    return (!a.value.is_empty()).then(|| a.value.clone());
                }
            }
            current = n
                .parent
                .filter(|&id| matches!(self.nodes[id].kind, Kind::Element(_)));
        }
        None
    }
    pub fn lookup_prefix(&self, id: NodeId, uri: &str) -> Option<String> {
        if uri.is_empty() {
            return None;
        }
        let mut current = self.namespace_element(id);
        while let Some(node) = current {
            let n = &self.nodes[node];
            if n.namespace.uri() == Some(uri)
                && let Some(prefix) = &n.prefix
            {
                return Some(prefix.clone());
            }
            for a in &n.attributes.entries {
                if a.namespace == Namespace::Xmlns
                    && a.prefix.as_deref() == Some("xmlns")
                    && a.value == uri
                {
                    return Some(a.local.clone());
                }
            }
            current = n
                .parent
                .filter(|&id| matches!(self.nodes[id].kind, Kind::Element(_)));
        }
        None
    }
}
