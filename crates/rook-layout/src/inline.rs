use super::*;
use std::cell::Cell;
use std::fmt::Write;
use text_transform::{Case, Output};
use unicode_bidi::{BidiInfo, Level};
use unicode_linebreak::BreakOpportunity;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    Open,
    Close,
    Positioned(Option<NodeId>),
}

#[derive(Clone)]
struct Owner {
    style: Style,
    padding: [f64; 4],
    border: [f64; 4],
    margin: [f64; 4],
}

impl Owner {
    fn decorated(&self) -> bool {
        self.padding != [0.; 4] || self.border != [0.; 4] || self.margin != [0.; 4]
    }

    fn side(&self, edge: Edge) -> usize {
        if matches!(edge, Edge::Open) != self.style.font.options.rtl {
            3
        } else {
            1
        }
    }

    fn advance(&self, edge: Edge) -> f64 {
        let side = self.side(edge);
        self.padding[side] + self.border[side] + self.margin[side]
    }
}

#[derive(Clone)]
struct Span {
    start: usize,
    end: usize,
    node: NodeId,
    owners: Vec<(NodeId, bool)>,
    style: Style,
    atom: Option<usize>,
    edge: Option<Edge>,
    full_advance: Cell<Option<f64>>,
}
struct Atom {
    content: AtomContent,
    min: f64,
    max: f64,
    height: f64,
    baseline: f64,
    margin_top: f64,
}
#[derive(Default)]
enum AtomContent {
    #[default]
    Empty,
    Child(Box<Tree>),
    Marker(TextRun),
}
#[derive(Default)]
pub(super) struct Content {
    text: String,
    spans: Vec<Span>,
    owners: Vec<(NodeId, bool)>,
    pending_space: Option<Span>,
    inline: BTreeMap<NodeId, Owner>,
    atoms: Vec<Atom>,
    has_edges: bool,
    has_transform: bool,
    has_capitalization: bool,
}
impl Content {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.inline.is_empty()
    }
    pub fn owners(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.owners.iter().map(|&(id, _)| id)
    }
    fn spans_overlapping(&self, start: usize, end: usize) -> &[Span] {
        let first = self.spans.partition_point(|span| span.end <= start);
        let tail = &self.spans[first..];
        &tail[..tail.partition_point(|span| span.start < end)]
    }
    pub fn take_segment(&mut self, budget: &mut Budget) -> Result<Self> {
        budget.work(self.owners.len())?;
        // A block interrupts the line, but does not close the DOM's inline ancestors.
        let next = Self {
            owners: self.owners.clone(),
            inline: self
                .owners()
                .map(|id| (id, self.inline[&id].clone()))
                .collect(),
            ..Self::default()
        };
        Ok(std::mem::replace(self, next))
    }
    pub fn open(
        &mut self,
        id: NodeId,
        style: Style,
        width: Option<f64>,
        budget: &mut Budget,
    ) -> Result<()> {
        let [_, right, _, left] = style.margins(width);
        let owner = Owner {
            padding: style.padding(width),
            border: style.border_widths(),
            margin: [0., right, 0., left],
            style,
        };
        if owner.decorated() {
            self.edge(id, owner.style.clone(), Edge::Open, budget)?;
        }
        self.owners
            .push((id, owner.style.get("visibility") == "visible"));
        self.inline.insert(id, owner);
        Ok(())
    }
    pub fn close(&mut self, id: NodeId, budget: &mut Budget) -> Result<()> {
        if self.owners.last().is_some_and(|o| o.0 == id) {
            self.owners.pop();
            let owner = &self.inline[&id];
            if owner.decorated() {
                self.edge(id, owner.style.clone(), Edge::Close, budget)?;
            }
        }
        Ok(())
    }
    fn edge(&mut self, id: NodeId, style: Style, edge: Edge, budget: &mut Budget) -> Result<()> {
        budget.work(1 + self.owners.len())?;
        self.pending();
        let start = self.text.len();
        // A bidi boundary-neutral marker carries advance without introducing a glyph.
        // Line breaking sees the original text with these markers removed.
        self.text.push('\u{2060}');
        self.spans.push(Span {
            start,
            end: self.text.len(),
            node: id,
            owners: self.owners.clone(),
            style,
            atom: None,
            edge: Some(edge),
            full_advance: Cell::new(None),
        });
        self.has_edges = true;
        Ok(())
    }
    pub fn positioned(
        &mut self,
        id: NodeId,
        owner: Option<NodeId>,
        style: Style,
        budget: &mut Budget,
    ) -> Result<()> {
        self.edge(id, style, Edge::Positioned(owner), budget)
    }
    pub fn newline(&mut self, id: NodeId, mut style: Style) {
        style.transform = Default::default();
        self.append("\n", id, style);
        self.pending_space = None;
    }
    pub fn atom(&mut self, tree: Tree, style: Style, margins: [f64; 4]) {
        let width = tree.width + margins[1] + margins[3];
        let height = tree.height + margins[0] + margins[2];
        let baseline = if matches!(style.get("overflow-x"), "visible" | "clip")
            && matches!(style.get("overflow-y"), "visible" | "clip")
        {
            (if matches!(style.get("display"), "inline-flex" | "inline-table") {
                tree.first_baseline
            } else {
                tree.baseline
            })
            .map(|b| b + margins[0])
            .unwrap_or(height)
        } else {
            height
        };
        let id = tree.id;
        self.append_atom(
            id,
            style,
            Atom {
                content: AtomContent::Child(Box::new(tree)),
                min: width,
                max: width,
                height,
                baseline,
                margin_top: margins[0],
            },
        );
    }
    pub fn intrinsic_atom(&mut self, id: NodeId, style: Style, min: f64, max: f64) {
        self.append_atom(
            id,
            style,
            Atom {
                content: AtomContent::Empty,
                min,
                max,
                height: 0.,
                baseline: 0.,
                margin_top: 0.,
            },
        );
    }
    pub fn marker(&mut self, run: TextRun, advance: f64, style: Style) {
        let height = style.font.height;
        let baseline = style.font.baseline;
        self.append_atom(
            run.node,
            style,
            Atom {
                content: AtomContent::Marker(run),
                min: advance,
                max: advance,
                height,
                baseline,
                margin_top: 0.,
            },
        );
    }
    fn append_atom(&mut self, id: NodeId, style: Style, atom: Atom) {
        self.pending();
        let start = self.text.len();
        self.text.push('\u{fffc}');
        self.spans.push(Span {
            start,
            end: self.text.len(),
            node: id,
            owners: self.owners.clone(),
            style,
            atom: Some(self.atoms.len()),
            edge: None,
            full_advance: Cell::new(None),
        });
        self.atoms.push(atom);
    }
    fn append(&mut self, s: &str, node: NodeId, style: Style) {
        let start = self.text.len();
        self.text.push_str(s);
        self.finish_span(start, node, style, None);
    }

    // Text is already in the paragraph buffer. A pending space retains the
    // owner stack from its source node even if that stack has since changed.
    fn finish_span(
        &mut self,
        start: usize,
        node: NodeId,
        style: Style,
        owners: Option<Vec<(NodeId, bool)>>,
    ) {
        let end = self.text.len();
        if start == end {
            return;
        }
        let owner_stack = owners.as_deref().unwrap_or(&self.owners);
        if let Some(last) = self.spans.last_mut()
            && last.end == start
            && last.node == node
            && last.owners.as_slice() == owner_stack
            && last.atom.is_none()
            && last.edge.is_none()
            && std::rc::Rc::ptr_eq(&last.style.values, &style.values)
        {
            last.end = end;
            last.full_advance.set(None);
            return;
        }
        self.spans.push(Span {
            start,
            end,
            node,
            owners: owners.unwrap_or_else(|| self.owners.clone()),
            style,
            atom: None,
            edge: None,
            full_advance: Cell::new(None),
        });
    }
    fn pending(&mut self) {
        if let Some(s) = self.pending_space.take()
            && !self.text.is_empty()
            && !self.text.ends_with('\n')
        {
            let start = self.text.len();
            self.text.push(' ');
            self.finish_span(start, s.node, s.style, Some(s.owners));
        }
    }
    pub fn push(&mut self, text: &str, node: NodeId, style: Style) {
        self.has_transform |= style.transform.case != Case::None;
        self.has_capitalization |= style.transform.case == Case::Capitalize;
        let whitespace = style.get("white-space");
        if matches!(whitespace, "pre" | "pre-wrap" | "break-spaces") {
            if !text.is_empty() {
                self.pending();
                self.append(text, node, style);
            }
            return;
        }
        // Only a trailing space crosses a node boundary. Write the current
        // node into the paragraph buffer without constructing a second string.
        let mut start = self.text.len();
        let mut space = false;
        for c in text.chars() {
            if c == '\n' && whitespace == "pre-line" {
                space = false;
                self.pending_space = None;
                self.text.push(c);
            } else if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c') {
                space = true;
            } else {
                if self.text.len() == start {
                    let prior = self.pending_space.is_some();
                    self.pending();
                    start = self.text.len();
                    if space && !prior && start != 0 && !self.text.ends_with('\n') {
                        self.text.push(' ');
                    }
                } else if space && !self.text.ends_with('\n') {
                    self.text.push(' ');
                }
                space = false;
                self.text.push(c);
            }
        }
        if space && self.pending_space.is_none() {
            self.pending_space = Some(Span {
                start: 0,
                end: 0,
                node,
                style: style.clone(),
                owners: self.owners.clone(),
                atom: None,
                edge: None,
                full_advance: Cell::new(None),
            });
        }
        self.finish_span(start, node, style, None);
    }

    fn transform_text(&mut self, budget: &mut Budget) -> Result<()> {
        if !self.has_transform {
            return Ok(());
        }
        // Transform the collapsed text before bidi and line breaking. Spans keep
        // their original node identities even when a mapping changes byte length.
        budget.work(self.text.len() + self.spans.len())?;
        for span in &self.spans {
            if span.edge.is_none() && span.atom.is_none() {
                span.style
                    .transform
                    .charge_context(&self.text[span.start..span.end], budget)?;
            }
        }
        let words = if self.has_capitalization {
            let projected = BreakText::new(self, budget)?;
            budget.work(projected.text.len())?;
            projected
                .text
                .unicode_word_indices()
                .filter(|(_, word)| word.starts_with(char::is_lowercase))
                .map(|(start, word)| start..start + word.len())
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let mut words = words.into_iter().peekable();
        let mut removed_edges = 0;
        let mut output = Output::new(self.text.len(), budget);
        for span in &mut self.spans {
            let source = &self.text[span.start..span.end];
            let start = span.start - removed_edges;
            let end = span.end - removed_edges;
            span.start = output.text.len();
            let transform = &span.style.transform;
            if span.edge.is_some() {
                output.write_str(source).map_err(transform_limit)?;
                removed_edges += source.len();
            } else if span.atom.is_some() || transform.case == Case::None {
                output.write_str(source).map_err(transform_limit)?;
            } else if transform.case == Case::Capitalize {
                while words.next_if(|word| word.start < start).is_some() {}
                let mut cursor = 0;
                while let Some(word) = words.next_if(|word| word.start < end) {
                    let a = word.start - start;
                    let b = word.end.min(end) - start;
                    output
                        .write_str(&source[cursor..a])
                        .map_err(transform_limit)?;
                    transform
                        .write(&source[a..b], &mut output)
                        .map_err(transform_limit)?;
                    cursor = b;
                }
                output
                    .write_str(&source[cursor..])
                    .map_err(transform_limit)?;
            } else {
                transform
                    .write(source, &mut output)
                    .map_err(transform_limit)?;
            }
            span.end = output.text.len();
            span.full_advance.set(None);
        }
        budget.work(output.text.len())?;
        self.text = output.text;
        Ok(())
    }
}

