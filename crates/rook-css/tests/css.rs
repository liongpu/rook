use rook_css::{Declarations, Kind, parse_sheet, supported, tokenize};
#[test]
fn border_shorthands_validate_parts_and_preserve_cascade() {
    let d = Declarations::parse(
        "border: red 4px solid; border-left:2px dashed blue; border-top-width:12%",
    )
    .unwrap();
    assert_eq!(d.get("border"), "");
    assert_eq!(d.get("border-left"), "2px dashed blue");
    assert_eq!(d.get("border-width"), "4px 4px 4px 2px");
    assert_eq!(d.get("border-style"), "solid solid solid dashed");
    assert_eq!(d.get("border-top-width"), "4px");
    let pending = Declarations::parse("border:var(--edge)").unwrap();
    assert_eq!(pending.get("border"), "var(--edge)");
    assert_eq!(pending.css_text(), "border: var(--edge);");
    assert!(!supported("border", "2px 3px solid").unwrap());
    assert!(!supported("border-left-width", "-1px").unwrap());
}
#[test]
fn syntax_escapes_comments_unicode_and_error_recovery() {
    let t = tokenize(
        "/*ignored*/ c\\6flor: r\\65 d; --x: 'a\\a b'; #123 #\\31 23 url(a\\ b) url(a b)\r\n",
    )
    .unwrap();
    assert!(t.iter().any(|t| t.kind == Kind::Ident("color".into())));
    assert!(t.iter().any(|t| t.kind == Kind::Hash("123".into(), false)));
    assert!(t.iter().any(|t| t.kind == Kind::Hash("123".into(), true)));
    assert!(t.iter().any(|t| t.kind == Kind::Url("a b".into())));
    assert!(t.iter().any(|t| t.kind == Kind::Bad));
    assert_eq!(
        Declarations::parse("c\\6flor:r\\65 d;co/**/lor:blue;color:re/**/d")
            .unwrap()
            .get("color"),
        "red"
    );
    let sheet = parse_sheet("<!-- @unknown x {p {color:blue}} p { color:red } --> div{color:green")
        .unwrap();
    assert_eq!(sheet.len(), 2);
    assert_eq!(
        Declarations::parse_tokens(&sheet[1].body)
            .unwrap()
            .get("color"),
        "green"
    );
}

#[test]
fn stylesheet_parse_uses_the_callers_deadline() {
    let source = "@media(min-width:800px){p{color:red}}p::before{content:'ok'}";
    let env = rook_css::Environment::default();
    assert_eq!(
        rook_css::parse_sheet_with_deadline(source, env, Some(std::time::Instant::now()))
            .unwrap_err(),
        "execution deadline exceeded"
    );
    let rules = rook_css::parse_sheet_with_deadline(source, env, None).unwrap();
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[1].selector, "p::before");
}
#[test]
fn declarations_priority_recovery_and_atomic_shorthands() {
    let mut d=Declarations::parse("COLOR:red!important; color:blue; nope; padding:1px 2px 3px; margin:inherit 2px; color:green!important; width:-2px; height:2em").unwrap();
    assert_eq!(d.get("color"), "green");
    assert_eq!(d.priority("COLOR"), "important");
    assert_eq!(d.get("padding"), "1px 2px 3px");
    assert_eq!(d.get("padding-left"), "2px");
    assert_eq!(d.get("margin"), "");
    assert_eq!(d.get("width"), "");
    assert!(d.set("color", "blue", "").unwrap());
    assert_eq!(d.priority("color"), "");
    let before = d.clone();
    assert!(!d.set("padding", "1px nonsense", "").unwrap());
    assert_eq!(d, before);
    assert!(!d.set("color", "red!important", "").unwrap());
    assert!(!d.set("color", "red", " important ").unwrap());
    assert_eq!(d.remove("padding"), Some("1px 2px 3px".into()));
    assert_eq!(d.get("padding-top"), "");
}
#[test]
fn supported_properties_values_and_variable_grammar() {
    for (p, v) in [
        ("color", "#aabbccdd"),
        ("opacity", "150%"),
        ("padding", "1em 0"),
        ("--Case", "url(owned-no-network)"),
        ("width", "var(--size, 2px)"),
    ] {
        assert!(supported(p, v).unwrap(), "{p}:{v}");
    }
    for (p, v) in [
        ("unknown-owned", "1px"),
        ("width", "-1px"),
        ("padding", "auto"),
        ("color", "re/**/d"),
        ("color", "var(not-custom)"),
        ("color", "var(--x more)"),
        ("color", "url(x)"),
    ] {
        assert!(!supported(p, v).unwrap(), "{p}:{v}");
    }
    assert_eq!(
        Declarations::parse("--Case: red; --case:blue")
            .unwrap()
            .entries
            .len(),
        2
    );
}
#[test]
fn css_quotas_and_malformed_smoke_do_not_panic() {
    assert!(tokenize(&"x".repeat(rook_css::MAX_BYTES + 1)).is_err());
    assert!(
        Declarations::parse(&format!("color:{}red{}", "f(".repeat(80), ")".repeat(80))).is_err()
    );
    let alphabet = [
        'a', ';', '{', '}', ':', '(', ')', '/', '*', '\\', '\n', '\0', '\'', '"', '☃', 'é', '[',
        ']', '#', '!',
    ];
    let mut seed = 17u64;
    for _ in 0..2000 {
        let mut s = String::new();
        for _ in 0..80 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            s.push(alphabet[(seed >> 32) as usize % alphabet.len()]);
        }
        let _ = Declarations::parse(&s);
        let _ = parse_sheet(&s);
        let _ = rook_css::imports(&s);
        let _ = rook_css::Environment::default().matches(&s);
        let _ = rook_css::Environment::default().query(&s);
        for name in [
            "font",
            "font-variant",
            "font-synthesis",
            "font-feature-settings",
            "font-variation-settings",
        ] {
            let _ = Declarations::default().set(name, &s, "");
        }
    }
}

