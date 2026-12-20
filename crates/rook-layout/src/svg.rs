//! Bounded vector export from actual native boxes/glyph outlines. Not a complete
//! CSS painter or PNG screenshot; there is no HTML/text/font/network embedding.
use super::*;
use std::fmt::Write;
pub const MAX_SVG_BYTES: usize = 192 * 1024;
fn escaped(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}
fn transparent(s: &str) -> bool {
    s == "rgba(0, 0, 0, 0)" || s == "transparent"
}
pub fn render(scene: &Scene, doc: &Document, styles: &mut Styles) -> Result<String> {
    if !scene.sticky_boxes.is_empty() {
        return Err(unsupported(
            "passive SVG sticky positioning; use native PNG",
        ));
    }
    if !scene.widgets.is_empty() {
        return Err(unsupported("passive SVG form widgets; use native PNG"));
    }
    if !scene.vectors.is_empty() {
        return Err(unsupported(
            "passive SVG nested vector export; use native PNG",
        ));
    }
    if !scene.inline_borders.is_empty()
        || !scene.collapsed_borders.is_empty()
        || scene.boxes.values().any(|b| b.border_widths != [0.; 4])
    {
        return Err(unsupported("passive SVG border paint; use native PNG"));
    }
    let env = styles.environment();
    if u64::from(env.width) * u64::from(env.height) > 4_194_304 {
        return Err("SVG viewport pixel budget exceeded".into());
    }
    let mut colors = BTreeMap::new();
    let mut invisible = std::collections::BTreeSet::new();
    for id in scene.rects.keys() {
        if !matches!(doc.node(*id)?.kind, Kind::Element(_)) {
            continue;
        }
        if ["input", "textarea", "select"]
            .iter()
            .any(|tag| doc.is_html(*id, tag))
        {
            return Err(unsupported("SVG native form widgets"));
        }
        let s = styles.computed_properties(doc, *id)?;
        if s.get("opacity").is_some_and(|s| s != "1" && s != "0") {
            return Err(unsupported("SVG group opacity"));
        }
        if s.get("position").is_some_and(|s| s != "static") {
            return Err(unsupported("SVG positioned paint order"));
        }
        if s.get("display").is_some_and(|s| s == "list-item") {
            return Err(unsupported("SVG list markers; use native PNG"));
        }
        if ["overflow-x", "overflow-y"]
            .iter()
            .any(|k| s.get(*k).is_some_and(|s| s != "visible"))
        {
            return Err(unsupported("SVG overflow clipping"));
        }
        if s.get("opacity").is_some_and(|s| s == "0") {
            invisible.insert(*id);
        }
        colors.insert(
            *id,
            (
                s.get("background-color").cloned().unwrap_or_default(),
                s.get("visibility").is_none_or(|s| s == "visible"),
            ),
        );
    }
    let hidden = |id: NodeId| {
        let mut id = Some(id);
        while let Some(n) = id {
            if invisible.contains(&n) {
                return true;
            }
            id = doc.node(n).ok().and_then(|n| n.parent);
        }
        false
    };
    let root = doc.query_first(0, "html")?;
    let body = doc.query_first(0, "body")?;
    let canvas = root.into_iter().chain(body).find(|id| {
        colors
            .get(id)
            .is_some_and(|s| !transparent(&s.0) && s.1 && !hidden(*id))
    });
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\"><rect width=\"{}\" height=\"{}\" fill=\"white\"/>",
        env.width, env.height, env.width, env.height, env.width, env.height
    );
    if let Some(id) = canvas {
        let _ = write!(
            out,
            "<rect width=\"{}\" height=\"{}\" fill=\"{}\"/>",
            env.width,
            env.height,
            escaped(&colors[&id].0)
        );
    }
    // Node IDs follow arena creation order. General stacking/overlap is a later
    // painter; this path exports the supported static normal-flow content.
    let mut ordered = Vec::new();
    let mut pending = vec![0];
    while let Some(id) = pending.pop() {
        ordered.push(id);
        pending.extend(doc.node(id)?.children.iter().rev().copied());
    }
    for id in &ordered {
        let Some((color, visible)) = colors.get(id) else {
            continue;
        };
        if Some(*id) == canvas || transparent(color) || !*visible || hidden(*id) {
            continue;
        }
        for r in scene.paint_rects(*id) {
            if r.x + r.width <= 0.
                || r.y + r.height <= 0.
                || r.x >= f64::from(env.width)
                || r.y >= f64::from(env.height)
            {
                continue;
            }
            let _ = write!(
                out,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
                r.x,
                r.y,
                r.width,
                r.height,
                escaped(color)
            );
        }
        if out.len() > MAX_SVG_BYTES {
            return Err("SVG export byte limit exceeded".into());
        }
    }
    use base64::Engine;
    for image in &scene.images {
        if hidden(image.node) || colors.get(&image.node).is_some_and(|c| !c.1) {
            continue;
        }
        let png = image
            .bitmap
            .png
            .as_ref()
            .ok_or("SVG image normalized PNG byte budget exceeded")?;
        let r = image.rect;
        let _ = write!(
            out,
            "<image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" href=\"data:image/png;base64,{}\"/>",
            r.x,
            r.y,
            r.width,
            r.height,
            base64::engine::general_purpose::STANDARD.encode(png)
        );
        if out.len() > MAX_SVG_BYTES {
            return Err("SVG export byte limit exceeded".into());
        }
    }
    let mut glyphs = BTreeMap::new();
    let mut defs = String::new();
    let mut drawing = String::new();
    for text in &scene.text {
        if !text.visible || hidden(text.node) || text.size == 0. {
            continue;
        }
        let mut group_units = None;
        for g in &text.glyphs {
            let (upem, bounds) = rook_font::glyph_bounds(g.font, g.id)?;
            let Some(b) = bounds else {
                continue;
            };
            let scale = text.size / f64::from(upem);
            let left = text.x + g.x + f64::from(b[0]) * scale;
            let right = text.x + g.x + f64::from(b[2]) * scale;
            let top = text.baseline - g.y - f64::from(b[3]) * scale;
            let bottom = text.baseline - g.y - f64::from(b[1]) * scale;
            if right <= 0.
                || bottom <= 0.
                || left >= f64::from(env.width)
                || top >= f64::from(env.height)
            {
                continue;
            }

            if !glyphs.contains_key(&(g.font, g.id)) {
                if glyphs.len() >= 2048 {
                    return Err("SVG outline count limit exceeded".into());
                }
                let (units, path) = rook_font::svg_outline(g.font, g.id)?;
                if !path.is_empty() {
                    let _ = write!(defs, "<path id=\"g{}x{}\" d=\"{}\"/>", g.font, g.id, path);
                }
                glyphs.insert((g.font, g.id), (units, !path.is_empty()));
            }
            let (units, ink) = glyphs[&(g.font, g.id)];
            if !ink {
                continue;
            }
            if group_units != Some(units) {
                if group_units.is_some() {
                    drawing.push_str("</g>");
                }
                let scale = text.size / f64::from(units);
                let _ = write!(
                    drawing,
                    "<g transform=\"translate({} {}) scale({} {})\" fill=\"{}\">",
                    rook_css::number(text.x),
                    rook_css::number(text.baseline),
                    rook_css::number(scale),
                    rook_css::number(-scale),
                    escaped(&text.color)
                );
                group_units = Some(units);
            }
            let factor = f64::from(units) / text.size;
            let _ = write!(
                drawing,
                "<use href=\"#g{}x{}\" x=\"{}\" y=\"{}\"/>",
                g.font,
                g.id,
                rook_css::number(g.x * factor),
                rook_css::number(g.y * factor)
            );
            if out.len() + defs.len() + drawing.len() > MAX_SVG_BYTES - 32 {
                return Err("SVG export byte limit exceeded".into());
            }
        }
        if group_units.is_some() {
            drawing.push_str("</g>");
        }
    }
    out.push_str("<defs>");
    out.push_str(&defs);
    out.push_str("</defs>");
    out.push_str(&drawing);
    out.push_str("</svg>");
    if out.len() > MAX_SVG_BYTES {
        return Err("SVG export byte limit exceeded".into());
    }
    Ok(out)
}