fn transform_limit(_: std::fmt::Error) -> String {
    "layout text transformation work budget exceeded".into()
}
pub(super) struct Inline {
    pub height: f64,
    pub fragments: Vec<Fragment>,
    pub text: Vec<TextRun>,
    pub children: Vec<Tree>,
    pub positioned: Vec<positioned::Pending>,
    pub baseline: Option<f64>,
    pub first_baseline: Option<f64>,
    placements: Vec<(usize, f64, f64)>,
}

struct EdgeGap {
    offset: usize,
    after_close: usize,
    end: usize,
}

struct BreakText<'a> {
    text: std::borrow::Cow<'a, str>,
    gaps: Vec<EdgeGap>,
    raw_end: usize,
}

impl<'a> BreakText<'a> {
    fn new(content: &'a Content, budget: &mut Budget) -> Result<Self> {
        let mut gaps: Vec<EdgeGap> = Vec::new();
        let text = if content.has_edges {
            budget.work(content.spans.len())?;
            let mut text = String::with_capacity(content.text.len());
            for s in &content.spans {
                if let Some(edge) = s.edge {
                    let offset = text.len();
                    if gaps.last().is_none_or(|gap| gap.offset != offset) {
                        gaps.push(EdgeGap {
                            offset,
                            after_close: s.start,
                            end: s.start,
                        });
                    }
                    let gap = gaps.last_mut().unwrap();
                    if matches!(edge, Edge::Close) && gap.after_close == s.start {
                        gap.after_close = s.end;
                    }
                    gap.end = s.end;
                } else {
                    text.push_str(&content.text[s.start..s.end]);
                }
            }
            text.into()
        } else {
            content.text.as_str().into()
        };
        Ok(Self {
            text,
            gaps,
            raw_end: content.text.len(),
        })
    }

