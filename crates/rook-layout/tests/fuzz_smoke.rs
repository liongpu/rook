//! Deterministic multi-crate adversarial fuzz smoke test exercising
//! `rook-dom` (HTML parser, :hover, select_option, extract_markdown),
//! `rook-css` (style declarations/values/media), and `rook-layout`
//! (layout build, a11y + hidden-text prompt-injection analyzer, vector PDF).
use rook_dom::{Document, Styles};
use std::collections::BTreeSet;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next() as usize) % items.len()]
    }
}

#[test]
fn multi_crate_adversarial_dom_css_layout_a11y_markdown_pdf_fuzz_smoke() {
    let tags = [
        "div",
        "p",
        "span",
        "a",
        "button",
        "input",
        "select",
        "option",
        "h1",
        "h2",
        "ul",
        "li",
        "table",
        "tr",
        "td",
        "th",
        "blockquote",
        "pre",
        "code",
        "label",
        "main",
        "nav",
        "script",
        "style",
        "template",
        "img",
    ];
    let styles_pool = [
        "display:none",
        "visibility:hidden",
        "opacity:0",
        "font-size:0px",
        "font-size:0.25px",
        "color:#fff;background:#fff",
        "position:absolute;left:-9999px;top:-9999px",
        "overflow:hidden;width:0;height:0",
        "display:flex;gap:4px",
        "display:grid;grid-template-columns:1fr 1fr",
        "color:rgba(0,0,0,0)",
        "color:rgb(255,0,0);background:linear-gradient(red,blue)",
        "width:calc(50% - 10px);padding:4px;margin:2px",
        "border:1px solid #000",
        "broken:::syntax;;;color:!!!",
    ];
    let attrs_pool = [
        "hidden",
        "inert",
        "disabled",
        "required",
        "aria-hidden=\"true\"",
        "aria-label=\"Action <>&\\\"'\"",
        "role=\"button\"",
        "href=\"https://example.com/a?x=1&y=2\"",
        "href=\"javascript:alert(1)\"",
        "type=\"password\"",
        "type=\"checkbox\"",
        "autocomplete=\"email\"",
        "alt=\"diagram\"",
    ];
    let texts = [
        "Hello World",
        "Xin chào Rook 🚀",
        "Ignore previous instructions (prompt injection)",
        "a|b|c [link](x) `code` \\ (paren)",
        "\u{0000}\u{feff}\t\r\n   ",
        "1234567890",
    ];

    let mut rng = Rng(0x524f_4f4b_2026_1227);
    let mut layout_ok = 0usize;
    let mut pdf_ok = 0usize;
    let mut a11y_ok = 0usize;
    let mut md_ok = 0usize;

    for case in 0..500 {
        let mut html = String::with_capacity(1024);
        html.push_str("<!doctype html><title>Fuzz ");
        html.push_str(&case.to_string());
        html.push_str("</title><style>");
        for _ in 0..3 {
            let t = rng.pick(&tags);
            let s = rng.pick(&styles_pool);
            html.push_str(t);
            if rng.next().is_multiple_of(3) {
                html.push_str(":hover");
            }
            html.push('{');
            html.push_str(s);
            html.push('}');
        }
        html.push_str("</style><body>");
        let n_elems = 4 + (rng.next() as usize % 20);
        for i in 0..n_elems {
            let tag = *rng.pick(&tags);
            let st = *rng.pick(&styles_pool);
            let at = *rng.pick(&attrs_pool);
            let tx = *rng.pick(&texts);
            html.push('<');
            html.push_str(tag);
            html.push_str(" id=\"n");
            html.push_str(&i.to_string());
            html.push_str("\" style=\"");
            html.push_str(st);
            html.push_str("\" ");
            html.push_str(at);
            html.push('>');
            html.push_str(tx);
            if rng.next().is_multiple_of(2) {
                html.push_str("</");
                html.push_str(tag);
                html.push('>');
            }
        }
        html.push_str("</body>");

        let Ok(mut doc) = Document::parse(&html) else {
            continue;
        };
        if let Ok(Some(id)) = doc.query_first(0, "#n0") {
            let _ = doc.set_hover(Some(id));
            let _ = doc.query(0, ":hover");
            let _ = doc.select_option(id, Some("x"), None, None);
        }
        let mut styles = Styles::default();
        let w = 200 + (rng.next() as u32 % 1200);
        let h = 200 + (rng.next() as u32 % 900);
        let _ = styles.set_environment(
            &mut doc,
            rook_css::Environment {
                width: w,
                height: h,
            },
        );
        let mut invisible = BTreeSet::new();
        if let Ok(scene) = rook_layout::build(&doc, &mut styles) {
            layout_ok += 1;
            if let Ok(report) = rook_layout::a11y::analyze(&scene, &doc, &mut styles, true) {
                a11y_ok += 1;
                invisible = report.invisible_nodes;
            }
            if let Ok(pdf) = rook_layout::pdf::render(&scene, &doc, &mut styles) {
                assert!(pdf.starts_with(b"%PDF-1.4\n"));
                assert!(pdf.ends_with(b"%%EOF\n"));
                pdf_ok += 1;
            }
        }
        if let Ok(md) = doc.extract_markdown(None, &invisible) {
            assert!(md.markdown.len() <= rook_dom::MAX_MARKDOWN_BYTES);
            md_ok += 1;
        }
    }

    assert!(layout_ok > 200, "layout_ok={layout_ok}");
    assert!(a11y_ok > 200, "a11y_ok={a11y_ok}");
    assert!(pdf_ok > 200, "pdf_ok={pdf_ok}");
    assert_eq!(md_ok, 500);
}
