use rook_dom::{Document, MAX_DEPTH, MAX_NODES, Namespace as N};
#[test]
fn document_and_fragment_builders_adjust_svg_case_and_preserve_namespace() {
    let html = "<svg id=s viewBox='0 0 1 1'><linearGradient id=g gradientUnits='userSpaceOnUse'/><path id=p /><title>A &amp; B</title></svg><p id=after>After</p>";
    for fragment in [false, true] {
        let mut d = Document::parse(if fragment {
            "<main id=host></main>"
        } else {
            html
        })
        .unwrap();
        if fragment {
            let host = d.find_id("host").unwrap();
            d.set_inner_html(host, html).unwrap();
        }
        let s = d.find_id("s").unwrap();
        let g = d.find_id("g").unwrap();
        let p = d.find_id("p").unwrap();
        assert_eq!(d.node(s).unwrap().namespace, N::Svg);
        assert_eq!(d.tag(g).unwrap(), "linearGradient");
        assert_eq!(d.attr(s, "viewBox").unwrap(), Some("0 0 1 1"));
        assert_eq!(d.attr(s, "viewbox").unwrap(), None);
        assert_eq!(d.node(g).unwrap().parent, Some(s));
        assert_eq!(d.node(p).unwrap().parent, Some(s));
        assert!(d.is_html(d.find_id("after").unwrap(), "p"));
        assert_eq!(d.query(s, "linearGradient[gradientUnits]").unwrap(), [g]);
        assert!(d.query(s, "lineargradient").unwrap().is_empty());
    }
}
#[test]
fn foreign_context_rawtext_cdata_integration_and_breakout() {
    let mut d = Document::parse("<svg id=s></svg>").unwrap();
    let s = d.find_id("s").unwrap();
    d.set_inner_html(s,"<title><b id=b>B</b></title><g><![CDATA[x<&y]]><rect/></g><foreignObject><p id=p>P</p><svg id=n><circle/></svg></foreignObject>").unwrap();
    assert!(d.is_html(d.find_id("b").unwrap(), "b"));
    assert!(d.is_html(d.find_id("p").unwrap(), "p"));
    assert_eq!(d.node(d.find_id("n").unwrap()).unwrap().namespace, N::Svg);
    assert!(
        d.inner_html(s)
            .unwrap()
            .contains("x&lt;&amp;y<rect></rect>")
    );
    assert!(d.inner_html(s).unwrap().contains("<foreignObject>"));
    let mut d = Document::parse("<svg><g><div id=x>X</div></g></svg>").unwrap();
    let x = d.find_id("x").unwrap();
    assert!(d.is_html(x, "div"));
    assert!(d.is_html(d.node(x).unwrap().parent.unwrap(), "body"));
    d.set_inner_html(
        x,
        "<svg><title><i>A</i></title><style><path/></style></svg>",
    )
    .unwrap();
    let style = d.query(x, "style").unwrap()[0];
    assert_eq!(d.node(style).unwrap().namespace, N::Svg);
    assert_eq!(d.query(style, "path").unwrap().len(), 1);
}
#[test]
fn mathml_text_and_annotation_integration_points_are_namespace_sensitive() {
    let d=Document::parse("<math><mtext><b id=b>B</b><mglyph id=g /></mtext><annotation-xml encoding='TEXT/HTML'><div id=d>D</div></annotation-xml><annotation-xml><svg id=s><path/></svg></annotation-xml><mi definitionURL='u' id=m>M</mi></math>").unwrap();
    assert!(d.is_html(d.find_id("b").unwrap(), "b"));
    assert!(d.is_html(d.find_id("d").unwrap(), "div"));
    assert_eq!(
        d.node(d.find_id("g").unwrap()).unwrap().namespace,
        N::MathMl
    );
    assert_eq!(d.node(d.find_id("s").unwrap()).unwrap().namespace, N::Svg);
    assert_eq!(
        d.attr(d.find_id("m").unwrap(), "definitionURL").unwrap(),
        Some("u")
    );
}
#[test]
fn namespace_identity_allows_same_qualified_attribute_name_and_prefix_rebinding() {
    let mut d = Document::parse("").unwrap();
    let svg = d.element_ns(N::Svg.uri().unwrap(), "s:svg").unwrap();
    assert_eq!(d.tag(svg).unwrap(), "svg");
    assert_eq!(d.qualified_name(svg).unwrap(), "s:svg");
    d.set_attr_ns(svg, "urn:a", "p:x", "A").unwrap();
    d.set_attr_ns(svg, "urn:b", "p:x", "B").unwrap();
    d.set_attr(svg, "p:x", "New A").unwrap();
    assert_eq!(d.attr_ns(svg, "urn:a", "x").unwrap(), Some("New A"));
    assert_eq!(d.attr_ns(svg, "urn:b", "x").unwrap(), Some("B"));
    d.set_attr_ns(svg, "urn:a", "q:x", "Q").unwrap();
    assert_eq!(d.node(svg).unwrap().attributes.all().len(), 2);
    assert_eq!(d.attr(svg, "p:x").unwrap(), Some("Q"));
    assert_eq!(d.attr(svg, "q:x").unwrap(), None);
    d.set_attr_ns(svg, "urn:a", "id", "invisible").unwrap();
    d.append(3, svg).unwrap();
    assert!(d.find_id("invisible").is_none());
    d.set_attr_ns(svg, "", "id", "visible").unwrap();
    assert_eq!(d.find_id("visible"), Some(svg));
}
#[test]
fn namespace_validation_and_attribute_limit_fail_before_mutation() {
    let mut d = Document::parse("").unwrap();
    let len = d.len();
    let rev = d.revision();
    for (ns, name) in [
        ("", "p:x"),
        ("urn:x", "xml:x"),
        ("urn:x", "xmlns"),
        (N::Xmlns.uri().unwrap(), "p:x"),
        ("urn:x", ":x"),
        ("urn:x", "p:"),
    ] {
        assert!(d.element_ns(ns, name).is_err());
        assert_eq!(d.len(), len);
        assert_eq!(d.revision(), rev);
    }
    let x = d.element_ns(N::Svg.uri().unwrap(), "svg").unwrap();
    for n in 0..128 {
        d.set_attr_ns(x, "urn:a", &format!("p:a{n}"), "x").unwrap();
    }
    let rev = d.revision();
    assert!(d.set_attr(x, "overflow", "x").is_err());
    assert_eq!(d.revision(), rev);
    assert_eq!(d.node(x).unwrap().attributes.all().len(), 128);
}
#[test]
fn xmlns_attributes_and_native_lookup_survive_moves() {
    let mut d=Document::parse("<svg id=s xmlns:xlink='http://www.w3.org/1999/xlink'><use id=u xlink:href='#a' xml:lang='en'/></svg>").unwrap();
    let s = d.find_id("s").unwrap();
    let u = d.find_id("u").unwrap();
    assert_eq!(
        d.attr_ns(u, N::Xlink.uri().unwrap(), "href").unwrap(),
        Some("#a")
    );
    assert_eq!(d.attr_ns(u, "", "xlink:href").unwrap(), None);
    assert_eq!(d.lookup_namespace(u, "xlink").as_deref(), N::Xlink.uri());
    assert_eq!(d.lookup_namespace(u, "").as_deref(), N::Svg.uri());
    d.set_attr_ns(s, N::Xmlns.uri().unwrap(), "xmlns:p", "urn:p")
        .unwrap();
    assert_eq!(d.lookup_prefix(u, "urn:p").as_deref(), Some("p"));
    d.append(3, u).unwrap();
    assert_eq!(d.lookup_prefix(u, "urn:p"), None);
}
#[test]
fn foreign_fragments_keep_quota_atomicity_template_inertness_and_bounded_trees() {
    let mut d = Document::parse("<svg id=s><g>Keep</g></svg>").unwrap();
    let s = d.find_id("s").unwrap();
    let old = d.inner_html(s).unwrap();
    let len = d.len();
    let rev = d.revision();
    assert!(d.set_inner_html(s, &"<g>".repeat(MAX_DEPTH)).is_err());
    assert_eq!(d.inner_html(s).unwrap(), old);
    assert_eq!(d.len(), len);
    assert_eq!(d.revision(), rev);
    assert!(d.set_inner_html(s, &"<path/>".repeat(MAX_NODES)).is_err());
    assert_eq!(d.revision(), rev);
    d.set_inner_html(s, "<script>bad()</script><template><g/></template>")
        .unwrap();
    let script = d.query(s, "script").unwrap()[0];
    assert!(d.node(script).unwrap().inert_script);
    let t = d.query(s, "template").unwrap()[0];
    assert!(d.node(t).unwrap().template_content.is_none());
}

