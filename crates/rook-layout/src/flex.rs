//! Original bounded flex formatting. Intrinsic sizing, flexible-length freezing,
//! line collection and cross-axis reflow use the same native DOM/styles/fonts.
use super::*;
fn unit(v: f64) -> f64 {
    (v * 64.).round() / 64.
}
#[derive(Clone)]
enum Source {
    Element(NodeId),
    Text(Vec<NodeId>),
}
struct FlexSources {
    in_flow: Vec<(Source, Style)>,
    positioned: Vec<NodeId>,
}
struct Item {
    source: Source,
    style: Style,
    margin: [f64; 4],
    auto: [bool; 4],
    box_edges: [f64; 4],
    base: f64,
    min: f64,
    max: f64,
    target: f64,
    grow: f64,
    shrink: f64,
    tree: Option<Tree>,
    align: String,
}
impl Item {
    fn clamp(&self, v: f64) -> f64 {
        v.min(self.max).max(self.min).max(0.)
    }
    fn edge(&self, row: bool) -> f64 {
        let a = if row { 1 } else { 0 };
        self.box_edges[a] + self.box_edges[a + 2] + self.margin[a] + self.margin[a + 2]
    }
}
struct Line {
    items: Vec<usize>,
    cross: f64,
    baseline: f64,
}
fn sides(row: bool, reverse: bool) -> (usize, usize) {
    match (row, reverse) {
        (true, false) => (3, 1),
        (true, true) => (1, 3),
        (false, false) => (0, 2),
        (false, true) => (2, 0),
    }
}
fn packing(value: &str, free: f64, count: usize, reverse: bool) -> (f64, f64) {
    let safe = value.starts_with("safe ");
    let value = value
        .trim_start_matches("safe ")
        .trim_start_matches("unsafe ");
    if count == 0 || safe && free < 0. {
        return (0., 0.);
    }
    match value {
        "center" => (free / 2., 0.),
        "flex-end" => (free, 0.),
        "end" if !reverse => (free, 0.),
        "start" if reverse => (free, 0.),
        "space-between" if free >= 0. && count > 1 => (0., free / (count - 1) as f64),
        "space-around" if free >= 0. => (free / (2. * count as f64), free / count as f64),
        "space-evenly" if free >= 0. => (free / (count + 1) as f64, free / (count + 1) as f64),
        "space-around" | "space-evenly" => (free / 2., 0.),
        _ => (0., 0.),
    }
}
impl Builder<'_> {
    fn flex_sources(&mut self, id: NodeId, parent: &Style) -> Result<FlexSources> {
        let mut out = Vec::new();
        let mut positioned = Vec::new();
        let mut texts = Vec::new();
        let mut text_style = parent.clone();
        let flush = |flat: &RenderTree,
                     doc: &Document,
                     out: &mut Vec<(Source, Style)>,
                     texts: &mut Vec<NodeId>,
                     style: &Style| {
            if texts.is_empty() {
                return;
            }
            let whitespace = texts.iter().all(|id| {
                matches!(flat.kind(doc, *id), Ok(Kind::Text(s))
                    if s.chars().all(|c| matches!(c, ' ' | '\n' | '\r' | '\t' | '\x0c')))
            });
            if !whitespace
                || matches!(
                    style.get("white-space"),
                    "pre" | "pre-wrap" | "break-spaces"
                )
            {
                out.push((Source::Text(std::mem::take(texts)), style.clone()));
            } else {
                texts.clear();
            }
        };
        let mut stack = vec![(id, parent.clone(), 0)];
        while let Some((parent_id, parent, index)) = stack.pop() {
            let Some(&child) = self.children(parent_id)?.get(index) else {
                continue;
            };
            stack.push((parent_id, parent.clone(), index + 1));
            self.budget.work(1)?;
            match self.flat.kind(self.doc, child)? {
                Kind::Text(_) => {
                    if !std::rc::Rc::ptr_eq(&parent.values, &text_style.values) {
                        flush(&self.flat, self.doc, &mut out, &mut texts, &text_style);
                        text_style = parent;
                    }
                    texts.push(child);
                }
                Kind::Element(_) => {
                    let style = self.style(child)?;
                    match style.get("display") {
                        "none" => continue,
                        "contents" => {
                            if !self.is_replaced(child) {
                                stack.push((child, style, 0));
                            }
                            continue;
                        }
                        _ => {}
                    }
                    if style.out_of_flow() {
                        positioned.push(child);
                        continue;
                    }
                    flush(&self.flat, self.doc, &mut out, &mut texts, &text_style);
                    if style.get("visibility") == "collapse" {
                        return Err(unsupported("collapsed flex items"));
                    }
                    out.push((Source::Element(child), style));
                }
                _ => {}
            }
        }
        flush(&self.flat, self.doc, &mut out, &mut texts, &text_style);
        out.sort_by_key(|(source, s)| {
            if matches!(source, Source::Text(_)) {
                0
            } else {
                s.get("order").parse::<i32>().unwrap_or(0)
            }
        });
        Ok(FlexSources {
            in_flow: out,
            positioned,
        })
    }
    fn text_content(&self, ids: &[NodeId], style: &Style) -> Result<inline::Content> {
        let mut content = inline::Content::default();
        for id in ids {
            if let Kind::Text(s) = self.flat.kind(self.doc, *id)? {
                content.push(s, *id, style.clone());
            }
        }
        Ok(content)
    }
    fn item_intrinsic(&mut self, source: &Source, style: &Style) -> Result<(f64, f64)> {
        match source {
            Source::Element(id) => self.intrinsic_content(*id, style),
            Source::Text(ids) => {
                inline::intrinsic(self.text_content(ids, style)?, style, &mut self.budget)
            }
        }
    }
    pub(super) fn flex_intrinsic(&mut self, id: NodeId, style: &Style) -> Result<(f64, f64)> {
        let row = style.get("flex-direction").starts_with("row");
        let wrap = style.get("flex-wrap") != "nowrap";
        let items = self.flex_sources(id, style)?.in_flow;
        let gap = style.length("column-gap", None).unwrap_or(0.);
        let mut min: f64 = 0.;
        let mut max: f64 = 0.;
        for (source, s) in &items {
            self.budget.work(1)?;
            let sizes = match source {
                Source::Element(id) => self.intrinsic_outer(*id, s)?,
                Source::Text(_) => self.item_intrinsic(source, s)?,
            };
            if row {
                min = if wrap {
                    min.max(sizes.0)
                } else {
                    min + sizes.0
                };
                max += sizes.1;
            } else {
                min = min.max(sizes.0);
                max = max.max(sizes.1);
            }
        }
        if row && !items.is_empty() {
            let gaps = gap * (items.len() - 1) as f64;
            max += gaps;
            if !wrap {
                min += gaps;
            }
        }
        Ok((coordinate(min)?, coordinate(max)?))
    }
    fn item_tree(
        &mut self,
        item: &Item,
        width: f64,
        height: Option<f64>,
        containing_width: f64,
        containing_height: Option<f64>,
        content_height: bool,
    ) -> Result<Tree> {
        match &item.source {
            Source::Element(id) => self.sized_block(
                *id,
                containing_width,
                containing_height,
                false,
                false,
                Sizing {
                    width: Some(width),
                    height,
                    item: true,
                    content_height,
                    unconstrained_height: content_height,
                    ..Sizing::default()
                },
            ),
            Source::Text(ids) => {
                let content = self.text_content(ids, &item.style)?;
                self.anonymous_inline_tree(ids[0], content, &item.style, width, height)
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn flex_children(
        &mut self,
        style: &Style,
        tree: &mut Tree,
        explicit_height: Option<f64>,
        min_height: f64,
        max_height: f64,
    ) -> Result<f64> {
        let row = style.get("flex-direction").starts_with("row");
        let reversed = style.get("flex-direction").ends_with("reverse");
        let rtl = style.font.options.rtl;
        let main_reverse = if row { reversed ^ rtl } else { reversed };
        let wrap = style.get("flex-wrap") != "nowrap";
        let wrap_reverse = style.get("flex-wrap") == "wrap-reverse";
        let cross_reverse = wrap_reverse ^ (!row && rtl);
        let width = tree.content.width;
        let given_height = explicit_height.map(|h| h.min(max_height).max(min_height));
        let main_gap = style
            .length(
                if row { "column-gap" } else { "row-gap" },
                if row { Some(width) } else { given_height },
            )
            .unwrap_or(0.);
        let cross_gap = style
            .length(
                if row { "row-gap" } else { "column-gap" },
                if row { given_height } else { Some(width) },
            )
            .unwrap_or(0.);
        let mut items = Vec::new();
        let FlexSources {
            in_flow,
            positioned,
        } = self.flex_sources(tree.id, style)?;
        for (source, s) in in_flow {
            let anonymous = matches!(source, Source::Text(_));
            let margins = if anonymous {
                [0.; 4]
            } else {
                ["top", "right", "bottom", "left"].map(|side| {
                    s.length(&format!("margin-{side}"), Some(width))
                        .unwrap_or(0.)
                })
            };
            let auto = if anonymous {
                [false; 4]
            } else {
                ["top", "right", "bottom", "left"]
                    .map(|side| s.get(&format!("margin-{side}")) == "auto")
            };
            let box_edges = if anonymous {
                [0.; 4]
            } else {
                combine_edges(s.padding(Some(width)), s.border_widths())
            };
            // A definite row basis and non-auto minimum determine both
            // inputs without measuring the entire subtree for min/max-content.
            let definite_row = row
                && !anonymous
                && s.get("min-width") != "auto"
                && s.length("flex-basis", Some(width)).is_some();
            let (intr_min, intr_max) = if definite_row {
                (0., 0.)
            } else {
                self.item_intrinsic(&source, &s)?
            };
            let (px, py) = (box_edges[1] + box_edges[3], box_edges[0] + box_edges[2]);
            let content_size = |v: f64, extra: f64| {
                if s.get("box-sizing") == "border-box" {
                    v - extra
                } else {
                    v
                }
            };
            let align = if anonymous || s.get("align-self") == "auto" {
                style.get("align-items")
            } else {
                s.get("align-self")
            }
            .to_string();
            if align == "last baseline" || style.get("align-content").contains("baseline") {
                return Err(unsupported("last/content flex baseline alignment"));
            }
            let cross_width = if row {
                0.
            } else {
                (if anonymous {
                    None
                } else {
                    s.length("width", Some(width))
                })
                .map(|v| content_size(v, px).max(0.))
                .unwrap_or_else(|| {
                    if matches!(align.as_str(), "normal" | "stretch") && !auto[1] && !auto[3] {
                        (width - px - margins[1] - margins[3]).max(0.)
                    } else {
                        intr_max.min((width - px - margins[1] - margins[3]).max(intr_min))
                    }
                })
            };
            let mut item = Item {
                source,
                style: s.clone(),
                margin: margins,
                auto,
                box_edges,
                base: 0.,
                min: 0.,
                max: f64::INFINITY,
                target: 0.,
                grow: if anonymous {
                    0.
                } else {
                    s.get("flex-grow").parse().unwrap_or(0.)
                },
                shrink: if anonymous {
                    1.
                } else {
                    s.get("flex-shrink").parse().unwrap_or(1.)
                },
                tree: None,
                align,
            };
            let natural_height = if !row {
                let t = self.item_tree(&item, cross_width, None, width, given_height, true)?;
                let h = t.content.height;
                item.tree = Some(t);
                h
            } else {
                0.
            };
            let main_size = if row { "width" } else { "height" };
            let main_extra = if row { px } else { py };
            let main_cb = if row { Some(width) } else { given_height };
            let specified = if anonymous {
                None
            } else {
                s.length(main_size, main_cb)
                    .map(|v| content_size(v, main_extra))
            };
            let basis = if anonymous {
                "content"
            } else {
                s.get("flex-basis")
            };
            item.base = match basis {
                "auto" => specified.unwrap_or(if row { intr_max } else { natural_height }),
                "min-content" => {
                    if row {
                        intr_min
                    } else {
                        natural_height
                    }
                }
                "content" | "max-content" => {
                    if row {
                        intr_max
                    } else {
                        natural_height
                    }
                }
                _ => length(basis, main_cb)
                    .map(|v| content_size(v, main_extra))
                    .unwrap_or(if row { intr_max } else { natural_height }),
            };
            item.max = if anonymous {
                f64::INFINITY
            } else {
                s.length(&format!("max-{main_size}"), main_cb)
                    .map(|v| content_size(v, main_extra).max(0.))
                    .unwrap_or(f64::INFINITY)
            };
            item.min = if anonymous {
                if row { intr_min } else { natural_height }
            } else if s.get(&format!("min-{main_size}")) == "auto" {
                if matches!(s.get("overflow-x"), "hidden" | "scroll" | "auto")
                    || matches!(s.get("overflow-y"), "hidden" | "scroll" | "auto")
                {
                    0.
                } else {
                    (if row { intr_min } else { natural_height })
                        .min(specified.unwrap_or(f64::INFINITY))
                        .min(item.max)
                        .max(0.)
                }
            } else {
                s.length(&format!("min-{main_size}"), main_cb)
                    .map(|v| content_size(v, main_extra).max(0.))
                    .unwrap_or(0.)
            };
            coordinate(item.base)?;
            coordinate(item.min)?;
            item.target = item.clamp(item.base);
            items.push(item);
        }
        let limit = if row {
            Some(width)
        } else {
            given_height.or_else(|| max_height.is_finite().then_some(max_height))
        };
        let mut lines: Vec<Line> = Vec::new();
        let mut used = 0.;
        for (i, item) in items.iter().enumerate() {
            self.budget.work(1)?;
            let size = item.target + item.edge(row);
            if lines.is_empty()
                || wrap
                    && limit.is_some_and(|m| used + main_gap + size > m + 1e-8)
                    && !lines.last().unwrap().items.is_empty()
            {
                lines.push(Line {
                    items: Vec::new(),
                    cross: 0.,
                    baseline: 0.,
                });
                used = 0.;
            }
            let line = lines.last_mut().unwrap();
            if !line.items.is_empty() {
                used += main_gap;
            }
            line.items.push(i);
            used += size;
        }
        let natural_main = lines
            .iter()
            .map(|l| {
                l.items
                    .iter()
                    .map(|i| items[*i].target + items[*i].edge(row))
                    .sum::<f64>()
                    + main_gap * l.items.len().saturating_sub(1) as f64
            })
            .fold(0_f64, f64::max);
        self.budget.lines += lines.len();
        if self.budget.lines > MAX_LINES {
            return Err("layout line limit exceeded".into());
        }
        let main = if row {
            width
        } else {
            given_height
                .unwrap_or(natural_main)
                .min(max_height)
                .max(min_height)
        };
        for line in &lines {
            self.flex_lengths(&mut items, &line.items, main, main_gap, row)?;
        }
        let (ms, me) = sides(row, main_reverse);
        let (cs, ce) = sides(!row, cross_reverse);
        for line in &mut lines {
            let mut descent: f64 = 0.;
            for &i in &line.items {
                let item = &items[i];
                let (px, py) = (
                    item.box_edges[1] + item.box_edges[3],
                    item.box_edges[0] + item.box_edges[2],
                );
                let (w, h) = if row {
                    let stretch = !wrap
                        && given_height.is_some()
                        && matches!(item.align.as_str(), "normal" | "stretch")
                        && !item.auto[cs]
                        && !item.auto[ce]
                        && item.style.get("height") == "auto";
                    (
                        unit(item.target),
                        stretch.then(|| {
                            (given_height.unwrap() - item.margin[cs] - item.margin[ce] - py).max(0.)
                        }),
                    )
                } else {
                    let mut w = item.tree.as_ref().unwrap().content.width;
                    if let Source::Element(id) = item.source
                        && self.is_replaced(id)
                        && item.style.get("width") == "auto"
                        && !matches!(item.align.as_str(), "normal" | "stretch")
                    {
                        w = self
                            .replaced_size(
                                id,
                                &item.style,
                                Some(width),
                                given_height,
                                Sizing {
                                    height: Some(unit(item.target)),
                                    ..Sizing::default()
                                },
                            )?
                            .0;
                    }
                    (w, Some(unit(item.target)))
                };
                let reuse = item.tree.as_ref().is_some_and(|t| {
                    (t.content.width - w).abs() < 1e-8
                        && h.is_some_and(|h| (t.content.height - h).abs() < 1e-8)
                });
                if !reuse {
                    items[i].tree =
                        Some(self.item_tree(&items[i], w, h, width, given_height, false)?);
                }
                let item = &items[i];
                let t = item.tree.as_ref().unwrap();
                let cross = if row { t.height } else { t.width };
                line.cross = line.cross.max(cross + item.margin[cs] + item.margin[ce]);
                if row
                    && matches!(item.align.as_str(), "baseline" | "first baseline")
                    && !item.auto[cs]
                    && !item.auto[ce]
                {
                    let b = t.first_baseline.unwrap_or(t.height);
                    line.baseline = line.baseline.max(item.margin[0] + b);
                    descent = descent.max(t.height - b + item.margin[2]);
                }
                let _ = px;
            }
            line.cross = line.cross.max(line.baseline + descent);
        }
        let natural_cross = lines.iter().map(|l| l.cross).sum::<f64>()
            + cross_gap * lines.len().saturating_sub(1) as f64;
        let height = if row {
            given_height
                .unwrap_or(natural_cross)
                .min(max_height)
                .max(min_height)
        } else {
            main
        };
        let cross = if row { height } else { width };
        if !wrap && let Some(l) = lines.first_mut() {
            l.cross = cross;
        }
        let cross_free = cross
            - lines.iter().map(|l| l.cross).sum::<f64>()
            - cross_gap * lines.len().saturating_sub(1) as f64;
        let content_align = style.get("align-content");
        if wrap
            && cross_free > 0.
            && matches!(content_align, "normal" | "stretch")
            && !lines.is_empty()
        {
            let add = cross_free / lines.len() as f64;
            for l in &mut lines {
                l.cross += add;
            }
        }
        let (mut line_start, line_extra) = if !wrap || matches!(content_align, "normal" | "stretch")
        {
            (0., 0.)
        } else {
            packing(content_align, cross_free, lines.len(), wrap_reverse)
        };
        for line in &lines {
            let occupied = line
                .items
                .iter()
                .map(|i| {
                    let t = items[*i].tree.as_ref().unwrap();
                    (if row { t.width } else { t.height })
                        + items[*i].margin[ms]
                        + items[*i].margin[me]
                })
                .sum::<f64>()
                + main_gap * line.items.len().saturating_sub(1) as f64;
            let free = main - occupied;
            let autos = line
                .items
                .iter()
                .map(|i| usize::from(items[*i].auto[ms]) + usize::from(items[*i].auto[me]))
                .sum::<usize>();
            let share = if free > 0. && autos > 0 {
                free / autos as f64
            } else {
                0.
            };
            let justify = match style.get("justify-content") {
                "left" if row => {
                    if main_reverse {
                        "flex-end"
                    } else {
                        "flex-start"
                    }
                }
                "right" if row => {
                    if main_reverse {
                        "flex-start"
                    } else {
                        "flex-end"
                    }
                }
                "left" | "right" => "start",
                other => other,
            };
            let (mut pen, extra) = packing(
                justify,
                if share > 0. { 0. } else { free },
                line.items.len(),
                reversed,
            );
            for &i in &line.items {
                self.budget.work(1)?;
                let item = &items[i];
                let cross_auto = item.auto[cs] || item.auto[ce];
                let auto_cross_size = item.style.get(if row { "height" } else { "width" })
                    == "auto"
                    || matches!(item.source, Source::Text(_));
                if matches!(item.align.as_str(), "normal" | "stretch")
                    && !cross_auto
                    && auto_cross_size
                {
                    let t = item.tree.as_ref().unwrap();
                    let extra = if row {
                        item.box_edges[0] + item.box_edges[2]
                    } else {
                        item.box_edges[1] + item.box_edges[3]
                    };
                    let target = (line.cross - item.margin[cs] - item.margin[ce] - extra).max(0.);
                    let (w, h) = if row {
                        // Match the line's fractional cross size exactly for all
                        // siblings. Rounding would also reflow the tallest subtree.
                        (t.content.width, Some(target))
                    } else {
                        (unit(target), Some(t.content.height))
                    };
                    if (t.content.width - w).abs() > 1e-8
                        || h.is_some_and(|h| (t.content.height - h).abs() > 1e-8)
                    {
                        items[i].tree =
                            Some(self.item_tree(&items[i], w, h, width, given_height, false)?);
                    }
                }
                let item = &items[i];
                let t = item.tree.as_ref().unwrap();
                let (main_size, cross_size) = if row {
                    (t.width, t.height)
                } else {
                    (t.height, t.width)
                };
                pen += if item.auto[ms] {
                    share
                } else {
                    item.margin[ms]
                };
                let cross_free = line.cross - cross_size - item.margin[cs] - item.margin[ce];
                let mut c = item.margin[cs];
                if cross_auto {
                    if cross_free > 0. && item.auto[cs] {
                        c += if item.auto[ce] {
                            cross_free / 2.
                        } else {
                            cross_free
                        };
                    }
                } else if row && matches!(item.align.as_str(), "baseline" | "first baseline") {
                    c = if cross_reverse {
                        line.cross
                            - line.baseline
                            - (t.height - t.first_baseline.unwrap_or(t.height))
                    } else {
                        line.baseline - t.first_baseline.unwrap_or(t.height)
                    };
                } else {
                    let align = match item.align.as_str() {
                        "self-start" => {
                            if !row && item.style.font.options.rtl != rtl {
                                "end"
                            } else {
                                "start"
                            }
                        }
                        "self-end" => {
                            if !row && item.style.font.options.rtl != rtl {
                                "start"
                            } else {
                                "end"
                            }
                        }
                        other => other,
                    };
                    c += packing(align, cross_free, 1, wrap_reverse).0;
                }
                let m = if main_reverse {
                    main - pen - main_size
                } else {
                    pen
                };
                let c = if cross_reverse {
                    cross - line_start - c - cross_size
                } else {
                    line_start + c
                };
                let (x, y) = if row { (m, c) } else { (c, m) };
                let mut t = items[i].tree.take().unwrap();
                t.x += tree.content.x + unit(x) - items[i].margin[3];
                t.y += tree.content.y + unit(y);
                tree.first_baseline
                    .get_or_insert(tree.content.y + unit(y) + t.first_baseline.unwrap_or(t.height));
                tree.baseline = Some(tree.content.y + unit(y) + t.baseline.unwrap_or(t.height));
                tree.children.push(t);
                pen += main_size
                    + if items[i].auto[me] {
                        share
                    } else {
                        items[i].margin[me]
                    }
                    + main_gap
                    + extra;
            }
            line_start += line.cross + cross_gap + line_extra;
        }
        for id in positioned {
            let child = self.style(id)?;
            let mut pending = positioned::Pending::flow(id, tree.static_content(height));
            let main = positioned::Alignment::new(style.get("justify-content"), "start");
            let cross =
                positioned::Alignment::new(child.get("align-self"), style.get("align-items"));
            pending.align = if row { [main, cross] } else { [cross, main] };
            self.defer_positioned(tree.id, pending)?;
        }
        coordinate(height)
    }
    fn flex_lengths(
        &mut self,
        items: &mut [Item],
        line: &[usize],
        available: f64,
        gap: f64,
        row: bool,
    ) -> Result<()> {
        let edges = line.iter().map(|i| items[*i].edge(row)).sum::<f64>()
            + gap * line.len().saturating_sub(1) as f64;
        let grow = line
            .iter()
            .map(|i| items[*i].clamp(items[*i].base))
            .sum::<f64>()
            + edges
            < available;
        let mut frozen = vec![false; line.len()];
        for (j, &i) in line.iter().enumerate() {
            let x = &mut items[i];
            let hypo = x.clamp(x.base);
            if (if grow { x.grow } else { x.shrink }) == 0.
                || grow && x.base > hypo
                || !grow && x.base < hypo
            {
                x.target = hypo;
                frozen[j] = true;
            } else {
                x.target = x.base;
            }
        }
        let initial = available - edges - line.iter().map(|i| items[*i].target).sum::<f64>();
        for _ in 0..=line.len() {
            self.budget.work(line.len())?;
            if frozen.iter().all(|x| *x) {
                return Ok(());
            }
            let mut free = available
                - edges
                - line
                    .iter()
                    .enumerate()
                    .map(|(j, i)| {
                        if frozen[j] {
                            items[*i].target
                        } else {
                            items[*i].base
                        }
                    })
                    .sum::<f64>();
            let sum = line
                .iter()
                .enumerate()
                .filter(|(j, _)| !frozen[*j])
                .map(|(_, i)| {
                    if grow {
                        items[*i].grow
                    } else {
                        items[*i].shrink
                    }
                })
                .sum::<f64>();
            if sum < 1. && (initial * sum).abs() < free.abs() {
                free = initial * sum;
            }
            let weights = line
                .iter()
                .enumerate()
                .filter(|(j, _)| !frozen[*j])
                .map(|(_, i)| {
                    if grow {
                        items[*i].grow
                    } else {
                        items[*i].shrink * items[*i].base.max(0.)
                    }
                })
                .sum::<f64>();
            let mut violations = vec![0.; line.len()];
            let mut total = 0.;
            for (j, &i) in line.iter().enumerate() {
                if frozen[j] {
                    continue;
                }
                let x = &mut items[i];
                let weight = if grow {
                    x.grow
                } else {
                    x.shrink * x.base.max(0.)
                };
                let value = x.base
                    + if weights == 0. {
                        0.
                    } else {
                        free * weight / weights
                    };
                x.target = x.clamp(value);
                violations[j] = x.target - value;
                total += violations[j];
            }
            let mut progress = false;
            for (j, _) in line.iter().enumerate() {
                if !frozen[j]
                    && (total.abs() < 1e-8
                        || total > 0. && violations[j] > 0.
                        || total < 0. && violations[j] < 0.)
                {
                    frozen[j] = true;
                    progress = true;
                }
            }
            if !progress {
                return Err("flex freeze progress budget exceeded".into());
            }
        }
        Err("flex freeze iteration budget exceeded".into())
    }
}
