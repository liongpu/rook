//! Bounded font feature/value normalization; not font selection or shaping.
use crate::{Kind, Token, serialize};
fn finite(s: &str) -> Option<f64> {
    s.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && n.abs() <= 1e12)
}
fn ident(tokens: &[Token]) -> Option<String> {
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
fn choice(tokens: &[Token], choices: &[&str]) -> Option<String> {
    ident(tokens).filter(|v| choices.contains(&v.as_str()))
}
fn strings(tokens: &[Token]) -> Vec<&Token> {
    tokens.iter().filter(|t| t.kind != Kind::Space).collect()
}
fn categories(tokens: &[Token], groups: &[&[&str]], singles: &[&str]) -> Option<String> {
    if let Some(v) = ident(tokens)
        && singles.contains(&v.as_str())
    {
        return Some(v);
    }
    let mut out = vec![None; groups.len()];
    let mut any = false;
    let mut ordered = Vec::new();
    for t in strings(tokens) {
        let Kind::Ident(n) = &t.kind else { return None };
        let n = n.to_ascii_lowercase();
        let group = groups.iter().position(|g| g.contains(&n.as_str()))?;
        if out[group].is_some() {
            return None;
        }
        ordered.push(n.clone());
        out[group] = Some(n);
        any = true;
    }
    any.then(|| ordered.join(" "))
}
fn settings(tokens: &[Token], variation: bool) -> Option<String> {
    if ident(tokens).as_deref() == Some("normal") {
        return Some("normal".into());
    }
    let mut rows = Vec::new();
    let mut start = 0;
    for end in 0..=tokens.len() {
        if end != tokens.len() && tokens[end].kind != Kind::Comma {
            continue;
        }
        let parts = strings(&tokens[start..end]);
        start = end + 1;
        let Kind::String(tag) = &parts.first()?.kind else {
            return None;
        };
        if tag.len() != 4 || !tag.bytes().all(|c| (0x20..=0x7e).contains(&c)) {
            return None;
        }
        let tag = serialize(&[(*parts[0]).clone()]);
        let value = match parts.as_slice() {
            [_] if !variation => 1.0,
            [
                _,
                Token {
                    kind: Kind::Number(n),
                    ..
                },
            ] => finite(n)?,
            [
                _,
                Token {
                    kind: Kind::Ident(n),
                    ..
                },
            ] if !variation && n.eq_ignore_ascii_case("on") => 1.0,
            [
                _,
                Token {
                    kind: Kind::Ident(n),
                    ..
                },
            ] if !variation && n.eq_ignore_ascii_case("off") => 0.0,
            _ => return None,
        };
        if !variation && (value < 0.0 || value.fract() != 0.0 || value > f64::from(u32::MAX)) {
            return None;
        }
        rows.push(if !variation && value == 1.0 {
            tag
        } else {
            format!("{tag} {}", crate::number(value))
        });
    }
    (!rows.is_empty()).then(|| rows.join(", "))
}
pub fn normalize_font(name: &str, tokens: &[Token]) -> Option<Option<String>> {
    Some(match name {
        "font-style" => {
            if let Some(v) = choice(tokens, &["normal", "italic", "oblique"]) {
                Some(v)
            } else if let [
                Token {
                    kind: Kind::Ident(n),
                    ..
                },
                Token {
                    kind: Kind::Dimension(v, u),
                    ..
                },
            ] = strings(tokens)
                .into_iter()
                .cloned()
                .collect::<Vec<_>>()
                .as_slice()
            {
                if !n.eq_ignore_ascii_case("oblique") {
                    None
                } else {
                    finite(v).and_then(|v| {
                        let d = v * match u.to_ascii_lowercase().as_str() {
                            "deg" => 1.0,
                            "grad" => 0.9,
                            "rad" => 180.0 / std::f64::consts::PI,
                            "turn" => 360.0,
                            _ => return None,
                        };
                        (-90.0..=90.0).contains(&d).then(|| {
                            format!("oblique {}{}", crate::number(v), u.to_ascii_lowercase())
                        })
                    })
                }
            } else {
                None
            }
        }
        "font-stretch" => {
            let value = choice(
                tokens,
                &[
                    "normal",
                    "ultra-condensed",
                    "extra-condensed",
                    "condensed",
                    "semi-condensed",
                    "semi-expanded",
                    "expanded",
                    "extra-expanded",
                    "ultra-expanded",
                ],
            );
            value.or_else(|| {
                if let [
                    Token {
                        kind: Kind::Percentage(n),
                        ..
                    },
                ] = tokens
                {
                    finite(n)
                        .filter(|n| *n >= 0.0)
                        .map(|n| format!("{}%", crate::number(n)))
                } else {
                    None
                }
            })
        }
        "font-variant-caps" => choice(
            tokens,
            &[
                "normal",
                "small-caps",
                "all-small-caps",
                "petite-caps",
                "all-petite-caps",
                "unicase",
                "titling-caps",
            ],
        ),
        "font-variant-position" => choice(tokens, &["normal", "sub", "super"]),
        "font-variant-emoji" => choice(tokens, &["normal", "text", "emoji", "unicode"]),
        "font-variant-alternates" => choice(tokens, &["normal", "historical-forms"]),
        "font-variant-ligatures" => categories(
            tokens,
            &[
                &["common-ligatures", "no-common-ligatures"],
                &["discretionary-ligatures", "no-discretionary-ligatures"],
                &["historical-ligatures", "no-historical-ligatures"],
                &["contextual", "no-contextual"],
            ],
            &["normal", "none"],
        ),
        "font-variant-numeric" => categories(
            tokens,
            &[
                &["lining-nums", "oldstyle-nums"],
                &["proportional-nums", "tabular-nums"],
                &["diagonal-fractions", "stacked-fractions"],
                &["ordinal"],
                &["slashed-zero"],
            ],
            &["normal"],
        ),
        "font-variant-east-asian" => categories(
            tokens,
            &[
                &[
                    "jis78",
                    "jis83",
                    "jis90",
                    "jis04",
                    "simplified",
                    "traditional",
                ],
                &["full-width", "proportional-width"],
                &["ruby"],
            ],
            &["normal"],
        )
        .map(|value| computed_variant(name, &value)),
        "font-kerning" => choice(tokens, &["auto", "normal", "none"]),
        "font-optical-sizing" => choice(tokens, &["auto", "none"]),
        "font-synthesis-weight" | "font-synthesis-style" | "font-synthesis-small-caps" => {
            choice(tokens, &["auto", "none"])
        }
        "font-size-adjust" => choice(tokens, &["none", "from-font"]).or_else(|| {
            if let [
                Token {
                    kind: Kind::Number(n),
                    ..
                },
            ] = tokens
            {
                finite(n).filter(|n| *n >= 0.0).map(crate::number)
            } else {
                None
            }
        }),
        "font-language-override" => {
            if ident(tokens).as_deref() == Some("normal") {
                Some("normal".into())
            } else if let [
                Token {
                    kind: Kind::String(_),
                    ..
                },
            ] = tokens
            {
                Some(serialize(tokens))
            } else {
                None
            }
        }
        "font-feature-settings" => settings(tokens, false),
        "font-variation-settings" => settings(tokens, true),
        "font-palette" => choice(tokens, &["normal", "light", "dark"]).or_else(|| {
            if let [
                Token {
                    kind: Kind::Ident(n),
                    ..
                },
            ] = tokens
                && n.starts_with("--")
                && n.len() > 2
            {
                Some(serialize(tokens))
            } else {
                None
            }
        }),
        _ => return None,
    })
}
pub fn computed_variations(source: &str) -> String {
    let Ok(tokens) = crate::tokenize(source) else {
        return source.into();
    };
    let mut values = std::collections::BTreeMap::new();
    let mut start = 0;
    for end in 0..=tokens.len() {
        if end != tokens.len() && tokens[end].kind != Kind::Comma {
            continue;
        }
        let t = strings(&tokens[start..end]);
        start = end + 1;
        if let [
            Token {
                kind: Kind::String(tag),
                ..
            },
            Token {
                kind: Kind::Number(value),
                ..
            },
        ] = t.as_slice()
        {
            values.insert(tag.to_string(), value.to_string());
        } else {
            return source.into();
        }
    }
    values
        .into_iter()
        .map(|(tag, value)| {
            format!(
                "{} {value}",
                serialize(&[Token {
                    kind: Kind::String(tag),
                    start: 0,
                    end: 0
                }])
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn computed_style(source: &str) -> String {
    let Ok(t) = crate::tokenize(source) else {
        return source.into();
    };
    let t = strings(&t);
    if let [
        Token {
            kind: Kind::Ident(n),
            ..
        },
        Token {
            kind: Kind::Dimension(v, u),
            ..
        },
    ] = t.as_slice()
        && n.eq_ignore_ascii_case("oblique")
        && let Some(v) = finite(v)
    {
        let d = v * match u.as_str() {
            "deg" => 1.0,
            "grad" => 0.9,
            "rad" => 180.0 / std::f64::consts::PI,
            "turn" => 360.0,
            _ => return source.into(),
        };
        return if d == 14.0 {
            "oblique".into()
        } else {
            format!("oblique {}deg", crate::number(d))
        };
    }
    source.into()
}
pub fn computed_variant(name: &str, source: &str) -> String {
    let order: &[&str] = match name {
        "font-variant-ligatures" => &[
            "common-ligatures",
            "no-common-ligatures",
            "discretionary-ligatures",
            "no-discretionary-ligatures",
            "historical-ligatures",
            "no-historical-ligatures",
            "contextual",
            "no-contextual",
        ],
        "font-variant-numeric" => &[
            "lining-nums",
            "oldstyle-nums",
            "proportional-nums",
            "tabular-nums",
            "diagonal-fractions",
            "stacked-fractions",
            "ordinal",
            "slashed-zero",
        ],
        "font-variant-east-asian" => &[
            "jis78",
            "jis83",
            "jis90",
            "jis04",
            "simplified",
            "traditional",
            "full-width",
            "proportional-width",
            "ruby",
        ],
        _ => return source.into(),
    };
    let mut values = source.split_ascii_whitespace().collect::<Vec<_>>();
    values.sort_by_key(|v| order.iter().position(|x| x == v).unwrap_or(usize::MAX));
    values.join(" ")
}
fn feature_settings(source: &str) -> Option<std::collections::BTreeMap<[u8; 4], u32>> {
    if source == "normal" {
        return Some(std::collections::BTreeMap::new());
    }
    let tokens = crate::tokenize(source).ok()?;
    let mut values = std::collections::BTreeMap::new();
    for entry in tokens.split(|token| token.kind == Kind::Comma) {
        let parts = strings(entry);
        let Kind::String(tag) = &parts.first()?.kind else {
            return None;
        };
        let tag: [u8; 4] = tag.as_bytes().try_into().ok()?;
        if !tag.iter().all(|c| (0x20..=0x7e).contains(c)) {
            return None;
        }
        let value = match parts.as_slice() {
            [_] => 1,
            [
                _,
                Token {
                    kind: Kind::Number(value),
                    ..
                },
            ] => value.parse().ok()?,
            _ => return None,
        };
        values.insert(tag, value);
    }
    Some(values)
}

pub fn computed_features(source: &str) -> String {
    let Some(values) = feature_settings(source) else {
        return source.into();
    };
    if values.is_empty() {
        return "normal".into();
    }
    values
        .into_iter()
        .map(|(tag, value)| {
            let tag = serialize(&[Token {
                kind: Kind::String(String::from_utf8(tag.to_vec()).expect("ASCII feature tag")),
                start: 0,
                end: 0,
            }]);
            if value == 1 {
                tag
            } else {
                format!("{tag} {value}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Resolve the CSS features that apply to a single selected font. Explicit
/// feature settings override the higher-level properties for the same tag.
pub fn shaping_features(
    kerning: &str,
    ligatures: &str,
    numeric: &str,
    east_asian: &str,
    explicit: &str,
) -> crate::Result<std::collections::BTreeMap<[u8; 4], u32>> {
    let mut features = std::collections::BTreeMap::new();
    if kerning == "none" {
        features.insert(*b"kern", 0);
    } else if kerning == "normal" {
        features.insert(*b"kern", 1);
    }
    if ligatures == "none" {
        features.extend([*b"liga", *b"clig", *b"dlig", *b"hlig", *b"calt"].map(|tag| (tag, 0)));
    }
    for keyword in ligatures.split_ascii_whitespace() {
        let (tags, enabled): (&[[u8; 4]], _) = match keyword {
            "common-ligatures" => (&[*b"liga", *b"clig"], 1),
            "no-common-ligatures" => (&[*b"liga", *b"clig"], 0),
            "discretionary-ligatures" => (&[*b"dlig"], 1),
            "no-discretionary-ligatures" => (&[*b"dlig"], 0),
            "historical-ligatures" => (&[*b"hlig"], 1),
            "no-historical-ligatures" => (&[*b"hlig"], 0),
            "contextual" => (&[*b"calt"], 1),
            "no-contextual" => (&[*b"calt"], 0),
            _ => continue,
        };
        features.extend(tags.iter().map(|&tag| (tag, enabled)));
    }
    for keyword in numeric
        .split_ascii_whitespace()
        .chain(east_asian.split_ascii_whitespace())
    {
        let tag = match keyword {
            "lining-nums" => *b"lnum",
            "oldstyle-nums" => *b"onum",
            "proportional-nums" => *b"pnum",
            "tabular-nums" => *b"tnum",
            "diagonal-fractions" => *b"frac",
            "stacked-fractions" => *b"afrc",
            "ordinal" => *b"ordn",
            "slashed-zero" => *b"zero",
            "jis78" => *b"jp78",
            "jis83" => *b"jp83",
            "jis90" => *b"jp90",
            "jis04" => *b"jp04",
            "simplified" => *b"smpl",
            "traditional" => *b"trad",
            "full-width" => *b"fwid",
            "proportional-width" => *b"pwid",
            "ruby" => *b"ruby",
            _ => continue,
        };
        features.insert(tag, 1);
    }
    features.extend(feature_settings(explicit).ok_or("invalid computed font feature settings")?);
    Ok(features)
}
