//! Native bounded PDF 1.4 vector exporter built directly on `rook-layout`
//! boxes and real font glyph outlines (`rook-font`), plus an invisible
//! searchable PDF text layer (`3 Tr`) for copy/search support.
use super::*;
use std::fmt::Write;

pub const MAX_PDF_BYTES: usize = 2 * 1024 * 1024;
const MAX_PDF_GLYPHS: usize = 32_768;

pub fn render(scene: &Scene, doc: &Document, styles: &mut Styles) -> Result<Vec<u8>> {
    let env = styles.environment();
    if u64::from(env.width) * u64::from(env.height) > 4_194_304 {
        return Err("PDF viewport pixel budget exceeded".into());
    }
    let page_w = f64::from(env.width) * 0.75; // 96 CSS px -> 72 PDF pt
    let page_h = f64::from(env.height).max(scene.height.min(16_384.0)) * 0.75;
    let css_h = page_h / 0.75;

    let mut content = String::with_capacity(4096);
    // White page background
    let _ = writeln!(content, "1 1 1 rg 0 0 {:.2} {:.2} re f", page_w, page_h);

    let mut colors = BTreeMap::new();
    let mut invisible = std::collections::BTreeSet::new();
    for &id in scene.rects.keys() {
        if !matches!(doc.node(id)?.kind, Kind::Element(_)) {
            continue;
        }
        let s = styles.computed_properties(doc, id)?;
        if s.get("opacity").is_some_and(|v| v == "0") {
            invisible.insert(id);
        }
        let bg = raster::color(s.at(rook_css::prop::BACKGROUND_COLOR)).ok();
        let vis = s.at(rook_css::prop::VISIBILITY) == "visible";
        colors.insert(id, (bg, vis));
    }
    let hidden = |mut id: NodeId| {
        loop {
            if invisible.contains(&id) {
                return true;
            }
            match doc.node(id).ok().and_then(|n| n.parent) {
                Some(p) => id = p,
                None => return false,
            }
        }
    };

    // Paint element backgrounds in preorder
    let mut ordered = Vec::new();
    let mut pending = vec![0];
    while let Some(id) = pending.pop() {
        ordered.push(id);
        pending.extend(doc.node(id)?.children.iter().rev().copied());
    }
    for &id in &ordered {
        let Some((Some(bg), visible)) = colors.get(&id) else {
            continue;
        };
        if !*visible || bg.alpha() <= 0.01 || hidden(id) {
            continue;
        }
        for r in scene.paint_rects(id) {
            if r.width <= 0.0 || r.height <= 0.0 || r.y >= css_h {
                continue;
            }
            let x = r.x * 0.75;
            let y = (css_h - (r.y + r.height)) * 0.75;
            let w = r.width * 0.75;
            let h = r.height * 0.75;
            let _ = writeln!(
                content,
                "{:.3} {:.3} {:.3} rg {:.2} {:.2} {:.2} {:.2} re f",
                bg.red(),
                bg.green(),
                bg.blue(),
                x,
                y,
                w,
                h
            );
            if content.len() > MAX_PDF_BYTES - 16_384 {
                return Err("PDF export byte limit exceeded".into());
            }
        }
    }

    // Paint vector glyph outlines + invisible searchable text layer
    let mut outline_cache: BTreeMap<(usize, u16), (i32, String)> = BTreeMap::new();
    let mut glyph_count = 0usize;
    for run in &scene.text {
        if !run.visible || hidden(run.node) || run.size <= 0.0 || run.baseline > css_h + run.size {
            continue;
        }
        let fg = raster::color(&run.color).unwrap_or(tiny_skia::Color::BLACK);
        if fg.alpha() <= 0.01 {
            continue;
        }
        let _ = writeln!(
            content,
            "{:.3} {:.3} {:.3} rg",
            fg.red(),
            fg.green(),
            fg.blue()
        );

        // Searchable invisible text layer (PDF text rendering mode 3 = neither fill nor stroke)
        let ascii_clean = pdf_ascii_escape(&run.text);
        if !ascii_clean.is_empty() {
            let tx = run.x * 0.75;
            let ty = (css_h - run.baseline) * 0.75;
            let font_pt = (run.size * 0.75).max(1.0);
            let _ = writeln!(
                content,
                "BT 3 Tr /F1 {:.2} Tf 1 0 0 1 {:.2} {:.2} Tm ({}) Tj 0 Tr ET",
                font_pt, tx, ty, ascii_clean
            );
        }

        // Crisp vector glyph outlines
        for g in &run.glyphs {
            glyph_count += 1;
            if glyph_count > MAX_PDF_GLYPHS {
                return Err("PDF glyph outline limit exceeded".into());
            }
            let entry = match outline_cache.entry((g.font, g.id)) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    let (units, svg_d) = rook_font::svg_outline(g.font, g.id)?;
                    e.insert((units, svg_d))
                }
            };
            if entry.1.is_empty() {
                continue;
            }
            let scale = (run.size * 0.75) / f64::from(entry.0);
            let gx = (run.x + g.x) * 0.75;
            let gy = (css_h - (run.baseline - g.y)) * 0.75;
            let _ = write!(
                content,
                "q {:.5} 0 0 {:.5} {:.2} {:.2} cm ",
                scale, scale, gx, gy
            );
            svg_path_to_pdf(&entry.1, &mut content);
            content.push_str(" f Q\n");
            if content.len() > MAX_PDF_BYTES - 16_384 {
                return Err("PDF export byte limit exceeded".into());
            }
        }
    }

    let pdf = assemble_pdf(page_w, page_h, content.as_bytes())?;
    if pdf.len() > MAX_PDF_BYTES {
        return Err("PDF export byte limit exceeded".into());
    }
    Ok(pdf)
}

