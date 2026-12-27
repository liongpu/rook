//! Bounded CSS Grid placement and track sizing over the native layout tree.
use super::*;
use rook_css::{GridAreas, GridBreadth as Breadth, GridLine, GridTrack, MAX_GRID_TRACKS as LIMIT};

const _: () = assert!(LIMIT <= u128::BITS as usize);

#[derive(Clone)]
enum Source {
    Element(NodeId),
    Text(Vec<NodeId>),
}
struct Item {
    source: Source,
    style: Style,
    placement: [AxisPlacement; 2],
}
#[derive(Clone, Copy, Default)]
struct AxisPlacement {
    start: Option<i32>,
    span: usize,
}
#[derive(Clone, Copy, Default)]
struct Cell {
    start: [usize; 2],
    span: [usize; 2],
}
struct Plan {
    items: Vec<Item>,
    cells: Vec<Cell>,
    tracks: [Vec<GridTrack>; 2],
    positioned: Vec<NodeId>,
    areas: GridAreas,
    explicit_counts: [usize; 2],
    origin: [i32; 2],
}
struct Matrix {
    bits: [u128; LIMIT],
    major: usize,
    minor: usize,
}
impl Matrix {
    fn available(&self, start: [usize; 2], span: [usize; 2], budget: &mut Budget) -> Result<bool> {
        if start[0] + span[0] > LIMIT || start[1] + span[1] > LIMIT {
            return Ok(false);
        }
        budget.work(span[0])?;
        let mask = Self::mask(start[1], span[1]);
        Ok(self.bits[start[0]..start[0] + span[0]]
            .iter()
            .all(|bits| bits & mask == 0))
    }
    fn mask(start: usize, span: usize) -> u128 {
        (u128::MAX >> (u128::BITS as usize - span)) << start
    }
    fn occupy(&mut self, cell: Cell, budget: &mut Budget) -> Result<()> {
        let end = [cell.start[0] + cell.span[0], cell.start[1] + cell.span[1]];
        if end.iter().any(|&index| index > LIMIT) {
            return Err("grid implicit track limit exceeded".into());
        }
        budget.work(cell.span[0])?;
        let bits = Self::mask(cell.start[1], cell.span[1]);
        for row in &mut self.bits[cell.start[0]..end[0]] {
            *row |= bits;
        }
        self.major = self.major.max(end[0]);
        self.minor = self.minor.max(end[1]);
        Ok(())
    }
}

