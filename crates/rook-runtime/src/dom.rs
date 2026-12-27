use rook_dom::{Document, Kind, Mutation, MutationArg, Namespace, NodeId};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

pub(crate) struct Host {
    pub document: Document,
    pub storage: super::storage::Storage,
    pub cookies: super::cookies::Cookies,
    pub collections: super::collections::Collections,
    pub styles: rook_dom::Styles,
    pub style_external: bool,
    pub mask_images: bool,
    pub masks: super::masks::Masks,
    pub canvases: super::canvas::Canvases,
    pub layout: super::geometry::Layout,
    pub intersections: super::intersection::Observers,
    pub frames: super::paint::Frames,
    pub frame_probe: super::frame::Probe,
    pub frame_messages: super::frame_message::Messages,
    pub focus: super::focus::Focus,
    pub scrolls: super::scroll::Scrolls,
    pub sheets: super::stylesheets::Sheets,
    pub images: super::images::Images,
    pub url: String,
    pub user_agent_override: Option<String>,
    pub language_override: Option<String>,
    pub history: super::history::History,
    pub urls: super::url_api::Budget,
    pub dataset: super::dataset::Budget,
    pub navigation: Option<String>,
    pub form_submission: Option<rook_protocol::FormSubmission>,
    pub scripts_allowed: bool,
    pub meta_csp: bool,
    pub inline_csp_sha256: Vec<[u8; 32]>,
    pub current_script: Option<NodeId>,
    pub module_pending: usize,
    pub jobs: super::jobs::Jobs,
    pub scripts: super::scripts::Scripts,
    pub fetches: super::fetch::Fetches,
    pub quota_error: Option<String>,
    pub script_events: Option<(
        u64,
        std::sync::mpsc::SyncSender<rook_protocol::WorkerOutput>,
    )>,
}
impl Host {
    pub(super) fn set_execution_deadline(&mut self, deadline: Option<std::time::Instant>) {
        self.layout.deadline = deadline;
        self.styles.set_execution_deadline(deadline);
    }

    pub(super) fn enforce_inserted_policy(
        &mut self,
        roots: impl DoubleEndedIterator<Item = NodeId>,
    ) -> Result<(), String> {
        if !inserted_meta_policy(&self.document, roots)? {
            return Ok(());
        }
        self.meta_csp = true;
        self.scripts_allowed = false;
        self.style_external = false;
        self.mask_images = false;
        self.masks.assets.clear();
        self.frames.invalidate();
        self.styles
            .set_inline_permissions(&mut self.document, false, false);
        self.inline_csp_sha256.clear();
        self.cancel_prepared_scripts();
        self.warn(
            "CSP present: page scripts blocked conservatively until full policy support".into(),
        );
        Ok(())
    }

    pub(crate) fn current_context_target(&self, target: &str) -> Result<bool, String> {
        let target = if target.is_empty() {
            self.document.base_attribute(0, "target")?.unwrap_or("")
        } else {
            target
        };
        Ok(target.is_empty() || target.eq_ignore_ascii_case("_self"))
    }
    pub fn base_url(&self) -> Result<url::Url, String> {
        self.base_url_for(0)
    }
    pub fn base_url_for(&self, id: NodeId) -> Result<url::Url, String> {
        let metadata = self.document.document_metadata(id)?;
        let document = url::Url::parse(metadata.map(|m| m.url.as_str()).unwrap_or(&self.url))
            .map_err(|e| e.to_string())?;
        if let Some(href) = self.document.base_attribute(id, "href")?
            && let Ok(base) = crate::encoding::html_url(
                &document,
                href,
                crate::encoding::canonical(
                    metadata
                        .map(|m| m.encoding.as_str())
                        .unwrap_or(self.document.character_encoding()),
                )?,
            )
        {
            return Ok(base);
        }
        Ok(document)
    }
    pub fn resolve(&self, input: &str) -> Result<String, String> {
        self.base_url()?
            .join(input)
            .map(|v| v.into())
            .map_err(|e| e.to_string())
    }
    pub fn resolve_html(&self, input: &str) -> Result<String, String> {
        let base = self.base_url()?;
        let encoding = crate::encoding::canonical(self.document.character_encoding())?;
        crate::encoding::html_url(&base, input, encoding).map(|v| v.into())
    }
}

fn inserted_meta_policy(
    doc: &Document,
    roots: impl DoubleEndedIterator<Item = NodeId>,
) -> Result<bool, String> {
    let is_policy = |node| -> Result<bool, String> {
        Ok(doc.is_html(node, "meta")
            && doc
                .attr_ns(node, "", "http-equiv")?
                .is_some_and(|v| v.eq_ignore_ascii_case("content-security-policy"))
            && doc
                .attr_ns(node, "", "content")?
                .is_some_and(|v| !v.trim().is_empty()))
    };
    let mut nodes = Vec::new();
    let mut visited = std::collections::BTreeSet::new();
    for root in roots.rev() {
        let children = &doc.node(root)?.children;
        let policy = is_policy(root)?;
        // Parser insertions are usually a single new leaf. Only a policy
        // candidate or a subtree needs a walk up to its document root.
        if (!policy && children.is_empty()) || doc.root_node(root, false)? != 0 {
            continue;
        }
        if policy {
            return Ok(true);
        }
        if visited.insert(root) {
            nodes.extend(children.iter().copied());
        }
        // These are light-tree descendants of a verified document node.
        // Template contents and shadow roots have separate child trees.
        while let Some(node) = nodes.pop() {
            if !visited.insert(node) {
                continue;
            }
            if is_policy(node)? {
                return Ok(true);
            }
            nodes.extend(&doc.node(node)?.children);
        }
    }
    Ok(false)
}
pub(crate) type HostSlot = Rc<RefCell<Host>>;

