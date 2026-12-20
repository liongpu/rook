use rook_dom::Document;
fn id(d: &Document, name: &str) -> usize {
    d.find_id(name).unwrap()
}
#[test]
fn native_radio_named_lists_follow_owner_id_name_and_checked_state() {
    let mut d=Document::parse("<form id=f><input id=x name=g type=radio value=a checked><input id=y name=g type=radio value=b><input id=g value=ignored></form><form id=h></form>").unwrap();
    let (f, x, y) = (id(&d, "f"), id(&d, "x"), id(&d, "y"));
    assert_eq!(d.named_controls(f, "g").unwrap().len(), 3);
    d.set_radio_list_value(f, "g", "b").unwrap();
    assert_eq!(d.radio_list_value(f, "g").unwrap(), "b");
    assert!(!d.checked(x).unwrap());
    assert!(d.checked(y).unwrap());
    d.set_attr_ns(y, "", "form", "h").unwrap();
    assert_eq!(d.radio_list_value(f, "g").unwrap(), "");
    assert_eq!(d.named_controls(f, "g").unwrap().len(), 2);
    assert!(d.radio_list_value(x, "g").is_err());
}
#[test]
fn large_radio_collection_value_resolves_native_group_once() {
    let source = format!(
        "<form id=f>{}</form>",
        (0..3000)
            .map(|n| format!(
                "<input type=radio name=g value={n}{}>",
                if n == 2999 { " checked" } else { "" }
            ))
            .collect::<String>()
    );
    let mut d = Document::parse(&source).unwrap();
    let f = id(&d, "f");
    assert_eq!(d.radio_list_value(f, "g").unwrap(), "2999");
    d.set_radio_list_value(f, "g", "0").unwrap();
    assert_eq!(d.radio_list_value(f, "g").unwrap(), "0");
}
#[test]
fn options_resize_replace_move_and_selection_are_native() {
    let mut d=Document::parse("<select id=s><option value=a>A</option><optgroup><option value=b>B</option></optgroup></select><select id=t></select>").unwrap();
    let (s, t) = (id(&d, "s"), id(&d, "t"));
    d.set_selected_index(s, -1).unwrap();
    d.set_options_length(s, 2).unwrap();
    assert!(d.selected_options(s).is_empty());
    let x = d.new_option("X", Some("x"), false, true).unwrap();
    d.set_option_index(s, 4, Some(x)).unwrap();
    assert_eq!(d.options(s).len(), 5);
    assert_eq!(d.value(s).unwrap(), "x");
    d.add_option(t, x, None, None).unwrap();
    assert_eq!(d.value(t).unwrap(), "x");
    assert_eq!(d.value(s).unwrap(), "a");
    d.set_options_length(s, 1).unwrap();
    assert_eq!(d.options(s).len(), 1);
    d.remove_option(s, 0).unwrap();
    assert!(d.selected_options(s).is_empty());
}
#[test]
fn option_text_and_constructor_default_flags_are_distinct() {
    let mut d = Document::parse("<p></p>").unwrap();
    let x = d
        .new_option(" \t A\n B\u{000b} C\r ", None, true, false)
        .unwrap();
    assert_eq!(d.option_text(x).unwrap(), "A B\u{000b} C");
    assert!(!d.selected(x).unwrap());
    d.remove_attr_ns(x, "", "selected").unwrap();
    d.set_attr_ns(x, "", "selected", "").unwrap();
    assert!(d.selected(x).unwrap());
    let script = d.element("script").unwrap();
    d.set_text(script, "hidden").unwrap();
    d.append(x, script).unwrap();
    assert_eq!(d.option_text(x).unwrap(), "A B\u{000b} C");
    assert_eq!(d.option_index(x).unwrap(), 0);
}
#[test]
fn options_reject_bounds_and_foreign_reference_without_allocating() {
    let mut d = Document::parse("<select id=s><option>A</option></select><p id=p></p>").unwrap();
    let (s, p) = (id(&d, "s"), id(&d, "p"));
    let x = d.new_option("X", None, false, false).unwrap();
    let size = d.len();
    assert!(d.set_options_length(s, 4097).is_err());
    assert!(d.set_option_index(s, 4096, Some(x)).is_err());
    assert!(
        d.add_option(s, x, Some(p), None)
            .unwrap_err()
            .contains("NotFound")
    );
    assert_eq!(d.len(), size);
    assert_eq!(d.options(s).len(), 1);
    d.set_option_index(s, u32::MAX, None).unwrap();
    assert_eq!(d.options(s).len(), 1);
}
