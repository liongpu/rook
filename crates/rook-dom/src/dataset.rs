//! Ordered, live custom-data names over the original attribute list.
use crate::{Attribute, Document, Namespace, NodeId, Result};
use std::collections::BTreeSet;

fn canonical(name: &str) -> bool {
    !name
        .as_bytes()
        .windows(2)
        .any(|b| b[0] == b'-' && b[1].is_ascii_lowercase())
}
fn attribute(name: &str) -> String {
    let mut result = String::from("data-");
    for ch in name.chars() {
        if ch.is_ascii_uppercase() {
            result.push('-');
            result.push(ch.to_ascii_lowercase());
        } else {
            result.push(ch);
        }
    }
    result
}
fn property(name: &str) -> Option<String> {
    let name = name.strip_prefix("data-")?;
    if name.bytes().any(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let mut chars = name.chars().peekable();
    let mut result = String::new();
    while let Some(ch) = chars.next() {
        if ch == '-' && chars.peek().is_some_and(char::is_ascii_lowercase) {
            result.push(chars.next().unwrap().to_ascii_uppercase());
        } else {
            result.push(ch);
        }
    }
    Some(result)
}
impl Document {
    pub fn dataset_element(&self, id: NodeId) -> Result<usize> {
        self.tag(id)?;
        let node = self.node(id)?;
        if !matches!(
            node.namespace,
            Namespace::Html | Namespace::Svg | Namespace::MathMl
        ) {
            return Err("Illegal dataset element receiver".into());
        }
        Ok(node.attributes.all().len())
    }
    pub fn dataset_names(&self, id: NodeId) -> Result<Vec<String>> {
        self.dataset_element(id)?;
        let mut seen = BTreeSet::new();
        Ok(self
            .node(id)?
            .attributes
            .all()
            .iter()
            .filter_map(|a| property(&a.name))
            .filter(|name| seen.insert(name.clone()))
            .collect())
    }
    pub fn dataset_get(&self, id: NodeId, name: &str) -> Result<Option<&str>> {
        self.dataset_element(id)?;
        if !canonical(name) || name.len() > 251 {
            return Ok(None);
        }
        let name = attribute(name);
        Ok(self
            .node(id)?
            .attributes
            .all()
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.value.as_str()))
    }
    pub fn dataset_set(&mut self, id: NodeId, name: &str, value: &str) -> Result<()> {
        self.dataset_element(id)?;
        if !canonical(name) {
            return Err(
                "SyntaxError: dataset key contains hyphen followed by ASCII lowercase".into(),
            );
        }
        let name = attribute(name);
        if name.len() > 256 {
            return Err("attribute name limit exceeded".into());
        }
        if !Self::valid_attribute_local(&name) {
            return Err("InvalidCharacterError: invalid dataset attribute name".into());
        }
        // The HTML dataset setter calls set-an-attribute-value in the null
        // namespace. This deliberately differs from qualified setAttribute.
        self.put_attribute(
            id,
            Attribute {
                namespace: Namespace::None,
                prefix: None,
                local: name.clone(),
                name,
                value: value.into(),
            },
            true,
        )
    }
    pub fn dataset_delete(&mut self, id: NodeId, name: &str) -> Result<()> {
        if self.dataset_get(id, name)?.is_some() {
            self.remove_attr(id, &attribute(name))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_use_ascii_mapping_and_original_order() {
        let mut d = Document::new();
        let e = d.element("div").unwrap();
        for (name, value) in [
            ("data-10", "a"),
            ("data-2", "b"),
            ("data-foo--bar", "c"),
            ("data-Ä", "d"),
            ("data-", "e"),
        ] {
            d.set_attr(e, name, value).unwrap();
        }
        d.set_attr_ns(e, "urn:owned", "data-X", "excluded").unwrap();
        assert_eq!(d.dataset_names(e).unwrap(), ["10", "2", "foo-Bar", "Ä", ""]);
        assert_eq!(d.dataset_get(e, "foo-Bar").unwrap(), Some("c"));
        assert_eq!(d.dataset_get(e, "foo--bar").unwrap(), None);
    }
    #[test]
    fn writes_deletes_and_failed_keys_preserve_native_attribute_state() {
        let mut d = Document::new();
        let e = d.element("div").unwrap();
        d.set_attr_ns(e, "urn:owned", "data-foo", "foreign")
            .unwrap();
        d.dataset_set(e, "foo", "updated").unwrap();
        assert_eq!(
            d.attr_ns(e, "urn:owned", "data-foo").unwrap(),
            Some("foreign")
        );
        assert_eq!(d.attr_ns(e, "", "data-foo").unwrap(), Some("updated"));
        let revision = d.revision();
        assert!(
            d.dataset_set(e, "invalid-key", "x")
                .unwrap_err()
                .starts_with("SyntaxError:")
        );
        assert_eq!(d.revision(), revision);
        d.dataset_delete(e, "not-supported").unwrap();
        assert_eq!(d.revision(), revision);
        d.dataset_delete(e, "foo").unwrap();
        assert_eq!(d.dataset_get(e, "foo").unwrap(), Some("updated"));
    }
    #[test]
    fn dataset_brand_is_html_svg_or_mathml_only() {
        let mut d = Document::new();
        for ns in [
            "http://www.w3.org/1999/xhtml",
            "http://www.w3.org/2000/svg",
            "http://www.w3.org/1998/Math/MathML",
        ] {
            let id = d.element_ns(ns, "node").unwrap();
            d.dataset_set(id, "nativeKey", "value").unwrap();
            assert_eq!(d.dataset_get(id, "nativeKey").unwrap(), Some("value"));
        }
        for ns in ["", "urn:owned"] {
            let id = d.element_ns(ns, "node").unwrap();
            assert!(d.dataset_names(id).is_err());
        }
        assert!(d.dataset_names(0).is_err());
    }
    #[test]
    fn highest_native_id_and_attribute_capacity_remain_bounded() {
        let mut d = Document::new();
        while d.len() < crate::MAX_NODES {
            d.element("i").unwrap();
        }
        let id = crate::MAX_NODES - 1;
        assert!(d.element("i").unwrap_err().contains("node limit"));
        assert_eq!(d.len(), crate::MAX_NODES);
        for i in 0..128 {
            d.dataset_set(id, &format!("field{i}"), "v").unwrap();
        }
        let revision = d.revision();
        assert!(
            d.dataset_set(id, "overflow", "v")
                .unwrap_err()
                .contains("attribute count")
        );
        assert_eq!(d.revision(), revision);
        assert_eq!(d.dataset_names(id).unwrap().len(), 128);
        d.dataset_set(id, "field0", "updated").unwrap();
        assert_eq!(d.dataset_get(id, "field0").unwrap(), Some("updated"));
        d.dataset_delete(id, "field1").unwrap();
        d.dataset_set(id, "replacement", "value").unwrap();
        assert_eq!(
            d.dataset_names(id).unwrap().last().map(String::as_str),
            Some("replacement")
        );
    }
}
