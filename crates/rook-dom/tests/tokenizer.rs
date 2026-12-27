use rook_dom::{Document, Parser, Token};
#[test]
fn tag_states_keep_first_attributes_order_null_replacement_and_literal_characters() {
    let mut p =
        Parser::new("<DiV a=1 A=2 =v 'x'=q z='&notit;&amp;' n\0='\0' data-u=x\u{b}y>").unwrap();
    let Token::Start { name, attrs, .. } = p.next().unwrap().unwrap() else {
        panic!()
    };
    assert_eq!(name, "div");
    let order: Vec<&str> = attrs.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(order, ["a", "=v", "'x'", "z", "n�", "data-u"]);
    let get = |key: &str| {
        attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .unwrap()
    };
    assert_eq!(get("a"), "1");
    assert_eq!(get("'x'"), "q");
    assert_eq!(get("z"), "&notit;&");
    assert_eq!(get("n�"), "�");
    assert_eq!(get("data-u"), "x\u{b}y");
    let mut d = Document::parse("<a=b id=x =foo=bar title=x'y>").unwrap();
    let x = d.find_id("x").unwrap();
    assert_eq!(d.tag(x).unwrap(), "a=b");
    assert_eq!(d.attr(x, "=foo").unwrap(), Some("bar"));
    assert!(d.set_attr(x, "=foo", "bad").is_err());
}
#[test]
fn eof_discards_only_incomplete_tags_and_preserves_raw_text() {
    for source in [
        "before<a",
        "before<a x",
        "before<a x=",
        "before<a x='tail>",
        "before<a /",
        "before</a x=tail",
    ] {
        let d = Document::parse(source).unwrap();
        assert_eq!(d.text_content(3).unwrap(), "before", "{source}");
        assert!(d.query(0, "a").unwrap().is_empty());
    }
    assert_eq!(
        Document::parse("x</").unwrap().text_content(3).unwrap(),
        "x</"
    );
    for (tag, text) in [
        ("textarea", "&amp;"),
        ("style", "&amp;"),
        ("plaintext", "<b>x"),
    ] {
        let d = Document::parse(&format!("<{tag}>{text}")).unwrap();
        let n = d.query(0, tag).unwrap()[0];
        assert_eq!(
            d.text_content(n).unwrap(),
            if tag == "textarea" { "&" } else { text }
        );
    }
}
#[test]
fn script_double_escape_boundaries_do_not_create_nodes_from_raw_contents() {
    for raw in [
        "<!--<script></script><input id=ghost>",
        "<!--<SCRIPT a></ScRiPt ><input id=ghost>",
        "<!--<script></script><!--<script></script><input id=ghost>",
    ] {
        let source = format!("<script>{raw}</script><p id=real>after");
        let d = Document::parse(&source).unwrap();
        assert_eq!(d.find_id("ghost"), None);
        assert!(d.find_id("real").is_some());
        let s = d.query(0, "script").unwrap()[0];
        assert_eq!(d.text_content(s).unwrap(), raw);
    }
    let d = Document::parse("<script><!--<script>--></script><p id=real>x").unwrap();
    assert!(d.find_id("real").is_some());
}
#[test]
fn null_rules_are_contextual_across_document_and_fragment_text() {
    for s in ["\u{a0}", "\u{b}"] {
        assert_eq!(
            Document::parse(&format!("<!doctype html>{s}"))
                .unwrap()
                .text_content(3)
                .unwrap(),
            s
        );
    }
    let mut d = Document::parse(
        "<div id=x>a\0b</div><svg><text id=y>a\0b</text></svg><textarea id=z>a\0b</textarea>",
    )
    .unwrap();
    for (id, expected) in [("x", "ab"), ("y", "a�b"), ("z", "a�b")] {
        let n = d.find_id(id).unwrap();
        assert_eq!(d.text_content(n).unwrap(), expected);
    }
    let x = d.find_id("x").unwrap();
    d.set_inner_html(x, "a\0b<!--x\0y--><svg><text>a\0b</text></svg>")
        .unwrap();
    assert_eq!(
        d.inner_html(x).unwrap(),
        "ab<!--x�y--><svg><text>a�b</text></svg>"
    );
}
#[test]
fn tokenizer_limits_allow_duplicate_attributes_but_reject_unbounded_names_and_unique_sets() {
    let attrs = (0..128).map(|i| format!(" a{i}=first")).collect::<String>();
    let source = format!("<div{attrs} a0=second>");
    let d = Document::parse(&source).unwrap();
    let x = d.query(0, "div").unwrap()[0];
    assert_eq!(d.attr(x, "a0").unwrap(), Some("first"));
    assert_eq!(d.node(x).unwrap().attributes.all().len(), 128);
    for source in [
        format!("<div{attrs} extra=x>"),
        format!("<{}>", "a".repeat(257)),
        format!("<p {}=x>", "a".repeat(257)),
    ] {
        assert!(
            Document::parse(&source)
                .unwrap_err()
                .contains("limit exceeded")
        );
    }
    let mut d = Document::parse("<p id=x>kept</p>").unwrap();
    let x = d.find_id("x").unwrap();
    let before = d.inner_html(x).unwrap();
    assert!(
        d.set_inner_html(x, &format!("<div{attrs} extra=x>"))
            .is_err()
    );
    assert_eq!(d.inner_html(x).unwrap(), before);
    assert!(Document::parse(&"</>".repeat(20000)).is_ok());
}
#[test]
fn malformed_tag_comment_and_raw_smoke_progresses_without_panics_or_ghost_parent_links() {
    let alphabet = [
        '<', '>', '!', '/', '?', '\'', '"', '-', '=', ' ', '\u{b}', '\0', 'É', '🦀', 'a', '&',
    ];
    let mut seed = 0x4922_u64;
    for i in 0..5000 {
        let mut s = ["<p ", "<!--", "<!", "</", "<script><!--"][i % 5].to_owned();
        for _ in 0..i % 90 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            s.push(alphabet[(seed as usize >> 16) % alphabet.len()]);
        }
        let t = Parser::fragment(&s).unwrap().collect::<Vec<_>>();
        assert!(t.len() <= s.len() + 1);
        if let Ok(d) = Document::parse(&s) {
            for id in 0..d.len() {
                let n = d.node(id).unwrap();
                for &c in &n.children {
                    assert_eq!(d.node(c).unwrap().parent, Some(id));
                    assert_ne!(id, c);
                }
            }
        }
    }
}
