//! Bounded media evaluation over an explicit virtual viewport, never host IO.
use crate::syntax::{block_end, trim};
use crate::{Kind, Result, Token};
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Environment {
    pub width: u32,
    pub height: u32,
}
impl Default for Environment {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
        }
    }
}
impl Environment {
    pub fn validate(self) -> Result<Self> {
        if !(1..=16384).contains(&self.width) || !(1..=16384).contains(&self.height) {
            Err("viewport dimensions must be 1..16384 CSS pixels".into())
        } else {
            Ok(self)
        }
    }
    pub fn query(self, source: &str) -> Result<(String, bool)> {
        let matches = self.matches(source)?;
        let tokens = crate::tokenize(source)?;
        let mut rows = Vec::new();
        let mut start = 0;
        let mut at = 0;
        while at <= tokens.len() {
            if at == tokens.len() || tokens[at].kind == Kind::Comma {
                let t = trim(&tokens[start..at]);
                rows.push(if t.is_empty() && tokens.is_empty() {
                    String::new()
                } else if !query_shape(t, 0) {
                    "not all".into()
                } else {
                    canonical(t)
                });
                start = at + 1;
            } else if matches!(tokens[at].kind, Kind::Open(_) | Kind::Function(_)) {
                at = block_end(&tokens, at)?.unwrap();
            }
            at += 1;
        }
        Ok((rows.join(", "), matches))
    }
    pub fn matches(self, source: &str) -> Result<bool> {
        if source.len() > 4096 {
            return Err("media query byte limit exceeded".into());
        }
        if source.trim().is_empty() {
            return Ok(true);
        }
        let tokens = crate::tokenize(source)?;
        let mut start = 0;
        let mut at = 0;
        let mut matched = false;
        while at <= tokens.len() {
            if at == tokens.len() || tokens[at].kind == Kind::Comma {
                matched |= query(trim(&tokens[start..at]), self, 0) == Some(true);
                start = at + 1;
            } else if matches!(tokens[at].kind, Kind::Open(_) | Kind::Function(_)) {
                at = block_end(&tokens, at)?.unwrap();
            }
            at += 1;
        }
        Ok(matched)
    }
}
fn ident(t: &Token, s: &str) -> bool {
    matches!(&t.kind,Kind::Ident(v) if v.eq_ignore_ascii_case(s))
}
fn not(v: Option<bool>) -> Option<bool> {
    v.map(|v| !v)
}
fn and(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    if a == Some(false) || b == Some(false) {
        Some(false)
    } else {
        a.zip(b).map(|(a, b)| a && b)
    }
}
fn or(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    if a == Some(true) || b == Some(true) {
        Some(true)
    } else {
        a.zip(b).map(|(a, b)| a || b)
    }
}
fn query(t: &[Token], env: Environment, depth: usize) -> Option<bool> {
    let t = trim(t);
    if t.is_empty() || depth > 32 {
        return None;
    }
    let mut at = 0;
    let negate = ident(&t[0], "not");
    let only = ident(&t[0], "only");
    if negate || only {
        at += 1;
        while at < t.len() && t[at].kind == Kind::Space {
            at += 1;
        }
    }
    if let Some(Token {
        kind: Kind::Ident(ty),
        ..
    }) = t.get(at)
    {
        if matches!(
            ty.to_ascii_lowercase().as_str(),
            "not" | "only" | "and" | "or"
        ) {
            return None;
        }
        let active = matches!(ty.to_ascii_lowercase().as_str(), "all" | "screen");
        at += 1;
        let rest = trim(&t[at..]);
        let value = if rest.is_empty() {
            Some(active)
        } else if ident(&rest[0], "and") {
            and(Some(active), condition(trim(&rest[1..]), env, depth + 1))
        } else {
            return None;
        };
        return if negate { not(value) } else { value };
    }
    if only {
        return None;
    }
    condition(t, env, depth + 1)
}
fn condition(t: &[Token], env: Environment, depth: usize) -> Option<bool> {
    let t = trim(t);
    if depth > 32 || t.is_empty() {
        return None;
    }
    if ident(&t[0], "not") {
        let (value, end) = group(trim(&t[1..]), env, depth + 1)?;
        return if trim(&trim(&t[1..])[end..]).is_empty() {
            not(value)
        } else {
            None
        };
    }
    let (mut value, mut at) = group(t, env, depth + 1)?;
    let mut operator = None;
    loop {
        while at < t.len() && t[at].kind == Kind::Space {
            at += 1
        }
        if at == t.len() {
            return value;
        }
        let is_and = ident(&t[at], "and");
        if !is_and && !ident(&t[at], "or") {
            return None;
        }
        if operator.is_some_and(|v| v != is_and) {
            return None;
        }
        operator = Some(is_and);
        at += 1;
        while at < t.len() && t[at].kind == Kind::Space {
            at += 1
        }
        let (next, end) = group(&t[at..], env, depth + 1)?;
        at += end;
        value = if is_and {
            and(value, next)
        } else {
            or(value, next)
        };
    }
}
fn group(t: &[Token], env: Environment, depth: usize) -> Option<(Option<bool>, usize)> {
    if depth > 32 || t.first()?.kind != Kind::Open('(') {
        return None;
    }
    let end = block_end(t, 0).ok()??;
    if end >= t.len() {
        return None;
    }
    let body = trim(&t[1..end]);
    let value = if body
        .first()
        .is_some_and(|v| v.kind == Kind::Open('(') || ident(v, "not"))
    {
        condition(body, env, depth + 1)
    } else {
        feature(body, env)
    };
    Some((value, end + 1))
}
fn finite(v: &str) -> Option<f64> {
    v.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() <= 1e12)
}
fn number(t: &[Token]) -> Option<f64> {
    match t {
        [
            Token {
                kind: Kind::Number(v),
                ..
            },
        ] => finite(v),
        _ => None,
    }
}
fn metric(name: &str, t: &[Token]) -> Option<f64> {
    let t = trim(t);
    if matches!(name, "width" | "height") {
        return match t {
            [
                Token {
                    kind: Kind::Number(v),
                    ..
                },
            ] if finite(v)? == 0.0 => Some(0.0),
            [
                Token {
                    kind: Kind::Dimension(v, u),
                    ..
                },
            ] => {
                let n = finite(v)?;
                let scale = match u.to_ascii_lowercase().as_str() {
                    "px" => 1.0,
                    "em" | "rem" => 16.0,
                    "in" => 96.0,
                    "cm" => 96.0 / 2.54,
                    "mm" => 96.0 / 25.4,
                    "q" => 96.0 / 101.6,
                    "pt" => 96.0 / 72.0,
                    "pc" => 16.0,
                    _ => return None,
                };
                Some(n * scale)
            }
            _ => None,
        };
    }
    if name == "resolution" {
        return match t {
            [
                Token {
                    kind: Kind::Dimension(v, u),
                    ..
                },
            ] => {
                let n = finite(v)?;
                let scale = match u.to_ascii_lowercase().as_str() {
                    "dppx" | "x" => 1.0,
                    "dpi" => 1.0 / 96.0,
                    "dpcm" => 2.54 / 96.0,
                    _ => return None,
                };
                (n >= 0.0).then_some(n * scale)
            }
            _ => None,
        };
    }
    if name == "aspect-ratio" {
        if let Some(n) = number(t) {
            return (n >= 0.0).then_some(n);
        }
        let parts = t
            .iter()
            .filter(|t| t.kind != Kind::Space)
            .cloned()
            .collect::<Vec<_>>();
        if let [
            a,
            Token {
                kind: Kind::Delim('/'),
                ..
            },
            b,
        ] = parts.as_slice()
        {
            let a = number(std::slice::from_ref(a))?;
            let b = number(std::slice::from_ref(b))?;
            return (a >= 0.0 && b > 0.0).then_some(a / b);
        }
        return None;
    }
    number(t).filter(|v| v.fract() == 0.0 && (name != "grid" || *v == 0.0 || *v == 1.0))
}
fn actual(name: &str, env: Environment) -> Option<f64> {
    Some(match name {
        "width" => f64::from(env.width),
        "height" => f64::from(env.height),
        "aspect-ratio" => f64::from(env.width) / f64::from(env.height),
        "resolution" => 1.0,
        "color" => 8.0,
        "color-index" | "monochrome" | "grid" => 0.0,
        _ => return None,
    })
}
fn compare(a: f64, b: f64, op: &str) -> bool {
    match op {
        "=" => a == b,
        "<" => a < b,
        "<=" => a <= b,
        ">" => a > b,
        ">=" => a >= b,
        _ => false,
    }
}
fn feature(t: &[Token], env: Environment) -> Option<bool> {
    if let [
        Token {
            kind: Kind::Ident(n),
            ..
        },
    ] = t
    {
        let n = n.to_ascii_lowercase();
        if let Some(v) = actual(&n, env) {
            return Some(v != 0.0);
        }
        return match n.as_str() {
            "orientation"
            | "hover"
            | "any-hover"
            | "pointer"
            | "any-pointer"
            | "prefers-color-scheme"
            | "dynamic-range" => Some(true),
            "prefers-reduced-motion"
            | "prefers-reduced-transparency"
            | "prefers-contrast"
            | "forced-colors"
            | "inverted-colors" => Some(false),
            _ => None,
        };
    }
    if t.len() >= 3
        && t[1..]
            .iter()
            .find(|t| t.kind != Kind::Space)
            .is_some_and(|t| t.kind == Kind::Colon)
    {
        let Kind::Ident(name) = &t[0].kind else {
            return None;
        };
        let colon = t.iter().position(|t| t.kind == Kind::Colon)?;
        let value = trim(&t[colon + 1..]);
        let name = name.to_ascii_lowercase();
        let (base, op) = if let Some(n) = name.strip_prefix("min-") {
            (n, ">=")
        } else if let Some(n) = name.strip_prefix("max-") {
            (n, "<=")
        } else {
            (name.as_str(), "=")
        };
        if base == "grid" && op != "=" {
            return None;
        }
        if let Some(a) = actual(base, env) {
            return metric(base, value).map(|b| compare(a, b, op));
        }
        if op != "=" {
            return None;
        }
        let [
            Token {
                kind: Kind::Ident(v),
                ..
            },
        ] = value
        else {
            return None;
        };
        let v = v.to_ascii_lowercase();
        let (allowed, wanted): (&[&str], &str) = match base {
            "orientation" => (
                &["portrait", "landscape"],
                if env.width > env.height {
                    "landscape"
                } else {
                    "portrait"
                },
            ),
            "hover" | "any-hover" => (&["none", "hover"], "hover"),
            "pointer" | "any-pointer" => (&["none", "coarse", "fine"], "fine"),
            "prefers-color-scheme" => (&["light", "dark"], "light"),
            "prefers-reduced-motion" | "prefers-reduced-transparency" => {
                (&["no-preference", "reduce"], "no-preference")
            }
            "prefers-contrast" => (
                &["no-preference", "more", "less", "custom"],
                "no-preference",
            ),
            "forced-colors" => (&["none", "active"], "none"),
            "inverted-colors" => (&["none", "inverted"], "none"),
            "dynamic-range" => (&["standard", "high"], "standard"),
            _ => return None,
        };
        return allowed.contains(&v.as_str()).then_some(v == wanted);
    }
    // Numeric MQ4 ranges, including a monotonic two-sided chain.
    let mut pieces = Vec::new();
    let mut ops = Vec::new();
    let mut start = 0;
    let mut at = 0;
    while at < t.len() {
        if let Kind::Delim(c @ ('<' | '>' | '=')) = t[at].kind {
            pieces.push(trim(&t[start..at]));
            let mut op = c.to_string();
            at += 1;
            if at < t.len() && t[at].kind == Kind::Delim('=') && c != '=' {
                op.push('=');
                at += 1
            }
            ops.push(op);
            start = at;
        } else {
            at += 1
        }
    }
    pieces.push(trim(&t[start..]));
    if !(ops.len() == 1 || ops.len() == 2) {
        return None;
    }
    let names = pieces
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            if let [
                Token {
                    kind: Kind::Ident(n),
                    ..
                },
            ] = t
            {
                Some((i, n.to_ascii_lowercase()))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    if names.len() != 1 {
        return None;
    }
    let (index, name) = &names[0];
    if name == "grid" {
        return None;
    }
    let a = actual(name, env)?;
    if ops.len() == 2
        && (*index != 1
            || !((ops[0].starts_with('<') && ops[1].starts_with('<'))
                || (ops[0].starts_with('>') && ops[1].starts_with('>'))))
    {
        return None;
    }
    let values = pieces
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if i == *index {
                Some(a)
            } else {
                metric(name, t)
            }
        })
        .collect::<Option<Vec<_>>>()?;
    Some(
        ops.iter()
            .enumerate()
            .all(|(i, op)| compare(values[i], values[i + 1], op)),
    )
}

