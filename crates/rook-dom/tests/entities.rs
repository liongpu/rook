use rook_dom::{Document, MAX_HTML_BYTES, Parser, Token};

fn text(source: &str) -> String {
    let d = Document::parse(&format!("<p id=x>{source}</p>")).unwrap();
    d.text_content(d.find_id("x").unwrap()).unwrap()
}

#[test]
fn all_pinned_names_in_document_data_and_quoted_attributes() {
    let data: serde_json::Value =
        serde_json::from_str(include_str!("../data/entities.json")).unwrap();
    let entries = data.as_object().unwrap();
    assert_eq!(entries.len(), 2231);
    for (name, entry) in entries {
        let expected = format!("{}!", entry["characters"].as_str().unwrap());
        let d = Document::parse(&format!("<p id=x data-v='{name}!'>{name}!</p>")).unwrap();
        let id = d.find_id("x").unwrap();
        assert_eq!(d.text_content(id).unwrap(), expected, "text {name}");
        assert_eq!(
            d.attr(id, "data-v").unwrap(),
            Some(expected.as_str()),
            "attr {name}"
        );
    }
}

#[test]
fn all_legacy_attribute_names_obey_ambiguous_suffixes() {
    let data: serde_json::Value =
        serde_json::from_str(include_str!("../data/entities.json")).unwrap();
    let mut tested = 0;
    for name in data
        .as_object()
        .unwrap()
        .keys()
        .filter(|n| !n.ends_with(';'))
    {
        for tail in ["=", "a", "A", "9"] {
            let value = format!("{name}{tail}");
            let d = Document::parse(&format!("<p id=x data-v='{value}'></p>")).unwrap();
            assert_eq!(
                d.attr(d.find_id("x").unwrap(), "data-v").unwrap(),
                Some(value.as_str())
            );
            tested += 1;
        }
    }
    assert_eq!(tested, 106 * 4);
}

#[test]
fn longest_match_is_case_sensitive_and_decodes_once() {
    assert_eq!(
        text("&notit; &notin; &notinv; &CounterClockwiseContourIntegral;"),
        "¬it; ∉ ¬inv; ∳"
    );
    assert_eq!(
        text("&AMP; &amp; &Amp; &apos &amp;lt; &unknown;"),
        "& & &Amp; &apos &lt; &unknown;"
    );
    assert_eq!(
        text("&copy= &copycat &copyÉ &nbsp! &noti"),
        "©= ©cat ©É \u{a0}! ¬i"
    );
}

#[test]
fn numeric_references_consume_all_digits_and_apply_unicode_rules() {
    assert_eq!(text("&#65 &#x41! &#X1F30A; &#00065;"), "A A! 🌊 A");
    assert_eq!(
        text("&#0;&#xD800;&#xDFFF;&#x110000;&#999999999999999999999999;"),
        "�����"
    );
    assert_eq!(
        text("&#13;&#10;&#xFDD0;&#x10FFFF;&#1;"),
        "\r\n\u{fdd0}\u{10ffff}\u{1}"
    );
    assert_eq!(
        text("&#; &#x; &#Xz &#-1; &#x+41; &#１２;"),
        "&#; &#x; &#Xz &#-1; &#x+41; &#１２;"
    );
    assert_eq!(text("&#x80;&#128;&#x81;&#x8D;&#x9F;"), "€€\u{81}\u{8d}Ÿ");
}

#[test]
fn raw_rcdata_comment_and_cdata_do_not_share_entity_states() {
    let d=Document::parse("<title>&notit;</title><script>const x='&copy;'</script><style>&copy;</style><!--&copy;--><textarea id=t>&NotEqualTilde;</textarea><svg id=s><![CDATA[&copy;]]></svg>").unwrap();
    assert_eq!(d.title(), "¬it;");
    assert_eq!(d.value(d.find_id("t").unwrap()).unwrap(), "≂̸");
    assert_eq!(
        d.text_content(d.query(0, "script").unwrap()[0]).unwrap(),
        "const x='&copy;'"
    );
    assert_eq!(
        d.text_content(d.query(0, "style").unwrap()[0]).unwrap(),
        "&copy;"
    );
    assert_eq!(d.text_content(d.find_id("s").unwrap()).unwrap(), "&copy;");
    assert!(
        Parser::new("<!--&copy;-->")
            .unwrap()
            .any(|t| matches!(t, Ok(Token::Comment(x)) if x=="&copy;"))
    );
}

#[test]
fn fragments_use_attribute_context_and_appropriate_rcdata_mode() {
    let mut d =
        Document::parse("<div id=x></div><textarea id=t></textarea><svg id=s></svg>").unwrap();
    let x = d.find_id("x").unwrap();
    d.set_inner_html(
        x,
        "<a data-a=&copy= data-b='&copyé'>&NotEqualTilde;&notit;</a>",
    )
    .unwrap();
    let a = d.query(x, "a").unwrap()[0];
    assert_eq!(d.attr(a, "data-a").unwrap(), Some("&copy="));
    assert_eq!(d.attr(a, "data-b").unwrap(), Some("©é"));
    assert_eq!(d.text_content(a).unwrap(), "≂̸¬it;");
    let t = d.find_id("t").unwrap();
    d.set_inner_html(t, "&copycat &#x1F30A;").unwrap();
    assert_eq!(d.text_content(t).unwrap(), "©cat 🌊");
    let s = d.find_id("s").unwrap();
    d.set_inner_html(s, "<text>&NotEqualTilde;</text>").unwrap();
    assert_eq!(d.text_content(s).unwrap(), "≂̸");
}

#[test]
fn maximum_input_unknown_names_and_long_numeric_runs_stay_bounded() {
    let prefix = "<p id=x>";
    let suffix = "</p>";
    for unit in [
        "&",
        "&CounterClockwiseContourIntegraX",
        "&unknown;",
        "&#",
        "&#x",
    ] {
        let source = unit.repeat((MAX_HTML_BYTES - prefix.len() - suffix.len()) / unit.len());
        assert_eq!(text(&source), source);
    }
    let digits = "9".repeat(MAX_HTML_BYTES - prefix.len() - suffix.len() - 2);
    assert_eq!(text(&format!("&#{digits}")), "�");
    let zeros = "0".repeat(MAX_HTML_BYTES - prefix.len() - suffix.len() - 4);
    assert_eq!(text(&format!("&#{zeros}65")), "A");
}

#[test]
fn malformed_unicode_entity_smoke_keeps_parser_and_fragment_invariants() {
    let parts = [
        "&",
        "#",
        ";",
        "not",
        "x",
        "9999999999",
        "é",
        "🌊",
        "\0",
        "<",
        "'",
        "=",
        " ",
    ];
    let mut seed = 0x12f478ac_u64;
    for _ in 0..1000 {
        let mut source = String::new();
        for _ in 0..32 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            source.push_str(parts[(seed >> 32) as usize % parts.len()]);
        }
        let _ = Document::parse(&source);
        let mut d = Document::parse("<div id=x></div>").unwrap();
        let x = d.find_id("x").unwrap();
        let _ = d.set_inner_html(x, &source);
        for id in 0..d.len() {
            let n = d.node(id).unwrap();
            for &child in &n.children {
                assert_eq!(d.node(child).unwrap().parent, Some(id));
            }
        }
    }
}
