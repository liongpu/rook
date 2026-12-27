//! Resumable parser: a resource reply never reparses or replays preceding JS.
use super::{Engine, call_control};
use rook_dom::Parser;
use rook_protocol::{Request, ResourceReply, ScriptRequest};
use std::{collections::VecDeque, time::Instant};

pub(super) struct External {
    pub node: usize,
    pub request: ScriptRequest,
}
enum Waiting {
    Inline(usize, String),
    External(usize, ResourceReply),
}
enum Deferred {
    Classic(u64),
    Module(usize),
}
pub(super) struct Loading {
    parser: Parser,
    deferred: VecDeque<Deferred>,
    waiting: Option<Waiting>,
    body_style_pause: bool,
    pub pending: Option<External>,
    pub parsed: bool,
    pub after: Request,
}
impl Loading {
    pub(super) fn parser_frame_waiting(&self, sheets_blocking: bool) -> bool {
        self.pending.is_some()
            || sheets_blocking
                && (self.body_style_pause || self.waiting.is_some() || !self.deferred.is_empty())
    }
}
impl Engine {
    pub(super) fn begin_load(&mut self, request: &Request) -> Result<(), String> {
        if !self.page || self.loading.is_some() || request.resource_reply.is_some() {
            return Err("invalid document load transition".into());
        }
        if request.frame_depth > rook_protocol::MAX_FRAME_DEPTH {
            return Err("invalid managed frame depth".into());
        }
        if let Some(encoding) = &request.document_encoding {
            crate::encoding::canonical(encoding)?;
            self.host
                .borrow_mut()
                .document
                .set_character_encoding(encoding)?;
        }
        if request.decoding_errors {
            self.host
                .borrow_mut()
                .document
                .warnings
                .push("Malformed document byte sequences replaced by the selected decoder".into());
        }
        let after = Request {
            source: request.source.clone(),
            actions: request.actions.clone(),
            ..Default::default()
        };
        if request.manage_frame_load {
            self.frame_load_gate = super::frame::LoadGate::Observe;
            self.frame_prefetch_limit = request.frame_prefetch_limit.min(3);
        }
        self.host.borrow_mut().frame_messages.depth = request.frame_depth;
        self.loading = Some(Loading {
            parser: if request.document_encoding.is_some() {
                Parser::decoded(request.html.as_deref().unwrap_or(""))?
            } else {
                Parser::new(request.html.as_deref().unwrap_or(""))?
            },
            deferred: VecDeque::new(),
            waiting: None,
            body_style_pause: false,
            pending: None,
            parsed: false,
            after,
        });
        Ok(())
    }
    pub(super) fn resume_resource(&mut self, reply: &ResourceReply) -> Result<(), String> {
        if reply.image.is_some() || reply.encoding.is_some() {
            return Err("image payload cannot enter blocking script receiver".into());
        }
        let external = self
            .loading
            .as_mut()
            .and_then(|l| l.pending.take())
            .ok_or("unexpected resource reply")?;
        if external.request.token != reply.token
            || (reply.source.is_some() == reply.error.is_some())
        {
            return Err("resource reply token/state mismatch".into());
        }
        if self.host.borrow().sheets.blocking() {
            self.loading.as_mut().unwrap().waiting =
                Some(Waiting::External(external.node, reply.clone()));
            return Ok(());
        }
        self.finish_blocking(external.node, reply)
    }
    fn finish_blocking(&mut self, node: usize, reply: &ResourceReply) -> Result<(), String> {
        if self.host.borrow().document.node_document(node)? != 0 {
            return Ok(());
        }
        if !self.host.borrow().scripts_allowed {
            self.script_event(node, "script_error")?;
            return Ok(());
        }
        if let Some(source) = &reply.source {
            self.host.borrow_mut().charge_script(source.len(), false)?;
            self.page_script(node, source, reply.url.as_deref())?;
            self.script_event(node, "script_load")?;
        } else {
            self.warning(
                format!(
                    "External script failed: {}",
                    reply.error.as_deref().unwrap_or("unknown error")
                )
                .chars()
                .take(512)
                .collect(),
            );
            self.script_event(node, "script_error")?;
        }
        Ok(())
    }
    pub(super) fn advance_load(&mut self) -> Result<bool, String> {
        let deadline = self.host.borrow().layout.deadline;
        let check_deadline = || {
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                Err("execution deadline exceeded".to_owned())
            } else {
                Ok(())
            }
        };
        check_deadline()?;
        if self.loading.as_ref().is_some_and(|l| l.pending.is_some()) {
            return Ok(false);
        }
        self.host.borrow_mut().sync_sheets()?;
        if self.loading.as_ref().is_some_and(|l| l.body_style_pause) {
            if self.host.borrow().sheets.blocking() {
                return Ok(false);
            }
            self.loading.as_mut().unwrap().body_style_pause = false;
        }
        if self.loading.as_ref().is_some_and(|l| l.waiting.is_some()) {
            if self.host.borrow().sheets.blocking() {
                return Ok(false);
            }
            check_deadline()?;
            let waiting = self.loading.as_mut().unwrap().waiting.take().unwrap();
            match waiting {
                Waiting::Inline(node, source) => self.parser_inline_script(node, &source)?,
                Waiting::External(node, reply) => self.finish_blocking(node, &reply)?,
            }
        }
        let mut tokens = 0usize;
        loop {
            if tokens.is_multiple_of(256) {
                check_deadline()?;
            }
            let parsed = self.loading.as_ref().ok_or("missing load state")?.parsed;
            if parsed {
                check_deadline()?;
                self.pump_modules(None)?;
                if !self.host.borrow().scripts_allowed {
                    self.loading.as_mut().unwrap().deferred.clear();
                }
                loop {
                    check_deadline()?;
                    let next = self.loading.as_ref().unwrap().deferred.front();
                    match next {
                        Some(Deferred::Classic(token)) => {
                            if self.host.borrow().sheets.blocking() {
                                return Ok(false);
                            }
                            let ready = { self.host.borrow_mut().take_deferred_script(*token) };
                            let Some((node, reply)) = ready else {
                                return Ok(false);
                            };
                            self.loading.as_mut().unwrap().deferred.pop_front();
                            self.run_async(node, reply)?;
                        }
                        Some(Deferred::Module(root)) => {
                            if self.host.borrow().sheets.blocking() {
                                return Ok(false);
                            }
                            let root = *root;
                            if !self.pump_modules(Some(root))? {
                                return Ok(false);
                            }
                            self.loading.as_mut().unwrap().deferred.pop_front();
                        }
                        None => break,
                    }
                }
                self.dom_ready = true;
                self.script_event(0, "dom_ready")?;
                self.maybe_complete_document()?;
                return Ok(true);
            }
            let token = self.loading.as_mut().unwrap().parser.next();
            let Some(token) = token else {
                check_deadline()?;
                self.host.borrow_mut().sync_sheets()?;
                self.host.borrow_mut().document.finish()?;
                self.loading.as_mut().unwrap().parsed = true;
                self.script_event(0, "parsed")?;
                continue;
            };
            tokens += 1;
            let token = token?;
            let style_end = matches!(&token, rook_dom::Token::End(name) if name == "style");
            let (start_link, special_start): (bool, Option<&'static str>) =
                if let rook_dom::Token::Start { name, .. } = &token {
                    let special = match name.as_str() {
                        "pre" => Some("pre"),
                        "listing" => Some("listing"),
                        "textarea" => Some("textarea"),
                        "script" => Some("script"),
                        "style" => Some("style"),
                        "title" => Some("title"),
                        "xmp" => Some("xmp"),
                        "iframe" => Some("iframe"),
                        "noembed" => Some("noembed"),
                        "noframes" => Some("noframes"),
                        "noscript" => Some("noscript"),
                        "plaintext" => Some("plaintext"),
                        _ => None,
                    };
                    (name == "link", special)
                } else {
                    (false, None)
                };
            let is_start = matches!(&token, rook_dom::Token::Start { .. });
            let (script, blocked, parsed_link) = {
                let mut host = self.host.borrow_mut();
                let old = host.scripts_allowed;
                let start = host.document.len();
                let script = host.document.push(token)?;
                let mut roots = start..host.document.len();
                let has_new = !roots.is_empty();
                let mut found_link = None;
                if has_new {
                    let mut may_have_policy = false;
                    for id in roots.clone() {
                        if host.document.is_html(id, "link") {
                            host.sheets.parser_node(id);
                            if found_link.is_none() {
                                found_link = Some(id);
                            }
                        } else if host.document.is_html(id, "style") {
                            host.sheets.parser_node(id);
                        } else if host.document.is_html(id, "meta")
                            || host
                                .document
                                .node(id)
                                .is_ok_and(|node| !node.children.is_empty())
                        {
                            may_have_policy = true;
                        }
                    }
                    if may_have_policy {
                        host.enforce_inserted_policy(roots.by_ref())?;
                    }
                }
                (script, old && !host.scripts_allowed, found_link)
            };
            if blocked {
                self.block_dynamic_code();
                self.loading.as_mut().unwrap().deferred.clear();
            }
            self.host.borrow().document.configure_parser(
                &mut self.loading.as_mut().unwrap().parser,
                if is_start {
                    Some(special_start.unwrap_or(""))
                } else {
                    None
                },
            );
            if style_end || start_link {
                check_deadline()?;
                self.host.borrow_mut().sync_sheets()?;
                if let Some(link) = parsed_link
                    && self.host.borrow().sheets.blocks_node(link)
                    && self.host.borrow().document.descendants(3).contains(&link)
                {
                    self.loading.as_mut().unwrap().body_style_pause = true;
                    return Ok(false);
                }
            }
            let Some(node) = script else {
                continue;
            };
            check_deadline()?;
            self.host.borrow_mut().sync_sheets()?;
            let prepared = { self.host.borrow_mut().prepare_script(node, true)? };
            match prepared {
                Some(super::scripts::Prepared::Inline(source)) => {
                    if self.host.borrow().sheets.blocking() {
                        self.loading.as_mut().unwrap().waiting =
                            Some(Waiting::Inline(node, source));
                        return Ok(false);
                    }
                    self.parser_inline_script(node, &source)?
                }
                Some(super::scripts::Prepared::External {
                    request,
                    asynchronous,
                    defer,
                    ..
                }) => {
                    if asynchronous {
                        self.host.borrow_mut().enqueue_script(node, request, false);
                    } else if defer {
                        let token = request.token;
                        self.host
                            .borrow_mut()
                            .enqueue_deferred_script(node, request);
                        self.loading
                            .as_mut()
                            .unwrap()
                            .deferred
                            .push_back(Deferred::Classic(token));
                    } else {
                        self.loading.as_mut().unwrap().pending = Some(External { node, request });
                        return Ok(false);
                    }
                }
                Some(super::scripts::Prepared::ImportMap { source, base }) => {
                    self.register_import_map(&source, &base)?;
                }
                Some(super::scripts::Prepared::Module(prepared)) => {
                    let deferred = prepared.deferred;
                    let root = self.start_module(node, prepared)?;
                    if deferred {
                        self.loading
                            .as_mut()
                            .unwrap()
                            .deferred
                            .push_back(Deferred::Module(root));
                    }
                }
                Some(super::scripts::Prepared::Failure(error)) => {
                    self.warning(format!("External script failed: {error}"));
                    self.script_event(node, "script_error")?;
                }
                None => {}
            }
        }
    }
    pub(super) fn advance_background_load(&mut self) -> Result<(), String> {
        if self.loading.as_ref().is_some_and(|l| {
            (l.parsed || l.waiting.is_some() || l.body_style_pause) && l.pending.is_none()
        }) && self.advance_load()?
        {
            let after = self.loading.take().ok_or("missing completed load")?.after;
            if !self.document_complete && !self.has_navigation() {
                self.deferred_actions = Some(after);
            } else {
                self.completion_result = Some(self.perform_actions(&after)?);
            }
        }
        Ok(())
    }
    pub(super) fn page_script(
        &mut self,
        node: usize,
        source: &str,
        url: Option<&str>,
    ) -> Result<(), String> {
        if self.host.borrow().document.node_document(node)? != 0 {
            return Ok(());
        }
        if !self.host.borrow().scripts_allowed {
            self.warning("Script blocked by page policy before execution".into());
            return Ok(());
        }
        self.run_page_script(node, source, url)
    }
    fn parser_inline_script(&mut self, node: usize, source: &str) -> Result<(), String> {
        let allowed = {
            let host = self.host.borrow();
            host.document.node_document(node)? == 0
                && (host.scripts_allowed || host.inline_csp_authorizes(source))
        };
        if allowed {
            self.run_page_script(node, source, None)?;
        }
        Ok(())
    }
    fn run_page_script(
        &mut self,
        node: usize,
        source: &str,
        url: Option<&str>,
    ) -> Result<(), String> {
        self.host.borrow_mut().replace_current_script(node);
        rook_protocol::execution_profile::mark("script.begin");
        let result = super::run_code_at(&mut self.isolate, &self.context, source, false, url);
        rook_protocol::execution_profile::mark("script.end");
        match result {
            Ok(_) => Ok(()),
            Err(error)
                if !self.isolate.is_execution_terminating() && !self.console.borrow().exceeded =>
            {
                self.host
                    .borrow_mut()
                    .warn(format!("Uncaught script error: {error}"));
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
    pub(super) fn script_event(&mut self, node: usize, kind: &'static str) -> Result<(), String> {
        let control = self.lifecycle.as_ref().ok_or("page control unavailable")?;
        call_control(&mut self.isolate, &self.context, control, kind, node, "")?;
        self.host.borrow_mut().sync_sheets()
    }
    fn warning(&self, message: String) {
        self.host.borrow_mut().warn(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_load_deadline_stops_before_consuming_a_token() {
        let mut engine = Engine::new(true, "https://example.test/", true, true).unwrap();
        engine
            .begin_load(&Request {
                html: Some("<p id=content>Hello</p>".into()),
                ..Request::default()
            })
            .unwrap();
        let initial_nodes = engine.host.borrow().document.len();
        engine.host.borrow_mut().layout.deadline = Some(Instant::now());
        assert_eq!(
            engine.advance_load(),
            Err("execution deadline exceeded".into())
        );
        assert_eq!(engine.host.borrow().document.len(), initial_nodes);
        assert!(!engine.loading.as_ref().unwrap().parsed);

        engine.host.borrow_mut().layout.deadline = None;
        assert!(engine.advance_load().unwrap());
        let host = engine.host.borrow();
        assert!(host.document.query_first(0, "#content").unwrap().is_some());
    }
}
