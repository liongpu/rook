use crate::{Namespace, Node, Result};
use rook_css::{Kind, Token};
use std::{iter::Peekable, slice::Iter};

#[derive(Debug)]
pub(super) struct AttributeTest {
    name: String,
    html_name: String,
    any_namespace: bool,
    comparison: Option<Box<Comparison>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operator {
    Equal,
    Word,
    Dash,
    Prefix,
    Suffix,
    Substring,
}

#[derive(Debug)]
enum Case {
    Default,
    Insensitive,
    Sensitive,
}

#[derive(Debug)]
struct Comparison {
    operator: Operator,
    case: Case,
    html_caseless: bool,
    value: String,
    folded_prefixes: Vec<usize>,
}

impl AttributeTest {
    pub(super) fn heap_bytes(&self) -> usize {
        self.name.capacity()
            + self.html_name.capacity()
            + self.comparison.as_ref().map_or(0, |c| {
                size_of::<Comparison>()
                    + c.value.capacity()
                    + c.folded_prefixes.capacity() * size_of::<usize>()
            })
    }

    pub(super) fn parse(source: &[Token]) -> Result<Self> {
        let mut tokens = source.iter().peekable();
        skip_space(&mut tokens);
        let first = tokens.next().map(|token| &token.kind);
        let any_namespace = first == Some(&Kind::Delim('*'));
        let name = if any_namespace {
            if tokens.next().map(|token| &token.kind) != Some(&Kind::Delim('|')) {
                return Err("invalid attribute namespace selector".into());
            }
            tokens.next().map(|token| &token.kind)
        } else if first == Some(&Kind::Delim('|')) {
            tokens.next().map(|token| &token.kind)
        } else {
            first
        };
        let Some(Kind::Ident(name)) = name else {
            return Err("attribute selector name must be an identifier".into());
        };
        skip_space(&mut tokens);
        let html_name = name.to_ascii_lowercase();
        let comparison = if let Some(token) = tokens.next() {
            Some(Box::new(Comparison::parse(
                &token.kind,
                &mut tokens,
                html_case_insensitive(&html_name),
            )?))
        } else {
            None
        };
        Ok(Self {
            name: name.clone(),
            html_name,
            any_namespace,
            comparison,
        })
    }

