use rook_dom::{Document, Styles};
use rook_layout::{
    build, raster,
    view::{Point, View},
};
use std::collections::BTreeMap;
fn node(d: &Document, id: &str) -> usize {
    d.query(0, &format!("#{id}")).unwrap()[0]
}
#[test]
fn nested_offsets_clip_paint_hit_and_geometry_share_the_same_native_projection() {
    let d=Document::parse("<style>body{margin:0}#p{width:100px;height:60px;overflow:auto;padding:10px}#c{width:200px;height:200px;background-color:blue}</style><div id=p><div id=c></div></div>").unwrap();
    let mut s = Styles::default();
    let scene = build(&d, &mut s).unwrap();
    let p = node(&d, "p");
    let c = node(&d, "c");
    let v = View::new(
        &scene,
        &d,
        &mut s,
        &BTreeMap::from([(p, Point { x: 50., y: 100. })]),
    )
    .unwrap();
    let b = v.scroll_boxes[&p];
    assert_eq!(
        (b.width, b.height, b.client_width, b.client_height),
        (220., 220., 120., 80.)
    );
    let r = v.rect(c, scene.bounds(c));
    assert_eq!((r.x, r.y), (-40., -90.));
    assert_eq!(v.hit(&scene, 20., 20.), Some(c));
    assert_ne!(v.hit(&scene, 140., 20.), Some(c));
    let png = raster::render_view(&scene, &d, &mut s, &v).unwrap();
    let image = rook_image::decode(&png, "image/png").unwrap();
    assert_eq!(&image.rgba[..4], &[0, 0, 255, 255]);
    let at = 140 * 4;
    assert_eq!(&image.rgba[at..at + 4], &[255; 4]);
}
#[test]
fn root_scroll_uses_visible_overflow_and_hidden_inner_ports_stop_propagation() {
    let d=Document::parse("<style>body{margin:0}#p{width:100px;height:60px;overflow:hidden}#c{width:200px;height:1000px}</style><div id=p><div id=c></div></div>").unwrap();
    let mut s = Styles::default();
    let scene = build(&d, &mut s).unwrap();
    let v = View::new(
        &scene,
        &d,
        &mut s,
        &BTreeMap::from([(0, Point { x: 9999., y: 9999. })]),
    )
    .unwrap();
    assert!(!v.positions.contains_key(&0));
    let p = node(&d, "p");
    assert_eq!(v.scroll_boxes[&p].height, 1000.);
    let d=Document::parse("<style>body{margin:0;height:60px;overflow:hidden}div{height:1000px;width:1500px}</style><div></div>").unwrap();
    let mut s = Styles::default();
    let scene = build(&d, &mut s).unwrap();
    let v = View::new(
        &scene,
        &d,
        &mut s,
        &BTreeMap::from([(0, Point { x: 10., y: 100. })]),
    )
    .unwrap();
    assert_eq!(v.positions[&0], Point { x: 10., y: 100. });
}
#[test]
fn clip_is_not_programmatically_scrollable_and_deleted_targets_have_no_view_state() {
    let d=Document::parse("<style>body{margin:0}#p{width:100px;height:60px;overflow:clip}div div{height:200px;width:200px}</style><div id=p><div></div></div>").unwrap();
    let mut s = Styles::default();
    let scene = build(&d, &mut s).unwrap();
    let p = node(&d, "p");
    let v = View::new(
        &scene,
        &d,
        &mut s,
        &BTreeMap::from([(p, Point { x: 5., y: 50. }), (999, Point { x: 1., y: 1. })]),
    )
    .unwrap();
    assert!(v.positions.is_empty());
    assert_eq!(v.scroll_boxes[&p].height, 200.);
}
#[test]
fn offscreen_empty_clips_do_not_spend_full_canvas_mask_work_or_paint_pixels() {
    let html = format!(
        "<style>body{{margin:0}}.port{{margin-top:1000px;width:20px;height:20px;overflow:hidden}}.blue{{width:20px;height:20px;background-color:blue}}</style>{}",
        "<div class=port><div class=blue></div></div>".repeat(100)
    );
    let d = Document::parse(&html).unwrap();
    let mut s = Styles::default();
    let scene = build(&d, &mut s).unwrap();
    let png = raster::render(&scene, &d, &mut s).unwrap();
    let image = rook_image::decode(&png, "image/png").unwrap();
    assert!(image.rgba.iter().all(|&x| x == 255));
}

