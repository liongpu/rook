use super::{Document, Kind, Namespace, Node, NodeId, Result, Selection};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_ELEMENTS: usize = 512;
const MAX_ELEMENT_WIRE_BYTES: usize = 112 * 1024;
const MAX_TEXT_BYTES: usize = 64 * 1024;
const MAX_TEXT_WIRE_BYTES: usize = 256 * 1024;
const MAX_NODE_TEXT_SCAN_BYTES: usize = 16 * 1024;
const MAX_NODE_TEXT_SCALARS: usize = 160;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotNode {
    pub id: NodeId,
    pub namespace: Option<String>,
    pub tag: String,
    pub text: String,
    pub attributes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_field: Option<ContactField>,
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Selection>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub focused: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub title: String,
    pub text: String,
    pub nodes: Vec<SnapshotNode>,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub title_truncated: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub text_truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
}

impl Document {
    pub fn snapshot(&self) -> Result<Snapshot> {
        self.snapshot_at(0)
    }

    pub fn snapshot_at(&self, offset: usize) -> Result<Snapshot> {
        let mut title = self.title();
        let title_truncated = title.len() > 4096;
        title.truncate(title.floor_char_boundary(4096));
        let body = self
            .descendant_ids(0)
            .find(|&id| self.is_html(id, "body"))
            .unwrap_or(0);
        let hidden = std::iter::successors(Some(body), |&id| self.nodes[id].parent)
            .any(|id| excluded(&self.nodes[id]));
        let mut stack = Vec::new();
        if !hidden {
            stack.extend(self.nodes[body].children.iter().rev().copied());
        }
        let mut nodes = Vec::new();
        let mut index = 0;
        let mut wire_bytes = 0;
        let mut next_offset = None;
        while let Some(id) = stack.pop() {
            let node = &self.nodes[id];
            if excluded(node) {
                continue;
            }
            stack.extend(node.children.iter().rev());
            let Kind::Element(tag) = &node.kind else {
                continue;
            };
            if !snapshot_candidate(node, tag) {
                continue;
            }
            if index >= offset {
                if nodes.len() == MAX_ELEMENTS {
                    next_offset = Some(index);
                    break;
                }
                let item = self.snapshot_node(id, tag)?;
                let bytes = serde_json::to_vec(&item).map_err(|error| error.to_string())?;
                // Include JSON-in-text escaping. The agent adds a separately
                // bounded reference and framing overhead to every node.
                let size = bytes.len()
                    + bytes
                        .iter()
                        .filter(|&&byte| matches!(byte, b'"' | b'\\'))
                        .count()
                    + 1;
                if wire_bytes + size > MAX_ELEMENT_WIRE_BYTES {
                    if nodes.is_empty() {
                        return Err("snapshot element exceeds wire budget".into());
                    }
                    next_offset = Some(index);
                    break;
                }
                wire_bytes += size;
                nodes.push(item);
            }
            index += 1;
        }
        if offset != 0 && nodes.is_empty() {
            return Err("invalid snapshot offset".into());
        }
        let (text, text_truncated) = if offset == 0 && !hidden {
            self.snapshot_text(body, MAX_TEXT_BYTES, MAX_TEXT_WIRE_BYTES, usize::MAX)
        } else {
            (String::new(), false)
        };
        Ok(Snapshot {
            title,
            text,
            nodes,
            warnings: self.warnings.clone(),
            title_truncated,
            text_truncated,
            next_offset,
        })
    }

