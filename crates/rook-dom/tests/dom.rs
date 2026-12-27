use rook_dom::{Document, MAX_DEPTH, MAX_NODES, Parser};

#[test]
fn traversal_resumes_each_sibling_run_and_id_search_stays_in_scope() {
    let mut doc = Document::new();
    let root = doc.fragment().unwrap();
    let parent = doc.element("div").unwrap();
    let branch = doc.element("section").unwrap();
    let leaf = doc.element("span").unwrap();
    let text = doc.text("text").unwrap();
    let tail = doc.element("b").unwrap();
    let last = doc.element("i").unwrap();
    for (p, child) in [
        (root, parent),
        (parent, branch),
        (branch, leaf),
        (branch, text),
        (parent, tail),
        (root, last),
    ] {
        doc.append(p, child).unwrap();
    }
    for id in [parent, leaf, last] {
        doc.set_attr(id, "id", "same").unwrap();
    }
    doc.set_attr_ns(branch, "urn:other", "x:id", "same")
        .unwrap();
    assert_eq!(
        doc.descendants(root),
        [parent, branch, leaf, text, tail, last]
    );
    assert_eq!(doc.find_id("same"), None);
    assert_eq!(doc.find_id_in(root, "same"), Some(parent));
    assert_eq!(doc.find_id_in(parent, "same"), Some(leaf));
    assert_eq!(doc.find_id_in(leaf, "same"), None);
    assert_eq!(doc.descendant_ids(usize::MAX).next(), None);
    doc.insert_before(root, last, Some(parent)).unwrap();
    assert_eq!(doc.find_id_in(root, "same"), Some(last));
    doc.remove_attr(leaf, "id").unwrap();
    assert_eq!(doc.find_id_in(parent, "same"), None);
}

#[test]
fn traversal_visits_wide_and_deep_branches_once() {
    let mut doc = Document::new();
    let root = doc.fragment().unwrap();
    let mut parent = root;
    let mut expected = Vec::new();
    let mut tails = Vec::new();
    for _ in 0..MAX_DEPTH / 2 {
        let child = doc.element("div").unwrap();
        let tail = doc.text("tail").unwrap();
        doc.append(parent, child).unwrap();
        doc.append(parent, tail).unwrap();
        expected.push(child);
        tails.push(tail);
        parent = child;
    }
    for _ in 0..2048 {
        let child = doc.element("i").unwrap();
        doc.append(parent, child).unwrap();
        expected.push(child);
    }
    expected.extend(tails.into_iter().rev());
    assert!(doc.descendant_ids(root).eq(expected));
}

#[test]
fn parses_original_fixtures_and_quoted_attributes() {
    let doc = Document::parse(include_str!("../../../benchmarks/fixtures/static.html")).unwrap();
    assert_eq!(doc.title(), "Rook baseline");
    assert_eq!(
        doc.text_content(doc.find_id("heading").unwrap()).unwrap(),
        "Agent ready"
    );
    assert_eq!(doc.query(0, "a[href='/next']").unwrap().len(), 1);
    let doc = Document::parse(
        "<div id=x data-label='a > b' class='one two'>&lt; &amp; &#x1F30A;<!--comment--></div>",
    )
    .unwrap();
    let id = doc.find_id("x").unwrap();
    assert_eq!(doc.attr(id, "data-label").unwrap(), Some("a > b"));
    assert_eq!(doc.text_content(id).unwrap(), "< & 🌊");
    assert_eq!(
        doc.query(0, "body > div.one.two[data-label='a > b']")
            .unwrap(),
        [id]
    );
}

#[test]
fn raw_script_and_rcdata_are_distinct() {
    let source = "<title>A &amp; B</title><script>if (a < b) { x='&amp;'; }</script><textarea>&lt;hello&gt;</textarea>";
    let mut doc = Document::new();
    let mut scripts = Vec::new();
    for token in Parser::new(source).unwrap() {
        if let Some(id) = doc.push(token.unwrap()).unwrap() {
            scripts.push(doc.text_content(id).unwrap());
        }
    }
    doc.finish().unwrap();
    assert_eq!(doc.title(), "A & B");
    assert_eq!(scripts, ["if (a < b) { x='&amp;'; }"]);
    assert_eq!(
        doc.value(doc.query(0, "textarea").unwrap()[0]).unwrap(),
        "<hello>"
    );
    let doc =
        Document::parse("<script>const s='</scripted>';\n42;</SCRIPT ><p id=x>after</p>").unwrap();
    assert_eq!(
        doc.text_content(doc.find_id("x").unwrap()).unwrap(),
        "after"
    );
}

