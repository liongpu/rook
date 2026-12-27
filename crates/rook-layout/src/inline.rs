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

#[derive(Clone, Copy, PartialEq)]
struct SpanOwner {
    id: NodeId,
    visible: bool,
    baseline: f64,
    below_baseline: f64,
    ascent: f64,
    box_height: f64,
}

type Owners = Option<Rc<[SpanOwner]>>;

#[derive(Clone)]
struct Span {
    start: usize,
    end: usize,
    node: NodeId,
    owners: Owners,
    style: Style,
    atom: Option<usize>,
    edge: Option<Edge>,
    full_advance: Cell<Option<f64>>,
}

impl Span {
    fn owner_list(&self) -> &[SpanOwner] {
        self.owners.as_deref().unwrap_or(&[])
    }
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
    owners: Vec<SpanOwner>,
    owner_snapshot: Owners,
    pending_space: Option<Span>,
    inline: FastHashMap<NodeId, Owner>,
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
        self.owners.iter().map(|o| o.id)
    }
    fn span_owners(&mut self) -> Owners {
        if self.owners.is_empty() {
            return None;
        }
        Some(
            self.owner_snapshot
                .get_or_insert_with(|| Rc::from(self.owners.as_slice()))
                .clone(),
        )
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
            owner_snapshot: self.owner_snapshot.clone(),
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
        self.owners.push(SpanOwner {
            id,
            visible: owner.style.visible,
            baseline: owner.style.font.baseline,
            below_baseline: owner.style.font.height - owner.style.font.baseline,
            ascent: owner.style.font.ascent,
            box_height: owner.style.font.ascent + owner.style.font.descent,
        });
        self.owner_snapshot = None;
        self.inline.insert(id, owner);
        Ok(())
    }
    pub fn close(&mut self, id: NodeId, budget: &mut Budget) -> Result<()> {
        if self.owners.last().is_some_and(|o| o.id == id) {
            self.owners.pop();
            self.owner_snapshot = None;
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
        let owners = self.span_owners();
        self.spans.push(Span {
            start,
            end: self.text.len(),
            node: id,
            owners,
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
        let owners = self.span_owners();
        self.spans.push(Span {
            start,
            end: self.text.len(),
            node: id,
            owners,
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
    fn finish_span(&mut self, start: usize, node: NodeId, style: Style, owners: Option<Owners>) {
        let end = self.text.len();
        if start == end {
            return;
        }
        let owner_stack = match &owners {
            Some(saved) => saved.as_deref().unwrap_or(&[]),
            None => self.owners.as_slice(),
        };
        if let Some(last) = self.spans.last_mut()
            && last.end == start
            && last.node == node
            && last.owner_list() == owner_stack
            && last.atom.is_none()
            && last.edge.is_none()
            && std::rc::Rc::ptr_eq(&last.style.values, &style.values)
        {
            last.end = end;
            last.full_advance.set(None);
            return;
        }
        let owners = owners.unwrap_or_else(|| self.span_owners());
        self.spans.push(Span {
            start,
            end,
            node,
            owners,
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
        let whitespace = if style.normal_space {
            "normal"
        } else {
            style.at(rook_css::prop::WHITE_SPACE)
        };
        // Text without collapsible ASCII whitespace can share the append path
        // with preserved text. Non-ASCII whitespace keeps its original bytes.
        if matches!(whitespace, "pre" | "pre-wrap" | "break-spaces")
            || !text
                .bytes()
                .any(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c'))
        {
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
        if whitespace != "pre-line" {
            let bytes = text.as_bytes();
            let len = bytes.len();
            let mut pos = 0usize;
            while pos < len {
                let run_start = pos;
                while pos < len && !matches!(bytes[pos], b' ' | b'\t' | b'\n' | b'\r' | b'\x0c') {
                    pos += 1;
                }
                if pos > run_start {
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
                    self.text.push_str(&text[run_start..pos]);
                } else {
                    space = true;
                    while pos < len && matches!(bytes[pos], b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
                    {
                        pos += 1;
                    }
                }
            }
        } else {
            for c in text.chars() {
                if c == '\n' {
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
        }
        if space && self.pending_space.is_none() {
            let owners = self.span_owners();
            self.pending_space = Some(Span {
                start: 0,
                end: 0,
                node,
                style: style.clone(),
                owners,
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

fn span_advance(
    content: &Content,
    span: &Span,
    a: usize,
    b: usize,
    minimum: bool,
    budget: &mut Budget,
) -> Result<Option<f64>> {
    if let Some(edge) = span.edge {
        return Ok((!matches!(edge, Edge::Positioned(_)))
            .then(|| content.inline[&span.node].advance(edge)));
    }
    if let Some(index) = span.atom {
        let atom = &content.atoms[index];
        return Ok(Some(if minimum { atom.min } else { atom.max }));
    }
    if span.style.font.size <= 0. {
        return Ok(None);
    }
    let full = a == span.start && b == span.end;
    if full && let Some(advance) = span.full_advance.get() {
        return Ok(Some(advance));
    }
    let advance = if minimum {
        budget.advance(&content.text[a..b], &span.style.font)?
    } else {
        budget.break_advance(
            &content.text[span.start..span.end],
            a - span.start,
            b - span.start,
            &span.style.font,
        )?
    };
    if full {
        span.full_advance.set(Some(advance));
    }
    Ok(Some(advance))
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
        if let Some(advance) = span_advance(content, s, a, b, minimum, budget)? {
            width += advance;
        }
    }
    Ok(width)
}

#[derive(Default)]
struct LineWidth {
    start: usize,
    body_start: usize,
    spans: usize,
    width: f64,
}

impl LineWidth {
    fn measure(&mut self, content: &Content, line: &LineRange, budget: &mut Budget) -> Result<f64> {
        let spans = content.spans_overlapping(line.start, line.end);
        if self.start != line.start
            || self.body_start != line.body_start
            || self.spans > 0
                && spans
                    .get(self.spans - 1)
                    .is_none_or(|span| span.end > line.body_end)
        {
            *self = Self {
                start: line.start,
                body_start: line.body_start,
                ..Self::default()
            };
        }
        budget.work(self.spans)?;
        let mut width = self.width;
        for (i, span) in spans.iter().enumerate().skip(self.spans) {
            budget.work(1)?;
            let portion = line.portion(span, line.start, line.end);
            if let Some((a, b)) = portion
                && let Some(advance) = span_advance(content, span, a, b, false, budget)?
            {
                width += advance;
            }
            // Keep the ordered sum only over spans that keep the same
            // contribution as the line grows. A clipped text span still
            // needs the shaper's work charge on every probe.
            if self.spans == i
                && span.end <= line.body_end
                && portion.is_none_or(|(a, b)| a == span.start && b == span.end)
            {
                self.spans += 1;
                self.width = width;
            }
        }
        Ok(width)
    }
}

pub(super) fn intrinsic(
    mut content: Content,
    parent: &Style,
    budget: &mut Budget,
) -> Result<(f64, f64)> {
    content.transform_text(budget)?;
    let preserve = !parent.normal_space
        && matches!(
            parent.at(rook_css::prop::WHITE_SPACE),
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
    let wrap =
        parent.normal_space || !matches!(parent.at(rook_css::prop::WHITE_SPACE), "nowrap" | "pre");
    let preserve = !parent.normal_space
        && matches!(
            parent.at(rook_css::prop::WHITE_SPACE),
            "pre" | "pre-wrap" | "break-spaces"
        );
    let mut start = 0;
    let mut last = 0;
    let mut line_width = LineWidth::default();
    let mut line_owners = Vec::new();
    let mut line_pieces = Vec::new();
    let single_line_ascii = wrap
        && !preserve
        && content.atoms.is_empty()
        && !content.text.is_empty()
        && if !content.has_edges {
            content.text.bytes().all(|b| (0x20..=0x7e).contains(&b))
        } else {
            content
                .inline
                .values()
                .all(|o| o.advance(Edge::Open) >= 0. && o.advance(Edge::Close) >= 0.)
                && content.spans.iter().all(|s| {
                    s.edge.is_some()
                        || content.text[s.start..s.end]
                            .bytes()
                            .all(|b| (0x20..=0x7e).contains(&b))
                })
        };
    let mut handled = false;
    if single_line_ascii {
        let single_word = !content.has_edges
            && content
                .text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_');
        let fits = if single_word {
            true
        } else {
            let full_range = LineRange::new(&content, 0, content.text.len(), false, budget)?;
            measure_width(&content, &full_range, false, budget)? <= width
        };
        if fits {
            budget.work(1)?;
            line(
                &content,
                parent,
                0,
                content.text.len(),
                width,
                &mut out,
                &mut line_owners,
                &mut line_pieces,
                budget,
            )?;
            start = content.text.len();
            handled = true;
        }
    }
    if !handled {
        let breaks = BreakText::new(&content, budget)?;
        if !wrap
            && breaks
                .text
                .bytes()
                .all(|b| (0x20..=0x7e).contains(&b) || b == b'\n' || b == b'\t')
        {
            // Fast path for non-wrapping ASCII (e.g. `<pre>` code blocks):
            // UAX#14 mandatory breaks in printable ASCII + `\t` + `\n` occur
            // strictly after each `\n` and at end-of-text.
            let bytes = breaks.text.as_bytes();
            let len = bytes.len();
            let mut gaps = breaks.gaps.iter().peekable();
            let mut removed = 0usize;
            let mut map_end = |end: usize| -> usize {
                while let Some(gap) = gaps.next_if(|gap| gap.offset < end) {
                    removed = gap.end - gap.offset;
                }
                if end == len {
                    breaks.raw_end
                } else if let Some(gap) = gaps.peek().filter(|gap| gap.offset == end) {
                    gap.after_close
                } else {
                    end + removed
                }
            };
            let mut pos = 0usize;
            while pos < len {
                let nl = bytes[pos..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map_or(len, |i| pos + i + 1);
                let raw = map_end(nl);
                budget.work(1 + (nl - pos) / 8)?;
                line(
                    &content,
                    parent,
                    start,
                    raw,
                    width,
                    &mut out,
                    &mut line_owners,
                    &mut line_pieces,
                    budget,
                )?;
                start = raw;
                pos = nl;
            }
            if len == 0 && breaks.raw_end != 0 {
                budget.work(1)?;
                line(
                    &content,
                    parent,
                    start,
                    breaks.raw_end,
                    width,
                    &mut out,
                    &mut line_owners,
                    &mut line_pieces,
                    budget,
                )?;
                start = breaks.raw_end;
            }
        } else {
            for (end, kind) in breaks.iter() {
                budget.work(1)?;
                let forced = kind == BreakOpportunity::Mandatory;
                if wrap
                    && last > start
                    && line_width.measure(
                        &content,
                        &LineRange::new(&content, start, end, preserve, budget)?,
                        budget,
                    )? > width
                {
                    line(
                        &content,
                        parent,
                        start,
                        last,
                        width,
                        &mut out,
                        &mut line_owners,
                        &mut line_pieces,
                        budget,
                    )?;
                    start = last;
                }
                last = end;
                if forced {
                    line(
                        &content,
                        parent,
                        start,
                        end,
                        width,
                        &mut out,
                        &mut line_owners,
                        &mut line_pieces,
                        budget,
                    )?;
                    start = end;
                    last = end;
                }
            }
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
            &mut line_owners,
            &mut line_pieces,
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
    if !content.inline.is_empty() {
        let mut empty: Vec<(NodeId, &Owner)> = content
            .inline
            .iter()
            .map(|(&id, owner)| (id, owner))
            .collect();
        if empty.len() > 1 {
            empty.sort_unstable_by_key(|(id, _)| *id);
        }
        for (id, owner) in empty {
            let s = &owner.style;
            let leading = s.font.baseline - s.font.ascent;
            budget.rect()?;
            out.fragments.push(Fragment {
                id,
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
                visible: s.visible,
                kind: FragmentKind::Normal,
            });
        }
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
    let align = parent.at(rook_css::prop::TEXT_ALIGN);
    let right = align == "right"
        || align == "start" && parent.font.options.rtl
        || align == "end" && !parent.font.options.rtl;
    if right {
        width - advance
    } else if align == "center" {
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

#[cfg(test)]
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

fn add_fragment_vec(
    fragments: &mut Vec<((NodeId, usize), FragmentRect)>,
    key: (NodeId, usize),
    rect: Rect,
    visible: bool,
    side: Option<(usize, f64)>,
    budget: &mut Budget,
) -> Result<()> {
    budget.work(1)?;
    let fragment = if let Some((_, existing)) = fragments.iter_mut().rev().find(|(k, _)| *k == key)
    {
        existing
    } else {
        budget.rect()?;
        fragments.push((
            key,
            FragmentRect {
                rect,
                visible,
                sides: [0.; 2],
            },
        ));
        &mut fragments.last_mut().unwrap().1
    };
    fragment.rect.width = rect.x + rect.width - fragment.rect.x;
    if let Some((index, width)) = side {
        fragment.sides[index / 2] = width;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn line<'a>(
    content: &'a Content,
    parent: &Style,
    start: usize,
    end: usize,
    width: f64,
    out: &mut Inline,
    owners: &mut Vec<((NodeId, usize), FragmentRect)>,
    pieces: &mut Vec<(&'a Span, usize, usize, rook_font::Metrics, usize)>,
    budget: &mut Budget,
) -> Result<()> {
    let preserve = !parent.normal_space
        && matches!(
            parent.at(rook_css::prop::WHITE_SPACE),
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
        budget.work(1 + s.owner_list().len())?;
        for owner in s.owner_list() {
            ascent = ascent.max(owner.baseline);
            descent = descent.max(owner.below_baseline);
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
    pieces.clear();
    let mut group = 0;
    let mut visual_spans = |run_spans: &'a [Span], a: usize, b: usize, rtl: bool| -> Result<()> {
        group += 1;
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
    if !parent.font.options.rtl && single_ltr_run(text) {
        visual_spans(spans, start, end, false)?;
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
                let a = start + run.start;
                let b = start + run.end;
                visual_spans(
                    content.spans_overlapping(a, b),
                    a,
                    b,
                    levels[run.start].is_rtl(),
                )?;
            }
        }
    }
    let advance: f64 = pieces.iter().map(|p| p.3.width).sum();
    coordinate(advance)?;
    let mut x = line_start(parent, width, advance);
    let initial_x = x;
    owners.clear();
    for (s, a, b, m, group) in pieces.drain(..) {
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
        let visible = s.style.visible;
        if let Some(edge) = s.edge {
            let owner = &content.inline[&s.node];
            let side = owner.side(edge);
            let margin = owner.margin[side];
            add_fragment_vec(
                owners,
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
            add_fragment_vec(owners, (s.node, group), r, visible, None, budget)?;
        }
        for owner in s.owner_list() {
            let mut owner_rect = r;
            owner_rect.y = baseline - owner.ascent;
            owner_rect.height = owner.box_height;
            add_fragment_vec(
                owners,
                (owner.id, group),
                owner_rect,
                owner.visible,
                None,
                budget,
            )?;
        }
        if budget.needs_text() && s.atom.is_none() && s.edge.is_none() {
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
    if owners.len() > 1 {
        owners.sort_unstable_by_key(|(key, _)| *key);
    }
    let newline_span = range
        .newline
        .and_then(|at| content.spans_overlapping(at, at + 1).first());
    let newline_owners = newline_span.map(|s| {
        std::iter::once(s.node)
            .chain(s.owner_list().iter().map(|o| o.id))
            .filter(|id| {
                !content.inline.get(id).is_some_and(Owner::decorated)
                    || !owners.iter().any(|((owner_id, _), _)| owner_id == id)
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
    ) in owners.drain(..)
    {
        let mut widths = [0.; 4];
        if !content.inline.is_empty()
            && let Some(owner) = content.inline.get(&id)
        {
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
                visible: s.style.visible,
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

// With an LTR base, these classes cannot introduce another level or
// paragraph. The trailing LF belongs to the same paragraph. U+2060 is the
// boundary-neutral marker inserted for decorated inline edges. Keep all
// directional controls, Arabic numbers and internal separators on the
// general bidi path.
fn single_ltr_run(text: &str) -> bool {
    use unicode_bidi::BidiClass::{CS, EN, ES, ET, L, NSM, ON, WS};
    let text = text.strip_suffix('\n').unwrap_or(text);
    let Some(at) = text.bytes().position(|b| !(b' '..=b'~').contains(&b)) else {
        return true;
    };
    text[at..].chars().all(|ch| match ch {
        ' '..='~' | '\u{2060}' | '\u{fffc}' => true,
        _ if ch.is_ascii() => false,
        _ => matches!(
            unicode_bidi::bidi_class(ch),
            L | EN | ES | ET | CS | NSM | ON | WS
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_run_agrees_with_bidi_for_decorations_numbers_and_controls() {
        for text in [
            "12 (3)",
            "Việt 1\u{a0}234",
            "e\u{301} 50€",
            "\u{2060}A\u{2060}\n",
            "\u{fffc}語",
            "中文… ß",
            "\u{2060}",
            "🙂",
            "\n",
        ] {
            assert!(single_ltr_run(text));
            let bidi = BidiInfo::new(text, Some(Level::ltr()));
            assert_eq!(bidi.paragraphs.len(), 1);
            let para = &bidi.paragraphs[0];
            let (levels, runs) = bidi.visual_runs(para, para.range.clone());
            assert_eq!(runs.len(), 1);
            assert_eq!(runs[0], 0..text.len());
            assert!(levels.iter().all(Level::is_ltr));
        }
        for text in [
            "a\nb",
            "a\rb",
            "a\tb",
            "\u{2029}",
            "١٢٣",
            "א",
            "ع",
            "x\u{2067}a\u{2069}",
            "\u{202e}",
        ] {
            assert!(!single_ltr_run(text));
        }
    }

    #[test]
    fn width_prefix_preserves_geometry_and_probes_charge_the_same_work() {
        let mut values = StyleValues::default();
        values.set(rook_css::prop::PADDING_LEFT, "2.125px");
        let style = Style {
            shared: SharedStyle::new(
                Rc::new(values),
                Font {
                    size: 16.37,
                    ..Font::default()
                },
            ),
            transform: Default::default(),
        };
        let paragraph = || {
            let mut content = Content::default();
            let mut budget = Budget::default();
            content.append("First quite long ", 2, style.clone());
            content.open(7, style.clone(), None, &mut budget).unwrap();
            content.append(" AV fine office ", 3, style.clone());
            content.close(7, &mut budget).unwrap();
            content.intrinsic_atom(8, style.clone(), 2.25, 3.5);
            content.append(" final long word\n", 4, style.clone());
            content
        };
        for preserve in [false, true] {
            let original = paragraph();
            let cached = paragraph();
            let mut normal_budget = Budget::default();
            let mut cached_budget = Budget::default();
            let mut probe = LineWidth::default();
            let mut reused = false;
            for start in [0, 1, 3, 0] {
                for end in start + 1..=original.text.len() {
                    if !original.text.is_char_boundary(end) {
                        continue;
                    }
                    let expected = measure_width(
                        &original,
                        &LineRange::new(&original, start, end, preserve, &mut normal_budget)
                            .unwrap(),
                        false,
                        &mut normal_budget,
                    )
                    .unwrap();
                    let range =
                        LineRange::new(&cached, start, end, preserve, &mut cached_budget).unwrap();
                    reused |= probe.start == start && probe.spans > 0;
                    let actual = probe.measure(&cached, &range, &mut cached_budget).unwrap();
                    assert_eq!(actual.to_bits(), expected.to_bits(), "{start}..{end}");
                    assert_eq!(cached_budget.work, normal_budget.work);
                    assert_eq!(cached_budget.shaped, normal_budget.shaped);
                }
            }
            assert!(reused);
        }
    }

    fn formatting(white_space: &str) -> Style {
        let mut values = StyleValues::default();
        values.set(rook_css::prop::WHITE_SPACE, white_space.to_owned());
        values.set(rook_css::prop::VISIBILITY, "visible");
        Style {
            shared: SharedStyle::new(Rc::new(values), Font::default()),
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
        assert_eq!(
            content.spans[0]
                .owner_list()
                .iter()
                .map(|o| (o.id, o.visible))
                .collect::<Vec<_>>(),
            [(7, true)]
        );
        assert_eq!(
            content.spans[1]
                .owner_list()
                .iter()
                .map(|o| (o.id, o.visible))
                .collect::<Vec<_>>(),
            [(8, true)]
        );
        assert_eq!(
            content.spans[2]
                .owner_list()
                .iter()
                .map(|o| (o.id, o.visible))
                .collect::<Vec<_>>(),
            [(8, true)]
        );
        assert!(Rc::ptr_eq(
            content.spans[1].owners.as_ref().unwrap(),
            content.spans[2].owners.as_ref().unwrap(),
        ));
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
