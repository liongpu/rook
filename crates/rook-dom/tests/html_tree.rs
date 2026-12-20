use rook_dom::{Document, Kind, Namespace, NodeId, Parser};
fn dump_children(document: &Document, root: NodeId) -> String {
    fn visit(doc: &Document, id: NodeId, depth: usize, out: &mut Vec<String>) {
        let node = doc.node(id).unwrap();
        let prefix = format!("| {}", "  ".repeat(depth));
        match &node.kind {
            Kind::Element(name) => {
                let ns = match node.namespace {
                    Namespace::Svg => "svg ",
                    Namespace::MathMl => "math ",
                    _ => "",
                };
                out.push(format!("{prefix}<{ns}{name}>"));
                let mut attrs = node
                    .attributes
                    .all()
                    .iter()
                    .map(|a| {
                        let ns = match &a.namespace {
                            Namespace::Xlink => "xlink ",
                            Namespace::Xml => "xml ",
                            Namespace::Xmlns => "xmlns ",
                            _ => "",
                        };
                        (format!("{ns}{}", a.local), &a.value)
                    })
                    .collect::<Vec<_>>();
                attrs.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
                for (name, value) in attrs {
                    out.push(format!("{prefix}  {name}=\"{value}\""));
                }
                for &child in &node.children {
                    visit(doc, child, depth + 1, out)
                }
                if let Some(content) = node.template_content {
                    out.push(format!("{prefix}  content"));
                    for &child in &doc.node(content).unwrap().children {
                        visit(doc, child, depth + 2, out)
                    }
                }
            }
            Kind::Doctype(d) => {
                let public = d.public_id.as_deref().unwrap_or("");
                let system = d.system_id.as_deref().unwrap_or("");
                out.push(if public.is_empty() && system.is_empty() {
                    format!("{prefix}<!DOCTYPE {}>", d.name)
                } else {
                    format!(
                        "{prefix}<!DOCTYPE {} \"{}\" \"{}\">",
                        d.name, public, system
                    )
                });
            }
            Kind::ProcessingInstruction(data) => {
                out.push(format!("{prefix}<?{} {}?>", data.0, data.1))
            }
            Kind::Text(text) => out.push(format!("{prefix}\"{text}\"")),
            Kind::Comment(text) => out.push(format!("{prefix}<!-- {text} -->")),
            _ => {
                for &child in &node.children {
                    visit(doc, child, depth, out)
                }
            }
        }
    }
    let mut out = Vec::new();
    for &child in &document.node(root).unwrap().children {
        visit(document, child, 0, &mut out);
    }
    out.join("\n")
}
fn dump(document: &Document) -> String {
    dump_children(document, 0)
}
#[test]
fn entire_pinned_wpt_table_tree_corpus() {
    let source = include_str!("../data/html5-tables01.dat");
    let mut count = 0;
    for case in source.split("#data\n").skip(1) {
        let (html, rest) = case.split_once("\n#errors\n").unwrap();
        let (_, expected) = rest.split_once("\n#document\n").unwrap();
        let document = Document::parse(html).unwrap();
        assert_eq!(
            dump(&document),
            expected.trim_end_matches('\n'),
            "WPT tables01 case {}: {html}",
            count + 1
        );
        count += 1;
    }
    assert_eq!(count, 19);
}
#[test]
fn pending_table_text_flushes_before_script_and_eof_and_coalesces() {
    let mut document = Document::new();
    let mut parser = Parser::new("<table> a<3 b<script>0</script><tr><td>A</table>tail").unwrap();
    let mut scripts = 0;
    while let Some(token) = parser.next() {
        let token = token.unwrap();
        let start = if let rook_dom::Token::Start { name, .. } = &token {
            Some(name.clone())
        } else {
            None
        };
        if document.push(token).unwrap().is_some() {
            scripts += 1;
            assert_eq!(document.text_content(3).unwrap(), " a<3 b0");
            assert!(document.query(0, "td").unwrap().is_empty());
        }
        document.configure_parser(&mut parser, start.as_deref());
    }
    document.finish().unwrap();
    assert_eq!(scripts, 1);
    assert_eq!(
        document.query(0, "table > tbody > tr > td").unwrap().len(),
        1
    );
    let doc = Document::parse("<table> tail").unwrap();
    assert_eq!(doc.text_content(3).unwrap(), " tail");
    assert_eq!(doc.node(3).unwrap().children.len(), 2);
}
#[test]
fn table_reprocessing_and_ignored_tokens_have_lifetime_work_bound() {
    let input = format!("{}{}", "<div>".repeat(100), "</caption>".repeat(6000));
    assert!(
        Document::parse(&input)
            .unwrap_err()
            .contains("construction work limit")
    );
    let doc = Document::parse("<table><td>A<td>B").unwrap();
    assert_eq!(doc.query(0, "table > tbody > tr > td").unwrap().len(), 2);
    assert!(Document::parse(&"<table><td>".repeat(100)).is_err());
}

