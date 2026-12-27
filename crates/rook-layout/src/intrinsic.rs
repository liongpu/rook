//! Native intrinsic inline sizes. A percentage can have a different basis for
//! a size contribution and for the element's final used size.
use super::*;
impl Builder<'_> {
    pub(super) fn intrinsic_content(&mut self, id: NodeId, style: &Style) -> Result<(f64, f64)> {
        if let Some(sizes) = self.intrinsic_cache.get(&id) {
            return Ok(*sizes);
        }
        self.budget.work(1)?;
        if self.is_replaced(id) {
            let (w, _) = self.replaced_size(id, style, None, None, Sizing::default())?;
            return Ok((w, w));
        }
        if matches!(style.get("display"), "table" | "inline-table") {
            let grid = self.measure_table(id, style, false)?;
            let sizes = (grid.minimum(), grid.maximum());
            self.intrinsic_cache.insert(id, sizes);
            return Ok(sizes);
        }
        if matches!(style.get("display"), "flex" | "inline-flex") {
            let sizes = self.flex_intrinsic(id, style)?;
            self.intrinsic_cache.insert(id, sizes);
            return Ok(sizes);
        }
        if matches!(style.get("display"), "grid" | "inline-grid") {
            let sizes = self.grid_intrinsic(id, style)?;
            self.intrinsic_cache.insert(id, sizes);
            return Ok(sizes);
        }
        let mut content = inline::Content::default();
        if style.get("list-style-position") == "inside"
            && let Some(marker) = self.list_marker(id, style)?
        {
            let advance = marker.advance(&mut self.budget, style)?;
            content.intrinsic_atom(id, style.clone(), advance, advance);
        }
        let mut sizes = (0_f64, 0_f64);
        for &child in self.children_for_traversal(id)?.iter() {
            self.intrinsic_flow(child, style, style, &mut content, &mut sizes)?;
        }
        self.intrinsic_flush(&mut content, style, &mut sizes)?;
        self.intrinsic_cache.insert(id, sizes);
        Ok(sizes)
    }
    pub(super) fn intrinsic_outer(&mut self, id: NodeId, style: &Style) -> Result<(f64, f64)> {
        self.budget.work(1)?;
        let collapsed = if matches!(style.get("display"), "table" | "inline-table")
            && style.get("border-collapse") == "collapse"
        {
            Some(self.collapsed_table_intrinsic(id, style)?)
        } else {
            None
        };
        let intrinsic_padding = || combine_edges(style.padding(Some(0.)), style.border_widths());
        let [_, right, _, left] = collapsed
            .map(|(widths, _)| widths)
            .unwrap_or_else(intrinsic_padding);
        let padding = left + right;
        let margins = ["margin-left", "margin-right"]
            .iter()
            .map(|k| style.length(k, Some(0.)).unwrap_or(0.))
            .sum::<f64>();
        let border_box = style.get("box-sizing") == "border-box";
        let inner_width = |width: f64| (width - if border_box { padding } else { 0. }).max(0.);
        let definite = style.length("width", None);
        let (mut min, max) = if let Some(width) = definite {
            let size = inner_width(width);
            (size, size)
        } else {
            match collapsed {
                Some((_, sizes)) => sizes,
                None => self.intrinsic_content(id, style)?,
            }
        };
        let lo = style
            .length("min-width", Some(0.))
            .map(inner_width)
            .unwrap_or(0.);
        let max_width = style.length("max-width", None);
        let hi = max_width.map(inner_width).unwrap_or(f64::INFINITY);
        // Cyclic percentages contribute their length term to min-content
        // sizing of compressible replaced boxes. The max-content calculation
        // above uses the intrinsic fallback. Controls retain the interoperable
        // handling of cyclic max-width discussed in CSSWG #6348.
        let mut transferred_min = 0.;
        if self.is_replaced(id)
            && (style.get("width").contains('%') || style.get("max-width").contains('%'))
            && (!self.doc.is_html(id, "input")
                || !matches!(
                    self.doc.input_type(id).as_str(),
                    "button" | "submit" | "reset" | "color" | "file"
                ))
        {
            let cyclic_width = definite
                .is_none()
                .then(|| style.length("width", Some(0.)))
                .flatten();
            let cyclic_max = (max_width.is_none() && !widgets::is_control(self.doc, id))
                .then(|| style.length("max-width", Some(0.)))
                .flatten();
            if let Some(width) = cyclic_width {
                min = inner_width(width);
            }
            if let Some(limit) = cyclic_max {
                min = min.min(inner_width(limit));
            }
            if (cyclic_width.is_some() || cyclic_max.is_some())
                && let Some(height) = style.length("min-height", Some(0.))
                && let Some(ratio) = self.replaced_aspect_ratio(id)
            {
                let [top, _, bottom, _] = intrinsic_padding();
                transferred_min =
                    (height - if border_box { top + bottom } else { 0. }).max(0.) * ratio;
            }
        }
        let min = min.min(hi).max(lo).max(transferred_min);
        let max = max.min(hi).max(min);
        Ok((
            coordinate(min + padding + margins)?,
            coordinate(max + padding + margins)?,
        ))
    }

    fn collapsed_table_intrinsic(
        &mut self,
        id: NodeId,
        style: &Style,
    ) -> Result<([f64; 4], (f64, f64))> {
        let grid = self.measure_table(id, style, false)?;
        Ok((
            grid.collapsed_widths().unwrap_or_default(),
            (grid.minimum(), grid.maximum()),
        ))
    }

    fn intrinsic_flush(
        &mut self,
        content: &mut inline::Content,
        style: &Style,
        sizes: &mut (f64, f64),
    ) -> Result<()> {
        let segment = content.take_segment(&mut self.budget)?;
        let widths = inline::intrinsic(segment, style, &mut self.budget)?;
        sizes.0 = sizes.0.max(widths.0);
        sizes.1 = sizes.1.max(widths.1);
        Ok(())
    }
    fn intrinsic_flow(
        &mut self,
        id: NodeId,
        parent: &Style,
        container: &Style,
        content: &mut inline::Content,
        sizes: &mut (f64, f64),
    ) -> Result<()> {
        self.budget.work(1)?;
        let kind = self.flat.kind(self.doc, id)?;
        match kind {
            Kind::Text(text) => content.push(text, id, parent.clone()),
            Kind::Element(tag) => {
                let line_break = tag == "br";
                let style = self.style(id)?;
                match style.get("display") {
                    "none" => {}
                    "contents" if !self.is_replaced(id) => {
                        for &child in self.children_for_traversal(id)?.iter() {
                            self.intrinsic_flow(child, &style, container, content, sizes)?;
                        }
                    }
                    "contents" => {}
                    _ if style.out_of_flow() => {}
                    "inline" if line_break => content.newline(id, style),
                    "inline" if self.is_replaced(id) => {
                        let (min, max) = self.intrinsic_outer(id, &style)?;
                        content.intrinsic_atom(id, style, min, max);
                    }
                    "inline" => {
                        content.open(id, style.clone(), None, &mut self.budget)?;
                        for &child in self.children_for_traversal(id)?.iter() {
                            self.intrinsic_flow(child, &style, container, content, sizes)?;
                        }
                        content.close(id, &mut self.budget)?;
                    }
                    "inline-block" | "inline-flex" | "inline-grid" | "inline-table" => {
                        let (min, max) = self.intrinsic_outer(id, &style)?;
                        content.intrinsic_atom(id, style, min, max);
                    }
                    "block" | "list-item" | "flex" | "grid" | "flow-root" | "table" => {
                        self.intrinsic_flush(content, container, sizes)?;
                        let (min, max) = self.intrinsic_outer(id, &style)?;
                        sizes.0 = sizes.0.max(min);
                        sizes.1 = sizes.1.max(max);
                    }
                    other => return Err(unsupported(other)),
                }
            }
            _ => {}
        }
        Ok(())
    }
}
