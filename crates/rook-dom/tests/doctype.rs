use rook_dom::{Document, Kind, MAX_DOM_BYTES, Mode, Mutation, MutationArg, Parser, Token};

#[test]
fn modes_distinguish_absent_empty_legacy_and_limited_identifiers() {
    for (src, mode) in [
        ("", Mode::Quirks),
        (" \n<!--ok-->", Mode::Quirks),
        ("<!doctype html>", Mode::NoQuirks),
        (
            "<!doctype html SYSTEM 'about:legacy-compat'>",
            Mode::NoQuirks,
        ),
        (
            "<!doctype html PUBLIC '-//W3C//DTD HTML 4.01 Transitional//EN'>",
            Mode::Quirks,
        ),
        (
            "<!doctype html PUBLIC '-//W3C//DTD HTML 4.01 Transitional//EN' ''>",
            Mode::Quirks,
        ),
        (
            "<!doctype html PUBLIC '-//W3C//DTD HTML 4.01 Transitional//EN' 'x'>",
            Mode::LimitedQuirks,
        ),
        (
            "<!doctype html PUBLIC '-//w3c//dtd xhtml 1.0 transitional//en'>",
            Mode::LimitedQuirks,
        ),
        ("<!doctype html PUBLIC 'HTML'>", Mode::Quirks),
        (
            "<!doctype html SYSTEM 'HTTP://WWW.IBM.COM/DATA/DTD/V11/IBMXHTML1-TRANSITIONAL.DTD'>",
            Mode::Quirks,
        ),
        (
            "<!doctype html PUBLIC '-//IETF//DTD HTML 2.0//en'>",
            Mode::Quirks,
        ),
        ("<!doctype svg>", Mode::Quirks),
    ] {
        assert_eq!(Document::parse(src).unwrap().mode(), mode, "{src}");
    }
    let mut d = Document::new();
    let parser = Parser::new("<!doctype html><script>0</script><p>later").unwrap();
    let mut script = false;
    for t in parser {
        if d.push(t.unwrap()).unwrap().is_some() {
            assert_eq!(d.mode(), Mode::NoQuirks);
            assert_eq!(d.doctype_data(d.doctype().unwrap()).unwrap().name, "html");
            assert!(d.query(0, "p").unwrap().is_empty());
            script = true;
        }
    }
    assert!(script);
    d.finish().unwrap();
}

#[test]
fn token_eof_bogus_and_unicode_states_preserve_flag_and_identifiers() {
    for (source, force) in [
        ("<!doctype", true),
        ("<!doctype html", true),
        ("<!doctype html PUBLIC 'x'", true),
        ("<!doctype html SYSTEM 'x'", true),
        ("<!doctype html SYSTEM 'x' garbage", false),
        ("<!doctype html unknown", true),
        ("<!doctype html SYSTEM 'x' >", false),
        ("<!doctype html PUBLIC'x''y'>", false),
        ("<!doctype html PUBLIC 'a>b'>", true),
    ] {
        let Token::Doctype(t) = Parser::new(source).unwrap().next().unwrap().unwrap() else {
            panic!("{source}")
        };
        assert_eq!(t.force_quirks, force, "{source}");
    }
    let src = "\u{feff}<!DOCTYPE H\0É SYSTEM 'a\r\n&AMP;\0'>";
    let d = Document::parse(src).unwrap();
    let t = d.doctype_data(d.doctype().unwrap()).unwrap();
    assert_eq!(t.name, "h\u{fffd}É");
    assert_eq!(t.system_id.as_deref(), Some("a\n&AMP;\u{fffd}"));
    let mut d = Document::parse("<!doctype html><div id=x></div>").unwrap();
    let x = d.find_id("x").unwrap();
    d.set_inner_html(x, "\u{feff}<!doctype html><p>x</p>")
        .unwrap();
    assert!(d.text_content(x).unwrap().starts_with('\u{feff}'));
    assert_eq!(d.mode(), Mode::NoQuirks);
}

