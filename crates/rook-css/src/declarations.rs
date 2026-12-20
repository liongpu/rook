use crate::syntax::{block_end, trim};
use crate::{Kind, MAX_DECLARATIONS, Result, Token, normalize, serialize, tokenize};
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Declaration {
    pub name: String,
    pub value: String,
    pub important: bool,
    pub pending: Option<String>,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Declarations {
    pub entries: Vec<Declaration>,
}
pub fn property_names() -> Vec<&'static str> {
    crate::values::PROPERTIES
        .iter()
        .chain(crate::mask::PROPERTIES)
        .map(|p| p.0)
        .collect()
}
fn prop_name(name: &str) -> String {
    if name.starts_with("--") {
        name.into()
    } else {
        name.to_ascii_lowercase()
    }
}
const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
const BORDER_PARTS: [&str; 3] = ["width", "style", "color"];
fn border_sides(name: &str) -> Option<&'static [&'static str]> {
    if name == "border" {
        return Some(&SIDES);
    }
    SIDES
        .iter()
        .position(|side| name.strip_prefix("border-") == Some(*side))
        .map(|index| &SIDES[index..index + 1])
}
pub fn shorthand(name: &str) -> Option<Vec<String>> {
    if let Some(names) = crate::font::names(name) {
        return Some(names.iter().map(|s| s.to_string()).collect());
    }
    if let Some(names) = crate::grid::names(name) {
        return Some(names.iter().map(|s| s.to_string()).collect());
    }
    if let Some(names) = crate::flex::names(name) {
        return Some(names.iter().map(|n| n.to_string()).collect());
    }
    if let Some(sides) = border_sides(name) {
        return Some(
            sides
                .iter()
                .flat_map(|side| BORDER_PARTS.map(|part| format!("border-{side}-{part}")))
                .collect(),
        );
    }
    match name {
        "overflow" => Some(vec!["overflow-x".into(), "overflow-y".into()]),
        "list-style" => Some(
            ["list-style-type", "list-style-position", "list-style-image"]
                .map(str::to_owned)
                .to_vec(),
        ),
        "margin" | "padding" => Some(
            ["top", "right", "bottom", "left"]
                .map(|s| format!("{name}-{s}"))
                .to_vec(),
        ),
        "border-color" | "border-style" | "border-width" => {
            Some(SIDES.map(|s| format!("border-{s}-{}", &name[7..])).to_vec())
        }
        _ => None,
    }
}
pub(crate) fn components(tokens: &[Token]) -> Result<Vec<&[Token]>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        if tokens[at].kind == Kind::Space {
            at += 1;
            continue;
        }
        let start = at;
        if matches!(tokens[at].kind, Kind::Function(_) | Kind::Open(_)) {
            at = block_end(tokens, at)?
                .unwrap()
                .min(tokens.len().saturating_sub(1))
                + 1;
        } else {
            at += 1;
        }
        out.push(&tokens[start..at]);
    }
    Ok(out)
}
pub fn variables_valid(tokens: &[Token]) -> Result<bool> {
    for (at, t) in tokens.iter().enumerate() {
        if let Kind::Function(name) = &t.kind
            && name.eq_ignore_ascii_case("var")
        {
            let end = block_end(tokens, at)?.unwrap();
            let args = trim(&tokens[at + 1..end]);
            if !matches!(args.first().map(|t|&t.kind),Some(Kind::Ident(n)) if n.starts_with("--")&&n.len()>2)
            {
                return Ok(false);
            }
            let rest = trim(&args[1..]);
            if !rest.is_empty() && rest[0].kind != Kind::Comma {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
fn balanced(tokens: &[Token]) -> bool {
    let mut stack = Vec::new();
    for t in tokens {
        match t.kind {
            Kind::Bad | Kind::Semi => return false,
            Kind::Function(_) => stack.push(')'),
            Kind::Open(c) => stack.push(crate::syntax::closing(c)),
            Kind::Close(c) if stack.pop() != Some(c) => return false,
            _ => {}
        }
    }
    stack.is_empty()
}
impl Declarations {
    pub fn parse(source: &str) -> Result<Self> {
        Self::parse_tokens(&tokenize(source)?)
    }
    pub fn parse_tokens(tokens: &[Token]) -> Result<Self> {
        let mut out = Self::default();
        let mut at = 0;
        let mut count = 0;
        while at < tokens.len() {
            if matches!(tokens[at].kind, Kind::Space | Kind::Semi) {
                at += 1;
                continue;
            }
            let start = at;
            while at < tokens.len() && tokens[at].kind != Kind::Semi {
                if matches!(tokens[at].kind, Kind::Open(_) | Kind::Function(_)) {
                    at = block_end(tokens, at)?.unwrap().saturating_add(1);
                } else {
                    at += 1;
                }
            }
            let row = trim(&tokens[start..at.min(tokens.len())]);
            count += 1;
            if count > MAX_DECLARATIONS {
                return Err("CSS declaration count limit exceeded".into());
            }
            let Some(Token {
                kind: Kind::Ident(name),
                ..
            }) = row.first()
            else {
                continue;
            };
            let name = prop_name(name);
            let rest = trim(&row[1..]);
            if rest.first().map(|t| &t.kind) != Some(&Kind::Colon) {
                continue;
            }
            let mut value = trim(&rest[1..]);
            let mut important = false;
            if matches!(value.last().map(|t|&t.kind),Some(Kind::Ident(n)) if n.eq_ignore_ascii_case("important"))
            {
                let tail = trim(&value[..value.len() - 1]);
                if tail.last().map(|t| &t.kind) == Some(&Kind::Delim('!')) {
                    important = true;
                    value = trim(&tail[..tail.len() - 1]);
                }
            }
            if !balanced(value) || !variables_valid(value)? {
                continue;
            }
            for d in Self::prepare(&name, value, important)? {
                out.put(d, true);
            }
        }
        out.entries.sort_by_key(|d| d.important);
        Ok(out)
    }
    fn prepare(name: &str, tokens: &[Token], important: bool) -> Result<Vec<Declaration>> {
        if crate::font::names(name).is_some() {
            return crate::font::prepare(name, tokens, important);
        }
        if let Some(names) = shorthand(name) {
            let vars = tokens
                .iter()
                .any(|t| matches!(&t.kind,Kind::Function(n) if n.eq_ignore_ascii_case("var")));
            if vars {
                let value = serialize(tokens);
                let name_of_shorthand = name.to_owned();
                return Ok(names
                    .into_iter()
                    .map(|name| Declaration {
                        name,
                        value: value.clone(),
                        important,
                        pending: Some(name_of_shorthand.clone()),
                    })
                    .collect());
            }
            if crate::grid::names(name).is_some() {
                return Ok(crate::grid::prepare(names, tokens, important));
            }
            if crate::flex::names(name).is_some() {
                return crate::flex::prepare(name, tokens, important);
            }
            let parts = components(tokens)?;
            if name == "list-style" {
                return list_style_declarations(names, &parts, important);
            }
            if border_sides(name).is_some() {
                return border_declarations(names, &parts, important);
            }
            if parts.is_empty() || parts.len() > if name == "overflow" { 2 } else { 4 } {
                return Ok(Vec::new());
            }
            if parts.len()>1 && parts.iter().any(|t|matches!(t, [Token{kind:Kind::Ident(n),..}] if matches!(n.to_ascii_lowercase().as_str(),"inherit"|"initial"|"unset"|"revert"))){return Ok(Vec::new());}
            let parts = [
                parts[0],
                *parts.get(1).unwrap_or(&parts[0]),
                *parts.get(2).unwrap_or(&parts[0]),
                *parts.get(3).or(parts.get(1)).unwrap_or(&parts[0]),
            ];
            let mut out = Vec::new();
            for (name, tokens) in names.into_iter().zip(parts) {
                let Some(value) = normalize(&name, tokens)? else {
                    return Ok(Vec::new());
                };
                out.push(Declaration {
                    name,
                    value,
                    important,
                    pending: None,
                });
            }
            return Ok(out);
        }
        Ok(normalize(name, tokens)?
            .map(|value| Declaration {
                name: name.into(),
                value,
                important,
                pending: None,
            })
            .into_iter()
            .collect())
    }
    fn put(&mut self, entry: Declaration, css_text: bool) {
        if let Some(at) = self.entries.iter().position(|d| d.name == entry.name) {
            if css_text {
                if self.entries[at].important && !entry.important {
                    return;
                }
                self.entries.remove(at);
                self.entries.push(entry);
            } else {
                self.entries[at] = entry;
            }
        } else {
            self.entries.push(entry);
        }
    }
    pub fn set(&mut self, name: &str, value: &str, priority: &str) -> Result<bool> {
        let name = prop_name(name);
        if value.is_empty() {
            return Ok(self.remove(&name).is_some());
        }
        if !priority.is_empty() && !priority.eq_ignore_ascii_case("important") {
            return Ok(false);
        }
        let tokens = tokenize(value)?;
        if !balanced(&tokens) || !variables_valid(&tokens)? {
            return Ok(false);
        }
        let prepared = Self::prepare(&name, trim(&tokens), !priority.is_empty())?;
        if prepared.is_empty() {
            return Ok(false);
        }
        let before = self.clone();
        for entry in prepared {
            self.put(entry, false);
        }
        Ok(*self != before)
    }
    pub fn get(&self, name: &str) -> String {
        let name = prop_name(name);
        if let Some(names) = shorthand(&name) {
            let entries = names
                .iter()
                .map(|n| self.entries.iter().find(|d| d.name == *n))
                .collect::<Option<Vec<_>>>();
            if let Some(entries) = entries
                && entries.iter().all(|d| d.important == entries[0].important)
            {
                if entries.iter().all(|d| {
                    d.pending.as_deref() == Some(name.as_str()) && d.value == entries[0].value
                }) {
                    return entries[0].value.clone();
                }
                if entries.iter().any(|d| d.pending.is_some()) {
                    return String::new();
                }
                if entries.iter().all(|d| d.value == entries[0].value)
                    && matches!(
                        entries[0].value.as_str(),
                        "inherit" | "initial" | "unset" | "revert"
                    )
                {
                    return entries[0].value.clone();
                }
                if crate::font::names(&name).is_some() {
                    return crate::font::serialize_value(&name, &entries);
                }
                if crate::flex::names(&name).is_some() {
                    return crate::flex::serialized(&name, &entries);
                }
                let v = entries.iter().map(|d| d.value.as_str()).collect::<Vec<_>>();
                if border_sides(&name).is_some() {
                    let sides = v.as_chunks::<3>().0;
                    return if sides.iter().all(|side| *side == sides[0]) {
                        sides[0].join(" ")
                    } else {
                        String::new()
                    };
                }
                if crate::grid::names(&name).is_some() {
                    return crate::grid::serialize_placement(&v);
                }
                if name == "overflow" {
                    return if v[0] == v[1] {
                        v[0].into()
                    } else {
                        v.join(" ")
                    };
                }
                if name == "list-style" {
                    let [kind, position, _] = v.as_slice() else {
                        return String::new();
                    };
                    return match (*kind, *position) {
                        ("disc", "outside") => "outside".into(),
                        ("disc", position) => position.into(),
                        (kind, "outside") => kind.into(),
                        (kind, position) => format!("{position} {kind}"),
                    };
                }
                let count = if v[1] != v[3] {
                    4
                } else if v[0] != v[2] {
                    3
                } else if v[0] != v[1] {
                    2
                } else {
                    1
                };
                return v[..count].join(" ");
            }
            return String::new();
        }
        self.entries
            .iter()
            .find(|d| d.name == name && d.pending.is_none())
            .map_or_else(String::new, |d| d.value.clone())
    }
    pub fn priority(&self, name: &str) -> String {
        let name = prop_name(name);
        let names = shorthand(&name).unwrap_or_else(|| vec![name]);
        if names
            .iter()
            .all(|n| self.entries.iter().any(|d| d.name == *n && d.important))
        {
            "important".into()
        } else {
            String::new()
        }
    }
    pub fn remove(&mut self, name: &str) -> Option<String> {
        let name = prop_name(name);
        let value = self.get(&name);
        let names = shorthand(&name).unwrap_or_else(|| vec![name]);
        let count = self.entries.len();
        self.entries.retain(|d| !names.contains(&d.name));
        (count != self.entries.len()).then_some(value)
    }
    pub fn css_text(&self) -> String {
        let mut out = Vec::new();
        let mut used = std::collections::BTreeSet::new();
        for d in &self.entries {
            if used.contains(&d.name) {
                continue;
            }
            let font_group = ["font", "font-variant", "font-synthesis"]
                .into_iter()
                .find(|g| {
                    crate::font::names(g).is_some_and(|names| names.contains(&d.name.as_str()))
                        && !self.get(g).is_empty()
                });
            let flex_group = ["flex", "flex-flow", "gap"].into_iter().find(|g| {
                crate::flex::names(g).is_some_and(|n| n.contains(&d.name.as_str()))
                    && !self.get(g).is_empty()
            });
            let pending_group = d
                .pending
                .as_deref()
                .filter(|g| border_sides(g).is_some() || crate::grid::names(g).is_some());
            let grid_group = ["grid-area", "grid-row", "grid-column"]
                .into_iter()
                .find(|g| {
                    crate::grid::names(g).is_some_and(|n| n.contains(&d.name.as_str()))
                        && !self.get(g).is_empty()
                });
            let group = if pending_group.is_some() {
                pending_group
            } else if grid_group.is_some() {
                grid_group
            } else if flex_group.is_some() {
                flex_group
            } else if font_group.is_some() {
                font_group
            } else if d.name.starts_with("margin-") {
                Some("margin")
            } else if d.name.starts_with("padding-") {
                Some("padding")
            } else if d.name.starts_with("border-") && d.name.ends_with("-color") {
                Some("border-color")
            } else if d.name.starts_with("border-") && d.name.ends_with("-width") {
                Some("border-width")
            } else if d.name.starts_with("border-") && d.name.ends_with("-style") {
                Some("border-style")
            } else if d.name.starts_with("overflow-") {
                Some("overflow")
            } else if d.name.starts_with("list-style-") {
                Some("list-style")
            } else {
                None
            };
            let (name, value, important) = if let Some(g) = group
                && !self.get(g).is_empty()
            {
                used.extend(shorthand(g).unwrap());
                (g.to_owned(), self.get(g), !self.priority(g).is_empty())
            } else {
                (d.name.clone(), d.value.clone(), d.important)
            };
            // Pending shorthand values are serialized by their original shorthand, never as native markers.
            let value = if d.pending.is_some() && self.get(d.pending.as_deref().unwrap()).is_empty()
            {
                String::new()
            } else {
                value
            };
            out.push(format!(
                "{name}: {value}{};",
                if important { " !important" } else { "" }
            ));
        }
        out.join(" ")
    }
}

fn list_style_declarations(
    names: Vec<String>,
    parts: &[&[Token]],
    important: bool,
) -> Result<Vec<Declaration>> {
    let mut values = ["disc".to_owned(), "outside".to_owned(), "none".to_owned()];
    if parts.is_empty() || parts.len() > 3 {
        return Ok(Vec::new());
    }
    if let [part] = parts
        && let Some(value) = normalize("list-style-type", part)?
        && matches!(value.as_str(), "initial" | "inherit" | "unset" | "revert")
    {
        values.fill(value);
    } else {
        let mut marker = None;
        let mut position = None;
        let mut none = 0;
        for part in parts {
            if let Some(value) = normalize("list-style-type", part)? {
                match value.as_str() {
                    "inherit" | "initial" | "unset" | "revert" => return Ok(Vec::new()),
                    "none" => none += 1,
                    _ if marker.is_none() => marker = Some(value),
                    _ => return Ok(Vec::new()),
                }
            } else if position.is_none()
                && let Some(value) = normalize("list-style-position", part)?
            {
                position = Some(value);
            } else {
                return Ok(Vec::new());
            }
        }
        if none > if marker.is_some() { 1 } else { 2 } {
            return Ok(Vec::new());
        }
        if let Some(marker) = marker {
            values[0] = marker;
        } else if none > 0 {
            values[0] = "none".into();
        }
        if let Some(position) = position {
            values[1] = position;
        }
    }
    Ok(names
        .into_iter()
        .zip(values)
        .map(|(name, value)| Declaration {
            name,
            value,
            important,
            pending: None,
        })
        .collect())
}

fn border_declarations(
    names: Vec<String>,
    parts: &[&[Token]],
    important: bool,
) -> Result<Vec<Declaration>> {
    let mut values = ["medium".into(), "none".into(), "currentcolor".into()];
    let mut seen = [false; 3];
    if parts.is_empty() || parts.len() > 3 {
        return Ok(Vec::new());
    }
    if let [
        [
            Token {
                kind: Kind::Ident(word),
                ..
            },
        ],
    ] = parts
        && matches!(
            word.to_ascii_lowercase().as_str(),
            "inherit" | "initial" | "unset" | "revert"
        )
    {
        values.fill(word.to_ascii_lowercase());
    } else {
        for part in parts {
            let mut matched = false;
            for (index, property) in ["border-top-width", "border-top-style", "border-top-color"]
                .iter()
                .enumerate()
            {
                if !seen[index]
                    && let Some(value) = normalize(property, part)?
                    && !matches!(value.as_str(), "inherit" | "initial" | "unset" | "revert")
                {
                    seen[index] = true;
                    values[index] = value;
                    matched = true;
                    break;
                }
            }
            if !matched {
                return Ok(Vec::new());
            }
        }
    }
    Ok(names
        .into_iter()
        .enumerate()
        .map(|(i, name)| Declaration {
            name,
            value: values[i % 3].clone(),
            important,
            pending: None,
        })
        .collect())
}