#[test]
fn malformed_table_and_template_corpus_has_bounded_consistent_trees() {
    let parts = [
        "<table>",
        "</table>",
        "<tr>",
        "</tr>",
        "<td>",
        "<th>",
        "</td>",
        "<tbody>",
        "</thead>",
        "<col>",
        "<caption>",
        "</caption>",
        "<template>",
        "</template>",
        "<select>",
        "</select>",
        "<option>",
        "<svg>",
        "<desc>",
        "</svg>",
        "</div>",
        "<body>",
        " x<3 ",
        "<!--x-->",
    ];
    let mut seed = 0x524f4f4b_u64;
    for sample in 0..2000 {
        let mut source = String::new();
        for _ in 0..(sample % 64 + 1) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            source.push_str(parts[seed as usize % parts.len()]);
        }
        if let Ok(doc) = Document::parse(&source) {
            assert!(doc.len() <= rook_dom::MAX_NODES);
            for id in 0..doc.len() {
                let node = doc.node(id).unwrap();
                for &child in &node.children {
                    assert_eq!(doc.node(child).unwrap().parent, Some(id));
                }
                let mut at = Some(id);
                let mut visits = 0;
                while let Some(current) = at {
                    visits += 1;
                    assert!(visits <= rook_dom::MAX_DEPTH + 1);
                    let n = doc.node(current).unwrap();
                    at = n.parent.or(n.template_host);
                }
            }
        }
    }
}

#[test]
fn foreign_end_tags_delegate_html_ancestors_before_popping() {
    let doc = Document::parse("<table><svg></table><td>A").unwrap();
    assert!(doc.query(0, "td").unwrap().is_empty());
    assert_eq!(doc.text_content(3).unwrap(), "A");
    let doc = Document::parse("<table><tr><td><svg></td><td>B</table>").unwrap();
    assert_eq!(doc.query(0, "table > tbody > tr > td").unwrap().len(), 2);
    assert_eq!(
        doc.text_content(doc.query(0, "td").unwrap()[1]).unwrap(),
        "B"
    );
}

