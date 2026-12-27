//! Iterative HTML serialization with an output bound and template-content traversal.
use crate::{Document, Kind, MAX_HTML_BYTES, NodeId, Result};
impl Document {
    pub(super) fn serialize_html(&self, root: NodeId, outer: bool) -> Result<String> {
        self.node(root)?;
        let mut output = String::new();
        let mut stack = Vec::new();
        if outer {
            stack.push((root, false, false));
        } else {
            let raw = self.nodes[root].namespace == crate::Namespace::Html
                && self.tag(root).is_ok_and(|tag| {
                    raw_text(tag) && (tag != "noscript" || self.scripting_enabled)
                });
            stack.extend(
                self.nodes[root]
                    .children
                    .iter()
                    .rev()
                    .map(|&id| (id, false, raw)),
            );
        }
        while let Some((id, closing, raw)) = stack.pop() {
            let node = &self.nodes[id];
            match &node.kind {
                Kind::Text(text) => {
                    if raw {
                        push(&mut output, text)?;
                    } else {
                        escape(&mut output, text, false)?;
                    }
                }
                Kind::ProcessingInstruction(data) => {
                    let (target, data) = data.as_ref();
                    push(&mut output, "<?")?;
                    push(&mut output, target)?;
                    push(&mut output, " ")?;
                    push(&mut output, data)?;
                    push(&mut output, "?>")?;
                }
                Kind::Comment(text) => {
                    push(&mut output, "<!--")?;
                    push(&mut output, text)?;
                    push(&mut output, "-->")?;
                }
                Kind::Doctype(d) => {
                    push(&mut output, "<!DOCTYPE ")?;
                    push(&mut output, &d.name)?;
                    push(&mut output, ">")?;
                }
                Kind::Document | Kind::Fragment => {
                    stack.extend(node.children.iter().rev().map(|&id| (id, false, false)))
                }
                Kind::Element(tag) => {
                    let serialized_tag = if matches!(
                        node.namespace,
                        crate::Namespace::Html | crate::Namespace::Svg | crate::Namespace::MathMl
                    ) {
                        std::borrow::Cow::Borrowed(tag.as_str())
                    } else {
                        std::borrow::Cow::Owned(self.qualified_name(id)?)
                    };
                    if closing {
                        push(&mut output, "</")?;
                        push(&mut output, &serialized_tag)?;
                        push(&mut output, ">")?;
                        continue;
                    }
                    push(&mut output, "<")?;
                    push(&mut output, &serialized_tag)?;
                    for attribute in node.attributes.all() {
                        push(&mut output, " ")?;
                        let name = match attribute.namespace {
                            crate::Namespace::None => {
                                std::borrow::Cow::Borrowed(attribute.local.as_str())
                            }
                            crate::Namespace::Xml => {
                                std::borrow::Cow::Owned(format!("xml:{}", attribute.local))
                            }
                            crate::Namespace::Xlink => {
                                std::borrow::Cow::Owned(format!("xlink:{}", attribute.local))
                            }
                            crate::Namespace::Xmlns => {
                                if attribute.local == "xmlns" {
                                    std::borrow::Cow::Borrowed("xmlns")
                                } else {
                                    std::borrow::Cow::Owned(format!("xmlns:{}", attribute.local))
                                }
                            }
                            _ => std::borrow::Cow::Borrowed(attribute.name.as_str()),
                        };
                        push(&mut output, &name)?;
                        push(&mut output, "=\"")?;
                        escape(&mut output, &attribute.value, true)?;
                        push(&mut output, "\"")?;
                    }
                    push(&mut output, ">")?;
                    if node.namespace == crate::Namespace::Html && crate::html::void_element(tag) {
                        continue;
                    }
                    stack.push((id, true, false));
                    let contents = node.template_content.unwrap_or(id);
                    stack.extend(self.nodes[contents].children.iter().rev().map(|&id| {
                        (
                            id,
                            false,
                            node.namespace == crate::Namespace::Html
                                && raw_text(tag)
                                && (tag != "noscript" || self.scripting_enabled),
                        )
                    }));
                }
            }
        }
        Ok(output)
    }
}
fn raw_text(tag: &str) -> bool {
    matches!(
        tag,
        "script" | "style" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext" | "noscript"
    )
}
fn push(output: &mut String, text: &str) -> Result<()> {
    if output.len().saturating_add(text.len()) > MAX_HTML_BYTES {
        return Err("HTML serialization limit exceeded".into());
    }
    output.push_str(text);
    Ok(())
}
fn escape(output: &mut String, text: &str, attribute: bool) -> Result<()> {
    for ch in text.chars() {
        match ch {
            '&' => push(output, "&amp;")?,
            '\u{a0}' => push(output, "&nbsp;")?,
            '<' => push(output, "&lt;")?,
            '>' => push(output, "&gt;")?,
            '"' if attribute => push(output, "&quot;")?,
            _ => {
                let mut buf = [0u8; 4];
                push(output, ch.encode_utf8(&mut buf))?;
            }
        }
    }
    Ok(())
}