fn placement(
    start: GridLine,
    end: GridLine,
    areas: &GridAreas,
    index: usize,
    count: i32,
) -> AxisPlacement {
    let resolve = |line: &GridLine, end: bool| match line {
        GridLine::Index(n) if *n < 0 => Some(count + n + 1),
        GridLine::Index(n) => Some(n - 1),
        GridLine::Named(name) => Some(areas.names.get(name).map_or(count + 1, |area| {
            let (start, span) = if index == 0 {
                (area.row, area.rows)
            } else {
                (area.column, area.columns)
            };
            (start + if end { span } else { 0 }) as i32
        })),
        _ => None,
    };
    let span = match (&start, &end) {
        (GridLine::Span(n), _) | (_, GridLine::Span(n)) => *n,
        _ => 1,
    };
    match (resolve(&start, false), resolve(&end, true)) {
        (Some(a), Some(b)) => AxisPlacement {
            start: Some(a.min(b)),
            span: (a.abs_diff(b) as usize).max(1),
        },
        (Some(a), None) => AxisPlacement {
            start: Some(a),
            span,
        },
        (None, Some(b)) => AxisPlacement {
            start: Some(b - span as i32),
            span,
        },
        (None, None) => AxisPlacement { start: None, span },
    }
}
fn place(
    items: &[Item],
    explicit: [usize; 2],
    column_flow: bool,
    dense: bool,
    budget: &mut Budget,
) -> Result<([i32; 2], [usize; 2], Vec<Cell>)> {
    let origin = [0, 1].map(|axis| {
        items
            .iter()
            .filter_map(|item| item.placement[axis].start)
            .min()
            .unwrap_or(0)
            .min(0)
    });
    let swivel = |a: usize| if column_flow { 1 - a } else { a };
    let axes = [0, 1].map(swivel);
    let extent = [0, 1].map(|axis| explicit[axis] + origin[axis].unsigned_abs() as usize);
    let mut matrix = Matrix {
        bits: [0; LIMIT],
        major: extent[axes[0]],
        minor: extent[axes[1]],
    };
    let mut cells = vec![Cell::default(); items.len()];
    let mut anchors = Vec::with_capacity(items.len());
    for item in items {
        let starts = axes.map(|axis| {
            item.placement[axis]
                .start
                .map(|start| (start - origin[axis]) as usize)
        });
        let spans = axes.map(|axis| item.placement[axis].span);
        for (start, span) in starts.iter().zip(spans) {
            if start.unwrap_or(0) + span > LIMIT {
                return Err("grid implicit track limit exceeded".into());
            }
        }
        matrix.major = matrix
            .major
            .max(starts[0].map_or(0, |start| start + spans[0]));
        matrix.minor = matrix.minor.max(starts[1].unwrap_or(0) + spans[1]);
        anchors.push((starts, spans));
    }
    if matrix.major > LIMIT || matrix.minor > LIMIT {
        return Err("grid track limit exceeded".into());
    }

    for (i, &(starts, span)) in anchors.iter().enumerate() {
        if let [Some(row), Some(column)] = starts {
            let cell = Cell {
                start: [row, column],
                span,
            };
            matrix.occupy(cell, budget)?;
            cells[i] = cell;
        }
    }
    // Items locked to a row are assigned before items whose row is automatic.
    let mut next_column = [0; LIMIT];
    for (i, &(starts, span)) in anchors.iter().enumerate() {
        if let [Some(row), None] = starts {
            let start = if dense { 0 } else { next_column[row] };
            let mut position = None;
            for column in start..=LIMIT - span[1] {
                if matrix.available([row, column], span, budget)? {
                    position = Some(column);
                    break;
                }
            }
            let column = position.ok_or("grid row placement limit exceeded")?;
            let cell = Cell {
                start: [row, column],
                span,
            };
            matrix.occupy(cell, budget)?;
            next_column[row] = column + span[1];
            cells[i] = cell;
        }
    }
    let mut cursor = [0, 0];
    for (i, &(starts, span)) in anchors.iter().enumerate() {
        if starts[0].is_some() {
            continue;
        }
        if dense {
            cursor = [0, 0];
        }
        if let Some(column) = starts[1] {
            if column < cursor[1] {
                cursor[0] += 1;
            }
            cursor[1] = column;
        }
        loop {
            if cursor[0] + span[0] > LIMIT {
                return Err("grid auto-placement limit exceeded".into());
            }
            budget.work(1)?;
            if cursor[1] + span[1] > matrix.minor {
                cursor = [cursor[0] + 1, starts[1].unwrap_or(0)];
            } else if matrix.available(cursor, span, budget)? {
                let cell = Cell {
                    start: cursor,
                    span,
                };
                matrix.occupy(cell, budget)?;
                cells[i] = cell;
                break;
            } else if starts[1].is_some() {
                cursor[0] += 1;
            } else {
                cursor[1] += 1;
            }
        }
    }
    if column_flow {
        for cell in &mut cells {
            cell.start.swap(0, 1);
            cell.span.swap(0, 1);
        }
    }
    let counts = [matrix.major, matrix.minor];
    Ok((origin, [counts[axes[0]], counts[axes[1]]], cells))
}

#[derive(Clone, Copy)]
struct Measure {
    min: f64,
    max: f64,
}
#[derive(Clone)]
struct Size {
    base: f64,
    target: f64,
    limit: f64,
    flex: f64,
    fixed_min: bool,
    intrinsic_max: bool,
    stretch: bool,
}
impl Size {
    fn new(track: &GridTrack, available: Option<f64>) -> Self {
        let fixed = |b: &Breadth| match b {
            Breadth::Length(value) => length(value, available),
            _ => None,
        };
        let lower = fixed(&track.min);
        let upper = fixed(&track.max);
        let base = lower.unwrap_or(0.);
        let fit = track
            .fit
            .as_deref()
            .and_then(|value| length(value, available));
        Self {
            base,
            target: base,
            limit: upper.or(fit).unwrap_or(f64::INFINITY).max(base),
            flex: if let Breadth::Fraction(fr) = track.max {
                fr
            } else {
                0.
            },
            fixed_min: lower.is_some(),
            intrinsic_max: upper.is_none() && !matches!(track.max, Breadth::Fraction(0.)),
            stretch: matches!(track.max, Breadth::Auto)
                || matches!(track.max, Breadth::Length(_)) && upper.is_none(),
        }
    }
}