    fn iter(&self) -> impl Iterator<Item = (usize, BreakOpportunity)> + '_ {
        let mut gaps = self.gaps.iter().peekable();
        let mut removed = 0;
        unicode_linebreak::linebreaks(&self.text)
            .map(move |(end, kind)| {
                while let Some(gap) = gaps.next_if(|gap| gap.offset < end) {
                    removed = gap.end - gap.offset;
                }
                let raw = if end == self.text.len() {
                    self.raw_end
                } else if let Some(gap) = gaps.peek().filter(|gap| gap.offset == end) {
                    gap.after_close
                } else {
                    end + removed
                };
                (raw, kind)
            })
            .chain(
                (self.text.is_empty() && self.raw_end != 0)
                    .then_some((self.raw_end, BreakOpportunity::Mandatory)),
            )
    }
}

struct LineRange {
    start: usize,
    end: usize,
    body_start: usize,
    body_end: usize,
    newline: Option<usize>,
}

impl LineRange {
    fn new(
        content: &Content,
        start: usize,
        end: usize,
        preserve: bool,
        budget: &mut Budget,
    ) -> Result<Self> {
        let mut line = Self {
            start,
            end,
            body_start: start,
            body_end: end,
            newline: None,
        };
        if !content.has_edges {
            let text = &content.text[start..end];
            line.newline = text.ends_with('\n').then(|| end - 1);
            let trimmed = text.trim_end_matches(['\n', '\r']);
            line.body_end = start
                + if preserve {
                    trimmed.len()
                } else {
                    trimmed.trim_end_matches(' ').len()
                };
            if !preserve {
                line.body_start = line.body_end
                    - trimmed[..line.body_end - start]
                        .trim_start_matches(' ')
                        .len();
            }
            return Ok(line);
        }
        let spans = content.spans_overlapping(start, end);
        let mut last_text = true;
        for s in spans.iter().rev() {
            budget.work(1)?;
            let a = start.max(s.start);
            let b = end.min(s.end);
            if s.edge.is_some() {
                line.body_end = a;
                continue;
            }
            let text = &content.text[a..b];
            if last_text && text.ends_with('\n') {
                line.newline = Some(b - 1);
            }
            last_text = false;
            let text = text.trim_end_matches(['\n', '\r']);
            let text = if preserve {
                text
            } else {
                text.trim_end_matches(' ')
            };
            line.body_end = a + text.len();
            if !text.is_empty() {
                break;
            }
        }
        if !preserve {
            for s in spans {
                budget.work(1)?;
                let a = start.max(s.start);
                let b = line.body_end.min(s.end);
                if a >= b {
                    break;
                }
                if s.edge.is_some() {
                    line.body_start = b;
                    continue;
                }
                let text = &content.text[a..b];
                let trimmed = text.trim_start_matches(' ');
                line.body_start = b - trimmed.len();
                if !trimmed.is_empty() {
                    break;
                }
            }
        }
        Ok(line)
    }

