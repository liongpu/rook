#![no_main]

use libfuzzer_sys::fuzz_target;
use rook_dom::{Document, GeneratedPseudo, Kind, MAX_NODES, ShadowMode, Styles};

fn check_forest(document: &Document) {
    let count = document.len();
    assert!(count > 0 && count <= MAX_NODES);
    assert!(matches!(document.node(0).unwrap().kind, Kind::Document));
    assert!(document.node(0).unwrap().parent.is_none());
    let mut linked = vec![false; count];
    let mut roots = Vec::new();
    let mut shadow_hosts = std::collections::BTreeSet::new();
    for id in 0..count {
        let node = document.node(id).unwrap();
        assert!(matches!(
            document.node(node.owner_document).unwrap().kind,
            Kind::Document
        ));
        if node.parent.is_none() {
            roots.push(id);
        }
        if let Some(content) = node.template_content {
            let fragment = document.node(content).unwrap();
            assert!(matches!(fragment.kind, Kind::Fragment));
            assert_eq!(fragment.template_host, Some(id));
        }
        if let Some(host) = document.shadow_host(id) {
            assert!(matches!(node.kind, Kind::Fragment));
            assert!(node.parent.is_none() && node.template_host.is_none());
            let element = document.node(host).unwrap();
            assert!(matches!(element.kind, Kind::Element(_)));
            assert_eq!(node.owner_document, element.owner_document);
            assert!(shadow_hosts.insert(host));
            match document.shadow_mode(id).unwrap() {
                ShadowMode::Open => assert_eq!(document.open_shadow_root(host), Some(id)),
                ShadowMode::Closed => assert!(document.open_shadow_root(host).is_none()),
            }
        }
        for &child in &node.children {
            assert_eq!(document.node(child).unwrap().parent, Some(id));
            assert!(!std::mem::replace(&mut linked[child], true));
        }
    }
    assert!(roots.iter().all(|&id| !linked[id]));
    assert_eq!(
        roots.len() + linked.iter().filter(|&&child| child).count(),
        count
    );
    // Walk each forest component in preorder with an independent stack.
    // No root is included in its own descendant sequence. Check a late ID
    // and its first match in the same component, including duplicate IDs.
    let mut reachable = roots.len();
    let mut pending = Vec::new();
    let mut order = Vec::new();
    for root in roots {
        order.clear();
        pending.extend(document.node(root).unwrap().children.iter().rev().copied());
        let mut actual = document.descendant_ids(root);
        let mut key = None;
        while let Some(id) = pending.pop() {
            reachable += 1;
            assert!(reachable <= count);
            assert_eq!(actual.next(), Some(id));
            if let Some(value) = document.attr_ns(id, "", "id").unwrap() {
                key = Some(value);
            }
            order.push(id);
            pending.extend(document.node(id).unwrap().children.iter().rev().copied());
        }
        assert_eq!(actual.next(), None);
        let key = key.unwrap_or("unassigned");
        let first = order
            .iter()
            .copied()
            .find(|&id| document.attr_ns(id, "", "id").unwrap() == Some(key));
        assert_eq!(document.find_id_in(root, key), first);
    }
    assert_eq!(reachable, count);
}

fn check_snapshot(document: &Document, offset: usize) -> Option<usize> {
    let snapshot = document.snapshot_at(offset).ok()?;
    for entry in snapshot.nodes {
        assert!(
            matches!(&document.node(entry.id).unwrap().kind, Kind::Element(name) if name == &entry.tag)
        );
        assert!(document.connected(entry.id));
    }
    assert!(
        snapshot
            .next_offset
            .is_none_or(|next| offset < next && next < document.len())
    );
    snapshot.next_offset
}