#[test]
fn entire_pinned_wpt_adoption_corpora_document_and_fragment() {
    let mut count = 0;
    for source in [
        include_str!("../data/html5-adoption01.dat"),
        include_str!("../data/html5-adoption02.dat"),
    ] {
        for case in source.split("#data\n").skip(1) {
            let (html, rest) = case.split_once("\n#errors\n").unwrap();
            let (meta, expected) = rest.split_once("\n#document\n").unwrap();
            let actual = if let Some((_, context)) = meta.split_once("#document-fragment\n") {
                assert_eq!(context.trim(), "div");
                let mut doc = Document::parse("<div id=target></div>").unwrap();
                let root = doc.find_id("target").unwrap();
                doc.set_inner_html(root, html).unwrap();
                dump_children(&doc, root)
            } else {
                dump(&Document::parse(html).unwrap())
            };
            assert_eq!(
                actual,
                expected.trim_end_matches('\n'),
                "WPT adoption case {}: {html}",
                count + 1
            );
            count += 1;
        }
    }
    assert_eq!(count, 22);
}
#[test]
fn original_format_token_survives_native_script_attribute_mutation() {
    let source = include_str!("../data/html5-scripted_adoption01.dat");
    let case = source.split_once("#data\n").unwrap().1;
    let (html, rest) = case.split_once("\n#errors\n").unwrap();
    let (_, expected) = rest.split_once("\n#document\n").unwrap();
    let mut doc = Document::new();
    let mut parser = Parser::new(html).unwrap();
    let mut boundaries = 0;
    while let Some(token) = parser.next() {
        let token = token.unwrap();
        let start = if let rook_dom::Token::Start { name, .. } = &token {
            Some(name.clone())
        } else {
            None
        };
        if let Some(script) = doc.push(token).unwrap() {
            assert_eq!(
                doc.text_content(script).unwrap(),
                "document.getElementById(\"A\").id = \"B\""
            );
            let original = doc.find_id("A").unwrap();
            doc.set_attr(original, "id", "B").unwrap();
            boundaries += 1;
        }
        doc.configure_parser(&mut parser, start.as_deref());
    }
    doc.finish().unwrap();
    assert_eq!(boundaries, 1);
    assert_eq!(dump(&doc), expected.trim_end_matches('\n'));
}
#[test]
fn formatting_resource_limits_and_atomic_fragment_recovery() {
    let clones = "<b><div></b></div>".repeat(1025);
    assert!(
        Document::parse(&clones)
            .unwrap_err()
            .contains("formatting clone limit")
    );
    let entries = "<table><marquee></table>".repeat(513);
    assert!(
        Document::parse(&entries)
            .unwrap_err()
            .contains("formatting entry limit")
    );
    let tokens = (0..110)
        .map(|i| format!("<b data-x=\"{i:03}{}\">", "v".repeat(2300)))
        .collect::<String>();
    assert!(
        Document::parse(&tokens)
            .unwrap_err()
            .contains("formatting token bytes limit")
    );
    let closed = format!("<b data-x=\"{}\"></b>", "v".repeat(1200)).repeat(200);
    assert!(Document::parse(&closed).is_ok());
    let work = "<table><marquee></table>".repeat(500) + &"<span></span>".repeat(2600);
    assert!(
        Document::parse(&work)
            .unwrap_err()
            .contains("formatting work limit")
    );
    let mut doc = Document::parse("<div id=target>before</div>").unwrap();
    let root = doc.find_id("target").unwrap();
    let before = doc.revision();
    assert!(doc.set_inner_html(root, &clones).is_err());
    assert_eq!(doc.text_content(root).unwrap(), "before");
    assert_eq!(doc.revision(), before);
    doc.set_inner_html(root, "<b><p>x</b>y").unwrap();
    assert_eq!(doc.text_content(root).unwrap(), "xy");
}

#[test]
fn malformed_formatting_corpus_preserves_document_and_fragment_invariants() {
    let parts = [
        "<p>",
        "</p>",
        "<b>",
        "</b>",
        "<i>",
        "</i>",
        "<a href=x>",
        "</a>",
        "<nobr>",
        "</nobr>",
        "<div>",
        "</div>",
        "<object>",
        "</object>",
        "<marquee>",
        "<table>",
        "</table>",
        "<td>",
        "</td>",
        "<caption>",
        "<template>",
        "</template>",
        "<svg>",
        "<desc>",
        "</svg>",
        " text ",
    ];
    fn invariant(doc: &Document) {
        assert!(doc.len() <= rook_dom::MAX_NODES);
        for id in 0..doc.len() {
            let node = doc.node(id).unwrap();
            for &child in &node.children {
                assert_eq!(doc.node(child).unwrap().parent, Some(id));
            }
            let mut at = Some(id);
            let mut visits = 0;
            while let Some(id) = at {
                visits += 1;
                assert!(visits <= rook_dom::MAX_DEPTH + 1);
                let n = doc.node(id).unwrap();
                at = n.parent.or(n.template_host);
            }
        }
    }
    let mut seed = 0x464f524d4154_u64;
    for sample in 0..4000 {
        let mut source = String::new();
        for _ in 0..(sample % 72 + 1) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            source.push_str(parts[seed as usize % parts.len()]);
        }
        if let Ok(doc) = Document::parse(&source) {
            invariant(&doc)
        }
        let mut doc = Document::parse("<div id=host>before</div>").unwrap();
        let root = doc.find_id("host").unwrap();
        let revision = doc.revision();
        if doc.set_inner_html(root, &source).is_err() {
            assert_eq!(doc.revision(), revision);
            assert_eq!(doc.text_content(root).unwrap(), "before");
        }
        invariant(&doc);
    }
}

#[test]
fn entire_pinned_wpt_doctype_tree_corpus() {
    let mut count = 0;
    for part in include_str!("../data/html5-doctype01.dat")
        .split("#data\n")
        .skip(1)
    {
        let (html, rest) = part.split_once("\n#errors\n").unwrap();
        let (_, expected) = rest.split_once("#document\n").unwrap();
        let d = Document::parse(html).unwrap();
        assert_eq!(
            dump(&d),
            expected.trim_end_matches('\n'),
            "DOCTYPE case {}: {html}",
            count + 1
        );
        count += 1;
    }
    assert_eq!(count, 37);
}

