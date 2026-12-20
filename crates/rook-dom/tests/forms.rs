use rook_dom::{Document, MAX_FORM_BYTES, MAX_FORM_ENTRIES};
fn id(d: &Document, name: &str) -> usize {
    d.find_id(name).unwrap()
}
#[test]
fn ownership_is_dynamic_in_tree_order_and_namespace_safe() {
    let mut d=Document::parse("<input id=before form=f><form id=f><input id=a><input id=b form=g></form><form id=g></form><input id=after form=f>").unwrap();
    let f = id(&d, "f");
    assert_eq!(
        d.form_controls(f).unwrap(),
        vec![id(&d, "before"), id(&d, "a"), id(&d, "after")]
    );
    let a = id(&d, "a");
    d.set_attr_ns(a, "urn:page", "form", "g").unwrap();
    assert_eq!(d.form_owner(a).unwrap(), Some(f));
    d.set_attr_ns(a, "", "form", "g").unwrap();
    assert_eq!(d.form_owner(a).unwrap(), Some(id(&d, "g")));
    let block = d.element("p").unwrap();
    d.set_attr(block, "id", "f").unwrap();
    d.insert_before(3, block, Some(id(&d, "before"))).unwrap();
    assert_eq!(d.form_owner(id(&d, "before")).unwrap(), None);
    d.remove(block).unwrap();
    let before = id(&d, "before");
    d.remove(before).unwrap();
    d.append(f, before).unwrap();
    assert_eq!(d.form_owner(before).unwrap(), Some(f));
    d.remove(f).unwrap();
    assert_eq!(d.form_owner(before).unwrap(), Some(f));
}
#[test]
fn entries_preserve_repeats_hidden_readonly_disabled_legend_and_submitter() {
    let d=Document::parse("<form id=f><input name=a value=1><input name=a value=2 readonly><input type=hidden name=h value=z><input name=d disabled value=bad><fieldset disabled><legend><input name=legend value=yes></legend><input name=no value=bad></fieldset><input type=checkbox name=c checked><input type=checkbox name=c value=off><button id=s name=go value=yes>Go</button><button name=no value=bad>Other</button><textarea name=t>A\nB</textarea></form>").unwrap();
    assert_eq!(
        d.form_entries(id(&d, "f"), Some(id(&d, "s"))).unwrap(),
        vec![
            ("a".into(), "1".into()),
            ("a".into(), "2".into()),
            ("h".into(), "z".into()),
            ("legend".into(), "yes".into()),
            ("c".into(), "on".into()),
            ("go".into(), "yes".into()),
            ("t".into(), "A\nB".into())
        ]
    );
}
#[test]
fn current_values_checks_selects_and_reset_are_native() {
    let mut d=Document::parse("<form id=f><input id=x name=x value=old><input id=a type=radio name=r checked value=A><input id=b type=radio name=r checked value=B><select id=s name=s><option value=a>A</option><option value=b>B</option></select><textarea id=t name=t>old</textarea></form>").unwrap();
    let (f, a, b, s, x, t) = (
        id(&d, "f"),
        id(&d, "a"),
        id(&d, "b"),
        id(&d, "s"),
        id(&d, "x"),
        id(&d, "t"),
    );
    assert!(!d.checked(a).unwrap());
    assert!(d.checked(b).unwrap());
    d.set_checked(a, true).unwrap();
    assert!(!d.checked(b).unwrap());
    d.set_select_value(s, "b").unwrap();
    d.set_value(x, "😀").unwrap();
    d.set_value(t, "new\r\nline").unwrap();
    assert_eq!(
        d.form_entries(f, None).unwrap(),
        vec![
            ("x".into(), "😀".into()),
            ("r".into(), "A".into()),
            ("s".into(), "b".into()),
            ("t".into(), "new\nline".into())
        ]
    );
    d.reset_form(f).unwrap();
    assert!(d.checked(b).unwrap());
    assert_eq!(d.value(x).unwrap(), "old");
    assert_eq!(d.value(s).unwrap(), "a");
    assert_eq!(d.value(t).unwrap(), "old");
}
#[test]
fn required_custom_errors_bars_and_select_placeholder_are_native() {
    let mut d=Document::parse("<form id=f><input id=x required><input id=r required readonly><input id=h type=hidden required><select id=s required><option value=''>Choose</option><option value=z>Z</option></select><input id=a type=radio name=g required><input id=b type=radio name=g></form>").unwrap();
    let f = id(&d, "f");
    assert_eq!(d.invalid_controls(f).unwrap().len(), 4);
    assert!(!d.will_validate(id(&d, "r")));
    assert!(!d.will_validate(id(&d, "h")));
    let x = id(&d, "x");
    d.set_value(x, "ok").unwrap();
    d.set_select_value(id(&d, "s"), "z").unwrap();
    d.set_checked(id(&d, "b"), true).unwrap();
    assert!(d.invalid_controls(f).unwrap().is_empty());
    d.set_custom_validity(x, "server rejected").unwrap();
    assert!(!d.validity(x).unwrap().valid);
    d.reset_form(f).unwrap();
    assert!(d.validity(x).unwrap().custom_error);
}
#[test]
fn selectors_share_current_radio_and_option_state_on_large_forms() {
    let radios = "<input type=radio name=delivery>".repeat(2500);
    let options = "<option>Delivery</option>".repeat(1000);
    let mut doc = Document::parse(&format!(
        "<form><fieldset disabled><legend><button id=available>OK</button></legend>+         <button id=blocked>Blocked</button></fieldset>+         {radios}<select id=delivery>{options}<option id=last>Last</option></select></form>"
    ))
    .unwrap();
    let first = doc.query(0, "input").unwrap()[0];
    assert_eq!(doc.query(0, "input:indeterminate").unwrap().len(), 2500);
    assert_eq!(doc.query(0, "option:checked").unwrap().len(), 1);
    assert!(doc.action_available(id(&doc, "available")));
    assert!(!doc.action_available(id(&doc, "blocked")));
    doc.set_checked(first, true).unwrap();
    doc.set_selected(id(&doc, "last"), true).unwrap();
    assert!(doc.query(0, "input:indeterminate").unwrap().is_empty());
    assert_eq!(doc.query(0, ":checked").unwrap(), [first, id(&doc, "last")]);
}

