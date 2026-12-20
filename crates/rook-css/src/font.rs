//! Font declaration parsing/serialization only; no platform fonts, IO or shaping.
use crate::{Declaration, Kind, Result, Token, normalize, serialize};
pub const FONT: &[&str] = &[
    "font-style",
    "font-variant-caps",
    "font-variant-ligatures",
    "font-variant-numeric",
    "font-variant-east-asian",
    "font-variant-alternates",
    "font-size-adjust",
    "font-language-override",
    "font-kerning",
    "font-optical-sizing",
    "font-feature-settings",
    "font-variation-settings",
    "font-variant-position",
    "font-variant-emoji",
    "font-weight",
    "font-stretch",
    "font-size",
    "line-height",
    "font-family",
];
pub const VARIANT: &[&str] = &[
    "font-variant-ligatures",
    "font-variant-caps",
    "font-variant-numeric",
    "font-variant-east-asian",
    "font-variant-alternates",
    "font-variant-position",
    "font-variant-emoji",
];
pub const SYNTHESIS: &[&str] = &[
    "font-synthesis-weight",
    "font-synthesis-style",
    "font-synthesis-small-caps",
];
pub fn names(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "font" => Some(FONT),
        "font-variant" => Some(VARIANT),
        "font-synthesis" => Some(SYNTHESIS),
        _ => None,
    }
}
fn initial(name: &str) -> String {
    if matches!(name, "font-weight" | "font-stretch") {
        "normal".into()
    } else {
        crate::initial_values()
            .into_iter()
            .find(|p| p.0 == name)
            .unwrap()
            .1
            .into()
    }
}
fn declaration(name: &str, value: String, important: bool) -> Declaration {
    Declaration {
        name: name.into(),
        value,
        important,
        pending: None,
    }
}
fn one_ident(tokens: &[Token]) -> Option<String> {
    if let [
        Token {
            kind: Kind::Ident(n),
            ..
        },
    ] = tokens
    {
        Some(n.to_ascii_lowercase())
    } else {
        None
    }
}
fn component(tokens: &[Token], at: &mut usize) -> Result<(usize, usize)> {
    while *at < tokens.len() && tokens[*at].kind == Kind::Space {
        *at += 1
    }
    let start = *at;
    if *at < tokens.len() {
        if matches!(tokens[*at].kind, Kind::Function(_) | Kind::Open(_)) {
            *at = crate::syntax::block_end(tokens, *at)?
                .unwrap()
                .min(tokens.len().saturating_sub(1))
                + 1;
        } else {
            *at += 1;
        }
    }
    Ok((start, *at))
}
pub fn prepare(name: &str, tokens: &[Token], important: bool) -> Result<Vec<Declaration>> {
    let names = names(name).unwrap();
    let mut out = names
        .iter()
        .map(|n| declaration(n, initial(n), important))
        .collect::<Vec<_>>();
    let id = one_ident(tokens);
    if id
        .as_deref()
        .is_some_and(|n| matches!(n, "initial" | "inherit" | "unset" | "revert"))
    {
        for d in &mut out {
            d.value = id.clone().unwrap();
        }
        return Ok(out);
    }
    if tokens
        .iter()
        .any(|t| matches!(&t.kind,Kind::Function(n) if n.eq_ignore_ascii_case("var")))
    {
        let value = serialize(tokens);
        for d in &mut out {
            d.value = value.clone();
            d.pending = Some(name.into());
        }
        return Ok(out);
    }
    if tokens.iter().any(|t|matches!(&t.kind,Kind::Ident(n) if matches!(n.to_ascii_lowercase().as_str(),"initial"|"inherit"|"unset"|"revert"|"revert-layer"))){return Ok(Vec::new())}
    if name == "font-synthesis" {
        let mut used = std::collections::BTreeSet::new();
        for d in &mut out {
            d.value = "none".into();
        }
        if id.as_deref() == Some("none") {
            return Ok(out);
        }
        for t in tokens.iter().filter(|t| t.kind != Kind::Space) {
            let Kind::Ident(v) = &t.kind else {
                return Ok(Vec::new());
            };
            let v = v.to_ascii_lowercase();
            if !matches!(v.as_str(), "weight" | "style" | "small-caps") || !used.insert(v.clone()) {
                return Ok(Vec::new());
            }
            out.iter_mut()
                .find(|d| d.name == format!("font-synthesis-{v}"))
                .unwrap()
                .value = "auto".into();
        }
        return Ok(if used.is_empty() { Vec::new() } else { out });
    }
    if name == "font-variant" {
        if id.as_deref() == Some("normal") {
            return Ok(out);
        }
        if id.as_deref() == Some("none") {
            out[0].value = "none".into();
            return Ok(out);
        }
        let mut groups = std::collections::BTreeMap::<&str, Vec<Token>>::new();
        for t in tokens.iter().filter(|t| t.kind != Kind::Space) {
            let Kind::Ident(v) = &t.kind else {
                return Ok(Vec::new());
            };
            let v = v.to_ascii_lowercase();
            let Some(group) = variant_group(&v) else {
                return Ok(Vec::new());
            };
            let values = groups.entry(group).or_default();
            if !values.is_empty() {
                values.push(Token {
                    kind: Kind::Space,
                    start: 0,
                    end: 0,
                });
            }
            values.push(t.clone());
        }
        if groups.is_empty() {
            return Ok(Vec::new());
        }
        for (name, t) in groups {
            let Some(v) = normalize(name, &t)? else {
                return Ok(Vec::new());
            };
            out.iter_mut().find(|d| d.name == name).unwrap().value = v;
        }
        return Ok(out);
    }
    let mut at = 0;
    let mut used = std::collections::BTreeSet::new();
    let mut normal = 0;
    let mut size = None;
    while at < tokens.len() {
        let (start, end) = component(tokens, &mut at)?;
        if start == end {
            break;
        }
        let t = &tokens[start..end];
        if let Some(v) = normalize("font-size", t)? {
            size = Some(v);
            break;
        }
        let id = one_ident(t);
        if id.as_deref() == Some("normal") {
            normal += 1;
            continue;
        }
        let name = if id.as_deref() == Some("small-caps") {
            "font-variant-caps"
        } else if normalize("font-weight", t)?.is_some() {
            "font-weight"
        } else if normalize("font-style", t)?.is_some() {
            "font-style"
        } else if matches!(
            id.as_deref(),
            Some(
                "ultra-condensed"
                    | "extra-condensed"
                    | "condensed"
                    | "semi-condensed"
                    | "semi-expanded"
                    | "expanded"
                    | "extra-expanded"
                    | "ultra-expanded"
            )
        ) {
            "font-stretch"
        } else {
            return Ok(Vec::new());
        };
        if !used.insert(name) {
            return Ok(Vec::new());
        }
        let mut value = normalize(name, t)?.unwrap();
        if id.as_deref() == Some("oblique") {
            let saved = at;
            let (start, end) = component(tokens, &mut at)?;
            if let Some(v) = normalize("font-style", &[t, &tokens[start..end]].concat())? {
                value = v;
            } else {
                at = saved;
            }
        }
        out.iter_mut().find(|d| d.name == name).unwrap().value = value;
    }
    let Some(size) = size else {
        return Ok(Vec::new());
    };
    if normal + used.len() > 4 {
        return Ok(Vec::new());
    }
    out.iter_mut()
        .find(|d| d.name == "font-size")
        .unwrap()
        .value = size;
    while at < tokens.len() && tokens[at].kind == Kind::Space {
        at += 1
    }
    if tokens.get(at).is_some_and(|t| t.kind == Kind::Delim('/')) {
        at += 1;
        let (start, end) = component(tokens, &mut at)?;
        let Some(value) = normalize("line-height", &tokens[start..end])? else {
            return Ok(Vec::new());
        };
        out.iter_mut()
            .find(|d| d.name == "line-height")
            .unwrap()
            .value = value;
    }
    let Some(family) = normalize("font-family", &tokens[at..])? else {
        return Ok(Vec::new());
    };
    out.iter_mut()
        .find(|d| d.name == "font-family")
        .unwrap()
        .value = family;
    Ok(out)
}
fn variant_group(value: &str) -> Option<&'static str> {
    Some(match value {
        "small-caps" | "all-small-caps" | "petite-caps" | "all-petite-caps" | "unicase"
        | "titling-caps" => "font-variant-caps",
        "common-ligatures"
        | "no-common-ligatures"
        | "discretionary-ligatures"
        | "no-discretionary-ligatures"
        | "historical-ligatures"
        | "no-historical-ligatures"
        | "contextual"
        | "no-contextual" => "font-variant-ligatures",
        "lining-nums" | "oldstyle-nums" | "proportional-nums" | "tabular-nums"
        | "diagonal-fractions" | "stacked-fractions" | "ordinal" | "slashed-zero" => {
            "font-variant-numeric"
        }
        "jis78" | "jis83" | "jis90" | "jis04" | "simplified" | "traditional" | "full-width"
        | "proportional-width" | "ruby" => "font-variant-east-asian",
        "historical-forms" => "font-variant-alternates",
        "sub" | "super" => "font-variant-position",
        "text" | "emoji" | "unicode" => "font-variant-emoji",
        _ => return None,
    })
}
pub fn serialize_value(name: &str, entries: &[&Declaration]) -> String {
    let get = |name: &str| {
        entries
            .iter()
            .find(|d| d.name == name)
            .unwrap()
            .value
            .as_str()
    };
    if name == "font-synthesis" {
        let values = SYNTHESIS
            .iter()
            .filter_map(|n| {
                (get(n) == "auto").then_some(n.strip_prefix("font-synthesis-").unwrap())
            })
            .collect::<Vec<_>>();
        return if values.is_empty() {
            "none".into()
        } else {
            values.join(" ")
        };
    }
    if name == "font-variant" {
        if get("font-variant-ligatures") == "none" {
            return if VARIANT[1..].iter().all(|n| get(n) == "normal") {
                "none".into()
            } else {
                String::new()
            };
        }
        let values = VARIANT
            .iter()
            .filter_map(|n| (get(n) != "normal").then_some(get(n)))
            .collect::<Vec<_>>();
        return if values.is_empty() {
            "normal".into()
        } else {
            values.join(" ")
        };
    }
    for n in FONT {
        if !matches!(
            *n,
            "font-style"
                | "font-variant-caps"
                | "font-weight"
                | "font-stretch"
                | "font-size"
                | "line-height"
                | "font-family"
        ) && get(n) != initial(n)
        {
            return String::new();
        }
    }
    if !matches!(get("font-variant-caps"), "normal" | "small-caps") {
        return String::new();
    }
    let width = stretch_keyword(get("font-stretch"));
    let Some(width) = width else {
        return String::new();
    };
    let mut values = Vec::new();
    for n in ["font-style", "font-variant-caps", "font-weight"] {
        if get(n) != "normal" {
            values.push(get(n).to_owned());
        }
    }
    if width != "normal" {
        values.push(width.into());
    }
    values.push(get("font-size").into());
    if get("line-height") != "normal" {
        values.push(format!("/ {}", get("line-height")));
    }
    values.push(get("font-family").into());
    values.join(" ")
}
pub fn stretch_keyword(value: &str) -> Option<&'static str> {
    Some(match value {
        "normal" | "100%" => "normal",
        "ultra-condensed" | "50%" => "ultra-condensed",
        "extra-condensed" | "62.5%" => "extra-condensed",
        "condensed" | "75%" => "condensed",
        "semi-condensed" | "87.5%" => "semi-condensed",
        "semi-expanded" | "112.5%" => "semi-expanded",
        "expanded" | "125%" => "expanded",
        "extra-expanded" | "150%" => "extra-expanded",
        "ultra-expanded" | "200%" => "ultra-expanded",
        _ => return None,
    })
}
pub fn stretch_percent(value: &str) -> &str {
    match value {
        "normal" => "100%",
        "ultra-condensed" => "50%",
        "extra-condensed" => "62.5%",
        "condensed" => "75%",
        "semi-condensed" => "87.5%",
        "semi-expanded" => "112.5%",
        "expanded" => "125%",
        "extra-expanded" => "150%",
        "ultra-expanded" => "200%",
        _ => value,
    }
}
