use rook_dom::{Document, Styles};
use rook_layout::{Scene, build};
fn page(html: &str) -> (Document, Styles, Scene) {
    let doc = Document::parse(&format!(
        "<style>body{{margin:0;font:16px/20px 'Noto Sans'}}{html}"
    ))
    .unwrap();
    let mut styles = Styles::default();
    let scene = build(&doc, &mut styles).unwrap();
    (doc, styles, scene)
}
fn id(d: &Document, s: &str) -> usize {
    d.query(0, s).unwrap()[0]
}
#[test]
fn bordered_flex_items_use_frame_content_and_border_boxes() {
    let (d, _, scene) = page(
        "</style><div id=container style='display:flex;width:200px;height:60px;border:4px solid black;gap:6px'><iframe id=f width=50 height=20 frameborder=0 style='border:2px solid blue'></iframe><div id=sibling style='width:30px;height:12px;border:1px solid red'></div></div>",
    );
    let frame = scene.boxes[&id(&d, "#f")];
    assert_eq!(
        [
            frame.border.x,
            frame.border.y,
            frame.border.width,
            frame.border.height
        ],
        [4., 4., 54., 24.]
    );
    assert_eq!(
        [
            frame.content.x,
            frame.content.y,
            frame.content.width,
            frame.content.height
        ],
        [6., 6., 50., 20.]
    );
    let sibling = scene.bounds(id(&d, "#sibling"));
    assert_eq!(
        [sibling.x, sibling.y, sibling.width, sibling.height],
        [64., 4., 32., 14.]
    );
}
#[test]
fn physical_box_model_percentages_and_auto_margins() {
    let (d, _, s) =
        page("</style><div id=x style='width:50%;height:30px;padding:10px;margin:5px auto'></div>");
    let r = s.bounds(id(&d, "#x"));
    assert_eq!([r.x, r.y, r.width, r.height], [310., 5., 660., 50.]);
    assert_eq!(s.boxes[&id(&d, "#x")].content.width, 640.);
    let (d, _, s) = page(
        "</style><div id=x style='width:200px;height:100px;box-sizing:border-box;padding:10%'></div>",
    );
    let r = s.bounds(id(&d, "#x"));
    assert_eq!(r.width, 256.);
    assert_eq!(r.height, 256.);

    let (d, _, s) = page(concat!(
        ".child{width:calc(50% + 10px);min-width:25%;max-width:145px;",
        "height:50%;min-height:60px;max-height:80px}</style>",
        "<div style='width:200px;height:100px'><div id=a class=child></div></div>",
        "<div style='width:320px;height:200px'><div id=b class=child></div></div>",
    ));
    let a = s.bounds(id(&d, "#a"));
    let b = s.bounds(id(&d, "#b"));
    assert_eq!((a.width, a.height), (110., 60.));
    assert_eq!((b.width, b.height), (145., 80.));
}
#[test]
fn margins_collapse_through_parents_and_adjoining_siblings() {
    let (d, _, s) = page(
        "</style><div id=a style='height:20px;margin-bottom:30px'></div><div id=b style='height:10px;margin-top:-5px'></div><div id=p style='margin:8px'><div id=c style='height:10px;margin:16px 0'></div></div>",
    );
    assert_eq!(s.bounds(id(&d, "#b")).y, 45.);
    assert_eq!(s.bounds(id(&d, "#p")).y, 71.);
    assert_eq!(s.bounds(id(&d, "#p")).height, 10.);
    assert_eq!(s.bounds(id(&d, "#c")).y, 71.);
}
#[test]
fn font_advances_drive_wrapping_inline_fragments_and_baselines() {
    let (d, _, s) =
        page("</style><div id=x style='width:70px'><span id=s>Hello world</span></div>");
    assert_eq!(s.bounds(id(&d, "#x")).height, 40.);
    assert_eq!(s.rects[&id(&d, "#s")].len(), 2);
    assert!(
        s.text
            .iter()
            .all(|t| !t.glyphs.is_empty() && t.baseline > 0.)
    );
    let (d, _, s) = page("</style><div><span id=a>WWW</span><span id=b>iii</span></div>");
    assert!(s.bounds(id(&d, "#a")).width > s.bounds(id(&d, "#b")).width * 3.);
}
#[test]
fn inline_decoration_changes_wrap_without_creating_glyphs_or_taller_lines() {
    let (d, _, scene) = page(
        "</style><div id=host style='width:100px'><span id=chip style='border:2px solid red;padding:5px 10px'>Hello world</span></div>",
    );
    let host = scene.bounds(id(&d, "#host"));
    let chip = &scene.rects[&id(&d, "#chip")];
    assert_eq!(host.height, 40.);
    assert_eq!(chip.len(), 2);
    assert_eq!(chip[1].y - chip[0].y, 20.);
    assert_eq!(scene.text.len(), 2);
    assert_eq!(
        (scene.text[0].text.as_str(), scene.text[1].text.as_str()),
        ("Hello", "world")
    );
    assert_eq!((scene.text[0].x, scene.text[1].x), (12., 0.));
}