fn check_event_path(document: &Document, flags: u8) {
    let count = document.len();
    let target = (0..count)
        .find(|&id| document.shadow_host(id).is_some())
        .and_then(|root| document.descendants(root).last().copied())
        .unwrap_or(usize::from(flags) % count);
    let related = (flags & 16 != 0).then_some(usize::from(flags >> 1) % count);
    let Ok(Some(path)) = document.event_path(target, flags & 1 != 0, related) else {
        return;
    };
    assert_eq!(path.items[0].node, target);
    if let Some(activation) = document.default_click_target(&path) {
        assert!(path.items.iter().any(|item| item.node == activation));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut last = None;
    for item in path.items {
        assert!(item.node < count && item.target < count);
        assert!(item.related.is_none_or(|id| id < count));
        assert!(seen.insert(item.node));
        assert_eq!(item.at_target, last != Some(item.target));
        if item.closed_root {
            assert_eq!(document.shadow_mode(item.node), Some(ShadowMode::Closed));
        }
        last = Some(item.target);
    }
}

fn check_generated_style(document: &mut Document, flags: u8) {
    let mut styles = Styles::default();
    if styles.flat_tree(document).is_err() || !styles.has_generated_rules() {
        return;
    }
    let Ok(elements) = document.query(0, "[id]") else {
        return;
    };
    let Some(&id) = elements.get(usize::from(flags) % elements.len().max(1)) else {
        return;
    };
    let revision = document.revision();
    let mut work = 0;
    for pseudo in GeneratedPseudo::ALL {
        if let Ok(Some(values)) = styles.generated_properties(document, id, pseudo, &mut work) {
            assert_ne!(values["display"], "none");
            assert!(!matches!(
                values["content"].as_ref(),
                "normal" | "none" | ""
            ));
            assert_eq!(
                styles
                    .computed_pseudo_property(document, id, pseudo, "content")
                    .unwrap(),
                values["content"],
            );
        }
    }
    assert_eq!(document.revision(), revision);

    let mut layout = rook_dom::LayoutCascade::default();
    if styles.layout_properties(document, id, &mut layout).is_err() {
        return;
    }
    for pseudo in GeneratedPseudo::ALL {
        let _ = styles.generated_layout(document, id, pseudo, &mut 0, &mut layout);
    }
    layout.finish_measurement();
    if document.set_attr(id, "class", "alternate").is_err()
        || document.set_attr(id, "title", "after mutation").is_err()
        || styles.layout_properties(document, id, &mut layout).is_err()
    {
        return;
    }
    let mut fresh_styles = Styles::default();
    let mut fresh_layout = rook_dom::LayoutCascade::default();
    if fresh_styles
        .layout_properties(document, id, &mut fresh_layout)
        .is_err()
    {
        return;
    }
    for pseudo in GeneratedPseudo::ALL {
        let reused = styles.generated_layout(document, id, pseudo, &mut 0, &mut layout);
        let fresh = fresh_styles.generated_layout(document, id, pseudo, &mut 0, &mut fresh_layout);
        if let (Ok(reused), Ok(fresh)) = (reused, fresh) {
            assert_eq!(
                reused.as_ref().map(|v| v.values()),
                fresh.as_ref().map(|v| v.values())
            );
        }
    }
}

fn check_mask_values(document: &Document) {
    let mut styles = Styles::default();
    let revision = document.revision();
    if let Ok(urls) = styles.mask_urls(document, 8) {
        assert!(urls.len() <= 8);
        assert!(urls.iter().all(|url| url.len() <= 4096));
        assert_eq!(document.revision(), revision);
    }
}

fn check_selector_query(document: &Document) {
    let Ok(marked) = document.query(0, "[data-selector]") else {
        return;
    };
    let Some(&id) = marked.first() else { return };
    let selector = document.attr_ns(id, "", "data-selector").unwrap().unwrap();
    let revision = document.revision();
    if let Ok(matches) = document.query(0, selector) {
        assert_eq!(
            document.query_first(0, selector).unwrap(),
            matches.first().copied()
        );
        let selected: std::collections::BTreeSet<_> = matches.iter().copied().collect();
        assert_eq!(selected.len(), matches.len());
        let ordered: Vec<_> = document
            .descendants(0)
            .into_iter()
            .filter(|id| selected.contains(id))
            .collect();
        assert_eq!(matches, ordered);
        assert!(
            matches
                .iter()
                .all(|&id| matches!(document.node(id).unwrap().kind, Kind::Element(_)))
        );
    }
    if let Ok(closest) = document.closest(id, selector) {
        if document
            .matches_selector(id, selector)
            .is_ok_and(|matched| matched)
        {
            assert_eq!(closest, Some(id));
        }
        if let Some(closest) = closest {
            assert!(matches!(
                document.node(closest).unwrap().kind,
                Kind::Element(_)
            ));
            let mut current = Some(id);
            while current.is_some_and(|node| node != closest) {
                current = document.node(current.unwrap()).unwrap().parent;
            }
            assert_eq!(current, Some(closest));
        }
    }
    assert_eq!(document.revision(), revision);
}

fn check_layout_scene(document: &mut Document) {
    let mut styles = Styles::default();
    let mut environment = styles.environment();
    environment.width = 112;
    environment.height = 96;
    styles.set_environment(document, environment).unwrap();
    let revision = document.revision();
    let Ok(scene) = rook_layout::build(document, &mut styles) else {
        return;
    };
    assert!(scene.retained_bytes() <= 16 * 1024 * 1024);
    for bounds in scene.boxes.values() {
        for rect in [bounds.border, bounds.content] {
            assert!(rect.x.is_finite() && rect.y.is_finite());
            assert!(rect.width.is_finite() && rect.width >= 0.);
            assert!(rect.height.is_finite() && rect.height >= 0.);
        }
    }
    if let Ok(bytes) = rook_layout::raster::render(&scene, document, &mut styles) {
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
    assert_eq!(document.revision(), revision);
}

fuzz_target!(|bytes: &[u8]| {
    let Some((&flags, bytes)) = bytes.split_first() else {
        return;
    };
    let html = String::from_utf8_lossy(bytes);
    let Ok(mut document) = Document::parse_with_scripting(&html, flags & 1 != 0) else {
        return;
    };
    check_forest(&document);
    check_event_path(&document, flags);
    if html.contains("data-selector") {
        check_selector_query(&document);
    }
    if html.contains("mask-image") {
        check_mask_values(&document);
    }
    let collapsed_table = html.contains("border-collapse") && html.contains("<table");
    let grid_control = html.contains("display: grid") && html.contains("<input");
    let fixed_flex = html.contains("display:flex") || html.contains("display: flex");
    if collapsed_table || grid_control || fixed_flex {
        check_layout_scene(&mut document);
    }
    if html.contains(":before") || html.contains(":after") {
        check_generated_style(&mut document, flags);
    }
    if let Some(next) = check_snapshot(&document, 0) {
        check_snapshot(&document, next);
    }
    let contexts = ["body", "table", "template", "select", "svg", "math"];
    let selector = contexts[usize::from(flags >> 1) % contexts.len()];
    if let Ok(nodes) = document.query(0, selector)
        && let Some(&context) = nodes.first()
    {
        let target = document.template_content(context).unwrap_or(context);
        let previous = document.node(target).unwrap().children.clone();
        let observer = document.mutation_observers().create().unwrap();
        let options = serde_json::from_str(r#"{"childList":true,"attributes":false,"characterData":false,"subtree":false,"attributeOldValue":false,"characterDataOldValue":false,"attributeFilter":null}"#).unwrap();
        document
            .mutation_observers()
            .observe(observer, target, options)
            .unwrap();
        let changed = document.set_inner_html(context, &html).is_ok();
        let actual = document.node(target).unwrap().children.clone();
        let records = document.mutation_observers().take(observer, false).unwrap();
        if changed && !(previous.is_empty() && actual.is_empty()) {
            assert_eq!(records.len(), 1);
            let record = serde_json::to_value(&records[0]).unwrap();
            assert_eq!(record["type"], "childList");
            assert_eq!(record["target"], target);
            assert_eq!(record["addedNodes"], serde_json::json!(actual));
            assert_eq!(record["removedNodes"], serde_json::json!(previous));
        } else {
            assert!(records.is_empty());
        }
        // Rejected insertions must preserve a valid arena as well.
        check_forest(&document);
        let _ = document.inner_html(context);
    }
});