#[test]
fn entire_pinned_wpt_comment_tree_corpus() {
    let mut count = 0;
    for part in include_str!("../data/html5-comments01.dat")
        .split("#data\n")
        .skip(1)
    {
        let (html, rest) = part.split_once("\n#errors\n").unwrap();
        let (_, expected) = rest.split_once("#document\n").unwrap();
        assert_eq!(
            dump(&Document::parse(html).unwrap()),
            expected.trim_end_matches('\n'),
            "Comment case {}: {html}",
            count + 1
        );
        count += 1;
    }
    assert_eq!(count, 16);
}

#[test]
fn full_pinned_document_and_processing_instruction_corpora_with_explicit_name_quota() {
    let mut standard = 0;
    let mut resource = 0;
    for (file, source) in [
        ("tests1", include_str!("../data/html5-tests1.dat")),
        (
            "processing-instructions",
            include_str!("../data/html5-processing-instructions.dat"),
        ),
    ] {
        for (i, part) in source.split("#data\n").skip(1).enumerate() {
            let (html, rest) = part.split_once("\n#errors\n").unwrap();
            let (meta, expected) = rest.split_once("#document\n").unwrap();
            if file == "tests1" && i == 76 {
                assert!(
                    Document::parse(html)
                        .unwrap_err()
                        .contains("attribute name limit exceeded")
                );
                resource += 1;
                continue;
            }
            assert_eq!(
                dump(&Document::parse_with_scripting(html, !meta.contains("#script-off")).unwrap()),
                expected.trim_end_matches('\n'),
                "{file} case {}: {html}",
                i + 1
            );
            standard += 1;
        }
    }
    assert_eq!((standard, resource), (235, 1));
}

#[test]
fn reserved_roots_are_visible_only_at_their_insertion_step() {
    let cdata = Document::parse("<!--start--><![CDATA[x]]>").unwrap();
    assert!(
        matches!(&cdata.node(cdata.node(0).unwrap().children[1]).unwrap().kind,Kind::Comment(s) if s == "[CDATA[x]]")
    );
    let mut doc = Document::new();
    assert!(doc.node(0).unwrap().children.is_empty());
    let mut parser =
        Parser::new("<script>0</script></head><script>1</script><p>X<script>2</script>").unwrap();
    let mut scripts = 0;
    while let Some(token) = parser.next() {
        let token = token.unwrap();
        let start = if let rook_dom::Token::Start { name, .. } = &token {
            Some(name.clone())
        } else {
            None
        };
        if let Some(script) = doc.push(token).unwrap() {
            assert_eq!(doc.node(1).unwrap().parent, Some(0));
            assert_eq!(doc.node(2).unwrap().parent, Some(1));
            assert_eq!(
                doc.node(3).unwrap().parent,
                if scripts < 2 { None } else { Some(1) }
            );
            assert_eq!(
                doc.node(script).unwrap().parent,
                if scripts < 2 {
                    Some(2)
                } else {
                    doc.query(0, "p").unwrap().first().copied()
                }
            );
            scripts += 1;
        }
        doc.configure_parser(&mut parser, start.as_deref());
    }
    doc.finish().unwrap();
    assert_eq!(scripts, 3);
}

#[test]
fn borrowed_head_pointer_is_not_reattached_after_script_removal() {
    let mut doc = Document::new();
    let mut parser = Parser::new("<script>0</script></head><meta name=late><body><p>X").unwrap();
    while let Some(token) = parser.next() {
        let token = token.unwrap();
        let start = if let rook_dom::Token::Start { name, .. } = &token {
            Some(name.clone())
        } else {
            None
        };
        if doc.push(token).unwrap().is_some() {
            doc.remove(2).unwrap();
        }
        doc.configure_parser(&mut parser, start.as_deref());
    }
    doc.finish().unwrap();
    assert_eq!(doc.node(2).unwrap().parent, None);
    assert_eq!(doc.query(2, "meta").unwrap().len(), 1);
    assert!(doc.query(0, "head,meta").unwrap().is_empty());
    assert_eq!(doc.node(3).unwrap().parent, Some(1));
    doc.remove(1).unwrap();
    doc.push(rook_dom::Token::Text("tail".into())).unwrap();
    doc.finish().unwrap();
    assert!(doc.node(0).unwrap().children.is_empty());
}

