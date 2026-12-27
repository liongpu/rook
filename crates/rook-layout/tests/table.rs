use rook_dom::{Document, Styles};
use rook_layout::{Scene, build};

fn layout(html: &str) -> (Document, Scene) {
    let document = Document::parse(&format!(
        "<!doctype html><style>body {{margin:0;font:0/0 sans-serif}}td {{padding:0;height:12px}}</style>{html}"
    ))
    .unwrap();
    let scene = build(&document, &mut Styles::default()).unwrap();
    (document, scene)
}

fn rect(document: &Document, scene: &Scene, selector: &str) -> [f64; 4] {
    let b = scene.bounds(document.query(0, selector).unwrap()[0]);
    [b.x, b.y, b.width, b.height]
}

#[test]
fn row_span_zero_is_bounded_by_its_own_group() {
    let (d, scene) = layout(
        "<table style='width:120px;table-layout:fixed;border-spacing:0'><tbody><tr><td id=a rowspan=0></td><td></td></tr><tr><td id=b></td></tr></tbody><tbody><tr><td id=c></td><td></td></tr></tbody></table>",
    );
    assert_eq!(rect(&d, &scene, "#a"), [0., 0., 60., 24.]);
    assert_eq!(rect(&d, &scene, "#b"), [60., 12., 60., 12.]);
    assert_eq!(rect(&d, &scene, "#c"), [0., 24., 60., 12.]);
}

#[test]
fn an_oversized_column_span_is_rejected_before_materializing_slots() {
    let document = Document::parse("<table><tr><td colspan=1000>X</td></tr></table>").unwrap();
    let error = build(&document, &mut Styles::default()).unwrap_err();
    assert_eq!(error, "table column budget exceeded");
}

#[test]
fn collapsed_table_widths_apply_winners_and_ignore_hidden_edges() {
    let (doc, scene) = layout(
        "<table style='width:120px;border-collapse:collapse;border-spacing:12px;padding:10px;border:4px solid red;table-layout:fixed'>        <tbody><tr><td id=a style='border-right:10px solid green'></td><td id=b style='border-left:hidden'></td></tr>        <tr><td id=c style='border-right:2px solid purple'></td><td id=d style='border-left:8px solid blue'></td></tr></tbody></table>",
    );
    assert_eq!(rect(&doc, &scene, "table"), [0., 0., 120., 32.]);
    assert_eq!(rect(&doc, &scene, "#a"), [2., 2., 58., 14.]);
    let borders = |selector| scene.boxes[&doc.query(0, selector).unwrap()[0]].border_widths;
    assert_eq!(borders("#a"), [2., 0., 0., 2.]);
    assert_eq!(borders("#b"), [2., 2., 0., 0.]);
    assert_eq!(borders("#c"), [0., 4., 2., 2.]);
    assert_eq!(borders("#d"), [0., 2., 2., 4.]);
}

#[test]
fn collapsed_edges_have_a_limit_even_for_sparse_spanning_rows() {
    let source = format!(
        "<!doctype html><style>table{{width:100px;table-layout:fixed;border-collapse:collapse}}tr{{border-bottom:1px solid}}</style><table>{}</table>",
        "<tr><td colspan=256></td></tr>".repeat(130)
    );
    let doc = Document::parse(&source).unwrap();
    let error = build(&doc, &mut Styles::default()).unwrap_err();
    assert_eq!(error, "collapsed table edge budget exceeded");
}
