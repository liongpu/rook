//! Grid declarations and bounded track/placement grammar shared with layout.
use crate::{Declaration, Kind, Result, Token, serialize, tokenize};
use std::collections::BTreeMap;

pub const MAX_GRID_TRACKS: usize = 128;

#[derive(Clone, Debug)]
pub enum GridBreadth {
    Length(String),
    Auto,
    MinContent,
    MaxContent,
    Fraction(f64),
}
#[derive(Clone, Debug)]
pub struct GridTrack {
    pub min: GridBreadth,
    pub max: GridBreadth,
    pub fit: Option<String>,
}
#[derive(Clone, Copy, Debug)]
pub struct GridArea {
    pub row: usize,
    pub column: usize,
    pub rows: usize,
    pub columns: usize,
}
#[derive(Default)]
pub struct GridAreas {
    pub rows: usize,
    pub columns: usize,
    pub names: BTreeMap<String, GridArea>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum GridLine {
    Auto,
    Index(i32),
    Span(usize),
    Named(String),
}

fn ident(token: &Token, name: &str) -> bool {
    matches!(&token.kind, Kind::Ident(value) if value.eq_ignore_ascii_case(name))
}
fn integer(token: &Token) -> Option<i32> {
    let Kind::Number(value) = &token.kind else {
        return None;
    };
    value
        .parse::<i32>()
        .ok()
        .filter(|number| number.unsigned_abs() <= MAX_GRID_TRACKS as u32)
}
fn line(tokens: &[Token]) -> Option<GridLine> {
    let tokens: Vec<_> = tokens
        .iter()
        .filter(|token| token.kind != Kind::Space)
        .collect();
    match tokens.as_slice() {
        [token] if ident(token, "auto") => Some(GridLine::Auto),
        [token] if ident(token, "span") => None,
        [token] => match &token.kind {
            Kind::Number(_) => integer(token).filter(|&n| n != 0).map(GridLine::Index),
            Kind::Ident(name) if !name.eq_ignore_ascii_case("default") => {
                Some(GridLine::Named(name.clone()))
            }
            _ => None,
        },
        [a, b] => {
            let count = if ident(a, "span") {
                b
            } else if ident(b, "span") {
                a
            } else {
                return None;
            };
            integer(count)
                .filter(|&n| n > 0)
                .map(|n| GridLine::Span(n as usize))
        }
        _ => None,
    }
}
pub fn grid_line(source: &str) -> Result<GridLine> {
    line(&tokenize(source)?).ok_or_else(|| "invalid computed grid line".into())
}
fn breadth(tokens: &[Token]) -> Option<GridBreadth> {
    let [token] = crate::syntax::trim(tokens) else {
        return None;
    };
    match &token.kind {
        Kind::Ident(name) => match name.to_ascii_lowercase().as_str() {
            "auto" => Some(GridBreadth::Auto),
            "min-content" => Some(GridBreadth::MinContent),
            "max-content" => Some(GridBreadth::MaxContent),
            _ => None,
        },
        Kind::Dimension(value, unit) if unit.eq_ignore_ascii_case("fr") => {
            crate::values::numeric(value)
                .filter(|v| *v >= 0.)
                .map(GridBreadth::Fraction)
        }
        _ => crate::values::length(tokens, false, true).map(GridBreadth::Length),
    }
}
fn arguments(tokens: &[Token]) -> Vec<&[Token]> {
    // The supported track functions contain no nested comma except when repeat
    // encloses a minmax. Preserve that function as one component.
    let mut out = Vec::new();
    let mut depth: usize = 0;
    let mut start = 0;
    for (i, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Function(_) | Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth = depth.saturating_sub(1),
            Kind::Comma if depth == 0 => {
                out.push(crate::syntax::trim(&tokens[start..i]));
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(crate::syntax::trim(&tokens[start..]));
    out
}
fn tracks(tokens: &[Token], repeat: bool) -> Result<Option<Vec<GridTrack>>> {
    if tokens.len() == 1 && ident(&tokens[0], "none") {
        return Ok(repeat.then(Vec::new));
    }
    let mut out = Vec::new();
    for component in crate::declarations::components(tokens)? {
        if let Some(max) = breadth(component) {
            let min = if matches!(max, GridBreadth::Fraction(_)) {
                GridBreadth::Auto
            } else {
                max.clone()
            };
            out.push(GridTrack {
                min,
                max,
                fit: None,
            });
        } else if let [first, args @ .., last] = component
            && let Kind::Function(name) = &first.kind
            && last.kind == Kind::Close(')')
        {
            match (
                name.to_ascii_lowercase().as_str(),
                arguments(args).as_slice(),
            ) {
                ("minmax", [a, b]) => {
                    let (Some(min), Some(max)) = (breadth(a), breadth(b)) else {
                        return Ok(None);
                    };
                    if matches!(min, GridBreadth::Fraction(_)) {
                        return Ok(None);
                    }
                    out.push(GridTrack {
                        min,
                        max,
                        fit: None,
                    });
                }
                ("fit-content", [limit]) => {
                    let Some(fit) = crate::values::length(limit, false, true) else {
                        return Ok(None);
                    };
                    out.push(GridTrack {
                        min: GridBreadth::Auto,
                        max: GridBreadth::MaxContent,
                        fit: Some(fit),
                    });
                }
                ("repeat", [[count], body]) if repeat => {
                    let Some(count) = integer(count).filter(|&n| n > 0) else {
                        return Ok(None);
                    };
                    let Some(part) = tracks(body, false)? else {
                        return Ok(None);
                    };
                    if out.len() + part.len() * count as usize > MAX_GRID_TRACKS {
                        return Ok(None);
                    }
                    for _ in 0..count {
                        out.extend_from_slice(&part);
                    }
                }
                _ => return Ok(None),
            }
        } else {
            return Ok(None);
        }
        if out.len() > MAX_GRID_TRACKS {
            return Ok(None);
        }
    }
    Ok((!out.is_empty()).then_some(out))
}
pub fn grid_tracks(source: &str) -> Result<Vec<GridTrack>> {
    if source == "none" {
        return Ok(Vec::new());
    }
    tracks(&tokenize(source)?, true)?.ok_or_else(|| "invalid computed grid tracks".into())
}

fn areas(tokens: &[Token]) -> Option<GridAreas> {
    if tokens.len() == 1 && ident(&tokens[0], "none") {
        return Some(GridAreas::default());
    }
    let mut grid = GridAreas::default();
    let mut total = BTreeMap::<String, usize>::new();
    for token in tokens.iter().filter(|token| token.kind != Kind::Space) {
        let Kind::String(row) = &token.kind else {
            return None;
        };
        let mut width = 0;
        if grid.rows == MAX_GRID_TRACKS {
            return None;
        }
        for name in row.split_ascii_whitespace() {
            if width == MAX_GRID_TRACKS {
                return None;
            }
            if !name.bytes().all(|b| b == b'.') {
                if !name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
                {
                    return None;
                }
                let area = grid.names.entry(name.to_owned()).or_insert(GridArea {
                    row: grid.rows,
                    column: width,
                    rows: 1,
                    columns: 1,
                });
                let end = (area.column + area.columns).max(width + 1);
                area.column = area.column.min(width);
                area.columns = end - area.column;
                area.rows = grid.rows + 1 - area.row;
                *total.entry(name.to_owned()).or_default() += 1;
            }
            width += 1;
        }
        if width == 0 || grid.rows != 0 && width != grid.columns {
            return None;
        }
        grid.columns = width;
        grid.rows += 1;
    }
    (grid.rows != 0
        && grid
            .names
            .iter()
            .all(|(name, a)| a.rows * a.columns == total[name]))
    .then_some(grid)
}
pub fn grid_areas(source: &str) -> Result<GridAreas> {
    areas(&tokenize(source)?).ok_or_else(|| "invalid computed grid template areas".into())
}

pub(crate) fn value(name: &str, tokens: &[Token]) -> Result<Option<Option<String>>> {
    let valid = match name {
        "grid-template-columns" | "grid-template-rows" => tracks(tokens, true)?.is_some(),
        "grid-auto-columns" | "grid-auto-rows" => tracks(tokens, false)?.is_some(),
        "grid-template-areas" => areas(tokens).is_some(),
        "grid-row-start" | "grid-row-end" | "grid-column-start" | "grid-column-end" => {
            line(tokens).is_some()
        }
        "grid-auto-flow" => {
            let value = serialize(tokens).to_ascii_lowercase();
            return Ok(Some(match value.as_str() {
                "row" | "column" | "row dense" | "column dense" => Some(value),
                "dense" | "dense row" => Some("row dense".into()),
                "dense column" => Some("column dense".into()),
                _ => None,
            }));
        }
        _ => return Ok(None),
    };
    Ok(Some(valid.then(|| serialize(tokens))))
}

pub fn computed_grid_tracks(source: &str, font: f64, root: f64, env: crate::Environment) -> String {
    if matches!(source, "auto" | "none") {
        return source.into();
    }
    let Ok(mut tokens) = tokenize(source) else {
        return source.into();
    };
    for token in &mut tokens {
        if let Kind::Dimension(value, unit) = &token.kind
            && !unit.eq_ignore_ascii_case("fr")
        {
            let px = crate::computed_length_environment(
                &format!("{value}{unit}"),
                font,
                root,
                None,
                env,
            );
            if let Some(px) = px.strip_suffix("px") {
                token.kind = Kind::Dimension(px.into(), "px".into());
            }
        }
    }
    serialize(&tokens)
}

pub(crate) fn names(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "grid-row" => Some(&["grid-row-start", "grid-row-end"]),
        "grid-column" => Some(&["grid-column-start", "grid-column-end"]),
        "grid-area" => Some(&[
            "grid-row-start",
            "grid-column-start",
            "grid-row-end",
            "grid-column-end",
        ]),
        _ => None,
    }
}
pub(crate) fn prepare(names: Vec<String>, tokens: &[Token], important: bool) -> Vec<Declaration> {
    let parts: Vec<_> = tokens
        .split(|t| t.kind == Kind::Delim('/'))
        .map(crate::syntax::trim)
        .collect();
    if parts.len() > names.len() {
        return Vec::new();
    }
    let mut values: Vec<_> = parts
        .iter()
        .filter_map(|p| line(p).map(|l| (l, serialize(p))))
        .collect();
    if values.len() != parts.len() {
        return Vec::new();
    }
    for i in values.len()..names.len() {
        let fallback = if names.len() == 4 && i != 1 { i - 2 } else { 0 };
        let value = match &values[fallback].0 {
            GridLine::Named(name) => (GridLine::Named(name.clone()), values[fallback].1.clone()),
            _ => (GridLine::Auto, "auto".into()),
        };
        values.push(value);
    }
    names
        .into_iter()
        .zip(values)
        .map(|(name, (_, value))| Declaration {
            name,
            value,
            important,
            pending: None,
        })
        .collect()
}

pub(crate) fn serialize_placement(values: &[&str]) -> String {
    let mut count = values.len();
    while count > 1 {
        let i = count - 1;
        let other = if values.len() == 4 && i > 1 { i - 2 } else { 0 };
        let initial = match grid_line(values[other]) {
            Ok(GridLine::Named(_)) => values[other],
            _ => "auto",
        };
        if values[i] != initial {
            break;
        }
        count -= 1;
    }
    values[..count].join(" / ")
}