#[test]
fn parser_exposes_only_preceding_nodes_at_script_boundary() {
    let mut doc = Document::new();
    let mut seen = false;
    for token in
        Parser::new("<head><script>0;</script></head><body><p id=later>Later</p></body>").unwrap()
    {
        if doc.push(token.unwrap()).unwrap().is_some() {
            assert!(doc.find_id("later").is_none());
            assert!(doc.query(0, "body").unwrap().is_empty());
            seen = true;
        }
    }
    doc.finish().unwrap();
    assert!(seen);
    assert!(doc.find_id("later").is_some());
}

#[test]
fn mutations_preserve_order_reject_cycles_and_detach_subtrees() {
    let mut doc = Document::parse("<div id=parent><p id=a>A</p><p id=b>B</p></div>").unwrap();
    let parent = doc.find_id("parent").unwrap();
    let a = doc.find_id("a").unwrap();
    let b = doc.find_id("b").unwrap();
    assert!(doc.append(a, parent).is_err());
    doc.append(parent, a).unwrap();
    assert_eq!(doc.query(parent, "p").unwrap(), [b, a]);
    doc.set_text(parent, "New").unwrap();
    assert!(!doc.connected(a));
    assert!(doc.find_id("a").is_none());
    assert_eq!(doc.text_content(parent).unwrap(), "New");
    doc.set_value(b, "edited").unwrap();
    assert_eq!(doc.value(b).unwrap(), "edited");
}

#[test]
fn selectors_deduplicate_in_document_order_and_fail_on_unsupported_syntax() {
    let mut doc = Document::parse(
        "<section><div><a id=x class=one href='/a'>A</a></div><a id=y>B</a></section>",
    )
    .unwrap();
    let x = doc.find_id("x").unwrap();
    let y = doc.find_id("y").unwrap();
    assert_eq!(doc.query(0, "#y,section a,.one").unwrap(), [x, y]);
    assert_eq!(doc.query(0, "section > a").unwrap(), [y]);
    assert_eq!(doc.query(0, "a:not(div, .one)").unwrap(), [y]);
    assert_eq!(doc.query(0, "a:not(div a)").unwrap(), [y]);
    assert!(doc.query(0, "a + b").unwrap().is_empty());
    assert!(doc.query(0, "a:hover").unwrap().is_empty());
    doc.set_hover(Some(x)).unwrap();
    assert_eq!(doc.query(0, "a:hover").unwrap(), [x]);
    for selector in ["", "> a", "a >", "a:visited", "[x=", "a + > b", "a ~"] {
        assert!(doc.query(0, selector).is_err(), "{selector}");
    }
}

#[test]
fn closest_and_matches_keep_the_original_reference_and_stop_at_shadow_roots() {
    let mut doc = Document::parse(
        "<main id=outer><section id=scope><p id=inside></p></section></main><div id=host></div>",
    )
    .unwrap();
    let scope = doc.find_id("scope").unwrap();
    let inside = doc.find_id("inside").unwrap();
    let host = doc.find_id("host").unwrap();
    assert!(doc.query(scope, ":scope").unwrap().is_empty());
    assert_eq!(doc.query(scope, "main > :scope > p").unwrap(), [inside]);
    assert_eq!(doc.closest(inside, "main, section").unwrap(), Some(scope));
    assert_eq!(doc.closest(inside, ":scope > p").unwrap(), None);
    assert!(doc.matches_selector(inside, "section > :scope").unwrap());
    assert!(!doc.matches_selector(inside, "p::before").unwrap());
    assert!(
        doc.closest(inside, "[")
            .unwrap_err()
            .starts_with("SyntaxError:")
    );

    let shadow = doc.attach_shadow(host, rook_dom::ShadowMode::Open).unwrap();
    doc.append(shadow, inside).unwrap();
    assert_eq!(doc.closest(inside, "#host").unwrap(), None);
    assert_eq!(doc.closest(inside, ":scope").unwrap(), Some(inside));
    assert!(doc.query(shadow, ":scope > p").unwrap().is_empty());
}

