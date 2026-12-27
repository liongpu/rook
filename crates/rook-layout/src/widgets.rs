//! Native form display from current DOM values. No script or IO authority.
use super::*;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Entry,
    Area,
    Button,
    Select,
    Checkbox,
    Radio,
}
#[derive(Debug, Clone, Copy)]
pub struct Widget {
    pub node: NodeId,
    pub kind: Kind,
    pub rect: Rect,
    pub content: Rect,
    pub themed: bool,
    pub disabled: bool,
    pub focused: bool,
    pub checked: bool,
}
pub fn is_control(d: &Document, id: NodeId) -> bool {
    ["input", "textarea", "select"]
        .iter()
        .any(|s| d.is_html(id, s))
}
fn kind(d: &Document, id: NodeId) -> Result<Kind> {
    if d.is_html(id, "textarea") {
        return Ok(Kind::Area);
    }
    if d.is_html(id, "select") {
        if d.attr_ns(id, "", "multiple")?.is_some() || number(d, id, "size", 1.)? > 1. {
            return Err(unsupported("form listbox"));
        }
        return Ok(Kind::Select);
    }
    Ok(match d.input_type(id).as_str() {
        "text" | "search" | "email" | "tel" | "url" | "password" | "number" => Kind::Entry,
        "button" | "submit" | "reset" => Kind::Button,
        "checkbox" => Kind::Checkbox,
        "radio" => Kind::Radio,
        _ => return Err(unsupported("specialized form widget")),
    })
}
fn number(d: &Document, id: NodeId, name: &str, default: f64) -> Result<f64> {
    let n = d
        .attr_ns(id, "", name)?
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| *n > 0)
        .map(f64::from)
        .unwrap_or(default);
    if n > 1000. {
        return Err("form widget dimension budget exceeded".into());
    }
    Ok(n)
}
fn text(d: &Document, id: NodeId, k: Kind) -> Result<(String, bool)> {
    let mut placeholder = false;
    let s = match k {
        Kind::Entry | Kind::Area => {
            let units = d.value_units(id)?;
            if units.len() > 4096 {
                return Err("form widget text budget exceeded".into());
            }
            if units.is_empty() {
                placeholder = true;
                d.attr_ns(id, "", "placeholder")?.unwrap_or("").into()
            } else if d.is_html(id, "input") && d.input_type(id) == "password" {
                "•".repeat(String::from_utf16_lossy(&units).chars().count())
            } else {
                String::from_utf16_lossy(&units)
            }
        }
        Kind::Select => d
            .selected_options(id)
            .first()
            .map(|&n| d.text_content(n))
            .transpose()?
            .unwrap_or_default(),
        Kind::Button => d
            .attr_ns(id, "", "value")?
            .map(str::to_owned)
            .unwrap_or_else(|| {
                match d.input_type(id).as_str() {
                    "submit" => "Submit",
                    "reset" => "Reset",
                    _ => "",
                }
                .into()
            }),
        _ => String::new(),
    };
    if s.len() > 16 * 1024 || s.chars().count() > 4096 {
        return Err("form widget text budget exceeded".into());
    }
    Ok((s, placeholder))
}
impl Budget {
    fn widget_width(&mut self, text: &str, font: &Font) -> Result<f64> {
        if !self.is_scroll_only() {
            return Ok(self.shape(text, font, false)?.width);
        }
        // Intrinsic widget dimensions need no ink or glyph vector. Keep the
        // explicit LTR base used by shape and charge every measurement.
        let options = rook_font::Options {
            rtl: false,
            ..font.options
        };
        self.advance_count(text, font, options)
            .map(|(width, _)| width)
    }
}
impl Builder<'_> {
    pub(super) fn widget_natural(&mut self, id: NodeId, style: &Style) -> Result<(f64, f64)> {
        let k = kind(self.doc, id)?;
        let ch = self.budget.widget_width("0", &style.font)?;
        let line = style.font.height;
        Ok(match k {
            Kind::Entry => (ch * number(self.doc, id, "size", 20.)?, line),
            Kind::Area => (
                ch * number(self.doc, id, "cols", 20.)?,
                line * number(self.doc, id, "rows", 2.)?,
            ),
            Kind::Checkbox | Kind::Radio => (16., 16.),
            Kind::Button => (
                self.budget
                    .widget_width(&text(self.doc, id, k)?.0, &style.font)?
                    .max(8.),
                line,
            ),
            Kind::Select => {
                let mut width = 0f64;
                for n in self.doc.options(id) {
                    let t = self.doc.text_content(n)?;
                    width = width.max(self.budget.widget_width(&t, &style.font)?);
                }
                (width + line, line)
            }
        })
    }
    pub(super) fn widget_content(&mut self, style: &Style, t: &mut Tree) -> Result<()> {
        let id = t.id;
        let k = kind(self.doc, id)?;
        let themed = style.get("appearance") != "none";
        let disabled = !self.doc.action_available(id);
        let focused = self.doc.focused() == Some(id);
        t.widget = Some(Widget {
            node: id,
            kind: k,
            rect: Rect::default(),
            content: Rect::default(),
            themed,
            disabled,
            focused,
            checked: matches!(k, Kind::Checkbox | Kind::Radio) && self.doc.checked(id)?,
        });
        let (text, placeholder) = text(self.doc, id, k)?;
        if !text.is_empty() {
            let mut s = style.clone();
            let mut values = (*s.values).clone();
            values.set(
                rook_css::prop::WHITE_SPACE,
                std::borrow::Cow::Borrowed(if k == Kind::Area { "pre-wrap" } else { "pre" }),
            );
            if placeholder || (disabled && themed && s.get("color") == "rgb(0, 0, 0)") {
                values.set(
                    rook_css::prop::COLOR,
                    std::borrow::Cow::Borrowed("rgb(110, 118, 128)"),
                );
            }
            s.shared = super::SharedStyle::new(std::rc::Rc::new(values), s.font.clone());
            let mut c = inline::Content::default();
            c.push(&text, id, s.clone());
            let inset = if themed { 2. } else { 0. };
            let width = (t.content.width
                - inset * 2.
                - if k == Kind::Select && themed {
                    style.font.height
                } else {
                    0.
                })
            .max(0.);
            let out = inline::layout(c, &s, width, &mut self.budget)?;
            let y = t.content.y
                + if k == Kind::Area {
                    inset
                } else {
                    (t.content.height - style.font.height).max(0.) / 2.
                };
            for mut run in out.text {
                run.x += t.content.x + inset;
                run.baseline += y;
                run.clip = Some(Rect {
                    x: t.content.x + inset,
                    y: t.content.y + inset,
                    width,
                    height: (t.content.height - inset * 2.).max(0.),
                });
                t.text.push(run);
            }
        }
        t.baseline = Some(t.content.y + style.font.baseline);
        t.first_baseline = t.baseline;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_widget_measurements_preserve_paint_width_and_charge_on_reuse() {
        let mut scroll = Budget {
            mode: BuildMode::ScrollOnly,
            ..Default::default()
        };
        let mut paint = Budget::default();
        for features in [
            None,
            Some(Rc::new(rook_font::Features::new([(*b"liga", 0)]).unwrap())),
        ] {
            let font = Font {
                size: 15.375,
                options: rook_font::Options {
                    rtl: true,
                    ..Default::default()
                },
                features,
                ..Default::default()
            };
            for text in [
                "0",
                "affinity",
                "Tiếng Việt",
                "العربية ١",
                "ספר 20",
                "漢字",
                "a\tb",
                "",
            ] {
                for _ in 0..2 {
                    let expected = paint.shape(text, &font, false).unwrap().width;
                    let measured = scroll.widget_width(text, &font).unwrap();
                    assert_eq!(measured.to_bits(), expected.to_bits());
                    assert_eq!(scroll.shaped, paint.shaped);
                }
            }
        }
        assert!(scroll.metrics.is_empty());
        assert_eq!(scroll.glyphs, 0);
        scroll.shaped = MAX_SHAPED_BYTES;
        assert!(
            scroll
                .widget_width(
                    "0",
                    &Font {
                        size: 15.375,
                        ..Default::default()
                    }
                )
                .is_err()
        );
    }
}
