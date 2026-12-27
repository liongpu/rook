//! Script preparation shared by the parser and DOM insertion bindings.
use crate::dom::{Host, HostSlot};
use rook_protocol::{CorsMode, MAX_SCRIPT_RESOURCES, ResourceReply, ScriptRequest};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
#[derive(Clone, Copy, PartialEq)]
pub(super) enum OrderedScript {
    Classic(u64),
    Module(usize),
}
#[derive(Default)]
pub(super) struct Scripts {
    started: BTreeSet<usize>,
    force_async: BTreeSet<usize>,
    candidates: VecDeque<usize>,
    count: usize,
    bytes: usize,
    resources: usize,
    pending: BTreeMap<u64, Pending>,
    ordered: VecDeque<OrderedScript>,
    outbox: VecDeque<ScriptRequest>,
    pub errors: VecDeque<(usize, String)>,
}
pub(super) struct Pending {
    pub node: usize,
    pub ordered: bool,
    pub reply: Option<ResourceReply>,
    held: bool,
}
pub(super) enum Prepared {
    Inline(String),
    ImportMap {
        source: String,
        base: String,
    },
    Module(super::modules::Prepared),
    External {
        request: ScriptRequest,
        asynchronous: bool,
        defer: bool,
        ordered: bool,
    },
    Failure(String),
}
impl Host {
    pub(super) fn inline_csp_authorizes(&self, source: &str) -> bool {
        if self.inline_csp_sha256.is_empty()
            || source.len() > rook_protocol::MAX_SCRIPT_RESOURCE_BYTES
        {
            return false;
        }
        let actual = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, source.as_bytes());
        self.inline_csp_sha256
            .iter()
            .any(|hash| hash == actual.as_ref())
    }

    pub fn charge_script(&mut self, bytes: usize, count: bool) -> Result<(), String> {
        self.scripts.bytes = self.scripts.bytes.saturating_add(bytes);
        self.scripts.count += usize::from(count);
        if bytes > rook_protocol::MAX_SCRIPT_RESOURCE_BYTES
            || self.scripts.bytes > rook_protocol::MAX_PAGE_SCRIPT_BYTES
            || self.scripts.count > 64
        {
            return Err("page script budget exceeded".into());
        }
        Ok(())
    }
    pub fn created_script(&mut self, id: usize) {
        self.scripts.force_async.insert(id);
    }
    pub fn cloned_scripts(&mut self, pairs: &[(usize, usize)]) {
        for &(source, copy) in pairs {
            if self.document.is_html(copy, "script") {
                self.created_script(copy);
                if self.scripts.started.contains(&source) {
                    self.scripts.started.insert(copy);
                }
            }
        }
    }
    pub fn script_async(&self, id: usize) -> Result<bool, String> {
        Ok(self.scripts.force_async.contains(&id)
            || self.document.attr_ns(id, "", "async")?.is_some())
    }
    pub fn set_script_async(&mut self, id: usize, value: bool) -> Result<(), String> {
        self.scripts.force_async.remove(&id);
        if value {
            self.document.set_attr_ns(id, "", "async", "")?;
        } else {
            self.document.remove_attr_ns(id, "", "async")?;
        }
        self.queue_scripts(id)
    }
    pub(super) fn replace_current_script(&mut self, node: usize) -> Option<usize> {
        let current = self
            .document
            .root_node(node, false)
            .ok()
            .filter(|&root| self.document.shadow_host(root).is_none())
            .map(|_| node);
        std::mem::replace(&mut self.current_script, current)
    }

    pub fn queue_scripts(&mut self, root: usize) -> Result<(), String> {
        if !self.document.connected(root) {
            return Ok(());
        }
        let mut nodes = self.document.descendants(root);
        nodes.push(root);
        if let Some(parent) = self.document.node(root)?.parent {
            nodes.push(parent);
        }
        for node in nodes {
            if self.document.tag(node).ok() == Some("script")
                && !self.document.node(node)?.inert_script
                && !self.scripts.started.contains(&node)
                && !self.scripts.candidates.contains(&node)
            {
                if self.scripts.candidates.len() >= 128 {
                    return Err("script insertion queue limit exceeded".into());
                }
                self.scripts.candidates.push_back(node);
            }
        }
        Ok(())
    }
    pub fn warn(&mut self, text: String) {
        if self.document.warnings.len() < 32 {
            self.document
                .warnings
                .push(text.chars().take(512).collect());
        }
    }
    pub fn prepare_script(
        &mut self,
        node: usize,
        parser: bool,
    ) -> Result<Option<Prepared>, String> {
        if self.document.node(node)?.namespace != rook_dom::Namespace::Html {
            if self.scripts.started.insert(node) {
                self.warn("Foreign script execution is not supported yet; script blocked".into());
            }
            return Ok(None);
        }
        if self.document.node(node)?.inert_script || self.scripts.started.contains(&node) {
            return Ok(None);
        }
        if !parser && !self.document.connected(node) {
            return Ok(None);
        }
        let mut ancestor = self.document.node(node)?.parent;
        while let Some(id) = ancestor {
            if self.document.is_html(id, "template") {
                return Ok(None);
            }
            ancestor = self.document.node(id)?.parent;
        }
        let attrs = self.document.node(node)?.attributes.clone();
        let source = self.document.text_content(node)?;
        let kind = attrs
            .get("type")
            .map(|v| {
                v.trim_matches(|c: char| c.is_ascii_whitespace())
                    .to_ascii_lowercase()
            })
            .unwrap_or_default();
        if !attrs.contains_key("src") && source.is_empty() && kind != "importmap" {
            return Ok(None);
        }
        if kind != "module"
            && kind != "importmap"
            && !kind.is_empty()
            && !rook_protocol::is_javascript_mime(&kind)
        {
            return Ok(None);
        }
        // The module keyword uses an exact ASCII-case-insensitive match, not
        // MIME whitespace trimming. A padded type is an inert data block.
        if matches!(kind.as_str(), "module" | "importmap")
            && !attrs
                .get("type")
                .is_some_and(|v| v.eq_ignore_ascii_case(&kind))
        {
            return Ok(None);
        }
        self.scripts.started.insert(node);
        if !self.scripts_allowed {
            if parser
                && self.document.is_html(node, "script")
                && !matches!(kind.as_str(), "module" | "importmap")
                && !attrs.contains_key("src")
                && !attrs.contains_key("nomodule")
                && (attrs.contains_key("type") || !attrs.contains_key("language"))
                && self.inline_csp_authorizes(&source)
            {
                self.charge_script(source.len(), true)?;
                return Ok(Some(Prepared::Inline(source)));
            }
            return Ok(None);
        }
        if kind == "importmap" {
            if attrs.contains_key("src") {
                self.warn("External import maps are not supported; map blocked".into());
                return Ok(None);
            }
            return Ok(Some(Prepared::ImportMap {
                source,
                base: self.base_url()?.into(),
            }));
        }
        if kind == "module" {
            let url = if let Some(src) = attrs.get("src") {
                if src.trim().is_empty() {
                    return Ok(Some(Prepared::Failure("empty module src".into())));
                }
                self.resolve_html(src)?
            } else {
                self.base_url()?.into()
            };
            return Ok(Some(Prepared::Module(super::modules::Prepared {
                url,
                source: (!attrs.contains_key("src")).then_some(source),
                integrity: attrs.get("integrity").cloned(),
                cors: if attrs
                    .get("crossorigin")
                    .is_some_and(|v| v.eq_ignore_ascii_case("use-credentials"))
                {
                    CorsMode::Credentials
                } else {
                    CorsMode::Anonymous
                },
                deferred: parser && !attrs.contains_key("async"),
                ordered: !parser && !self.script_async(node)?,
            })));
        }
        if attrs.contains_key("nomodule") {
            self.warn("nomodule script skipped; module support incomplete".into());
            return Ok(None);
        }
        if let Some(src) = attrs.get("src") {
            self.charge_script(0, true)?;
            self.scripts.resources += 1;
            if self.scripts.resources > MAX_SCRIPT_RESOURCES {
                return Err("script resource count limit exceeded".into());
            }
            if src.trim().is_empty() {
                return Ok(Some(Prepared::Failure("empty script src".into())));
            }
            let url = match self.resolve_html(src) {
                Ok(url) => url,
                Err(error) => return Ok(Some(Prepared::Failure(format!("invalid URL: {error}")))),
            };
            if url.len() > 4096 || attrs.get("integrity").is_some_and(|v| v.len() > 64 * 1024) {
                return Ok(Some(Prepared::Failure(
                    "script URL/integrity metadata limit exceeded".into(),
                )));
            }
            let cors = match attrs.get("crossorigin").map(|v| v.to_ascii_lowercase()) {
                None => CorsMode::None,
                Some(value) if value == "use-credentials" => CorsMode::Credentials,
                _ => CorsMode::Anonymous,
            };
            let asynchronous = attrs.contains_key("async");
            // A dynamically created script defaults to async unless its async
            // IDL setter explicitly cleared the force-async flag before insertion.
            let ordered = !parser && !asynchronous && !self.dynamic_default_async(node);
            let request = ScriptRequest {
                fallback_encoding: {
                    let encoding = crate::encoding::element_fallback(&self.document, node)?;
                    (encoding != encoding_rs::UTF_8).then(|| encoding.name().into())
                },
                kind: rook_protocol::ResourceKind::Script,
                token: self.scripts.resources as u64,
                url,
                cors,
                integrity: attrs.get("integrity").cloned(),
                module: false,
                module_kind: rook_protocol::ModuleKind::JavaScript,
            };
            Ok(Some(Prepared::External {
                request,
                asynchronous,
                defer: attrs.contains_key("defer"),
                ordered,
            }))
        } else {
            self.charge_script(source.len(), true)?;
            Ok(Some(Prepared::Inline(source)))
        }
    }
    fn dynamic_default_async(&self, id: usize) -> bool {
        self.scripts.force_async.contains(&id)
    }
    pub fn enqueue_script(&mut self, node: usize, request: ScriptRequest, ordered: bool) {
        let token = request.token;
        self.scripts.pending.insert(
            token,
            Pending {
                node,
                ordered,
                reply: None,
                held: false,
            },
        );
        if ordered {
            self.scripts
                .ordered
                .push_back(OrderedScript::Classic(token));
        }
        if let Some((generation, sender)) = &self.script_events {
            if sender
                .try_send(rook_protocol::WorkerOutput::Resource {
                    generation: *generation,
                    request,
                })
                .is_err()
            {
                self.quota_error = Some("script event output queue limit exceeded".into());
            }
        } else {
            self.scripts.outbox.push_back(request);
        }
    }
    pub fn script_pending(&self) -> bool {
        (self.scripts_allowed && !self.scripts.pending.is_empty())
            || !self.scripts.errors.is_empty()
    }
    pub fn cancel_prepared_scripts(&mut self) {
        let buffered = self
            .scripts
            .pending
            .iter()
            .filter_map(|(token, pending)| pending.reply.as_ref().map(|_| *token))
            .collect::<Vec<_>>();
        for token in buffered {
            if let Some(pending) = self.scripts.pending.remove(&token) {
                self.scripts
                    .errors
                    .push_back((pending.node, "script blocked by page policy".into()));
            }
        }
        // Keep in-flight tokens for one legitimate late reply, but retire their
        // ordering/load blockers. Delivery rechecks the monotonic native policy.
        for pending in self.scripts.pending.values_mut() {
            pending.held = false;
            pending.ordered = false;
        }
        self.scripts.ordered.clear();
    }
    pub fn enqueue_deferred_script(&mut self, node: usize, request: ScriptRequest) {
        let token = request.token;
        self.enqueue_script(node, request, false);
        self.scripts.pending.get_mut(&token).unwrap().held = true;
    }
    pub fn take_deferred_script(&mut self, token: u64) -> Option<(usize, ResourceReply)> {
        let pending = self.scripts.pending.get(&token)?;
        if !pending.held || pending.reply.is_none() {
            return None;
        }
        let pending = self.scripts.pending.remove(&token)?;
        Some((pending.node, pending.reply?))
    }
    pub fn module_request(
        &mut self,
        url: String,
        cors: CorsMode,
        integrity: Option<String>,
        module_kind: rook_protocol::ModuleKind,
    ) -> Result<ScriptRequest, String> {
        if !self.scripts_allowed {
            return Err("module loading blocked by page policy".into());
        }
        self.charge_script(0, true)?;
        self.scripts.resources += 1;
        if self.scripts.resources > MAX_SCRIPT_RESOURCES {
            return Err("script resource count limit exceeded".into());
        }
        let request = ScriptRequest {
            fallback_encoding: None,
            kind: rook_protocol::ResourceKind::Script,
            token: self.scripts.resources as u64,
            url,
            cors,
            integrity,
            module: true,
            module_kind,
        };
        if let Some((generation, sender)) = &self.script_events {
            sender
                .try_send(rook_protocol::WorkerOutput::Resource {
                    generation: *generation,
                    request: request.clone(),
                })
                .map_err(|_| "module event output queue limit exceeded")?;
        } else {
            self.scripts.outbox.push_back(request.clone());
        }
        Ok(request)
    }
    pub fn take_script_requests(&mut self) -> Vec<ScriptRequest> {
        self.scripts.outbox.drain(..).collect()
    }
    pub fn receive_script(
        &mut self,
        reply: ResourceReply,
    ) -> Result<Option<(usize, ResourceReply)>, String> {
        let token = reply.token;
        if !self.scripts.pending.contains_key(&token) {
            return Err("unexpected async script reply token".into());
        }
        if reply.source.is_some() == reply.error.is_some()
            || reply.image.is_some()
            || reply.encoding.is_some()
        {
            return Err("script reply payload/state mismatch".into());
        }
        if let Some(source) = &reply.source {
            self.charge_script(source.len(), false)?;
        }
        let pending = self.scripts.pending.get_mut(&token).unwrap();
        if pending.reply.is_some() {
            return Err("duplicate script reply".into());
        }
        if pending.ordered || pending.held {
            pending.reply = Some(reply);
            Ok(None)
        } else {
            let node = pending.node;
            self.scripts.pending.remove(&token);
            Ok(Some((node, reply)))
        }
    }
    pub fn enqueue_module_order(&mut self, root: usize) {
        self.scripts.ordered.push_back(OrderedScript::Module(root));
    }
    pub fn next_ordered(&self) -> Option<OrderedScript> {
        self.scripts.ordered.front().copied()
    }
    pub fn finish_ordered_module(&mut self, root: usize) -> Result<(), String> {
        if self.scripts.ordered.pop_front() != Some(OrderedScript::Module(root)) {
            return Err("module ordering state mismatch".into());
        }
        Ok(())
    }
    pub fn next_ordered_script(&mut self) -> Option<(usize, ResourceReply)> {
        let OrderedScript::Classic(token) = *self.scripts.ordered.front()? else {
            return None;
        };
        self.scripts.pending.get(&token)?.reply.as_ref()?;
        self.scripts.ordered.pop_front();
        let mut pending = self.scripts.pending.remove(&token)?;
        Some((pending.node, pending.reply.take()?))
    }
}

