//! Native identity, live-view reads and independent per-document lifetime bounds.
use crate::dom::Host;
use rook_dom::{Document, Namespace, NodeId};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

type LabelIndex = (u64, u64, NodeId, BTreeMap<NodeId, Vec<NodeId>>);

#[derive(Default)]
pub(crate) struct Collections {
    objects: usize,
    items: usize,
    visits: usize,
    query_bytes: usize,
    labels: Option<LabelIndex>,
}
impl Collections {
    fn visit(&mut self, count: usize) -> Result<(), String> {
        self.visits = self.visits.saturating_add(count);
        if self.visits > 4 * 1024 * 1024 {
            return Err("DOM collection traversal budget exceeded".into());
        }
        Ok(())
    }
    fn create(&mut self, items: usize, query_bytes: usize) -> Result<(), String> {
        self.query_bytes = self.query_bytes.saturating_add(query_bytes);
        if self.query_bytes > 4 * 1024 * 1024 {
            return Err("DOM collection query budget exceeded".into());
        }
        self.objects += 1;
        self.items = self.items.saturating_add(items);
        if self.objects > 16_384 || self.items > 1024 * 1024 {
            return Err("DOM collection allocation budget exceeded".into());
        }
        Ok(())
    }
    fn labels(&mut self, doc: &Document, id: NodeId) -> Result<Vec<NodeId>, String> {
        if !doc.labelable(id) {
            return Ok(Vec::new());
        }
        let key = (doc.identity(), doc.revision(), doc.collection_root(id)?);
        if !self.labels.as_ref().is_some_and(|x| (x.0, x.1, x.2) == key) {
            let (index, visits) = doc.label_index(id)?;
            self.visit(visits)?;
            self.labels = Some((key.0, key.1, key.2, index));
        }
        Ok(self
            .labels
            .as_ref()
            .and_then(|x| x.3.get(&id))
            .cloned()
            .unwrap_or_default())
    }
}

fn class_matches(wanted: &BTreeSet<&str>, actual: &str, quirks: bool) -> bool {
    if wanted.is_empty() || actual.is_empty() {
        return false;
    }
    // Scan borrowed tokens for short queries. Bound the number of scans even
    // if both the page and the query contain thousands of distinct classes.
    if wanted.len() <= 4 {
        return wanted.iter().all(|name| {
            actual.split_ascii_whitespace().any(|token| {
                if quirks {
                    token.eq_ignore_ascii_case(name)
                } else {
                    token == *name
                }
            })
        });
    }
    let folded = if quirks {
        Cow::Owned(actual.to_ascii_lowercase())
    } else {
        Cow::Borrowed(actual)
    };
    wanted.is_subset(&folded.split_ascii_whitespace().collect())
}

fn qualified_tag_matches(prefix: Option<&str>, tag: &str, query: &str) -> bool {
    match prefix {
        None => tag == query,
        Some(prefix) => {
            query
                .strip_prefix(prefix)
                .and_then(|suffix| suffix.strip_prefix(':'))
                == Some(tag)
        }
    }
}

