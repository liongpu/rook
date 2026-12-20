use rook_dom::{Document, Kind, MAX_DEPTH, MAX_NODES, Mutation as M, MutationArg as A};
fn n(node: usize) -> A {
    A::Node { node }
}
fn t(text: &str) -> A {
    A::Text(text.into())
}
fn ids(doc: &Document, parent: usize) -> Vec<usize> {
    doc.node(parent).unwrap().children.clone()
}
#[test]
fn batch_order_duplicates_fragments_and_self_use_stable_anchors() {
    let mut d = Document::parse("<div id=p><i id=a>A</i><b id=b>B</b><u id=c>C</u></div>").unwrap();
    let p = d.find_id("p").unwrap();
    let a = d.find_id("a").unwrap();
    let b = d.find_id("b").unwrap();
    let c = d.find_id("c").unwrap();
    d.mutate(b, M::Before, vec![n(a), n(b), n(a)]).unwrap();
    assert_eq!(ids(&d, p), [b, a, c]);
    d.mutate(b, M::After, vec![n(c), n(b)]).unwrap();
    assert_eq!(ids(&d, p), [c, b, a]);
    d.mutate(b, M::ReplaceWith, vec![n(b), n(c), t("!")])
        .unwrap();
    assert_eq!(d.text_content(p).unwrap(), "BC!A");
    let f = d.fragment().unwrap();
    d.mutate(f, M::Append, vec![n(a), t("Tail")]).unwrap();
    d.mutate(p, M::Prepend, vec![n(f), n(f)]).unwrap();
    assert!(ids(&d, f).is_empty());
    assert_eq!(d.text_content(p).unwrap(), "ATailBC!");
}
#[test]
fn hierarchy_errors_keep_conversion_effects_but_not_failed_final_insert() {
    let mut d = Document::parse("<div id=p><i id=a>A</i><b id=b>B</b></div>").unwrap();
    let p = d.find_id("p").unwrap();
    let a = d.find_id("a").unwrap();
    let b = d.find_id("b").unwrap();
    let e = d.mutate(p, M::Append, vec![n(a), n(0), n(b)]).unwrap_err();
    assert!(e.starts_with("HierarchyRequestError:"));
    assert_eq!(ids(&d, p), [b]);
    let fragment = d.node(a).unwrap().parent.unwrap();
    assert!(matches!(d.node(fragment).unwrap().kind, Kind::Fragment));
    assert_eq!(ids(&d, fragment), [a]);
    let e = d.mutate(0, M::Append, vec![n(b), t("text")]).unwrap_err();
    assert!(e.starts_with("HierarchyRequestError:"));
    assert!(ids(&d, p).is_empty());
    assert!(!d.connected(b));
    let before = d.revision();
    assert!(d.mutate(p, M::Append, vec![n(p)]).is_err());
    assert_eq!(d.revision(), before);
}
#[test]
fn document_replacement_validates_excluding_removed_children() {
    let mut d = Document::parse("<p>Old</p>").unwrap();
    let root = d.query(0, "html").unwrap()[0];
    assert!(
        d.append(0, root)
            .unwrap_err()
            .starts_with("HierarchyRequestError:")
    );
    let replacement = d.element("html").unwrap();
    d.replace_child(0, replacement, root).unwrap();
    assert_eq!(ids(&d, 0), [replacement]);
    assert_eq!(d.node(root).unwrap().parent, None);
    d.mutate(0, M::ReplaceChildren, vec![n(root)]).unwrap();
    assert_eq!(ids(&d, 0), [root]);
    let f = d.fragment().unwrap();
    let x = d.element("div").unwrap();
    let y = d.element("div").unwrap();
    d.append(f, x).unwrap();
    d.append(f, y).unwrap();
    assert!(d.replace_child(0, f, root).is_err());
    assert_eq!(ids(&d, 0), [root]);
    assert_eq!(ids(&d, f), [x, y]);
    assert!(d.mutate(0, M::ReplaceChildren, vec![t("bad")]).is_err());
    assert_eq!(ids(&d, 0), [root]);
    d.mutate(0, M::ReplaceChildren, vec![]).unwrap();
    assert!(ids(&d, 0).is_empty());
}
#[test]
fn quota_rollback_restores_every_touched_link_and_allocation_credit() {
    let mut d =
        Document::parse("<div id=p><input id=a value=abc></div><div id=deep></div>").unwrap();
    let p = d.find_id("p").unwrap();
    let a = d.find_id("a").unwrap();
    let mut deep = d.find_id("deep").unwrap();
    for _ in 0..MAX_DEPTH - 6 {
        let child = d.element("div").unwrap();
        d.append(deep, child).unwrap();
        deep = child;
    }
    let subtree = d.element("section").unwrap();
    let mut cursor = subtree;
    for _ in 0..10 {
        let child = d.element("span").unwrap();
        d.append(cursor, child).unwrap();
        cursor = child;
    }
    d.append(p, subtree).unwrap();
    d.set_focus(Some(a)).unwrap();
    d.edit_key(a, "Z").unwrap();
    d.set_selection(a, 1, 2, rook_dom::Direction::Backward)
        .unwrap();
    let len = d.len();
    let revision = d.revision();
    let old = ids(&d, p);
    for method in [M::Append, M::Prepend] {
        assert!(
            d.mutate(deep, method, vec![n(subtree)])
                .unwrap_err()
                .contains("depth limit exceeded")
        );
        assert_eq!(ids(&d, p), old);
        assert_eq!(d.revision(), revision);
        assert_eq!(d.node(subtree).unwrap().parent, Some(p));
    }
    assert!(
        d.mutate(deep, M::Append, vec![n(a), n(subtree), t("new")])
            .unwrap_err()
            .contains("depth limit exceeded")
    );
    assert_eq!(d.len(), len);
    assert_eq!(d.revision(), revision);
    assert_eq!(d.focused(), Some(a));
    assert_eq!(
        d.selection(a).unwrap().unwrap(),
        rook_dom::Selection {
            start: 1,
            end: 2,
            direction: rook_dom::Direction::Backward
        }
    );
    assert_eq!(ids(&d, p), old);
    assert_eq!(d.node(a).unwrap().parent, Some(p));
    assert_eq!(d.node(subtree).unwrap().parent, Some(p));
    assert!(d.commit_control(a).unwrap()); // User-edit baseline/flag survived rollback.
    assert!(!d.commit_control(a).unwrap());
    assert!(ids(&d, deep).is_empty());
    while d.len() < MAX_NODES {
        d.element("x").unwrap();
    }
    let revision = d.revision();
    assert!(d.mutate(p, M::ReplaceChildren, vec![t("bad")]).is_err());
    assert_eq!(d.revision(), revision);
    assert_eq!(ids(&d, p), old);
}
#[test]
fn template_cycles_detached_children_and_validation_error_priority() {
    let mut d = Document::parse("<p id=p>P</p>").unwrap();
    let template = d.element("template").unwrap();
    let content = d.template_content(template).unwrap();
    assert!(d.mutate(content, M::Append, vec![n(template)]).is_err());
    assert_eq!(d.node(template).unwrap().parent, None);
    let detached = d.element("b").unwrap();
    let len = d.len();
    let revision = d.revision();
    assert!(
        d.mutate(detached, M::Before, vec![t("ignored")])
            .unwrap()
            .is_empty()
    );
    assert_eq!(d.len(), len);
    assert_eq!(d.revision(), revision);
    let text = d.text("x").unwrap();
    let p = d.find_id("p").unwrap();
    assert!(
        d.replace_child(text, p, 0)
            .unwrap_err()
            .starts_with("HierarchyRequestError:")
    );
    assert!(
        d.replace_child(p, detached, text)
            .unwrap_err()
            .starts_with("NotFoundError:")
    );
}
#[test]
fn randomized_mutations_preserve_unique_parents_and_bounded_acyclic_paths() {
    let mut d = Document::parse("<div id=p></div><div id=q></div>").unwrap();
    let p = d.find_id("p").unwrap();
    let q = d.find_id("q").unwrap();
    let mut nodes = vec![p, q];
    for _ in 0..16 {
        let node = d.element("span").unwrap();
        d.append(p, node).unwrap();
        nodes.push(node);
    }
    let mut seed = 0x20261215u64;
    for index in 0..1000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let target = nodes[seed as usize % nodes.len()];
        let arg = nodes[(seed >> 8) as usize % nodes.len()];
        let kind = [
            M::Append,
            M::Prepend,
            M::ReplaceChildren,
            M::Before,
            M::After,
            M::ReplaceWith,
        ][index % 6];
        let _ = d.mutate(target, kind, vec![n(arg), t("x"), n(arg)]);
        let mut occurrences = vec![0; d.len()];
        for id in 0..d.len() {
            for &child in &d.node(id).unwrap().children {
                occurrences[child] += 1;
                assert_eq!(d.node(child).unwrap().parent, Some(id));
            }
            let mut at = Some(id);
            let mut visited = std::collections::BTreeSet::new();
            while let Some(node) = at {
                assert!(visited.insert(node));
                assert!(visited.len() <= MAX_DEPTH + 1);
                at = d
                    .node(node)
                    .unwrap()
                    .parent
                    .or(d.node(node).unwrap().template_host);
            }
        }
        for (id, count) in occurrences.into_iter().enumerate() {
            assert_eq!(count, usize::from(d.node(id).unwrap().parent.is_some()));
        }
    }
}

