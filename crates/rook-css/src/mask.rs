//! A single image mask layer. URL resolution belongs to the winning declaration.
use crate::{Kind, Token, serialize, tokenize};

pub(crate) const PROPERTIES: &[(&str, &str, bool)] = &[
    ("mask-image", "none", false),
    ("mask-mode", "match-source", false),
    ("mask-size", "auto", false),
    ("mask-position", "0% 0%", false),
    ("mask-repeat", "repeat", false),
];

pub fn mask_url(tokens: &[Token]) -> Option<&str> {
    let mut tokens = tokens.iter().filter(|t| t.kind != Kind::Space);
    let url = match &tokens.next()?.kind {
        Kind::Url(url) => url,
        Kind::Function(name) if name.eq_ignore_ascii_case("url") => {
            let Kind::String(url) = &tokens.next()?.kind else {
                return None;
            };
            if tokens.next()?.kind != Kind::Close(')') {
                return None;
            }
            url
        }
        _ => return None,
    };
    (tokens.next().is_none() && url.len() <= 4096).then_some(url)
}

pub fn mask_url_value(value: &str) -> Option<String> {
    mask_url(&tokenize(value).ok()?).map(str::to_owned)
}

pub fn serialize_mask_url(url: &str) -> String {
    let token = Token {
        kind: Kind::String(url.into()),
        start: 0,
        end: 0,
    };
    format!("url({})", serialize(&[token]))
}

pub(crate) fn normalize(name: &str, tokens: &[Token]) -> Option<String> {
    let parts: Vec<_> = tokens.iter().filter(|t| t.kind != Kind::Space).collect();
    let keyword = |part: &Token| match &part.kind {
        Kind::Ident(n) => Some(n.to_ascii_lowercase()),
        _ => None,
    };
    let one = (parts.len() == 1).then(|| keyword(parts[0])).flatten();
    if name == "mask-image" {
        return if one.as_deref() == Some("none") {
            one
        } else {
            mask_url(tokens).map(serialize_mask_url)
        };
    }
    if name == "mask-mode" {
        return one.filter(|v| matches!(v.as_str(), "match-source" | "alpha" | "luminance"));
    }
    if name == "mask-repeat" {
        return one
            .filter(|v| matches!(v.as_str(), "repeat" | "no-repeat" | "repeat-x" | "repeat-y"));
    }
    if name == "mask-size"
        && one
            .as_deref()
            .is_some_and(|v| matches!(v, "cover" | "contain"))
    {
        return one;
    }
    if !(1..=2).contains(&parts.len()) {
        return None;
    }
    let length = |token: &Token| -> Option<String> {
        let (raw, unit) = match &token.kind {
            Kind::Number(n) if n.parse::<f64>().ok()? == 0. => (n, "px"),
            Kind::Dimension(n, u) if u.eq_ignore_ascii_case("px") => (n, "px"),
            Kind::Percentage(n) => (n, "%"),
            _ => return None,
        };
        let n = raw.parse::<f64>().ok()?;
        (n.is_finite() && n.abs() <= 1_000_000. && (name != "mask-size" || n >= 0.))
            .then(|| format!("{}{unit}", crate::number(n)))
    };
    if name == "mask-size" {
        let values = parts
            .iter()
            .map(|part| {
                keyword(part)
                    .filter(|v| v == "auto")
                    .or_else(|| length(part))
            })
            .collect::<Option<Vec<_>>>()?;
        return Some(values.join(" "));
    }
    if name != "mask-position" {
        return None;
    }
    let position = |part: &Token, horizontal: bool| {
        if let Some(key) = keyword(part) {
            return match (key.as_str(), horizontal) {
                ("center", _) => Some("50%".into()),
                ("left", true) | ("top", false) => Some("0%".into()),
                ("right", true) | ("bottom", false) => Some("100%".into()),
                _ => None,
            };
        }
        length(part)
    };
    let first = parts[0];
    let (x, y) = if let Some(second) = parts.get(1) {
        position(first, true)
            .zip(position(second, false))
            .or_else(|| {
                (keyword(first).is_some() && keyword(second).is_some())
                    .then(|| position(second, true).zip(position(first, false)))
                    .flatten()
            })?
    } else if let Some(x) = position(first, true) {
        (x, "50%".into())
    } else {
        ("50%".into(), position(first, false)?)
    };
    Some(format!("{x} {y}"))
}