    fn snapshot_node(&self, id: NodeId, tag: &str) -> Result<SnapshotNode> {
        let node = &self.nodes[id];
        let (text, _) = self.snapshot_text(id, usize::MAX, usize::MAX, MAX_NODE_TEXT_SCALARS);
        let attributes: BTreeMap<String, String> = node
            .attributes
            .entries
            .iter()
            .filter(|a| a.namespace == Namespace::None)
            .map(|a| (&a.name, &a.value))
            .filter(|(k, _)| {
                (node.namespace == Namespace::Html && tag == "iframe" && k.as_str() == "title")
                    || matches!(
                        k.as_str(),
                        "id" | "class"
                            | "name"
                            | "type"
                            | "href"
                            | "role"
                            | "aria-label"
                            | "placeholder"
                            | "for"
                            | "disabled"
                            | "hidden"
                    )
            })
            .map(|(k, v)| (k.clone(), v.chars().take(512).collect()))
            .collect();
        let value = if node.namespace == Namespace::Html
            && matches!(tag, "input" | "textarea" | "select")
        {
            Some(
                if self
                    .attr_ns(id, "", "type")?
                    .is_some_and(|value| value.eq_ignore_ascii_case("password"))
                {
                    "<redacted>".into()
                } else {
                    self.value(id)?.chars().take(1024).collect()
                },
            )
        } else {
            None
        };
        Ok(SnapshotNode {
            id,
            namespace: node.namespace.uri().map(str::to_owned),
            tag: tag.to_owned(),
            text,
            attributes,
            contact_field: self.contact_field(id),
            value,
            selection: if self
                .attr_ns(id, "", "type")?
                .is_some_and(|v| v.eq_ignore_ascii_case("password"))
            {
                None
            } else {
                self.selection(id)?
            },
            focused: self.focused() == Some(id),
            checked: if self.is_html(id, "input")
                && matches!(self.input_type(id).as_str(), "checkbox" | "radio")
            {
                Some(self.checked(id)?)
            } else {
                None
            },
        })
    }

    pub(super) fn snapshot_text(
        &self,
        root: NodeId,
        byte_limit: usize,
        wire_limit: usize,
        scalar_limit: usize,
    ) -> (String, bool) {
        let mut output = String::new();
        let mut stack = vec![(root, false)];
        let mut space = false;
        let mut scalars = 0;
        let mut wire_bytes = 0;
        // Nested candidates can share the same long whitespace-only subtree.
        // Bound the amount of raw text that each snippet scans.
        let scan_limit = if scalar_limit == MAX_NODE_TEXT_SCALARS {
            MAX_NODE_TEXT_SCAN_BYTES
        } else {
            usize::MAX
        };
        let mut scanned = 0;
        while let Some((id, exit)) = stack.pop() {
            let node = &self.nodes[id];
            if excluded(node) {
                continue;
            }
            let block = node.namespace == Namespace::Html
                && matches!(&node.kind, Kind::Element(tag) if matches!(tag.as_str(),
                    "div" | "p" | "br" | "li" | "ul" | "ol" | "section" | "article" |
                    "header" | "footer" | "main" | "tr" | "td" | "h1" | "h2" | "h3" |
                    "h4" | "h5" | "h6"));
            if block {
                space = !output.is_empty();
            }
            if exit {
                continue;
            }
            if let Kind::Text(text) = &node.kind {
                if text.is_ascii() {
                    let bytes = text.as_bytes();
                    let mut pos = 0;
                    while pos < bytes.len() {
                        let b = bytes[pos];
                        if scanned + pos + 1 > scan_limit {
                            return (output, true);
                        }
                        if matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
                            space = !output.is_empty();
                            pos += 1;
                            continue;
                        }
                        // Fast slice for runs of plain printable ASCII without quotes/backslashes.
                        if (0x21..=0x7e).contains(&b) && b != b'"' && b != b'\\' {
                            let separator = usize::from(space);
                            let max_scan = scan_limit.saturating_sub(scanned + pos);
                            let max_out = byte_limit.saturating_sub(output.len() + separator);
                            let max_wire = wire_limit.saturating_sub(wire_bytes + separator);
                            let max_sc = scalar_limit.saturating_sub(scalars + separator);
                            let avail = max_scan.min(max_out).min(max_wire).min(max_sc);
                            if avail == 0 {
                                if space && scalars + 1 == scalar_limit {
                                    output.push(' ');
                                }
                                return (output, true);
                            }
                            let run_start = pos;
                            let run_limit = (pos + avail).min(bytes.len());
                            pos += 1;
                            while pos < run_limit {
                                let nb = bytes[pos];
                                if (0x21..=0x7e).contains(&nb) && nb != b'"' && nb != b'\\' {
                                    pos += 1;
                                } else {
                                    break;
                                }
                            }
                            if space {
                                output.push(' ');
                                space = false;
                            }
                            let count = pos - run_start;
                            output.push_str(&text[run_start..pos]);
                            scalars += separator + count;
                            wire_bytes += separator + count;
                            continue;
                        }
                        let separator = usize::from(space);
                        let encoded = match b {
                            b'"' | b'\\' => 4,
                            0x08 => 3,
                            0x00..=0x1f => 7,
                            _ => 1,
                        };
                        if output.len() + separator + 1 > byte_limit
                            || wire_bytes + separator + encoded > wire_limit
                            || scalars + separator + 1 > scalar_limit
                        {
                            if space && scalars + 1 == scalar_limit {
                                output.push(' ');
                            }
                            return (output, true);
                        }
                        if space {
                            output.push(' ');
                            space = false;
                        }
                        output.push(b as char);
                        scalars += separator + 1;
                        wire_bytes += separator + encoded;
                        pos += 1;
                    }
                    scanned += text.len();
                    continue;
                }
                for (index, ch) in text.char_indices() {
                    if scanned + index + ch.len_utf8() > scan_limit {
                        return (output, true);
                    }
                    if ch.is_whitespace() {
                        space = !output.is_empty();
                        continue;
                    }
                    let separator = usize::from(space);
                    let encoded = match ch {
                        '"' | '\\' => 4,
                        '\u{0008}' => 3,
                        '\u{0000}'..='\u{001f}' => 7,
                        _ => ch.len_utf8(),
                    };
                    if output.len() + separator + ch.len_utf8() > byte_limit
                        || wire_bytes + separator + encoded > wire_limit
                        || scalars + separator + 1 > scalar_limit
                    {
                        if space && scalars + 1 == scalar_limit {
                            output.push(' ');
                        }
                        return (output, true);
                    }
                    if space {
                        output.push(' ');
                        space = false;
                    }
                    output.push(ch);
                    scalars += separator + 1;
                    wire_bytes += separator + encoded;
                }
                scanned += text.len();
            } else {
                if block {
                    stack.push((id, true));
                }
                stack.extend(node.children.iter().rev().map(|&child| (child, false)));
            }
        }
        (output, false)
    }
}

