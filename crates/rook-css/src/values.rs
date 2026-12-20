use crate::syntax::trim;
use crate::{Kind, Result, Token, serialize};
// Initial values are CSS values; layout-dependent resolved values are a later layer.
pub const PROPERTIES: &[(&str, &str, bool)] = &[
    ("list-style-type", "disc", true),
    ("list-style-position", "outside", true),
    ("list-style-image", "none", true),
    ("appearance", "auto", false),
    ("pointer-events", "auto", true),
    ("fill", "rgb(0, 0, 0)", true),
    ("fill-opacity", "1", true),
    ("fill-rule", "nonzero", true),
    ("clip-rule", "nonzero", true),
    ("clip-path", "none", false),
    ("mask", "none", false),
    ("mask-type", "luminance", false),
    ("stroke", "none", true),
    ("stroke-opacity", "1", true),
    ("stroke-width", "1px", true),
    ("stroke-dasharray", "none", true),
    ("stroke-dashoffset", "0px", true),
    ("stroke-linecap", "butt", true),
    ("stroke-linejoin", "miter", true),
    ("stroke-miterlimit", "4", true),
    ("stop-color", "rgb(0, 0, 0)", false),
    ("stop-opacity", "1", false),
    ("color", "rgb(0, 0, 0)", true),
    ("background-color", "rgba(0, 0, 0, 0)", false),
    ("display", "inline", false),
    ("content", "normal", false),
    ("visibility", "visible", true),
    ("opacity", "1", false),
    ("position", "static", false),
    ("z-index", "auto", false),
    ("box-sizing", "content-box", false),
    ("width", "auto", false),
    ("height", "auto", false),
    ("min-width", "auto", false),
    ("min-height", "auto", false),
    ("max-width", "none", false),
    ("max-height", "none", false),
    ("top", "auto", false),
    ("right", "auto", false),
    ("bottom", "auto", false),
    ("left", "auto", false),
    ("margin-top", "0px", false),
    ("margin-right", "0px", false),
    ("margin-bottom", "0px", false),
    ("margin-left", "0px", false),
    ("padding-top", "0px", false),
    ("padding-right", "0px", false),
    ("padding-bottom", "0px", false),
    ("padding-left", "0px", false),
    ("border-top-width", "medium", false),
    ("border-right-width", "medium", false),
    ("border-bottom-width", "medium", false),
    ("border-left-width", "medium", false),
    ("border-top-style", "none", false),
    ("border-right-style", "none", false),
    ("border-bottom-style", "none", false),
    ("border-left-style", "none", false),
    ("border-top-color", "currentcolor", false),
    ("border-right-color", "currentcolor", false),
    ("border-bottom-color", "currentcolor", false),
    ("border-left-color", "currentcolor", false),
    ("font-size", "16px", true),
    ("font-family", "\"Times New Roman\"", true),
    ("font-weight", "400", true),
    ("font-style", "normal", true),
    ("font-stretch", "100%", true),
    ("font-variant-caps", "normal", true),
    ("font-variant-ligatures", "normal", true),
    ("font-variant-numeric", "normal", true),
    ("font-variant-east-asian", "normal", true),
    ("font-variant-alternates", "normal", true),
    ("font-variant-position", "normal", true),
    ("font-variant-emoji", "normal", true),
    ("font-size-adjust", "none", true),
    ("font-language-override", "normal", true),
    ("font-kerning", "auto", true),
    ("font-optical-sizing", "auto", true),
    ("font-feature-settings", "normal", true),
    ("font-variation-settings", "normal", true),
    ("font-synthesis-weight", "auto", true),
    ("font-synthesis-style", "auto", true),
    ("font-synthesis-small-caps", "auto", true),
    ("font-palette", "normal", true),
    ("line-height", "normal", true),
    ("text-align", "start", true),
    ("table-layout", "auto", false),
    ("border-collapse", "separate", true),
    ("border-spacing", "0px", true),
    ("caption-side", "top", true),
    ("vertical-align", "baseline", false),
    ("text-transform", "none", true),
    ("white-space", "normal", true),
    ("direction", "ltr", true),
    ("overflow-x", "visible", false),
    ("overflow-y", "visible", false),
    ("flex-direction", "row", false),
    ("flex-wrap", "nowrap", false),
    ("flex-grow", "0", false),
    ("flex-shrink", "1", false),
    ("flex-basis", "auto", false),
    ("order", "0", false),
    ("justify-content", "normal", false),
    ("align-items", "normal", false),
    ("align-self", "auto", false),
    ("align-content", "normal", false),
    ("grid-template-columns", "none", false),
    ("grid-template-rows", "none", false),
    ("grid-template-areas", "none", false),
    ("grid-auto-columns", "auto", false),
    ("grid-auto-rows", "auto", false),
    ("grid-auto-flow", "row", false),
    ("grid-column-start", "auto", false),
    ("grid-column-end", "auto", false),
    ("grid-row-start", "auto", false),
    ("grid-row-end", "auto", false),
    ("justify-items", "normal", false),
    ("justify-self", "auto", false),
    ("row-gap", "normal", false),
    ("column-gap", "normal", false),
    ("cursor", "auto", true),
];
pub fn number(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    if value.abs() <= 1e12 && value.trunc() == value {
        return (value as i64).to_string();
    }
    let mut out = format!("{value:.6}");
    while out.ends_with('0') {
        out.pop();
    }
    if out.ends_with('.') {
        out.pop();
    }
    out
}
pub(crate) fn numeric(value: &str) -> Option<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() <= 1e12)
}
fn one_ident(tokens: &[Token]) -> Option<String> {
    if let [
        Token {
            kind: Kind::Ident(v),
            ..
        },
    ] = trim(tokens)
    {
        Some(v.to_ascii_lowercase())
    } else {
        None
    }
}