#[test]
fn leading_lf_is_a_single_next_token_rule_not_an_empty_element_rule() {
    for (source, expected) in [
        ("<pre>\n\nX", "\nX"),
        ("<listing>&#10;X", "X"),
        ("<textarea>\r\nX", "X"),
        ("<pre><!--c-->\nX", "\nX"),
        ("<pre></>\nX", "X"),
    ] {
        let doc = Document::parse(source).unwrap();
        let n = doc.query(0, "pre,listing,textarea").unwrap()[0];
        assert_eq!(doc.text_content(n).unwrap(), expected, "{source}");
    }
    let doc = Document::parse("<template><table>tail").unwrap();
    assert_eq!(doc.text_content(3).unwrap(), "");
    let template = doc.query(0, "template").unwrap()[0];
    let content = doc.node(template).unwrap().template_content.unwrap();
    assert_eq!(doc.text_content(content).unwrap(), "tail");
}

#[test]
fn processing_instruction_native_validation_data_and_fragment_rollback() {
    let mut doc = Document::parse("<p id=x><?pi first?><b>B").unwrap();
    let p = doc.query(0, "#x").unwrap()[0];
    let pi = doc.node(p).unwrap().children[0];
    assert!(
        matches!(&doc.node(pi).unwrap().kind,Kind::ProcessingInstruction(data) if data.0=="pi" && data.1=="first")
    );
    assert_eq!(doc.text_content(p).unwrap(), "B");
    doc.set_text(pi, "second").unwrap();
    assert_eq!(doc.text_content(pi).unwrap(), "second");
    for (t, d) in [("", ""), ("0x", ""), ("pi", "?>")] {
        assert!(
            doc.processing_instruction(t, d)
                .unwrap_err()
                .contains("InvalidCharacterError")
        );
    }
    assert!(doc.processing_instruction("a:b", "d").is_ok());
    let before = doc.inner_html(p).unwrap();
    assert!(
        doc.set_inner_html(p, &format!("<?{} ?>", "a".repeat(257)))
            .unwrap_err()
            .contains("target limit")
    );
    assert_eq!(doc.inner_html(p).unwrap(), before);
}

#[test]
fn disabled_scripting_is_distinct_and_inherited_by_fragment_noscript() {
    let mut doc = Document::parse_with_scripting(
        "<noscript><?pi><meta name=x></noscript><body><noscript><b id=x>B</b></noscript>",
        false,
    )
    .unwrap();
    assert_eq!(doc.query(2, "meta").unwrap().len(), 1);
    assert_eq!(doc.query(3, "#x").unwrap().len(), 1);
    let ns = doc.query(3, "noscript").unwrap()[0];
    doc.set_inner_html(ns, "<i id=y>Y</i>").unwrap();
    assert_eq!(doc.query(ns, "#y").unwrap().len(), 1);
    let enabled = Document::parse("<noscript><?pi><meta name=x></noscript>").unwrap();
    assert!(enabled.query(0, "meta").unwrap().is_empty());
}

#[test]
fn malformed_outer_phases_and_pi_have_bounded_consistent_native_arenas() {
    let tokens = [
        "<html>",
        "</head>",
        "<head>",
        "<noscript>",
        "</noscript>",
        "<script>",
        "</script>",
        "<frameset>",
        "<frame>",
        "</frameset>",
        "<template>",
        "</template>",
        "<table>",
        "</table>",
        "<?pi ?>",
        "<?xml x>",
        "<?0>",
        "<!--x-->",
        "<body>",
        "</body>",
        "</html>",
        "\0\nX",
        "<pre>\n",
        "<image>",
    ];
    let mut state = 0x48e4a85_u64;
    for sample in 0..2000 {
        let mut input = String::new();
        for _ in 0..24 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            input.push_str(tokens[(state >> 32) as usize % tokens.len()]);
        }
        let Ok(doc) = Document::parse_with_scripting(&input, sample % 2 == 0) else {
            continue;
        };
        assert!(doc.len() <= rook_dom::MAX_NODES);
        for id in 0..doc.len() {
            let node = doc.node(id).unwrap();
            let mut unique = std::collections::BTreeSet::new();
            for &child in &node.children {
                assert!(unique.insert(child));
                assert_eq!(doc.node(child).unwrap().parent, Some(id));
            }
            if let Some(parent) = node.parent {
                assert_eq!(
                    doc.node(parent)
                        .unwrap()
                        .children
                        .iter()
                        .filter(|&&n| n == id)
                        .count(),
                    1
                );
            }
        }
    }
}