#[test]
fn snapshot_payload_counts_namespace_metadata_not_only_text() {
    let mut d = Document::parse("").unwrap();
    let uri = "u".repeat(4096);
    for index in 0..34 {
        let node = d.element_ns(&uri, "node").unwrap();
        d.set_attr(node, "id", &index.to_string()).unwrap();
        d.append(3, node).unwrap();
    }
    let first = d.snapshot().unwrap();
    let next = first.next_offset.unwrap();
    assert_eq!(first.nodes.len(), next);
    assert!(next < 34);
    let second = d.snapshot_at(next).unwrap();
    assert!(second.next_offset.is_none());
    for (index, node) in first.nodes.iter().chain(&second.nodes).enumerate() {
        assert_eq!(node.namespace.as_deref(), Some(uri.as_str()));
        assert_eq!(node.attributes["id"], index.to_string());
    }
    assert_eq!(next + second.nodes.len(), 34);
    assert!(d.snapshot_at(34).is_err());
}

#[test]
fn malformed_foreign_fragment_smoke_keeps_native_invariants() {
    let tokens = [
        "<g>",
        "</svg>",
        "<svg/>",
        "<title>",
        "<math>",
        "<mi>",
        "<mglyph/>",
        "</mtext>",
        "<foreignObject>",
        "<p>",
        "</p>",
        "<![CDATA[",
        "x<&",
        "]]>",
        "<!--",
        "-->",
        "\0",
        "🌊",
        "<use xlink:href='#x'/>",
    ];
    let mut seed = 0x20261216u64;
    for index in 0..1000 {
        let mut d = Document::parse("").unwrap();
        let (ns, tag) = if index % 3 == 0 {
            (N::MathMl, "mtext")
        } else if index % 3 == 1 {
            (N::Svg, "svg")
        } else {
            (N::Svg, "foreignObject")
        };
        let target = d.element_ns(ns.uri().unwrap(), tag).unwrap();
        let mut text = String::new();
        for _ in 0..24 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            text.push_str(tokens[seed as usize % tokens.len()]);
        }
        let len = d.len();
        let rev = d.revision();
        let old = d.inner_html(target).unwrap();
        if d.set_inner_html(target, &text).is_err() {
            assert_eq!(d.len(), len);
            assert_eq!(d.revision(), rev);
            assert_eq!(d.inner_html(target).unwrap(), old);
        }
        for id in 0..d.len() {
            let node = d.node(id).unwrap();
            let mut seen = std::collections::BTreeSet::new();
            let mut at = Some(id);
            while let Some(n) = at {
                assert!(seen.insert(n));
                assert!(seen.len() <= MAX_DEPTH + 1);
                at = d
                    .node(n)
                    .unwrap()
                    .parent
                    .or(d.node(n).unwrap().template_host);
            }
            for &child in &node.children {
                assert_eq!(d.node(child).unwrap().parent, Some(id));
            }
        }
    }
}

#[test]
fn html_namespace_apis_preserve_case_but_html_selector_is_folded() {
    let mut d = Document::parse("").unwrap();
    let upper = d.element_ns(N::Html.uri().unwrap(), "DIV").unwrap();
    d.append(3, upper).unwrap();
    assert!(d.query(0, "DIV").unwrap().is_empty());
    assert!(d.query(0, "div").unwrap().is_empty());
    let fragment = d.fragment().unwrap();
    let text = d.text("T").unwrap();
    d.append(fragment, text).unwrap();
    assert_eq!(d.lookup_namespace(text, "xml"), None);
}