#[test]
fn text_case_mapping_changes_glyphs_and_intrinsic_width_without_changing_dom() {
    let (doc, _, scene) = page(concat!(
        "</style><div><span id=upper style='display:inline-block;text-transform:uppercase'>Straße</span>",
        "<span id=literal style='display:inline-block'>STRASSE</span></div>",
        "<div style='text-transform:capitalize'><span style='border-left:1px solid'>al</span>pha mIxEd</div>",
        "<div lang=tr style='text-transform:lowercase'>I İ İ</div>",
    ));
    let upper = id(&doc, "#upper");
    let literal = id(&doc, "#literal");
    let node = doc.node(upper).unwrap().children[0];
    assert!(
        matches!(&doc.node(node).unwrap().kind, rook_dom::Kind::Text(value) if value == "Straße")
    );
    assert_eq!(scene.bounds(upper).width, scene.bounds(literal).width);
    let runs = scene
        .text
        .iter()
        .map(|run| run.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(runs, ["STRASSE", "STRASSE", "Al", "pha MIxEd", "ı i i"]);
}

#[test]
fn text_case_mapping_budgets_context_sensitive_work() {
    let marks = "\u{0301}".repeat(3200);
    let source = format!("<p lang=el style='text-transform:uppercase'>α{marks}</p>");
    let doc = Document::parse(&source).unwrap();
    assert_eq!(
        build(&doc, &mut Styles::default()).unwrap_err(),
        "layout work budget exceeded"
    );
}
#[test]
fn immutable_scene_recomputes_for_native_revision_and_viewport() {
    let (mut d, mut styles, old) = page("</style><div id=x style='width:50%;height:10px'></div>");
    let x = id(&d, "#x");
    d.set_attr(x, "style", "width:25%;height:30px").unwrap();
    assert_eq!(old.bounds(x).width, 640.);
    assert_eq!(build(&d, &mut styles).unwrap().bounds(x).width, 320.);
    styles
        .set_environment(
            &mut d,
            rook_css::Environment {
                width: 800,
                height: 600,
            },
        )
        .unwrap();
    assert_eq!(build(&d, &mut styles).unwrap().bounds(x).width, 200.);
}
#[test]
fn unsupported_layout_is_explicit_and_display_none_is_not_laid_out() {
    let d = Document::parse("<div style='display:table-cell'>Text</div>").unwrap();
    assert!(
        build(&d, &mut Styles::default())
            .unwrap_err()
            .contains("NotSupportedError")
    );
    let (d, _, s) =
        page("</style><div id=x style='display:none'><div style='display:grid'>Hidden</div></div>");
    assert!(!s.rects.contains_key(&id(&d, "#x")));
}
#[test]
fn nested_inline_fragments_resume_after_in_flow_blocks() {
    let (d, _, s) = page(
        "</style><div id=host style='width:200px;padding:1px 0;text-align:right;font-size:0;line-height:0'><span id=owner><span style='text-align:left'><i id=before style='display:inline-block;width:20px;height:10px'></i> <i id=a style='display:block;width:50%;height:12px;margin:4px 0 6px'></i> <i id=b style='display:block;width:50%;height:12px;margin:8px 0 0'></i> <i id=after style='display:inline-block;width:20px;height:10px'></i></span></span></div>",
    );
    let rect = |selector| {
        let r = s.bounds(id(&d, selector));
        [r.x, r.y, r.width, r.height]
    };
    assert_eq!(rect("#host"), [0., 0., 200., 58.]);
    assert_eq!(rect("#before"), [180., 1., 20., 10.]);
    assert_eq!(rect("#a"), [0., 15., 100., 12.]);
    assert_eq!(rect("#b"), [0., 35., 100., 12.]);
    assert_eq!(rect("#after"), [180., 47., 20., 10.]);
    let owner = id(&d, "#owner");
    assert_eq!(s.rects[&owner].len(), 5);
    assert_eq!(s.hit(110., 20.), Some(id(&d, "#host")));
    assert_eq!(s.hit(10., 20.), Some(id(&d, "#a")));
}
#[test]
fn block_inside_inline_contributes_to_atomic_intrinsic_size() {
    let (d, _, s) = page(
        "</style><div style='width:100px'><span id=atomic style='display:inline-block'><span id=owner><div id=block style='width:65px;height:16px;margin:4px 0'></div></span></span></div>",
    );
    let atomic = s.bounds(id(&d, "#atomic"));
    let block = s.bounds(id(&d, "#block"));
    assert_eq!((atomic.width, atomic.height), (65., 24.));
    assert_eq!(
        (block.y - atomic.y, block.width, block.height),
        (4., 65., 16.)
    );
    assert_eq!(s.rects[&id(&d, "#owner")].len(), 3);
}
#[test]
fn malformed_native_flow_smoke_retains_finite_bounded_scenes() {
    let chunks = [
        "a",
        "سلام",
        "a\u{0301}",
        "&amp;",
        " ",
        "<span>",
        "<span style='display:inline-block'>",
        "</span>",
        "<b>",
        "</b>",
        "<br>",
        "<div>",
        "</div>",
    ];
    let mut seed = 0x726f6f6b_u64;
    let mut successful = 0;
    for n in 0..1000 {
        let mut html = String::from(
            "<style>body{font:16px/20px 'Noto Sans';margin:0}div{width:120px}</style>",
        );
        for _ in 0..n % 30 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            html.push_str(chunks[(seed >> 32) as usize % chunks.len()]);
        }
        let doc = Document::parse(&html).unwrap();
        match build(&doc, &mut Styles::default()) {
            Ok(s) => {
                successful += 1;
                assert!(s.retained_bytes() <= 16 * 1024 * 1024);
                for r in s.rects.values().flatten() {
                    assert!(
                        r.x.is_finite()
                            && r.y.is_finite()
                            && r.width.is_finite()
                            && r.height.is_finite()
                    );
                    assert!(r.width >= 0. && r.height >= 0.);
                }
            }
            Err(e) => assert!(
                e.starts_with("NotSupportedError:")
                    || e.contains("limit exceeded")
                    || e.contains("budget exceeded"),
                "{e}"
            ),
        }
    }
    assert!(successful > 500);
}