#[test]
fn complete_pinned_body_and_context_corpora_in_all_requested_scripting_modes() {
    let mut count = 0;
    let mut failures = 0;
    for (file, source) in [
        ("inbody01", include_str!("../data/html5-inbody01.dat")),
        ("blocks", include_str!("../data/html5-blocks.dat")),
        ("ruby", include_str!("../data/html5-ruby.dat")),
        ("noscript01", include_str!("../data/html5-noscript01.dat")),
        ("tests2", include_str!("../data/html5-tests2.dat")),
        ("tests3", include_str!("../data/html5-tests3.dat")),
        ("tests4", include_str!("../data/html5-tests4.dat")),
        ("tests5", include_str!("../data/html5-tests5.dat")),
        ("tests6", include_str!("../data/html5-tests6.dat")),
        ("tests7", include_str!("../data/html5-tests7.dat")),
        ("tests8", include_str!("../data/html5-tests8.dat")),
        ("tests9", include_str!("../data/html5-tests9.dat")),
    ] {
        for (i, part) in source.split("#data\n").skip(1).enumerate() {
            let (html, rest) = part.split_once("\n#errors\n").unwrap();
            let (meta, expected) = rest.split_once("#document\n").unwrap();
            let expected = expected.split("\n\n#description\n").next().unwrap();
            let modes: &[bool] = if meta.lines().any(|s| s == "#script-off") {
                &[false]
            } else if meta.lines().any(|s| s == "#script-on") {
                &[true]
            } else {
                &[true, false]
            };
            for &enabled in modes {
                let actual = if let Some((_, rest)) = meta.split_once("#document-fragment\n") {
                    let context = rest.lines().next().unwrap();
                    let (uri, local) = if let Some(tag) = context.strip_prefix("svg ") {
                        ("http://www.w3.org/2000/svg", tag)
                    } else if let Some(tag) = context.strip_prefix("math ") {
                        ("http://www.w3.org/1998/Math/MathML", tag)
                    } else {
                        ("http://www.w3.org/1999/xhtml", context)
                    };
                    Document::parse_with_scripting("<!doctype html>", enabled).and_then(
                        |mut doc| {
                            let node = doc.element_ns(uri, local)?;
                            doc.set_inner_html(node, html)?;
                            Ok(dump_children(
                                &doc,
                                doc.node(node)?.template_content.unwrap_or(node),
                            ))
                        },
                    )
                } else {
                    Document::parse_with_scripting(html, enabled).map(|doc| dump(&doc))
                };
                if actual.as_deref() != Ok(expected.trim_end_matches('\n')) {
                    failures += 1;
                    eprintln!(
                        "BODY {file} case {} scripting={enabled} HTML {html:?}\nACTUAL {actual:?}\nEXPECTED {expected:?}",
                        i + 1
                    );
                }
                count += 1;
            }
        }
    }
    eprintln!("Body corpus: {count} cases, {failures} failures");
    assert_eq!(count, 634);
    assert_eq!(failures, 0);
}

#[test]
fn ruby_recovery_shares_document_and_fragment_state_without_reconstructing_early() {
    for fragment in [false, true] {
        let source = "<ruby><b>A</ruby><rt id=x>B";
        let mut doc = Document::parse("<!doctype html>").unwrap();
        let root = if fragment {
            let r = doc.element("div").unwrap();
            doc.append(3, r).unwrap();
            doc.set_inner_html(r, source).unwrap();
            r
        } else {
            doc = Document::parse(source).unwrap();
            3
        };
        let rt = doc.query(root, "#x").unwrap()[0];
        assert_eq!(doc.node(rt).unwrap().parent, Some(root));
        assert_eq!(doc.tag(doc.node(rt).unwrap().children[0]).unwrap(), "b");
    }
    let doc = Document::parse("<ruby><table><tr><td><rb id=a>A<rt id=b>B").unwrap();
    assert_eq!(
        doc.node(doc.query(0, "#b").unwrap()[0]).unwrap().parent,
        Some(doc.query(0, "#a").unwrap()[0])
    );
}

