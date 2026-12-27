use rook_dom::{Document, Kind, MAX_DOM_BYTES, MAX_NODES, Namespace};
fn id(d: &Document, name: &str) -> usize {
    d.find_id(name).unwrap()
}
fn clone(d: &mut Document, n: usize, deep: bool) -> usize {
    d.clone_node(
        n,
        deep,
        "https://owned.test/docs/page#old",
        "https://owned.test/docs/page#old",
    )
    .unwrap()
    .root
}
#[test]
fn fresh_native_identity_namespace_attributes_and_character_nodes() {
    let mut d=Document::parse("<main id=root>A<!-- C --><svg xmlns:xlink='http://www.w3.org/1999/xlink'><use xlink:href='#a'/></svg></main>").unwrap();
    let root = id(&d, "root");
    let before = d.outer_html(root).unwrap();
    let rev = d.revision();
    let c = clone(&mut d, root, true);
    assert_ne!(c, root);
    assert!(d.revision() > rev);
    assert_eq!(d.outer_html(c).unwrap(), before);
    assert_eq!(d.node(c).unwrap().parent, None);
    assert!(!d.connected(c));
    assert!(!d.is_connected(c));
    assert_eq!(d.node_document(c).unwrap(), 0);
    let svg = d.node(c).unwrap().children[2];
    assert_eq!(d.node(svg).unwrap().namespace, Namespace::Svg);
    assert_ne!(d.node(c).unwrap().children, d.node(root).unwrap().children);
    let p = d.processing_instruction("target", "payload").unwrap();
    let pc = clone(&mut d, p, false);
    assert_eq!(d.text_content(pc).unwrap(), "payload");
    assert!(
        matches!(&d.node(pc).unwrap().kind,Kind::ProcessingInstruction(data) if data.0=="target")
    );
    let shallow = clone(&mut d, root, false);
    assert!(d.node(shallow).unwrap().children.is_empty());
}
#[test]
fn control_cloning_copies_only_required_state() {
    let mut d=Document::parse("<form><input id=i value=seed><input id=a type=radio name=g checked><input id=b type=radio name=g checked><select id=s><option>A</option><option>B</option></select></form>").unwrap();
    let i = id(&d, "i");
    d.set_value_units(i, vec![0xd800, 88]).unwrap();
    d.set_selection(i, 1, 2, rook_dom::Direction::Backward)
        .unwrap();
    d.set_indeterminate(i, true).unwrap();
    d.set_custom_validity(i, "bad").unwrap();
    let c = clone(&mut d, i, false);
    assert_eq!(d.value_units(c).unwrap(), vec![0xd800, 88]);
    assert_eq!(d.selection(c).unwrap().unwrap().start, 0);
    assert!(d.indeterminate(c).unwrap());
    assert!(d.validity(c).unwrap().valid);
    let a = id(&d, "a");
    assert!(!d.checked(a).unwrap());
    let ac = clone(&mut d, a, false);
    assert!(!d.checked(ac).unwrap());
    let s = id(&d, "s");
    d.set_selected_index(s, 1).unwrap();
    let sc = clone(&mut d, s, true);
    assert_eq!(d.value(sc).unwrap(), "A");
    assert_eq!(d.selected_options(sc), vec![d.options(sc)[0]]);
    let backup = d.activation_checks(c).unwrap();
    assert!(backup.is_none()); // text state has no checkbox activation.
}
#[test]
fn textarea_raw_value_and_dirty_flag_are_separate() {
    let mut d = Document::parse("<textarea id=t>ABC</textarea>").unwrap();
    let t = id(&d, "t");
    let fresh = clone(&mut d, t, false);
    assert_eq!(d.value(fresh).unwrap(), "ABC");
    assert_eq!(d.text_content(fresh).unwrap(), "");
    d.set_text(fresh, "DEF").unwrap();
    assert_eq!(d.value(fresh).unwrap(), "DEF");
    d.set_value(t, "XYZ").unwrap();
    let dirty = clone(&mut d, t, false);
    assert_eq!(d.value(dirty).unwrap(), "XYZ");
    d.set_text(dirty, "DEF").unwrap();
    assert_eq!(d.value(dirty).unwrap(), "XYZ");
}
#[test]
fn templates_have_one_inert_owner_and_independent_deep_content() {
    let mut d =
        Document::parse("<template id=t><template id=n><input></template><p>A</p></template>")
            .unwrap();
    let t = id(&d, "t");
    let content = d.template_content(t).unwrap();
    let owner = d.node_document(content).unwrap();
    assert_ne!(owner, 0);
    assert_eq!(
        d.document_metadata(owner).unwrap().unwrap().url,
        "about:blank"
    );
    assert_eq!(
        d.node_document(d.node(content).unwrap().children[0])
            .unwrap(),
        owner
    );
    let c = clone(&mut d, t, true);
    let cc = d.template_content(c).unwrap();
    assert_ne!(cc, content);
    assert_eq!(d.node_document(cc).unwrap(), owner);
    assert_eq!(d.inner_html(c).unwrap(), d.inner_html(t).unwrap());
    let nested = d.node(cc).unwrap().children[0];
    assert_eq!(
        d.node_document(d.template_content(nested).unwrap())
            .unwrap(),
        owner
    );
    let shallow = clone(&mut d, t, false);
    assert!(
        d.node(d.template_content(shallow).unwrap())
            .unwrap()
            .children
            .is_empty()
    );
    d.set_inner_html(t, "<template><b>new</b></template>")
        .unwrap();
    assert_eq!(
        d.node_document(d.template_content(t).unwrap()).unwrap(),
        owner
    );
    assert_eq!(
        d.node_document(
            d.template_content(d.node(content).unwrap().children[0])
                .unwrap()
        )
        .unwrap(),
        owner
    );
}
#[test]
fn cloned_documents_preserve_metadata_without_active_connectivity() {
    let mut d=Document::parse("<!doctype html><title>Original</title><form id=f></form><input id=i form=f><template><b>T</b></template>").unwrap();
    let result = d
        .clone_node(
            0,
            true,
            "https://owned.test/docs/page#old",
            "https://owned.test/docs/page#old",
        )
        .unwrap();
    let c = result.root;
    assert!(matches!(d.node(c).unwrap().kind, Kind::Document));
    assert_eq!(
        d.document_metadata(c).unwrap().unwrap().url,
        "https://owned.test/docs/page#old"
    );
    assert!(d.is_connected(c));
    assert!(!d.connected(c));
    assert_eq!(d.title_for(c), "Original");
    d.set_title_for(c, "Clone").unwrap();
    assert_eq!(d.title(), "Original");
    assert_eq!(d.title_for(c), "Clone");
    let input = result
        .pairs
        .iter()
        .find(|(old, _)| *old == id(&d, "i"))
        .unwrap()
        .1;
    let owner = d.form_owner(input).unwrap().unwrap();
    assert_eq!(d.node_document(input).unwrap(), c);
    assert_eq!(d.node_document(owner).unwrap(), c);
    assert!(d.is_connected(input));
    assert!(!d.connected(input));
    let shallow = clone(&mut d, 0, false);
    assert!(d.node(shallow).unwrap().children.is_empty());
}
#[test]
fn adoption_rehomes_fragments_and_nested_template_owners() {
    let mut d = Document::parse(
        "<main id=host></main><template id=t><template><input></template></template>",
    )
    .unwrap();
    let doc = clone(&mut d, 0, true);
    let target = d.query(doc, "main").unwrap()[0];
    let t = id(&d, "t");
    let copy = clone(&mut d, t, true);
    let original_inert = d.node_document(d.template_content(copy).unwrap()).unwrap();
    d.append(target, copy).unwrap();
    assert_eq!(d.node_document(copy).unwrap(), doc);
    let new_inert = d.node_document(d.template_content(copy).unwrap()).unwrap();
    assert_ne!(new_inert, original_inert);
    let content = d.template_content(copy).unwrap();
    let fragment = clone(&mut d, content, true);
    d.append(id(&d, "host"), fragment).unwrap();
    assert_eq!(d.node_document(fragment).unwrap(), 0);
    assert!(d.node(fragment).unwrap().children.is_empty());
    let nested = d.node(id(&d, "host")).unwrap().children[0];
    assert_eq!(d.node_document(nested).unwrap(), 0);
    assert_eq!(
        d.node_document(d.template_content(nested).unwrap())
            .unwrap(),
        original_inert
    );
}
#[test]
fn clone_node_and_string_overflow_do_not_partially_commit() {
    let mut d = Document::parse("<div id=x><b>A</b></div>").unwrap();
    let x = id(&d, "x");
    while d.len() < MAX_NODES - 1 {
        d.text("").unwrap();
    }
    let len = d.len();
    let revision = d.revision();
    assert!(
        d.clone_node(x, true, "about:blank", "about:blank")
            .unwrap_err()
            .contains("node limit")
    );
    assert_eq!(d.len(), len);
    assert_eq!(d.revision(), revision);
    let mut d = Document::parse("<div id=x></div>").unwrap();
    let x = id(&d, "x");
    for _ in 0..4 {
        d.set_text(x, &"A".repeat(256 * 1024)).unwrap();
    }
    let before = d.len();
    let revision = d.revision();
    let huge = "X".repeat(MAX_DOM_BYTES);
    assert!(
        d.clone_node(0, false, &huge, "about:blank")
            .unwrap_err()
            .contains("metadata limit")
    );
    assert_eq!(d.len(), before);
    assert_eq!(d.revision(), revision);
}