pub(super) fn operation(
    host: &mut Host,
    op: &str,
    id: NodeId,
    kind: &str,
    query: &str,
) -> Result<Value, String> {
    let doc = &host.document;
    match op {
        "collection_version" => return Ok(json!(format!("{}:{}", doc.identity(), doc.revision()))),
        "collection_form_version" => {
            doc.require_form(id)?;
            return Ok(json!(format!(
                "{}:{}:{}",
                doc.identity(),
                doc.revision(),
                doc.form_names_epoch()
            )));
        }
        "collection_form_snapshot" => {
            host.collections.visit(doc.len())?;
            let ids = doc.form_controls(id)?;
            let names = host.document.form_supported_names(id)?;
            let doc = &host.document;
            return Ok(
                json!({"ids":ids,"names":names,"version":format!("{}:{}:{}",doc.identity(),doc.revision(),doc.form_names_epoch())}),
            );
        }
        "collection_form_named" => {
            host.collections.visit(doc.len())?;
            let (ids, source) = host.document.form_named_property(id, kind)?;
            return Ok(json!({"ids":ids,"source":source}));
        }
        "collection_create" => {
            host.collections.create(
                kind.parse().map_err(|_| "invalid collection size")?,
                query.encode_utf16().count().saturating_mul(2),
            )?;
            return Ok(Value::Null);
        }
        "collection_labels_supported" => return Ok(json!(doc.labelable(id))),
        "collection_radio_value" => {
            host.collections.visit(doc.len())?;
            return Ok(json!(doc.radio_list_value(id, kind)?));
        }
        "collection_radio_set" => {
            host.collections.visit(doc.len())?;
            host.document.set_radio_list_value(id, kind, query)?;
            return Ok(Value::Null);
        }
        _ if op != "collection_read" => return Err("unknown collection operation".into()),
        _ => {}
    }
    let children = &doc.node(id)?.children;
    let ids: Vec<NodeId> = match kind {
        "childNodes" => children.clone(),
        "children" | "elementIds" | "namedChildren" => children
            .iter()
            .copied()
            .filter(|&n| doc.tag(n).is_ok())
            .collect(),
        "labels" => host.collections.labels(doc, id)?,
        "forms" | "namedForms" => {
            if !matches!(doc.node(id)?.kind, rook_dom::Kind::Document) {
                return Err("Illegal Document receiver".into());
            }
            host.collections.visit(doc.len())?;
            doc.tree_order(id)
                .into_iter()
                .filter(|&n| doc.is_html(n, "form"))
                .collect()
        }
        "controls" | "namedControls" => {
            host.collections.visit(doc.len())?;
            doc.form_controls(id)?
        }
        "namedFormElements" => {
            host.collections.visit(doc.len())?;
            doc.form_name_candidates(id)?
        }
        "formNamedControls" => {
            host.collections.visit(doc.len())?;
            doc.named_controls(id, query)?
        }
        "formNamedImages" => {
            host.collections.visit(doc.len())?;
            doc.form_images_named(id, query)?
        }
        "tag" | "tagNS" | "class" | "name" => {
            if !matches!(
                doc.node(id)?.kind,
                rook_dom::Kind::Document | rook_dom::Kind::Element(_)
            ) || (kind == "name" && !matches!(doc.node(id)?.kind, rook_dom::Kind::Document))
            {
                return Err("Illegal descendant collection receiver".into());
            }
            host.collections.visit(doc.len())?;
            let ns: Option<(Option<String>, String)> = if kind == "tagNS" {
                Some(
                    serde_json::from_str::<(Option<String>, String)>(query)
                        .map_err(|_| "invalid namespace collection query")?,
                )
            } else {
                None
            };
            let quirks = kind == "class"
                && doc
                    .document_metadata(doc.node_document(id)?)?
                    .map(|m| m.mode)
                    .unwrap_or(doc.mode())
                    == rook_dom::Mode::Quirks;
            let class_query = if quirks {
                Cow::Owned(query.to_ascii_lowercase())
            } else if kind == "class" {
                Cow::Borrowed(query)
            } else {
                Cow::Borrowed("")
            };
            let classes = class_query.split_ascii_whitespace().collect();
            let lower_query = if kind == "tag" {
                query.to_ascii_lowercase()
            } else {
                String::new()
            };
            doc.descendant_ids(id)
                .filter(|&n| {
                    let Ok(node) = doc.node(n) else { return false };
                    let rook_dom::Kind::Element(tag) = &node.kind else {
                        return false;
                    };
                    match kind {
                        "tag" => {
                            query == "*"
                                || qualified_tag_matches(
                                    node.prefix.as_deref(),
                                    tag,
                                    if node.namespace == Namespace::Html {
                                        lower_query.as_str()
                                    } else {
                                        query
                                    },
                                )
                        }
                        "tagNS" => {
                            let (uri, local) = ns.as_ref().unwrap();
                            (uri.as_deref() == Some("*")
                                || node.namespace.uri().unwrap_or("")
                                    == uri.as_deref().unwrap_or(""))
                                && (local == "*" || tag == local)
                        }
                        "class" => doc
                            .attr_ns(n, "", "class")
                            .ok()
                            .flatten()
                            .is_some_and(|actual| class_matches(&classes, actual, quirks)),
                        "name" => {
                            node.namespace == Namespace::Html
                                && doc.attr_ns(n, "", "name").ok().flatten() == Some(query)
                        }
                        _ => false,
                    }
                })
                .collect()
        }
        "formNamed" => {
            host.collections.visit(doc.len())?;
            doc.named_form_elements(id, query)?
        }
        "radio" => {
            host.collections.visit(doc.len())?;
            doc.named_controls(id, query)?
        }
        "options" | "namedOptions" => {
            doc.require_select(id)?;
            host.collections.visit(doc.len())?;
            doc.options(id)
        }
        "selectedOptions" | "namedSelectedOptions" => {
            doc.require_select(id)?;
            host.collections.visit(doc.len())?;
            doc.selected_options(id)
        }
        _ => return Err("unknown DOM collection kind".into()),
    };
    host.collections.visit(children.len() + ids.len())?;
    let mut names: Vec<(String, Vec<NodeId>)> = Vec::new();
    if matches!(
        kind,
        "namedChildren"
            | "namedForms"
            | "namedControls"
            | "namedOptions"
            | "namedSelectedOptions"
            | "namedFormElements"
            | "tag"
            | "tagNS"
            | "class"
    ) {
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        let mut bytes = 0usize;
        for &n in &ids {
            for attr in ["id", "name"] {
                if attr == "name" && doc.node(n)?.namespace != Namespace::Html {
                    continue;
                }
                if let Some(value) = doc.attr_ns(n, "", attr)?
                    && !value.is_empty()
                {
                    if let Some(&at) = seen.get(value) {
                        if kind == "namedControls" && names[at].1.last() != Some(&n) {
                            names[at].1.push(n);
                        }
                    } else {
                        bytes = bytes.saturating_add(value.len());
                        if bytes > 128 * 1024 {
                            return Err("DOM collection names budget exceeded".into());
                        }
                        seen.insert(value, names.len());
                        names.push((value.into(), vec![n]));
                    }
                }
            }
        }
    }
    Ok(json!({"version":format!("{}:{}",doc.identity(),doc.revision()),"ids":ids,"names":names}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn class_scans_agree_with_token_sets_across_the_cutoff() {
        for quirks in [false, true] {
            let fold = |s: &str| {
                if quirks {
                    s.to_ascii_lowercase()
                } else {
                    s.to_owned()
                }
            };
            for query in [
                "",
                "a",
                "a A a",
                "a b c d",
                "a b c d e",
                "É ß",
                "a\u{a0}b",
                "a\u{b}b",
            ] {
                let query = fold(query);
                let wanted: BTreeSet<_> = query.split_ascii_whitespace().collect();
                for actual in [
                    "",
                    "a",
                    "A a",
                    "b A",
                    "D\ta\nc\x0cb",
                    "e D C a b a",
                    "a\u{a0}b",
                    "É ß",
                    "é ß",
                    "a\u{b}b",
                ] {
                    let normalized = fold(actual);
                    let tokens = normalized.split_ascii_whitespace().collect();
                    assert_eq!(
                        class_matches(&wanted, actual, quirks),
                        !wanted.is_empty() && wanted.is_subset(&tokens),
                        "{query:?}, {actual:?}, quirks={quirks}"
                    );
                }
            }
        }
    }

    #[test]
    fn tag_prefix_requires_exact_spelling_and_separator() {
        for prefix in [None, Some("x"), Some("xx"), Some("α")] {
            for tag in ["item", "Item", "α"] {
                let qualified = prefix.map_or_else(|| tag.to_string(), |p| format!("{p}:{tag}"));
                for query in [
                    "item", "Item", "xitem", "x:item", "xx:item", "x:Item", "α:α", "α:item",
                ] {
                    assert_eq!(
                        qualified_tag_matches(prefix, tag, query),
                        qualified == query
                    );
                }
            }
        }
    }

    #[test]
    fn native_label_index_is_reused_then_invalidated_by_mutation() {
        let mut d = Document::parse("<label id=l for=x></label><input id=x><input id=y>").unwrap();
        let x = d.query(0, "#x").unwrap()[0];
        let y = d.query(0, "#y").unwrap()[0];
        let l = d.query(0, "#l").unwrap()[0];
        let mut c = Collections::default();
        assert_eq!(c.labels(&d, x).unwrap(), vec![l]);
        let work = c.visits;
        assert!(c.labels(&d, y).unwrap().is_empty());
        assert_eq!(c.visits, work);
        d.set_attr_ns(l, "", "for", "y").unwrap();
        assert!(c.labels(&d, x).unwrap().is_empty());
        assert_eq!(c.labels(&d, y).unwrap(), vec![l]);
        assert!(c.visits > work);
    }
}
