use rook_dom::{Document, LayoutCascade, Styles};
fn value(doc: &Document, styles: &mut Styles, id: usize, name: &str) -> String {
    styles
        .computed(doc, id)
        .unwrap()
        .values
        .get(name)
        .cloned()
        .unwrap_or_default()
}

#[test]
fn large_document_resolves_selective_stylesheet_chains() {
    use std::fmt::Write as _;

    let mut html = String::from("<!doctype html><style>");
    for index in 1..=250 {
        write!(
            html,
            ".content :is(.entry > #selected)#selected{{--last:{index}px}} \
             .content .absent-{index} #other{{--last:900px}}"
        )
        .unwrap();
    }
    html.push_str("</style><main class=content>");
    html.push_str(&"<i></i>".repeat(7_000));
    html.push_str("<section class=entry><div id=selected></div><div id=other></div></section>");
    let doc = Document::parse(&html).unwrap();
    let selected = doc.find_id("selected").unwrap();
    let other = doc.find_id("other").unwrap();
    let mut styles = Styles::default();

    assert_eq!(value(&doc, &mut styles, selected, "--last"), "250px");
    assert_eq!(value(&doc, &mut styles, other, "--last"), "");
}

#[test]
fn broad_stylesheet_chains_keep_the_work_limit() {
    let mut html = String::from("<!doctype html><style>");
    html.push_str(&"i i{color:red}".repeat(350));
    html.push_str("</style><main id=target>");
    html.push_str(&"<i></i>".repeat(7_000));
    let doc = Document::parse(&html).unwrap();
    let target = doc.find_id("target").unwrap();

    assert_eq!(
        Styles::default()
            .computed_property(&doc, target, "color")
            .unwrap_err(),
        "selector work limit exceeded"
    );
}

#[test]
fn expired_style_rebuild_can_retry_after_the_command_ends() {
    let mut doc = Document::parse(
        "<style>.before p{width:42px}.after p{width:84px}</style>\
         <main id=parent class=before><p id=target></p></main>",
    )
    .unwrap();
    let parent = doc.find_id("parent").unwrap();
    let target = doc.find_id("target").unwrap();
    let mut styles = Styles::default();
    assert_eq!(value(&doc, &mut styles, target, "width"), "42px");

    doc.set_attr(parent, "class", "after").unwrap();
    styles.set_execution_deadline(Some(std::time::Instant::now()));
    assert_eq!(
        styles.computed_property(&doc, target, "width").unwrap_err(),
        "execution deadline exceeded"
    );
    styles.set_execution_deadline(None);
    assert_eq!(value(&doc, &mut styles, target, "width"), "84px");
}

#[test]
fn cascade_priority_specificity_groups_and_inheritance() {
    let doc=Document::parse("<style>:RoOt {--main: #123456;color:red;font-size:20px} div {color:blue!important} #x{color:green} .a{padding:2em 1px} p,#x{margin:3px}</style><div id=x class=a style='color:purple;font-size:50%'><p id=y>Text</p></div>").unwrap();
    let x = doc.query(0, "#x").unwrap()[0];
    let y = doc.query(0, "#y").unwrap()[0];
    let mut styles = Styles::default();
    assert_eq!(value(&doc, &mut styles, x, "color"), "rgb(0, 0, 255)");
    assert_eq!(value(&doc, &mut styles, x, "padding-top"), "20px");
    assert_eq!(value(&doc, &mut styles, y, "font-size"), "10px");
    assert_eq!(value(&doc, &mut styles, y, "--main"), "#123456");
    assert_eq!(value(&doc, &mut styles, x, "margin-left"), "3px");
}

#[test]
fn repeated_structural_selectors_use_live_matches_in_each_tree() {
    let mut doc = Document::parse(
        "<!doctype html><style>.zone span{margin-left:7px}</style>\
         <style>.zone span{margin-left:21px}</style>\
         <div class=zone id=light-parent><span id=light></span></div><div id=host></div>",
    )
    .unwrap();
    let light = doc.find_id("light").unwrap();
    let parent = doc.find_id("light-parent").unwrap();
    let host = doc.find_id("host").unwrap();
    let shadow = doc.attach_shadow(host, rook_dom::ShadowMode::Open).unwrap();
    let wrapper = doc.element("div").unwrap();
    doc.set_attr(wrapper, "class", "zone").unwrap();
    let span = doc.element("span").unwrap();
    doc.append(wrapper, span).unwrap();
    doc.append(shadow, wrapper).unwrap();
    for source in [
        ".zone span{margin-left:28px}",
        ".zone span{margin-left:33px}",
    ] {
        let sheet = doc.element("style").unwrap();
        let text = doc.text(source).unwrap();
        doc.append(sheet, text).unwrap();
        doc.append(shadow, sheet).unwrap();
    }

    let mut styles = Styles::default();
    assert_eq!(value(&doc, &mut styles, light, "margin-left"), "21px");
    assert_eq!(value(&doc, &mut styles, span, "margin-left"), "33px");
    doc.set_attr(parent, "class", "new").unwrap();
    assert_eq!(value(&doc, &mut styles, light, "margin-left"), "0px");
    assert_eq!(value(&doc, &mut styles, span, "margin-left"), "33px");
}

