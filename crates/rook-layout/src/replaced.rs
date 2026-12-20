//! Replaced raster box dimensions from native decoded resources and CSS hints.
use super::*;
impl Builder<'_> {
    pub(super) fn is_replaced(&self, id: NodeId) -> bool {
        self.doc.is_html(id, "img")
            || self.doc.is_html(id, "iframe")
            || vector::is_root(self.doc, id)
            || widgets::is_control(self.doc, id)
    }
    fn raster_natural_size(&self, id: NodeId) -> (f64, f64) {
        self.images
            .get(&id)
            .map(|bitmap| (f64::from(bitmap.width), f64::from(bitmap.height)))
            .unwrap_or((16., 16.))
    }

    pub(super) fn replaced_aspect_ratio(&self, id: NodeId) -> Option<f64> {
        let ratio = if self.doc.is_html(id, "img") {
            let (width, height) = self.raster_natural_size(id);
            Some(width / height)
        } else if vector::is_root(self.doc, id) {
            vector::natural(self.doc, id).2
        } else {
            None
        };
        ratio.filter(|ratio| ratio.is_finite() && *ratio > 0.)
    }

    pub(super) fn replaced_size(
        &mut self,
        id: NodeId,
        style: &Style,
        width: Option<f64>,
        height: Option<f64>,
        sizing: Sizing<'_>,
    ) -> Result<(f64, f64)> {
        let (natural, ratio) = if widgets::is_control(self.doc, id) {
            (self.widget_natural(id, style)?, None)
        } else if vector::is_root(self.doc, id) {
            let (iw, ih, ratio) = vector::natural(self.doc, id);
            let nw = iw.unwrap_or_else(|| {
                ih.zip(ratio).map_or_else(
                    || {
                        if ratio.is_some() {
                            width.unwrap_or(300.)
                        } else {
                            300.
                        }
                    },
                    |(h, r)| h * r,
                )
            });
            let nh = ih.unwrap_or_else(|| ratio.map_or(150., |r| nw / r));
            ((nw, nh), ratio)
        } else if self.doc.is_html(id, "iframe") {
            // Parent-document geometry has defaults even before a child navigable exists.
            ((300., 150.), None)
        } else {
            let n = self.raster_natural_size(id);
            (n, Some(n.0 / n.1))
        };
        let p = combine_edges(style.padding(width), style.border_widths());
        let px = p[1] + p[3];
        let py = p[0] + p[2];
        let content = |n: f64, extra: f64| {
            if style.get("box-sizing") == "border-box" {
                (n - extra).max(0.)
            } else {
                n
            }
        };
        let w = sizing
            .width
            .or_else(|| style.length("width", width).map(|v| content(v, px)));
        let h = sizing
            .height
            .or_else(|| style.length("height", height).map(|v| content(v, py)));
        let mut used_w = w.unwrap_or_else(|| h.zip(ratio).map_or(natural.0, |(h, r)| h * r));
        let mut used_h = h.unwrap_or_else(|| w.zip(ratio).map_or(natural.1, |(w, r)| w / r));
        let lo_w = style
            .length("min-width", width)
            .map(|v| content(v, px))
            .unwrap_or(0.);
        let hi_w = style
            .length("max-width", width)
            .map(|v| content(v, px))
            .unwrap_or(f64::INFINITY);
        let lo_h = style
            .length("min-height", height)
            .map(|v| content(v, py))
            .unwrap_or(0.);
        let hi_h = style
            .length("max-height", height)
            .map(|v| content(v, py))
            .unwrap_or(f64::INFINITY);
        if let Some(ratio) = ratio {
            if w.is_none() && h.is_none() {
                let lo = (lo_w / used_w).max(lo_h / used_h);
                let hi = (hi_w / used_w).min(hi_h / used_h);
                if lo <= hi {
                    let scale = 1_f64.min(hi).max(lo);
                    used_w *= scale;
                    used_h *= scale;
                }
            } else if h.is_none() {
                used_w = used_w.min(hi_w).max(lo_w);
                used_h = used_w / ratio;
            } else if w.is_none() {
                used_h = used_h.min(hi_h).max(lo_h);
                used_w = used_h * ratio;
            }
        }
        Ok((used_w.min(hi_w).max(lo_w), used_h.min(hi_h).max(lo_h)))
    }
    pub(super) fn replaced(
        &mut self,
        id: NodeId,
        available: f64,
        containing_height: Option<f64>,
        sizing: Sizing<'_>,
    ) -> Result<Tree> {
        self.budget.work(1)?;
        self.budget.rect()?;
        let style = self.style(id)?;
        if style.out_of_flow() && !sizing.positioned {
            return Err(unsupported("out-of-flow replaced element"));
        }
        let (w, h) = self.replaced_size(id, &style, Some(available), containing_height, sizing)?;
        let padding = style.padding(Some(available));
        let border_widths = style.border_widths();
        let [top, right, bottom, left] = combine_edges(padding, border_widths);
        let margins = ["top", "right", "bottom", "left"].map(|side| {
            style
                .length(&format!("margin-{side}"), Some(available))
                .unwrap_or(0.)
        });
        let mut x = margins[3];
        let width = coordinate(w + right + left)?;
        let height = coordinate(h + top + bottom)?;
        if style.get("display") == "block" && !sizing.item {
            let free = available - width - margins[1] - margins[3];
            let left = style.get("margin-left") == "auto";
            let right = style.get("margin-right") == "auto";
            if free > 0. && left {
                x += if right { free / 2. } else { free };
            }
        }
        let mut tree = Tree {
            id,
            x,
            y: 0.,
            width,
            height,
            border_override: None,
            content: Rect {
                x: left,
                y: top,
                width: w,
                height: h,
            },
            padding,
            border_widths,
            before: Margin::new(margins[0]),
            position_before: Margin::new(margins[0]),
            after: Margin::new(margins[2]),
            through: false,
            visible: style.get("visibility") == "visible",
            children: Vec::new(),
            fragments: Vec::new(),
            text: Vec::new(),
            baseline: None,
            first_baseline: None,
            image: self.images.get(&id).cloned(),
            widget: None,
            vector: if vector::is_root(self.doc, id) {
                Some(vector::build(self.doc, self.styles, id, w, h)?)
            } else {
                None
            },
        };
        if widgets::is_control(self.doc, id) {
            self.widget_content(&style, &mut tree)?;
        }
        self.relative(&style, &mut tree, available, containing_height)?;
        Ok(tree)
    }
}
