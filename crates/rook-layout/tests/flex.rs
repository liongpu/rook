use rook_dom::{Document, Styles};
use rook_layout::{Scene, build};
fn page(html: &str) -> (Document, Scene) {
    let d = Document::parse(&format!(
        "<style>body{{margin:0;font:16px/20px 'Noto Sans'}}{html}"
    ))
    .unwrap();
    let s = build(&d, &mut Styles::default()).unwrap();
    (d, s)
}
fn node(d: &Document, s: &str) -> usize {
    d.query(0, s).unwrap()[0]
}
#[test]
fn flexible_lengths_redistribute_after_max_and_min_freezes() {
    let (d, s) = page(
        "</style><div style='display:flex;width:300px'><span id=a style='flex:1;max-width:50px'></span><span id=b style='flex:1'></span><span id=c style='flex:1'></span></div>",
    );
    assert_eq!(s.bounds(node(&d, "#a")).width, 50.);
    assert_eq!(s.bounds(node(&d, "#b")).width, 125.);
    assert_eq!(s.bounds(node(&d, "#c")).x, 175.);
    let (d, s) = page(
        "</style><div style='display:flex;width:100px'><span id=a style='width:80px;min-width:70px'></span><span id=b style='width:80px;min-width:0'></span></div>",
    );
    assert_eq!(s.bounds(node(&d, "#a")).width, 70.);
    assert_eq!(s.bounds(node(&d, "#b")).width, 30.);
}

#[test]
fn table_cells_as_flex_and_grid_items_keep_their_native_rectangles() {
    let (document, scene) = page(
        "#flex{display:flex;width:100px;justify-content:center;align-items:center;height:40px} \
        #grid{display:grid;width:100px;grid-template-columns:40px 60px} \
        #cell,#caption{display:table-cell;width:20px;height:12px}</style>\
        <div id=flex><span id=cell></span></div><div id=grid><span id=caption></span></div>\
        <table><tr><td id=real>Cell</td></tr></table>",
    );
    let mut styles = Styles::default();
    let flex = node(&document, "#cell");
    let grid = node(&document, "#caption");
    let real = node(&document, "#real");
    assert_eq!(
        styles
            .computed_property(&document, flex, "display")
            .unwrap(),
        "block"
    );
    assert_eq!(
        styles
            .computed_property(&document, grid, "display")
            .unwrap(),
        "block"
    );
    assert_eq!(
        styles
            .computed_property(&document, real, "display")
            .unwrap(),
        "table-cell"
    );
    let centered = scene.bounds(flex);
    assert_eq!(
        (centered.x, centered.y, centered.width, centered.height),
        (40., 14., 20., 12.)
    );
    let grid_cell = scene.bounds(grid);
    assert_eq!(
        (grid_cell.x, grid_cell.y, grid_cell.width, grid_cell.height),
        (0., 40., 20., 12.)
    );
}
#[test]
fn wrap_gap_order_and_reverse_keep_original_dom_identity() {
    let (d, s) = page(
        "</style><div style='display:flex;width:100px;gap:10px;flex-flow:row-reverse wrap;align-items:flex-start'><span id=a style='width:60px;height:20px;order:2'></span><span id=b style='width:60px;height:30px;order:1'></span></div>",
    );
    assert_eq!(s.bounds(node(&d, "#b")).x, 40.);
    assert_eq!(s.bounds(node(&d, "#b")).y, 0.);
    assert_eq!(s.bounds(node(&d, "#a")).y, 40.);
    assert_eq!(
        d.query(0, "span").unwrap(),
        vec![node(&d, "#a"), node(&d, "#b")]
    );
}
#[test]
fn content_minimum_prevents_shrinking_until_explicitly_zero() {
    let (d, s) = page(
        "</style><div style='display:flex;width:100px'><span id=a style='flex:1'>longwordhere</span><span id=b style='width:70px'></span></div>",
    );
    assert!(s.bounds(node(&d, "#a")).width > 90.);
    let (d, s) = page(
        "</style><div style='display:flex;width:100px'><span id=a style='flex:1;min-width:0'>longwordhere</span><span id=b style='width:70px'></span></div>",
    );
    assert_eq!(s.bounds(node(&d, "#a")).width, 30.);
}
#[test]
fn column_layout_contains_item_margins_and_resolves_stretched_descendants() {
    let (d, s) = page(
        "</style><div style='display:flex;flex-direction:column;width:200px;height:100px;gap:10px'><div id=a style='flex:1;margin:5px'><div id=c style='height:50%'></div></div><div id=b style='flex:1'></div></div>",
    );
    assert_eq!(s.bounds(node(&d, "#a")).height, 40.);
    assert_eq!(s.bounds(node(&d, "#a")).width, 190.);
    assert_eq!(s.bounds(node(&d, "#c")).height, 20.);
    assert_eq!(s.bounds(node(&d, "#b")).y, 60.);
}
#[test]
fn bounded_malformed_flex_smoke_never_returns_negative_or_nonfinite_rectangles() {
    let mut seed = 0x666c6578_u64;
    for i in 0..500 {
        let mut h = String::from(
            "<style>body{margin:0}#p{display:flex;width:120px;height:100px;flex-wrap:wrap;gap:3px}</style><div id=p>",
        );
        for _ in 0..i % 16 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let v = (seed >> 32) % 80;
            h.push_str(&format!("<span style='flex:{} 1 {}px;min-width:{}px;max-width:{}px;margin:{}px;padding:1px'>x</span>",v%3,v,v%13,20+v,(v as i32%7)-3));
        }
        h.push_str("</div>");
        let d = Document::parse(&h).unwrap();
        let s = build(&d, &mut Styles::default()).unwrap();
        for r in s.rects.values().flatten() {
            assert!(r.width >= 0. && r.height >= 0. && r.x.is_finite() && r.y.is_finite());
        }
        assert!(s.retained_bytes() < 16 * 1024 * 1024);
    }
}

