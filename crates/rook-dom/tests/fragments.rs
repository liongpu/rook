use rook_dom::{Document, MAX_DEPTH, MAX_NODES};
#[test]
fn fragments_insert_at_all_locations_and_preserve_existing_nodes() {
    let mut doc = Document::parse("<section id=p><i id=old>old</i></section>").unwrap();
    let parent = doc.find_id("p").unwrap();
    let old = doc.find_id("old").unwrap();
    doc.insert_adjacent_html(old, "beforebegin", "<b>A</b>")
        .unwrap();
    doc.insert_adjacent_html(old, "afterend", "<u>D</u>")
        .unwrap();
    doc.insert_adjacent_html(old, "afterbegin", "B").unwrap();
    doc.insert_adjacent_html(old, "beforeend", "C").unwrap();
    assert_eq!(
        doc.inner_html(parent).unwrap(),
        "<b>A</b><i id=\"old\">BoldC</i><u>D</u>"
    );
    assert_eq!(doc.find_id("old"), Some(old));
}
#[test]
fn context_tables_select_and_rcdata_are_not_full_document_parses() {
    let mut doc = Document::parse("<div id=x></div>").unwrap();
    let x = doc.find_id("x").unwrap();
    doc.set_inner_html(
        x,
        "<table><tr><td>A<td>B</table><select><option>A<option>B</select>",
    )
    .unwrap();
    assert_eq!(
        doc.inner_html(x).unwrap(),
        "<table><tbody><tr><td>A</td><td>B</td></tr></tbody></table><select><option>A</option><option>B</option></select>"
    );
    let raw = doc.element("textarea").unwrap();
    doc.set_inner_html(raw, "\n&lt;b&gt;</textarea><i>x")
        .unwrap();
    assert_eq!(doc.text_content(raw).unwrap(), "\n<b></textarea><i>x");
    assert_eq!(
        doc.inner_html(raw).unwrap(),
        "\n&lt;b&gt;&lt;/textarea&gt;&lt;i&gt;x"
    );
}
#[test]
fn templates_have_separate_inert_content_and_script_flags_survive_moves() {
    let mut doc =
        Document::parse("<template id=t><p id=inside>hidden</p></template><div id=x></div>")
            .unwrap();
    let t = doc.find_id("t").unwrap();
    let content = doc.template_content(t).unwrap();
    assert!(doc.find_id("inside").is_none());
    assert!(doc.node(t).unwrap().children.is_empty());
    assert_eq!(doc.text_content(t).unwrap(), "");
    assert_eq!(doc.query(content, "#inside").unwrap().len(), 1);
    assert!(!doc.connected(content));
    let x = doc.find_id("x").unwrap();
    doc.set_inner_html(x, "<script>bad()</script>").unwrap();
    let script = doc.query(x, "script").unwrap()[0];
    assert!(doc.node(script).unwrap().inert_script);
    doc.append(3, script).unwrap();
    doc.set_text(script, "still inert").unwrap();
    assert!(doc.node(script).unwrap().inert_script);
    doc.append(3, content).unwrap();
    assert!(doc.find_id("inside").is_some());
    assert!(doc.node(content).unwrap().children.is_empty());
}
#[test]
fn atomic_fragment_failures_keep_tree_revision_and_budget_unchanged() {
    let mut doc = Document::parse("<div id=x>Keep</div>").unwrap();
    let x = doc.find_id("x").unwrap();
    let len = doc.len();
    let revision = doc.revision();
    assert!(doc.set_inner_html(x, &"<br>".repeat(MAX_NODES)).is_err());
    assert_eq!(doc.len(), len);
    assert_eq!(doc.revision(), revision);
    assert_eq!(doc.inner_html(x).unwrap(), "Keep");
    assert!(doc.element_ns("", "p:div").is_err());
    assert_eq!(doc.len(), len);
    assert_eq!(doc.revision(), revision);
    assert!(doc.insert_adjacent_html(x, "bad", "<p>no").is_err());
    assert_eq!(doc.revision(), revision);
}
#[test]
fn fragments_obey_target_depth_and_template_host_cycle_bounds() {
    let mut doc = Document::parse("<div id=x></div>").unwrap();
    let mut parent = doc.find_id("x").unwrap();
    for _ in 0..MAX_DEPTH - 8 {
        let child = doc.element("div").unwrap();
        doc.append(parent, child).unwrap();
        parent = child;
    }
    let revision = doc.revision();
    assert!(doc.set_inner_html(parent, &"<div>".repeat(20)).is_err());
    assert_eq!(doc.revision(), revision);
    let template = doc.element("template").unwrap();
    let content = doc.template_content(template).unwrap();
    assert!(doc.append(content, template).is_err());
}
#[test]
fn fragment_moving_and_invalid_insertions_are_checked_before_detach() {
    let mut doc = Document::parse("<div id=x>A</div><div id=y>B</div>").unwrap();
    let x = doc.find_id("x").unwrap();
    let y = doc.find_id("y").unwrap();
    let fragment = doc.fragment().unwrap();
    let p = doc.element("p").unwrap();
    doc.append(fragment, p).unwrap();
    assert!(doc.insert_before(x, fragment, Some(y)).is_err());
    assert_eq!(doc.node(p).unwrap().parent, Some(fragment));
    doc.insert_before(3, fragment, Some(x)).unwrap();
    assert!(doc.node(fragment).unwrap().children.is_empty());
    assert_eq!(doc.node(p).unwrap().parent, Some(3));
    assert!(doc.append(0, x).is_err());
    assert_eq!(doc.node(x).unwrap().parent, Some(3));
}
#[test]
fn serialization_preserves_attribute_order_and_escapes_text() {
    let mut doc =
        Document::parse("<div z='&quot;&amp;&lt;&gt;' a=x>A&nbsp;&lt;&amp;</div>").unwrap();
    let div = doc.query(0, "div").unwrap()[0];
    assert_eq!(
        doc.outer_html(div).unwrap(),
        "<div z=\"&quot;&amp;&lt;&gt;\" a=\"x\">A&nbsp;&lt;&amp;</div>"
    );
    doc.remove_attr(div, "z").unwrap();
    doc.set_attr(div, "z", "new").unwrap();
    assert_eq!(
        doc.outer_html(div).unwrap(),
        "<div a=\"x\" z=\"new\">A&nbsp;&lt;&amp;</div>"
    );
}
#[test]
fn malformed_fragment_corpus_never_panics_or_leaks_partial_mutations() {
    let alphabet = [
        "<", ">", "/", "=", "'", "\"", "🌊", "ệ", "x", " ", "&", ";", "\0", "[", "!", "-",
    ];
    let mut seed = 0x2026_1215u64;
    for _ in 0..1000 {
        let mut source = String::new();
        for _ in 0..96 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            source.push_str(alphabet[seed as usize % alphabet.len()]);
        }
        let mut doc = Document::parse("<div id=x>Keep</div>").unwrap();
        let x = doc.find_id("x").unwrap();
        let old = doc.revision();
        if doc.set_inner_html(x, &source).is_err() {
            assert_eq!(doc.inner_html(x).unwrap(), "Keep");
            assert_eq!(doc.revision(), old);
        } else {
            let _ = doc.inner_html(x);
        }
    }
}

#[test]
fn adversarial_unterminated_entity_runs_stay_literal_and_bounded() {
    let source = "&".repeat(rook_dom::MAX_HTML_BYTES);
    let doc = Document::parse(&source).unwrap();
    assert_eq!(doc.text_content(3).unwrap(), source);
    let mut doc = Document::parse("<div id=x></div>").unwrap();
    let id = doc.find_id("x").unwrap();
    doc.set_inner_html(id, &source).unwrap();
    assert_eq!(doc.text_content(id).unwrap(), source);
    assert_eq!(doc.node(id).unwrap().children.len(), 1);
}
