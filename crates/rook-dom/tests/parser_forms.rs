use rook_dom::{Document, Mutation, MutationArg, Namespace, Token};
fn id(d: &Document, name: &str) -> usize {
    d.find_id(name).unwrap()
}
#[test]
fn form_pointer_ignores_nested_start_and_end_removes_only_form_stack_entry() {
    let d =
        Document::parse("<form id=a><div id=d><form id=b><input id=x></form><input id=y></div>")
            .unwrap();
    assert!(d.find_id("b").is_none());
    assert_eq!(d.form_owner(id(&d, "x")).unwrap(), Some(id(&d, "a")));
    assert_eq!(d.form_owner(id(&d, "y")).unwrap(), Some(id(&d, "a")));
    assert_eq!(d.node(id(&d, "y")).unwrap().parent, Some(id(&d, "d")));
}
#[test]
fn table_owner_is_not_an_ancestor_and_moves_with_shared_subtree_only() {
    let mut d=Document::parse("<div id=group><table id=t><form id=f><tr><td><input id=x name=x value=one></table></form></div><form id=other></form>").unwrap();
    let (f, x, g, other) = (id(&d, "f"), id(&d, "x"), id(&d, "group"), id(&d, "other"));
    assert!(d.node(f).unwrap().children.is_empty());
    assert_eq!(d.form_owner(x).unwrap(), Some(f));
    assert_eq!(d.form_controls(f).unwrap(), vec![x]);
    assert_eq!(
        d.form_entries(f, None).unwrap(),
        vec![("x".into(), "one".into())]
    );
    d.remove(g).unwrap();
    assert_eq!(d.form_owner(x).unwrap(), Some(f));
    d.append(other, g).unwrap();
    assert_eq!(d.form_owner(x).unwrap(), Some(f));
    d.remove(f).unwrap();
    assert_eq!(d.form_owner(x).unwrap(), Some(other));
    d.append(3, f).unwrap();
    assert_eq!(d.form_owner(x).unwrap(), Some(other));
    assert!(d.form_controls(f).unwrap().is_empty());
}
#[test]
fn parser_form_pointer_survives_script_relocation_but_never_crosses_roots() {
    let mut d = Document::new();
    let p =
        rook_dom::Parser::new("<form id=f><div id=d><script></script><input id=x></div></form>")
            .unwrap();
    for t in p {
        if d.push(t.unwrap()).unwrap().is_some() {
            let div = id(&d, "d");
            d.append(3, div).unwrap();
        }
    }
    d.finish().unwrap();
    assert_eq!(d.form_owner(id(&d, "x")).unwrap(), Some(id(&d, "f")));
    let mut d = Document::new();
    let p =
        rook_dom::Parser::new("<form id=f><div id=d><script></script><input id=x></div></form>")
            .unwrap();
    let mut div = 0;
    for t in p {
        if d.push(t.unwrap()).unwrap().is_some() {
            div = id(&d, "d");
            d.remove(div).unwrap();
        }
    }
    d.finish().unwrap();
    let x = d.query(div, "input").unwrap()[0];
    assert_eq!(d.form_owner(x).unwrap(), None);
}
#[test]
fn form_attribute_resets_magic_owner_only_in_null_namespace() {
    let mut d = Document::parse("<table><form id=f><tr><td><input id=x></table></form>").unwrap();
    let (f, x) = (id(&d, "f"), id(&d, "x"));
    d.set_attr_ns(x, "urn:owned", "p:form", "absent").unwrap();
    assert_eq!(d.form_owner(x).unwrap(), Some(f));
    d.remove_attr(x, "form").unwrap();
    assert_eq!(d.form_owner(x).unwrap(), Some(f));
    d.set_attr(x, "form", "missing").unwrap();
    assert_eq!(d.form_owner(x).unwrap(), None);
    d.remove_attr(x, "form").unwrap();
    assert_eq!(d.form_owner(x).unwrap(), None);
}
#[test]
fn fragment_context_uses_ancestor_form_pointer_without_magic_associations() {
    let mut d =
        Document::parse("<form id=f><div id=host></div></form><div id=other></div>").unwrap();
    let (f, h) = (id(&d, "f"), id(&d, "host"));
    d.set_inner_html(
        h,
        "<form id=ignored><input id=x></form><form id=inner><input id=y></form>",
    )
    .unwrap();
    assert!(d.find_id("ignored").is_none());
    assert_eq!(d.form_owner(id(&d, "x")).unwrap(), Some(f));
    assert_eq!(d.form_owner(id(&d, "y")).unwrap(), Some(id(&d, "inner")));
    d.set_inner_html(
        id(&d, "other"),
        "<table><form id=tableform><tr><td><input id=z></table>",
    )
    .unwrap();
    assert_eq!(d.form_owner(id(&d, "z")).unwrap(), None);
}
#[test]
fn owner_budget_and_fragment_or_batch_failure_preserve_native_state() {
    let mut d = Document::parse(&format!(
        "<table id=t><form id=f><tr><td>{}</table></form><div id=host>before</div>",
        (0..96)
            .map(|i| format!("<input id=i{i}>"))
            .collect::<String>()
    ))
    .unwrap();
    let (f, t, h, x) = (id(&d, "f"), id(&d, "t"), id(&d, "host"), id(&d, "i0"));
    let a = d.element("div").unwrap();
    let mut rejected = false;
    for _ in 0..1000 {
        if let Err(e) = d.remove(t) {
            assert!(e.contains("parser form association work limit"));
            rejected = true;
            break;
        }
        d.append(a, t).unwrap();
    }
    assert!(rejected);
    let rev = d.revision();
    let html = d.inner_html(h).unwrap();
    assert!(d.set_inner_html(h, "new").is_err());
    assert_eq!(d.inner_html(h).unwrap(), html);
    assert_eq!(d.revision(), rev);
    assert_eq!(d.form_owner(x).unwrap(), Some(f));
    let before = d.node(t).unwrap().parent;
    assert!(
        d.mutate(
            h,
            Mutation::ReplaceChildren,
            vec![MutationArg::Node { node: t }]
        )
        .is_err()
    );
    assert_eq!(d.node(t).unwrap().parent, before);
    assert_eq!(d.form_owner(x).unwrap(), Some(f));
}
#[test]
fn deterministic_malformed_forms_keep_native_owner_and_tree_invariants() {
    let parts = [
        "<form>",
        "</form>",
        "<table>",
        "</table>",
        "<tr>",
        "<td>",
        "</td>",
        "<input name=x>",
        "<input form=missing>",
        "<template>",
        "</template>",
        "<div>",
        "</div>",
        "<b>",
        "</b>",
        "<select>",
        "</select>",
        "<svg>",
        "</svg>",
        " text ",
    ];
    let mut seed = 0x464f524d_u64;
    for sample in 0..3000 {
        let mut html = String::new();
        for _ in 0..(sample % 72 + 1) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            html.push_str(parts[seed as usize % parts.len()]);
        }
        if let Ok(d) = Document::parse(&html) {
            for n in 0..d.len() {
                if let Some(f) = d.form_owner(n).unwrap() {
                    assert_eq!(d.node(f).unwrap().namespace, Namespace::Html);
                    assert_eq!(d.tag(f).unwrap(), "form");
                    assert!(d.form_controls(f).unwrap().contains(&n) || d.input_type(n) == "image");
                }
                for &c in &d.node(n).unwrap().children {
                    assert_eq!(d.node(c).unwrap().parent, Some(n));
                }
            }
        }
    }
    // Token-only form end does not require a tokenizer side channel.
    let mut d = Document::new();
    d.push(Token::End("form".into())).unwrap();
    d.finish().unwrap();
}