#[test]
fn scroll_only_tracks_intrinsic_widget_width_after_option_and_direction_edits() {
    let mut doc = Document::parse(
        "<style>body{margin:0}#outer{overflow:auto;width:34px;height:30px} \
         select,input{display:block;font-size:15.375px}</style>\
         <div id=outer><select id=select><option>Hi</option><option id=label>AV</option></select>\
         <input type=button value='ffi'></div>",
    )
    .unwrap();
    let mut styles = Styles::default();
    let mut cache = rook_layout::ScrollMeasurements::default();
    let outer = node(&doc, "outer");
    let label = node(&doc, "label");
    let select = node(&doc, "select");
    let mut widths = Vec::new();
    for (text, direction) in [
        ("AV", "ltr"),
        ("Tiếng Việt 語 é 123 (office) lâu hơn", "ltr"),
        ("مرحبا ١٢٣ / עברית", "rtl"),
        ("AV", "ltr"),
    ] {
        doc.set_text(label, text).unwrap();
        doc.set_attr(select, "style", &format!("direction:{direction}"))
            .unwrap();
        let bytes = cache.measure(&doc, &mut styles, &BTreeMap::new()).unwrap();
        let scene = build(&doc, &mut styles).unwrap();
        assert_eq!(bytes, scene.shaped_bytes);
        let view = View::new(&scene, &doc, &mut styles, &BTreeMap::new()).unwrap();
        let full = view.scroll_boxes[&outer];
        let (measured, _) = cache.info(outer, outer);
        assert_eq!((measured.width, measured.height), (full.width, full.height));
        widths.push(measured.width);
    }
    assert!(widths[1] > widths[0]);
    assert_eq!(widths[3], widths[0]);
}

