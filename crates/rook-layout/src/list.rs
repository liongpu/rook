//! Generated list markers and bounded HTML ordinal assignment.
use super::*;

pub(super) enum Marker {
    Symbol(Symbol),
    Ordinal(String),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Symbol {
    Disc,
    Circle,
    Square,
}

impl Symbol {
    fn label(self) -> &'static str {
        match self {
            Self::Disc => "• ",
            Self::Circle => "◦ ",
            Self::Square => "▪ ",
        }
    }

    fn advance(font: &Font) -> f64 {
        (font.size * 0.7 * 64.).ceil() / 64.
    }

    pub(super) fn bounds(self, run: &TextRun) -> Rect {
        Rect {
            x: run.x + run.size * 0.08,
            y: run.baseline - run.size * 0.45,
            width: run.size * 0.28,
            height: run.size * 0.28,
        }
    }

    pub(super) fn path(self, rect: Rect) -> Option<tiny_skia::Path> {
        let mut path = tiny_skia::PathBuilder::new();
        match self {
            Self::Disc | Self::Circle => {
                let radius = (rect.width / 2.) as f32;
                let x = (rect.x + rect.width / 2.) as f32;
                let y = (rect.y + rect.height / 2.) as f32;
                path.push_circle(x, y, radius);
                if matches!(self, Self::Circle) {
                    path.push_circle(x, y, radius * 0.62);
                }
            }
            Self::Square => path.push_rect(tiny_skia::Rect::from_xywh(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
            )?),
        }
        path.finish()
    }
}

impl Marker {
    pub(super) fn advance(&self, budget: &mut Budget, style: &Style) -> Result<f64> {
        match self {
            Self::Symbol(_) => Ok(Symbol::advance(&style.font)),
            Self::Ordinal(label) => budget.advance(label, &style.font),
        }
    }
}

impl Builder<'_> {
    pub(super) fn list_marker(&mut self, id: NodeId, style: &Style) -> Result<Option<Marker>> {
        if style.get("display") != "list-item" || style.font.size == 0. {
            return Ok(None);
        }
        let kind = style.get("list-style-type");
        let marker = match kind {
            "none" => return Ok(None),
            "disc" => Marker::Symbol(Symbol::Disc),
            "circle" => Marker::Symbol(Symbol::Circle),
            "square" => Marker::Symbol(Symbol::Square),
            _ => {
                let number = self.list_ordinal(id)?;
                Marker::Ordinal(format!("{}. ", counter(kind, number)))
            }
        };
        Ok(Some(marker))
    }

    pub(super) fn marker_run(
        &mut self,
        id: NodeId,
        marker: Marker,
        style: &Style,
        inside: bool,
    ) -> Result<(TextRun, f64)> {
        let (label, width, glyphs, ink, symbol) = match marker {
            Marker::Symbol(symbol) => (
                symbol.label().into(),
                Symbol::advance(&style.font),
                Vec::new(),
                None,
                Some(symbol),
            ),
            Marker::Ordinal(label) => {
                let shaped = self
                    .budget
                    .shape(&label, &style.font, style.font.options.rtl)?;
                let ink = TextRun::ink_bounds(&shaped);
                (label, shaped.width, shaped.glyphs, ink, None)
            }
        };
        self.budget.glyphs += glyphs.len();
        if self.budget.glyphs > MAX_GLYPHS {
            return Err("layout glyph limit exceeded".into());
        }
        Ok((
            TextRun {
                node: id,
                text: label,
                x: 0.,
                baseline: 0.,
                size: style.font.size,
                glyphs,
                ink,
                color: style.get("color").into(),
                visible: style.get("visibility") == "visible",
                clip: None,
                inside_marker: inside,
                marker_symbol: symbol,
            },
            width,
        ))
    }

    fn list_ordinal(&mut self, id: NodeId) -> Result<i32> {
        if let Some(&number) = self.list_ordinals.get(&id) {
            return Ok(number);
        }
        if self.flat.origin(id) != id {
            return Ok(1);
        }
        let Some(parent) = self.doc.node(id)?.parent else {
            return Ok(1);
        };
        let mut owner = parent;
        let mut ancestor = Some(parent);
        while let Some(node) = ancestor {
            self.budget.work(1)?;
            if is_list(self.doc, node) {
                owner = node;
                break;
            }
            ancestor = self.doc.node(node)?.parent;
        }
        let is_explicit_list = is_list(self.doc, owner);
        let mut pending = self
            .doc
            .node(owner)?
            .children
            .iter()
            .rev()
            .copied()
            .collect::<Vec<_>>();
        let mut items = Vec::new();
        while let Some(node) = pending.pop() {
            self.budget.work(1)?;
            if !matches!(self.doc.node(node)?.kind, Kind::Element(_)) {
                continue;
            }
            let style = self.style(node)?;
            if style.get("display") == "none" {
                continue;
            }
            if style.get("display") == "list-item" {
                items.push(node);
            }
            if is_explicit_list && !is_list(self.doc, node) {
                pending.extend(self.doc.node(node)?.children.iter().rev().copied());
            }
        }
        let ordered = self.doc.is_html(owner, "ol");
        let reversed = ordered && self.doc.attr_ns(owner, "", "reversed")?.is_some();
        let start = if ordered {
            self.doc
                .attr_ns(owner, "", "start")?
                .and_then(rook_dom::parse_html_integer)
        } else {
            None
        };
        let mut number = start.unwrap_or(if reversed { items.len() as i32 } else { 1 });
        for item in items {
            if self.doc.is_html(item, "li")
                && let Some(value) = self
                    .doc
                    .attr_ns(item, "", "value")?
                    .and_then(rook_dom::parse_html_integer)
            {
                number = value;
            }
            self.list_ordinals.insert(item, number);
            number = number.saturating_add(if reversed { -1 } else { 1 });
        }
        Ok(self.list_ordinals.get(&id).copied().unwrap_or(1))
    }
}

fn is_list(doc: &Document, id: NodeId) -> bool {
    ["ol", "ul", "menu"]
        .iter()
        .any(|name| doc.is_html(id, name))
}

fn counter(kind: &str, number: i32) -> String {
    match kind {
        "decimal-leading-zero" if number < 0 => format!("-{:02}", number.unsigned_abs()),
        "decimal-leading-zero" => format!("{number:02}"),
        "lower-alpha" | "upper-alpha" | "lower-latin" | "upper-latin" if number > 0 => {
            let first = if kind.starts_with("upper") {
                b'A'
            } else {
                b'a'
            };
            let mut digits = Vec::new();
            let mut n = number as u32;
            while n > 0 {
                n -= 1;
                digits.push(char::from(first + (n % 26) as u8));
                n /= 26;
            }
            digits.into_iter().rev().collect()
        }
        "lower-roman" | "upper-roman" if (1..=3999).contains(&number) => {
            let mut out = String::new();
            let mut n = number;
            for (value, digit) in [
                (1000, "M"),
                (900, "CM"),
                (500, "D"),
                (400, "CD"),
                (100, "C"),
                (90, "XC"),
                (50, "L"),
                (40, "XL"),
                (10, "X"),
                (9, "IX"),
                (5, "V"),
                (4, "IV"),
                (1, "I"),
            ] {
                while n >= value {
                    n -= value;
                    out.push_str(digit);
                }
            }
            if kind == "lower-roman" {
                out.make_ascii_lowercase();
            }
            out
        }
        _ => number.to_string(),
    }
}