#[test]
fn natural_fractional_cross_size_does_not_lay_out_text_twice() {
    let (doc, scene) = page(
        "#row{display:flex} #item{line-height:20.1px;flex:1;min-width:0}</style>\
        <div id=row><span id=other></span><div id=item>test</div></div>",
    );
    assert_eq!(
        scene.bounds(node(&doc, "#other")).height,
        scene.bounds(node(&doc, "#item")).height
    );
    assert_eq!(scene.lines, 2); // One flex line and one line of text.
    assert_eq!(
        scene.bounds(node(&doc, "#row")).height,
        scene.bounds(node(&doc, "#item")).height
    );
}

#[test]
fn definite_row_basis_skips_unused_intrinsic_text_measurement() {
    let (doc, scene) = page(
        "#row{display:flex;width:100px} #item{flex:1 1 0%;min-width:0}</style>\
        <div id=row><div id=item>text</div></div>",
    );
    assert_eq!(scene.bounds(node(&doc, "#item")).width, 100.);
    assert_eq!(scene.shaped_bytes, 4);
}

#[test]
fn row_items_keep_fixed_width_and_scrollable_minimum_under_pressure() {
    let (doc, scene) = page(
        "#row{display:flex;width:100px} #fixed{width:65px;max-width:60px;flex:none}
        #scrolling{width:80px;overflow:hidden}</style>
        <div id=row><div id=fixed>overlongunbreakabletext</div>
        <div id=scrolling>overlongunbreakabletext</div></div>",
    );
    let fixed = scene.bounds(node(&doc, "#fixed"));
    let scrolling = scene.bounds(node(&doc, "#scrolling"));
    assert_eq!((fixed.x, fixed.width), (0., 60.));
    assert_eq!((scrolling.x, scrolling.width), (60., 40.));
}