#[test]
fn atomic_boxes_wrap_and_align_their_margin_box_baselines() {
    let (d, _, s) = page(
        "</style><div id=p style='width:100px;font-size:0;line-height:0'><span id=a style='display:inline-block;width:60px;height:20px'></span><span id=b style='display:inline-block;width:60px;height:10px'></span></div>",
    );
    assert_eq!(s.bounds(id(&d, "#a")).y, 0.);
    assert_eq!(s.bounds(id(&d, "#b")).y, 20.);
    assert_eq!(s.bounds(id(&d, "#p")).height, 30.);
    let (d, _, s) = page(
        "</style><div id=p style='width:200px;font-size:0;line-height:0'><span id=a style='display:inline-block;width:60px;height:20px'></span><span id=b style='display:inline-block;width:60px;height:10px'></span></div>",
    );
    assert_eq!(s.bounds(id(&d, "#b")).x, 60.);
    assert_eq!(s.bounds(id(&d, "#b")).y, 10.);
    assert_eq!(s.bounds(id(&d, "#p")).height, 20.);
}
#[test]
fn intrinsic_sizes_include_block_children_and_contain_their_margins() {
    let (d, _, s) = page(
        "</style><span id=a style='display:inline-block;padding:5px'><div id=c style='width:90px;height:10px;margin:7px 3px'></div><div style='width:40px;height:20px'></div></span>",
    );
    assert_eq!(s.bounds(id(&d, "#a")).width, 106.);
    assert_eq!(s.bounds(id(&d, "#c")).y - s.bounds(id(&d, "#a")).y, 12.);
    assert_eq!(s.bounds(id(&d, "#a")).height, 54.);
}
#[test]
fn nested_intrinsic_size_cache_avoids_repeated_text_shaping() {
    let html = format!(
        "</style>{}x{}",
        "<span style='display:inline-block;padding:1px'>".repeat(100),
        "</span>".repeat(100)
    );
    let (_, _, s) = page(&html);
    assert_eq!(s.text.len(), 1);
    assert!(s.shaped_bytes < 100, "{}", s.shaped_bytes);
    assert!(s.retained_bytes() < 100_000);
}

#[test]
fn inherited_features_reach_advance_layout_and_the_glyph_runs() {
    let (doc, _, scene) = page(concat!(
        "</style><div><span id=default>AV</span><span id=disabled style='font-kerning:none'>AV</span>",
        r#"<span style='font-kerning:none;font-feature-settings:"kern" 0,"kern" 1'>"#,
        "<span id=explicit>AV</span></span></div>",
        r#"<div>ffi</div><div><span style='font-feature-settings:"liga" 0'>ffi</span></div>"#
    ));
    let width = |selector| scene.bounds(id(&doc, selector)).width;
    assert!(width("#disabled") > width("#default"));
    assert_eq!(width("#default"), width("#explicit"));

    let runs: Vec<_> = scene.text.iter().filter(|run| run.text == "ffi").collect();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].glyphs.len(), 1);
    assert_eq!(runs[1].glyphs.len(), 3);
}