#[cfg(test)]
mod tests {
    use super::*;
    use rook_protocol::Request;

    #[test]
    fn inserted_meta_policy_is_limited_to_the_active_light_tree() {
        let mut doc = Document::parse(
            "<div id=parent><div id=wrapper><meta id=policy http-equiv=content-security-policy content='script-src none'></div></div><div id=host></div>",
        )
        .unwrap();
        let wrapper = doc.find_id("wrapper").unwrap();
        let policy = doc.find_id("policy").unwrap();
        let parent = doc.find_id("parent").unwrap();
        let host = doc.find_id("host").unwrap();
        assert!(inserted_meta_policy(&doc, [parent, wrapper].into_iter()).unwrap());
        assert!(inserted_meta_policy(&doc, std::iter::once(policy)).unwrap());

        let shadow = doc.attach_shadow(host, rook_dom::ShadowMode::Open).unwrap();
        doc.append(shadow, wrapper).unwrap();
        assert!(!inserted_meta_policy(&doc, [host, wrapper, policy].into_iter()).unwrap());

        doc.append(parent, wrapper).unwrap();
        assert!(inserted_meta_policy(&doc, std::iter::once(wrapper)).unwrap());
    }

    #[test]
    fn node_brands_keep_live_topology_ownership_and_foreign_names() {
        let mut engine = crate::Engine::new(true, "https://example.org/", true, true).unwrap();
        let result = engine.execute(&Request {
            html: Some("<!doctype html><title>Native brands</title><body></body>".into()),
            source: r#"JSON.stringify((() => {
    const checks = [];
    const type = Object.getOwnPropertyDescriptor(Node.prototype, 'nodeType').get;
    const name = Object.getOwnPropertyDescriptor(Node.prototype, 'nodeName').get;
    const local = Object.getOwnPropertyDescriptor(Element.prototype, 'localName').get;
    const prefix = Object.getOwnPropertyDescriptor(Element.prototype, 'prefix').get;
    const namespace = Object.getOwnPropertyDescriptor(Element.prototype, 'namespaceURI').get;
    const failed = action => { try { action(); return false; } catch (e) { return e instanceof TypeError; } };
    const node = document.createElementNS('http://www.w3.org/2000/svg', 'p:rect');
    checks.push(type.call(node) === 1 && name.call(node) === 'p:rect' && local.call(node) === 'rect');
    checks.push(prefix.call(node) === 'p' && namespace.call(node) === 'http://www.w3.org/2000/svg');
    document.body.append(node);
    checks.push(node.parentNode === document.body && node.isConnected && node.ownerDocument === document);
    const foreign = document.cloneNode(false);
    foreign.append(node);
    checks.push(node.parentNode === foreign && node.ownerDocument === foreign && !document.body.contains(node));
    checks.push(name.call(node) === 'p:rect' && local.call(node) === 'rect' && prefix.call(node) === 'p');
    document.adoptNode(node);
    checks.push(node.parentNode === null && !node.isConnected && node.ownerDocument === document);
    Object.defineProperty(node, 'nodeType', {value: 9});
    Object.defineProperty(node, 'namespaceURI', {value: 'http://www.w3.org/1999/xhtml'});
    Object.setPrototypeOf(node, HTMLElement.prototype);
    const text = document.createTextNode('first');
    Element.prototype.prepend.call(node, text);
    checks.push(type.call(node) === 1 && namespace.call(node) === 'http://www.w3.org/2000/svg');
    checks.push(node.firstChild === text && text.parentNode === node && node.childNodes.length === 1);
    text.data = 'updated';
    checks.push(node.textContent === 'updated');
    document.body.append(node);
    checks.push(node.isConnected && node.parentNode === document.body);
    node.remove();
    checks.push(!node.isConnected && node.parentNode === null);
    const copy = node.cloneNode(true);
    checks.push(type.call(copy) === 1 && name.call(copy) === 'p:rect' && copy.firstChild.data === 'updated');
    const select = document.createElement('select'), form = document.createElement('form');
    select.prepend(document.createElement('option')); form.prepend(select); document.body.append(form);
    checks.push(type.call(select) === 1 && name.call(select) === 'SELECT' && select.options.length === 1);
    checks.push(type.call(form) === 1 && form.firstChild === select && select.form === form);
    checks.push(failed(() => type.call(Object.create(Node.prototype))));
    checks.push(failed(() => local.call(Object.create(Element.prototype))));
    checks.push(failed(() => Element.prototype.prepend.call(document, 'blocked')));
    checks.push(failed(() => Document.prototype.append.call(node, 'blocked')));
    checks.push(failed(() => Element.prototype.setAttribute.call(text, 'x', 'blocked')));
    const shadowHost = document.createElement('div'); document.body.append(shadowHost);
    const root = shadowHost.attachShadow({mode:'open'});
    root.append(document.createElement('b'));
    checks.push(type.call(root) === 11 && root.host === shadowHost && root.firstChild.localName === 'b');
    return checks;
})())
"#.into(),
            capture_snapshot: Some(false),
            ..Default::default()
        });
        assert!(result.ok, "{:?}", result.error);
        assert_eq!(
            result.result.as_deref(),
            Some(
                "[true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true]"
            )
        );
    }

    #[test]
    fn dom_string_results_keep_the_serialized_limit_and_escaped_characters() {
        let mut engine = crate::Engine::new(true, "https://example.org/", true, true).unwrap();
        let result = engine.execute(&Request {
            html: Some("<div id=x></div>".into()),
            source: r#"const x = document.getElementById('x');
                const text = '\u0000\t\n\\"é🙂';
                x.textContent = text;
                const short = x.textContent === text && x.getAttribute('missing') === null;
                x.textContent = '\u0000'.repeat(45000);
                let limited = false;
                try { x.textContent } catch (e) { limited = e.message.includes('DOM result limit exceeded') }
                JSON.stringify([short, limited])"#.into(),
            ..Default::default()
        });
        assert_eq!(result.result.as_deref(), Some("[true,true]"));
    }
}

