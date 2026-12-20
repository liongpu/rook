use rook_dom::{Document, Styles};
use rook_layout::{build, raster};
fn png(html: &str) -> Result<rook_image::Bitmap, String> {
    let d = Document::parse(html)?;
    let mut s = Styles::default();
    let scene = build(&d, &mut s)?;
    rook_image::decode(&raster::render(&scene, &d, &mut s)?, "image/png")
}
#[test]
fn paints_actual_opaque_backgrounds_without_svg_or_os() {
    let p=png("<style>body{margin:0;background-color:white}div{width:80px;height:40px;background-color:rgb(255,64,0)}</style><div></div>").unwrap();
    assert_eq!(&p.rgba[..4], &[255, 64, 0, 255]);
    let at = (40 * p.width) as usize * 4;
    assert_eq!(&p.rgba[at..at + 4], &[255, 255, 255, 255]);
}
#[test]
fn opacity_zero_subtree_and_revealed_visibility_are_native() {
    let p=png("<style>body{margin:0}div{height:40px;background-color:red;opacity:0}span{display:block;height:20px;background-color:blue}</style><div><span>Hidden</span></div>").unwrap();
    assert!(
        p.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [255, 255, 255, 255])
    );
    let p=png("<style>body{margin:0}div{visibility:hidden}span{visibility:visible;display:block;width:20px;height:20px;background-color:blue}</style><div><span></span></div>").unwrap();
    assert_eq!(&p.rgba[..4], &[0, 0, 255, 255]);
}
#[test]
fn paint_work_and_unimplemented_modes_fail_explicitly() {
    let p=png("<style>body{margin:0}div{width:40px;height:40px;background-color:red;opacity:.5}</style><div></div>").unwrap();
    assert!(p.rgba[0] == 255 && p.rgba[1].abs_diff(128) <= 1 && p.rgba[2].abs_diff(128) <= 1);
    let html = format!(
        "<style>body{{margin:0}}div{{width:1280px;height:720px;margin-bottom:-720px;background-color:red}}</style>{}",
        "<div></div>".repeat(80)
    );
    let d = Document::parse(&html).unwrap();
    let mut s = Styles::default();
    let scene = build(&d, &mut s).unwrap();
    assert!(
        raster::render(&scene, &d, &mut s)
            .unwrap_err()
            .contains("pixel work budget")
    );
}

#[test]
fn shadow_slot_visibility_matches_layout_hits_and_paint() {
    let mut doc = Document::parse(r#"<!doctype html>
        <style>
            body { margin: 0; background-color: white }
            #panel { width: 40px; height: 40px; background-color: red }
            #after { width: 40px; height: 40px; background-color: blue }
            #undistributed { width: 40px; height: 40px; background-color: green }
        </style>
        <x-menu><template shadowrootmode=closed><style>
            :host { display: flex; flex-direction: column }
            :host(:not(:focus-within)) > slot[name=panel] { display: none }
        </style><slot name=button></slot><slot name=panel></slot></template><button id=trigger slot=button>Menu</button><div id=panel slot=panel></div><div id=undistributed slot=missing></div></x-menu>
        <div id=after></div>
    "#).unwrap();
    let mut styles = Styles::default();
    let trigger = doc.find_id("trigger").unwrap();
    let panel = doc.find_id("panel").unwrap();
    let after = doc.find_id("after").unwrap();
    let undistributed = doc.find_id("undistributed").unwrap();

    let closed = build(&doc, &mut styles).unwrap();
    let point = (5., closed.boxes[&after].border.y.floor() + 2.);
    assert!(closed.boxes.contains_key(&trigger));
    assert!(!closed.rects.contains_key(&panel));
    assert!(!closed.rects.contains_key(&undistributed));
    let closed_view =
        rook_layout::view::View::new(&closed, &doc, &mut styles, &Default::default()).unwrap();
    assert_eq!(closed_view.hit(&closed, point.0, point.1), Some(after));

    doc.set_focus(Some(trigger)).unwrap();
    let open = build(&doc, &mut styles).unwrap();
    assert_eq!(
        open.boxes[&after].border.y,
        closed.boxes[&after].border.y + 40.
    );
    let view = rook_layout::view::View::new(&open, &doc, &mut styles, &Default::default()).unwrap();
    assert_eq!(view.hit(&open, point.0, point.1), Some(panel));
    let bitmap = rook_image::decode(
        &raster::render(&open, &doc, &mut styles).unwrap(),
        "image/png",
    )
    .unwrap();
    let pixel = (point.1 as usize * bitmap.width as usize + point.0 as usize) * 4;
    assert_eq!(&bitmap.rgba[pixel..pixel + 4], &[255, 0, 0, 255]);
}

#[test]
fn paints_patterned_box_and_inline_edges() {
    let p = png("<style>body{margin:0}div{width:16px;height:8px;border-bottom:1px dotted black;border-right:1px dashed red;border-top:3px double blue}abbr{border-bottom:1px dotted black}</style><div></div><abbr>CSS</abbr>").unwrap();
    let at = |x: usize, y: usize| {
        let i = (y * p.width as usize + x) * 4;
        &p.rgba[i..i + 3]
    };
    for x in 0..16 {
        assert_eq!(at(x, 11), if x % 2 == 0 { &[0; 3] } else { &[255; 3] });
    }
    assert_eq!(at(16, 4), &[255, 0, 0]);
    assert_eq!(at(16, 7), &[255; 3]);
    assert_eq!(at(5, 0), &[0, 0, 255]);
    assert_eq!(at(5, 1), &[255; 3]);
    assert_eq!(at(5, 2), &[0, 0, 255]);
}