#[test]
fn scroll_only_matches_full_projection_after_text_style_and_environment_changes() {
    let mut doc=Document::parse(r#"<!doctype html>
        <style>
            body{margin:0}#outer{display:flex;width:65vw;overflow:auto;border:3px solid red;height:50px}
            #panel{min-width:0;flex:1;line-height:19.3px}#panel::before{content:"Start: "}
            #s{display:block;position:sticky;top:0}td{padding:3px}
        </style>
        <main id=outer><div id=panel><span id=s>AV café office “Hello”</span>
        <div id=t>Arabic العربية, long text with ligatures around multiple line breaks</div>
        <table><tr><td>row</td></tr></table></div></main>"#).unwrap();
    let mut styles = Styles::default();
    let mut cache = rook_layout::ScrollMeasurements::default();
    let check =
        |doc: &Document, styles: &mut Styles, cache: &mut rook_layout::ScrollMeasurements| {
            assert!(!cache.is_current(doc, styles));
            let count = cache.measure(doc, styles, &BTreeMap::new()).unwrap();
            assert!(cache.is_current(doc, styles));
            let scene = build(doc, styles).unwrap();
            assert_eq!(count, scene.shaped_bytes);
            let view = View::new(&scene, doc, styles, &BTreeMap::new()).unwrap();
            for (&id, c) in &view.scroll_boxes {
                let (m, b) = cache.info(id, id);
                assert_eq!(
                    (m.width, m.height, m.client_width, m.client_height),
                    (c.width, c.height, c.client_width, c.client_height)
                );
                assert_eq!(b, scene.boxes.get(&id).map_or([0.; 4], |v| v.border_widths));
            }
            view.scroll_boxes[&node(doc, "outer")].height
        };
    let first = check(&doc, &mut styles, &mut cache);
    let t = node(&doc, "t");
    doc.set_text(t, &"More text, ffi AV café “hello” ".repeat(15))
        .unwrap();
    let second = check(&doc, &mut styles, &mut cache);
    assert!(second > first);
    doc.set_attr(
        t,
        "style",
        "font-size:25px;font-weight:bold;font-kerning:none;direction:rtl",
    )
    .unwrap();
    let third = check(&doc, &mut styles, &mut cache);
    assert!(third > second);
    styles
        .set_environment(
            &mut doc,
            rook_css::Environment {
                width: 500,
                height: 720,
            },
        )
        .unwrap();
    assert!(check(&doc, &mut styles, &mut cache) > third);
    let other = Document::parse("<main id=outer style='height:38px'>x</main>").unwrap();
    assert_eq!(check(&other, &mut styles, &mut cache), 38.);
}

#[test]
fn collapsed_text_keeps_preserved_boundaries_and_pre_line_breaks() {
    let d = Document::parse("<div>A   B\tC <span>  D </span> E<span style='white-space:pre'>  F </span> G<span style='white-space:pre-line'> H  \n  I  J </span>K</div>").unwrap();
    let s = build(&d, &mut Styles::default()).unwrap();
    let text: String = s.text.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(text, "A B C D E  F  G HI J K");
    assert!(s.text.last().unwrap().baseline > s.text.first().unwrap().baseline);
}

#[test]
fn shared_edges_resolve_against_each_containing_block() {
    let d=Document::parse("<style>body{margin:0}.child{padding:10%;margin:5%;border:2px solid}</style><div style='width:100px'><div id=a class=child></div></div><div style='width:200px'><div id=b class=child></div></div>").unwrap();
    let scene = build(&d, &mut Styles::default()).unwrap();
    for (id, width) in [("a", 100.), ("b", 200.)] {
        let b = scene.boxes[&node(&d, id)];
        assert_eq!(b.content.x, width * 0.15 + 2.);
        assert_eq!(b.content.width, width * 0.7 - 4.);
    }
}

#[test]
fn generated_block_boxes_contribute_to_compact_and_full_scroll_ports() {
    let doc = Document::parse(
        r#"<!doctype html><style>
        body{margin:0}#port{width:80px;height:40px;overflow:auto}
        #port::before{display:block;content:"x";height:95px}
        </style><div id=port></div>"#,
    )
    .unwrap();
    let port = node(&doc, "port");
    let mut styles = Styles::default();
    let scene = build(&doc, &mut styles).unwrap();
    assert!(scene.boxes.keys().any(|&id| id >= rook_dom::MAX_NODES));
    let view = View::new(&scene, &doc, &mut styles, &BTreeMap::new()).unwrap();
    let full = view.scroll_boxes[&port];
    let mut measurements = rook_layout::ScrollMeasurements::default();
    measurements
        .measure(&doc, &mut styles, &BTreeMap::new())
        .unwrap();
    let compact = measurements.info(port, port).0;
    assert_eq!((full.height, full.client_height), (95., 40.));
    assert_eq!(
        (compact.height, compact.client_height),
        (full.height, full.client_height)
    );
}

#[test]
fn scroll_projection_preserves_container_relative_margins_and_obeys_its_deadline() {
    let doc = Document::parse(
        "<style>body{margin:0}.port{height:40px;overflow:auto}.contents{display:contents}
        .child{width:240px;height:90px;margin-right:10%;margin-bottom:10px}</style>
        <div id=a class=port style='width:100px'><div class=contents><div class=child></div></div></div>
        <div id=b class=port style='width:200px'><div class=child></div></div>",
    )
    .unwrap();
    let mut styles = Styles::default();
    let scene = build(&doc, &mut styles).unwrap();
    let images = BTreeMap::new();
    let mut measurements = rook_layout::ScrollMeasurements::default();
    measurements.measure(&doc, &mut styles, &images).unwrap();
    let offsets = BTreeMap::new();
    assert_eq!(
        View::new_with_deadline(
            &scene,
            &doc,
            &mut styles,
            &offsets,
            Some(std::time::Instant::now()),
        )
        .unwrap_err(),
        "execution deadline exceeded"
    );
    let view = View::new(&scene, &doc, &mut styles, &offsets).unwrap();
    for (id, width) in [("a", 250.), ("b", 260.)] {
        let port = node(&doc, id);
        let full = view.scroll_boxes[&port];
        let compact = measurements.info(port, port).0;
        assert_eq!((full.width, full.height), (width, 100.));
        assert_eq!((compact.width, compact.height), (width, 100.));
    }
}