pub(super) fn flush(
    scope: &mut v8::PinScope,
    _: v8::FunctionCallbackArguments,
    _: v8::ReturnValue,
) {
    let Some(host) = scope.get_slot::<HostSlot>().cloned() else {
        scope.terminate_execution();
        return;
    };
    loop {
        let candidate = { host.borrow_mut().scripts.candidates.pop_front() };
        let Some(node) = candidate else {
            return;
        };
        let prepared = { host.borrow_mut().prepare_script(node, false) };
        match prepared {
            Ok(Some(Prepared::Inline(source))) => run_inline(scope, &host, node, &source),
            Ok(Some(Prepared::ImportMap { source, base })) => {
                if let Err(error) = super::modules::register_import_map(scope, &source, &base) {
                    host.borrow_mut().quota_error = Some(error);
                    scope.terminate_execution();
                }
            }
            Ok(Some(Prepared::Module(prepared))) => {
                if let Err(error) = super::modules::start(scope, node, prepared) {
                    host.borrow_mut().quota_error = Some(error);
                    scope.terminate_execution();
                }
            }
            Ok(Some(Prepared::External {
                request, ordered, ..
            })) => host.borrow_mut().enqueue_script(node, request, ordered),
            Ok(Some(Prepared::Failure(error))) => {
                host.borrow_mut().scripts.errors.push_back((node, error))
            }
            Ok(None) => {}
            Err(error) => {
                host.borrow_mut().quota_error = Some(error);
                scope.terminate_execution();
                return;
            }
        }
        if scope.is_execution_terminating() {
            return;
        }
    }
}
fn run_inline(scope: &mut v8::PinScope, host: &HostSlot, node: usize, source: &str) {
    let previous = { host.borrow_mut().replace_current_script(node) };
    v8::tc_scope!(let scope,scope);
    let base = host
        .borrow()
        .base_url()
        .map(String::from)
        .unwrap_or_default();
    let name = v8::String::new(scope, &base);
    let origin = name.map(|name| {
        v8::ScriptOrigin::new(
            scope,
            name.into(),
            0,
            0,
            false,
            -1,
            None,
            false,
            false,
            false,
            None,
        )
    });
    let code = v8::String::new(scope, source);
    let result = code
        .and_then(|code| v8::Script::compile(scope, code, origin.as_ref()))
        .and_then(|script| script.run(scope));
    host.borrow_mut().current_script = previous;
    if result.is_none() && !scope.is_execution_terminating() {
        let detail = scope
            .exception()
            .and_then(|error| error.to_string(scope))
            .map(|text| text.to_rust_string_lossy(scope))
            .unwrap_or_else(|| "exception (detail omitted)".into());
        host.borrow_mut()
            .warn(format!("Uncaught dynamic script error: {detail}"));
    }
}