#[test]
fn layout_reuse_keeps_rule_ordinals_when_a_selector_starts_matching() {
    let mut doc = Document::parse(
        "<style>.new{color:red}.old{color:blue}</style><main><div id=a></div><div id=b class=old></div></main>",
    )
    .unwrap();
    let a = doc.find_id("a").unwrap();
    let b = doc.find_id("b").unwrap();
    let mut styles = Styles::default();
    let mut layout = LayoutCascade::default();
    let color = |styles: &mut Styles, doc: &Document, id, layout: &mut LayoutCascade| {
        styles.layout_properties(doc, id, layout).unwrap().values()["color"].clone()
    };

    assert_eq!(color(&mut styles, &doc, b, &mut layout), "rgb(0, 0, 255)");
    layout.finish_measurement();
    doc.set_attr(a, "class", "new").unwrap();
    assert_eq!(color(&mut styles, &doc, a, &mut layout), "rgb(255, 0, 0)");
    assert_eq!(color(&mut styles, &doc, b, &mut layout), "rgb(0, 0, 255)");
}

#[test]
fn variables_cycles_fallback_and_computed_invalidity() {
    let doc=Document::parse("<style>:root {--a:var( --b );--b:var(--a, red);--good:blue} #x {color:green;color:var(--absent);padding:var(--size, 2em 3px);background-color:var(--a, red);border-color:var(--good)}</style><div id=x></div>").unwrap();
    let x = doc.query(0, "#x").unwrap()[0];
    let mut styles = Styles::default();
    assert_eq!(value(&doc, &mut styles, x, "color"), "rgb(0, 0, 0)");
    assert_eq!(value(&doc, &mut styles, x, "padding-top"), "32px");
    assert_eq!(value(&doc, &mut styles, x, "padding-left"), "3px");
    assert_eq!(
        value(&doc, &mut styles, x, "background-color"),
        "rgb(255, 0, 0)"
    );
    assert_eq!(
        value(&doc, &mut styles, x, "border-top-color"),
        "rgb(0, 0, 255)"
    );
    assert_eq!(value(&doc, &mut styles, x, "--a"), "");
}

#[test]
fn custom_properties_invalidate_every_member_of_a_branching_cycle() {
    let doc = Document::parse(
        "<style>:root{--a:var(--b) var(--c);--b:var(--a);--c:var(--b,green);\
         --fallback:var(--c,blue);--self:var(--fallback, var(--self));--good:red}</style>\
         <div id=x style='color:var(--c,red);background-color:var(--fallback)'></div>",
    )
    .unwrap();
    let x = doc.query(0, "#x").unwrap()[0];
    let mut styles = Styles::default();
    let computed = styles.computed(&doc, x).unwrap();
    for name in ["--a", "--b", "--c", "--self"] {
        assert!(!computed.values.contains_key(name), "{name}");
    }
    assert_eq!(computed.values["--fallback"], "blue");
    assert_eq!(computed.values["--good"], "red");
    assert_eq!(computed.values["color"], "rgb(255, 0, 0)");
    assert_eq!(computed.values["background-color"], "rgb(0, 0, 255)");
}

