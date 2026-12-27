use rook_dom::{Document, Styles};
use rook_layout::{Scene, build, view::View};
use std::collections::BTreeMap;

fn marker(scene: &Scene, id: usize) -> &str {
    let run = scene.text.iter().find(|run| run.node == id).unwrap();
    assert_eq!(
        run.glyphs.is_empty(),
        matches!(run.text.as_str(), "• " | "◦ " | "▪ ")
    );
    assert!(run.glyphs.iter().all(|glyph| glyph.id != 0), "{}", run.text);
    &run.text
}

#[test]
fn list_styles_cascade_before_marker_layout() {
    let doc = Document::parse("<style>ol { --marker: inside lower-alpha; list-style: var(--marker) } li a { display:inline }</style>\
        <ol start='27'><li id=a><a>one</a></li><li id=b style='list-style-type:decimal-leading-zero' value='-3'>two</li>\
        <li id=c style='list-style:none;list-style-image:url(ignored.png)'>three</li></ol>").unwrap();
    let mut styles = Styles::default();
    let scene = build(&doc, &mut styles).unwrap();
    let id = |selector| doc.query(0, selector).unwrap()[0];
    assert_eq!(marker(&scene, id("#a")), "aa. ");
    assert_eq!(marker(&scene, id("#b")), "-03. ");
    assert!(!scene.text.iter().any(|run| run.node == id("#c")));
}

#[test]
fn generated_markers_follow_rendered_ordinals_without_changing_dom_or_boxes() {
    let mut doc = Document::parse(include_str!(
        "../../../benchmarks/fixtures/list-markers.html"
    ))
    .unwrap();
    let mut styles = Styles::default();
    let id = |doc: &Document, name| doc.query(0, name).unwrap()[0];
    let first = id(&doc, "#first");
    let set = id(&doc, "#set");
    let next = id(&doc, "#next");
    let revision = doc.revision();
    let scene = build(&doc, &mut styles).unwrap();
    for (selector, label) in [
        ("#first", "5. "),
        ("#set", "8. "),
        ("#next", "9. "),
        ("#descending", "2. "),
        ("#one", "1. "),
        ("#roman", "IV. "),
        ("#disc", "• "),
        ("#circle", "◦ "),
        ("#square", "▪ "),
    ] {
        assert_eq!(marker(&scene, id(&doc, selector)), label, "{selector}");
    }
    assert!(!scene.text.iter().any(|run| run.node == id(&doc, "#plain")));
    assert_eq!(doc.revision(), revision);
    assert_eq!(doc.text_content(first).unwrap(), "Five");
    assert_eq!(scene.rects[&first].len(), 1);
    let view = View::new(&scene, &doc, &mut styles, &BTreeMap::new()).unwrap();
    let run = scene.text.iter().find(|run| run.node == first).unwrap();
    assert!(run.x < scene.bounds(first).x);
    assert_eq!(view.hit(&scene, run.x + 2., run.baseline - 4.), Some(first));

    doc.set_attr(set, "value", "-3").unwrap();
    let mutated = build(&doc, &mut styles).unwrap();
    assert_eq!(marker(&mutated, set), "-3. ");
    assert_eq!(marker(&mutated, next), "-2. ");
}