fn canonical(tokens: &[Token]) -> String {
    let mut out = String::new();
    let mut at = 0;
    while at < tokens.len() {
        let token = &tokens[at];
        if token.kind == Kind::Open('(')
            && let Some(end) = block_end(tokens, at).ok().flatten()
            && end < tokens.len()
        {
            let body = trim(&tokens[at + 1..end]);
            if !condition_shape(body, 0) && feature(body, crate::Environment::default()).is_none() {
                out.push_str(&crate::serialize(&tokens[at..=end]));
                at = end + 1;
                continue;
            }
        }
        match &token.kind {
            Kind::Colon => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(": ");
            }
            Kind::Space => {
                if !out.is_empty() && !out.ends_with([' ', '(']) {
                    out.push(' ');
                }
            }
            Kind::Close(')') => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push(')');
            }
            Kind::Delim(c @ ('<' | '>' | '=' | '/')) => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push(' ');
                out.push(*c);
                if *c != '='
                    && tokens
                        .get(at + 1)
                        .is_some_and(|t| t.kind == Kind::Delim('='))
                {
                    out.push('=');
                    at += 1;
                }
                out.push(' ');
            }
            _ => {
                let kind = match &token.kind {
                    Kind::Ident(n) => Kind::Ident(n.to_ascii_lowercase()),
                    Kind::Dimension(n, u) => Kind::Dimension(
                        finite(n).map(crate::number).unwrap_or_else(|| n.clone()),
                        u.to_ascii_lowercase(),
                    ),
                    Kind::Number(n) => {
                        Kind::Number(finite(n).map(crate::number).unwrap_or_else(|| n.clone()))
                    }
                    k => k.clone(),
                };
                let token = Token {
                    kind,
                    start: 0,
                    end: 0,
                };
                out.push_str(&crate::serialize(&[token]));
            }
        }
        at += 1;
    }
    out.trim().into()
}