#[test]
fn custom_properties_resolve_long_chains_before_inheritance() {
    let mut html = String::from("<style>:root{--Alias:var(--v000);--v900:12px;");
    for index in 0..900 {
        use std::fmt::Write;
        write!(&mut html, "--v{index:03}:var(--v{:03});", index + 1).unwrap();
    }
    html.push_str("}</style><div id=x style='--v900:20px;--v000:initial;width:var(--Alias);height:var(--v000,10px)'></div>");
    let mut doc = Document::parse(&html).unwrap();
    let x = doc.query(0, "#x").unwrap()[0];
    let mut styles = Styles::default();
    let computed = styles.computed(&doc, x).unwrap();
    assert_eq!(computed.values["--Alias"], "12px");
    assert_eq!(computed.values["--v900"], "20px");
    assert!(!computed.values.contains_key("--v000"));
    assert_eq!(computed.values["width"], "12px");
    assert_eq!(computed.values["height"], "10px");
    assert_eq!(
        styles.computed_property(&doc, x, "--Alias").unwrap(),
        "12px"
    );
    assert_eq!(styles.computed_property(&doc, x, "--alias").unwrap(), "");
    assert!(
        !styles
            .computed_properties(&doc, x)
            .unwrap()
            .contains_key("--Alias")
    );
    doc.set_attr(x, "style", "--Alias:4px;width:var(--Alias)")
        .unwrap();
    assert_eq!(styles.computed_property(&doc, x, "width").unwrap(), "4px");
}
#[test]
fn revision_document_identity_and_pending_cssom_state() {
    let mut doc = Document::parse("<div id=x style='--m:2px'></div>").unwrap();
    let x = doc.query(0, "#x").unwrap()[0];
    let mut styles = Styles::default();
    let mut d = styles.inline(&doc, x).unwrap();
    d.set("margin", "var(--m)", "").unwrap();
    styles.write_inline(&mut doc, x, d).unwrap();
    let mut d = styles.inline(&doc, x).unwrap();
    d.set("margin-top", "1px", "").unwrap();
    styles.write_inline(&mut doc, x, d).unwrap();
    assert_eq!(value(&doc, &mut styles, x, "margin-top"), "1px");
    assert_eq!(value(&doc, &mut styles, x, "margin-right"), "2px");
    let serialized = doc.attr_ns(x, "", "style").unwrap().unwrap().to_owned();
    doc.set_attr(x, "style", &serialized).unwrap();
    assert_eq!(value(&doc, &mut styles, x, "margin-right"), "0px");
    let other = Document::parse("<div id=x style='color:red'></div>").unwrap();
    let x = other.query(0, "#x").unwrap()[0];
    assert_eq!(value(&other, &mut styles, x, "color"), "rgb(255, 0, 0)");
}
#[test]
fn unitless_line_height_and_relative_units_inherit_correctly() {
    let doc=Document::parse("<div style='font-size:20px;line-height:1.5;color:blue'><span id=x style='font-size:2em;margin-top:1rem;background-color:currentColor'></span></div>").unwrap();
    let x = doc.query(0, "#x").unwrap()[0];
    let mut styles = Styles::default();
    assert_eq!(value(&doc, &mut styles, x, "font-size"), "40px");
    assert_eq!(value(&doc, &mut styles, x, "line-height"), "60px");
    assert_eq!(value(&doc, &mut styles, x, "margin-top"), "16px");
    assert_eq!(
        value(&doc, &mut styles, x, "background-color"),
        "rgb(0, 0, 255)"
    );
}

#[test]
fn repeated_cascade_inputs_respect_parent_style_attributes_and_revisions() {
    let source = format!(
        "<style>html{{font-size:20px}}main{{color:red;--accent:blue}}.other{{color:blue;--accent:red}}.token{{color:var(--accent);margin-left:1rem}}.token.special{{color:inherit}}</style><main id=first>{}</main><main class=other><span id=other class=token></span></main>",
        "<span class=token></span>".repeat(380),
    );
    let mut doc = Document::parse(&source).unwrap();
    let children = doc.query(0, "#first > span").unwrap();
    let mut styles = Styles::default();
    for &child in &children {
        assert_eq!(value(&doc, &mut styles, child, "color"), "rgb(0, 0, 255)");
        assert_eq!(value(&doc, &mut styles, child, "margin-left"), "20px");
    }
    let other = doc.find_id("other").unwrap();
    assert_eq!(value(&doc, &mut styles, other, "color"), "rgb(255, 0, 0)");
    doc.set_attr(children[0], "hidden", "").unwrap();
    doc.set_attr(children[1], "class", "token special").unwrap();
    doc.set_attr(children[2], "style", "color:green").unwrap();
    assert_eq!(value(&doc, &mut styles, children[0], "display"), "none");
    assert_eq!(
        value(&doc, &mut styles, children[1], "color"),
        "rgb(255, 0, 0)"
    );
    assert_eq!(
        value(&doc, &mut styles, children[2], "color"),
        "rgb(0, 128, 0)"
    );
    assert_eq!(value(&doc, &mut styles, children[3], "display"), "inline");
    let parent = doc.find_id("first").unwrap();
    doc.set_attr(parent, "style", "--accent:purple").unwrap();
    assert_eq!(
        value(&doc, &mut styles, children[3], "color"),
        "rgb(128, 0, 128)"
    );
    assert_eq!(value(&doc, &mut styles, other, "color"), "rgb(255, 0, 0)");
}