#[test]
fn frameset_context_is_inert_bounded_native_fragment_dom() {
    let mut doc = Document::parse("<!doctype html><frameset id=x>").unwrap();
    let root = doc.query(0, "#x").unwrap()[0];
    doc.set_inner_html(root,"</frameset><frame name=one><frameset><frame name=two></frameset><noframes><input id=ghost></noframes>").unwrap();
    assert_eq!(doc.query(root, "frame").unwrap().len(), 2);
    assert!(doc.query(root, "#ghost").unwrap().is_empty());
    assert_eq!(doc.text_content(root).unwrap(), "<input id=ghost>");
    let before = doc.inner_html(root).unwrap();
    let revision = doc.revision();
    assert!(
        doc.set_inner_html(root, &"<frameset>".repeat(200))
            .unwrap_err()
            .contains("depth limit")
    );
    assert_eq!(doc.inner_html(root).unwrap(), before);
    assert_eq!(doc.revision(), revision);
}

#[test]
fn malformed_ruby_frameset_documents_and_fragments_keep_native_links() {
    fn invariant(doc: &Document) {
        for id in 0..doc.len() {
            let n = doc.node(id).unwrap();
            let mut unique = std::collections::BTreeSet::new();
            for &child in &n.children {
                assert!(unique.insert(child));
                assert_eq!(doc.node(child).unwrap().parent, Some(id));
            }
            if let Some(p) = n.parent {
                assert_eq!(
                    doc.node(p)
                        .unwrap()
                        .children
                        .iter()
                        .filter(|&&n| n == id)
                        .count(),
                    1
                );
            }
        }
    }
    let tokens = [
        "<ruby>",
        "<rb>",
        "<rt>",
        "<rp>",
        "<rtc>",
        "</ruby>",
        "</rt>",
        "<b>",
        "</b>",
        "<div>",
        "</div>",
        "<p>",
        "</p>",
        "<frameset>",
        "<frame>",
        "</frameset>",
        "<noframes>",
        "</noframes>",
        " X\0\n",
        "<!--c-->",
        "<?pi?>",
        "</body>",
        "</html>",
    ];
    let mut state = 0xb78f24_u64;
    let mut checked = 0;
    for _ in 0..1000 {
        let mut source = String::new();
        for _ in 0..24 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            source.push_str(tokens[(state >> 32) as usize % tokens.len()]);
        }
        for enabled in [true, false] {
            let doc = Document::parse_with_scripting(&source, enabled).unwrap();
            invariant(&doc);
            checked += 1;
            for tag in ["ruby", "frameset", "div"] {
                let mut doc = Document::parse_with_scripting("<!doctype html>", enabled).unwrap();
                let root = doc.element(tag).unwrap();
                doc.set_inner_html(root, &source).unwrap();
                invariant(&doc);
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 8000);
}

#[test]
fn base_lookup_observes_late_creation_reordering_and_fragment_replacement() {
    let mut doc = Document::parse("<main id=m><p>content</p></main>").unwrap();
    let root = doc.find_id("m").unwrap();
    assert_eq!(doc.base_attribute(0, "href").unwrap(), None);
    assert!(doc.base_attribute(usize::MAX, "href").is_err());
    let a = doc.element("base").unwrap();
    doc.set_attr(a, "href", "first/").unwrap();
    assert_eq!(doc.base_attribute(0, "href").unwrap(), None);
    doc.append(root, a).unwrap();
    let b = doc.element("base").unwrap();
    doc.set_attr(b, "href", "second/").unwrap();
    doc.set_attr(b, "target", "_self").unwrap();
    doc.append(root, b).unwrap();
    assert_eq!(doc.base_attribute(0, "href").unwrap(), Some("first/"));
    assert_eq!(doc.base_attribute(0, "target").unwrap(), Some("_self"));
    doc.insert_before(root, b, Some(a)).unwrap();
    assert_eq!(doc.base_attribute(0, "href").unwrap(), Some("second/"));
    doc.remove_attr(b, "href").unwrap();
    assert_eq!(doc.base_attribute(0, "href").unwrap(), Some("first/"));
    doc.remove(a).unwrap();
    assert_eq!(doc.base_attribute(0, "href").unwrap(), None);
    let mut doc = Document::parse("<div id=h></div>").unwrap();
    let h = doc.find_id("h").unwrap();
    assert_eq!(doc.base_attribute(0, "href").unwrap(), None);
    doc.set_inner_html(h, "<base href='late/'>").unwrap();
    assert_eq!(doc.base_attribute(0, "href").unwrap(), Some("late/"));
}
