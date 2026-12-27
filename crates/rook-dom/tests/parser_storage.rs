use rook_dom::{Document, MAX_DEPTH, Namespace, Parser, Token};

#[test]
fn parser_preserves_order_duplicate_rules_and_foreign_attributes() {
    let html = r##"<DIV title="A&amp;B" CLASS="first" data-z="3" class="second" id="box">ab&amp;c<svg viewBox="0 0 2 2"><use xlink:href="#s"/></svg></DIV>"##;
    let doc = Document::parse(html).unwrap();
    let id = doc.find_id("box").unwrap();
    assert_eq!(doc.tag(id).unwrap(), "div");
    let attrs = doc.node(id).unwrap().attributes.all();
    assert!(
        attrs
            .iter()
            .all(|a| a.name == a.local && a.namespace == Namespace::None)
    );
    assert_eq!(
        attrs
            .iter()
            .map(|a| (a.name.as_str(), a.value.as_str()))
            .collect::<Vec<_>>(),
        [
            ("title", "A&B"),
            ("class", "first"),
            ("data-z", "3"),
            ("id", "box")
        ]
    );
    assert_eq!(doc.text_content(id).unwrap(), "ab&c");
    let svg = doc.query_first(id, "svg").unwrap().unwrap();
    assert_eq!(doc.attr_ns(svg, "", "viewBox").unwrap(), Some("0 0 2 2"));
    let use_id = doc.query_first(svg, "use").unwrap().unwrap();
    assert_eq!(
        doc.attr_ns(use_id, "http://www.w3.org/1999/xlink", "href")
            .unwrap(),
        Some("#s")
    );
}

#[test]
fn parser_leaf_checks_actual_parent_depth_after_a_move() {
    let mut doc = Document::new();
    for token in Parser::new("<body><div id=open>").unwrap() {
        doc.push(token.unwrap()).unwrap();
    }
    let open = doc.find_id("open").unwrap();
    let mut parent = 3;
    for _ in 0..MAX_DEPTH - 3 {
        let wrapper = doc.element("section").unwrap();
        doc.append(parent, wrapper).unwrap();
        parent = wrapper;
    }
    doc.append(parent, open).unwrap();
    let token = Parser::new("<br>").unwrap().next().unwrap().unwrap();
    assert_eq!(doc.push(token).unwrap_err(), "DOM depth limit exceeded");
    assert!(doc.node(open).unwrap().children.is_empty());
}

#[test]
fn consecutive_parser_text_merges_and_retains_its_character_data() {
    let mut doc = Document::new();
    for token in Parser::new("<body><p>").unwrap() {
        doc.push(token.unwrap()).unwrap();
    }
    doc.push(Token::Text("Rook ".to_owned())).unwrap();
    doc.push(Token::Text("Việt 🐦".to_owned())).unwrap();
    let p = doc.query_first(0, "p").unwrap().unwrap();
    assert_eq!(doc.node(p).unwrap().children.len(), 1);
    assert_eq!(doc.text_content(p).unwrap(), "Rook Việt 🐦");
}