fn stroke_distance(tokens: &[Token], negative: bool) -> Option<String> {
    match tokens {
        [
            Token {
                kind: Kind::Number(value),
                ..
            },
        ] => numeric(value)
            .filter(|value| negative || *value >= 0.)
            .map(|value| format!("{}px", number(value))),
        [
            Token {
                kind: Kind::Dimension(..) | Kind::Percentage(_),
                ..
            },
        ] => length(tokens, negative, true),
        _ => None,
    }
}

/// Parse a same-document URL token without resolving or opening a URL.
pub fn fragment_url(tokens: &[Token]) -> Option<(&str, &[Token])> {
    let tokens = trim(tokens);
    let (url, rest) = match tokens {
        [
            Token {
                kind: Kind::Url(s), ..
            },
            rest @ ..,
        ] => (s.as_str(), rest),
        [
            Token {
                kind: Kind::Function(name),
                ..
            },
            rest @ ..,
        ] if name.eq_ignore_ascii_case("url") => {
            let [
                Token {
                    kind: Kind::String(s),
                    ..
                },
                rest @ ..,
            ] = trim(rest)
            else {
                return None;
            };
            let [
                Token {
                    kind: Kind::Close(')'),
                    ..
                },
                rest @ ..,
            ] = trim(rest)
            else {
                return None;
            };
            (s.as_str(), rest)
        }
        _ => return None,
    };
    let fragment = url.strip_prefix('#').filter(|v| !v.is_empty())?;
    Some((fragment, trim(rest)))
}
fn color(tokens: &[Token]) -> Option<(String, [f64; 4])> {
    let tokens = trim(tokens);
    if let [
        Token {
            kind: Kind::Ident(v),
            ..
        },
    ] = tokens
    {
        let value = v.to_ascii_lowercase();
        return crate::named_colors::named(&value).map(|c| (value, c));
    }
    if let [
        Token {
            kind: Kind::Hash(v, _),
            ..
        },
    ] = tokens
    {
        let v = v.to_ascii_lowercase();
        if !matches!(v.len(), 3 | 4 | 6 | 8) || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let value = if v.len() < 5 {
            v.chars().flat_map(|c| [c, c]).collect::<String>()
        } else {
            v.clone()
        };
        let mut out = [0.0, 0.0, 0.0, 1.0];
        for (i, v) in out.iter_mut().take(3).enumerate() {
            *v = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16).ok()? as f64;
        }
        if value.len() == 8 {
            out[3] = f64::from(u8::from_str_radix(&value[6..8], 16).ok()?) / 255.0;
        }
        return Some((color_text(out), out));
    }
    let Kind::Function(name) = &tokens.first()?.kind else {
        return None;
    };
    if !matches!(name.to_ascii_lowercase().as_str(), "rgb" | "rgba") {
        return None;
    }
    if tokens.last()?.kind != Kind::Close(')') {
        return None;
    }
    let body = &tokens[1..tokens.len() - 1];
    let commas = body.iter().any(|t| t.kind == Kind::Comma);
    let mut channels = Vec::new();
    let mut separator = true;
    let mut slash = false;
    let mut channel_percent = None;
    for t in body {
        match &t.kind {
            Kind::Space => {}
            Kind::Comma if commas && !separator => separator = true,
            Kind::Delim('/') if !commas && !slash && channels.len() == 3 => {
                slash = true;
                separator = true;
            }
            Kind::Number(v) | Kind::Percentage(v) => {
                if commas && !separator {
                    return None;
                }
                let percent = matches!(t.kind, Kind::Percentage(_));
                if commas && channels.len() < 3 {
                    if channel_percent.is_some_and(|p| p != percent) {
                        return None;
                    }
                    channel_percent = Some(percent);
                }
                let n = numeric(v)?;
                let limit = if channels.len() < 3 { 255.0 } else { 1.0 };
                channels.push(if percent { n * limit / 100.0 } else { n });
                separator = false;
            }
            _ => return None,
        }
    }
    if !matches!(channels.len(), 3 | 4) || separator || (!commas && channels.len() == 4 && !slash) {
        return None;
    }
    let out = [
        channels[0].clamp(0.0, 255.0).round(),
        channels[1].clamp(0.0, 255.0).round(),
        channels[2].clamp(0.0, 255.0).round(),
        channels.get(3).copied().unwrap_or(1.0).clamp(0.0, 1.0),
    ];
    Some((color_text(out), out))
}
fn color_text(c: [f64; 4]) -> String {
    if c[3] == 1.0 {
        format!("rgb({}, {}, {})", number(c[0]), number(c[1]), number(c[2]))
    } else {
        format!(
            "rgba({}, {}, {}, {})",
            number(c[0]),
            number(c[1]),
            number(c[2]),
            number({
                let percent = (c[3] * 100.0).round() / 100.0;
                if (percent * 255.0).round() == (c[3] * 255.0).round() {
                    percent
                } else {
                    (c[3] * 1000.0).round() / 1000.0
                }
            })
        )
    }
}
pub fn computed_color(value: &str, current: &str) -> String {
    if value == "rgba(0, 0, 0, 0)"
        || value
            .strip_prefix("rgb(")
            .and_then(|s| s.strip_suffix(')'))
            .is_some_and(|s| {
                let mut values = s.split(", ");
                (0..3).all(|_| {
                    values.next().is_some_and(|v| {
                        v.len() <= 3
                            && !v.starts_with('+')
                            && (v == "0" || !v.starts_with('0'))
                            && v.parse::<u8>().is_ok()
                    })
                }) && values.next().is_none()
            })
    {
        return value.to_owned();
    }
    if value.eq_ignore_ascii_case("currentcolor") {
        return current.into();
    }
    crate::tokenize(value)
        .ok()
        .and_then(|t| color(&t))
        .map_or_else(|| value.into(), |(_, c)| color_text(c))
}
pub(crate) fn length(tokens: &[Token], negative: bool, percent: bool) -> Option<String> {
    let token = trim(tokens);
    match token {
        [
            Token {
                kind: Kind::Number(v),
                ..
            },
        ] if numeric(v)? == 0.0 => Some("0px".into()),
        [
            Token {
                kind: Kind::Dimension(v, u),
                ..
            },
        ] => {
            let v = numeric(v)?;
            let u = u.to_ascii_lowercase();
            if (!negative && v < 0.0)
                || !matches!(
                    u.as_str(),
                    "px" | "em"
                        | "rem"
                        | "in"
                        | "cm"
                        | "mm"
                        | "q"
                        | "pt"
                        | "pc"
                        | "vw"
                        | "vh"
                        | "vmin"
                        | "vmax"
                        | "svw"
                        | "svh"
                        | "svmin"
                        | "svmax"
                        | "lvw"
                        | "lvh"
                        | "lvmin"
                        | "lvmax"
                        | "dvw"
                        | "dvh"
                        | "dvmin"
                        | "dvmax"
                )
            {
                None
            } else {
                Some(format!("{}{u}", number(v)))
            }
        }
        [
            Token {
                kind: Kind::Percentage(v),
                ..
            },
        ] if percent => {
            let v = numeric(v)?;
            if negative || v >= 0.0 {
                Some(format!("{}%", number(v)))
            } else {
                None
            }
        }
        _ => None,
    }
}
pub fn computed_length(value: &str, font: f64, root: f64, percent_base: Option<f64>) -> String {
    computed_length_environment(
        value,
        font,
        root,
        percent_base,
        crate::Environment::default(),
    )
}
pub fn computed_length_environment(
    value: &str,
    font: f64,
    root: f64,
    percent_base: Option<f64>,
    env: crate::Environment,
) -> String {
    let Ok(tokens) = crate::tokenize(value) else {
        return value.into();
    };
    let v = trim(&tokens);
    if let Some(value) = crate::calc::computed(v, font, root, percent_base, env) {
        return value;
    }
    let px = match v {
        [
            Token {
                kind: Kind::Dimension(n, u),
                ..
            },
        ] => numeric(n).and_then(|n| {
            Some(
                n * match u.as_str() {
                    "px" => 1.0,
                    "em" => font,
                    "rem" => root,
                    "in" => 96.0,
                    "cm" => 96.0 / 2.54,
                    "mm" => 96.0 / 25.4,
                    "q" => 96.0 / 101.6,
                    "pt" => 96.0 / 72.0,
                    "pc" => 16.0,
                    "vw" | "svw" | "lvw" | "dvw" => f64::from(env.width) / 100.0,
                    "vh" | "svh" | "lvh" | "dvh" => f64::from(env.height) / 100.0,
                    "vmin" | "svmin" | "lvmin" | "dvmin" => {
                        f64::from(env.width.min(env.height)) / 100.0
                    }
                    "vmax" | "svmax" | "lvmax" | "dvmax" => {
                        f64::from(env.width.max(env.height)) / 100.0
                    }
                    _ => return None,
                },
            )
        }),
        [
            Token {
                kind: Kind::Percentage(n),
                ..
            },
        ] => numeric(n).zip(percent_base).map(|(n, b)| n * b / 100.0),
        _ => None,
    };
    px.map_or_else(|| value.into(), |n| format!("{}px", number(n)))
}
pub fn supported(name: &str, value: &str) -> Result<bool> {
    let mut d = crate::Declarations::default();
    d.set(name, value, "").map(|v| v || !d.entries.is_empty())
}
pub fn normalize(name: &str, tokens: &[Token]) -> Result<Option<String>> {
    let tokens = trim(tokens);
    if name.starts_with("--") {
        return Ok((name.len() > 2).then(|| {
            if tokens.is_empty() {
                " ".into()
            } else {
                serialize(tokens)
            }
        }));
    }
    let image_mask = crate::mask::PROPERTIES.iter().any(|p| p.0 == name);
    if !image_mask && !PROPERTIES.iter().any(|p| p.0 == name) {
        return Ok(None);
    }
    if let Some(v) = one_ident(tokens)
        && matches!(v.as_str(), "inherit" | "initial" | "unset" | "revert")
    {
        return Ok(Some(v));
    }
    if tokens
        .iter()
        .any(|t| matches!(&t.kind,Kind::Function(n) if n.eq_ignore_ascii_case("var")))
    {
        return Ok(Some(serialize(tokens)));
    }
    if image_mask {
        return Ok(crate::mask::normalize(name, tokens));
    }
    if name == "content" {
        if let Some(value) = one_ident(tokens)
            && matches!(value.as_str(), "none" | "normal")
        {
            return Ok(Some(value));
        }
        let mut parts = tokens.iter().filter(|t| t.kind != Kind::Space).peekable();
        if parts.peek().is_none() {
            return Ok(None);
        }
        while let Some(token) = parts.next() {
            match &token.kind {
                Kind::String(_) => {}
                Kind::Function(name) if name.eq_ignore_ascii_case("attr") => {
                    if !parts
                        .next()
                        .is_some_and(|t| matches!(&t.kind, Kind::Ident(_)))
                        || !parts.next().is_some_and(|t| t.kind == Kind::Close(')'))
                    {
                        return Ok(None);
                    }
                }
                _ => return Ok(None),
            }
        }
        return Ok(Some(serialize(tokens)));
    }
    if matches!(name, "fill" | "stroke" | "mask" | "clip-path")
        && one_ident(tokens).as_deref() == Some("none")
    {
        return Ok(Some("none".into()));
    }
    if matches!(name, "fill" | "stroke" | "mask" | "clip-path")
        && let Some((_, fallback)) = fragment_url(tokens)
    {
        let valid = fallback.is_empty()
            || matches!(name, "fill" | "stroke")
                && (color(fallback).is_some()
                    || matches!(
                        one_ident(fallback).as_deref(),
                        Some("none" | "currentcolor")
                    ));
        return Ok(valid.then(|| serialize(tokens)));
    }
    if matches!(name, "mask" | "clip-path") {
        return Ok(None);
    }
    if name == "stroke-dasharray" {
        if one_ident(tokens).as_deref() == Some("none") {
            return Ok(Some("none".into()));
        }
        let mut distances = Vec::new();
        for group in tokens.split(|token| token.kind == Kind::Comma) {
            let group = trim(group);
            if group.is_empty() {
                return Ok(None);
            }
            for part in group
                .split(|token| token.kind == Kind::Space)
                .filter(|part| !part.is_empty())
            {
                let Some(distance) = stroke_distance(part, false) else {
                    return Ok(None);
                };
                distances.push(distance);
            }
        }
        return Ok(Some(distances.join(", ")));
    }
    if name == "stroke-dashoffset" {
        return Ok(stroke_distance(tokens, true));
    }
    if matches!(name, "stroke-width" | "stroke-miterlimit") {
        if let [
            Token {
                kind: Kind::Number(v),
                ..
            },
        ] = tokens
        {
            return Ok(numeric(v)
                .filter(|v| *v >= if name == "stroke-miterlimit" { 1. } else { 0. })
                .map(|v| {
                    if name == "stroke-width" {
                        format!("{}px", number(v))
                    } else {
                        number(v)
                    }
                }));
        }
        if name == "stroke-width" {
            return normalize("padding-left", tokens);
        }
        return Ok(None);
    }
    if name == "color"
        || matches!(name, "fill" | "stroke")
        || matches!(name, "background-color" | "stop-color")
        || name.starts_with("border-") && name.ends_with("-color")
    {
        if one_ident(tokens).as_deref() == Some("currentcolor") {
            return Ok(Some("currentcolor".into()));
        }
        return Ok(color(tokens).map(|(v, _)| v));
    }
    if let Some(value) = crate::font_values::normalize_font(name, tokens) {
        return Ok(value);
    }
    if let Some(value) = crate::grid::value(name, tokens)? {
        return Ok(value);
    }
    if let Some(value) = crate::flex::value(name, tokens) {
        return Ok(value);
    }
    let one = one_ident(tokens);
    let id = one.as_deref().unwrap_or("");
    if name == "border-spacing" {
        let parts = crate::declarations::components(tokens)?;
        return Ok(match parts.as_slice() {
            [one] => length(one, false, false),
            [horizontal, vertical] => length(horizontal, false, false)
                .zip(length(vertical, false, false))
                .map(|(x, y)| format!("{x} {y}")),
            _ => None,
        });
    }
    if name.starts_with("border-") && name.ends_with("-width") {
        return Ok(if matches!(id, "thin" | "medium" | "thick") {
            Some(id.into())
        } else {
            length(tokens, false, false)
        });
    }
    if name.starts_with("border-") && name.ends_with("-style") {
        return Ok(matches!(
            id,
            "none"
                | "hidden"
                | "dotted"
                | "dashed"
                | "solid"
                | "double"
                | "groove"
                | "ridge"
                | "inset"
                | "outset"
        )
        .then(|| id.into()));
    }
    let choices: &[&str] = match name {
        "table-layout" => &["auto", "fixed"],
        "border-collapse" => &["separate", "collapse"],
        "caption-side" => &["top", "bottom"],
        "vertical-align" => &[
            "baseline",
            "middle",
            "top",
            "bottom",
            "text-top",
            "text-bottom",
            "sub",
            "super",
        ],
        "appearance" => &["auto", "none"],
        "pointer-events" => &[
            "auto",
            "none",
            "visiblepainted",
            "visiblefill",
            "visiblestroke",
            "visible",
            "painted",
            "fill",
            "stroke",
            "all",
            "bounding-box",
        ],
        "fill-rule" | "clip-rule" => &["nonzero", "evenodd"],
        "mask-type" => &["alpha", "luminance"],
        "stroke-linecap" => &["butt", "round", "square"],
        "stroke-linejoin" => &["miter", "round", "bevel"],
        "display" => &[
            "none",
            "contents",
            "block",
            "inline",
            "inline-block",
            "flow-root",
            "flex",
            "inline-flex",
            "grid",
            "inline-grid",
            "table",
            "inline-table",
            "table-row",
            "table-cell",
            "table-row-group",
            "table-header-group",
            "table-footer-group",
            "table-column",
            "table-column-group",
            "table-caption",
            "list-item",
        ],
        "visibility" => &["visible", "hidden", "collapse"],
        "position" => &["static", "relative", "absolute", "fixed", "sticky"],
        "list-style-type" => &[
            "none",
            "disc",
            "circle",
            "square",
            "decimal",
            "decimal-leading-zero",
            "lower-alpha",
            "upper-alpha",
            "lower-latin",
            "upper-latin",
            "lower-roman",
            "upper-roman",
        ],
        "list-style-position" => &["inside", "outside"],
        "list-style-image" => &["none"],
        "box-sizing" => &["content-box", "border-box"],
        "text-align" => &[
            "start",
            "end",
            "left",
            "right",
            "center",
            "justify",
            "match-parent",
        ],
        "text-transform" => &[
            "none",
            "capitalize",
            "uppercase",
            "lowercase",
            "full-width",
            "full-size-kana",
        ],
        "white-space" => &[
            "normal",
            "pre",
            "nowrap",
            "pre-wrap",
            "pre-line",
            "break-spaces",
        ],
        "direction" => &["ltr", "rtl"],
        "overflow-x" | "overflow-y" => &["visible", "hidden", "clip", "scroll", "auto"],
        "font-style" => &["normal", "italic", "oblique"],
        "cursor" => &[
            "auto",
            "default",
            "pointer",
            "text",
            "wait",
            "help",
            "move",
            "not-allowed",
            "none",
            "crosshair",
            "progress",
        ],
        _ => &[],
    };
    if !choices.is_empty() {
        return Ok(choices.contains(&id).then(|| id.into()));
    }
    if matches!(
        name,
        "opacity" | "fill-opacity" | "stroke-opacity" | "stop-opacity"
    ) {
        let v = match tokens {
            [
                Token {
                    kind: Kind::Number(v),
                    ..
                },
            ] => numeric(v),
            [
                Token {
                    kind: Kind::Percentage(v),
                    ..
                },
            ] => numeric(v).map(|v| v / 100.0),
            _ => None,
        };
        return Ok(v.map(number));
    }
    if name == "z-index" {
        return Ok(if id == "auto" {
            Some(id.into())
        } else if let [
            Token {
                kind: Kind::Number(v),
                ..
            },
        ] = tokens
        {
            numeric(v)
                .filter(|v| v.fract() == 0.0 && v.abs() <= f64::from(i32::MAX))
                .map(number)
        } else {
            None
        });
    }
    if name == "font-weight" {
        return Ok(if matches!(id, "normal" | "bold" | "bolder" | "lighter") {
            Some(id.into())
        } else if let [
            Token {
                kind: Kind::Number(v),
                ..
            },
        ] = tokens
        {
            numeric(v).filter(|n| *n >= 1.0 && *n <= 1000.0).map(number)
        } else {
            None
        });
    }
    if name == "font-family" {
        let mut groups = Vec::new();
        let mut start = 0;
        for end in 0..=tokens.len() {
            if end != tokens.len() && tokens[end].kind != Kind::Comma {
                continue;
            }
            let words = tokens[start..end]
                .iter()
                .filter(|t| t.kind != Kind::Space)
                .collect::<Vec<_>>();
            start = end + 1;
            if words.is_empty() {
                return Ok(None);
            }
            if words.len() == 1 && matches!(words[0].kind, Kind::String(_)) {
                groups.push(serialize(&[words[0].clone()]));
                continue;
            }
            let mut names = Vec::new();
            for t in words {
                if let Kind::Ident(n) = &t.kind {
                    if matches!(
                        n.to_ascii_lowercase().as_str(),
                        "initial" | "inherit" | "unset" | "revert" | "revert-layer" | "default"
                    ) {
                        return Ok(None);
                    }
                    names.push(n.clone());
                } else {
                    return Ok(None);
                }
            }
            if names.len() > 1 {
                groups.push(serialize(&[Token {
                    kind: Kind::String(names.join(" ")),
                    start: 0,
                    end: 0,
                }]));
            } else {
                let n = &names[0];
                groups.push(
                    if matches!(
                        n.to_ascii_lowercase().as_str(),
                        "serif"
                            | "sans-serif"
                            | "monospace"
                            | "cursive"
                            | "fantasy"
                            | "system-ui"
                            | "ui-serif"
                            | "ui-sans-serif"
                            | "ui-monospace"
                            | "ui-rounded"
                            | "math"
                            | "emoji"
                            | "fangsong"
                    ) {
                        n.to_ascii_lowercase()
                    } else {
                        n.clone()
                    },
                );
            }
        }
        return Ok(Some(groups.join(", ")));
    }
    if name == "line-height" {
        if id == "normal" {
            return Ok(Some(id.into()));
        }
        if let [
            Token {
                kind: Kind::Number(v),
                ..
            },
        ] = tokens
        {
            return Ok(numeric(v).filter(|v| *v >= 0.0).map(number));
        }
    }
    if name == "font-size"
        && matches!(
            id,
            "xx-small"
                | "x-small"
                | "small"
                | "medium"
                | "large"
                | "x-large"
                | "xx-large"
                | "xxx-large"
                | "smaller"
                | "larger"
        )
    {
        return Ok(Some(id.into()));
    }
    if matches!(
        name,
        "width"
            | "height"
            | "min-width"
            | "min-height"
            | "max-width"
            | "max-height"
            | "top"
            | "right"
            | "bottom"
            | "left"
    ) && crate::calc::valid(tokens)
    {
        return Ok(Some(serialize(tokens)));
    }
    let auto = name.starts_with("margin-")
        || matches!(
            name,
            "width" | "height" | "min-width" | "min-height" | "top" | "right" | "bottom" | "left"
        );
    if auto && id == "auto" || name.starts_with("max-") && id == "none" {
        return Ok(Some(id.into()));
    }
    Ok(length(
        tokens,
        name.starts_with("margin-") || matches!(name, "top" | "right" | "bottom" | "left"),
        !name.starts_with("border-"),
    ))
}
