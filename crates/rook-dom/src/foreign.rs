//! Shared foreign-content decisions for the incremental document and fragment builders.
use crate::{Attribute, Document, Namespace, Node, NodeId, Result, Token};
use std::collections::BTreeMap;
#[derive(Clone)]
pub(super) struct Context {
    pub local: String,
    pub namespace: Namespace,
    html_encoding: bool,
}
impl Context {
    pub fn html(local: &str) -> Self {
        Self {
            local: local.into(),
            namespace: Namespace::Html,
            html_encoding: false,
        }
    }
    pub fn node(node: &Node) -> Self {
        Self {
            local: match &node.kind {
                crate::Kind::Element(tag) => tag.clone(),
                _ => "body".into(),
            },
            namespace: node.namespace.clone(),
            html_encoding: node.attributes.get("encoding").is_some_and(|v| {
                v.eq_ignore_ascii_case("text/html")
                    || v.eq_ignore_ascii_case("application/xhtml+xml")
            }),
        }
    }
    pub fn html_integration(&self) -> bool {
        (self.namespace == Namespace::Svg
            && matches!(self.local.as_str(), "foreignObject" | "desc" | "title"))
            || (self.namespace == Namespace::MathMl
                && self.local == "annotation-xml"
                && self.html_encoding)
    }
    pub fn math_text(&self) -> bool {
        self.namespace == Namespace::MathMl
            && matches!(self.local.as_str(), "mi" | "mo" | "mn" | "ms" | "mtext")
    }
    pub fn foreign(&self, token: &Token) -> bool {
        if self.namespace == Namespace::Html {
            return false;
        }
        match token {
            Token::Start { name, .. } => {
                !(self.html_integration()
                    || (self.math_text() && !matches!(name.as_str(), "mglyph" | "malignmark"))
                    || (self.namespace == Namespace::MathMl
                        && self.local == "annotation-xml"
                        && name == "svg"))
            }
            Token::Text(_) => !self.html_integration() && !self.math_text(),
            _ => true,
        }
    }
    pub fn breakout(&self) -> bool {
        self.namespace == Namespace::Html || self.html_integration() || self.math_text()
    }
}
pub(super) fn breakout(token: &Token) -> bool {
    match token {
        Token::Start { name, attrs, .. } => {
            matches!(
                name.as_str(),
                "b" | "big"
                    | "blockquote"
                    | "body"
                    | "br"
                    | "center"
                    | "code"
                    | "dd"
                    | "div"
                    | "dl"
                    | "dt"
                    | "em"
                    | "embed"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
                    | "head"
                    | "hr"
                    | "i"
                    | "img"
                    | "li"
                    | "listing"
                    | "menu"
                    | "meta"
                    | "nobr"
                    | "ol"
                    | "p"
                    | "pre"
                    | "ruby"
                    | "s"
                    | "small"
                    | "span"
                    | "strong"
                    | "strike"
                    | "sub"
                    | "sup"
                    | "table"
                    | "tt"
                    | "u"
                    | "ul"
                    | "var"
            ) || (name == "font"
                && ["color", "face", "size"]
                    .iter()
                    .any(|n| attrs.contains_key(*n)))
        }
        Token::End(name) => matches!(name.as_str(), "br" | "p"),
        _ => false,
    }
}
const SVG_TAGS: &str = "altGlyph altGlyphDef altGlyphItem animateColor animateMotion animateTransform clipPath feBlend feColorMatrix feComponentTransfer feComposite feConvolveMatrix feDiffuseLighting feDisplacementMap feDistantLight feDropShadow feFlood feFuncA feFuncB feFuncG feFuncR feGaussianBlur feImage feMerge feMergeNode feMorphology feOffset fePointLight feSpecularLighting feSpotLight feTile feTurbulence foreignObject glyphRef linearGradient radialGradient textPath";
const SVG_ATTRS: &str = "attributeName attributeType baseFrequency baseProfile calcMode clipPathUnits diffuseConstant edgeMode filterUnits glyphRef gradientTransform gradientUnits kernelMatrix kernelUnitLength keyPoints keySplines keyTimes lengthAdjust limitingConeAngle markerHeight markerUnits markerWidth maskContentUnits maskUnits numOctaves pathLength patternContentUnits patternTransform patternUnits pointsAtX pointsAtY pointsAtZ preserveAlpha preserveAspectRatio primitiveUnits refX refY repeatCount repeatDur requiredExtensions requiredFeatures specularConstant specularExponent spreadMethod startOffset stdDeviation stitchTiles surfaceScale systemLanguage tableValues targetX targetY textLength viewBox viewTarget xChannelSelector yChannelSelector zoomAndPan";
fn adjusted<'a>(names: &'a str, name: &'a str) -> &'a str {
    names
        .split_ascii_whitespace()
        .find(|candidate| candidate.eq_ignore_ascii_case(name))
        .unwrap_or(name)
}
impl Document {
    pub(super) fn foreign_element(
        &mut self,
        ns: Namespace,
        name: &str,
        attrs: &BTreeMap<String, String>,
        order: &[String],
    ) -> Result<NodeId> {
        let name = if ns == Namespace::Svg {
            adjusted(SVG_TAGS, name)
        } else {
            name
        };
        let id = self.make_element(ns.clone(), None, name.into())?;
        for original in order {
            let name = if ns == Namespace::Svg {
                adjusted(SVG_ATTRS, original)
            } else if ns == Namespace::MathMl && original == "definitionurl" {
                "definitionURL"
            } else {
                original
            };
            let (attribute_ns, prefix, local) = match name {
                "xlink:actuate" | "xlink:arcrole" | "xlink:href" | "xlink:role" | "xlink:show"
                | "xlink:title" | "xlink:type" => {
                    (Namespace::Xlink, Some("xlink".into()), name[6..].into())
                }
                "xml:lang" | "xml:space" => (Namespace::Xml, Some("xml".into()), name[4..].into()),
                "xmlns" => (Namespace::Xmlns, None, "xmlns".into()),
                "xmlns:xlink" => (Namespace::Xmlns, Some("xmlns".into()), "xlink".into()),
                _ => (Namespace::None, None, name.into()),
            };
            self.put_attribute(
                id,
                Attribute {
                    namespace: attribute_ns,
                    prefix,
                    local,
                    name: name.into(),
                    value: attrs[original].clone(),
                },
                true,
            )?;
        }
        Ok(id)
    }
    pub fn parser_foreign(&self) -> bool {
        self.stack.last().is_some_and(|&id| {
            matches!(self.nodes[id].kind, crate::Kind::Element(_))
                && self.nodes[id].namespace != Namespace::Html
        })
    }
    pub fn configure_parser(&self, parser: &mut crate::Parser, start: Option<&str>) {
        let current = &self.nodes[*self.stack.last().unwrap()];
        if start.is_some_and(|name| {
            matches!(name, "pre" | "listing" | "textarea")
                && current.namespace == Namespace::Html
                && self.tag(*self.stack.last().unwrap()).ok() == Some(name)
        }) {
            parser.ignore_next_lf();
        }
        parser.configure_context(
            matches!(current.kind, crate::Kind::Element(_)) && current.namespace != Namespace::Html,
            start.is_none_or(|name| {
                current.namespace == Namespace::Html
                    && (name != "noscript" || self.scripting_enabled)
                    && self.tag(*self.stack.last().unwrap()).ok() == Some(name)
            }),
        );
    }
    // None means delegate to the existing HTML builder; Some contains any
    // completed foreign script (currently reported unsupported by the host).
    pub(super) fn push_foreign(&mut self, token: &Token) -> Result<Option<Option<NodeId>>> {
        let current = *self.stack.last().unwrap();
        if self.nodes[current].namespace == Namespace::Html {
            return Ok(None);
        }
        let context = Context::node(&self.nodes[current]);
        if !context.foreign(token) {
            return Ok(None);
        }
        if breakout(token) {
            while self.stack.len() > 1
                && !Context::node(&self.nodes[*self.stack.last().unwrap()]).breakout()
            {
                self.stack.pop();
            }
            return Ok(None);
        }
        match token {
            Token::Start {
                name,
                attrs,
                order,
                self_closing,
                ..
            } => {
                let id = self.foreign_element(context.namespace, name, attrs, order)?;
                self.append(current, id)?;
                if !self_closing {
                    if self.stack.len() >= crate::MAX_DEPTH - 2 {
                        return Err("parser depth limit exceeded".into());
                    }
                    self.stack.push(id);
                }
                return Ok(Some(if *self_closing && name == "script" {
                    Some(id)
                } else {
                    None
                }));
            }
            Token::End(name) => {
                for at in (1..self.stack.len()).rev() {
                    let id = self.stack[at];
                    // An HTML ancestor must dispatch through its insertion mode;
                    // directly popping it here leaves table/cell state stale.
                    if self.nodes[id].namespace == Namespace::Html {
                        return Ok(None);
                    }
                    if self.tag(id).is_ok_and(|tag| tag.eq_ignore_ascii_case(name)) {
                        self.stack.truncate(at);
                        return Ok(Some(if name == "script" { Some(id) } else { None }));
                    }
                }
            }
            Token::Text(text) => {
                self.append_text_token(current, &text.replace('\0', "\u{fffd}"))?
            }
            Token::ProcessingInstruction(t, d) => {
                let n = self.processing_instruction(t, d)?;
                self.append(current, n)?;
            }
            Token::Comment(text) => {
                let id = self.comment(text)?;
                self.append(current, id)?;
            }
            Token::Doctype(_) => {}
        }
        Ok(Some(None))
    }
}