    fn portion(&self, span: &Span, start: usize, end: usize) -> Option<(usize, usize)> {
        let mut a = start.max(span.start);
        let mut b = end.min(span.end);
        if span.edge.is_none() {
            a = a.max(self.body_start);
            b = b.min(self.body_end);
        }
        (a < b).then_some((a, b))
    }
}

fn measure_width(
    content: &Content,
    line: &LineRange,
    minimum: bool,
    budget: &mut Budget,
) -> Result<f64> {
    let mut width = 0.;
    for s in content.spans_overlapping(line.start, line.end) {
        budget.work(1)?;
        let Some((a, b)) = line.portion(s, line.start, line.end) else {
            continue;
        };
        if let Some(edge) = s.edge {
            if !matches!(edge, Edge::Positioned(_)) {
                width += content.inline[&s.node].advance(edge);
            }
        } else if let Some(index) = s.atom {
            width += if minimum {
                content.atoms[index].min
            } else {
                content.atoms[index].max
            };
        } else if s.style.font.size > 0. {
            let full = a == s.start && b == s.end;
            if full && let Some(advance) = s.full_advance.get() {
                width += advance;
                continue;
            }
            let advance = if minimum {
                budget.advance(&content.text[a..b], &s.style.font)?
            } else {
                budget.break_advance(
                    &content.text[s.start..s.end],
                    a - s.start,
                    b - s.start,
                    &s.style.font,
                )?
            };
            if full {
                s.full_advance.set(Some(advance));
            }
            width += advance;
        }
    }
    Ok(width)
}
pub(super) fn intrinsic(
    mut content: Content,
    parent: &Style,
    budget: &mut Budget,
) -> Result<(f64, f64)> {
    content.transform_text(budget)?;
    let preserve = matches!(
        parent.get("white-space"),
        "pre" | "pre-wrap" | "break-spaces"
    );
    let wrap = !matches!(parent.get("white-space"), "pre" | "nowrap");
    let mut min: f64 = 0.;
    let mut max: f64 = 0.;
    let mut start = 0;
    let mut line_start = 0;
    let breaks = BreakText::new(&content, budget)?;
    for (end, kind) in breaks.iter() {
        budget.work(1)?;
        min = min.max(measure_width(
            &content,
            &LineRange::new(&content, start, end, preserve, budget)?,
            true,
            budget,
        )?);
        start = end;
        if kind == BreakOpportunity::Mandatory {
            max = max.max(measure_width(
                &content,
                &LineRange::new(&content, line_start, end, preserve, budget)?,
                false,
                budget,
            )?);
            line_start = end;
        }
    }
    if !wrap {
        min = max;
    }
    Ok((coordinate(min.max(0.))?, coordinate(max.max(min))?))
}
pub(super) fn layout(
    mut content: Content,
    parent: &Style,
    width: f64,
    budget: &mut Budget,
) -> Result<Inline> {
    content.transform_text(budget)?;
    let mut out = Inline {
        height: 0.,
        fragments: Vec::new(),
        text: Vec::new(),
        children: Vec::new(),
        positioned: Vec::new(),
        baseline: None,
        first_baseline: None,
        placements: Vec::new(),
    };
    let wrap = !matches!(parent.get("white-space"), "nowrap" | "pre");
    let preserve = matches!(
        parent.get("white-space"),
        "pre" | "pre-wrap" | "break-spaces"
    );
    let mut start = 0;
    let mut last = 0;
    let breaks = BreakText::new(&content, budget)?;
    for (end, kind) in breaks.iter() {
        budget.work(1)?;
        let forced = kind == BreakOpportunity::Mandatory;
        if wrap
            && last > start
            && measure_width(
                &content,
                &LineRange::new(&content, start, end, preserve, budget)?,
                false,
                budget,
            )? > width
        {
            line(&content, parent, start, last, width, &mut out, budget)?;
            start = last;
        }
        last = end;
        if forced {
            line(&content, parent, start, end, width, &mut out, budget)?;
            start = end;
            last = end;
        }
    }
    if start < content.text.len() {
        line(
            &content,
            parent,
            start,
            content.text.len(),
            width,
            &mut out,
            budget,
        )?;
    }
    // Line placement no longer needs the owner styles. Remove owners that
    // already have geometry so only empty boxes need a fallback fragment.
    // Walking existing fragments once also avoids scanning them per owner.
    for fragment in &out.fragments {
        if content.inline.is_empty() {
            break;
        }
        content.inline.remove(&fragment.id);
    }
    // Empty inline boxes have geometry but do not create a nonempty line box.
    for (id, owner) in &content.inline {
        let s = &owner.style;
        let leading = s.font.baseline - s.font.ascent;
        budget.rect()?;
        out.fragments.push(Fragment {
            id: *id,
            rect: Rect {
                x: if out.height == 0. {
                    line_start(parent, width, 0.)
                } else {
                    0.
                },
                y: if out.height == 0. { 0. } else { leading },
                width: 0.,
                height: if out.height == 0. {
                    0.
                } else {
                    s.font.ascent + s.font.descent
                },
            },
            visible: s.get("visibility") == "visible",
            kind: FragmentKind::Normal,
        });
    }
    for (index, x, y) in out.placements.drain(..) {
        // Move native subtrees only after text/bidi traversal has released spans.
        // Each atomic object occurs exactly once in the input sequence.
        let atom = content.atoms.get_mut(index).ok_or("Missing inline atom")?;
        match std::mem::take(&mut atom.content) {
            AtomContent::Child(mut tree) => {
                tree.x += x;
                tree.y += y;
                out.children.push(*tree);
            }
            AtomContent::Marker(mut run) => {
                run.x = x;
                run.baseline = y + atom.baseline;
                out.text.push(run);
            }
            AtomContent::Empty => return Err("Missing or repeated inline atom".into()),
        }
    }
    Ok(out)
}
fn line_start(parent: &Style, width: f64, advance: f64) -> f64 {
    let right = matches!(parent.get("text-align"), "right")
        || parent.get("text-align") == "start" && parent.font.options.rtl
        || parent.get("text-align") == "end" && !parent.font.options.rtl;
    if right {
        width - advance
    } else if parent.get("text-align") == "center" {
        (width - advance) / 2.
    } else {
        0.
    }
}

