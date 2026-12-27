//! Bounded HTML table grid backed by the normal cell formatter.
use super::*;

mod collapse;
pub(crate) use collapse::{BorderKind, BorderRun};
use collapse::{CollapsedBorders, ColumnEdges};

const MAX_COLUMNS: usize = 256;
const MAX_ROWS: usize = 2048;
const MAX_CELLS: usize = 8192;

#[derive(Clone, Copy)]
enum Width {
    Length(f64),
    Percent(f64),
}

impl Width {
    fn from_style(style: &Style) -> Option<Self> {
        style
            .get("width")
            .strip_suffix('%')
            .and_then(|n| n.parse::<f64>().ok())
            .map(|value| Self::Percent(value / 100.))
            .or_else(|| style.length("width", None).map(Self::Length))
    }

    fn resolve(self, available: f64) -> f64 {
        match self {
            Self::Length(value) => value,
            Self::Percent(part) => part * available,
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Column {
    hint: Option<Width>,
    edges: Option<ColumnEdges>,
    min: f64,
    max: f64,
}

struct Row {
    id: NodeId,
}

struct Group {
    id: Option<NodeId>,
    rows: std::ops::Range<usize>,
}

struct Cell {
    id: NodeId,
    row: usize,
    column: usize,
    rows: usize,
    columns: usize,
    hint: Option<Width>,
    horizontal_edges: f64,
    borders: [f64; 4],
    border_box: bool,
}

pub(super) struct Grid {
    groups: Vec<Group>,
    rows: Vec<Row>,
    cells: Vec<Cell>,
    columns: Vec<Column>,
    captions: Vec<NodeId>,
    spacing: [f64; 2],
    caption_min: f64,
    fixed: bool,
    collapsed: Option<Box<CollapsedBorders>>,
}

impl Grid {
    pub(super) fn collapsed_widths(&self) -> Option<[f64; 4]> {
        self.collapsed.as_ref().map(|edges| edges.outer)
    }

    fn spacing_width(&self) -> f64 {
        if self.columns.is_empty() {
            0.
        } else {
            self.spacing[0] * (self.columns.len() + 1) as f64
        }
    }

    pub(super) fn minimum(&self) -> f64 {
        (self.columns.iter().map(|c| c.min).sum::<f64>() + self.spacing_width())
            .max(self.caption_min)
    }

    pub(super) fn maximum(&self) -> f64 {
        (self.columns.iter().map(|c| c.max).sum::<f64>() + self.spacing_width())
            .max(self.caption_min)
    }

    pub(super) fn occupied_width(&self, columns: &[f64]) -> f64 {
        columns.iter().sum::<f64>() + self.spacing_width()
    }

    pub(super) fn column_widths(&self, width: f64) -> Result<Vec<f64>> {
        let available = (width - self.spacing_width()).max(0.);
        let widths = if self.fixed {
            self.fixed_widths(available)
        } else {
            self.automatic_widths(available)
        };
        widths.into_iter().map(coordinate).collect()
    }

    fn fixed_widths(&self, available: f64) -> Vec<f64> {
        let mut widths: Vec<_> = self
            .columns
            .iter()
            .map(|c| c.hint.map(|hint| hint.resolve(available)))
            .collect();
        for cell in self.cells.iter().take_while(|c| c.row == 0) {
            let Some(hint) = cell.hint else {
                continue;
            };
            let selected = &mut widths[cell.column..cell.column + cell.columns];
            let assigned = selected.iter().flatten().sum::<f64>();
            let vacant = selected.iter().filter(|c| c.is_none()).count();
            if vacant != 0 {
                let outer = hint.resolve(available)
                    + if cell.border_box {
                        0.
                    } else {
                        cell.horizontal_edges
                    };
                let grid_width = outer - self.spacing[0] * (cell.columns - 1) as f64;
                let share = (grid_width - assigned).max(0.) / vacant as f64;
                for w in selected {
                    w.get_or_insert(share);
                }
            }
        }
        let remaining = (available - widths.iter().flatten().sum::<f64>()).max(0.);
        let vacant = widths.iter().filter(|c| c.is_none()).count();
        if vacant == 0 {
            let extra = remaining / widths.len().max(1) as f64;
            widths
                .into_iter()
                .map(|w| w.unwrap_or_default() + extra)
                .collect()
        } else {
            let share = remaining / vacant as f64;
            widths.into_iter().map(|w| w.unwrap_or(share)).collect()
        }
    }

    fn automatic_widths(&self, available: f64) -> Vec<f64> {
        let mut widths: Vec<_> = self.columns.iter().map(|c| c.min).collect();
        let percent: Vec<_> = widths
            .iter()
            .zip(&self.columns)
            .map(|(&w, c)| match c.hint {
                Some(Width::Percent(p)) => (available * p - w).max(0.),
                _ => 0.,
            })
            .collect();
        expand_toward(&mut widths, &percent, available);
        let preferred: Vec<_> = widths
            .iter()
            .zip(&self.columns)
            .map(|(&w, c)| (c.max - w).max(0.))
            .collect();
        expand_toward(&mut widths, &preferred, available);
        let extra = (available - widths.iter().sum::<f64>()).max(0.);
        let automatic = self.columns.iter().any(|c| c.hint.is_none());
        let weight = |i: usize| {
            if !automatic || self.columns[i].hint.is_none() {
                self.columns[i].max.max(1.)
            } else {
                0.
            }
        };
        let sum = (0..widths.len()).map(weight).sum::<f64>().max(1.);
        for (i, width) in widths.iter_mut().enumerate() {
            *width += extra * weight(i) / sum;
        }
        widths
    }
}

fn expand_toward(widths: &mut [f64], growth: &[f64], available: f64) {
    let desired = growth.iter().sum::<f64>();
    if desired > 0. {
        let factor = ((available - widths.iter().sum::<f64>()).max(0.) / desired).min(1.);
        for (width, increase) in widths.iter_mut().zip(growth) {
            *width += increase * factor;
        }
    }
}

fn span(doc: &Document, id: NodeId, attr: &str, max: usize) -> usize {
    let value = doc.attr_ns(id, "", attr).ok().flatten().unwrap_or("");
    let value = value.trim_start_matches([' ', '\t', '\n', '\r', '\x0c']);
    let value = value.strip_prefix('+').unwrap_or(value);
    let mut digits = value.bytes().take_while(u8::is_ascii_digit);
    match digits.next() {
        Some(digit) => digits.fold(usize::from(digit - b'0'), |n, digit| {
            (n * 10 + usize::from(digit - b'0')).min(max)
        }),
        None => 1,
    }
}

fn add_span_minimum(columns: &mut [Column], min: f64, max: f64) {
    let min_extra =
        (min - columns.iter().map(|c| c.min).sum::<f64>()).max(0.) / columns.len() as f64;
    for c in columns.iter_mut() {
        c.min += min_extra;
        c.max = c.max.max(c.min);
    }
    let max_extra =
        (max - columns.iter().map(|c| c.max).sum::<f64>()).max(0.) / columns.len() as f64;
    for c in columns {
        c.max += max_extra;
    }
}

type RowGroup = (u8, Option<NodeId>, Vec<NodeId>);

impl Builder<'_> {
    fn table_children(&mut self, id: NodeId) -> Result<Vec<(NodeId, Style)>> {
        let mut children = Vec::new();
        for child in self.flat.children(self.doc, id)?.to_vec() {
            self.budget.work(1)?;
            let node = self.doc.node(child)?;
            match &node.kind {
                Kind::Element(_) => {
                    let style = self.style(child)?;
                    if style.get("display") != "none" {
                        if style.get("visibility") == "collapse" {
                            return Err(unsupported("collapsed table tracks"));
                        }
                        children.push((child, style));
                    }
                }
                Kind::Text(s) if !s.bytes().all(|c| c.is_ascii_whitespace()) => {
                    return Err(unsupported("anonymous table boxes"));
                }
                _ => {}
            }
        }
        Ok(children)
    }

    fn column_hints(&mut self, id: NodeId, style: &Style, columns: &mut Vec<Column>) -> Result<()> {
        let hint = Width::from_style(style);
        let group = (style.get("display") == "table-column-group").then_some(id);
        let children = if group.is_some() {
            self.table_children(id)?
        } else {
            Vec::new()
        };
        let items = if children.is_empty() {
            vec![(id, hint)]
        } else {
            children
                .into_iter()
                .map(|(child, style)| (child, Width::from_style(&style).or(hint)))
                .collect()
        };
        for (child, hint) in items {
            let count = span(self.doc, child, "span", 1000).max(1);
            if columns.len() + count > MAX_COLUMNS {
                return Err("table column budget exceeded".into());
            }
            self.budget.work(count)?;
            columns.resize(
                columns.len() + count,
                Column {
                    hint,
                    edges: Some(ColumnEdges { id: child, group }),
                    ..Column::default()
                },
            );
        }
        Ok(())
    }

    fn grid_group(&mut self, grid: &mut Grid, id: Option<NodeId>, rows: Vec<NodeId>) -> Result<()> {
        if grid.rows.len() + rows.len() > MAX_ROWS {
            return Err("table row budget exceeded".into());
        }
        let start = grid.rows.len();
        let end = start + rows.len();
        let mut occupied = Vec::<usize>::new();
        for row in rows {
            let number = grid.rows.len();
            grid.rows.push(Row { id: row });
            let mut column = 0usize;
            for (id, style) in self.table_children(row)? {
                if style.get("display") != "table-cell" {
                    return Err(unsupported("anonymous table cells"));
                }
                if grid.cells.len() >= MAX_CELLS {
                    return Err("table cell budget exceeded".into());
                }
                let columns = span(self.doc, id, "colspan", 1000).max(1);
                let requested = span(self.doc, id, "rowspan", 65534);
                let rows = if requested == 0 {
                    end - number
                } else {
                    requested.min(end - number)
                };
                loop {
                    if column + columns > MAX_COLUMNS {
                        return Err("table column budget exceeded".into());
                    }
                    self.budget.work(columns)?;
                    occupied.resize(occupied.len().max(column + columns), 0);
                    if let Some(used) = occupied[column..column + columns]
                        .iter()
                        .position(|&until| until > number)
                    {
                        column += used + 1;
                    } else {
                        break;
                    }
                }
                occupied[column..column + columns].fill(number + rows);
                let borders = style.border_widths();
                let [_, right, _, left] = combine_edges(style.padding(None), borders);
                grid.cells.push(Cell {
                    id,
                    row: number,
                    column,
                    rows,
                    columns,
                    hint: Width::from_style(&style),
                    horizontal_edges: left + right,
                    borders,
                    border_box: style.get("box-sizing") == "border-box",
                });
                column += columns;
            }
        }
        grid.columns
            .resize(grid.columns.len().max(occupied.len()), Column::default());
        grid.groups.push(Group {
            id,
            rows: start..end,
        });
        Ok(())
    }

    pub(super) fn measure_table(&mut self, id: NodeId, style: &Style, fixed: bool) -> Result<Grid> {
        let collapsed = style.get("border-collapse") == "collapse";
        let mut parts = style
            .get("border-spacing")
            .split_ascii_whitespace()
            .map(|v| length(v, None).unwrap_or(0.));
        let x = parts.next().unwrap_or(0.);
        let y = parts.next().unwrap_or(x);
        let mut grid = Grid {
            groups: Vec::new(),
            rows: Vec::new(),
            cells: Vec::new(),
            columns: Vec::new(),
            captions: Vec::new(),
            spacing: if collapsed { [0.; 2] } else { [x, y] },
            caption_min: 0.,
            fixed,
            collapsed: None,
        };
        let mut groups = Vec::<RowGroup>::new();
        let mut saw_header = false;
        let mut saw_footer = false;
        for (child, style) in self.table_children(id)? {
            match style.get("display") {
                "table-caption" => {
                    grid.caption_min = grid.caption_min.max(self.intrinsic_outer(child, &style)?.0);
                    grid.captions.push(child);
                }
                "table-column" | "table-column-group" => {
                    self.column_hints(child, &style, &mut grid.columns)?
                }
                "table-row" => match groups.last_mut() {
                    Some((_, None, rows)) => rows.push(child),
                    _ => groups.push((1, None, vec![child])),
                },
                "table-row-group" | "table-header-group" | "table-footer-group" => {
                    let order = match style.get("display") {
                        "table-header-group" if !saw_header => {
                            saw_header = true;
                            0
                        }
                        "table-footer-group" if !saw_footer => {
                            saw_footer = true;
                            2
                        }
                        _ => 1,
                    };
                    let mut rows = Vec::new();
                    for (row, style) in self.table_children(child)? {
                        if style.get("display") != "table-row" {
                            return Err(unsupported("anonymous table rows"));
                        }
                        rows.push(row);
                    }
                    groups.push((order, Some(child), rows));
                }
                _ => return Err(unsupported("anonymous table boxes")),
            }
        }
        groups.sort_by_key(|group| group.0);
        for (_, id, rows) in groups {
            self.grid_group(&mut grid, id, rows)?;
        }
        if collapsed {
            grid.collapsed = Some(Box::new(CollapsedBorders::resolve(self, &mut grid, style)?));
        }
        if !fixed {
            self.measure_table_columns(&mut grid)?;
        }
        Ok(grid)
    }

    fn measure_table_columns(&mut self, grid: &mut Grid) -> Result<()> {
        for column in &mut grid.columns {
            if let Some(Width::Length(width)) = column.hint {
                column.min = width;
                column.max = width;
            }
        }
        let mut spans = Vec::new();
        for cell in &grid.cells {
            let style = self.style(cell.id)?;
            let (minimum, maximum) = self.intrinsic_content(cell.id, &style)?;
            let hinted = match cell.hint {
                Some(Width::Length(width)) if !cell.border_box => width + cell.horizontal_edges,
                Some(Width::Length(width)) => width,
                _ => 0.,
            };
            let minimum = (minimum + cell.horizontal_edges).max(hinted);
            let maximum = (maximum + cell.horizontal_edges).max(minimum);
            if cell.columns == 1 {
                let column = &mut grid.columns[cell.column];
                column.min = column.min.max(minimum);
                column.max = column.max.max(maximum);
                if column.hint.is_none() {
                    column.hint = cell.hint;
                }
            } else {
                spans.push((cell, minimum, maximum));
            }
        }
        spans.sort_by_key(|(cell, _, _)| cell.columns);
        for (cell, min, max) in spans {
            self.budget.work(cell.columns)?;
            let gap = grid.spacing[0] * (cell.columns - 1) as f64;
            add_span_minimum(
                &mut grid.columns[cell.column..cell.column + cell.columns],
                min - gap,
                max - gap,
            );
        }
        Ok(())
    }

    fn structural_table_box(
        &mut self,
        id: NodeId,
        rect: Rect,
        children: Vec<Tree>,
    ) -> Result<Tree> {
        self.budget.rect()?;
        Ok(Tree {
            id,
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
            border_override: None,
            content: Rect {
                x: 0.,
                y: 0.,
                ..rect
            },
            padding: [0.; 4],
            border_widths: [0.; 4],
            before: Margin::default(),
            position_before: Margin::default(),
            after: Margin::default(),
            through: false,
            visible: self.style(id)?.get("visibility") == "visible",
            children,
            fragments: Vec::new(),
            text: Vec::new(),
            baseline: None,
            first_baseline: None,
            image: None,
            vector: None,
            widget: None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn layout_table(
        &mut self,
        style: &Style,
        tree: &mut Tree,
        grid: Grid,
        columns: &[f64],
        explicit_height: Option<f64>,
        vertical_inset: f64,
        min_height: f64,
    ) -> Result<()> {
        let rtl = style.font.options.rtl;
        let [sx, sy] = grid.spacing;
        let mut offsets = Vec::with_capacity(columns.len() + 1);
        offsets.push(sx);
        for width in columns {
            offsets.push(offsets.last().unwrap() + width + sx);
        }

        let mut heights = vec![0.; grid.rows.len()];
        let mut baselines: Vec<f64> = vec![0.; grid.rows.len()];
        let mut descents: Vec<f64> = vec![0.; grid.rows.len()];
        for (i, row) in grid.rows.iter().enumerate() {
            heights[i] = coordinate(
                self.style(row.id)?
                    .length("height", explicit_height)
                    .unwrap_or(0.),
            )?;
        }
        let mut rendered = Vec::with_capacity(grid.cells.len());
        for cell in &grid.cells {
            let style = self.style(cell.id)?;
            let width = offsets[cell.column + cell.columns] - offsets[cell.column] - sx;
            let edges = combine_edges(style.padding(Some(width)), cell.borders);
            let [top, right, bottom, left] = edges;
            let mut box_tree = self.sized_block(
                cell.id,
                width,
                None,
                false,
                false,
                Sizing {
                    width: Some((width - left - right).max(0.)),
                    content_height: true,
                    table_part: true,
                    collapsed_cell_borders: grid.collapsed.as_ref().map(|_| &cell.borders),
                    ..Sizing::default()
                },
            )?;
            let minimum =
                style
                    .length("height", explicit_height)
                    .map_or(box_tree.height, |height| {
                        box_tree
                            .height
                            .max(height + if cell.border_box { 0. } else { top + bottom })
                    });
            coordinate(minimum)?;
            let baseline = box_tree
                .first_baseline
                .unwrap_or(top + box_tree.content.height);
            let alignment = match style.get("vertical-align") {
                "top" => "top",
                "middle" => "middle",
                "bottom" => "bottom",
                _ => "baseline",
            };
            if cell.rows == 1 {
                heights[cell.row] = heights[cell.row].max(minimum);
                if alignment == "baseline" {
                    baselines[cell.row] = baselines[cell.row].max(baseline);
                    descents[cell.row] = descents[cell.row].max(box_tree.height - baseline);
                }
            }
            box_tree.x = if rtl {
                tree.content.width - offsets[cell.column] - width
            } else {
                offsets[cell.column]
            };
            rendered.push((box_tree, minimum, baseline, alignment));
        }
        for (i, height) in heights.iter_mut().enumerate() {
            *height = height.max(baselines[i] + descents[i]);
        }
        for (cell, (_, minimum, _, _)) in grid.cells.iter().zip(&rendered) {
            if cell.rows > 1 {
                self.budget.work(cell.rows)?;
                let selected = &mut heights[cell.row..cell.row + cell.rows];
                let used = selected.iter().sum::<f64>() + sy * (cell.rows - 1) as f64;
                let extra = (minimum - used).max(0.) / cell.rows as f64;
                for h in selected {
                    *h += extra;
                }
            }
        }
        let row_spacing = if heights.is_empty() {
            0.
        } else {
            sy * (heights.len() + 1) as f64
        };
        let natural = heights.iter().sum::<f64>() + row_spacing;
        let grid_height = coordinate(explicit_height.unwrap_or(min_height).max(natural))?;
        let extra = (grid_height - natural) / heights.len().max(1) as f64;
        let mut row_offsets = Vec::with_capacity(heights.len() + 1);
        row_offsets.push(sy);
        for height in &mut heights {
            *height += extra;
            row_offsets.push(row_offsets.last().unwrap() + *height + sy);
        }
        let mut cells_by_row: Vec<Vec<Tree>> = (0..grid.rows.len()).map(|_| Vec::new()).collect();
        for (cell, (mut box_tree, _, baseline, alignment)) in grid.cells.iter().zip(rendered) {
            let height = row_offsets[cell.row + cell.rows] - row_offsets[cell.row] - sy;
            let [top, _, bottom, _] = combine_edges(box_tree.padding, box_tree.border_widths);
            let spare = (height - box_tree.height).max(0.);
            let offset = match alignment {
                "bottom" => spare,
                "middle" => spare / 2.,
                "baseline" => (baselines[cell.row] - baseline).max(0.).min(spare),
                _ => 0.,
            };
            for child in &mut box_tree.children {
                child.y += offset;
            }
            for fragment in &mut box_tree.fragments {
                fragment.rect.y += offset;
            }
            for text in &mut box_tree.text {
                text.baseline += offset;
            }
            box_tree.height = height;
            box_tree.content.height = (height - top - bottom).max(0.);
            cells_by_row[cell.row].push(box_tree);
        }

        let mut before = 0.;
        let mut after = 0.;
        let mut captions = Vec::new();
        for id in grid.captions {
            let style = self.style(id)?;
            let top = style.get("caption-side") != "bottom";
            let total = if top { &mut before } else { &mut after };
            let mut caption = self.sized_block(
                id,
                tree.width,
                None,
                false,
                rtl,
                Sizing {
                    table_part: true,
                    ..Sizing::default()
                },
            )?;
            *total += caption.before.value();
            caption.y += *total;
            *total += caption.height + caption.after.value();
            captions.push((top, caption));
        }
        let grid_border_height = coordinate(grid_height + vertical_inset)?;
        tree.border_override = Some(Rect {
            x: 0.,
            y: before,
            width: tree.width,
            height: grid_border_height,
        });
        tree.content.y += before;
        tree.content.height = grid_height;
        for (top, mut caption) in captions {
            if !top {
                caption.y += before + grid_border_height;
            }
            self.budget.rect()?;
            tree.fragments.push(Fragment {
                id: tree.id,
                rect: Rect {
                    x: caption.x,
                    y: caption.y,
                    width: caption.width,
                    height: caption.height,
                },
                visible: false,
                kind: FragmentKind::GeometryOnly,
            });
            tree.children.push(caption);
        }
        if let Some(collapsed) = &grid.collapsed {
            for x in &mut offsets {
                *x = tree.content.x + if rtl { tree.content.width - *x } else { *x };
            }
            let y: Vec<_> = row_offsets.iter().map(|y| tree.content.y + y).collect();
            let runs = collapsed.runs(&offsets, &y, &mut self.budget)?;
            if !runs.is_empty() {
                self.collapsed_borders.insert(tree.id, runs);
            }
        }
        for group in grid.groups {
            if group.rows.is_empty() {
                continue;
            }
            let origin = row_offsets[group.rows.start];
            let group_height = row_offsets[group.rows.end] - origin - sy;
            let left = tree.content.x + if columns.is_empty() { 0. } else { sx };
            let width = columns.iter().sum::<f64>() + sx * columns.len().saturating_sub(1) as f64;
            let mut rows = Vec::new();
            for i in group.rows {
                let mut children = std::mem::take(&mut cells_by_row[i]);
                for cell in &mut children {
                    cell.x -= if columns.is_empty() { 0. } else { sx };
                }
                let row = self.structural_table_box(
                    grid.rows[i].id,
                    Rect {
                        x: if group.id.is_some() { 0. } else { left },
                        y: if group.id.is_some() {
                            row_offsets[i] - origin
                        } else {
                            tree.content.y + row_offsets[i]
                        },
                        width,
                        height: heights[i],
                    },
                    children,
                )?;
                rows.push(row);
            }
            if let Some(id) = group.id {
                tree.children.push(self.structural_table_box(
                    id,
                    Rect {
                        x: left,
                        y: tree.content.y + origin,
                        width,
                        height: group_height,
                    },
                    rows,
                )?);
            } else {
                tree.children.extend(rows);
            }
        }
        tree.height = coordinate((before + grid_border_height + after).max(0.))?;
        tree.first_baseline = heights.first().map(|height| {
            tree.content.y
                + sy
                + if baselines[0] > 0. {
                    baselines[0]
                } else {
                    *height
                }
        });
        tree.baseline = tree.first_baseline;
        Ok(())
    }
}