#[test]
fn imports_are_top_level_ordered_condition_limited_and_escape_aware() {
    assert_eq!(rook_css::imports("@charset 'utf-8';@import 'a.css';@import url( \"b.css\" ) screen;@import url(c\\2e css) all;@import 'print.css' print;div{color:red}@import 'late.css';").unwrap(),vec!["a.css","b.css","c.css"]);
    assert!(
        rook_css::imports("@owned { @import 'not.css'; }")
            .unwrap()
            .is_empty()
    );
    assert!(
        rook_css::imports("/*@import 'fake.css';*/ div{--x:'@import bad.css'}")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn media_queries_use_explicit_viewport_and_bounded_three_valued_conditions() {
    let e = rook_css::Environment {
        width: 1280,
        height: 720,
    };
    for q in [
        "",
        "screen",
        "only screen and (min-width: 60em)",
        "(width >= 1280px)",
        "(400px < width <= 1280px)",
        "(1280px >= width > 400px)",
        "(aspect-ratio:16/9)",
        "(resolution:96dpi)",
        "(orientation:landscape)",
        "not print",
        "(not (width < 1280px))",
        "(width:1280px), print",
        "((width > 100px) and (height < 800px))",
        "(unknown: a), (color)",
        "(hover:hover)",
    ] {
        assert!(e.matches(q).unwrap(), "{q}");
    }
    for q in [
        "print",
        "(max-width:600px)",
        "(width:1)",
        "not (width:potato)",
        "(400px < width > 200px)",
        "(width > 0px) and (color) or (height)",
        "(prefers-color-scheme:dark)",
        "(orientation:portrait)",
        "(color-index)",
        "only (width)",
        "not",
        "(width) trailing",
    ] {
        assert!(!e.matches(q).unwrap(), "{q}");
    }
    assert!(e.matches(&"x".repeat(4097)).is_err());
    assert!(
        rook_css::Environment {
            width: 0,
            height: 720
        }
        .validate()
        .is_err()
    );
    assert!(
        rook_css::Environment {
            width: 1,
            height: 16385
        }
        .validate()
        .is_err()
    );
}
#[test]
fn media_rules_preserve_source_order_and_bound_inactive_graphs() {
    let s = "div{color:red}@media screen and (min-width:600px){div{color:blue}@media (orientation:landscape){#x{padding:1px}}}@media print{p{color:black}}a{color:green}";
    let large = rook_css::parse_sheet_environment(
        s,
        rook_css::Environment {
            width: 1280,
            height: 720,
        },
    )
    .unwrap();
    assert_eq!(
        large
            .iter()
            .map(|r| r.selector.as_str())
            .collect::<Vec<_>>(),
        vec!["div", "div", "#x", "a"]
    );
    assert_eq!(
        rook_css::parse_sheet_environment(
            s,
            rook_css::Environment {
                width: 400,
                height: 800
            }
        )
        .unwrap()
        .len(),
        2
    );
    assert!(
        rook_css::parse_sheet(&format!("@media print{{{}}}", "p{color:red}".repeat(1025))).is_err()
    );
}
#[test]
fn viewport_lengths_resolve_against_native_environment() {
    let e = rook_css::Environment {
        width: 1000,
        height: 500,
    };
    for (value, expected) in [
        ("10vw", "100px"),
        ("10vh", "50px"),
        ("10vmin", "50px"),
        ("10vmax", "100px"),
        ("10svh", "50px"),
        ("10lvw", "100px"),
        ("10dvmin", "50px"),
    ] {
        assert!(rook_css::supported("font-size", value).unwrap());
        assert_eq!(
            rook_css::computed_length_environment(value, 16.0, 16.0, None, e),
            expected
        );
    }
    for u in ["vw", "vh", "vmin", "vmax"] {
        assert!(!rook_css::supported("padding", &format!("-1{u}")).unwrap());
    }
}

#[test]
fn font_shorthand_resets_all_subproperties_and_rejects_atomic_invalid_values() {
    let mut d=Declarations::parse("font-kerning:none;font-size-adjust:0.5;font:italic small-caps 700 condensed 16px/1.5 serif").unwrap();
    assert_eq!(d.entries.len(), 19);
    assert_eq!(
        d.get("font"),
        "italic small-caps 700 condensed 16px / 1.5 serif"
    );
    assert_eq!(d.get("font-kerning"), "auto");
    assert_eq!(d.get("font-size-adjust"), "none");
    let before = d.clone();
    for bad in [
        "bold bold 16px serif",
        "16px",
        "normal normal normal normal normal 16px serif",
        "16px / serif",
        "small-caps all-small-caps 16px serif",
        "75% 16px serif",
        "oblique 100deg 16px serif",
    ] {
        assert!(!d.set("font", bad, "").unwrap(), "{bad}");
        assert_eq!(d, before);
    }
}
#[test]
fn font_pending_wide_priority_and_independent_synthesis_state() {
    let mut d = Declarations::default();
    assert!(d.set("font", "var(--f)", "important").unwrap());
    assert_eq!(d.get("font"), "var(--f)");
    assert_eq!(d.priority("font"), "important");
    assert!(d.get("font-size").is_empty());
    d.set("font-size", "20px", "").unwrap();
    assert!(d.get("font").is_empty());
    assert!(d.priority("font").is_empty());
    assert_eq!(d.get("font-size"), "20px");
    d.set("font", "inherit", "").unwrap();
    assert_eq!(d.get("font"), "inherit");
    assert_eq!(d.get("font-optical-sizing"), "inherit");
    d.set("font-synthesis", "none", "").unwrap();
    d.set("font-palette", "dark", "").unwrap();
    d.set("font", "16px serif", "").unwrap();
    assert_eq!(d.get("font-synthesis"), "none");
    assert_eq!(d.get("font-palette"), "dark");
    assert_eq!(d.remove("font"), Some("16px serif".into()));
    assert_eq!(d.get("font-synthesis"), "none");
    assert_eq!(d.get("font-palette"), "dark");
}
#[test]
fn font_feature_values_categories_and_variation_computation() {
    let d=Declarations::parse("font-variant:small-caps tabular-nums oldstyle-nums; font-feature-settings:'liga' on,'kern' off; font-variation-settings:'wght' 700,'wdth' 75").unwrap();
    assert_eq!(d.get("font-variant-caps"), "small-caps");
    assert_eq!(d.get("font-variant-numeric"), "tabular-nums oldstyle-nums");
    assert_eq!(d.get("font-feature-settings"), "\"liga\", \"kern\" 0");
    assert_eq!(
        rook_css::computed_font_variations(&d.get("font-variation-settings")),
        "\"wdth\" 75, \"wght\" 700"
    );
    for (name, value) in [
        ("font-feature-settings", "'bad'"),
        ("font-variation-settings", "'wght'"),
        ("font-variant-numeric", "lining-nums oldstyle-nums"),
        ("font-synthesis", "style style"),
        ("font-style", "oblique 91deg"),
    ] {
        assert!(!rook_css::supported(name, value).unwrap(), "{name}:{value}");
    }
}

#[test]
fn grid_grammar_preserves_areas_and_atomic_shorthands() {
    let mut style = rook_css::Declarations::parse(concat!(
        "grid-template-columns:repeat(3,minmax(0,1fr));",
        "grid-template-areas:'a . b' 'a c b';",
        "grid-area:header;grid-column:2 / 3 span;grid-row:var(--row) !important"
    ))
    .unwrap();
    assert_eq!(
        rook_css::grid_tracks(&style.get("grid-template-columns"))
            .unwrap()
            .len(),
        3
    );
    let areas = rook_css::grid_areas(&style.get("grid-template-areas")).unwrap();
    assert_eq!((areas.rows, areas.columns), (2, 3));
    assert_eq!((areas.names["a"].rows, areas.names["b"].column), (2, 2));
    assert_eq!(
        rook_css::grid_line(&style.get("grid-column-end")).unwrap(),
        rook_css::GridLine::Span(3)
    );
    assert_eq!(style.get("grid-row"), "var(--row)");
    assert_eq!(
        rook_css::Declarations::parse(&style.css_text()).unwrap(),
        style
    );
    for value in ["'a a' 'a .'", "'a b' 'a'", "'a . a'"] {
        assert!(!style.set("grid-template-areas", value, "").unwrap());
    }
    for value in [
        "repeat(129,1fr)",
        "minmax(1fr,2fr)",
        "repeat(2,repeat(3,auto))",
    ] {
        assert!(!style.set("grid-template-columns", value, "").unwrap());
    }
    assert_eq!(style.get("grid-area"), "");
    assert_eq!(
        rook_css::Declarations::parse("grid-area:header")
            .unwrap()
            .get("grid-area"),
        "header"
    );
}

#[test]
fn calc_resolves_compatible_dimensions_and_preserves_percentages() {
    let mut style = rook_css::Declarations::default();
    assert!(style.set("top", "calc(20em * -1)", "").unwrap());
    assert_eq!(
        rook_css::computed_length(&style.get("top"), 16., 16., None),
        "-320px"
    );
    assert!(style.set("width", "calc(100% - 2px * 2)", "").unwrap());
    let computed = rook_css::computed_length(&style.get("width"), 16., 16., None);
    assert_eq!(computed, "calc(100% - 4px)");
    assert_eq!(rook_css::resolve_calc(&computed, Some(240.)), Some(236.));
    assert_eq!(rook_css::resolve_calc(&computed, None), None);
    for invalid in [
        "calc(100%-4px)",
        "calc(1px / 0)",
        "calc(1px * 2px)",
        "calc(1px + 1)",
    ] {
        assert!(!style.set("width", invalid, "").unwrap(), "{invalid}");
    }
}

#[test]
fn canonical_colors_and_integer_css_numbers_preserve_serialization() {
    for c in 0..=255 {
        let canonical = format!("rgb({c}, {}, 0)", 255 - c);
        assert_eq!(rook_css::computed_color(&canonical, "red"), canonical);
        assert_eq!(
            rook_css::computed_color(&format!("RGB({c},{},0)", 255 - c), "red"),
            canonical
        );
    }
    assert_eq!(rook_css::computed_color("currentcolor", "navy"), "navy");
    assert_eq!(
        rook_css::computed_color("rgb(001, 02, 3)", "red"),
        "rgb(1, 2, 3)"
    );
    for v in [
        -1e12, -100., -0., 0., 12., 1e12, 12.5000003, 0.0000009, 1.23456789,
    ] {
        let old = format!("{v:.6}");
        let expected = if v == 0. {
            "0"
        } else {
            old.trim_end_matches('0').trim_end_matches('.')
        };
        assert_eq!(rook_css::number(v), expected);
    }
}