// Distribute a spanning contribution among tracks that can accept it. The
// smallest headroom freezes first so a bounded max does not absorb free space.
fn distribute(
    sizes: &mut [Size],
    indices: &[usize],
    mut free: f64,
    max_phase: bool,
    budget: &mut Budget,
) -> Result<()> {
    if free <= 0. || indices.is_empty() {
        return Ok(());
    }
    let mut remaining = indices.to_vec();
    while free > 1e-8 && !remaining.is_empty() {
        budget.work(remaining.len())?;
        let share = free / remaining.len() as f64;
        let mut actual = 0.;
        remaining.retain(|&index| {
            let s = &mut sizes[index];
            let value = if max_phase {
                &mut s.target
            } else {
                &mut s.base
            };
            let growth = if max_phase {
                share.min((s.limit - *value).max(0.))
            } else {
                share
            };
            *value += growth;
            actual += growth;
            growth >= share
        });
        if actual <= 1e-8 {
            break;
        }
        free -= actual;
    }
    Ok(())
}
fn track_measurements(
    tracks: &[GridTrack],
    mut contributions: Vec<(usize, usize, Measure)>,
    available: Option<f64>,
    gap: f64,
    budget: &mut Budget,
) -> Result<Vec<Size>> {
    let mut sizes: Vec<_> = tracks
        .iter()
        .map(|track| Size::new(track, available))
        .collect();
    contributions.sort_by_key(|&(_, span, _)| span);
    for &(start, span, measure) in &contributions {
        let end = start + span;
        let distance = gap * (span - 1) as f64;
        budget.work(span)?;
        let flex_span = span > 1 && sizes[start..end].iter().any(|s| s.flex > 0.);
        let eligible: Vec<_> = (start..end)
            .filter(|&i| {
                !sizes[i].fixed_min
                    && (!flex_span
                        || matches!(tracks[i].min, Breadth::MinContent | Breadth::MaxContent))
            })
            .collect();
        let demand = if eligible
            .iter()
            .any(|&i| matches!(tracks[i].min, Breadth::MaxContent))
        {
            measure.max
        } else {
            measure.min
        };
        let used = sizes[start..end].iter().map(|s| s.base).sum::<f64>() + distance;
        distribute(&mut sizes, &eligible, demand - used, false, budget)?;
    }
    for s in &mut sizes {
        s.limit = s.limit.max(s.base);
        s.target = if !s.intrinsic_max && s.limit.is_finite() {
            s.limit
        } else {
            s.base
        };
    }
    for &(start, span, measure) in &contributions {
        let end = start + span;
        let distance = gap * (span - 1) as f64;
        budget.work(span)?;
        let mut eligible: Vec<_> = (start..end)
            .filter(|&i| sizes[i].intrinsic_max && sizes[i].flex == 0.)
            .collect();
        if eligible.is_empty() {
            eligible.extend((start..end).filter(|&i| sizes[i].flex > 0.));
        }
        let demand = if eligible
            .iter()
            .all(|&i| matches!(tracks[i].max, Breadth::MinContent))
        {
            measure.min
        } else {
            measure.max
        };
        let used = sizes[start..end].iter().map(|s| s.target).sum::<f64>() + distance;
        distribute(&mut sizes, &eligible, demand - used, true, budget)?;
    }
    Ok(sizes)
}

fn spacing(align: &str, free: f64, count: usize) -> (f64, f64) {
    if count == 0 {
        return (0., 0.);
    }
    if align.starts_with("safe ") && free < 0. {
        return (0., 0.);
    }
    match align
        .trim_start_matches("safe ")
        .trim_start_matches("unsafe ")
    {
        "end" | "flex-end" => (free, 0.),
        "center" => (free / 2., 0.),
        "space-between" if free > 0. && count > 1 => (0., free / (count - 1) as f64),
        "space-around" if free > 0. => (free / (2. * count as f64), free / count as f64),
        "space-evenly" if free > 0. => (free / (count + 1) as f64, free / (count + 1) as f64),
        "space-around" | "space-evenly" => ((free / 2.).max(0.), 0.),
        _ => (0., 0.),
    }
}

struct Axis {
    start: Vec<f64>,
    end: Vec<f64>,
    extent: f64,
}
impl Axis {
    fn area(&self, start: usize, span: usize) -> (f64, f64) {
        (
            self.start[start],
            self.end[start + span - 1] - self.start[start],
        )
    }