#[test]
fn external_sheet_sources_share_cascade_order_and_invalidate_references() {
    let mut doc = Document::parse(
        "<style>#x{color:green}</style><link rel=stylesheet href=a.css id=l><div id=x></div>",
    )
    .unwrap();
    let x = doc.query(0, "#x").unwrap()[0];
    let l = doc.query(0, "#l").unwrap()[0];
    let mut styles = Styles::default();
    let revision = doc.revision();
    styles
        .set_sheet(
            &mut doc,
            l,
            Some(vec![
                "#x{color:blue;padding:1px}".into(),
                "#x{color:red}".into(),
            ]),
        )
        .unwrap();
    assert!(doc.revision() > revision);
    assert_eq!(value(&doc, &mut styles, x, "color"), "rgb(255, 0, 0)");
    assert_eq!(value(&doc, &mut styles, x, "padding-top"), "1px");
    styles.set_sheet(&mut doc, l, None).unwrap();
    assert_eq!(value(&doc, &mut styles, x, "color"), "rgb(0, 128, 0)");
}

#[test]
fn viewport_change_recomputes_native_media_and_values_without_losing_cssom_state() {
    let mut doc=Document::parse("<style>#x{font-size:10vw;--gap:2px}@media(max-width:600px){#x{color:red}}</style><div id=x></div>").unwrap();
    let x = doc.query(0, "#x").unwrap()[0];
    let mut styles = Styles::default();
    assert_eq!(value(&doc, &mut styles, x, "font-size"), "128px");
    let revision = doc.revision();
    assert!(
        styles
            .set_environment(
                &mut doc,
                rook_css::Environment {
                    width: 500,
                    height: 900
                }
            )
            .unwrap()
    );
    assert!(doc.revision() > revision);
    assert_eq!(value(&doc, &mut styles, x, "font-size"), "50px");
    assert_eq!(value(&doc, &mut styles, x, "color"), "rgb(255, 0, 0)");
    let revision = doc.revision();
    assert!(
        !styles
            .set_environment(
                &mut doc,
                rook_css::Environment {
                    width: 500,
                    height: 900
                }
            )
            .unwrap()
    );
    assert_eq!(doc.revision(), revision);
    assert!(
        styles
            .set_environment(
                &mut doc,
                rook_css::Environment {
                    width: 0,
                    height: 900
                }
            )
            .is_err()
    );
    assert_eq!(value(&doc, &mut styles, x, "font-size"), "50px");
}

#[test]
fn pending_inline_font_cascades_reset_values_and_survives_viewport_recompute() {
    let mut doc=Document::parse("<style>:root{--f:italic small-caps 700 condensed 150%/1.5 serif}#p{font:20px/2 serif;font-kerning:none;font-synthesis:none;font-palette:dark}</style><div id=p><span id=x>Owned</span></div>").unwrap();
    let x = doc.query(0, "#x").unwrap()[0];
    let mut styles = Styles::default();
    let mut d = rook_css::Declarations::default();
    d.set("font", "var(--f)", "").unwrap();
    d.set("font-size", "10vw", "").unwrap();
    styles.write_inline(&mut doc, x, d).unwrap();
    assert_eq!(value(&doc, &mut styles, x, "font-size"), "128px");
    assert_eq!(value(&doc, &mut styles, x, "line-height"), "192px");
    assert_eq!(value(&doc, &mut styles, x, "font-weight"), "700");
    assert_eq!(value(&doc, &mut styles, x, "font-stretch"), "75%");
    assert_eq!(
        value(&doc, &mut styles, x, "font-variant-caps"),
        "small-caps"
    );
    assert_eq!(value(&doc, &mut styles, x, "font-kerning"), "auto");
    assert_eq!(value(&doc, &mut styles, x, "font-synthesis-style"), "none");
    assert_eq!(value(&doc, &mut styles, x, "font-palette"), "dark");
    styles
        .set_environment(
            &mut doc,
            rook_css::Environment {
                width: 500,
                height: 900,
            },
        )
        .unwrap();
    assert_eq!(value(&doc, &mut styles, x, "font-size"), "50px");
    assert_eq!(value(&doc, &mut styles, x, "line-height"), "75px");
    assert_eq!(value(&doc, &mut styles, x, "font-kerning"), "auto");
}