fn query_shape(t: &[Token], depth: usize) -> bool {
    let t = trim(t);
    if depth > 32 || t.is_empty() {
        return false;
    }
    let mut at = 0;
    if ident(&t[0], "not") || ident(&t[0], "only") {
        at += 1;
        while at < t.len() && t[at].kind == Kind::Space {
            at += 1;
        }
    }
    if let Some(Token {
        kind: Kind::Ident(n),
        ..
    }) = t.get(at)
    {
        if matches!(
            n.to_ascii_lowercase().as_str(),
            "not" | "only" | "and" | "or"
        ) {
            return false;
        }
        let rest = trim(&t[at + 1..]);
        return rest.is_empty()
            || (ident(&rest[0], "and") && condition_shape(trim(&rest[1..]), depth + 1));
    }
    !ident(&t[0], "only") && condition_shape(t, depth + 1)
}
fn condition_shape(t: &[Token], depth: usize) -> bool {
    let t = trim(t);
    if depth > 32 || t.is_empty() {
        return false;
    }
    let neg = ident(&t[0], "not");
    let t = if neg { trim(&t[1..]) } else { t };
    let mut at = 0;
    let mut op = None;
    loop {
        if t.get(at).is_none_or(|v| v.kind != Kind::Open('(')) {
            return false;
        }
        let Some(end) = block_end(t, at).ok().flatten() else {
            return false;
        };
        if end >= t.len() {
            return false;
        }
        at = end + 1;
        while at < t.len() && t[at].kind == Kind::Space {
            at += 1
        }
        if at == t.len() {
            return true;
        }
        if neg {
            return false;
        }
        let is_and = ident(&t[at], "and");
        if !is_and && !ident(&t[at], "or") {
            return false;
        }
        if op.is_some_and(|v| v != is_and) {
            return false;
        }
        op = Some(is_and);
        at += 1;
        while at < t.len() && t[at].kind == Kind::Space {
            at += 1
        }
    }
}
