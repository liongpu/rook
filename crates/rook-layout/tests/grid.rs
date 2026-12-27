use rook_dom::{Document, Styles};
use rook_layout::{Scene, build};

fn layout(source: &str) -> (Document, Scene) {
    let doc = Document::parse(&format!(
        "<style>body{{margin:0}} .g{{display:grid}}</style>{source}"
    ))
    .unwrap();
    let scene = build(&doc, &mut Styles::default()).unwrap();
    (doc, scene)
}

fn rect(doc: &Document, scene: &Scene, selector: &str) -> [f64; 4] {
    let r = scene.bounds(doc.query(0, selector).unwrap()[0]);
    [r.x, r.y, r.width, r.height]
}

#[test]
fn flexible_tracks_keep_content_minima_and_can_express_zero_minima() {
    let (doc, scene) = layout(concat!(
        "<div class=g style='width:160px;grid-template-columns:1fr 1fr'>",
        "<div id=a><div style='width:100px;height:15px'></div></div><div id=b></div></div>",
        "<div class=g style='width:160px;grid-template-columns:minmax(0,1fr) minmax(0,1fr)'>",
        "<div id=c><div style='width:100px;height:15px'></div></div><div id=d></div></div>"
    ));
    assert_eq!(rect(&doc, &scene, "#a"), [0., 0., 100., 15.]);
    assert_eq!(rect(&doc, &scene, "#b"), [100., 0., 60., 15.]);
    assert_eq!(rect(&doc, &scene, "#c"), [0., 15., 80., 15.]);
    assert_eq!(rect(&doc, &scene, "#d"), [80., 15., 80., 15.]);
}

#[test]
fn row_dense_fills_holes_and_order_controls_grid_overlap() {
    let (doc, scene) = layout(concat!(
        "<div class=g style='grid-template-columns:repeat(3,20px);grid-auto-flow:dense;",
        "grid-auto-rows:10px;gap:2px'><div style='grid-column:span 2'></div>",
        "<div id=b style='grid-column:span 2'></div><div id=c></div></div>",
        "<div class=g style='grid-auto-columns:30px;grid-auto-rows:10px'>",
        "<div style='display:contents'><div id=front style='order:2;grid-area:1/1'></div></div>",
        "<div id=back style='grid-area:1/1'></div></div>"
    ));
    assert_eq!(rect(&doc, &scene, "#b"), [0., 12., 42., 10.]);
    assert_eq!(rect(&doc, &scene, "#c"), [44., 0., 20., 10.]);
    assert_eq!(
        scene.hit(15., 27.),
        Some(doc.query(0, "#front").unwrap()[0])
    );
}

#[test]
fn implicit_track_limit_fails_then_fresh_grid_still_works() {
    let source = format!(
        "<div style='display:grid'>{}</div>",
        "<div></div>".repeat(129)
    );
    let doc = Document::parse(&source).unwrap();
    let error = build(&doc, &mut Styles::default()).unwrap_err();
    assert!(
        error.contains("grid auto-placement limit exceeded"),
        "{error}"
    );
    let (doc, scene) = layout("<div class=g id=a style='grid-template-rows:20px'></div>");
    assert_eq!(rect(&doc, &scene, "#a")[3], 20.);
}

#[test]
fn cyclic_control_widths_shrink_tracks_but_preserve_box_constraints() {
    let (doc, scene) = layout(concat!(
        "<style>.g{width:186px}input{display:block;box-sizing:border-box;",
        "padding:2px 40px;border:1px solid}</style>",
        "<div class=g><input id=pct style='width:100%'></div>",
        "<div class=g><input id=add style='width:calc(50% + 50px)'></div>",
        "<div class=g style='grid-template-columns:min-content'><input id=floor style='width:75%'></div>",
        "<div class=g><input id=min style='width:85%;min-width:204px'></div>",
        "<div class=g><input id=max style='width:260px;max-width:70%'></div>",
        "<div class=g style='grid-template-columns:max-content'><svg id=natural width=180 height=90 ",
        "style='width:50%;display:block' viewBox='0 0 180 90'></svg></div>"
    ));
    for (selector, expected) in [
        ("#pct", 186.),
        ("#add", 143.),
        ("#floor", 82.),
        ("#min", 204.),
        ("#max", 182.),
        ("#natural", 90.),
    ] {
        assert_eq!(rect(&doc, &scene, selector)[2], expected, "{selector}");
    }
}

#[test]
fn cyclic_replaced_minimum_can_transfer_an_opposite_minimum_through_ratio() {
    let (doc, scene) = layout(concat!(
        "<div class=g style='width:186px;grid-template-columns:min-content'>",
        "<svg id=vector width=180 height=90 viewBox='0 0 180 90' ",
        "style='width:100%;min-height:50px;overflow:visible;display:block'></svg>",
        "<i id=track style='height:3px'></i></div>"
    ));
    assert_eq!(rect(&doc, &scene, "#track")[2], 100.);
    assert_eq!(rect(&doc, &scene, "#vector")[2], 100.);
}