#[test]
fn valid_pseudo_elements_do_not_discard_element_selector_list_members() {
    let doc = Document::parse(
        r#"<!doctype html><style>
        *,:after,:before { box-sizing:border-box }
        .target, input::placeholder { color:green }
        .target, ::rook-unknown { color:red }
        .target::before { color:blue }
        .target, :not(::before) { color:red }
    </style><div class=target></div><input>"#,
    )
    .unwrap();
    let target = doc.query(0, ".target").unwrap()[0];
    let input = doc.query(0, "input").unwrap()[0];
    let mut styles = Styles::default();
    assert_eq!(value(&doc, &mut styles, target, "box-sizing"), "border-box");
    assert_eq!(value(&doc, &mut styles, input, "box-sizing"), "border-box");
    assert_eq!(value(&doc, &mut styles, target, "color"), "rgb(0, 128, 0)");
    assert_eq!(value(&doc, &mut styles, input, "color"), "rgb(0, 0, 0)");
    assert_eq!(doc.query(0, ".target, ::before").unwrap(), [target]);
    assert!(doc.query(0, "div:before > input").is_err());
}

#[test]
fn logical_selector_specificity_and_forgiveness_apply_to_generated_styles() {
    let doc = Document::parse(
        r#"<!doctype html><style>
        :is(.breadcrumbs li, #unused)::after { content: "first"; color: blue; }
        .breadcrumbs li::after { color: red; }
        :is(.breadcrumbs li):not(:last-child)::after { content: "arrow"; }
        :where(.breadcrumbs #last) { color: red; }
        li { color: green; }
        :where(.breadcrumbs #last) { color: red; }
        li:not(main > #unused) { background-color: blue; }
        .crumb { background-color: red; }
        :is(#123, .crumb, :rook-unknown, ::before) { display: block; }
        :not(#no, :rook-unknown), .crumb { display: none; }
        </style><ul class=breadcrumbs><li class=crumb id=first>First</li><li id=last>Last</li></ul>"#,
    )
    .unwrap();
    let first = doc.find_id("first").unwrap();
    let last = doc.find_id("last").unwrap();
    let mut styles = Styles::default();
    assert_eq!(value(&doc, &mut styles, last, "color"), "rgb(0, 128, 0)");
    assert_eq!(
        value(&doc, &mut styles, first, "background-color"),
        "rgb(0, 0, 255)"
    );
    assert_eq!(value(&doc, &mut styles, first, "display"), "block");
    let pseudo = rook_dom::GeneratedPseudo::After;
    assert_eq!(
        styles
            .computed_pseudo_property(&doc, first, pseudo, "content")
            .unwrap(),
        "\"first\""
    );
    assert_eq!(
        styles
            .computed_pseudo_property(&doc, first, pseudo, "color")
            .unwrap(),
        "rgb(0, 0, 255)"
    );
}

#[test]
fn layout_cascade_survives_cssom_evictions_and_invalidates_on_edits() {
    let mut doc = Document::parse(&format!(
        "<style>html{{font-size:22px}}main{{color:green;--c:blue}}.b{{--c:red}}span{{color:var(--c);padding:1rem}}</style><main>{}</main><main class=b><span></span></main>",
        "<span style='margin:1px'></span>".repeat(300)
    )).unwrap();
    let ids = doc.query(0, "span").unwrap();
    let mut styles = Styles::default();
    let mut cache = rook_dom::LayoutCascade::default();
    let first = styles.layout_properties(&doc, ids[0], &mut cache).unwrap();
    for &id in &ids[1..300] {
        let item = styles.layout_properties(&doc, id, &mut cache).unwrap();
        assert!(first.identity() == item.identity());
        assert_eq!(item.values()["padding-top"], "22px");
    }
    let other = styles
        .layout_properties(&doc, ids[300], &mut cache)
        .unwrap();
    assert_eq!(other.values()["color"], "rgb(255, 0, 0)");
    doc.set_attr(ids[0], "hidden", "").unwrap();
    let hidden = styles.layout_properties(&doc, ids[0], &mut cache).unwrap();
    assert_eq!(hidden.values()["display"], "none");
    assert_eq!(first.values()["display"], "inline");
    assert_eq!(
        styles
            .layout_properties(&doc, ids[1], &mut cache)
            .unwrap()
            .values()["color"],
        "rgb(0, 0, 255)"
    );
}

#[test]
fn layout_table_defaults_follow_dom_ancestry_and_dimensions() {
    let mut doc = Document::parse("<table id=a cellpadding=7><tbody><tr><td>A</td><td>B</td><td width=80>C</td></tr><tr><td height=45>D</td><th>E</th></tr></tbody></table><table cellpadding=2><tr><td>F</td></tr></table>").unwrap();
    let cells = doc.query(0, "td, th").unwrap();
    assert_eq!(cells.len(), 6);
    let mut styles = Styles::default();
    let mut reference = Styles::default();
    let mut cache = rook_dom::LayoutCascade::default();
    for padding in ["7", "11"] {
        doc.set_attr(doc.find_id("a").unwrap(), "cellpadding", padding)
            .unwrap();
        let mut results = Vec::new();
        for &id in &cells {
            let item = styles.layout_properties(&doc, id, &mut cache).unwrap();
            assert_eq!(
                item.values(),
                reference.resolved_properties(&doc, id).unwrap().values()
            );
            results.push(item);
        }
        assert!(results[0].identity() == results[1].identity());
        assert_eq!(results[0].values()["padding-left"], format!("{padding}px"));
        assert_eq!(results[2].values()["width"], "80px");
        assert_eq!(results[3].values()["height"], "45px");
        assert_eq!(results[5].values()["padding-left"], "2px");
    }
}

#[test]
fn measurement_rematches_selectors_without_reusing_dense_rule_positions() {
    let mut d=Document::parse("<style>html {font-size:21px}.early{color:red}.late{color:blue}main{--size:2rem}span{margin-top:var(--size)}</style><main><span class=late>A</span><span class=late>B</span></main>").unwrap();
    let [a, b] = d.query(0, "span").unwrap()[..] else {
        panic!()
    };
    let mut styles = Styles::default();
    let mut cache = rook_dom::LayoutCascade::default();
    let first = styles.layout_properties(&d, a, &mut cache).unwrap();
    assert_eq!(first.values()["margin-top"], "42px");
    cache.finish_measurement();
    d.set_attr(a, "class", "early").unwrap();
    let other = styles.layout_properties(&d, a, &mut cache).unwrap();
    let stable = styles.layout_properties(&d, b, &mut cache).unwrap();
    assert_eq!(other.values()["color"], "rgb(255, 0, 0)");
    assert_eq!(stable.values()["color"], "rgb(0, 0, 255)");
    assert!(stable.identity() == first.identity());
    assert!(other.identity() != stable.identity());
    cache.finish_measurement();
    assert_eq!(cache.retained_bytes(), 0);
}

#[test]
fn measurement_disallows_stale_styles_after_sheet_environment_and_table_edits() {
    let mut d=Document::parse("<style>td{color:red} @media (max-width:600px){td{color:green}}</style><table cellpadding=3><tr><td>A</td></tr></table>").unwrap();
    let cell = d.query(0, "td").unwrap()[0];
    let table = d.query(0, "table").unwrap()[0];
    let sheet = d.query(0, "style").unwrap()[0];
    let mut styles = Styles::default();
    let mut cache = rook_dom::LayoutCascade::default();
    let mut check = |d: &Document, s: &mut Styles, pad: &str, color: &str| {
        let style = s.layout_properties(d, cell, &mut cache).unwrap();
        assert_eq!(style.values()["padding-left"], pad);
        assert_eq!(style.values()["color"], color);
        assert_eq!(
            style.values(),
            s.resolved_properties(d, cell).unwrap().values()
        );
        cache.finish_measurement();
    };
    check(&d, &mut styles, "3px", "rgb(255, 0, 0)");
    d.set_attr(table, "cellpadding", "12").unwrap();
    check(&d, &mut styles, "12px", "rgb(255, 0, 0)");
    check(&d, &mut styles, "12px", "rgb(255, 0, 0)");
    styles
        .set_environment(
            &mut d,
            rook_css::Environment {
                width: 450,
                height: 600,
            },
        )
        .unwrap();
    check(&d, &mut styles, "12px", "rgb(0, 128, 0)");
    d.set_text(sheet, "td{color:blue}").unwrap();
    check(&d, &mut styles, "12px", "rgb(0, 0, 255)");
    d.set_attr(cell, "style", "color: red").unwrap();
    check(&d, &mut styles, "12px", "rgb(255, 0, 0)");
    styles.set_inline_permissions(&mut d, true, false);
    check(&d, &mut styles, "12px", "rgb(0, 0, 255)");
}

#[test]
fn measurement_scopes_external_sources_and_inline_overrides_to_the_current_document() {
    let html = "<link rel=stylesheet><main>A</main>";
    let mut d = Document::parse(html).unwrap();
    let link = d.query(0, "link").unwrap()[0];
    let main = d.query(0, "main").unwrap()[0];
    let mut s = Styles::default();
    let mut c = rook_dom::LayoutCascade::default();
    for color in ["red", "blue"] {
        s.set_sheet(&mut d, link, Some(vec![format!("main{{color:{color}}}")]))
            .unwrap();
        let entry = s.layout_properties(&d, main, &mut c).unwrap();
        assert_eq!(
            entry.values()["color"],
            rook_css::computed_color(color, "black")
        );
        c.finish_measurement();
    }
    let mut replacement = Document::parse(html).unwrap();
    replacement.set_attr(main, "style", "color:green").unwrap();
    assert_eq!(
        s.layout_properties(&replacement, main, &mut c)
            .unwrap()
            .values()["color"],
        "rgb(0, 128, 0)"
    );
}

#[test]
fn generated_layout_shares_only_node_independent_content_and_charges_hits() {
    use rook_dom::GeneratedPseudo::*;
    let mut d = Document::parse(
        "<style>div{--label:attr(title)}div::before{content:var(--label)}
        .alternate::after{color:blue !important}div::after{content:'!'; color:red}
        </style><div id=a title=one>A</div><div id=b title=two>B</div>",
    )
    .unwrap();
    let mut layout = rook_dom::LayoutCascade::default();
    let mut s = Styles::default();
    let mut prior = None;
    let mut cost = 0;
    for (n, id) in d.query(0, "div").unwrap().into_iter().enumerate() {
        s.layout_properties(&d, id, &mut layout).unwrap();
        let mut work = 0;
        let before = s
            .generated_layout(&d, id, Before, &mut work, &mut layout)
            .unwrap()
            .unwrap();
        assert_eq!(before.values()["content"], ["\"one\"", "\"two\""][n]);
        let mut work = 0;
        let after = s
            .generated_layout(&d, id, After, &mut work, &mut layout)
            .unwrap()
            .unwrap();
        assert_ne!(work, 0);
        if let Some(key) = prior {
            assert!(key == after.identity());
            assert_eq!(work, cost);
        }
        cost = work;
        prior = Some(after.identity());
        assert!(
            s.generated_layout(&d, id, After, &mut 4_000_000, &mut layout)
                .is_err()
        );
    }

    let a = d.find_id("a").unwrap();
    let b = d.find_id("b").unwrap();
    layout.finish_measurement();
    d.set_attr(a, "class", "alternate").unwrap();
    d.set_attr(a, "title", "changed").unwrap();
    for id in [a, b] {
        s.layout_properties(&d, id, &mut layout).unwrap();
    }
    let updated = s
        .generated_layout(&d, a, Before, &mut 0, &mut layout)
        .unwrap()
        .unwrap();
    assert_eq!(updated.values()["content"], "\"changed\"");
    let matched = s
        .generated_layout(&d, a, After, &mut 0, &mut layout)
        .unwrap()
        .unwrap();
    assert_eq!(matched.values()["color"], "rgb(0, 0, 255)");
    let mut work = 0;
    let retained = s
        .generated_layout(&d, b, After, &mut work, &mut layout)
        .unwrap()
        .unwrap();
    assert!(Some(retained.identity()) == prior);
    assert_eq!(work, cost);
}

#[test]
fn shared_longhands_and_owned_snapshots_survive_style_edits() {
    let mut doc = Document::parse("<p id=p style='--w: 12px; width: var(--w)'>hello</p>").unwrap();
    let p = doc.find_id("p").unwrap();
    let mut styles = Styles::default();
    let resolved = styles.resolved_properties(&doc, p).unwrap();
    let first = resolved.shared_values();
    assert!(std::rc::Rc::ptr_eq(&first, &resolved.shared_values()));
    let mut snapshot = styles.computed(&doc, p).unwrap();
    assert!(!first.contains_key("--w"));
    assert_eq!(snapshot.values["--w"], "12px");
    snapshot.values.insert("width".into(), "13px".into());
    assert_eq!(
        styles.computed_properties(&doc, p).unwrap()["width"],
        "12px"
    );
    doc.set_attr(p, "style", "--w: 17px; width: var(--w)")
        .unwrap();
    let next = styles.resolved_properties(&doc, p).unwrap();
    assert_eq!(next.values()["width"], "17px");
    assert_eq!(first["width"], "12px");
    assert_eq!(snapshot.values["width"], "13px");
}

#[test]
fn indexed_compounds_keep_case_and_sibling_semantics() {
    for prefix in ["<!doctype html>", ""] {
        let doc = Document::parse(&format!(
            "{prefix}<style>
            main > .item + .next {{ margin-top: 13px }}
            #owner .item ~ .last {{ margin-left: 17px }}
            .mixed {{ margin-right: 21px }}
            .next:first-child {{ margin-top: 99px }}
            .last:last-child {{ margin-bottom: 5px }}
            </style><main id=owner><i class='item item'></i><!--skip-->text<b class=next id=b></b>
            <u class='mixed' id=u></u><span id=s class='last Mixed'></span></main>"
        ))
        .unwrap();
        let mut styles = Styles::default();
        let mut get =
            |id: &str, prop: &str| value(&doc, &mut styles, doc.find_id(id).unwrap(), prop);
        assert_eq!(get("b", "margin-top"), "13px");
        assert_eq!(get("s", "margin-left"), "17px");
        assert_eq!(get("s", "margin-bottom"), "5px");
        assert_eq!(get("u", "margin-right"), "21px");
        assert_eq!(
            get("s", "margin-right"),
            if prefix.is_empty() { "21px" } else { "0px" }
        );
    }
}
#[test]
fn stylesheet_candidates_follow_live_tree_and_ignore_inert_subtrees() {
    let mut doc = Document::parse(
        "<style id=first>p{color:red}</style><body><template><style>p{color:black}</style></template>\
         <svg><style id=vector>rect{fill:red}</style></svg><div id=target></div><link id=last>",
    )
    .unwrap();
    let first = doc.find_id("first").unwrap();
    let vector = doc.find_id("vector").unwrap();
    let last = doc.find_id("last").unwrap();
    let target = doc.find_id("target").unwrap();
    assert_eq!(doc.stylesheet_elements(), [first, vector, last]);

    let later = doc.element("style").unwrap();
    doc.append(target, later).unwrap();
    let body = doc.node(target).unwrap().parent.unwrap();
    doc.insert_before(body, last, Some(target)).unwrap();
    doc.remove(first).unwrap();
    assert_eq!(doc.stylesheet_elements(), [vector, last, later]);

    for _ in 0..65 {
        doc.element("style").unwrap();
    }
    assert_eq!(doc.stylesheet_elements(), [vector, last, later]);
    let svg = doc.node(vector).unwrap().parent.unwrap();
    doc.insert_before(body, later, Some(svg)).unwrap();
    assert_eq!(doc.stylesheet_elements(), [later, vector, last]);
}

#[test]
fn indexed_cascade_follows_stylesheets_moved_between_trees() {
    let mut doc = Document::parse(
        "<!doctype html><style id=first>span{margin-left:3px}</style>\
         <style id=last>span{margin-left:7px}</style><span id=light></span><div id=host></div>",
    )
    .unwrap();
    let first = doc.find_id("first").unwrap();
    let last = doc.find_id("last").unwrap();
    let light = doc.find_id("light").unwrap();
    let head = doc.node(first).unwrap().parent.unwrap();
    let host = doc.find_id("host").unwrap();
    let shadow = doc.attach_shadow(host, rook_dom::ShadowMode::Open).unwrap();
    let inner = doc.element("span").unwrap();
    doc.append(shadow, inner).unwrap();
    let mut styles = Styles::default();

    assert_eq!(value(&doc, &mut styles, light, "margin-left"), "7px");
    assert_eq!(value(&doc, &mut styles, inner, "margin-left"), "0px");
    doc.append(shadow, last).unwrap();
    assert_eq!(value(&doc, &mut styles, light, "margin-left"), "3px");
    assert_eq!(value(&doc, &mut styles, inner, "margin-left"), "7px");
    doc.append(head, last).unwrap();
    doc.append(head, first).unwrap();
    assert_eq!(value(&doc, &mut styles, light, "margin-left"), "3px");

    // The bounded index falls back to the same cascade in live tree order.
    for _ in 0..65 {
        doc.element("style").unwrap();
    }
    doc.append(head, last).unwrap();
    assert_eq!(value(&doc, &mut styles, light, "margin-left"), "7px");
    assert_eq!(value(&doc, &mut styles, inner, "margin-left"), "0px");
}