#[test]
fn clone_string_budget_rejects_before_copying_an_overflowing_tree() {
    let mut d = Document::parse("<div id=x></div>").unwrap();
    let x = id(&d, "x");
    let text = d.text(&"X".repeat(MAX_DOM_BYTES / 2)).unwrap();
    d.append(x, text).unwrap();
    let before = d.len();
    let revision = d.revision();
    assert!(
        d.clone_node(x, true, "about:blank", "about:blank")
            .unwrap_err()
            .contains("allocation limit")
    );
    assert_eq!(d.len(), before);
    assert_eq!(d.revision(), revision);
    assert_eq!(d.node(x).unwrap().children, vec![text]);
}
#[test]
fn cancelled_checkbox_activation_restores_indeterminate_state() {
    let mut d = Document::parse("<input id=c type=checkbox>").unwrap();
    let c = id(&d, "c");
    d.set_indeterminate(c, true).unwrap();
    let copy = clone(&mut d, c, false);
    let backup = d.activation_checks(copy).unwrap().unwrap();
    assert!(d.checked(copy).unwrap());
    assert!(!d.indeterminate(copy).unwrap());
    d.restore_checks(backup).unwrap();
    assert!(!d.checked(copy).unwrap());
    assert!(d.indeterminate(copy).unwrap());
    assert!(!d.checked(c).unwrap());
    assert!(d.indeterminate(c).unwrap());
}
#[test]
fn batch_quota_rollback_restores_document_owners_after_conversion() {
    let mut d = Document::parse("<body>").unwrap();
    let template = d.element("template").unwrap();
    let doc_a = clone(&mut d, 0, false);
    d.created_in(template, doc_a).unwrap();
    d.append(doc_a, template).unwrap();
    let observer = d.mutation_observers().create().unwrap();
    let options = serde_json::from_str(r#"{"childList":true,"attributes":true,"characterData":false,"subtree":true,"attributeOldValue":false,"characterDataOldValue":false,"attributeFilter":null}"#).unwrap();
    d.mutation_observers()
        .observe(observer, doc_a, options)
        .unwrap();
    let content = d.template_content(template).unwrap();
    let old_owner = d.node_document(content).unwrap();
    let doc_b = clone(&mut d, 0, false);
    let target = d.element("main").unwrap();
    d.created_in(target, doc_b).unwrap();
    d.append(doc_b, target).unwrap();
    while d.len() < MAX_NODES - 2 {
        d.text("").unwrap();
    }
    let len = d.len();
    let revision = d.revision();
    let result = d.mutate(
        target,
        rook_dom::Mutation::Append,
        vec![
            rook_dom::MutationArg::Node { node: template },
            rook_dom::MutationArg::Text(String::new()),
        ],
    );
    assert!(result.unwrap_err().contains("node limit"));
    assert_eq!(d.len(), len);
    assert_eq!(d.revision(), revision);
    assert_eq!(d.node_document(template).unwrap(), doc_a);
    assert_eq!(d.node_document(content).unwrap(), old_owner);
    assert_eq!(d.node(template).unwrap().parent, Some(doc_a));
    assert!(d.node(target).unwrap().children.is_empty());
    assert!(
        d.mutation_observers()
            .take(observer, false)
            .unwrap()
            .is_empty()
    );
    assert!(!d.schedule_mutation_delivery().unwrap());
}

#[test]
fn bounded_malformed_clone_adoption_structural_smoke() {
    // Deterministic hostile fragment grammar, not a sustained fuzzing claim.
    let tokens = [
        "<div>",
        "</div>",
        "<p>A&amp;B",
        "<!-- C -->",
        "<template>",
        "</template>",
        "<input value='seed' checked>",
        "<textarea>X</textarea>",
        "<svg><use href='#x'/></svg>",
        "<select><option selected>A<option>B</select>",
        "</table>",
        "<b data-x='1'>",
        "</b>",
        "<script>void 0</script>",
        "<form id=f>",
        "</form>",
    ];
    let mut seed = 0x726f6f6b_u64;
    for case in 0..512 {
        let mut html = String::from("<!doctype html><main id=source>");
        for _ in 0..32 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            html.push_str(tokens[(seed >> 32) as usize % tokens.len()]);
        }
        html.push_str("</main>");
        let mut d = Document::parse(&html).unwrap();
        let original = d.outer_html(d.query(0, "html").unwrap()[0]).unwrap();
        let result = d
            .clone_node(0, true, "https://owned.test/", "https://owned.test/")
            .unwrap();
        let root = result.root;
        assert_eq!(
            d.outer_html(d.query(root, "html").unwrap()[0]).unwrap(),
            original,
            "case {case}"
        );
        assert_eq!(
            d.outer_html(d.query(0, "html").unwrap()[0]).unwrap(),
            original,
            "source mutated {case}"
        );
        let mapping: std::collections::BTreeMap<_, _> = result.pairs.iter().copied().collect();
        assert_eq!(mapping.len(), result.pairs.len());
        for (&old, &new) in &mapping {
            assert_ne!(old, new);
            let a = d.node(old).unwrap();
            let b = d.node(new).unwrap();
            assert_eq!(a.namespace, b.namespace);
            assert_eq!(
                a.children.iter().map(|id| mapping[id]).collect::<Vec<_>>(),
                b.children
            );
            assert_eq!(a.parent.and_then(|id| mapping.get(&id).copied()), b.parent);
            if let Some(content) = a.template_content {
                assert_eq!(b.template_content, Some(mapping[&content]));
                assert_eq!(d.node(mapping[&content]).unwrap().template_host, Some(new));
                assert_ne!(d.node_document(mapping[&content]).unwrap(), root);
            }
        }
        // Moving a copied non-document subtree must rehome it without altering
        // the source document or duplicating IDs/template-content host links.
        if let Some(&main) = mapping.get(&id(&d, "source")) {
            d.append(0, main).unwrap_err(); // A second root element is rejected atomically.
            assert_eq!(
                d.outer_html(d.query(root, "html").unwrap()[0]).unwrap(),
                original
            );
            let target = d.query(0, "body").unwrap()[0];
            d.append(target, main).unwrap();
            assert_eq!(d.node_document(main).unwrap(), 0);
            assert!(d.connected(main));
        }
    }
}