fn pdf_ascii_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\\' => out.push_str("\\\\"),
            c if (0x20..=0x7e).contains(&(c as u32)) => out.push(c),
            _ => out.push(' '),
        }
    }
    out.trim().to_owned()
}

/// Convert SVG path `d` commands (`M`, `L`, `Q`, `C`, `Z`) emitted by
/// `rook_font::svg_outline` into PDF path operators (`m`, `l`, `c`, `h`).
fn svg_path_to_pdf(d: &str, out: &mut String) {
    let mut tokens = d.split_whitespace().peekable();
    let mut cx = 0.0f64;
    let mut cy = 0.0f64;
    while let Some(cmd) = tokens.next() {
        match cmd {
            "M" => {
                if let (Some(x), Some(y)) = (next_f64(&mut tokens), next_f64(&mut tokens)) {
                    let _ = write!(out, "{:.2} {:.2} m ", x, y);
                    cx = x;
                    cy = y;
                }
            }
            "L" => {
                if let (Some(x), Some(y)) = (next_f64(&mut tokens), next_f64(&mut tokens)) {
                    let _ = write!(out, "{:.2} {:.2} l ", x, y);
                    cx = x;
                    cy = y;
                }
            }
            "Q" => {
                if let (Some(qx), Some(qy), Some(x), Some(y)) = (
                    next_f64(&mut tokens),
                    next_f64(&mut tokens),
                    next_f64(&mut tokens),
                    next_f64(&mut tokens),
                ) {
                    // Exact degree elevation from quadratic to cubic Bezier
                    let c1x = cx + (2.0 / 3.0) * (qx - cx);
                    let c1y = cy + (2.0 / 3.0) * (qy - cy);
                    let c2x = x + (2.0 / 3.0) * (qx - x);
                    let c2y = y + (2.0 / 3.0) * (qy - y);
                    let _ = write!(
                        out,
                        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c ",
                        c1x, c1y, c2x, c2y, x, y
                    );
                    cx = x;
                    cy = y;
                }
            }
            "C" => {
                if let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    next_f64(&mut tokens),
                    next_f64(&mut tokens),
                    next_f64(&mut tokens),
                    next_f64(&mut tokens),
                    next_f64(&mut tokens),
                    next_f64(&mut tokens),
                ) {
                    let _ = write!(
                        out,
                        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c ",
                        x1, y1, x2, y2, x, y
                    );
                    cx = x;
                    cy = y;
                }
            }
            "Z" | "z" => {
                out.push_str("h ");
            }
            _ => {}
        }
    }
}

fn next_f64<'a>(tokens: &mut std::iter::Peekable<std::str::SplitWhitespace<'a>>) -> Option<f64> {
    tokens.next()?.parse::<f64>().ok()
}

fn assemble_pdf(page_w: f64, page_h: f64, stream: &[u8]) -> Result<Vec<u8>> {
    let mut pdf = Vec::with_capacity(stream.len() + 1024);
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = [0usize; 6];

    offsets[1] = pdf.len();
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    offsets[2] = pdf.len();
    pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");

    offsets[3] = pdf.len();
    let page_obj = format!(
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n",
        page_w, page_h
    );
    pdf.extend_from_slice(page_obj.as_bytes());

    offsets[4] = pdf.len();
    pdf.extend_from_slice(
        b"4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    );

    offsets[5] = pdf.len();
    let stream_head = format!("5 0 obj\n<< /Length {} >>\nstream\n", stream.len());
    pdf.extend_from_slice(stream_head.as_bytes());
    pdf.extend_from_slice(stream);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");

    let xref_offset = pdf.len();
    pdf.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
    for offset in &offsets[1..] {
        let entry = format!("{:010} 00000 n \n", offset);
        pdf.extend_from_slice(entry.as_bytes());
    }
    let trailer = format!(
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        xref_offset
    );
    pdf.extend_from_slice(trailer.as_bytes());
    Ok(pdf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_valid_vector_pdf_with_searchable_text() {
        let mut doc = Document::parse(
            "<style>body { background: #f8fafc; color: #0f172a; font-size: 16px; }</style>\
             <body><h1>Rook Vector PDF</h1><p>Crisp glyphs and searchable text.</p></body>",
        )
        .unwrap();
        let mut styles = Styles::default();
        styles
            .set_environment(
                &mut doc,
                rook_css::Environment {
                    width: 800,
                    height: 600,
                },
            )
            .unwrap();
        let scene = build(&doc, &mut styles).unwrap();
        let pdf = render(&scene, &doc, &mut styles).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Type /Catalog"));
        assert!(text.contains("/MediaBox [0 0 600.00 450.00]"));
        assert!(text.contains("(Rook Vector PDF) Tj"));
        assert!(text.contains("%%EOF"));
    }
}
