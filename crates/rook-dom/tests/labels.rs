use rook_dom::Document;

fn id(d: &Document, name: &str) -> usize {
    d.query(0, &format!("#{name}")).unwrap()[0]
}

#[test]
fn explicit_and_implicit_associations_follow_live_native_tree() {
    let mut d = Document::parse("<label id=l for=x>Explicit</label><input id=x><label id=w><span>Wrap</span><input id=y></label>").unwrap();
    let (l, x, w, y) = (id(&d, "l"), id(&d, "x"), id(&d, "w"), id(&d, "y"));
    assert_eq!(d.label_control(l).unwrap(), Some(x));
    assert_eq!(d.label_control(w).unwrap(), Some(y));
    d.set_attr_ns(l, "", "for", "y").unwrap();
    assert_eq!(d.label_control(l).unwrap(), Some(y));
    d.set_attr_ns(y, "", "type", "hidden").unwrap();
    assert_eq!(d.label_control(l).unwrap(), None);
    assert_eq!(d.label_control(w).unwrap(), None);
}

#[test]
fn first_duplicate_id_blocks_later_labelable_matches() {
    let d = Document::parse("<label id=l for=x><input id=y></label><div id=x></div><input id=x>")
        .unwrap();
    assert_eq!(d.label_control(id(&d, "l")).unwrap(), None);
}

#[test]
fn empty_or_missing_explicit_target_does_not_fall_back_to_descendants() {
    for attr in ["for=absent", "for=''"] {
        let d = Document::parse(&format!("<label id=l {attr}><input id=x></label>")).unwrap();
        assert_eq!(d.label_control(id(&d, "l")).unwrap(), None);
    }
}

#[test]
fn non_label_receivers_and_foreign_controls_cannot_forge_association() {
    let d =
        Document::parse("<label id=l for=x></label><svg><input id=x /></svg><input id=y>").unwrap();
    assert_eq!(d.label_control(id(&d, "l")).unwrap(), None);
    assert!(!d.labelable(id(&d, "x")));
    assert!(d.label_control(id(&d, "y")).is_err());
}

#[test]
fn all_builtin_labelable_types_are_recognized() {
    for tag in [
        "input", "button", "meter", "output", "progress", "select", "textarea",
    ] {
        let d = Document::parse(&format!("<label id=l><{tag} id=x></{tag}></label>")).unwrap();
        assert_eq!(d.label_control(id(&d, "l")).unwrap(), Some(id(&d, "x")));
    }
}

#[test]
fn interactive_descendants_never_forward_label_activation() {
    for markup in [
        "<button id=x>Go</button>",
        "<input id=x>",
        "<a id=x href='/'>Link</a>",
        "<select id=x></select>",
        "<textarea id=x></textarea>",
        "<video id=x controls></video>",
        "<details id=x></details>",
        "<img id=x usemap='#m'>",
    ] {
        let d = Document::parse(&format!("<label id=l>{markup}</label>")).unwrap();
        assert_eq!(d.activation_label(id(&d, "x")).unwrap(), None, "{markup}");
    }
    let d = Document::parse("<label id=l><span id=x>Text</span><input></label>").unwrap();
    assert_eq!(d.activation_label(id(&d, "x")).unwrap(), Some(id(&d, "l")));
    assert_eq!(d.activation_label(id(&d, "l")).unwrap(), Some(id(&d, "l")));
}
