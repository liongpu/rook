use rook_dom::{Direction, Document, MAX_DOM_BYTES, Selection};
fn field() -> (Document, usize) {
    let d = Document::parse("<input id=x value='A😀BC'>").unwrap();
    let id = d.find_id("x").unwrap();
    (d, id)
}
#[test]
fn code_unit_ranges_preserve_split_surrogates_and_dirty_defaults() {
    let (mut d, id) = field();
    assert_eq!(d.selection(id).unwrap(), Some(Selection::default()));
    d.set_selection(id, 2, 3, Direction::Backward).unwrap();
    d.replace_range(id, vec![0x78], 2, 3, "end").unwrap();
    assert_eq!(d.value_units(id).unwrap(), [65, 0xD83D, 120, 66, 67]);
    d.set_attr(id, "value", "other").unwrap();
    assert_eq!(d.value_units(id).unwrap(), [65, 0xD83D, 120, 66, 67]);
    assert_eq!(d.selection(id).unwrap().unwrap().start, 3);
}
#[test]
fn setters_collapse_clamp_preserve_same_value_cursor_and_namespace_identity() {
    let (mut d, id) = field();
    d.set_selection(id, 99, 3, Direction::Forward).unwrap();
    assert_eq!(
        d.selection(id).unwrap().unwrap(),
        Selection {
            start: 3,
            end: 3,
            direction: Direction::Forward
        }
    );
    d.set_value(id, "A😀BC").unwrap();
    assert_eq!(d.selection(id).unwrap().unwrap().start, 3);
    d.set_attr_ns(id, "urn:page", "type", "email").unwrap();
    assert!(d.selection_supported(id));
    d.set_attr_ns(id, "", "type", "email").unwrap();
    assert_eq!(d.selection(id).unwrap(), None);
    assert!(
        d.set_selection(id, 0, 1, Direction::None)
            .unwrap_err()
            .contains("InvalidStateError")
    );
    d.set_attr_ns(id, "", "type", "unknown-invalid-type")
        .unwrap();
    assert!(d.selection_supported(id));
}
#[test]
fn replacement_modes_and_error_dirty_flag_are_native() {
    for (mode, start, end) in [
        ("select", 1, 3),
        ("start", 1, 1),
        ("end", 3, 3),
        ("preserve", 1, 4),
    ] {
        let (mut d, id) = field();
        d.set_selection(id, 3, 5, Direction::Backward).unwrap();
        d.replace_range(id, "xy".encode_utf16().collect(), 1, 4, mode)
            .unwrap();
        let s = d.selection(id).unwrap().unwrap();
        assert_eq!((s.start, s.end), (start, end), "{mode}");
    }
    let (mut d, id) = field();
    assert!(
        d.replace_range(id, vec![1], 4, 2, "end")
            .unwrap_err()
            .contains("IndexSizeError")
    );
    d.set_attr(id, "value", "changed default").unwrap();
    assert_eq!(d.value(id).unwrap(), "A😀BC");
}
#[test]
fn newlines_default_text_and_atomic_quota_replacement() {
    let mut d = Document::parse("<textarea id=x>old</textarea>").unwrap();
    let id = d.find_id("x").unwrap();
    d.set_selection(id, 0, 3, Direction::None).unwrap();
    d.set_text(id, "a").unwrap();
    assert_eq!(d.selection(id).unwrap().unwrap().end, 0);
    d.set_value(id, "a\r\nb\rc").unwrap();
    assert_eq!(d.value(id).unwrap(), "a\nb\nc");
    let (mut d, id) = field();
    d.set_selection(id, 1, 4, Direction::Backward).unwrap();
    let before = d.value_units(id).unwrap();
    let selection = d.selection(id).unwrap();
    let p = d.element("p").unwrap();
    for _ in 0..(MAX_DOM_BYTES / 65000) - 1 {
        d.set_text(p, &"x".repeat(65000)).unwrap();
    }
    let revision = d.revision();
    assert!(
        d.replace_range(id, vec![65; 65536], 0, 5, "select")
            .is_err()
    );
    assert_eq!(d.revision(), revision);
    assert_eq!(d.value_units(id).unwrap(), before);
    assert_eq!(d.selection(id).unwrap(), selection);
}
#[test]
fn native_input_gate_cancellation_revalidation_and_maxlength() {
    let (mut d, id) = field();
    d.set_focus(Some(id)).unwrap();
    d.set_selection(id, 1, 3, Direction::None).unwrap();
    assert!(d.edit_key(id, "Z").unwrap().0);
    assert_eq!(d.value(id).unwrap(), "AZBC");
    d.set_attr(id, "maxlength", "4").unwrap();
    assert!(!d.edit_key(id, "X").unwrap().0);
    d.set_attr(id, "readonly", "").unwrap();
    assert!(d.edit_plan(id, "Backspace").unwrap().is_some());
    assert!(!d.edit_key(id, "Backspace").unwrap().0);
    d.remove_attr(id, "readonly").unwrap();
    d.set_attr(id, "inert", "").unwrap();
    assert!(!d.edit_key(id, "X").unwrap().0);
}
#[test]
fn backward_scalar_rules_and_forward_graphemes_cover_unicode_sequences() {
    for (text, expected) in [
        ("e\u{301}", "e"),
        ("👩‍💻", ""),
        ("👍🏽", ""),
        ("🇻🇳", ""),
        ("1️⃣", ""),
        ("क्ष", "क्"),
        ("한", "하"),
        ("A🏽", "A"),
        ("a️", ""),
        ("e\u{301}️", "e\u{301}"),
    ] {
        let (mut d, id) = field();
        d.set_value(id, text).unwrap();
        d.set_focus(Some(id)).unwrap();
        d.edit_key(id, "Backspace").unwrap();
        assert_eq!(d.value(id).unwrap(), expected, "{text}");
        d.set_value(id, text).unwrap();
        d.set_selection(id, 0, 0, Direction::None).unwrap();
        d.edit_key(id, "Delete").unwrap();
        assert_eq!(d.selection(id).unwrap().unwrap().start, 0);
    }
}
#[test]
fn arbitrary_utf16_ranges_and_mutations_keep_offsets_bounded() {
    let mut seed = 0x12ab34cdu32;
    for _ in 0..1000 {
        let (mut d, id) = field();
        let mut units = Vec::new();
        for _ in 0..20 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            units.push((seed >> 8) as u16);
        }
        d.set_value_units(id, units).unwrap();
        d.set_focus(Some(id)).unwrap();
        d.set_selection(id, seed % 24, (seed >> 8) % 24, Direction::Backward)
            .unwrap();
        for key in [
            "Backspace",
            "Delete",
            "ArrowLeft",
            "ArrowRight",
            "Home",
            "End",
            "😀",
        ] {
            if matches!(key, "ArrowLeft" | "ArrowRight" | "Home" | "End") {
                d.move_caret(id, key).unwrap();
            } else {
                d.edit_key(id, key).unwrap();
            }
            let s = d.selection(id).unwrap().unwrap();
            assert!(s.start <= s.end && s.end as usize <= d.value_units(id).unwrap().len());
        }
    }
}

#[test]
fn snapshots_use_null_namespace_password_identity_and_hide_selection() {
    let mut d = Document::parse("<input id=x>").unwrap();
    let id = d.find_id("x").unwrap();
    d.set_attr_ns(id, "urn:page", "type", "text").unwrap();
    d.set_attr_ns(id, "", "type", "password").unwrap();
    d.remove_attr_ns(id, "", "id").unwrap();
    d.set_attr_ns(id, "urn:page", "id", "phantom").unwrap();
    d.set_attr_ns(id, "", "id", "x").unwrap();
    assert_eq!(d.find_id("x"), Some(id));
    assert_eq!(d.find_id("phantom"), None);
    assert_eq!(d.query(0, "#x[id=x]").unwrap(), vec![id]);
    assert!(d.query(0, "#phantom").unwrap().is_empty());
    d.set_value(id, "secret").unwrap();
    d.set_focus(Some(id)).unwrap();
    let snapshot = d.snapshot().unwrap();
    let node = snapshot.nodes.iter().find(|n| n.id == id).unwrap();
    assert_eq!(node.value.as_deref(), Some("<redacted>"));
    assert_eq!(node.selection, None);
    assert_eq!(
        node.attributes.get("type").map(String::as_str),
        Some("password")
    );
}
