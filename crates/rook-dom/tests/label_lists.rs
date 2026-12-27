use rook_dom::Document;
fn id(d: &Document, name: &str) -> usize {
    d.query(0, &format!("#{name}")).unwrap()[0]
}
#[test]
fn label_index_agrees_with_direct_association_in_tree_order() {
    let d=Document::parse("<label id=a for=x>A</label><label id=b>B<input id=x></label><label id=c for=x>C</label><label id=bad for=absent><input id=y></label>").unwrap();
    let (index, work) = d.label_index(id(&d, "x")).unwrap();
    assert_eq!(
        index[&id(&d, "x")],
        vec![id(&d, "a"), id(&d, "b"), id(&d, "c")]
    );
    for labels in index.values() {
        for &n in labels {
            assert_eq!(
                index.iter().find(|(_, v)| v.contains(&n)).map(|(&k, _)| k),
                d.label_control(n).unwrap()
            );
        }
    }
    assert!(!index.contains_key(&id(&d, "y")));
    assert!(work < 100);
}
#[test]
fn label_index_recomputes_after_type_and_id_changes() {
    let mut d = Document::parse("<label id=l for=x></label><input id=x>").unwrap();
    let x = id(&d, "x");
    assert!(d.label_index(x).unwrap().0.contains_key(&x));
    d.set_attr_ns(x, "", "type", "hidden").unwrap();
    assert!(!d.label_index(x).unwrap().0.contains_key(&x));
    d.set_attr_ns(x, "", "type", "text").unwrap();
    d.set_attr_ns(x, "", "id", "other").unwrap();
    assert!(!d.label_index(x).unwrap().0.contains_key(&x));
}
#[test]
fn first_id_and_foreign_attributes_cannot_forge_association() {
    let mut d = Document::parse("<div id=x></div><input id=x><label id=l></label>").unwrap();
    let l = id(&d, "l");
    d.set_attr_ns(l, "urn:page", "for", "x").unwrap();
    assert!(d.label_index(l).unwrap().0.is_empty());
    d.set_attr_ns(l, "", "for", "x").unwrap();
    assert!(d.label_index(l).unwrap().0.is_empty());
}