fn excluded(node: &Node) -> bool {
    (node.namespace == Namespace::Html
        && (node.attributes.contains_key("hidden")
            || matches!(&node.kind, Kind::Element(tag) if matches!(tag.as_str(), "script" | "style" | "template" | "head"))))
        || (node.namespace == Namespace::Svg
            && matches!(&node.kind, Kind::Element(tag) if matches!(tag.as_str(), "script" | "style")))
}

fn snapshot_candidate(node: &Node, tag: &str) -> bool {
    !matches!(tag, "script" | "style" | "template")
        && ((node.namespace == Namespace::Html && tag == "iframe")
            || matches!(
                tag,
                "a" | "label"
                    | "button"
                    | "input"
                    | "textarea"
                    | "select"
                    | "option"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
            )
            || node
                .attributes
                .keys()
                .any(|key| matches!(key.as_str(), "id" | "role" | "onclick")))
}

/// A narrow hint for client-mediated profile entry. Never infer a field
/// from a page label, placeholder, name or an agent-supplied description.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ContactField {
    Name,
    GivenName,
    FamilyName,
    Email,
    Organization,
    Tel,
}

impl Document {
    pub fn contact_field(&self, id: NodeId) -> Option<ContactField> {
        if !self.is_html(id, "input") || self.attr_ns(id, "", "readonly").ok()?.is_some() {
            return None;
        }
        let hint = self.attr_ns(id, "", "autocomplete").ok()??;
        let kind = self.attr_ns(id, "", "type").ok()?.unwrap_or("text");
        if hint.len() > 32 || kind.len() > 16 || !self.action_available(id) {
            return None;
        }
        match (
            kind.to_ascii_lowercase().as_str(),
            hint.to_ascii_lowercase().as_str(),
        ) {
            ("text", "name") => Some(ContactField::Name),
            ("text", "given-name") => Some(ContactField::GivenName),
            ("text", "family-name") => Some(ContactField::FamilyName),
            ("email" | "text", "email") => Some(ContactField::Email),
            ("text", "organization") => Some(ContactField::Organization),
            ("tel" | "text", "tel") => Some(ContactField::Tel),
            _ => None,
        }
    }
}