pub(crate) fn callback<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    args: v8::FunctionCallbackArguments<'s>,
    mut result: v8::ReturnValue,
) {
    let Some(host) = scope.get_slot::<HostSlot>().cloned() else {
        scope.terminate_execution();
        return;
    };
    // Convert all page-supplied values before borrowing Rust DOM state. These
    // conversions may execute arbitrary/reentrant JavaScript.
    let mut strings = [const { String::new() }; 3];
    let mut units = None;
    for (slot, index) in [0, 2, 3].into_iter().enumerate() {
        let Some(value) = args.get(index).to_string(scope) else {
            return;
        };
        let bound = if index == 3 && strings[0] == "form_navigate" {
            rook_protocol::MAX_REQUEST_BYTES
        } else {
            64 * 1024
        };
        if value.length() > bound {
            fail(scope, "DOM argument limit exceeded");
            return;
        }
        if index == 2 && matches!(strings[0].as_str(), "set_value" | "range_text") {
            let mut buffer = vec![0u16; value.length()];
            value.write_v2(scope, 0, &mut buffer, v8::WriteFlags::empty());
            units = Some(buffer);
            continue;
        }
        let value = value.to_rust_string_lossy(scope);
        if value.len() > bound {
            fail(scope, "DOM argument limit exceeded");
            return;
        }
        strings[slot] = value;
    }
    let Some(id) = args.get(1).number_value(scope) else {
        return;
    };
    if strings[0].starts_with("history_") {
        super::history::callback(
            scope,
            &host,
            &strings[0],
            &strings[1],
            args.get(4),
            args.get(5),
            &mut result,
        );
        return;
    }
    if !id.is_finite() || id < 0.0 || id.fract() != 0.0 || id >= rook_dom::MAX_NODES as f64 {
        fail(scope, "invalid DOM node reference");
        return;
    }
    match strings[0].as_str() {
        "frame_message_prepare" => {
            super::frame_message::prepare(
                scope,
                &host,
                id as usize,
                &strings[1],
                &strings[2],
                args.get(5),
                &mut result,
            );
            return;
        }
        "frame_message_send" => {
            let Some(data) = args.get(4).to_string(scope) else {
                return;
            };
            if data.length() > rook_protocol::MAX_FRAME_MESSAGE_BYTES {
                fail(scope, "QuotaExceededError: postMessage graph exceeds limit");
                return;
            }
            let data = data.to_rust_string_lossy(scope);
            super::frame_message::send(scope, &host, &strings[1], &data, args.get(5));
            return;
        }
        "frame_message_clone" => {
            super::frame_message::clone_local(scope, args.get(4), args.get(5), &mut result);
            return;
        }
        "frame_message_depth" => {
            result.set_uint32(u32::from(host.borrow().frame_messages.depth));
            return;
        }
        "frame_message_child" => {
            result.set_bool(super::frame::window_element(&host.borrow(), id as usize));
            return;
        }
        "frame_window_count" => {
            result.set_uint32(super::frame::window_nodes(&mut host.borrow_mut()).len() as u32);
            return;
        }
        "frame_window_at" => {
            if let Ok(index) = strings[1].parse::<usize>()
                && let Some(node) = super::frame::window_nodes(&mut host.borrow_mut()).get(index)
            {
                result.set_uint32(*node as u32);
            }
            return;
        }
        _ => {}
    }
    if strings[0] == "dataset_object" {
        super::dataset::create(
            scope,
            &host,
            id as usize,
            args.get(4),
            args.get(5),
            &mut result,
        );
        return;
    }
    if strings[0] == "value" {
        let value = host.borrow().document.value_units(id as usize);
        match value {
            Ok(value) => {
                if let Some(value) =
                    v8::String::new_from_two_byte(scope, &value, v8::NewStringType::Normal)
                {
                    result.set(value.into());
                }
            }
            Err(error) => native_error(scope, &host, error),
        }
        return;
    }
    if strings[0] == "mutation_observe" && !super::mutation_observer::bind(scope, args.get(4)) {
        return;
    }
    let value = if let Some(units) = units {
        if strings[0] == "set_value" {
            host.borrow_mut()
                .document
                .set_value_units(id as usize, units)
                .map(|()| Value::Null)
        } else {
            range_text(
                &mut host.borrow_mut().document,
                id as usize,
                units,
                &strings[2],
            )
        }
    } else {
        operation(
            &mut host.borrow_mut(),
            &strings[0],
            id as usize,
            &strings[1],
            &strings[2],
        )
    };
    super::mutation_observer::schedule(scope, &host);
    if scope.is_execution_terminating() {
        return;
    }
    if !host.borrow().scripts_allowed {
        scope
            .get_current_context()
            .set_allow_generation_from_strings(false);
    }
    match value {
        Ok(Value::Null) => result.set_null(),
        Ok(Value::Bool(value)) => result.set_bool(value),
        // Under this bound even the longest JSON escape per input byte
        // would fit within the normal serialized result limit.
        Ok(Value::String(value)) if value.len() <= (256 * 1024 - 2) / 6 => {
            if let Some(value) = v8::String::new(scope, &value) {
                result.set(value.into());
            }
        }
        Ok(value) => {
            let json = value.to_string();
            if json.len() > 256 * 1024 {
                fail(scope, "DOM result limit exceeded");
                return;
            }
            let Some(json) = v8::String::new(scope, &json) else {
                return;
            };
            if let Some(value) = v8::json::parse(scope, json) {
                result.set(value);
            }
        }
        Err(error) => native_error(scope, &host, error),
    }
}
fn native_error(scope: &mut v8::PinScope, host: &HostSlot, error: String) {
    if error.contains("limit exceeded")
        || error.contains("budget exceeded")
        || error.starts_with("history protocol failure")
    {
        host.borrow_mut().quota_error = Some(error);
        scope.terminate_execution();
    } else {
        fail(scope, &error);
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RangeText {
    start: u32,
    end: u32,
    mode: String,
}
fn range_text(
    doc: &mut Document,
    id: NodeId,
    units: Vec<u16>,
    metadata: &str,
) -> Result<Value, String> {
    let range: RangeText =
        serde_json::from_str(metadata).map_err(|e| format!("invalid replacement range: {e}"))?;
    Ok(json!(doc.replace_range(
        id,
        units,
        range.start,
        range.end,
        &range.mode
    )?))
}

pub(super) fn fail(scope: &mut v8::PinScope, message: &str) {
    if let Some(message) = v8::String::new(scope, message) {
        let exception = v8::Exception::type_error(scope, message);
        scope.throw_exception(exception);
    }
}

fn operation(host: &mut Host, op: &str, id: NodeId, a: &str, b: &str) -> Result<Value, String> {
    if op.starts_with("mutation_") {
        return super::mutation_observer::operation(host, op, id, a, b);
    }
    if op.starts_with("intersection_") {
        return super::intersection::operation(host, op, id, a);
    }
    if matches!(
        op,
        "select_length"
            | "select_remove"
            | "select_index"
            | "select_add"
            | "option_create"
            | "option_text"
            | "option_index"
            | "option_form"
    ) {
        return super::select::operation(host, op, id, a, b);
    }
    if op.starts_with("collection_") {
        return super::collections::operation(host, op, id, a, b);
    }
    if op.starts_with("scroll_") {
        return super::scroll::operation(host, op, id, a, b);
    }
    if op.starts_with("geometry_") {
        let result = super::geometry::operation(host, op, id, a, b)?;
        if op == "geometry_hit" {
            return Ok(json!(
                result
                    .as_u64()
                    .map(|id| host.document.document_target(id as usize))
            ));
        }
        return Ok(result);
    }
    if op.starts_with("canvas_") {
        return super::canvas::operation(host, op, id, a, b);
    }
    if op == "point_focus_target" {
        return Ok(json!(super::focus::point_target(host, id)?));
    }
    if op == "focusable" {
        return Ok(json!(super::focus::allowed(host, id)?));
    }
    if op == "focus_next" {
        return Ok(json!(host.focus.next(
            &host.document,
            &mut host.styles,
            a == "backward"
        )?));
    }
    match op {
        "viewport" | "media_matches" | "media_query" => {
            return super::style::operation(host, op, id, a, b);
        }
        "style_computed_value"
        | "style_computed_check"
        | "style_value"
        | "style_priority"
        | "style_properties"
        | "style_inline"
        | "style_set"
        | "style_remove"
        | "style_text"
        | "style_computed"
        | "css_supports" => return super::style::operation(host, op, id, a, b),
        "job_error" => {
            if host.document.warnings.len() < 32 {
                host.document.warnings.push(format!(
                    "Uncaught task error: {}",
                    a.chars().take(512).collect::<String>()
                ));
            }
            return Ok(Value::Null);
        }
        "script_async" => return Ok(json!(host.script_async(id)?)),
        "set_script_async" => {
            host.set_script_async(id, a == "true")?;
            return Ok(Value::Null);
        }
        "timer_set" => {
            return Ok(json!(host.jobs.schedule(
                a.parse().map_err(|_| "invalid timer delay")?,
                b == "true"
            )?));
        }
        "timer_clear" => {
            host.jobs.clear(id as u32);
            return Ok(Value::Null);
        }
        "animation_frame_request" => {
            return Ok(json!(host.jobs.request_frame(std::time::Instant::now())?));
        }
        "animation_frame_cancel" => {
            host.jobs.cancel_frame(id as u32);
            return Ok(Value::Null);
        }
        "clock_now" => return Ok(json!(host.jobs.now_ms())),
        "random_bytes" => {
            let count: usize = a.parse().map_err(|_| "invalid random byte length")?;
            if count > 65_536 {
                return Err(
                    "QuotaExceededError: crypto.getRandomValues byte limit exceeded".into(),
                );
            }
            let mut buf = vec![0u8; count];
            aws_lc_rs::rand::fill(&mut buf).map_err(|_| "CSPRNG unavailable")?;
            return Ok(json!(buf));
        }
        "clock_origin" => return Ok(json!(host.jobs.time_origin_ms())),
        "url" => return Ok(json!(host.url)),
        "location_get" => return super::history::location_get(host, a),
        "location_set" => return super::history::location_set(host, a, b),
        "navigation_pending" => return Ok(json!(host.navigation.is_some())),
        "current_script" => return Ok(json!(host.current_script)),
        "base_url" => return Ok(json!(host.base_url()?.as_str())),
        "node_base_uri" => {
            return Ok(json!(
                host.base_url_for(host.document.node_document(id)?)?
                    .as_str()
            ));
        }
        "document_url" => {
            return Ok(json!(
                host.document
                    .document_metadata(id)?
                    .map(|m| m.url.as_str())
                    .unwrap_or(&host.url)
            ));
        }
        "resolve" => {
            let owner = host.document.node_document(id)?;
            let base = host.base_url_for(owner)?;
            let encoding = host
                .document
                .document_metadata(owner)?
                .map(|m| m.encoding.as_str())
                .unwrap_or(host.document.character_encoding());
            return Ok(json!(
                crate::encoding::html_url(&base, a, crate::encoding::canonical(encoding)?)
                    .map(String::from)
                    .unwrap_or_else(|_| a.into())
            ));
        }
        "clone_node" => {
            if !matches!(a, "deep" | "shallow") {
                return Err("invalid native clone mode".into());
            }
            let clone = host
                .document
                .clone_node(id, a == "deep", &host.url, &host.url)?;
            host.cloned_scripts(&clone.pairs);
            return Ok(json!(clone.root));
        }
        "navigate_html" => {
            if !host.document.is_html(id, "a") || !host.document.action_available(id) {
                return Err("invalid native link target".into());
            }
            let Some(href) = host.document.attr_ns(id, "", "href")? else {
                return Ok(Value::Null);
            };
            let target = host.document.attr_ns(id, "", "target")?.unwrap_or("");
            if !host.current_context_target(target)? {
                host.warn("link target requires browsing contexts".into());
                return Ok(Value::Null);
            }
            let target = host.resolve_html(href)?;
            if let Some(value) = super::history::fragment_navigation(host, &target, false, false)? {
                return Ok(value);
            }
            host.navigation = Some(target);
            host.form_submission = None;
            return Ok(Value::Null);
        }
        "navigate" => {
            let target = host.resolve(a)?;
            if b != "reload"
                && let Some(value) =
                    super::history::fragment_navigation(host, &target, b == "replace", false)?
            {
                return Ok(value);
            }
            host.navigation = Some(target);
            host.form_submission = None;
            return Ok(Value::Null);
        }
        "form_navigate" => {
            let submitter: Option<usize> =
                serde_json::from_str(a).map_err(|_| "invalid submitter")?;
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Submission {
                entries: Vec<(String, String)>,
                encoding: String,
            }
            let submission: Submission =
                serde_json::from_str(b).map_err(|_| "invalid form entries")?;
            host.form_navigate(id, submitter, submission.entries, &submission.encoding)?;
            return Ok(Value::Null);
        }
        "form_action" => {
            return Ok(json!(host.form_action(id, None)?));
        }
        "handler" => {
            return Ok(if host.scripts_allowed {
                json!(host.document.attr_ns(id, "", a)?)
            } else {
                Value::Null
            });
        }
        _ => {}
    }
    if op.starts_with("image_") {
        return super::images::operation(host, op, id);
    }
    let doc = &mut host.document;
    match op {
        "activation_check" => Ok(json!(
            doc.activation_checks(id)?
                .map(|backup| serde_json::to_string(&backup))
                .transpose()
                .map_err(|e| e.to_string())?
        )),
        "activation_restore" => {
            let backup: rook_dom::CheckedBackup =
                serde_json::from_str(a).map_err(|_| "invalid checked restoration")?;
            doc.restore_checks(backup)?;
            Ok(Value::Null)
        }
        "form_owner" => Ok(json!(doc.form_owner(id)?)),
        "form_controls" => Ok(json!(doc.form_controls(id)?)),
        "form_entries" => {
            let submitter: Option<usize> =
                serde_json::from_str(a).map_err(|_| "invalid submitter")?;
            Ok(json!(doc.form_entries(id, submitter)?))
        }
        "form_submission_entries" => {
            let submitter: Option<usize> =
                serde_json::from_str(a).map_err(|_| "invalid submitter")?;
            let encoding = crate::encoding::form_encoding(doc, id)?;
            Ok(
                json!({"entries": doc.form_entries_with_encoding(id, submitter, encoding.name())?, "encoding": encoding.name()}),
            )
        }
        "form_submitter" => {
            let submitter: Option<usize> =
                serde_json::from_str(a).map_err(|_| "invalid submitter")?;
            doc.validate_submitter(id, submitter)?;
            Ok(Value::Null)
        }
        "submit_button" => Ok(json!(doc.submit_button(id))),
        "input_type" => Ok(json!(doc.input_type(id))),
        "implicit_submit" => Ok(json!(doc.implicit_submit(id)?)),
        "form_disabled" => Ok(json!(doc.form_disabled(id))),
        "will_validate" => Ok(json!(doc.will_validate(id))),
        "validity" => Ok(json!(doc.validity(id)?)),
        "invalid_controls" => Ok(json!(doc.invalid_controls(id)?)),
        "custom_validity" => {
            doc.set_custom_validity(id, a)?;
            Ok(Value::Null)
        }
        "validation_message" => Ok(json!(
            if !doc.will_validate(id) || doc.validity(id)?.valid {
                ""
            } else if !doc.node(id)?.form_state.custom_error.is_empty() {
                &doc.node(id)?.form_state.custom_error
            } else {
                "Please fill out this field."
            }
        )),
        "form_reset" => {
            doc.reset_form(id)?;
            Ok(Value::Null)
        }
        "indeterminate" => Ok(json!(doc.indeterminate(id)?)),
        "set_indeterminate" => {
            doc.set_indeterminate(id, a == "true")?;
            Ok(Value::Null)
        }
        "checked" => Ok(json!(doc.checked(id)?)),
        "set_checked" => {
            doc.set_checked(id, a == "true")?;
            Ok(Value::Null)
        }
        "selected" => Ok(json!(doc.selected(id)?)),
        "set_selected" => {
            doc.set_selected(id, a == "true")?;
            Ok(Value::Null)
        }
        "label_control" => Ok(json!(doc.label_control(id)?)),
        "activation_label" => Ok(json!(doc.activation_label(id)?)),
        "options" => Ok(json!(doc.options(id))),
        "selected_options" => Ok(json!(doc.selected_options(id))),
        "selected_index" => Ok(json!(
            doc.selected_options(id)
                .first()
                .and_then(|n| doc.options(id).iter().position(|o| o == n))
                .map_or(-1, |at| at as i32)
        )),
        "set_selected_index" => {
            doc.set_selected_index(id, a.parse().map_err(|_| "invalid selected index")?)?;
            Ok(Value::Null)
        }
        "tab_index" => Ok(json!(doc.tab_index(id))),
        "action_available" => Ok(json!(doc.action_available(id))),
        "key_activation" => {
            let button = doc.is_html(id, "button")
                || (doc.is_html(id, "input")
                    && matches!(
                        doc.attr_ns(id, "", "type")?
                            .unwrap_or("text")
                            .to_ascii_lowercase()
                            .as_str(),
                        "button" | "submit" | "reset"
                    ));
            Ok(json!(
                doc.focused() == Some(id)
                    && doc.focusable(id)
                    && (button
                        || a == " "
                            && doc.is_html(id, "input")
                            && matches!(doc.input_type(id).as_str(), "checkbox" | "radio")
                        || a == "Enter"
                            && doc.is_html(id, "a")
                            && doc.attr_ns(id, "", "href")?.is_some())
            ))
        }
        "focused" => Ok(json!(doc.focused())),
        "event_path" => {
            let related = if b.is_empty() {
                None
            } else {
                Some(
                    b.parse::<usize>()
                        .map_err(|_| "invalid event related target")?,
                )
            };
            let path = doc.event_path(id, matches!(a, "composed" | "activation"), related)?;
            if a == "activation" {
                let target = path
                    .as_ref()
                    .and_then(|path| doc.default_click_target(path));
                Ok(json!({"path": path, "default_target": target}))
            } else {
                Ok(json!(path))
            }
        }
        "event_outer_target" => {
            doc.node(id)?;
            Ok(json!(doc.document_target(id)))
        }
        "active_element" => {
            doc.document_metadata(id)?;
            if id == 0 {
                Ok(json!(doc.active_element()))
            } else {
                let root = doc
                    .node(id)?
                    .children
                    .iter()
                    .copied()
                    .find(|&n| doc.tag(n).is_ok());
                Ok(json!(root.map(|root| {
                    doc.node(root)
                        .unwrap()
                        .children
                        .iter()
                        .copied()
                        .find(|&n| doc.is_html(n, "body") || doc.is_html(n, "frameset"))
                        .unwrap_or(root)
                })))
            }
        }
        "commit_control" => Ok(json!(doc.commit_control(id)?)),
        "selection" => Ok(json!(doc.selection(id)?)),
        "selection_set" => {
            let selection: rook_dom::Selection =
                serde_json::from_str(a).map_err(|e| format!("invalid selection: {e}"))?;
            Ok(json!(doc.set_selection(
                id,
                selection.start,
                selection.end,
                selection.direction
            )?))
        }
        "editable" => Ok(json!(doc.editable(id))),
        "edit_plan" => Ok(json!(
            doc.edit_plan(id, a)?
                .map(|(input_type, data)| json!({"input_type":input_type,"data":data}))
        )),
        "edit_key" => {
            if host.navigation.is_some() {
                return Ok(json!({"changed":false,"selection_changed":false}));
            }
            let (changed, selection_changed) = doc.edit_key(id, a)?;
            Ok(json!({"changed":changed,"selection_changed":selection_changed}))
        }
        "move_caret" => Ok(json!(if b == "extend" {
            doc.extend_caret(id, a)?
        } else {
            doc.move_caret(id, a)?
        })),
        "select_all" => Ok(json!(doc.select_all(id)?)),
        "set_focus" => {
            doc.set_focus(if a == "clear" { None } else { Some(id) })?;
            Ok(Value::Null)
        }
        "compat_mode" => {
            if !matches!(doc.node(id)?.kind, Kind::Document) {
                return Err("Illegal Document receiver".into());
            }
            Ok(json!(if doc
                .document_metadata(id)?
                .map(|m| m.mode)
                .unwrap_or(doc.mode())
                == rook_dom::Mode::Quirks
            {
                "BackCompat"
            } else {
                "CSS1Compat"
            }))
        }
        "document_doctype" => {
            if !matches!(doc.node(id)?.kind, Kind::Document) {
                return Err("Illegal Document receiver".into());
            }
            Ok(json!(doc.node(id)?.children.iter().copied().find(
                |&n| matches!(doc.node(n).map(|n| &n.kind), Ok(Kind::Doctype(_)))
            )))
        }
        "doctype_data" => {
            let d = doc.doctype_data(id)?;
            Ok(
                json!({"name":d.name,"publicId":d.public_id.as_deref().unwrap_or(""),"systemId":d.system_id.as_deref().unwrap_or("")}),
            )
        }
        "create_doctype" => {
            let fields: [String; 2] =
                serde_json::from_str(b).map_err(|_| "invalid doctype identifiers")?;
            let node = doc.create_doctype(a, &fields[0], &fields[1])?;
            Ok(json!(doc.created_in(node, id)?))
        }
        "info" => {
            let node = doc.node(id)?;
            let (kind, name) = match &node.kind {
                Kind::Document => (9, "#document".into()),
                Kind::Fragment => (11, "#document-fragment".into()),
                Kind::Doctype(d) => (10, d.name.clone()),
                Kind::Element(_) => (
                    1,
                    if node.namespace == Namespace::Html {
                        doc.qualified_name(id)?.to_ascii_uppercase()
                    } else {
                        doc.qualified_name(id)?
                    },
                ),
                Kind::Text(_) => (3, "#text".into()),
                Kind::Comment(_) => (8, "#comment".into()),
                Kind::ProcessingInstruction(data) => (7, data.0.clone()),
            };
            let mut state = json!({"type":kind,"name":name,"parent":node.parent,"children":node.children,"connected":doc.is_connected(id),"active":doc.connected(id),"owner":doc.node_document(id)?,"namespace":node.namespace.uri(),"prefix":node.prefix,"local":doc.tag(id).ok()});
            if kind == 11
                && let Some(mode) = doc.shadow_mode(id)
            {
                state["shadow"] = json!({"host":doc.shadow_host(id),"mode":mode.as_str()});
            }
            Ok(state)
        }
        "create_pi" => {
            let node = doc.processing_instruction(a, b)?;
            Ok(json!(doc.created_in(node, id)?))
        }
        "document_encoding" => {
            if !matches!(doc.node(id)?.kind, Kind::Document) {
                return Err("Illegal Document receiver".into());
            }
            Ok(json!(
                doc.document_metadata(id)?
                    .map(|m| m.encoding.as_str())
                    .unwrap_or(doc.character_encoding())
            ))
        }
        "document_element" => {
            doc.document_metadata(id)?;
            Ok(json!(doc.node(id)?.children.iter().copied().find(
                |&node| matches!(doc.node(node).map(|n| &n.kind), Ok(Kind::Element(_)))
            )))
        }
        "document_head" | "document_body" => {
            doc.document_metadata(id)?;
            let root = doc
                .node(id)?
                .children
                .iter()
                .copied()
                .find(|&node| matches!(doc.node(node).map(|n| &n.kind), Ok(Kind::Element(_))));
            let name = if op == "document_head" {
                "head"
            } else {
                "body"
            };
            Ok(json!(root.and_then(|root| {
                doc.node(root).ok()?.children.iter().copied().find(|&node| {
                    doc.is_html(node, name) || (name == "body" && doc.is_html(node, "frameset"))
                })
            })))
        }
        "inner_html" => Ok(json!(doc.inner_html(id)?)),
        "outer_html" => Ok(json!(doc.outer_html(id)?)),
        "set_inner_html" | "set_outer_html" | "adjacent_html" => {
            let start = doc.len();
            match op {
                "set_inner_html" => doc.set_inner_html(id, a)?,
                "set_outer_html" => doc.set_outer_html(id, a)?,
                _ => doc.insert_adjacent_html(id, a, b)?,
            };
            let roots = start..doc.len();
            host.enforce_inserted_policy(roots)?;
            if op == "set_inner_html" {
                host.queue_scripts(id)?;
            }
            Ok(Value::Null)
        }
        "batch" => {
            let kind = match a {
                "append" => Mutation::Append,
                "prepend" => Mutation::Prepend,
                "replaceChildren" => Mutation::ReplaceChildren,
                "before" => Mutation::Before,
                "after" => Mutation::After,
                "replaceWith" => Mutation::ReplaceWith,
                _ => return Err("unknown batch mutation".into()),
            };
            let args: Vec<MutationArg> =
                serde_json::from_str(b).map_err(|_| "invalid batch arguments")?;
            let roots = doc.mutate(id, kind, args)?;
            host.enforce_inserted_policy(roots.iter().copied())?;
            for root in roots {
                host.queue_scripts(root)?;
            }
            Ok(Value::Null)
        }
        "replace_child" => {
            let node = a.parse().map_err(|_| "invalid child node")?;
            let old = b.parse().map_err(|_| "invalid replaced node")?;
            let roots = doc.replace_child(id, node, old)?;
            host.enforce_inserted_policy(roots.iter().copied())?;
            for root in roots {
                host.queue_scripts(root)?;
            }
            Ok(Value::Null)
        }
        "root_node" => Ok(json!(doc.root_node(id, a == "composed")?)),
        "shadow_root" => {
            doc.tag(id)?;
            Ok(json!(doc.open_shadow_root(id)))
        }
        "attach_shadow" => {
            let mode = match a {
                "open" => rook_dom::ShadowMode::Open,
                "closed" => rook_dom::ShadowMode::Closed,
                _ => return Err("invalid shadow root mode".into()),
            };
            Ok(json!(doc.attach_shadow(id, mode)?))
        }
        "shadow_active_element" => Ok(json!(doc.shadow_active_element(id)?)),
        "assigned_slot" => Ok(json!(doc.assigned_slot(id)?)),
        "assigned_nodes" => {
            let mut assigned = doc.assigned_nodes(id, a == "flatten")?;
            if b == "elements" {
                assigned.retain(|&node| doc.tag(node).is_ok());
            }
            Ok(json!(assigned))
        }
        "template_content" => Ok(json!(doc.template_content(id)?)),
        "adopt_node" => {
            let node = a.parse().map_err(|_| "invalid adopted node")?;
            doc.adopt_node(node, id)?;
            Ok(json!(node))
        }
        "create_fragment" => {
            let node = doc.fragment()?;
            Ok(json!(doc.created_in(node, id)?))
        }
        "text" => Ok(json!(doc.text_content(id)?)),
        "set_text" => {
            doc.set_text(id, a)?;
            host.queue_scripts(id)?;
            Ok(Value::Null)
        }
        "attr" => Ok(json!(doc.attr(id, a)?)),
        "attrs" => Ok(json!(
            doc.node(id)?
                .attributes
                .iter()
                .collect::<std::collections::BTreeMap<_, _>>()
        )),
        "attr_names" => Ok(json!(
            doc.node(id)?
                .attributes
                .all()
                .iter()
                .map(|a| &a.name)
                .collect::<Vec<_>>()
        )),
        "idl_attr" => Ok(json!(doc.attr_ns(id, "", a)?)),
        "set_idl_attr" => {
            doc.set_attr_ns(id, "", a, b)?;
            host.queue_scripts(id)?;
            Ok(Value::Null)
        }
        "remove_idl_attr" => {
            doc.remove_attr_ns(id, "", a)?;
            Ok(Value::Null)
        }
        "attr_ns" => Ok(json!(doc.attr_ns(id, a, b)?)),
        "set_attr_ns" => {
            let pair: Vec<String> =
                serde_json::from_str(b).map_err(|_| "invalid namespace attribute arguments")?;
            if pair.len() != 2 {
                return Err("invalid namespace attribute arguments".into());
            }
            doc.set_attr_ns(id, a, &pair[0], &pair[1])?;
            host.queue_scripts(id)?;
            Ok(Value::Null)
        }
        "remove_attr_ns" => {
            doc.remove_attr_ns(id, a, b)?;
            Ok(Value::Null)
        }
        "lookup_ns" => Ok(json!(doc.lookup_namespace(id, a))),
        "lookup_prefix" => Ok(json!(doc.lookup_prefix(id, a))),
        "set_attr" => {
            doc.set_attr(id, a, b)?;
            host.queue_scripts(id)?;
            Ok(Value::Null)
        }
        "remove_attr" => {
            doc.remove_attr(id, a)?;
            Ok(Value::Null)
        }
        "value" => Ok(json!(doc.value(id)?)),
        "set_value" => {
            doc.set_value(id, a)?;
            Ok(Value::Null)
        }
        "query" => Ok(json!(doc.query(id, a)?)),
        "query_first" => Ok(json!(doc.query_first(id, a)?)),
        "selector_matches" => Ok(json!(doc.matches_selector(id, a)?)),
        "selector_closest" => Ok(json!(doc.closest(id, a)?)),
        "find_id" => {
            if !matches!(doc.node(id)?.kind, Kind::Document | Kind::Fragment) {
                return Err("Illegal NonElementParentNode receiver".into());
            }
            if a.is_empty() {
                return Ok(Value::Null);
            }
            Ok(json!(doc.find_id_in(id, a)))
        }
        "create" => {
            let node = doc.element(a)?;
            let node = doc.created_in(node, id)?;
            if a.eq_ignore_ascii_case("script") {
                host.created_script(node);
            }
            Ok(json!(node))
        }
        "create_ns" => {
            let node = doc.element_ns(a, b)?;
            let node = doc.created_in(node, id)?;
            if doc.is_html(node, "script") {
                host.created_script(node);
            }
            Ok(json!(node))
        }
        "create_text" => {
            let node = doc.text(a)?;
            Ok(json!(doc.created_in(node, id)?))
        }
        "create_comment" => {
            let node = doc.comment(a)?;
            Ok(json!(doc.created_in(node, id)?))
        }
        "append" | "insert_before" => {
            let child: usize = a.parse().map_err(|_| "invalid child node")?;
            let roots = if matches!(doc.node(child)?.kind, Kind::Fragment) {
                doc.node(child)?.children.clone()
            } else {
                vec![child]
            };
            let before = if b.is_empty() {
                None
            } else {
                Some(b.parse().map_err(|_| "invalid reference node")?)
            };
            doc.insert_before(id, child, before)?;
            host.enforce_inserted_policy(roots.iter().copied())?;
            for root in roots {
                host.queue_scripts(root)?;
            }
            Ok(Value::Null)
        }
        "remove_child" => {
            let child = a.parse().map_err(|_| "invalid child node")?;
            if doc.node(child)?.parent != Some(id) {
                return Err("NotFoundError: node is not a child".into());
            }
            doc.remove(child)?;
            Ok(Value::Null)
        }
        "remove" => {
            doc.remove(id)?;
            Ok(Value::Null)
        }
        "title" => {
            doc.document_metadata(id)?;
            Ok(json!(doc.title_for(id)))
        }
        "set_title" => {
            doc.set_title_for(id, a)?;
            Ok(Value::Null)
        }
        _ => Err("DOM operation not supported".into()),
    }
}
