use rook_dom::{Document, Styles};
use rook_layout::{build, raster, view::View};
use std::collections::BTreeMap;
fn pixel(html: &str, x: usize, y: usize) -> [u8; 4] {
    let d = Document::parse(html).unwrap();
    let mut s = Styles::default();
    let scene = build(&d, &mut s).unwrap();
    let p = rook_image::decode(&raster::render(&scene, &d, &mut s).unwrap(), "image/png").unwrap();
    p.rgba[(y * p.width as usize + x) * 4..][..4]
        .try_into()
        .unwrap()
}
#[test]
fn opacity_composites_the_group_once_and_root_canvas_is_included() {
    let html = "<style>body{margin:0}div{width:80px;height:80px;background-color:red;opacity:.5}span{display:block;width:40px;height:40px;background-color:blue}</style><div><span></span></div>";
    let a = pixel(html, 10, 10);
    let b = pixel(html, 60, 60);
    assert!(a[0].abs_diff(128) <= 1 && a[1].abs_diff(128) <= 1 && a[2] == 255);
    assert!(b[0] == 255 && b[1].abs_diff(128) <= 1 && b[2].abs_diff(128) <= 1);
    let p = pixel(
        "<style>html{background-color:red;opacity:.5}body{margin:0}</style>",
        20,
        20,
    );
    assert!(p[0] == 255 && p[1].abs_diff(128) <= 1 && p[2].abs_diff(128) <= 1);
}
#[test]
fn svg_css_cascade_use_and_current_color_are_native() {
    let html = "<style>body{margin:0}use{fill:currentColor;color:blue}#b{fill:red}</style><svg width=120 height=100><defs><rect id=q width=40 height=40 /></defs><use href='#q'/><use id=b href='#q' x=60 /></svg>";
    assert_eq!(pixel(html, 10, 10), [0, 0, 255, 255]);
    assert_eq!(pixel(html, 70, 10), [255, 0, 0, 255]);
}
#[test]
fn svg_hit_follows_actual_fill_holes_strokes_and_dom_paint_order() {
    let mut d=Document::parse("<style>body{margin:0}</style><svg id=r width=160 height=120><path id=a d='M0 0H100V100H0Z M20 20H80V80H20Z' fill='blue' fill-rule='evenodd'/><rect id=b x=5 y=5 width=10 height=10 fill=red /></svg>").unwrap();
    let mut s = Styles::default();
    let ids = |d: &Document, id: &str| d.query(0, &format!("#{id}")).unwrap()[0];
    let root = ids(&d, "r");
    let a = ids(&d, "a");
    let b = ids(&d, "b");
    let scene = build(&d, &mut s).unwrap();
    let v = View::new(&scene, &d, &mut s, &BTreeMap::new()).unwrap();
    assert_eq!(v.hit(&scene, 50., 50.), Some(root));
    assert_eq!(v.hit(&scene, 10., 10.), Some(b));
    d.append(root, a).unwrap();
    let scene = build(&d, &mut s).unwrap();
    let v = View::new(&scene, &d, &mut s, &BTreeMap::new()).unwrap();
    assert_eq!(v.hit(&scene, 10., 10.), Some(a));
}
#[test]
fn svg_references_paths_and_layers_have_own_resource_guards() {
    for (html, error) in [
        (
            "<svg><defs><g id=q><use href='#q'/></g></defs><use href='#q'/></svg>",
            "cycle",
        ),
        (
            "<svg><use href='https://example.invalid/x.svg#q'/></svg>",
            "external use",
        ),
        (
            "<svg transform='translate(1)'><rect width=1 height=1/></svg>",
            "root transform",
        ),
    ] {
        let d = Document::parse(html).unwrap();
        assert!(
            build(&d, &mut Styles::default())
                .unwrap_err()
                .contains(error)
        );
    }
    let html = format!(
        "{}x{}",
        "<div style='opacity:.5'>".repeat(10),
        "</div>".repeat(10)
    );
    let d = Document::parse(&html).unwrap();
    let mut s = Styles::default();
    let scene = build(&d, &mut s).unwrap();
    assert!(
        raster::render(&scene, &d, &mut s)
            .unwrap_err()
            .contains("layer budget")
    );
}

#[test]
fn svg_gradient_reuses_local_stops_and_checks_reference_limits() {
    let html = "<style>body{margin:0}</style><svg width='100' height='60'>\
        <defs><linearGradient id='stops'><stop offset='0' stop-color='red'/>\
        <stop offset='1' stop-color='blue'/></linearGradient>\
        <linearGradient id='paint' href='#stops'/></defs>\
        <rect width='100' height='40' fill='url(#paint)'/>\
        <rect y='40' width='100' height='20' fill='url(#missing) lime'/></svg>";
    let left = pixel(html, 10, 20);
    let right = pixel(html, 90, 20);
    assert!(left[0] > 220 && left[2] < 35, "{left:?}");
    assert!(right[0] < 35 && right[2] > 220, "{right:?}");
    assert_eq!(pixel(html, 20, 50), [0, 255, 0, 255]);

    let cycle = Document::parse(
        "<svg><defs><linearGradient id='a' href='#b'/>\
        <linearGradient id='b' href='#a'/></defs>\
        <rect width='10' height='10' fill='url(#a)'/></svg>",
    )
    .unwrap();
    assert!(
        build(&cycle, &mut Styles::default())
            .unwrap_err()
            .contains("gradient reference cycle")
    );
}

#[test]
fn svg_clip_changes_hit_coverage_and_svg_mask_changes_pixels() {
    let html = "<style>body{margin:0}</style><svg id='root' width='160' height='80'>\
        <defs><clipPath id='clip'><path clip-rule='evenodd' d='M0 0H80V80H0Z M20 20H60V60H20Z'/></clipPath>\
        <mask id='fade'><rect x='80' width='40' height='80' fill='white'/>\
        <rect x='120' width='40' height='80' fill='black'/></mask></defs>\
        <g clip-path='url(#clip)'><rect id='clipped' width='80' height='80' fill='red'/></g>\
        <rect id='masked' x='80' width='80' height='80' fill='blue' mask='url(#fade)'/></svg>";
    assert_eq!(pixel(html, 10, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(html, 40, 40), [255, 255, 255, 255]);
    assert_eq!(pixel(html, 100, 40), [0, 0, 255, 255]);
    assert_eq!(pixel(html, 140, 40), [255, 255, 255, 255]);

    let d = Document::parse(html).unwrap();
    let mut s = Styles::default();
    let scene = build(&d, &mut s).unwrap();
    let v = View::new(&scene, &d, &mut s, &BTreeMap::new()).unwrap();
    let id = |selector| d.query(0, selector).unwrap()[0];
    assert_eq!(v.hit(&scene, 10., 10.), Some(id("#clipped")));
    assert_eq!(v.hit(&scene, 40., 40.), Some(id("#root")));
    assert_eq!(v.hit(&scene, 140., 40.), Some(id("#masked")));
}
