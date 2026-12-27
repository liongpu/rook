//! Shared edges are resolved in grid coordinates before measuring the cells.
use super::*;
use std::cmp::Ordering;
use tiny_skia::Color;

const MAX_EDGES: usize = 32_768;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum BorderKind {
    None,
    Inset,
    Groove,
    Outset,
    Ridge,
    Dotted,
    Dashed,
    Solid,
    Double,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Border {
    width: f64,
    kind: BorderKind,
    color: Color,
    origin: Origin,
    leading: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    Table,
    ColumnGroup,
    Column,
    RowGroup,
    Row,
    Cell,
}

impl Border {
    fn compare(self, other: Self) -> Ordering {
        (self.kind == BorderKind::Hidden)
            .cmp(&(other.kind == BorderKind::Hidden))
            .then_with(|| self.width.total_cmp(&other.width))
            .then_with(|| self.kind.cmp(&other.kind))
            .then_with(|| self.origin.cmp(&other.origin))
            .then_with(|| self.leading.cmp(&other.leading))
    }

    fn paints(self) -> bool {
        self.kind != BorderKind::Hidden && self.width > 0. && self.color.alpha() > 0.
    }
}

fn borders(style: &Style, origin: Origin, rtl: bool) -> Result<[Border; 4]> {
    let widths = style.border_widths();
    let mut result = [Border {
        width: 0.,
        kind: BorderKind::None,
        color: Color::TRANSPARENT,
        origin,
        leading: false,
    }; 4];
    for (i, (kind, color)) in [
        ("border-top-style", "border-top-color"),
        ("border-right-style", "border-right-color"),
        ("border-bottom-style", "border-bottom-color"),
        ("border-left-style", "border-left-color"),
    ]
    .into_iter()
    .enumerate()
    {
        let kind = match style.get(kind) {
            "hidden" => BorderKind::Hidden,
            "inset" => BorderKind::Inset,
            "groove" => BorderKind::Groove,
            "outset" => BorderKind::Outset,
            "ridge" => BorderKind::Ridge,
            "dotted" => BorderKind::Dotted,
            "dashed" => BorderKind::Dashed,
            "solid" => BorderKind::Solid,
            "double" => BorderKind::Double,
            _ => BorderKind::None,
        };
        let width = coordinate(widths[i])?;
        let color = if width > 0. && style.get("visibility") == "visible" {
            raster::color(style.get(color))?
        } else {
            Color::TRANSPARENT
        };
        result[i] = Border {
            width,
            kind,
            origin,
            color,
            leading: i == 2 || i == if rtl { 3 } else { 1 },
        };
    }
    Ok(result)
}

#[derive(Clone, Copy)]
pub(super) struct ColumnEdges {
    pub id: NodeId,
    pub group: Option<NodeId>,
}

#[derive(Clone, Debug)]
pub(crate) struct BorderRun {
    pub rect: Rect,
    pub horizontal: bool,
    pub color: Color,
    pub kind: BorderKind,
}

type Edges = BTreeMap<(usize, usize), Border>;

#[derive(Default)]
pub(super) struct CollapsedBorders {
    // (grid line, track along the line). Horizontal lines are row boundaries.
    horizontal: Edges,
    vertical: Edges,
    pub outer: [f64; 4],
    rtl: bool,
}

struct Tracks {
    rows: usize,
    columns: usize,
    // A nonzero owner on both sides of an interior line suppresses that line
    // under a spanning cell, including contributions from rows and columns.
    owners: Vec<usize>,
}

impl Tracks {
    fn new(grid: &Grid, budget: &mut Budget) -> Result<Self> {
        let rows = grid.rows.len();
        let columns = grid.columns.len();
        let mut owners = Vec::new();
        if grid
            .cells
            .iter()
            .any(|cell| cell.rows > 1 || cell.columns > 1)
        {
            budget.work(rows * columns)?;
            owners.resize(rows * columns, 0);
            for (index, cell) in grid.cells.iter().enumerate() {
                budget.work(cell.rows * cell.columns)?;
                for row in cell.row..cell.row + cell.rows {
                    let start = row * columns + cell.column;
                    owners[start..start + cell.columns].fill(index + 1);
                }
            }
        }
        Ok(Self {
            rows,
            columns,
            owners,
        })
    }

    fn under_span(&self, horizontal: bool, line: usize, track: usize) -> bool {
        if self.owners.is_empty() || line == 0 {
            return false;
        }
        let (before, after) = if horizontal && line < self.rows {
            (
                (line - 1) * self.columns + track,
                line * self.columns + track,
            )
        } else if !horizontal && line < self.columns {
            (track * self.columns + line - 1, track * self.columns + line)
        } else {
            return false;
        };
        self.owners[before] != 0 && self.owners[before] == self.owners[after]
    }
}

impl CollapsedBorders {
    pub(super) fn resolve(
        builder: &mut Builder<'_>,
        grid: &mut Grid,
        style: &Style,
    ) -> Result<Self> {
        let mut edges = Self {
            rtl: style.font.options.rtl,
            ..Self::default()
        };
        if grid.cells.is_empty() {
            return Ok(edges);
        }
        let tracks = Tracks::new(grid, &mut builder.budget)?;
        let all_rows = 0..tracks.rows;
        let all_columns = 0..tracks.columns;
        edges.add(
            all_rows.clone(),
            all_columns.clone(),
            borders(style, Origin::Table, edges.rtl)?,
            &tracks,
            &mut builder.budget,
        )?;
        let mut start = 0;
        while start < grid.columns.len() {
            let Some(group) = grid.columns[start].edges.and_then(|column| column.group) else {
                start += 1;
                continue;
            };
            let end = start
                + grid.columns[start..]
                    .iter()
                    .take_while(|column| {
                        column.edges.and_then(|column| column.group) == Some(group)
                    })
                    .count();
            let style = builder.style(group)?;
            edges.add(
                all_rows.clone(),
                start..end,
                borders(&style, Origin::ColumnGroup, edges.rtl)?,
                &tracks,
                &mut builder.budget,
            )?;
            start = end;
        }
        for (index, column) in grid.columns.iter().enumerate() {
            if let Some(source) = column.edges
                && source.group != Some(source.id)
            {
                let style = builder.style(source.id)?;
                edges.add(
                    all_rows.clone(),
                    index..index + 1,
                    borders(&style, Origin::Column, edges.rtl)?,
                    &tracks,
                    &mut builder.budget,
                )?;
            }
        }
        for group in &grid.groups {
            if let Some(id) = group.id
                && !group.rows.is_empty()
            {
                let style = builder.style(id)?;
                edges.add(
                    group.rows.clone(),
                    all_columns.clone(),
                    borders(&style, Origin::RowGroup, edges.rtl)?,
                    &tracks,
                    &mut builder.budget,
                )?;
            }
        }
        for (index, row) in grid.rows.iter().enumerate() {
            let style = builder.style(row.id)?;
            edges.add(
                index..index + 1,
                all_columns.clone(),
                borders(&style, Origin::Row, edges.rtl)?,
                &tracks,
                &mut builder.budget,
            )?;
        }
        for cell in &grid.cells {
            let style = builder.style(cell.id)?;
            edges.add(
                cell.row..cell.row + cell.rows,
                cell.column..cell.column + cell.columns,
                borders(&style, Origin::Cell, edges.rtl)?,
                &tracks,
                &mut builder.budget,
            )?;
        }
        edges.outer = edges.half_widths(all_rows, all_columns, &mut builder.budget)?;
        for cell in &mut grid.cells {
            let style = builder.style(cell.id)?;
            cell.borders = edges.half_widths(
                cell.row..cell.row + cell.rows,
                cell.column..cell.column + cell.columns,
                &mut builder.budget,
            )?;
            let [_, right, _, left] = combine_edges(style.padding(None), cell.borders);
            cell.horizontal_edges = left + right;
        }
        Ok(edges)
    }

    fn add(
        &mut self,
        rows: std::ops::Range<usize>,
        columns: std::ops::Range<usize>,
        borders: [Border; 4],
        tracks: &Tracks,
        budget: &mut Budget,
    ) -> Result<()> {
        let [top, right, bottom, left] = borders;
        let (start, end) = if self.rtl {
            (right, left)
        } else {
            (left, right)
        };
        let column_start = columns.start;
        let column_end = columns.end;
        for (horizontal, line, span, border) in [
            (true, rows.start, columns.clone(), top),
            (true, rows.end, columns, bottom),
            (false, column_start, rows.clone(), start),
            (false, column_end, rows, end),
        ] {
            if border.width == 0. && border.kind != BorderKind::Hidden {
                continue;
            }
            budget.work(span.len())?;
            for track in span {
                if tracks.under_span(horizontal, line, track) {
                    continue;
                }
                let full = self.horizontal.len() + self.vertical.len() >= MAX_EDGES;
                let edges = if horizontal {
                    &mut self.horizontal
                } else {
                    &mut self.vertical
                };
                match edges.entry((line, track)) {
                    std::collections::btree_map::Entry::Occupied(mut old) => {
                        if border.compare(*old.get()).is_gt() {
                            old.insert(border);
                        }
                    }
                    std::collections::btree_map::Entry::Vacant(slot) => {
                        if full {
                            return Err("collapsed table edge budget exceeded".into());
                        }
                        slot.insert(border);
                    }
                }
            }
        }
        Ok(())
    }

    fn half_widths(
        &self,
        rows: std::ops::Range<usize>,
        columns: std::ops::Range<usize>,
        budget: &mut Budget,
    ) -> Result<[f64; 4]> {
        budget.work(2 * (rows.len() + columns.len()))?;
        let max = |edges: &Edges, line: usize, span: std::ops::Range<usize>| {
            edges
                .range((line, span.start)..(line, span.end))
                .map(|(_, edge)| edge.width * 0.5)
                .fold(0., f64::max)
        };
        let top = max(&self.horizontal, rows.start, columns.clone());
        let bottom = max(&self.horizontal, rows.end, columns.clone());
        let start = max(&self.vertical, columns.start, rows.clone());
        let end = max(&self.vertical, columns.end, rows);
        let (left, right) = if self.rtl { (end, start) } else { (start, end) };
        Ok([top, right, bottom, left])
    }

    pub(super) fn runs(&self, x: &[f64], y: &[f64], budget: &mut Budget) -> Result<Vec<BorderRun>> {
        let mut runs = Vec::new();
        for (horizontal, edges, across, along) in [
            (true, &self.horizontal, x, y),
            (false, &self.vertical, y, x),
        ] {
            let mut ordered = edges.iter().peekable();
            while let Some((&(line, start), &border)) = ordered.next() {
                budget.work(1)?;
                if !border.paints() {
                    continue;
                }
                let mut end = start + 1;
                while ordered
                    .peek()
                    .is_some_and(|&(&(next_line, next_track), &next)| {
                        next_line == line
                            && next_track == end
                            && next == border
                            && self.crossing(horizontal, line, end).is_none()
                    })
                {
                    budget.work(1)?;
                    ordered.next();
                    end += 1;
                }
                let join = |point: usize, neighbor: Option<usize>| {
                    let Some(other) = self.crossing(horizontal, line, point) else {
                        return 0.;
                    };
                    let order = border.compare(other);
                    if order.is_lt() || (order.is_eq() && horizontal) {
                        -other.width * 0.5
                    } else if neighbor
                        .and_then(|track| edges.get(&(line, track)))
                        .is_some_and(|b| b.paints())
                    {
                        0.
                    } else {
                        other.width * 0.5
                    }
                };
                let start_pos = across[start]
                    + if horizontal && self.rtl {
                        join(start, start.checked_sub(1))
                    } else {
                        -join(start, start.checked_sub(1))
                    };
                let end_pos = across[end]
                    + if horizontal && self.rtl {
                        -join(end, Some(end))
                    } else {
                        join(end, Some(end))
                    };
                let center = along[line] - border.width * 0.5;
                let length = if horizontal && self.rtl {
                    start_pos - end_pos
                } else {
                    end_pos - start_pos
                };
                if length <= 0. {
                    continue;
                }
                let rect = if horizontal {
                    Rect {
                        x: start_pos.min(end_pos),
                        y: center,
                        width: length,
                        height: border.width,
                    }
                } else {
                    Rect {
                        x: center,
                        y: start_pos,
                        width: border.width,
                        height: length,
                    }
                };
                budget.rect()?;
                runs.push(BorderRun {
                    rect,
                    horizontal,
                    color: border.color,
                    kind: border.kind,
                });
            }
        }
        Ok(runs)
    }

    fn crossing(&self, horizontal: bool, line: usize, point: usize) -> Option<Border> {
        let edges = if horizontal {
            &self.vertical
        } else {
            &self.horizontal
        };
        [line.checked_sub(1), Some(line)]
            .into_iter()
            .flatten()
            .filter_map(|track| edges.get(&(point, track)).copied())
            .filter(|border| border.paints())
            .max_by(|a, b| a.compare(*b))
    }
}