    fn solve(
        sizes: &[Size],
        available: Option<f64>,
        gap: f64,
        align: &str,
        budget: &mut Budget,
    ) -> Result<Self> {
        let gaps = gap * sizes.len().saturating_sub(1) as f64;
        let mut widths: Vec<_> = sizes.iter().map(|s| s.base).collect();
        if let Some(available) = available {
            let mut free = (available - gaps - widths.iter().sum::<f64>()).max(0.);
            let mut grow: Vec<_> = (0..sizes.len())
                .filter(|&i| sizes[i].flex == 0. && widths[i] < sizes[i].target)
                .collect();
            while free > 1e-8 && !grow.is_empty() {
                budget.work(grow.len())?;
                let share = free / grow.len() as f64;
                let mut actual = 0.;
                grow.retain(|&i| {
                    let growth = share.min(sizes[i].target - widths[i]);
                    widths[i] += growth;
                    actual += growth;
                    growth >= share
                });
                if actual <= 1e-8 {
                    break;
                }
                free -= actual;
            }

            let mut flex: Vec<_> = (0..sizes.len()).filter(|&i| sizes[i].flex > 0.).collect();
            let mut available_flex = free + flex.iter().map(|&i| widths[i]).sum::<f64>();
            while !flex.is_empty() {
                budget.work(flex.len())?;
                let fraction = available_flex.max(0.)
                    / flex.iter().map(|&i| sizes[i].flex).sum::<f64>().max(1.);
                let count = flex.len();
                flex.retain(|&i| {
                    if widths[i] > fraction * sizes[i].flex {
                        available_flex -= widths[i];
                        false
                    } else {
                        true
                    }
                });
                if flex.len() == count {
                    for i in flex {
                        widths[i] = fraction * sizes[i].flex;
                    }
                    break;
                }
            }
            let free = available - gaps - widths.iter().sum::<f64>();
            if free > 0. && matches!(align, "normal" | "stretch") {
                let stretch = sizes.iter().filter(|size| size.stretch).count();
                if stretch != 0 {
                    for (w, size) in widths.iter_mut().zip(sizes) {
                        if size.stretch {
                            *w += free / stretch as f64;
                        }
                    }
                }
            }
        } else {
            let fraction = sizes
                .iter()
                .filter(|s| s.flex > 0.)
                .map(|s| (s.base / s.flex.max(1.)).max(s.target / s.flex.max(1.)))
                .fold(0., f64::max);
            for (w, s) in widths.iter_mut().zip(sizes) {
                *w = if s.flex > 0. {
                    s.base.max(fraction * s.flex)
                } else {
                    s.target
                };
            }
        }
        let used = coordinate(gaps + widths.iter().sum::<f64>())?;
        let (offset, extra) = spacing(align, available.map_or(0., |n| n - used), widths.len());
        let mut axis = Self {
            start: Vec::new(),
            end: Vec::new(),
            extent: used,
        };
        let mut pen = coordinate(offset)?;
        for width in widths {
            axis.start.push((pen * 64.).round() / 64.);
            let end = coordinate(pen + width)?;
            axis.end.push((end * 64.).round() / 64.);
            pen = end + gap + extra;
        }
        Ok(axis)
    }
}