#[test]
fn document_type_hierarchy_and_mode_survive_native_mutations() {
    let mut d = Document::parse("<!doctype html><p>x</p>").unwrap();
    let t = d.doctype().unwrap();
    let root = d.query(0, "html").unwrap()[0];
    let body = d.query(0, "body").unwrap()[0];
    let initial = d.node(0).unwrap().children.clone();
    for parent in [body, d.fragment().unwrap()] {
        assert!(
            d.append(parent, t)
                .unwrap_err()
                .starts_with("HierarchyRequestError:")
        );
        assert_eq!(d.node(0).unwrap().children, initial);
    }
    let extra = d
        .create_doctype("arbitrary/name", "", "private.dtd")
        .unwrap();
    assert!(d.insert_before(0, extra, Some(root)).is_err());
    assert!(d.append(0, t).is_err());
    d.set_text(t, "ignored").unwrap();
    assert_eq!(d.doctype_data(t).unwrap().name, "html");
    assert!(d.node(t).unwrap().children.is_empty());
    d.remove(t).unwrap();
    assert_eq!(d.doctype(), None);
    assert_eq!(d.mode(), Mode::NoQuirks);
    d.insert_before(0, extra, Some(root)).unwrap();
    assert_eq!(d.mode(), Mode::NoQuirks);
    assert!(d.insert_before(0, extra, Some(extra)).is_err());
    assert!(d.append(0, root).is_err());
    assert_eq!(d.node(0).unwrap().children, [extra, root]);
    assert_eq!(d.lookup_namespace(extra, "xml"), None);
    d.mutate(
        extra,
        Mutation::After,
        vec![MutationArg::Text("bad".into())],
    )
    .unwrap_err();
    assert_eq!(d.node(0).unwrap().children, [extra, root]);
    d.replace_child(0, t, extra).unwrap();
    assert_eq!(d.doctype(), Some(t));
}

#[test]
fn doctype_allocations_are_charged_and_failed_growth_does_not_move_tree() {
    let mut d = Document::parse("<!doctype html><p>x</p>").unwrap();
    let before = d.node(0).unwrap().children.clone();
    let n = d.len();
    assert!(
        d.create_doctype("x", &"x".repeat(MAX_DOM_BYTES), "y")
            .unwrap_err()
            .contains("allocation limit")
    );
    assert_eq!(d.len(), n);
    assert_eq!(d.node(0).unwrap().children, before);
    assert_eq!(d.mode(), Mode::NoQuirks);
    for name in ["", "1", "/", "a=b", "a::b", "🦀"] {
        assert!(d.create_doctype(name, "", "").is_ok(), "{name}");
    }
    for name in ["a b", "a\u{c}b", "\0", ">"] {
        assert!(
            d.create_doctype(name, "", "")
                .unwrap_err()
                .starts_with("InvalidCharacterError:")
        );
    }
}

#[test]
fn quirks_selectors_and_fragment_table_context_follow_document_mode() {
    for prefix in ["", "<!doctype html>"] {
        let quirks = prefix.is_empty();
        let mut d = Document::parse(&format!("{prefix}<div id=UP class='MiX'><p>x</div>")).unwrap();
        let id = d.find_id("UP").unwrap();
        assert_eq!(d.find_id("up"), None);
        assert_eq!(d.query(0, "#up.mix").unwrap().len(), usize::from(quirks));
        assert!(d.query(0, "[id=up]").unwrap().is_empty());
        d.set_inner_html(id, "<p>x<table><tr><td>y</table>z")
            .unwrap();
        assert_eq!(d.query(id, "p table").unwrap().len(), usize::from(quirks));
        let src = format!("{prefix}<p>x<table><tr><td>y</table>z");
        let d = Document::parse(&src).unwrap();
        assert_eq!(d.query(0, "p table").unwrap().len(), usize::from(quirks));
    }
}

#[test]
fn malformed_doctype_smoke_has_progress_and_bounded_consistent_native_trees() {
    let alphabet = [
        ' ', '\t', '\0', '\r', '\n', '>', '\'', '"', '<', 'É', 'a', 'S', 'P', '&', '/',
    ];
    let mut seed = 0x74e1_u64;
    for i in 0..1500 {
        let mut src = String::from("<!doctype ");
        for _ in 0..i % 70 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            src.push(alphabet[(seed as usize >> 16) % alphabet.len()]);
        }
        let tokens = Parser::fragment(&src).unwrap().collect::<Vec<_>>();
        assert!(tokens.len() <= src.len() + 1);
        if let Ok(d) = Document::parse(&src) {
            let mut seen = std::collections::BTreeSet::new();
            for &n in &d.node(0).unwrap().children {
                assert!(seen.insert(n));
                assert_eq!(d.node(n).unwrap().parent, Some(0));
            }
            assert!(
                d.node(0)
                    .unwrap()
                    .children
                    .iter()
                    .filter(|&&n| matches!(d.node(n).unwrap().kind, Kind::Doctype(_)))
                    .count()
                    <= 1
            );
            if let Some(n) = d.doctype() {
                assert!(d.node(n).unwrap().children.is_empty());
            }
        }
    }
}