struct FragmentRect {
    rect: Rect,
    visible: bool,
    sides: [f64; 2],
}

fn add_fragment(
    fragments: &mut BTreeMap<(NodeId, usize), FragmentRect>,
    key: (NodeId, usize),
    rect: Rect,
    visible: bool,
    side: Option<(usize, f64)>,
    budget: &mut Budget,
) -> Result<()> {
    // Each contribution takes work, but overlapping spans of the same owner
    // in one visual run extend a single output rectangle.
    budget.work(1)?;
    let fragment = match fragments.entry(key) {
        std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
        std::collections::btree_map::Entry::Vacant(entry) => {
            budget.rect()?;
            entry.insert(FragmentRect {
                rect,
                visible,
                sides: [0.; 2],
            })
        }
    };
    // Use the pen's last position, even if an atomic child's margins were negative.
    fragment.rect.width = rect.x + rect.width - fragment.rect.x;
    if let Some((index, width)) = side {
        fragment.sides[index / 2] = width;
    }
    Ok(())
}

fn line(
    content: &Content,
    parent: &Style,
    start: usize,
    end: usize,
    width: f64,
    out: &mut Inline,
    budget: &mut Budget,
) -> Result<()> {
    let preserve = matches!(
        parent.get("white-space"),
        "pre" | "pre-wrap" | "break-spaces"
    );
    let range = LineRange::new(content, start, end, preserve, budget)?;
    let spans = content.spans_overlapping(start, end);
    if range.body_start >= range.body_end
        && range.newline.is_none()
        && !spans
            .iter()
            .any(|s| matches!(s.edge, Some(Edge::Open | Edge::Close)))
    {
        let x = line_start(parent, width, 0.);
        for s in spans {
            if let Some(Edge::Positioned(owner)) = s.edge {
                out.positioned.push(positioned::Pending::inline(
                    s.node,
                    owner,
                    x,
                    out.height,
                    width,
                    parent.font.options.rtl,
                ));
            }
        }
        return Ok(());
    }
    budget.lines += 1;
    if budget.lines > MAX_LINES {
        return Err("layout line limit exceeded".into());
    }
    let mut ascent = parent.font.baseline;
    let mut descent = parent.font.height - ascent;
    for s in spans {
        if range.portion(s, start, end).is_none() || matches!(s.edge, Some(Edge::Positioned(_))) {
            continue;
        }
        budget.work(1 + s.owners.len())?;
        for (id, _) in &s.owners {
            if let Some(owner) = content.inline.get(id).map(|o| &o.style) {
                ascent = ascent.max(owner.font.baseline);
                descent = descent.max(owner.font.height - owner.font.baseline);
            }
        }
        if let Some(index) = s.atom {
            let a = &content.atoms[index];
            ascent = ascent.max(a.baseline);
            descent = descent.max(a.height - a.baseline);
        } else {
            ascent = ascent.max(s.style.font.baseline);
            descent = descent.max(s.style.font.height - s.style.font.baseline);
        }
    }
    let baseline = out.height + ascent;
    let text = &content.text[start..end];
    let mut pieces = Vec::with_capacity(spans.len());
    let mut group = 0;
    let mut visual = |a: usize, b: usize, rtl: bool| -> Result<()> {
        group += 1;
        let run_spans = content.spans_overlapping(a, b);
        budget.work(run_spans.len())?;
        for index in 0..run_spans.len() {
            let s = &run_spans[if rtl {
                run_spans.len() - 1 - index
            } else {
                index
            }];
            let Some((a, b)) = range.portion(s, a, b) else {
                continue;
            };
            let m = if matches!(s.edge, Some(Edge::Positioned(_))) {
                rook_font::Metrics::default()
            } else if let Some(edge) = s.edge {
                rook_font::Metrics {
                    width: content.inline[&s.node].advance(edge),
                    ..Default::default()
                }
            } else if let Some(index) = s.atom {
                rook_font::Metrics {
                    width: content.atoms[index].max,
                    ..Default::default()
                }
            } else if s.style.font.size == 0. {
                rook_font::Metrics::default()
            } else {
                budget.line_metrics(
                    &content.text[s.start..s.end],
                    a - s.start,
                    b - s.start,
                    &s.style.font,
                    rtl,
                )?
            };
            pieces.push((s, a, b, m, group));
        }
        Ok(())
    };
    // With an LTR base, printable ASCII has no RTL strong characters,
    // explicit bidi controls or paragraph delimiters. The optional final
    // LF still belongs to that single paragraph. Preserve all span charges.
    if !parent.font.options.rtl
        && text
            .strip_suffix('\n')
            .unwrap_or(text)
            .bytes()
            .all(|b| (b' '..=b'~').contains(&b))
    {
        visual(start, end, false)?;
    } else {
        let bidi = BidiInfo::new(
            text,
            Some(if parent.font.options.rtl {
                Level::rtl()
            } else {
                Level::ltr()
            }),
        );
        for paragraph in &bidi.paragraphs {
            let (levels, runs) = bidi.visual_runs(paragraph, paragraph.range.clone());
            for run in runs {
                visual(
                    start + run.start,
                    start + run.end,
                    levels[run.start].is_rtl(),
                )?;
            }
        }
    }
    let advance: f64 = pieces.iter().map(|p| p.3.width).sum();
    coordinate(advance)?;
    let mut x = line_start(parent, width, advance);
    let initial_x = x;
    let mut owners = BTreeMap::new();
    for (s, a, b, m, group) in pieces {
        if let Some(Edge::Positioned(owner)) = s.edge {
            out.positioned.push(positioned::Pending::inline(
                s.node,
                owner,
                x,
                out.height,
                width,
                parent.font.options.rtl,
            ));
            continue;
        }
        budget.glyphs += m.glyphs.len();
        if budget.glyphs > MAX_GLYPHS {
            return Err("layout glyph limit exceeded".into());
        }
        let r = Rect {
            x,
            y: baseline - s.style.font.ascent,
            width: m.width,
            height: s.style.font.ascent + s.style.font.descent,
        };
        let visible = s.style.get("visibility") == "visible";
        if let Some(edge) = s.edge {
            let owner = &content.inline[&s.node];
            let side = owner.side(edge);
            let margin = owner.margin[side];
            add_fragment(
                &mut owners,
                (s.node, group),
                Rect {
                    x: if side == 3 { x + margin } else { x },
                    width: r.width - margin,
                    ..r
                },
                visible,
                Some((side, owner.border[side])),
                budget,
            )?;
        } else if let Some(index) = s.atom {
            let a = &content.atoms[index];
            out.placements
                .push((index, x, baseline - a.baseline + a.margin_top));
        } else {
            add_fragment(&mut owners, (s.node, group), r, visible, None, budget)?;
        }
        for (id, visible) in &s.owners {
            let mut owner_rect = r;
            if let Some(owner) = content.inline.get(id).map(|o| &o.style) {
                owner_rect.y = baseline - owner.font.ascent;
                owner_rect.height = owner.font.ascent + owner.font.descent;
            }
            add_fragment(
                &mut owners,
                (*id, group),
                owner_rect,
                *visible,
                None,
                budget,
            )?;
        }
        if !budget.scroll_only && s.atom.is_none() && s.edge.is_none() {
            out.text.push(TextRun {
                node: s.node,
                text: content.text[a..b].into(),
                x,
                baseline,
                size: s.style.font.size,
                ink: TextRun::ink_bounds(&m),
                glyphs: m.glyphs,
                color: s.style.get("color").into(),
                visible,
                clip: None,
                inside_marker: false,
                marker_symbol: None,
            });
        }
        x += m.width;
        coordinate(x)?;
    }
    let newline_span = range
        .newline
        .and_then(|at| content.spans_overlapping(at, at + 1).first());
    let newline_owners = newline_span.map(|s| {
        std::iter::once(s.node)
            .chain(s.owners.iter().map(|o| o.0))
            .filter(|id| {
                !content.inline.get(id).is_some_and(Owner::decorated)
                    || owners.range((*id, 0)..=(*id, usize::MAX)).next().is_none()
            })
            .collect::<Vec<_>>()
    });
    for (
        (id, _),
        FragmentRect {
            mut rect,
            visible,
            sides: [right, left],
        },
    ) in owners
    {
        let mut widths = [0.; 4];
        if let Some(owner) = content.inline.get(&id) {
            widths = [owner.border[0], right, owner.border[2], left];
            let top = owner.border[0] + owner.padding[0];
            rect.y -= top;
            rect.height += top + owner.border[2] + owner.padding[2];
        }
        rect.width = rect.width.max(0.);
        for value in [rect.x, rect.y, rect.width, rect.height] {
            coordinate(value)?;
        }
        let kind = if widths == [0.; 4] {
            FragmentKind::Normal
        } else {
            FragmentKind::InlineBorder(widths)
        };
        out.fragments.push(Fragment {
            id,
            rect,
            visible,
            kind,
        });
    }
    if let (Some(s), Some(newline_owners)) = (newline_span, newline_owners) {
        let rect = Rect {
            x: if parent.font.options.rtl {
                initial_x
            } else {
                x
            },
            y: baseline - s.style.font.ascent,
            width: 0.,
            height: s.style.font.ascent + s.style.font.descent,
        };
        for id in newline_owners {
            budget.rect()?;
            out.fragments.push(Fragment {
                id,
                rect,
                visible: s.style.get("visibility") == "visible",
                kind: FragmentKind::Normal,
            });
        }
    }
    out.baseline = Some(baseline);
    out.first_baseline.get_or_insert(baseline);
    out.height += ascent + descent;
    coordinate(out.height)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formatting(white_space: &str) -> Style {
        Style {
            shared: SharedStyle::new(
                Rc::new(BTreeMap::from([
                    ("white-space".into(), white_space.into()),
                    ("visibility".into(), "visible".into()),
                ])),
                Font::default(),
            ),
            transform: Default::default(),
        }
    }

    #[test]
    fn collapsed_space_keeps_its_source_owners_and_pre_line_drops_it() {
        let normal = formatting("normal");
        let pre_line = formatting("pre-line");
        let mut content = Content::default();
        let mut budget = Budget::default();
        content.open(7, normal.clone(), None, &mut budget).unwrap();
        content.push(" \tAlpha \r", 10, normal.clone());
        assert_eq!(content.text, "Alpha");
        content.close(7, &mut budget).unwrap();
        content.open(8, normal.clone(), None, &mut budget).unwrap();
        content.push(" \u{a0}B  \nC ", 11, normal.clone());
        content.push("\nD  \n E", 12, pre_line);
        content.push("\t ", 13, normal);
        assert_eq!(content.text, "Alpha \u{a0}B C\nD\nE");
        assert_eq!(content.spans.len(), 3);
        assert_eq!(
            (
                content.spans[0].start,
                content.spans[0].end,
                content.spans[0].node
            ),
            (0, 6, 10)
        );
        assert_eq!(content.spans[0].owners, [(7, true)]);
        assert_eq!(content.spans[1].owners, [(8, true)]);
        assert_eq!(content.spans[2].owners, [(8, true)]);
        assert_eq!(content.pending_space.as_ref().map(|s| s.node), Some(13));
    }

    #[test]
    fn empty_inline_fallback_keeps_geometry_for_empty_boxes_only() {
        let normal = formatting("normal");
        let mut content = Content::default();
        let mut budget = Budget::default();
        content.open(7, normal.clone(), None, &mut budget).unwrap();
        content.push("text", 9, normal.clone());
        content.close(7, &mut budget).unwrap();
        content.open(8, normal.clone(), None, &mut budget).unwrap();
        content.close(8, &mut budget).unwrap();
        let placed = layout(content, &normal, 100., &mut budget).unwrap();
        assert_eq!(placed.fragments.iter().filter(|f| f.id == 7).count(), 1);
        assert_eq!(placed.fragments.iter().filter(|f| f.id == 8).count(), 1);
    }

    #[test]
    fn count_distinct_visual_fragments_and_charge_each_contribution() {
        let mut budget = Budget {
            fragments: MAX_FRAGMENTS - 1,
            ..Default::default()
        };
        let mut fragments = BTreeMap::new();
        for x in [0., 5.] {
            add_fragment(
                &mut fragments,
                (1, 0),
                Rect {
                    x,
                    width: 5.,
                    ..Default::default()
                },
                true,
                None,
                &mut budget,
            )
            .unwrap();
        }
        assert_eq!(budget.work, 2);
        assert_eq!(budget.fragments, MAX_FRAGMENTS);
        assert_eq!(fragments[&(1, 0)].rect.width, 10.);
        assert_eq!(
            add_fragment(
                &mut fragments,
                (1, 1),
                Rect::default(),
                true,
                None,
                &mut budget
            )
            .unwrap_err(),
            "layout fragment limit exceeded"
        );
        assert_eq!(fragments.len(), 1);
    }
}