#[test]
fn entries_are_bounded_and_unsupported_files_fail_explicitly() {
    let d = Document::parse("<form id=f><input name=file type=file></form>").unwrap();
    assert!(
        d.form_entries(id(&d, "f"), None)
            .unwrap_err()
            .contains("file")
    );
    assert!(
        Document::validate_form_entries(&vec![("x".into(), "".into()); MAX_FORM_ENTRIES + 1])
            .is_err()
    );
    assert!(Document::validate_form_entries(&[("x".into(), "z".repeat(MAX_FORM_BYTES))]).is_err());
}
#[test]
fn explicit_and_implicit_submitters_use_native_identity_and_disabled_state() {
    let mut d=Document::parse("<form id=f><input id=x><button id=b>Go</button><button id=no type=button>Other</button></form><form id=g><button id=foreign>Foreign</button></form>").unwrap();
    let (f, x, b) = (id(&d, "f"), id(&d, "x"), id(&d, "b"));
    assert_eq!(d.implicit_submit(x).unwrap(), Some(b));
    d.set_attr(b, "disabled", "").unwrap();
    assert_eq!(d.implicit_submit(x).unwrap(), None);
    d.remove(b).unwrap();
    assert_eq!(d.implicit_submit(x).unwrap(), Some(f));
    assert!(
        d.validate_submitter(f, Some(id(&d, "foreign")))
            .unwrap_err()
            .contains("NotFound")
    );
    assert!(d.validate_submitter(f, Some(id(&d, "no"))).is_err());
}

#[test]
fn large_radio_group_uses_one_owner_index_and_one_group_resolution() {
    let mut source = String::from("<form id=f></form>");
    for n in 0..3000 {
        source.push_str(&format!(
            "<input id=r{n} type=radio name=g form=f required{}>",
            if n == 2999 { " checked" } else { "" }
        ));
    }
    let mut d = Document::parse(&source).unwrap();
    let f = id(&d, "f");
    assert!(d.invalid_controls(f).unwrap().is_empty());
    assert_eq!(
        d.form_entries(f, None).unwrap(),
        vec![("g".into(), "on".into())]
    );
    d.set_checked(id(&d, "r0"), true).unwrap();
    assert!(d.checked(id(&d, "r0")).unwrap());
    assert!(!d.checked(id(&d, "r2999")).unwrap());
    assert!(d.invalid_controls(f).unwrap().is_empty());
}