#[test]
fn partial_text_allocation_failure_refunds_cumulative_string_budget() {
    let mut d = Document::parse("").unwrap();
    let p = d.element("p").unwrap();
    let element_bytes = 1 + rook_dom::Namespace::Html.uri().unwrap().len();
    d.append(3, p).unwrap();
    d.set_attr(
        p,
        "data-budget",
        &"x".repeat(rook_dom::MAX_DOM_BYTES - element_bytes - 1 - 3 * "data-budget".len()),
    )
    .unwrap();
    let len = d.len();
    let revision = d.revision();
    assert!(
        d.mutate(p, M::Prepend, vec![t("a"), t("b")])
            .unwrap_err()
            .contains("allocation limit exceeded")
    );
    assert_eq!(d.len(), len);
    assert_eq!(d.revision(), revision);
    assert!(ids(&d, p).is_empty());
    d.text("z").unwrap(); // Exactly the refunded final byte remains available.
    assert!(d.text("!").is_err());
}

#[test]
fn single_insertion_preserves_anchor_and_reports_fragment_roots() {
    let mut d = Document::parse("<p id=p>A</p>").unwrap();
    let p = d.find_id("p").unwrap();
    let a = ids(&d, p)[0];
    let f = d.fragment().unwrap();
    let b = d.text("B").unwrap();
    let c = d.text("C").unwrap();
    d.append(f, b).unwrap();
    d.append(f, c).unwrap();
    assert_eq!(
        d.mutate(a, M::Append, vec![n(f)]).unwrap_err(),
        "HierarchyRequestError: invalid batch parent"
    );
    assert_eq!(d.mutate(p, M::Prepend, vec![n(f)]).unwrap(), [b, c]);
    assert_eq!(d.mutate(p, M::Prepend, vec![n(b)]).unwrap(), [b]);
    assert_eq!(ids(&d, p), [b, c, a]);
    assert!(d.mutate(p, M::Append, vec![n(f)]).unwrap().is_empty());
    assert_eq!(d.mutate(p, M::Append, vec![n(b)]).unwrap(), [b]);
    assert_eq!(ids(&d, p), [c, a, b]);
}
