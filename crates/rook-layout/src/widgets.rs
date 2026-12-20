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
impl Builder<'_> {
    pub(super) fn widget_natural(&mut self, id: NodeId, style: &Style) -> Result<(f64, f64)> {
        let k = kind(self.doc, id)?;
        let ch = self.budget.shape("0", &style.font, false)?.width;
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
                    .shape(&text(self.doc, id, k)?.0, &style.font, false)?
                    .width
                    .max(8.),
                line,
            ),
            Kind::Select => {
                let mut width = 0f64;
                for n in self.doc.options(id) {
                    let t = self.doc.text_content(n)?;
                    width = width.max(self.budget.shape(&t, &style.font, false)?.width);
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
            values.insert(
                "white-space".into(),
                if k == Kind::Area { "pre-wrap" } else { "pre" }.into(),
            );
            if placeholder || (disabled && themed && s.get("color") == "rgb(0, 0, 0)") {
                values.insert("color".into(), "rgb(110, 118, 128)".into());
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