#[test]
fn positional_filters_rank_large_sibling_lists_and_follow_mutation() {
    let mut doc = Document::parse(&format!(
        "<ul id=items>{}</ul>",
        "<li class=pick></li><li></li>".repeat(2000)
    ))
    .unwrap();
    let list = doc.find_id("items").unwrap();
    let picked = doc.query(list, ":scope > .pick").unwrap();
    let odd = doc
        .query(list, ":scope > :nth-child(odd of .pick)")
        .unwrap();
    assert_eq!(odd, picked.iter().step_by(2).copied().collect::<Vec<_>>());
    let last = doc
        .query(list, ":scope > :nth-last-child(1 of .pick)")
        .unwrap();
    assert_eq!(last, [*picked.last().unwrap()]);
    doc.remove_attr(picked[0], "class").unwrap();
    assert_eq!(
        doc.query(list, ":scope > :nth-child(1 of .pick)").unwrap(),
        [picked[1]]
    );
    assert!(
        doc.query(list, "li:nth-child(+ n)")
            .unwrap_err()
            .starts_with("SyntaxError:")
    );
    assert_eq!(doc.query(list, "li:nth-child(+/**/n)").unwrap().len(), 4000);
}

#[test]
fn bounds_cover_deep_trees_nodes_and_repetitive_doctypes() {
    assert!(
        Document::parse(&format!(
            "{}x{}",
            "<div>".repeat(MAX_DEPTH),
            "</div>".repeat(MAX_DEPTH)
        ))
        .is_err()
    );
    assert!(Document::parse(&"<br>".repeat(MAX_NODES)).is_err());
    assert!(Document::parse(&"<!doctype html>".repeat(10_000)).is_ok());
    let mut doc = Document::parse("<body>").unwrap();
    let mut parent = 3;
    let mut bounded = false;
    for _ in 0..MAX_DEPTH + 1 {
        let child = doc.element("div").unwrap();
        if doc.append(parent, child).is_err() {
            bounded = true;
            break;
        }
        parent = child;
    }
    assert!(bounded);
}

#[test]
fn malformed_unicode_inputs_do_not_panic() {
    let alphabet = [
        "<", ">", "/", "=", "'", "\"", "🌊", "ệ", "x", " ", "&", ";", "\0", "[", "!", "-",
    ];
    let mut seed = 0x2026_1214_u64;
    for _ in 0..1000 {
        let mut input = String::new();
        for _ in 0..100 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            input.push_str(alphabet[seed as usize % alphabet.len()]);
        }
        let _ = Document::parse(&input);
    }
}

#[test]
fn templates_do_not_execute_scripts_and_comments_are_not_visible_text() {
    let mut doc = Document::new();
    let mut scripts = 0;
    for token in Parser::new(
        "<body><!--private comment--><template><script>bad()</script></template><p>Visible</p>",
    )
    .unwrap()
    {
        if doc.push(token.unwrap()).unwrap().is_some() {
            scripts += 1;
        }
    }
    doc.finish().unwrap();
    assert_eq!(scripts, 0);
    assert_eq!(doc.snapshot().unwrap().text, "Visible");
}

#[test]
fn rare_node_metadata_stays_out_of_regular_slots_and_counts_toward_quota() {
    use rook_dom::{Kind, MAX_DOM_BYTES};

    assert!(size_of::<Kind>() <= size_of::<String>() + size_of::<usize>());
    let mut document = Document::new();
    let bytes = MAX_DOM_BYTES - size_of::<(String, String)>() - "target".len();
    let instruction = document
        .processing_instruction("target", &"x".repeat(bytes))
        .unwrap();
    assert!(matches!(&document.node(instruction).unwrap().kind,
                    Kind::ProcessingInstruction(data) if data.1.len() == bytes));
    assert_eq!(
        document.text("x").unwrap_err(),
        "DOM allocation limit exceeded"
    );
}

#[test]
fn logical_selectors_match_complex_branches_and_keep_tree_scope() {
    let mut doc = Document::parse(
        r#"<!doctype html><main><section>
        <p id=a>A</p><!-- skip --><p id=b>B</p><span id=c>C</span><p id=d>D</p>
        </section><p id=123>E</p><template><p id=inert>inert</p></template></main>"#,
    )
    .unwrap();
    let section = doc.query(0, "section").unwrap()[0];
    let (a, b, c, d) = (
        doc.find_id("a").unwrap(),
        doc.find_id("b").unwrap(),
        doc.find_id("c").unwrap(),
        doc.find_id("d").unwrap(),
    );
    assert_eq!(
        doc.query(
            section,
            r#":is(, main section > #a, :rook-unknown(")"), #123, #a + #b, #a ~ #c, ::before, )"#
        )
        .unwrap(),
        [a, b, c]
    );
    assert_eq!(
        doc.query(0, "section :where(#a ~ p):not(section > #b)")
            .unwrap(),
        [d]
    );
    assert_eq!(
        doc.query(0, "p:is(p):not(:where(section > p))")
            .unwrap()
            .len(),
        1
    );
    assert!(
        doc.query(0, ":is(, :rook-unknown(), ::before)")
            .unwrap()
            .is_empty()
    );
    assert!(doc.query(0, ":is()").unwrap().is_empty());
    assert!(doc.query(0, "p:not()").is_err());
    assert!(doc.query(0, "p:not(#b, :rook-unknown())").is_err());
    assert!(doc.query(0, "p, :rook-unknown()").is_err());
    assert!(doc.query(0, "#123").is_err());
    assert!(doc.query(0, ":is(#inert)").unwrap().is_empty());
    doc.append(section, a).unwrap();
    assert!(doc.query(0, ":is(#a + #b, #a ~ #c)").unwrap().is_empty());
    assert_eq!(doc.query(0, ":is(#c ~ #a)").unwrap(), [a]);
}