    pub(super) fn matches(
        &self,
        node: &Node,
        mut charge: impl FnMut(usize) -> Result<()>,
    ) -> Result<bool> {
        let html_element = node.namespace == Namespace::Html;
        let attributes = node.attributes.all();
        if self.any_namespace {
            charge(attributes.len())?;
        }
        for attribute in attributes {
            let unnamespaced = attribute.namespace == Namespace::None;
            if !unnamespaced && !self.any_namespace {
                continue;
            }
            let html = html_element && unnamespaced;
            let name = if html { &self.html_name } else { &self.name };
            if attribute.local != *name {
                continue;
            }
            let Some(comparison) = &self.comparison else {
                return Ok(true);
            };
            let insensitive = match comparison.case {
                Case::Default => html && comparison.html_caseless,
                Case::Insensitive => true,
                Case::Sensitive => false,
            };
            if comparison.matches(&attribute.value, insensitive, &mut charge)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl Comparison {
    fn parse(
        first: &Kind,
        tokens: &mut Peekable<Iter<'_, Token>>,
        html_caseless: bool,
    ) -> Result<Self> {
        let operator = match first {
            Kind::Delim('=') => Operator::Equal,
            Kind::Delim('~') => Operator::Word,
            Kind::Delim('|') => Operator::Dash,
            Kind::Delim('^') => Operator::Prefix,
            Kind::Delim('$') => Operator::Suffix,
            Kind::Delim('*') => Operator::Substring,
            _ => return Err("invalid attribute selector operator".into()),
        };
        if operator != Operator::Equal
            && tokens.next().map(|token| &token.kind) != Some(&Kind::Delim('='))
        {
            return Err(
                "invalid attribute selector operator or unsupported namespace prefix".into(),
            );
        }
        skip_space(tokens);
        let Some(Kind::Ident(value) | Kind::String(value)) = tokens.next().map(|token| &token.kind)
        else {
            return Err("attribute selector value must be an identifier or string".into());
        };
        skip_space(tokens);
        let case = match tokens.next().map(|token| &token.kind) {
            None => Case::Default,
            Some(Kind::Ident(flag)) if flag.eq_ignore_ascii_case("i") => Case::Insensitive,
            Some(Kind::Ident(flag)) if flag.eq_ignore_ascii_case("s") => Case::Sensitive,
            _ => return Err("invalid attribute selector flag".into()),
        };
        skip_space(tokens);
        if tokens.next().is_some() {
            return Err("unexpected attribute selector token".into());
        }
        let folds = match case {
            Case::Default => html_caseless,
            Case::Insensitive => true,
            Case::Sensitive => false,
        };
        let folded_prefixes = if operator == Operator::Substring && folds {
            folded_prefixes(value.as_bytes())
        } else {
            Vec::new()
        };
        Ok(Self {
            operator,
            case,
            html_caseless,
            value: value.clone(),
            folded_prefixes,
        })
    }

    fn matches(
        &self,
        actual: &str,
        insensitive: bool,
        charge: &mut impl FnMut(usize) -> Result<()>,
    ) -> Result<bool> {
        let value = self.value.as_bytes();
        if value.len() > actual.len()
            || value.is_empty() && !matches!(self.operator, Operator::Equal | Operator::Dash)
        {
            return Ok(false);
        }
        let bytes = actual.as_bytes();
        let equal = |a: &[u8], b: &[u8]| {
            if insensitive {
                a.eq_ignore_ascii_case(b)
            } else {
                a == b
            }
        };
        // Charge in addition to the fixed test cost for the bytes a comparison
        // may read, including the falling-back scan of an insensitive substring.
        let inspected = match self.operator {
            Operator::Equal if bytes.len() != value.len() => return Ok(false),
            Operator::Word | Operator::Substring => bytes.len(),
            _ => value.len(),
        };
        charge(inspected / 16)?;
        Ok(match self.operator {
            Operator::Equal => equal(bytes, value),
            Operator::Word => {
                !value.iter().copied().any(css_space)
                    && bytes
                        .split(|byte| css_space(*byte))
                        .any(|word| equal(word, value))
            }
            Operator::Dash => {
                equal(bytes, value)
                    || bytes.get(value.len()) == Some(&b'-') && equal(&bytes[..value.len()], value)
            }
            Operator::Prefix => equal(&bytes[..value.len()], value),
            Operator::Suffix => equal(&bytes[bytes.len() - value.len()..], value),
            Operator::Substring => {
                if insensitive {
                    let mut matched = 0;
                    bytes.iter().any(|byte| {
                        matched = advance_folded(value, &self.folded_prefixes, matched, *byte);
                        matched == value.len()
                    })
                } else {
                    actual.contains(&self.value)
                }
            }
        })
    }
}

fn skip_space(tokens: &mut Peekable<Iter<'_, Token>>) {
    while tokens.peek().is_some_and(|token| token.kind == Kind::Space) {
        tokens.next();
    }
}

fn css_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c')
}

// Prefix lengths let each insensitive substring search scan the attribute
// once, including repeated prefixes, without allocating a folded copy.
fn folded_prefixes(value: &[u8]) -> Vec<usize> {
    let mut lengths = vec![0; value.len()];
    let mut matched = 0;
    for (index, &byte) in value.iter().enumerate().skip(1) {
        matched = advance_folded(value, &lengths, matched, byte);
        lengths[index] = matched;
    }
    lengths
}

fn advance_folded(value: &[u8], prefixes: &[usize], mut matched: usize, byte: u8) -> usize {
    while matched > 0 && !value[matched].eq_ignore_ascii_case(&byte) {
        matched = prefixes[matched - 1];
    }
    matched + usize::from(value[matched].eq_ignore_ascii_case(&byte))
}

// HTML Standard, "Case-sensitivity of selectors". Other attribute values,
// including id and class in quirks mode, are case-sensitive by default.
fn html_case_insensitive(name: &str) -> bool {
    matches!(
        name,
        "accept"
            | "accept-charset"
            | "align"
            | "alink"
            | "axis"
            | "bgcolor"
            | "charset"
            | "checked"
            | "clear"
            | "codetype"
            | "color"
            | "compact"
            | "declare"
            | "defer"
            | "dir"
            | "direction"
            | "disabled"
            | "enctype"
            | "face"
            | "frame"
            | "hreflang"
            | "http-equiv"
            | "lang"
            | "language"
            | "link"
            | "media"
            | "method"
            | "multiple"
            | "nohref"
            | "noresize"
            | "noshade"
            | "nowrap"
            | "readonly"
            | "rel"
            | "rev"
            | "rules"
            | "scope"
            | "scrolling"
            | "selected"
            | "shape"
            | "target"
            | "text"
            | "type"
            | "valign"
            | "valuetype"
            | "vlink"
    )
}