impl Builder<'_> {
    fn grid_sources(
        &mut self,
        id: NodeId,
        parent: &Style,
        items: &mut Vec<(Source, Style)>,
        positioned: &mut Vec<NodeId>,
    ) -> Result<()> {
        for &child in self.children_for_traversal(id)?.iter() {
            self.budget.work(1)?;
            match self.flat.kind(self.doc, child)? {
                Kind::Text(text) => {
                    if let Some((Source::Text(previous), style)) = items.last_mut()
                        && std::rc::Rc::ptr_eq(&style.values, &parent.values)
                        && self.flat.parent(self.doc, previous[0])? == Some(id)
                    {
                        previous.push(child);
                    } else {
                        items.push((Source::Text(vec![child]), parent.clone()));
                    }
                    self.budget.work(text.len())?;
                }
                Kind::Element(_) => {
                    let style = self.style(child)?;
                    if style.get("display") == "none" {
                        continue;
                    }
                    if style.get("display") == "contents" {
                        if !self.is_replaced(child) {
                            self.grid_sources(child, &style, items, positioned)?;
                        }
                    } else if style.out_of_flow() {
                        positioned.push(child);
                    } else {
                        items.push((Source::Element(child), style));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn grid_plan(&mut self, id: NodeId, style: &Style) -> Result<Plan> {
        let areas = rook_css::grid_areas(style.get("grid-template-areas"))?;
        let explicit = ["grid-template-rows", "grid-template-columns"]
            .map(|key| rook_css::grid_tracks(style.get(key)));
        let [rows, cols] = explicit;
        let templates = [rows?, cols?];
        let counts = [
            templates[0].len().max(areas.rows),
            templates[1].len().max(areas.columns),
        ];
        let mut sources = Vec::new();
        let mut positioned = Vec::new();
        self.grid_sources(id, style, &mut sources, &mut positioned)?;
        let mut items = Vec::new();
        for (source, style) in sources {
            let paths = [
                ("grid-row-start", "grid-row-end"),
                ("grid-column-start", "grid-column-end"),
            ];
            let mut placements = [AxisPlacement {
                start: None,
                span: 1,
            }; 2];
            if let Source::Text(ids) = &source {
                if !matches!(style.get("white-space"), "pre"|"pre-wrap"|"break-spaces")
                    && ids.iter().all(|id| matches!(self.flat.kind(self.doc, *id), Ok(Kind::Text(s)) if s.bytes().all(|b| matches!(b,b' '|b'\n'|b'\r'|b'\t'|b'\x0c'))))
                {
                    continue;
                }
            } else {
                for (i, (a, b)) in paths.iter().enumerate() {
                    placements[i] = placement(
                        rook_css::grid_line(style.get(a))?,
                        rook_css::grid_line(style.get(b))?,
                        &areas,
                        i,
                        counts[i] as i32,
                    );
                }
            }
            items.push(Item {
                source,
                style,
                placement: placements,
            });
        }
        items.sort_by_key(|item| match item.source {
            Source::Element(_) => item.style.get("order").parse::<i32>().unwrap_or_default(),
            Source::Text(_) => 0,
        });
        let flow = style.get("grid-auto-flow");
        let (origin, extent, cells) = place(
            &items,
            counts,
            flow.starts_with("column"),
            flow.ends_with("dense"),
            &mut self.budget,
        )?;
        let implicit = [
            rook_css::grid_tracks(style.get("grid-auto-rows"))?,
            rook_css::grid_tracks(style.get("grid-auto-columns"))?,
        ];
        let tracks = [0, 1].map(|axis| {
            let mut explicit = templates[axis].clone();
            explicit.resize(
                counts[axis],
                GridTrack {
                    min: Breadth::Auto,
                    max: Breadth::Auto,
                    fit: None,
                },
            );
            let cycle = &implicit[axis];
            (0..extent[axis])
                .map(|index| {
                    let line = index as i32 + origin[axis];
                    if let Some(track) = usize::try_from(line).ok().and_then(|i| explicit.get(i)) {
                        track.clone()
                    } else {
                        let i = if line < 0 {
                            line
                        } else {
                            line - explicit.len() as i32
                        };
                        cycle[i.rem_euclid(cycle.len() as i32) as usize].clone()
                    }
                })
                .collect()
        });
        Ok(Plan {
            items,
            cells,
            tracks,
            positioned,
            areas,
            explicit_counts: counts,
            origin,
        })
    }

    fn grid_layout_text(&self, ids: &[NodeId], style: &Style) -> Result<inline::Content> {
        let mut text = inline::Content::default();
        for id in ids {
            if let Kind::Text(s) = self.flat.kind(self.doc, *id)? {
                text.push(s, *id, style.clone());
            }
        }
        Ok(text)
    }

    fn grid_widths(
        &mut self,
        plan: &Plan,
        available: Option<f64>,
        gap: f64,
    ) -> Result<(Vec<Size>, Vec<Measure>)> {
        let mut measurements = Vec::new();
        for (item, cell) in plan.items.iter().zip(&plan.cells) {
            let [_, column] = cell.start;
            let [_, span] = cell.span;
            let (minimum, maximum) = match &item.source {
                Source::Element(id) => {
                    let s = &item.style;
                    // Definite fixed tracks need no intrinsic measurement. In
                    // particular a zero-minimum flex track cannot grow to its
                    // item's content size in a definite container.
                    if available.is_some()
                        && plan.tracks[1][column..column + span].iter().all(|t| {
                            matches!(t.min, Breadth::Length(_))
                                && matches!(t.max, Breadth::Length(_) | Breadth::Fraction(_))
                        })
                        && s.get("justify-self") == "auto"
                    {
                        (0., 0.)
                    } else {
                        self.intrinsic_outer(*id, s)?
                    }
                }
                Source::Text(ids) => inline::intrinsic(
                    self.grid_layout_text(ids, &item.style)?,
                    &item.style,
                    &mut self.budget,
                )?,
            };
            let min = if matches!(item.style.get("overflow-x"), "auto" | "scroll" | "hidden")
                && item.style.get("min-width") == "auto"
            {
                0.
            } else {
                minimum
            };
            measurements.push(Measure { min, max: maximum });
        }
        let contributions = plan
            .cells
            .iter()
            .zip(&measurements)
            .map(|(cell, measure)| (cell.start[1], cell.span[1], *measure))
            .collect();
        let tracks = track_measurements(
            &plan.tracks[1],
            contributions,
            available,
            gap,
            &mut self.budget,
        )?;
        Ok((tracks, measurements))
    }

    pub(super) fn grid_intrinsic(&mut self, id: NodeId, style: &Style) -> Result<(f64, f64)> {
        let plan = self.grid_plan(id, style)?;
        let gap = style.length("column-gap", None).unwrap_or(0.);
        let (sizes, _) = self.grid_widths(&plan, None, gap)?;
        let min =
            sizes.iter().map(|s| s.base).sum::<f64>() + gap * sizes.len().saturating_sub(1) as f64;
        let max = Axis::solve(&sizes, None, gap, "start", &mut self.budget)?.extent;
        Ok((coordinate(min)?, max.max(min)))
    }

    fn grid_item_tree(
        &mut self,
        item: &Item,
        width: f64,
        available: f64,
        height: Option<f64>,
        stretch: bool,
    ) -> Result<Tree> {
        match &item.source {
            Source::Element(id) => {
                let s = &item.style;
                let padding = s.padding(Some(available));
                let border = s.border_widths();
                let py = padding[0] + padding[2] + border[0] + border[2];
                let margins = margins(s, available);
                let forced_height = height
                    .filter(|_| stretch && s.get("height") == "auto")
                    .map(|h| (h - margins[0] - margins[2] - py).max(0.));
                self.sized_block(
                    *id,
                    available,
                    height,
                    false,
                    false,
                    Sizing {
                        width: Some(width),
                        height: forced_height,
                        item: true,
                        ..Default::default()
                    },
                )
            }
            Source::Text(ids) => self.anonymous_inline_tree(
                ids[0],
                self.grid_layout_text(ids, &item.style)?,
                &item.style,
                width,
                height.filter(|_| stretch),
            ),
        }
    }

    pub(super) fn grid_children(
        &mut self,
        style: &Style,
        tree: &mut Tree,
        height: Option<f64>,
        min_height: f64,
        max_height: f64,
    ) -> Result<f64> {
        let plan = self.grid_plan(tree.id, style)?;
        self.grid_paint_order.insert(
            tree.id,
            plan.items
                .iter()
                .flat_map(|item| match &item.source {
                    Source::Element(id) => std::slice::from_ref(id).iter().copied(),
                    Source::Text(ids) => ids.iter().copied(),
                })
                .chain(plan.positioned.iter().copied())
                .collect(),
        );
        let width = tree.content.width;
        let x_gap = style.length("column-gap", Some(width)).unwrap_or(0.);
        let y_gap = style.length("row-gap", height).unwrap_or(0.);
        let (x_sizes, measured) = self.grid_widths(&plan, Some(width), x_gap)?;
        let x_axis = Axis::solve(
            &x_sizes,
            Some(width),
            x_gap,
            style.get("justify-content"),
            &mut self.budget,
        )?;
        let mut rows = Vec::new();
        let mut children = Vec::new();
        for (i, cell) in plan.cells.iter().enumerate() {
            let item = &plan.items[i];
            let (_, area) = x_axis.area(cell.start[1], cell.span[1]);
            let s = &item.style;
            let justify = alignment(s.get("justify-self"), style.get("justify-items"));
            let align = alignment(s.get("align-self"), style.get("align-items"));
            let ms = item_margins(item, area);
            let padding = s.padding(Some(area));
            let border = s.border_widths();
            let px = if matches!(item.source, Source::Text(_)) {
                0.
            } else {
                padding[1] + padding[3] + border[1] + border[3]
            };
            let avail = (area - ms[1] - ms[3] - px).max(0.);
            let automatic_margin = matches!(item.source, Source::Element(_))
                && (s.get("margin-left") == "auto" || s.get("margin-right") == "auto");
            let replaced = matches!(item.source, Source::Element(id) if self.is_replaced(id));
            let stretch =
                !automatic_margin && (justify == "stretch" || justify == "normal" && !replaced);
            let w = if matches!(item.source, Source::Text(_)) {
                avail
            } else if let Some(w) = s.length("width", Some(area)) {
                if s.get("box-sizing") == "border-box" {
                    (w - px).max(0.)
                } else {
                    w
                }
            } else if stretch {
                avail
            } else if let Source::Element(id) = item.source {
                if replaced {
                    self.replaced_size(id, s, Some(area), height, Sizing::default())?
                        .0
                } else {
                    let m = if measured[i].max == 0. {
                        self.intrinsic_outer(id, s)?.1
                    } else {
                        measured[i].max
                    };
                    avail.min((m - px - ms[1] - ms[3]).max(0.))
                }
            } else {
                avail
            };
            let height_hint = fixed_area(
                &plan.tracks[0][cell.start[0]..cell.start[0] + cell.span[0]],
                height,
                y_gap,
            );
            let child = self.grid_item_tree(item, w, area, height_hint, false)?;
            let demand = child.height + ms[0] + ms[2];
            let min = if matches!(s.get("overflow-y"), "hidden" | "scroll" | "auto")
                && s.get("min-height") == "auto"
            {
                0.
            } else {
                demand
            };
            rows.push((cell.start[0], cell.span[0], Measure { min, max: demand }));
            children.push((child, w, ms, justify, align, replaced, height_hint));
        }
        let y_sizes = track_measurements(&plan.tracks[0], rows, height, y_gap, &mut self.budget)?;
        let natural = if let Some(height) = height {
            height
        } else {
            Axis::solve(&y_sizes, None, y_gap, "start", &mut self.budget)?.extent
        };
        let used = coordinate(natural.min(max_height).max(min_height))?;
        let y_axis = Axis::solve(
            &y_sizes,
            Some(used),
            y_gap,
            style.get("align-content"),
            &mut self.budget,
        )?;
        let rtl = style.font.options.rtl;
        for (i, (mut child, w, ms, justify, align, replaced, height_hint)) in
            children.into_iter().enumerate()
        {
            let item = &plan.items[i];
            let cell = plan.cells[i];
            let (mut x, area) = x_axis.area(cell.start[1], cell.span[1]);
            let (y, cross) = y_axis.area(cell.start[0], cell.span[0]);
            if rtl {
                x = width - x - area;
            }
            let s = &item.style;
            let element = matches!(item.source, Source::Element(_));
            let auto_top = element && s.get("margin-top") == "auto";
            let auto_bottom = element && s.get("margin-bottom") == "auto";
            let stretch = !(auto_top || auto_bottom)
                && (align == "stretch" || align == "normal" && !replaced);
            let height_dependent = element
                && (s.get("height").ends_with('%')
                    || s.get("min-height").ends_with('%')
                    || s.get("max-height").ends_with('%')
                    || s.get("position") == "relative");
            if height_dependent && height_hint != Some(cross)
                || stretch
                    && s.get("height") == "auto"
                    && (child.height + ms[0] + ms[2] - cross).abs() >= 0.01
            {
                child = self.grid_item_tree(item, w, area, Some(cross), stretch)?;
            }
            let auto_left = element && s.get("margin-left") == "auto";
            let auto_right = element && s.get("margin-right") == "auto";
            let empty_x = area - child.width - ms[1] - ms[3];
            let empty_y = cross - child.height - ms[0] - ms[2];
            let dx = offset(justify, empty_x, auto_left, auto_right, rtl);
            let dy = offset(align, empty_y, auto_top, auto_bottom, false);
            child.x += tree.content.x + x + dx;
            child.y += tree.content.y + y + ms[0] + dy;
            tree.first_baseline
                .get_or_insert(child.y + child.first_baseline.unwrap_or(child.height));
            tree.baseline = Some(child.y + child.baseline.unwrap_or(child.height));
            tree.children.push(child);
        }
        for &id in &plan.positioned {
            let child = self.style(id)?;
            let mut pending = positioned::Pending::flow(id, tree.static_content(used));
            pending.align = [
                positioned::Alignment::new(child.get("justify-self"), style.get("justify-items")),
                positioned::Alignment::new(child.get("align-self"), style.get("align-items")),
            ];
            if style.containing_block() && child.get("position") == "absolute" {
                let rows = plan.positioned_edges(&child, 0, &y_axis)?;
                let columns = plan.positioned_edges(&child, 1, &x_axis)?;
                pending.grid = [
                    if rtl {
                        [columns[1], columns[0]].map(|x| x.map(|x| tree.content.x + width - x))
                    } else {
                        columns.map(|x| x.map(|x| tree.content.x + x))
                    },
                    rows.map(|y| y.map(|y| tree.content.y + y)),
                ];
            }
            self.defer_positioned(tree.id, pending)?;
        }
        Ok(used)
    }
}
impl Plan {
    fn positioned_edges(
        &self,
        style: &Style,
        direction: usize,
        axis: &Axis,
    ) -> Result<[Option<f64>; 2]> {
        let names = if direction == 0 {
            ["grid-row-start", "grid-row-end"]
        } else {
            ["grid-column-start", "grid-column-end"]
        };
        let start = rook_css::grid_line(style.get(names[0]))?;
        let end = rook_css::grid_line(style.get(names[1]))?;
        let has_line = |line: &GridLine| match line {
            GridLine::Named(name) => self.areas.names.contains_key(name),
            GridLine::Index(_) => true,
            _ => false,
        };
        let used = [has_line(&start), has_line(&end)];
        let is_span = [
            matches!(start, GridLine::Span(_)),
            matches!(end, GridLine::Span(_)),
        ];
        let place = placement(
            start,
            end,
            &self.areas,
            direction,
            self.explicit_counts[direction] as i32,
        );
        let Some(start) = place.start else {
            return Ok([None; 2]);
        };
        let index = start - self.origin[direction];
        let end = index + place.span as i32;
        let edge = |line: i32, ending: bool| {
            let i = usize::try_from(line).ok()?;
            if ending {
                if i == 0 {
                    axis.start.first().copied()
                } else {
                    axis.end.get(i - 1).copied()
                }
            } else if i == axis.start.len() {
                axis.end.last().copied()
            } else {
                axis.start.get(i).copied()
            }
        };
        Ok([
            (used[0] || is_span[0] && used[1])
                .then(|| edge(index, false))
                .flatten(),
            (used[1] || is_span[1] && used[0])
                .then(|| edge(end, true))
                .flatten(),
        ])
    }
}
fn fixed_area(tracks: &[GridTrack], available: Option<f64>, gap: f64) -> Option<f64> {
    let mut area = gap * tracks.len().saturating_sub(1) as f64;
    for track in tracks {
        let (Breadth::Length(min), Breadth::Length(max)) = (&track.min, &track.max) else {
            return None;
        };
        area += length(min, available)?.max(length(max, available)?);
    }
    Some(area)
}
fn margins(s: &Style, w: f64) -> [f64; 4] {
    ["margin-top", "margin-right", "margin-bottom", "margin-left"]
        .map(|p| s.length(p, Some(w)).unwrap_or(0.))
}
fn item_margins(item: &Item, available: f64) -> [f64; 4] {
    match item.source {
        Source::Element(_) => margins(&item.style, available),
        Source::Text(_) => [0.; 4],
    }
}
fn alignment<'a>(value: &'a str, parent: &'a str) -> &'a str {
    if value == "auto" { parent } else { value }
}
fn offset(align: &str, free: f64, auto_min: bool, auto_max: bool, rtl: bool) -> f64 {
    if auto_min || auto_max {
        return if auto_min {
            free.max(0.) / if auto_max { 2. } else { 1. }
        } else {
            0.
        };
    }
    if align.starts_with("safe ") && free < 0. {
        return if rtl { free } else { 0. };
    }
    match align
        .trim_start_matches("safe ")
        .trim_start_matches("unsafe ")
    {
        "center" => free / 2.,
        "right" => free,
        "left" => 0.,
        "end" | "self-end" | "flex-end" => {
            if rtl {
                0.
            } else {
                free
            }
        }
        _ => {
            if rtl {
                free
            } else {
                0.
            }
        }
    }
}