#[test]
fn selectors_bound_nested_branches_sibling_and_attribute_work() {
    let doc = Document::parse(&format!("<section>{}</section>", "<i></i>".repeat(3000))).unwrap();
    let nested = format!("{}i{}", ":is(".repeat(9), ")".repeat(9));
    assert!(doc.query(0, &nested).is_err());
    assert!(doc.query(0, ":is(#missing ~ i)").unwrap().is_empty());
    let expensive = format!(
        ":not({})",
        ["i ~ i ~ i ~ i ~ i ~ i ~ i ~ .missing"]
            .repeat(16)
            .join(",")
    );
    assert!(
        doc.query(0, &expensive)
            .unwrap_err()
            .to_string()
            .contains("selector work limit")
    );
    assert_eq!(
        doc.query(0, ":is(section > i:last-child)").unwrap().len(),
        1
    );

    let mut doc = Document::parse("<div id=long></div>").unwrap();
    let long = doc.find_id("long").unwrap();
    doc.set_attr(long, "data-value", &"a".repeat(600_000))
        .unwrap();
    let misses = ["[data-value*='aaaab' i]"; 16].join(", ");
    assert!(
        doc.query(0, "[data-value*='AAA' i]")
            .is_ok_and(|ids| ids.len() == 1)
    );
    assert_eq!(
        doc.query(0, &format!(":not(:is({misses}), :is({misses}))"))
            .unwrap_err()
            .to_string(),
        "selector work limit exceeded"
    );
}

#[test]
fn relative_selectors_share_sibling_walks_and_charge_expensive_paths() {
    let siblings = 4096;
    let doc = Document::parse(&format!(
        "<section>{}<i id=last></i></section>",
        "<i></i>".repeat(siblings - 1)
    ))
    .unwrap();
    let nodes = doc.query(0, "i").unwrap();
    assert_eq!(doc.query(0, "i:has(~ i)").unwrap(), nodes[..siblings - 1]);
    assert_eq!(
        doc.query(0, "i:has(+ #last)").unwrap(),
        [nodes[siblings - 2]]
    );

    let chain = format!("{}i", "i~".repeat(18));
    let selector = format!("#last:has({})", [chain.as_str(); 16].join(","));
    assert_eq!(
        doc.query(0, &selector).unwrap_err(),
        "selector work limit exceeded"
    );
    assert_eq!(doc.query(0, "#last").unwrap(), [nodes[siblings - 1]]);
}

#[test]
fn first_query_preserves_scope_order_and_selector_matching() {
    let mut doc = Document::parse(
        "<main id=scope><section><p id=earlier class='shared Early'>first</p></section>         <p id=later class=shared>second</p><svg><linearGradient id=gradient></linearGradient></svg></main>         <p id=outside class=shared>outside</p>",
    )
    .unwrap();
    let scope = doc.find_id("scope").unwrap();
    let earlier = doc.find_id("earlier").unwrap();
    let later = doc.find_id("later").unwrap();
    doc.insert_before(
        scope,
        later,
        doc.node(scope).unwrap().children.first().copied(),
    )
    .unwrap();

    for selector in [
        "P",
        "#EARLIER",
        ".SHARED",
        "linearGradient",
        "lineargradient",
        "#outside",
        "#scope",
        "p, #later",
        "section > .shared",
        "::before",
    ] {
        assert_eq!(
            doc.query_first(scope, selector).unwrap(),
            doc.query(scope, selector).unwrap().first().copied(),
            "{selector}"
        );
    }
    assert_eq!(doc.query_first(scope, "p").unwrap(), Some(later));
    assert_eq!(doc.query_first(scope, "#EARLIER").unwrap(), Some(earlier));
    assert_eq!(doc.query_first(scope, "#outside").unwrap(), None);
    assert_eq!(doc.query_first(scope, "#scope").unwrap(), None);
    assert_eq!(
        doc.query_first(scope, "[broken").unwrap_err(),
        doc.query(scope, "[broken").unwrap_err()
    );
}
