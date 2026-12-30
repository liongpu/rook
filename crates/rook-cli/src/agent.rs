//! Local, trusted-client NDJSON API. Pages cannot open this transport.
mod frame_message;

use crate::{
    frame_prefetch::{ParserLoad, Pending as PrefetchedFrame, Prefetches},
    navigation_history::{Entry, NavigationHistory, Traversal},
    worker,
};
use rook_net::FrameEmbedding;
use rook_protocol::{
    Action, FrameDescriptor, FrameDiscovery, FrameLoadEvent, FramePolicy, FrameSource, FrameStamp,
    HistoryScroll, Request, Response, SnapshotPage, WorkerCommand,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
#[cfg(not(target_os = "windows"))]
use std::io::Read;
use std::{
    collections::BTreeMap,
    io::{self, Write},
    sync::Arc,
};

const MAX_SESSIONS: usize = rook_protocol::MAX_FRAME_DEPTH as usize + 1;
const MAX_AUTOMATIC_ATTEMPTS: usize = 32;
const MAX_FRAME_LIFECYCLE_ROUNDS: usize = MAX_AUTOMATIC_ATTEMPTS + 4;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    id: u64,
    method: String,
    #[serde(default = "empty")]
    params: Value,
}
fn empty() -> Value {
    json!({})
}
#[cfg(test)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    #[serde(default = "scripting_default")]
    scripting_enabled: bool,
    url: Option<String>,
    #[serde(default = "capture_snapshot_default")]
    capture_snapshot: bool,
    #[serde(default = "automatic_frames_default")]
    automatic_frames: bool,
}
fn automatic_frames_default() -> bool {
    true
}
fn scripting_default() -> bool {
    true
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionParam {
    session: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnapshotParams {
    session: String,
    cursor: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Navigate {
    session: String,
    url: String,
    #[serde(default = "capture_snapshot_default")]
    capture_snapshot: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenFrame {
    session: String,
    #[serde(rename = "ref")]
    reference: String,
    #[serde(default = "capture_snapshot_default")]
    capture_snapshot: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    session: String,
    delta: Option<i32>,
    #[serde(default = "capture_snapshot_default")]
    capture_snapshot: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Load {
    session: String,
    html: String,
    #[serde(default)]
    url: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evaluate {
    session: String,
    source: String,
    #[serde(default = "capture_snapshot_default")]
    capture_snapshot: bool,
    #[serde(default)]
    await_promise: bool,
    #[serde(default = "await_timeout_default")]
    timeout_ms: u64,
}
fn await_timeout_default() -> u64 {
    2000
}
fn capture_snapshot_default() -> bool {
    true
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Click {
    session: String,
    #[serde(rename = "ref")]
    reference: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fill {
    session: String,
    #[serde(rename = "ref")]
    reference: String,
    value: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PressKey {
    session: String,
    #[serde(rename = "ref")]
    reference: Option<String>,
    key: String,
    #[serde(default)]
    modifiers: Vec<rook_protocol::KeyModifier>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TypeText {
    session: String,
    #[serde(rename = "ref")]
    reference: String,
    text: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectText {
    session: String,
    #[serde(rename = "ref")]
    reference: String,
    start: u32,
    end: u32,
    #[serde(default = "default_direction")]
    direction: String,
}
fn default_direction() -> String {
    "none".into()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Extract {
    session: String,
    selector: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wait {
    session: String,
    #[serde(default)]
    selector: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    text_gone: Option<String>,
    #[serde(default)]
    network_idle: bool,
    #[serde(default = "wait_default")]
    timeout_ms: u64,
}
#[derive(Clone)]
pub(super) struct WaitSpec {
    pub selector: Option<String>,
    pub text: Option<String>,
    pub text_gone: Option<String>,
    pub network_idle: bool,
    pub await_promise: bool,
    pub capture_snapshot: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InspectA11y {
    session: String,
    #[serde(default = "capture_snapshot_default")]
    visible_only: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtractMarkdown {
    session: String,
    #[serde(default)]
    selector: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectOption {
    session: String,
    #[serde(rename = "ref")]
    reference: String,
    #[serde(default)]
    value: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    index: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClearableLog {
    session: String,
    #[serde(default)]
    clear: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetRequestPolicy {
    session: String,
    #[serde(default)]
    block_resource_types: Vec<String>,
    #[serde(default)]
    block_url_patterns: Vec<String>,
}
fn wait_default() -> u64 {
    1000
}
fn params<T: DeserializeOwned>(value: Value) -> Result<T, String> {
    if !value.is_object() {
        return Err("invalid parameters: expected object".into());
    }
    serde_json::from_value(value).map_err(|e| format!("invalid parameters: {e}"))
}
#[derive(Clone, Copy)]
struct Target {
    contact: Option<rook_dom::ContactField>,
    node: usize,
    revision: u64,
}
#[derive(Clone)]
struct FrameBinding {
    owner: String,
    generation: u64,
    node: usize,
    descriptor: std::sync::Arc<FrameDescriptor>,
    embedding: Option<std::sync::Arc<FrameEmbedding>>,
    sandboxed: bool,
    sequence: u64,
}
struct FrameStart {
    name: String,
    binding: FrameBinding,
    scripts: bool,
    automatic: bool,
    discover_children: bool,
}
enum PreparedFrame {
    Document(worker::Session, Option<Box<rook_net::Fetched>>),
    Started(Box<EarlyFramePage>),
}
enum FramePageLoad {
    Document(Option<Box<rook_net::Fetched>>),
    Started(Box<Response>, Entry, Option<rook_protocol::Viewport>),
}
type LoadedFrame = Result<(Page, (Response, Entry)), String>;
pub(crate) struct EarlyFramePage {
    page: Page,
    response: Box<Response>,
    entry: Entry,
}
impl EarlyFramePage {
    pub(crate) fn load(
        worker: worker::Session,
        fetched: rook_net::Fetched,
        viewport: rook_protocol::Viewport,
        scripts: bool,
        depth: u8,
    ) -> Result<Box<Self>, String> {
        let entry = Entry::fetched(&fetched.url, true);
        let mut page = Page::new(Some(worker), scripts);
        page.frame_depth = depth;
        page.viewport = viewport;
        page.automatic_frames = Some(AutomaticFrames::default());
        page.begin_navigation()?;
        let response =
            Box::new(
                page.load_fetched_in_scope(fetched, Some(false), None, false, &mut || Ok(()))?,
            );
        Ok(Box::new(Self {
            page,
            response,
            entry,
        }))
    }
}
impl FrameBinding {
    fn prepare(
        &self,
        service: std::sync::Arc<crate::resources::Service>,
        scripts: bool,
        prefetched: Option<PrefetchedFrame>,
    ) -> Result<PreparedFrame, String> {
        match &self.descriptor.source {
            FrameSource::Blank | FrameSource::Inline(_) => {
                if self
                    .embedding
                    .as_ref()
                    .is_some_and(|embedding| !embedding.allows_srcdoc())
                {
                    return Err("iframe srcdoc under an inherited CSP is unsupported".into());
                }
                Ok(PreparedFrame::Document(
                    worker::Session::start(service)?,
                    None,
                ))
            }
            FrameSource::Url(url) => {
                let embedding = self
                    .embedding
                    .clone()
                    .ok_or("network iframe requires a fetched parent document")?;
                embedding.check_initial_source(url)?;
                let (worker, fetched) = match prefetched {
                    Some(task) if task.has_started() => {
                        return task.started_frame().map(PreparedFrame::Started);
                    }
                    Some(task) => task.attach_document(service)?,
                    None => worker::Session::fetch_session_frame(service, url, embedding, scripts)?,
                };
                Ok(PreparedFrame::Document(worker, Some(Box::new(fetched))))
            }
        }
    }
}

#[derive(Default)]
struct AutomaticFrames {
    observed: Option<FrameStamp>,
    scanned: Option<FrameStamp>,
    scanned_url: String,
    attempted: BTreeMap<usize, [u8; 32]>,
    attempts: usize,
    deferred: bool,
    after_window: bool,
    prefetches: Prefetches,
}
#[derive(Default)]
struct FrameRound {
    loads: Vec<Value>,
    failed: Vec<FrameLoadEvent>,
    parent_url: String,
}

impl FrameBinding {
    fn matches(&self, descriptor: &FrameDescriptor) -> bool {
        descriptor.parent_url == self.descriptor.parent_url
            && descriptor.source == self.descriptor.source
            && descriptor.sandboxed == self.descriptor.sandboxed
    }
}
struct Page {
    capture: Option<crate::capture::Capture>,
    viewport: rook_protocol::Viewport,
    scripting_enabled: bool,
    worker: Option<worker::Session>,
    frame: Option<FrameBinding>,
    frame_depth: u8,
    frame_layout_revision: Option<u64>,
    frame_load_pending: bool,
    frame_load_announced: Option<u64>,
    parser_frame_slots: usize,
    automatic_frames: Option<AutomaticFrames>,
    unclaimed_frame: bool,
    frame_policy: Option<std::sync::Arc<FramePolicy>>,
    history: NavigationHistory,
    history_generation: Option<u64>,
    loaded: bool,
    cookie_source: Option<String>,
    message_origin: Option<String>,
    fetched_final_url: Option<String>,
    site_output_bytes: BTreeMap<String, usize>,
    frame_endpoints: Vec<frame_message::Endpoint>,
    generation: u64,
    epoch: u64,
    references: BTreeMap<String, Target>,
    snapshot_cursor: Option<(String, SnapshotPage)>,
    console_history: std::collections::VecDeque<String>,
    console_history_bytes: usize,
    last_diagnostic: Option<Value>,
}
fn diagnostic_json(d: &rook_net::AccessDiagnostic) -> Value {
    json!({
        "status_class": d.status_class,
        "http_status": d.http_status,
        "recommended_action": d.recommended_action,
        "retry_after_seconds": d.retry_after_seconds,
        "challenge_provider": d.challenge_provider,
        "cache_hit": d.cache_hit,
        "via_proxy": d.via_proxy,
        "compat_profile": d.compat_profile,
        "detail": d.detail,
    })
}
impl Page {
    fn new(worker: Option<worker::Session>, scripting_enabled: bool) -> Self {
        Self {
            capture: None,
            viewport: rook_protocol::Viewport::default(),
            scripting_enabled,
            worker,
            frame: None,
            frame_depth: 0,
            frame_layout_revision: None,
            frame_load_pending: false,
            frame_load_announced: None,
            parser_frame_slots: 0,
            automatic_frames: None,
            unclaimed_frame: false,
            frame_policy: None,
            history: NavigationHistory::default(),
            history_generation: None,
            loaded: false,
            cookie_source: None,
            message_origin: None,
            fetched_final_url: None,
            site_output_bytes: BTreeMap::new(),
            frame_endpoints: Vec::new(),
            generation: 0,
            epoch: 0,
            references: BTreeMap::new(),
            snapshot_cursor: None,
            console_history: std::collections::VecDeque::new(),
            console_history_bytes: 0,
            last_diagnostic: None,
        }
    }
    fn start_worker(&mut self, service: &Arc<crate::resources::Service>) -> Result<(), String> {
        if self.worker.is_none() {
            self.worker = Some(worker::Session::start(service.clone())?);
        }
        Ok(())
    }
    fn worker(&self) -> Result<&worker::Session, String> {
        self.worker
            .as_ref()
            .ok_or_else(|| "navigate or load before page actions".into())
    }
    fn worker_mut(&mut self) -> Result<&mut worker::Session, String> {
        self.worker
            .as_mut()
            .ok_or_else(|| "navigate or load before page actions".into())
    }
    fn invalidate(&mut self) {
        self.references.clear();
        self.snapshot_cursor = None;
    }
    fn begin_navigation(&mut self) -> Result<(), String> {
        self.capture = None;
        self.loaded = false;
        self.frame_load_pending = false;
        self.cookie_source = None;
        self.message_origin = None;
        self.fetched_final_url = None;
        self.frame_endpoints.clear();
        self.frame_policy = None;
        self.console_history.clear();
        self.console_history_bytes = 0;
        if let Some(automatic) = &mut self.automatic_frames {
            *automatic = AutomaticFrames::default();
        }
        self.invalidate();
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("document generation exhausted")?;
        Ok(())
    }
    fn reset(&mut self) -> Result<(), String> {
        let save_scroll = self.loaded && self.history_generation == Some(self.generation);
        self.begin_navigation()?;
        if let Some(worker) = &mut self.worker {
            let retired = worker.call(WorkerCommand::Reset)?;
            if worker.execution_deadline_retired() {
                // The next explicit load may create a fresh sandboxed worker.
                // The broker watchdog has already revoked the old grants.
                drop(self.worker.take());
            } else if save_scroll {
                self.history.save_scroll(retired.saved_history_scroll);
            }
        }
        Ok(())
    }
    fn execute(&mut self, request: Request) -> Result<Response, String> {
        self.invalidate();
        self.call_page(request)
    }
    fn call_page(&mut self, request: Request) -> Result<Response, String> {
        self.call_worker(WorkerCommand::Execute(request))
    }
    fn call_worker(&mut self, command: WorkerCommand) -> Result<Response, String> {
        if !self.loaded {
            return Err("navigate or load before page actions".into());
        }
        match self.worker_mut()?.call(command) {
            Ok(response) => {
                if !response.ok && !response.realm_valid {
                    self.loaded = false;
                }
                Ok(response)
            }
            Err(error) => {
                self.loaded = false;
                Err(error)
            }
        }
    }
    fn wait(
        &mut self,
        spec: WaitSpec,
        timeout_ms: u64,
        wake: &crate::wait_wake::WaitWake,
        observed: u64,
    ) -> Result<Response, String> {
        if !self.loaded {
            return Err("navigate or load before page actions".into());
        }
        self.invalidate();
        let wait = WorkerCommand::Wait {
            selector: spec.selector,
            text: spec.text,
            text_gone: spec.text_gone,
            network_idle: spec.network_idle,
            await_promise: spec.await_promise,
            document_complete: false,
            timeout_ms,
            capture_snapshot: spec.capture_snapshot,
        };
        match self
            .worker_mut()?
            .call_with_wait_wake(wait, Some((wake, observed)))
        {
            Ok(response) => {
                if !response.ok && !response.realm_valid {
                    self.loaded = false;
                }
                Ok(response)
            }
            Err(error) => {
                self.loaded = false;
                Err(error)
            }
        }
    }
    fn resize(
        &mut self,
        viewport: rook_protocol::Viewport,
        capture_snapshot: Option<bool>,
    ) -> Result<Response, String> {
        let response = self.execute(Request {
            actions: vec![Action::SetViewport { viewport }],
            capture_snapshot,
            ..Default::default()
        })?;
        if response.ok {
            self.viewport = viewport;
        }
        Ok(response)
    }
    fn frame_embedding(&self, url: &str) -> Result<Option<std::sync::Arc<FrameEmbedding>>, String> {
        self.frame_policy
            .as_ref()
            .map(|policy| {
                FrameEmbedding::new(
                    url,
                    self.frame.as_ref().is_some_and(|frame| frame.sandboxed),
                    policy.clone(),
                    self.frame
                        .as_ref()
                        .and_then(|frame| frame.embedding.as_deref()),
                )
                .map(std::sync::Arc::new)
            })
            .transpose()
    }
    fn load(&mut self, request: Request) -> Result<Response, String> {
        self.load_checked(request, &mut || Ok(()))
    }
    fn load_checked(
        &mut self,
        mut request: Request,
        check_owner: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<Response, String> {
        self.capture = None;
        request.viewport = Some(self.viewport);
        request.scripting_enabled = Some(self.scripting_enabled);
        request.manage_frame_load = self.automatic_frames.is_some();
        request.frame_depth = self.frame_depth;
        let prefetch = match request.url.as_deref() {
            Some(url)
                if self.parser_frame_slots > 0
                    && self.frame_depth < rook_protocol::MAX_FRAME_DEPTH
                    && self.automatic_frames.is_some() =>
            {
                self.frame_embedding(url)?
                    .map(|embedding| (url.to_owned(), embedding))
            }
            _ => None,
        };
        request.frame_prefetch_limit = if prefetch.is_some() {
            self.parser_frame_slots
        } else {
            0
        };
        self.invalidate();
        self.loaded = false;
        self.cookie_source = request.storage_origin.clone();
        let worker = self
            .worker
            .as_mut()
            .ok_or("navigation worker was not started")?;
        let response = worker.call(WorkerCommand::Load {
            generation: 0,
            storage: Default::default(),
            inline_csp_sha256: std::mem::take(&mut request.inline_csp_sha256),
            style_access: None,
            user_agent_override: request.user_agent_override.take(),
            language_override: request.language_override.take(),
            request,
        })?;
        let response =
            if let (Some((url, embedding)), Some(state)) = (prefetch, &mut self.automatic_frames) {
                let result = worker.settle_with_prefetch(
                    response,
                    Some(ParserLoad {
                        prefetches: &mut state.prefetches,
                        url: &url,
                        embedding: &embedding,
                        scripts: self.scripting_enabled,
                        slots: self.parser_frame_slots,
                        child_depth: self.frame_depth + 1,
                        check_owner,
                    }),
                );
                if !result
                    .as_ref()
                    .is_ok_and(|response| response.ok && response.navigation.is_none())
                {
                    state.prefetches.cancel();
                }
                result?
            } else {
                worker.settle(response)?
            };
        self.loaded = response.ok;
        Ok(response)
    }
    fn load_fetched(
        &mut self,
        fetched: rook_net::Fetched,
        capture_snapshot: Option<bool>,
        history_scroll: Option<HistoryScroll>,
        check_owner: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<Response, String> {
        self.load_fetched_in_scope(
            fetched,
            capture_snapshot,
            history_scroll,
            self.frame.is_none(),
            check_owner,
        )
    }
    fn load_fetched_in_scope(
        &mut self,
        fetched: rook_net::Fetched,
        capture_snapshot: Option<bool>,
        history_scroll: Option<HistoryScroll>,
        allow_root_storage: bool,
        check_owner: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<Response, String> {
        self.frame_policy = Some(std::sync::Arc::new(fetched.frame_policy));
        self.last_diagnostic = Some(diagnostic_json(&fetched.diagnostic));
        self.message_origin = url::Url::parse(&fetched.url)
            .ok()
            .map(|url| url.origin().ascii_serialization())
            .filter(|origin| origin != "null");
        self.fetched_final_url = Some(fetched.url.clone());
        let mut response = self.load_checked(
            Request {
                html: Some(fetched.html),
                storage_origin: allow_root_storage.then(|| fetched.url.clone()),
                url: Some(fetched.url),
                scripts_allowed: Some(fetched.scripts_allowed),
                inline_csp_sha256: fetched.inline_csp_sha256,
                stylesheet_policy: fetched.stylesheet_policy,
                document_encoding: Some(fetched.encoding),
                decoding_errors: fetched.decode_errors,
                capture_snapshot,
                actions: history_scroll
                    .into_iter()
                    .map(|offset| Action::RestoreHistoryScroll { offset })
                    .collect(),
                ..Default::default()
            },
            check_owner,
        )?;
        response.http_status = Some(fetched.status);
        Ok(response)
    }
    fn load_frame_document(
        &mut self,
        document: FramePageLoad,
        capture_snapshot: bool,
        check_owner: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(Response, Entry), String> {
        let fetched = match document {
            FramePageLoad::Started(response, entry, viewport) => {
                let mut response = *response;
                let changed = viewport.filter(|size| *size != self.viewport);
                if !response.ok || response.navigation.is_some() {
                    if let Some(size) = changed {
                        self.viewport = size;
                    }
                    return Ok((response, entry));
                }
                let refreshed = if let Some(size) = changed {
                    Some(self.resize(size, Some(capture_snapshot))?)
                } else if capture_snapshot {
                    Some(self.call_page(Request {
                        capture_snapshot: Some(true),
                        ..Default::default()
                    })?)
                } else {
                    None
                };
                if let Some(mut refreshed) = refreshed {
                    refreshed.http_status = response.http_status;
                    refreshed.interrupted_by_navigation |= response.interrupted_by_navigation;
                    response.console.append(&mut refreshed.console);
                    if response
                        .console
                        .iter()
                        .map(|line| line.len() + 1)
                        .sum::<usize>()
                        > rook_protocol::MAX_OUTPUT_BYTES
                    {
                        return Err("iframe console output limit exceeded".into());
                    }
                    refreshed.console = response.console;
                    response = refreshed;
                }
                return Ok((response, entry));
            }
            FramePageLoad::Document(fetched) => fetched,
        };
        let capture = Some(capture_snapshot);
        if let Some(fetched) = fetched {
            let entry = Entry::fetched(&fetched.url, true);
            return Ok((
                self.load_fetched(*fetched, capture, None, check_owner)?,
                entry,
            ));
        }
        let frame = self.frame.as_ref().ok_or("missing iframe binding")?;
        let (html, url) = match &frame.descriptor.source {
            FrameSource::Inline(html) => (html.clone(), "about:srcdoc"),
            FrameSource::Blank => (String::new(), "about:blank"),
            FrameSource::Url(_) => return Err("missing fetched iframe document".into()),
        };
        let response = self.load(Request {
            html: Some(html),
            url: Some(url.into()),
            capture_snapshot: capture,
            ..Default::default()
        })?;
        Ok((response, Entry::Unavailable))
    }
    fn follow(
        &mut self,
        name: &str,
        response: Response,
        capture_snapshot: Option<bool>,
    ) -> Result<Value, String> {
        self.finish_navigation(name, response, capture_snapshot, None, None, &mut || Ok(()))
    }
    fn navigation_broker(&self) -> Result<rook_net::Broker, String> {
        let broker = self
            .worker()?
            .network_broker()?
            .with_document_scripting(self.scripting_enabled);
        if let Some(frame) = &self.frame {
            let embedding = frame
                .embedding
                .clone()
                .ok_or("network iframe requires a fetched parent document")?;
            return Ok(broker.for_frame(embedding));
        }
        Ok(broker)
    }
    fn navigate(
        &mut self,
        name: &str,
        url: &str,
        capture_snapshot: bool,
        traversal: Option<&Traversal>,
        service: &Arc<crate::resources::Service>,
        check_owner: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<Value, String> {
        check_owner()?;
        self.reset()?;
        self.start_worker(service)?;
        let started = std::time::Instant::now();
        let fetched = self
            .navigation_broker()
            .and_then(|network| network.fetch(url))
            .map_err(|e| {
                let policy = service.policy();
                let diag = rook_net::AccessDiagnostic::classify_error(
                    &e,
                    policy.proxy().is_some(),
                    policy.compat_profile_name(),
                );
                self.last_diagnostic = Some(diagnostic_json(&diag));
                if let Ok(w) = self.worker() {
                    w.record_navigation(
                        "GET",
                        url,
                        None,
                        0,
                        started.elapsed().as_millis() as u64,
                        Some(&e),
                    );
                }
                format!("navigation failed; realm reset: {e}")
            })?;
        check_owner()?;
        self.open_fetched(name, fetched, capture_snapshot, traversal, check_owner)
    }
    fn open_fetched(
        &mut self,
        name: &str,
        fetched: rook_net::Fetched,
        capture_snapshot: bool,
        traversal: Option<&Traversal>,
        check_owner: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<Value, String> {
        if let Ok(w) = self.worker() {
            w.record_navigation(
                "GET",
                &fetched.url,
                Some(fetched.status),
                fetched.html.len(),
                0,
                None,
            );
        }
        let entry = Entry::fetched(&fetched.url, true);
        let capture = Some(capture_snapshot);
        let scroll = traversal
            .filter(|target| target.url == fetched.url)
            .and_then(|target| target.scroll);
        let response = self.load_fetched(fetched, capture, scroll, check_owner)?;
        let mut result = self.finish_navigation(
            name,
            response,
            capture,
            Some(entry),
            traversal.map(|target| target.index),
            check_owner,
        )?;
        if let Some(diag) = &self.last_diagnostic {
            result["diagnostic"] = diag.clone();
        }
        Ok(result)
    }
    fn finish_navigation(
        &mut self,
        name: &str,
        mut response: Response,
        capture_snapshot: Option<bool>,
        mut entry: Option<Entry>,
        traversed_index: Option<usize>,
        check_owner: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<Value, String> {
        let mut navigations = Vec::new();
        let mut interrupted = response.interrupted_by_navigation;
        while response.ok
            && let Some(url) = response.navigation.take()
        {
            check_owner()?;
            let source_url = self.worker()?.document_url()?;
            let cookie_source = self.cookie_source.clone();
            let submission = response.form_submission.take();
            let frame_form_blocked = submission.is_some()
                && self.frame.as_ref().is_some_and(|frame| {
                    frame.sandboxed
                        || self
                            .frame_policy
                            .as_ref()
                            .is_some_and(|policy| !policy.allows_form_navigation())
                });
            self.reset()?;
            if frame_form_blocked {
                return Err("iframe form navigation blocked by sandbox or CSP".into());
            }
            if navigations.len() >= 4 {
                return Err("page navigation chain limit exceeded; realm reset".into());
            }
            let network = self.navigation_broker()?;
            navigations.push(url.clone());
            let fetched = if let Some(submission) = &submission {
                network.fetch_form_context(&url, submission, &source_url, cookie_source.as_deref())
            } else {
                network.fetch_navigation(&url, cookie_source.as_deref(), false)
            }
            .map_err(|e| format!("navigation to {url} failed; realm reset: {e}"))?;
            check_owner()?;
            entry = Some(Entry::fetched(
                &fetched.url,
                submission.is_none_or(|form| form.method == "GET"),
            ));
            response = self.load_fetched(fetched, capture_snapshot, None, check_owner)?;
            interrupted |= response.interrupted_by_navigation;
        }
        check_owner()?;
        response.interrupted_by_navigation = interrupted;
        let ok = response.ok;
        let result = self.publish(name, response, navigations)?;
        if ok && let Some(entry) = entry {
            self.history.commit(entry, traversed_index);
            self.history_generation = Some(self.generation);
        }
        Ok(result)
    }
    fn check_trusted_load(&self) -> Result<(), String> {
        if self.frame.is_some() {
            return Err("trusted HTML load cannot replace an attached iframe".into());
        }
        Ok(())
    }
    fn inspect_frame(
        &mut self,
        node: usize,
        revision: Option<u64>,
        layout_since: Option<u64>,
    ) -> Result<FrameDescriptor, String> {
        if !self.loaded {
            return Err("navigate or load before opening an iframe".into());
        }
        let response = self.worker_mut()?.call(WorkerCommand::Execute(Request {
            actions: vec![Action::InspectFrame {
                node,
                revision,
                layout_since,
            }],
            capture_snapshot: Some(false),
            ..Default::default()
        }))?;
        if response.navigation.is_some() || !response.realm_valid {
            return Err("iframe parent document is no longer available".into());
        }
        if !response.ok {
            return Err(response
                .error
                .unwrap_or_else(|| "could not inspect iframe".into()));
        }
        let descriptor: FrameDescriptor =
            serde_json::from_str(response.result.as_deref().unwrap_or_default())
                .map_err(|_| "invalid iframe descriptor from worker")?;
        if descriptor.parent_url != self.worker()?.document_url()? {
            return Err("iframe parent document differs from broker scope".into());
        }
        Ok(descriptor)
    }
    fn target(&self, reference: &str) -> Result<Target, String> {
        self.references
            .get(reference)
            .copied()
            .ok_or_else(|| "stale or foreign reference; use the latest response snapshot".into())
    }
    fn publish(
        &mut self,
        name: &str,
        mut response: Response,
        navigations: Vec<String>,
    ) -> Result<Value, String> {
        response.saved_history_scroll = None;
        response.frame_prefetches = None;
        for line in &response.console {
            let line_bytes = line.len().saturating_add(1);
            while self.console_history.len() >= 512
                || self.console_history_bytes.saturating_add(line_bytes) > 64 * 1024
            {
                let Some(old) = self.console_history.pop_front() else {
                    break;
                };
                self.console_history_bytes =
                    self.console_history_bytes.saturating_sub(old.len() + 1);
            }
            if line_bytes <= 64 * 1024 {
                self.console_history_bytes += line_bytes;
                self.console_history.push_back(line.clone());
            }
        }
        self.frame_load_pending = std::mem::take(&mut response.frame_load_pending);
        let frame_stamp = response.frame_stamp.take();
        if let Some(automatic) = &mut self.automatic_frames {
            automatic.observed = frame_stamp;
        }
        self.invalidate();
        self.epoch = self
            .epoch
            .checked_add(1)
            .ok_or("snapshot epoch exhausted")?;
        let revision = response.dom_revision;
        let next_offset = response
            .snapshot
            .as_mut()
            .and_then(|snapshot| snapshot.next_offset.take());
        let mut value = serde_json::to_value(&response).map_err(|e| e.to_string())?;
        if response.ok
            && let (Some(offset), Some(revision)) = (next_offset, revision)
        {
            let cursor = format!(
                "{name}:d{}:r{revision}:s{}:next",
                self.generation, self.epoch
            );
            value["snapshot"]["next_cursor"] = json!(&cursor);
            self.snapshot_cursor = Some((cursor, SnapshotPage { offset, revision }));
        }
        if response.ok
            && let (Some(revision), Some(nodes)) = (
                revision,
                value
                    .pointer_mut("/snapshot/nodes")
                    .and_then(Value::as_array_mut),
            )
        {
            for (node, raw) in nodes
                .iter_mut()
                .zip(&response.snapshot.as_ref().unwrap().nodes)
            {
                let id = node["id"].as_u64().ok_or("invalid snapshot node ID")? as usize;
                let reference = format!(
                    "{name}:d{}:r{revision}:s{}:n{id}",
                    self.generation, self.epoch
                );
                node["ref"] = json!(reference);
                self.references.insert(
                    reference,
                    Target {
                        node: id,
                        revision,
                        contact: raw.contact_field,
                    },
                );
            }
        }
        Ok(
            json!({"session":name,"document":self.generation,"snapshot_epoch":self.epoch,"page":value,"viewport":self.viewport,"navigations":navigations}),
        )
    }
    fn merge_frame_response(
        &mut self,
        name: &str,
        response: Response,
        public: &mut Value,
    ) -> Result<(), String> {
        let mut latest = self.publish(name, response, Vec::new())?;
        public["snapshot_epoch"] = latest["snapshot_epoch"].take();
        let page = public["page"]
            .as_object_mut()
            .ok_or("missing page response")?;
        let update = latest["page"]
            .as_object_mut()
            .ok_or("missing iframe lifecycle response")?;
        for key in [
            "snapshot",
            "dom_revision",
            "document_complete",
            "warnings",
            "realm_valid",
            "url",
        ] {
            if let Some(value) = update.remove(key) {
                page.insert(key.into(), value);
            } else {
                page.remove(key);
            }
        }
        if let Some(lines) = page.get_mut("console").and_then(Value::as_array_mut)
            && let Some(extra) = update.get_mut("console").and_then(Value::as_array_mut)
        {
            lines.append(extra);
            if lines
                .iter()
                .filter_map(Value::as_str)
                .map(|line| line.len() + 1)
                .sum::<usize>()
                > rook_protocol::MAX_OUTPUT_BYTES
            {
                return Err("iframe lifecycle console output limit exceeded".into());
            }
        }
        Ok(())
    }
}

pub(crate) struct Agent {
    service: std::sync::Arc<crate::resources::Service>,
    sessions: BTreeMap<String, Page>,
    next_id: u64,
    run_id: String,
    frame_message_cursor: u64,
    profile: Option<crate::profiles::ProfileStore>,
}
impl Agent {
    #[cfg(test)]
    pub(crate) fn new(policy: rook_net::Policy) -> Result<Self, String> {
        Self::with_profile(policy, None)
    }
    pub(crate) fn with_profile(
        policy: rook_net::Policy,
        profile: Option<crate::profiles::ProfileStore>,
    ) -> Result<Self, String> {
        let mut random = [0u8; 16];
        #[cfg(not(target_os = "windows"))]
        std::fs::File::open("/dev/urandom")
            .and_then(|mut file| file.read_exact(&mut random))
            .map_err(|e| format!("cannot initialize session identifiers: {e}"))?;
        #[cfg(target_os = "windows")]
        rook_launch::fill_random(&mut random)
            .map_err(|e| format!("cannot initialize session identifiers: {e}"))?;
        let run_id: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let broker = rook_net::Broker::new(policy)?;
        let service = crate::resources::Service::new(broker);
        Ok(Self {
            service,
            sessions: BTreeMap::new(),
            next_id: 0,
            run_id,
            frame_message_cursor: 0,
            profile,
        })
    }
    fn root_session_name(&self, session: &str) -> String {
        let mut current = session;
        for _ in 0..=rook_protocol::MAX_FRAME_DEPTH as usize {
            let Some(owner) = self
                .sessions
                .get(current)
                .and_then(|page| page.frame.as_ref())
                .map(|frame| frame.owner.as_str())
            else {
                break;
            };
            if owner == current || !self.sessions.contains_key(owner) {
                break;
            }
            current = owner;
        }
        current.to_string()
    }
    fn resolve_content_provenance(
        &self,
        session: &str,
        value: &Value,
    ) -> (String, bool, String, Option<String>) {
        let page = self.sessions.get(session);
        let final_url = page.and_then(|p| p.fetched_final_url.clone()).or_else(|| {
            value
                .pointer("/page/url")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
        let (origin, origin_verified) =
            if let Some(origin) = page.and_then(|p| p.message_origin.as_deref()) {
                (origin.to_string(), true)
            } else if let Some(origin) = final_url
                .as_deref()
                .and_then(|raw| url::Url::parse(raw).ok())
                .map(|url| url.origin().ascii_serialization())
                .filter(|origin| origin != "null")
            {
                (origin, false)
            } else {
                ("opaque".to_string(), false)
            };
        let site_key = final_url
            .as_deref()
            .and_then(|raw| url::Url::parse(raw).ok())
            .and_then(|url| rook_net::registrable_site(&url))
            .or_else(|| {
                url::Url::parse(&origin)
                    .ok()
                    .and_then(|url| rook_net::registrable_site(&url))
            })
            .unwrap_or_else(|| "opaque".to_string());
        (origin, origin_verified, site_key, final_url)
    }
    fn snapshot_payload_json(value: &Value) -> Option<String> {
        value
            .pointer("/page/snapshot")
            .filter(|snapshot| !snapshot.is_null())
            .and_then(|snapshot| serde_json::to_string(snapshot).ok())
    }
    fn normalize_whitespace(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let mut pending_space = false;
        for ch in input.chars() {
            if ch.is_whitespace() {
                pending_space = !out.is_empty();
            } else {
                if pending_space {
                    out.push(' ');
                    pending_space = false;
                }
                out.push(ch);
            }
        }
        out
    }
    fn collect_normalized_json_text(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(s) => {
                let norm = Self::normalize_whitespace(s);
                if !norm.is_empty() {
                    out.push(norm);
                }
            }
            Value::Array(items) => {
                for item in items {
                    Self::collect_normalized_json_text(item, out);
                }
            }
            Value::Object(map) => {
                for (k, v) in map {
                    if matches!(k.as_str(), "ref" | "id") {
                        continue;
                    }
                    Self::collect_normalized_json_text(v, out);
                }
            }
            _ => {}
        }
    }
    fn normalized_json_text(value: &Value) -> String {
        let mut parts = Vec::new();
        Self::collect_normalized_json_text(value, &mut parts);
        parts.join(" ")
    }
    fn account_untrusted_output(
        &mut self,
        session: &str,
        value: &mut Value,
        budget_bytes: usize,
        content_for_hash: &[u8],
        normalized_text_for_hash: &str,
    ) -> Result<(), String> {
        let (origin, origin_verified, site_key, final_url) =
            self.resolve_content_provenance(session, value);
        let root_session = self.root_session_name(session);
        let page = self
            .sessions
            .get_mut(&root_session)
            .ok_or("unknown session")?;
        let current = page.site_output_bytes.get(&site_key).copied().unwrap_or(0);
        let next = current.saturating_add(budget_bytes);
        if next > rook_protocol::MAX_ORIGIN_OUTPUT_BYTES {
            return Err(format!(
                "per-site extracted output budget exceeded for {site_key} in session {root_session} (limit {} bytes)",
                rook_protocol::MAX_ORIGIN_OUTPUT_BYTES
            ));
        }
        page.site_output_bytes.insert(site_key.clone(), next);
        let content_sha256 = rook_net::sha256_hex(content_for_hash);
        let normalized_content = Self::normalize_whitespace(normalized_text_for_hash);
        let normalized_content_sha256 = rook_net::sha256_hex(normalized_content.as_bytes());
        value["content_provenance"] = json!({
            "trust_boundary": "untrusted_web_page",
            "untrusted_content": true,
            "origin": origin,
            "origin_verified": origin_verified,
            "site": site_key,
            "final_url": final_url,
            "content_sha256": content_sha256,
            "normalized_content_sha256": normalized_content_sha256,
            "budget_scope": "session",
            "site_bytes_used": next,
            "site_bytes_limit": rook_protocol::MAX_ORIGIN_OUTPUT_BYTES,
            "origin_bytes_used": next,
            "origin_bytes_limit": rook_protocol::MAX_ORIGIN_OUTPUT_BYTES,
        });
        Ok(())
    }
    pub(crate) fn save_profile_all(&self) {
        let Some(profile) = &self.profile else {
            return;
        };
        for page in self.sessions.values() {
            if page.frame.is_none()
                && let Ok(worker) = page.worker()
            {
                let _ = worker.save_profile(profile);
                break;
            }
        }
    }
    pub(crate) fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.dispatch(Call {
            id: 0,
            method: method.into(),
            params,
        })
    }
    pub(crate) fn contact(
        &self,
        name: &str,
        reference: &str,
    ) -> Option<(&str, rook_dom::ContactField)> {
        let page = self.sessions.get(name)?;
        // Only the broker sets a top-level network origin. A synthetic load
        // may carry arbitrary URL metadata, and cannot establish this binding.
        let origin = page.message_origin.as_deref()?;
        if page.frame.is_some()
            || !page.loaded
            || !(origin.starts_with("https://") || origin.starts_with("http://127.0.0.1:"))
        {
            return None;
        }
        Some((origin, page.target(reference).ok()?.contact?))
    }

    pub(crate) fn fill_contact(
        &mut self,
        name: &str,
        reference: &str,
        origin: &str,
        field: rook_dom::ContactField,
        value: String,
    ) -> Result<bool, String> {
        if self.contact(name, reference) != Some((origin, field)) {
            return Ok(false);
        }
        let page = self.session(name)?;
        let target = page.target(reference)?;
        let response = page.execute(Request {
            actions: vec![Action::FillContactNode {
                node: target.node,
                revision: target.revision,
                field,
                value,
            }],
            capture_snapshot: Some(false),
            ..Default::default()
        })?;
        let result = self.follow(name, response)?;
        Ok(result["page"]["ok"] == true)
    }

    fn session(&mut self, name: &str) -> Result<&mut Page, String> {
        self.session_with_layout(name, true)
    }
    fn session_with_layout(&mut self, name: &str, sync_layout: bool) -> Result<&mut Page, String> {
        let page = self.sessions.get(name).ok_or("unknown session")?;
        if let Some(binding) = page.frame.clone() {
            let known = page.frame_layout_revision.filter(|_| sync_layout);
            let descriptor = if sync_layout
                && self
                    .sessions
                    .get(&binding.owner)
                    .is_some_and(|owner| owner.frame.is_some())
            {
                self.session_with_layout(&binding.owner, true)?;
                self.inspect_direct_binding(&binding, known)
            } else {
                self.inspect_attached(&binding, known)
            };
            let Some(descriptor) = descriptor else {
                self.remove_session_tree(name);
                return Err(
                    "stale iframe session; reopen it from a current parent reference".into(),
                );
            };
            if known.is_some_and(|previous| previous != descriptor.layout_revision) {
                self.apply_frame_layout(name, descriptor.layout_revision, descriptor.viewport)?;
            }
        }
        self.sessions
            .get_mut(name)
            .ok_or_else(|| "unknown session".into())
    }
    fn frame_is_current(&mut self, binding: &FrameBinding) -> bool {
        self.validate_frame_chain(binding, &mut Vec::new())
    }
    fn validate_frame_chain(&mut self, binding: &FrameBinding, checked: &mut Vec<u64>) -> bool {
        if checked.contains(&binding.sequence) {
            return true;
        }
        let Some(parent) = self.sessions.get(&binding.owner) else {
            return false;
        };
        if let Some(ancestor) = parent.frame.clone()
            && !self.validate_frame_chain(&ancestor, checked)
        {
            return false;
        }
        let Some(parent) = self.sessions.get_mut(&binding.owner) else {
            return false;
        };
        if parent.generation != binding.generation {
            return false;
        }
        let parent_url = &binding.descriptor.parent_url;
        let command = WorkerCommand::CheckFrameBinding {
            parent_url: parent_url.clone(),
            binding: FrameLoadEvent {
                node: binding.node,
                signature: binding.descriptor.signature,
            },
        };
        if !parent
            .call_worker(command)
            .is_ok_and(|response| response.ok && response.condition_met == Some(true))
            || !parent
                .worker()
                .and_then(worker::Session::document_url)
                .is_ok_and(|url| url == *parent_url)
        {
            return false;
        }
        checked.push(binding.sequence);
        true
    }
    fn inspect_attached(
        &mut self,
        binding: &FrameBinding,
        layout_since: Option<u64>,
    ) -> Option<FrameDescriptor> {
        if let Some(ancestor) = self.sessions.get(&binding.owner)?.frame.clone()
            && !self.frame_is_current(&ancestor)
        {
            return None;
        }
        self.inspect_direct_binding(binding, layout_since)
    }
    fn inspect_direct_binding(
        &mut self,
        binding: &FrameBinding,
        layout_since: Option<u64>,
    ) -> Option<FrameDescriptor> {
        let parent = self.sessions.get_mut(&binding.owner)?;
        if parent.generation != binding.generation || !parent.loaded {
            return None;
        }
        let descriptor = parent
            .inspect_frame(binding.node, None, layout_since)
            .ok()?;
        binding.matches(&descriptor).then_some(descriptor)
    }
    fn remove_session_tree(&mut self, name: &str) {
        let removed = self.sessions.remove(name);
        drop(self.retire_detached_frames(removed.into_iter().collect()));
    }
    fn retire_detached_frames(&mut self, mut retired: Vec<Page>) -> Vec<Page> {
        loop {
            let stale = self.sessions.iter().find_map(|(name, page)| {
                let binding = page.frame.as_ref()?;
                (!self
                    .sessions
                    .get(&binding.owner)
                    .is_some_and(|owner| owner.loaded && owner.generation == binding.generation))
                .then(|| name.clone())
            });
            let Some(page) = stale.and_then(|name| self.sessions.remove(&name)) else {
                break;
            };
            retired.push(page);
        }
        for page in &mut retired {
            if let Some(worker) = &mut page.worker {
                worker.begin_retirement();
            }
        }
        retired
    }
    fn claim_frame_chain(&mut self, name: &str) {
        let mut owner = Some(name.to_owned());
        while let Some(name) = owner.take() {
            if let Some(page) = self.sessions.get_mut(&name)
                && page.unclaimed_frame
            {
                page.unclaimed_frame = false;
                owner = page.frame.as_ref().map(|frame| frame.owner.clone());
            }
        }
    }
    fn apply_frame_layout(
        &mut self,
        name: &str,
        revision: u64,
        viewport: Option<rook_protocol::Viewport>,
    ) -> Result<(), String> {
        let page = self.sessions.get_mut(name).ok_or("unknown session")?;
        if page.frame_layout_revision.is_none() {
            return Ok(());
        }
        let mut navigation = None;
        if let Some(viewport) = viewport.filter(|size| *size != page.viewport) {
            if page.loaded {
                let response = page.resize(viewport, Some(false))?;
                if !response.ok {
                    return Err(response
                        .error
                        .unwrap_or_else(|| "iframe resize failed".into()));
                }
                if response.navigation.is_some() {
                    navigation = Some(response);
                } else if let Some(state) = &mut page.automatic_frames {
                    state.observed = response.frame_stamp;
                }
            } else {
                page.viewport = viewport;
            }
        }
        page.frame_layout_revision = Some(revision);
        if let Some(response) = navigation {
            let result = self.follow_with_snapshot(name, response, Some(false))?;
            if result["page"]["ok"] != true {
                return Err(result["page"]["error"]
                    .as_str()
                    .unwrap_or("iframe resize navigation failed")
                    .into());
            }
        }
        Ok(())
    }
    fn require_session_capacity(&mut self) -> Result<(), String> {
        if self.sessions.len() < MAX_SESSIONS {
            return Ok(());
        }
        let bindings = self
            .sessions
            .iter()
            .filter_map(|(name, page)| Some((name.clone(), page.frame.clone()?)))
            .collect::<Vec<_>>();
        for (name, binding) in bindings {
            if !self.frame_is_current(&binding) {
                self.remove_session_tree(&name);
            }
        }
        if self.sessions.len() >= MAX_SESSIONS {
            let victim = self
                .sessions
                .iter()
                .filter(|(_, page)| page.unclaimed_frame)
                .filter_map(|(name, page)| Some((page.frame.as_ref()?.sequence, name.clone())))
                .max();
            if let Some((_, name)) = victim {
                self.remove_session_tree(&name);
            } else {
                return Err("session limit exceeded (4)".into());
            }
        }
        Ok(())
    }
    fn allocate_session(&mut self) -> Result<String, String> {
        self.require_session_capacity()?;
        self.next_session_name()
    }
    fn next_session_name(&mut self) -> Result<String, String> {
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or("session identifier exhausted")?;
        Ok(format!("{}-s{}", self.run_id, self.next_id))
    }
    fn open_frame(&mut self, p: OpenFrame) -> Result<Value, String> {
        let parent = self.session(&p.session)?;
        let target = parent.target(&p.reference)?;
        let descriptor = parent.inspect_frame(target.node, Some(target.revision), None)?;
        if parent.automatic_frames.is_some() {
            let generation = parent.generation;
            let existing = self.sessions.iter().find_map(|(name, page)| {
                let frame = page.frame.as_ref()?;
                (page.loaded
                    && frame.owner == p.session
                    && frame.generation == generation
                    && frame.node == target.node
                    && frame.matches(&descriptor))
                .then(|| name.clone())
            });
            if let Some(name) = existing {
                let response = self.session(&name)?.execute(Request {
                    capture_snapshot: Some(p.capture_snapshot),
                    ..Default::default()
                })?;
                let mut result =
                    self.follow_with_snapshot(&name, response, Some(p.capture_snapshot))?;
                result["parent_session"] = json!(p.session);
                return Ok(result);
            }
        }
        if descriptor.viewport.is_none() {
            return Err("iframe must have a nonzero viewport within 16384 CSS pixels".into());
        }
        self.claim_frame_chain(&p.session);
        self.require_session_capacity()?;
        let start = self.frame_start(&p.session, target.node, descriptor, false)?;
        let prefetched = self.take_frame_prefetch(&start);
        let prepared = start
            .binding
            .prepare(self.service.clone(), start.scripts, prefetched)?;
        let (mut page, document) = self.create_frame_page(&start, prepared)?;
        let initial = self.load_attaching_frame(&start, &mut page, document, p.capture_snapshot)?;
        self.finish_frame(start, page, initial, p.capture_snapshot)
    }
    fn frame_start(
        &mut self,
        owner: &str,
        node: usize,
        descriptor: FrameDescriptor,
        automatic: bool,
    ) -> Result<FrameStart, String> {
        let parent = self.sessions.get(owner).ok_or("unknown parent session")?;
        let owner_sandboxed = parent.frame.as_ref().is_some_and(|frame| frame.sandboxed);
        let sandboxed = owner_sandboxed || descriptor.sandboxed;
        let scripts = parent.scripting_enabled && !sandboxed;
        let embedding = parent.frame_embedding(&descriptor.parent_url)?;
        let generation = parent.generation;
        let discover_children = parent.automatic_frames.is_some();
        let name = self.next_session_name()?;
        let binding = FrameBinding {
            owner: owner.into(),
            generation,
            node,
            descriptor: std::sync::Arc::new(descriptor),
            embedding,
            sandboxed,
            sequence: self.next_id,
        };
        Ok(FrameStart {
            name,
            binding,
            scripts,
            automatic,
            discover_children,
        })
    }
    fn create_frame_page(
        &mut self,
        start: &FrameStart,
        prepared: PreparedFrame,
    ) -> Result<(Page, FramePageLoad), String> {
        let binding = &start.binding;
        let layout_revision = binding.descriptor.layout_revision;
        let viewport = binding
            .descriptor
            .viewport
            .unwrap_or(rook_protocol::Viewport {
                width: 1,
                height: 1,
            });
        let Some(current_layout) = self.inspect_attached(binding, Some(layout_revision)) else {
            return Err("iframe changed while opening".into());
        };
        let (mut page, document) = match prepared {
            PreparedFrame::Document(worker, fetched) => {
                let mut page = Page::new(Some(worker), start.scripts);
                page.viewport = current_layout.viewport.unwrap_or(viewport);
                page.begin_navigation()?;
                if fetched.is_none() {
                    page.message_origin = self
                        .sessions
                        .get(&binding.owner)
                        .and_then(Page::frame_message_origin)
                        .map(str::to_owned);
                }
                (page, FramePageLoad::Document(fetched))
            }
            PreparedFrame::Started(early) => {
                let EarlyFramePage {
                    page,
                    response,
                    entry,
                } = *early;
                let viewport = if current_layout.layout_revision == layout_revision {
                    binding.descriptor.viewport
                } else {
                    current_layout.viewport
                };
                (page, FramePageLoad::Started(response, entry, viewport))
            }
        };
        page.frame = Some(binding.clone());
        page.frame_depth = self
            .sessions
            .get(&binding.owner)
            .ok_or("missing iframe owner")?
            .frame_depth
            + 1;
        page.frame_layout_revision = Some(current_layout.layout_revision);
        page.unclaimed_frame = start.automatic;
        page.automatic_frames = start.discover_children.then(AutomaticFrames::default);
        Ok((page, document))
    }
    fn load_attaching_frame(
        &mut self,
        start: &FrameStart,
        page: &mut Page,
        document: FramePageLoad,
        capture_snapshot: bool,
    ) -> Result<(Response, Entry), String> {
        page.parser_frame_slots = MAX_SESSIONS.saturating_sub(self.sessions.len() + 1);
        page.load_frame_document(document, capture_snapshot, &mut || {
            self.frame_is_current(&start.binding)
                .then_some(())
                .ok_or_else(|| "iframe owner changed while its document was loading".into())
        })
    }
    fn load_sibling_frames(
        &mut self,
        starts: Vec<(FrameStart, Option<PrefetchedFrame>)>,
    ) -> Vec<(FrameStart, LoadedFrame)> {
        use std::sync::mpsc;

        std::thread::scope(|scope| {
            let (prepared, arrivals) = mpsc::sync_channel(starts.len());
            let jobs = starts
                .into_iter()
                .enumerate()
                .map(|(index, (start, prefetched))| {
                    let binding = start.binding.clone();
                    let scripts = start.scripts;
                    let service = self.service.clone();
                    let prepared = prepared.clone();
                    let job = std::thread::Builder::new()
                        .name("rook-iframe-load".into())
                        .spawn_scoped(scope, move || {
                            let worker = binding.prepare(service, scripts, prefetched)?;
                            let (admit, authorized) = mpsc::sync_channel(1);
                            prepared
                                .send((index, worker, admit))
                                .map_err(|_| "iframe batch controller closed")?;
                            drop(prepared);
                            let (mut page, document): (Page, FramePageLoad) =
                                authorized
                                    .recv()
                                    .map_err(|_| "iframe admission canceled")??;
                            let initial =
                                page.load_frame_document(document, false, &mut || Ok(()))?;
                            Ok((page, initial))
                        })
                        .map_err(|error| format!("could not start iframe loader: {error}"));
                    (start, job)
                })
                .collect::<Vec<_>>();
            drop(prepared);

            // Validate each completed download on the controller. Loader
            // threads receive document authority only after this check.
            for (index, worker, admit) in arrivals {
                let _ = admit.send(self.create_frame_page(&jobs[index].0, worker));
            }
            // Publish in discovery order after all sibling loads settle.
            jobs.into_iter()
                .map(|(start, job)| {
                    let result = job.and_then(|job| {
                        job.join()
                            .unwrap_or_else(|_| Err("iframe loader thread failed".into()))
                    });
                    (start, result)
                })
                .collect()
        })
    }
    fn take_frame_prefetch(&mut self, frame: &FrameStart) -> Option<PrefetchedFrame> {
        let binding = &frame.binding;
        self.sessions
            .get_mut(&binding.owner)?
            .automatic_frames
            .as_mut()?
            .prefetches
            .take(binding.node, &binding.descriptor)
    }
    fn finish_frame(
        &mut self,
        start: FrameStart,
        mut page: Page,
        (response, entry): (Response, Entry),
        capture_snapshot: bool,
    ) -> Result<Value, String> {
        let FrameStart {
            name,
            binding,
            automatic,
            ..
        } = start;
        let mut check_owner = || {
            if self.frame_is_current(&binding) {
                Ok(())
            } else {
                Err("iframe changed while loading".into())
            }
        };
        let mut result = page.finish_navigation(
            &name,
            response,
            Some(capture_snapshot),
            Some(entry),
            None,
            &mut check_owner,
        )?;
        if result["page"]["ok"] != true {
            return Err(result["page"]["error"]
                .as_str()
                .unwrap_or("iframe load failed")
                .into());
        }
        result["parent_session"] = json!(binding.owner);
        self.sessions.insert(name, page);
        if !automatic {
            self.claim_frame_chain(&binding.owner);
        }
        Ok(result)
    }
    fn follow(&mut self, name: &str, response: Response) -> Result<Value, String> {
        self.follow_with_snapshot(name, response, None)
    }
    fn discover_automatic_frames(&mut self, name: &str, force: bool) -> Option<FrameDiscovery> {
        let capacity = self.sessions.len() < MAX_SESSIONS;
        let page = self.sessions.get(name)?;
        let state = page.automatic_frames.as_ref()?;
        if !page.loaded || (!force && state.observed.is_none()) {
            return None;
        }
        let reconsider = state.deferred && capacity;
        let same_url = state.scanned_url == page.worker().ok()?.document_url().ok()?;
        if !force && !reconsider && same_url && state.observed == state.scanned {
            return None;
        }
        let since = state.scanned.filter(|_| !reconsider && same_url);
        if let Some(binding) = page.frame.clone()
            && !self.frame_is_current(&binding)
        {
            self.remove_session_tree(name);
            return None;
        }
        let page = self.sessions.get_mut(name)?;
        let response = page
            .call_page(Request {
                actions: vec![Action::DiscoverFrames { since }],
                capture_snapshot: Some(false),
                ..Default::default()
            })
            .ok()?;
        // Leave a parent navigation queued for the ordinary page command.
        if !response.ok || response.navigation.is_some() {
            return None;
        }
        let discovery = serde_json::from_str::<Option<FrameDiscovery>>(response.result.as_deref()?)
            .ok()
            .flatten()?;
        (discovery.parent_url == page.worker().ok()?.document_url().ok()?).then_some(discovery)
    }
    fn refresh_automatic_frames(&mut self, owner: &str, force: bool) -> FrameRound {
        let Some(discovery) = self.discover_automatic_frames(owner, force) else {
            self.retire_unclaimed_frame_workers(owner);
            return FrameRound::default();
        };
        let mut round = FrameRound {
            parent_url: discovery.parent_url.clone(),
            ..Default::default()
        };
        let waiting = self
            .sessions
            .get(owner)
            .is_some_and(|page| page.frame_load_pending);
        let children = self
            .sessions
            .iter()
            .filter_map(|(name, page)| {
                let binding = page.frame.as_ref()?;
                (binding.owner == owner).then(|| (name.clone(), binding.clone()))
            })
            .collect::<Vec<_>>();
        let mut attached = std::collections::BTreeSet::new();
        for (name, binding) in children {
            let matches = discovery.parent_url == binding.descriptor.parent_url
                && discovery.candidates.iter().any(|candidate| {
                    candidate.node == binding.node
                        && candidate.signature == binding.descriptor.signature
                });
            if matches || self.frame_is_current(&binding) {
                attached.insert(binding.node);
            } else {
                self.remove_session_tree(&name);
            }
        }
        let capacity = MAX_SESSIONS.saturating_sub(self.sessions.len());
        let Some(state) = self
            .sessions
            .get_mut(owner)
            .and_then(|page| page.automatic_frames.as_mut())
        else {
            return round;
        };
        state.scanned = Some(discovery.stamp);
        state.scanned_url.clone_from(&discovery.parent_url);
        state.prefetches.retain_current(&discovery);
        state.observed = Some(discovery.stamp);
        state.deferred = false;
        state.attempted.retain(|node, _| {
            discovery
                .candidates
                .iter()
                .any(|candidate| candidate.node == *node)
        });
        let mut scheduled = Vec::new();
        for candidate in discovery.candidates {
            if !candidate.eligible
                || attached.contains(&candidate.node)
                || state.attempted.get(&candidate.node) == Some(&candidate.signature)
            {
                continue;
            }
            if state.attempts >= MAX_AUTOMATIC_ATTEMPTS {
                break;
            }
            if waiting && candidate.lazy {
                state.after_window = true;
                continue;
            }
            if scheduled.len() >= capacity {
                state.deferred = true;
                continue;
            }
            state.attempted.insert(candidate.node, candidate.signature);
            state.attempts += 1;
            scheduled.push(candidate);
        }
        let mut starts = Vec::new();
        for candidate in scheduled {
            let Some(parent) = self.sessions.get_mut(owner) else {
                break;
            };
            let Ok(descriptor) = parent.inspect_frame(candidate.node, None, Some(u64::MAX)) else {
                continue;
            };
            if descriptor.signature == candidate.signature
                && let Ok(start) = self.frame_start(owner, candidate.node, descriptor, true)
            {
                let prefetched = self.take_frame_prefetch(&start);
                starts.push((start, prefetched));
            }
        }
        self.retire_unclaimed_frame_workers(owner);
        let loaded = match starts.len() {
            0 => Vec::new(),
            1 => {
                // A single child can borrow remaining capacity for
                // descendants while its parser is blocked.
                let (start, prefetched) = starts.pop().expect("one scheduled iframe");
                let loaded = start
                    .binding
                    .prepare(self.service.clone(), start.scripts, prefetched)
                    .and_then(|prepared| {
                        let (mut page, document) = self.create_frame_page(&start, prepared)?;
                        let initial =
                            self.load_attaching_frame(&start, &mut page, document, false)?;
                        Ok((page, initial))
                    });
                vec![(start, loaded)]
            }
            _ => self.load_sibling_frames(starts),
        };
        round.loads = loaded
            .into_iter()
            .map(|(start, result)| {
                let node = start.binding.node;
                let signature = start.binding.descriptor.signature;
                match result
                    .and_then(|(page, initial)| self.finish_frame(start, page, initial, false))
                {
                    Ok(value) => json!({"node":node, "session":value["session"]}),
                    Err(error) => {
                        round.failed.push(FrameLoadEvent { node, signature });
                        json!({"node":node, "error":error.chars().take(240).collect::<String>()})
                    }
                }
            })
            .collect();
        // Publish this level before allowing descendants to use the remaining slots.
        for load in &mut round.loads {
            let Some(name) = load["session"].as_str() else {
                continue;
            };
            match self.settle_frame_lifecycle(name, false, None) {
                Ok(nested) if !nested.is_empty() => load["iframe_loads"] = json!(nested),
                Ok(_) => {}
                Err(error) => {
                    if let Some(binding) =
                        self.sessions.get(name).and_then(|page| page.frame.as_ref())
                    {
                        round.failed.push(FrameLoadEvent {
                            node: binding.node,
                            signature: binding.descriptor.signature,
                        });
                    }
                    self.remove_session_tree(name);
                    *load = json!({"node":load["node"],"error":error.chars().take(240).collect::<String>()});
                }
            }
        }
        round
    }
    fn retire_unclaimed_frame_workers(&mut self, owner: &str) {
        if let Some(state) = self
            .sessions
            .get_mut(owner)
            .and_then(|page| page.automatic_frames.as_mut())
        {
            state.prefetches.retire_unclaimed_workers();
        }
    }
    fn settle_frame_lifecycle(
        &mut self,
        name: &str,
        mut force: bool,
        mut public: Option<&mut Value>,
    ) -> Result<Vec<Value>, String> {
        let mut loads = Vec::new();
        for _ in 0..MAX_FRAME_LIFECYCLE_ROUNDS {
            let mut round = self.refresh_automatic_frames(name, force);
            loads.append(&mut round.loads);
            force = false;
            let Some(page) = self
                .sessions
                .get(name)
                .filter(|page| page.loaded && page.automatic_frames.is_some())
            else {
                return Ok(loads);
            };
            if !page.frame_load_pending
                && page
                    .automatic_frames
                    .as_ref()
                    .is_none_or(|state| state.observed.is_none())
            {
                return Ok(loads);
            }
            let parent_url = page.worker()?.document_url()?;
            let generation = page.generation;
            let pending = page.frame_load_pending;
            let scanned = page.automatic_frames.as_ref().and_then(|state| {
                (state.scanned_url == parent_url)
                    .then_some(state.scanned)
                    .flatten()
            });
            let mut events = if parent_url == round.parent_url {
                round.failed
            } else {
                Vec::new()
            };
            for child in self.sessions.values_mut() {
                let Some(frame) = &child.frame else { continue };
                if frame.owner == name
                    && frame.generation == generation
                    && frame.descriptor.parent_url == parent_url
                    && child.loaded
                    && !child.frame_load_pending
                    && child.frame_load_announced != Some(child.generation)
                {
                    child.frame_load_announced = Some(child.generation);
                    events.push(FrameLoadEvent {
                        node: frame.node,
                        signature: frame.descriptor.signature,
                    });
                }
            }
            let release = events.is_empty();
            if release && !pending {
                self.prune_frame_loads(&mut loads);
                return Ok(loads);
            }
            if let Some(binding) = self.sessions.get(name).and_then(|page| page.frame.clone())
                && !self.frame_is_current(&binding)
            {
                self.remove_session_tree(name);
                return Err("iframe changed before its load lifecycle completed".into());
            }
            let action = if release {
                Action::ReleaseFrameLoad {
                    parent_url,
                    if_unchanged: scanned,
                }
            } else {
                events.sort_by_key(|event| event.node);
                Action::FrameLoadEvents {
                    parent_url,
                    events,
                    finish_if_unchanged: scanned.filter(|_| pending),
                }
            };
            let capture = public
                .as_ref()
                .is_some_and(|value| value.pointer("/page/snapshot").is_some());
            let page = self
                .sessions
                .get_mut(name)
                .ok_or("iframe owner was retired")?;
            let response = page
                .call_page(Request {
                    actions: vec![action],
                    capture_snapshot: Some(capture),
                    ..Default::default()
                })
                .and_then(|response| {
                    if pending && !response.frame_load_pending {
                        page.worker_mut()?.settle(response)
                    } else {
                        Ok(response)
                    }
                });
            let response = match response {
                Ok(response) => response,
                Err(error) => {
                    page.loaded = false;
                    drop(self.retire_detached_frames(Vec::new()));
                    return Err(error);
                }
            };
            if !response.ok {
                page.loaded &= response.realm_valid;
                drop(self.retire_detached_frames(Vec::new()));
                return Err(response
                    .error
                    .unwrap_or_else(|| "iframe lifecycle failed".into()));
            }
            if response.navigation.is_some() {
                let mut next = self.follow_with_snapshot(name, response, Some(capture))?;
                drop(self.retire_detached_frames(Vec::new()));
                loads.clear();
                if let Some(value) = public.as_deref_mut() {
                    if let Some(parent) = value.get("parent_session") {
                        next["parent_session"] = parent.clone();
                    }
                    let mut transitions =
                        value["navigations"].as_array().cloned().unwrap_or_default();
                    if let Some(new) = next["navigations"].as_array_mut() {
                        transitions.append(new);
                    }
                    next["navigations"] = json!(transitions);
                    *value = next;
                }
                continue;
            }
            if pending
                && !response.frame_load_pending
                && let Some(state) = &mut page.automatic_frames
                && state.after_window
            {
                state.scanned = None;
                state.after_window = false;
            }
            if let Some(value) = public.as_deref_mut() {
                page.merge_frame_response(name, response, value)?;
            } else {
                page.frame_load_pending = response.frame_load_pending;
                if let Some(state) = &mut page.automatic_frames {
                    if state.observed != response.frame_stamp {
                        page.references.clear();
                        page.snapshot_cursor = None;
                    }
                    state.observed = response.frame_stamp;
                }
            }
        }
        self.remove_session_tree(name);
        Err("iframe lifecycle round limit exceeded; session retired".into())
    }
    fn prune_frame_loads(&self, loads: &mut Vec<Value>) {
        loads.retain_mut(|load| {
            if let Some(name) = load["session"].as_str()
                && !self.sessions.contains_key(name)
            {
                return false;
            }
            if let Some(children) = load.get_mut("iframe_loads").and_then(Value::as_array_mut) {
                self.prune_frame_loads(children);
            }
            true
        });
    }
    fn private_paint(&mut self, name: &str, action: Action) -> Result<String, String> {
        let response = self
            .sessions
            .get_mut(name)
            .ok_or("unknown session")?
            .call_page(Request {
                actions: vec![action],
                capture_snapshot: Some(false),
                ..Default::default()
            })?;
        if response.navigation.is_some() {
            self.follow_with_snapshot(name, response, Some(false))?;
            return Err(
                "page navigated during frame capture; retry on the current document".into(),
            );
        }
        if !response.ok {
            return Err(response
                .error
                .unwrap_or_else(|| "native frame operation failed".into()));
        }
        response.result.ok_or("missing native frame result".into())
    }
    fn compose_surfaces(
        &mut self,
        parent: &str,
        pixels: &mut u64,
    ) -> Result<BTreeMap<usize, crate::capture::Embedded>, String> {
        let mut candidates: BTreeMap<usize, (String, FrameBinding)> = BTreeMap::new();
        for (name, page) in &self.sessions {
            let Some(binding) = &page.frame else { continue };
            if binding.owner == parent
                && page.loaded
                && candidates
                    .get(&binding.node)
                    .is_none_or(|(_, old)| binding.sequence > old.sequence)
            {
                candidates.insert(binding.node, (name.clone(), binding.clone()));
            }
        }
        candidates.retain(|_, (_, binding)| self.frame_is_current(binding));
        if candidates.is_empty() {
            return Ok(BTreeMap::new());
        }
        let nodes = candidates.keys().copied().collect();
        let layout: rook_protocol::FrameCompositionLayout = serde_json::from_str(
            &self.private_paint(parent, Action::BeginFrameComposition { nodes })?,
        )
        .map_err(|_| "invalid visible iframe list from worker")?;
        let mut uploaded = BTreeMap::new();
        for frame in layout.frames {
            let node = frame.node;
            let (name, binding) = candidates
                .remove(&node)
                .ok_or("unexpected visible iframe from worker")?;
            if frame.viewport.is_none()
                && self
                    .sessions
                    .get(&name)
                    .is_some_and(|page| page.frame_layout_revision.is_some())
            {
                return Err("visible iframe layout exceeded native viewport bounds".into());
            }
            self.apply_frame_layout(&name, layout.revision, frame.viewport)?;
            drop(self.retire_detached_frames(Vec::new()));
            self.settle_frame_lifecycle(&name, false, None)?;
            let descendants = self.compose_surfaces(&name, pixels).inspect_err(|_| {
                let _ =
                    self.private_paint(&name, Action::BeginFrameComposition { nodes: Vec::new() });
            })?;
            let action = if descendants.is_empty() {
                Action::RenderChildSurface
            } else {
                Action::RenderComposedChildSurface
            };
            let result = self.private_paint(&name, action)?;
            let capture = crate::capture::Capture::from_native(&result, String::new())?;
            let viewport = capture.viewport();
            *pixels += u64::from(viewport.width) * u64::from(viewport.height);
            if *pixels > 4_194_304 {
                return Err("embedded frame pixel budget exceeded".into());
            }
            let total_bytes = capture.byte_count();
            let native = capture.native_id().to_owned();
            for offset in (0..total_bytes).step_by(32768) {
                let result = self.private_paint(
                    &name,
                    Action::ReadPng {
                        frame: native.clone(),
                        offset,
                        length: 32768,
                    },
                )?;
                self.private_paint(
                    parent,
                    Action::UploadFrameSurface {
                        node,
                        viewport,
                        total_bytes,
                        offset,
                        data: capture.native_chunk(&result, offset, 32768)?,
                    },
                )?;
            }
            if !self.frame_is_current(&binding) {
                return Err("iframe changed during frame composition".into());
            }
            uploaded.insert(
                node,
                crate::capture::Embedded {
                    session: name,
                    native,
                    descendants,
                },
            );
        }
        Ok(uploaded)
    }
    fn follow_with_snapshot(
        &mut self,
        name: &str,
        response: Response,
        capture_snapshot: Option<bool>,
    ) -> Result<Value, String> {
        if response.navigation.is_some() {
            return self.with_navigation(name, |page, check_owner| {
                page.finish_navigation(name, response, capture_snapshot, None, None, check_owner)
            });
        }
        self.session_with_layout(name, false)?
            .follow(name, response, capture_snapshot)
    }
    fn with_navigation(
        &mut self,
        name: &str,
        navigate: impl FnOnce(
            &mut Page,
            &mut dyn FnMut() -> Result<(), String>,
        ) -> Result<Value, String>,
    ) -> Result<Value, String> {
        let mut page = self.sessions.remove(name).ok_or("unknown session")?;
        let binding = page.frame.clone();
        // Revoke the old subtree before starting document IO. Keep ownership
        // until after navigation so their OS teardown can run in parallel.
        let retired = self.retire_detached_frames(Vec::new());
        page.parser_frame_slots = MAX_SESSIONS.saturating_sub(self.sessions.len() + 1);
        let mut stale = false;
        let mut check_owner = || {
            stale |= binding
                .as_ref()
                .is_some_and(|frame| !self.frame_is_current(frame));
            if stale {
                Err("stale iframe session; reopen it from a current parent reference".into())
            } else {
                Ok(())
            }
        };
        let result = navigate(&mut page, &mut check_owner);
        if !stale {
            self.sessions.insert(name.into(), page);
        }
        drop(retired);
        result
    }
    fn dispatch(&mut self, call: Call) -> Result<Value, String> {
        if call.method != "session.close" {
            self.pump_frame_messages();
        }
        let refresh = !matches!(
            call.method.as_str(),
            "render_png" | "read_png" | "session.close"
        );
        let continuing_snapshot = call.method == "snapshot" && call.params["cursor"].is_string();
        let mut result = self.dispatch_inner(call);
        drop(self.retire_detached_frames(Vec::new()));
        if let Ok(value) = &mut result
            && let Some(name) = value["session"].as_str().map(str::to_owned)
            && value
                .pointer("/page/ok")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            self.claim_frame_chain(&name);
            if refresh {
                let before = (
                    value["document"].as_u64(),
                    value["page"]["dom_revision"].as_u64(),
                );
                let loads = self.settle_frame_lifecycle(&name, false, Some(value))?;
                if continuing_snapshot
                    && before
                        != (
                            value["document"].as_u64(),
                            value["page"]["dom_revision"].as_u64(),
                        )
                {
                    return Err("stale snapshot cursor; request a fresh snapshot".into());
                }
                if !loads.is_empty() {
                    value["iframe_loads"] = json!(loads);
                }
                if let Some(owner) = self.sessions.get(&name).and_then(|page| {
                    (page.frame_load_announced != Some(page.generation))
                        .then(|| page.frame.as_ref().map(|frame| frame.owner.clone()))
                        .flatten()
                }) {
                    self.settle_frame_lifecycle(&owner, false, None)?;
                }
            }
        }
        self.pump_frame_messages();
        result
    }
    fn dispatch_inner(&mut self, call: Call) -> Result<Value, String> {
        match call.method.as_str() {
            "session.create" => {
                let p: Create = params(call.params)?;
                let name = self.allocate_session()?;
                let Some(url) = p.url else {
                    let mut page = Page::new(None, p.scripting_enabled);
                    page.automatic_frames = p.automatic_frames.then(AutomaticFrames::default);
                    if let Some(profile) = &self.profile {
                        page.start_worker(&self.service)?;
                        if let Ok(w) = page.worker() {
                            let _ = w.load_profile(profile);
                        }
                    }
                    self.sessions.insert(name.clone(), page);
                    return Ok(json!({"session":name}));
                };
                if let Some(profile) = &self.profile {
                    let mut page = Page::new(None, p.scripting_enabled);
                    page.automatic_frames = p.automatic_frames.then(AutomaticFrames::default);
                    page.start_worker(&self.service)?;
                    if let Ok(w) = page.worker() {
                        let _ = w.load_profile(profile);
                    }
                    let service = self.service.clone();
                    let result = page.navigate(
                        &name,
                        &url,
                        p.capture_snapshot,
                        None,
                        &service,
                        &mut || Ok(()),
                    )?;
                    if result["page"]["ok"] != true {
                        return Err(result["page"]["error"]
                            .as_str()
                            .unwrap_or("initial navigation failed")
                            .into());
                    }
                    self.sessions.insert(name, page);
                    return Ok(result);
                }
                let (worker, fetched) = worker::Session::fetch_session_page(
                    self.service.clone(),
                    &url,
                    p.scripting_enabled,
                )?;
                let mut page = Page::new(Some(worker), p.scripting_enabled);
                page.automatic_frames = p.automatic_frames.then(AutomaticFrames::default);
                page.parser_frame_slots = MAX_SESSIONS.saturating_sub(self.sessions.len() + 1);
                // This owned worker has no previous document authority to drain.
                page.begin_navigation()?;
                let result =
                    page.open_fetched(&name, fetched, p.capture_snapshot, None, &mut || Ok(()))?;
                if result["page"]["ok"] != true {
                    return Err(result["page"]["error"]
                        .as_str()
                        .unwrap_or("initial navigation failed")
                        .into());
                }
                self.sessions.insert(name, page);
                Ok(result)
            }
            "session.close" => {
                let p: SessionParam = params(call.params)?;
                if !self.sessions.contains_key(&p.session) {
                    return Err("unknown session".into());
                }
                if let Some(profile) = &self.profile
                    && let Some(page) = self.sessions.get(&p.session)
                    && page.frame.is_none()
                    && let Ok(w) = page.worker()
                {
                    let _ = w.save_profile(profile);
                }
                self.remove_session_tree(&p.session);
                Ok(json!({"closed":p.session}))
            }
            "navigate" => {
                let p: Navigate = params(call.params)?;
                self.session(&p.session)?;
                let service = self.service.clone();
                self.with_navigation(&p.session, |page, check_owner| {
                    page.navigate(
                        &p.session,
                        &p.url,
                        p.capture_snapshot,
                        None,
                        &service,
                        check_owner,
                    )
                })
            }
            "open_frame" => self.open_frame(params(call.params)?),
            "history" => {
                let p: History = params(call.params)?;
                let page = self.session(&p.session)?;
                let Some(delta) = p.delta else {
                    return Ok(json!({"session":p.session,"history":page.history.state()}));
                };
                let target = page.history.target(delta)?;
                let service = self.service.clone();
                self.with_navigation(&p.session, |page, check_owner| {
                    let mut result = page.navigate(
                        &p.session,
                        &target.url,
                        p.capture_snapshot,
                        Some(&target),
                        &service,
                        check_owner,
                    )?;
                    result["history"] = page.history.state();
                    Ok(result)
                })
            }
            "load" => {
                let p: Load = params(call.params)?;
                self.session(&p.session)?.check_trusted_load()?;
                // Trusted caller may inject a bounded test document. Its URL is
                // metadata, never file access or a grant of network authority.
                let url = p.url.unwrap_or_else(|| "about:blank".into());
                if url.len() > 4096 {
                    return Err("URL byte limit exceeded".into());
                }
                if url != "about:blank" {
                    let parsed = url::Url::parse(&url).map_err(|e| e.to_string())?;
                    if !matches!(parsed.scheme(), "http" | "https")
                        || parsed.host().is_none()
                        || !parsed.username().is_empty()
                        || parsed.password().is_some()
                    {
                        return Err(
                            "load URL must be about:blank or HTTP/HTTPS without credentials".into(),
                        );
                    }
                }
                let service = self.service.clone();
                self.with_navigation(&p.session, |page, check_owner| {
                    page.reset()?;
                    if p.html.len() > rook_dom::MAX_HTML_BYTES {
                        return Err("HTML byte limit exceeded".into());
                    }
                    page.start_worker(&service)?;
                    let response = page.load(Request {
                        html: Some(p.html),
                        url: Some(url),
                        ..Default::default()
                    })?;
                    page.finish_navigation(
                        &p.session,
                        response,
                        None,
                        Some(Entry::Unavailable),
                        None,
                        check_owner,
                    )
                })
            }
            "set_viewport" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct SetViewport {
                    session: String,
                    width: u32,
                    height: u32,
                }
                let p: SetViewport = params(call.params)?;
                let viewport = rook_protocol::Viewport {
                    width: p.width,
                    height: p.height,
                }
                .validate()?;
                let page = self.session_with_layout(&p.session, false)?;
                let response = page.resize(viewport, None)?;
                if response.ok {
                    page.frame_layout_revision = None;
                }
                self.follow(&p.session, response)
            }
            "scroll" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Scroll {
                    session: String,
                    #[serde(rename = "ref", default)]
                    reference: Option<String>,
                    x: f64,
                    y: f64,
                    #[serde(default)]
                    relative: bool,
                }
                let p: Scroll = params(call.params)?;
                if !p.x.is_finite()
                    || !p.y.is_finite()
                    || p.x.abs() > 10_000_000.
                    || p.y.abs() > 10_000_000.
                {
                    return Err("scroll coordinates must be finite and within +/-10000000".into());
                }
                let page = self.session(&p.session)?;
                let target = p.reference.as_ref().map(|r| page.target(r)).transpose()?;
                let response = page.execute(Request {
                    actions: vec![Action::Scroll {
                        node: target.as_ref().map(|t| t.node),
                        revision: target.as_ref().map(|t| t.revision),
                        x: p.x,
                        y: p.y,
                        relative: p.relative,
                    }],
                    ..Default::default()
                })?;
                self.follow(&p.session, response)
            }
            "click_at" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Point {
                    session: String,
                    frame: String,
                    x: f64,
                    y: f64,
                }
                let p: Point = params(call.params)?;
                let capture = self
                    .session(&p.session)?
                    .capture
                    .as_ref()
                    .ok_or("stale or foreign PNG frame")?;
                let mut native = capture.point(&p.frame, p.x, p.y)?;
                let mut descendants = capture.embedded().clone();
                let mut session = p.session;
                let mut parent = None;
                let (mut x, mut y) = (p.x, p.y);
                while !descendants.is_empty() {
                    let value = self.private_paint(
                        &session,
                        Action::RouteFramePoint {
                            frame: native.clone(),
                            x,
                            y,
                        },
                    )?;
                    let Some(route) =
                        serde_json::from_str::<Option<rook_protocol::FramePoint>>(&value)
                            .map_err(|_| "invalid embedded frame hit from worker")?
                    else {
                        break;
                    };
                    let target = descendants
                        .remove(&route.node)
                        .ok_or("stale embedded PNG frame")?;
                    self.session(&target.session)?;
                    parent = Some(session);
                    session = target.session;
                    native = target.native;
                    descendants = target.descendants;
                    (x, y) = (route.x, route.y);
                }
                let response = self
                    .sessions
                    .get_mut(&session)
                    .ok_or("unknown session")?
                    .execute(Request {
                        actions: vec![Action::ClickPoint {
                            frame: native,
                            x,
                            y,
                        }],
                        ..Default::default()
                    })?;
                let mut value = self.follow(&session, response)?;
                if let Some(parent) = parent {
                    value["parent_session"] = json!(parent);
                }
                Ok(value)
            }
            "render_png" => {
                let p: SessionParam = params(call.params)?;
                self.session(&p.session)?.capture = None;
                let loads = self.settle_frame_lifecycle(&p.session, true, None)?;
                let mut embedded_pixels = 0;
                let embedded = match self.compose_surfaces(&p.session, &mut embedded_pixels) {
                    Ok(embedded) => embedded,
                    Err(error) => {
                        let _ = self.private_paint(
                            &p.session,
                            Action::BeginFrameComposition { nodes: Vec::new() },
                        );
                        return Err(error);
                    }
                };
                let action = if embedded.is_empty() {
                    Action::RenderPng
                } else {
                    Action::RenderComposedPng
                };
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![action],
                    ..Default::default()
                })?;
                let mut value = self.follow(&p.session, response)?;
                if !loads.is_empty() {
                    value["iframe_loads"] = json!(loads);
                }
                if value["page"]["ok"] == true
                    && !value["page"]["interrupted_by_navigation"]
                        .as_bool()
                        .unwrap_or(false)
                {
                    let page = self.session_with_layout(&p.session, false)?;
                    let mut capture = crate::capture::Capture::new(
                        &value,
                        format!("{}:d{}:p{}", p.session, page.generation, page.epoch),
                    )?;
                    capture.set_embedded(embedded);
                    value["page"]["result"] = capture.metadata()?.into();
                    page.capture = Some(capture);
                }
                Ok(value)
            }
            "read_png" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Read {
                    session: String,
                    frame: String,
                    offset: usize,
                    length: usize,
                }
                let p: Read = params(call.params)?;
                let page = self.session_with_layout(&p.session, false)?;
                let capture = page.capture.as_ref().ok_or("stale or foreign PNG frame")?;
                let native = capture.native(&p.frame, p.offset, p.length)?;
                let response = page.execute(Request {
                    actions: vec![Action::ReadPng {
                        frame: native,
                        offset: p.offset,
                        length: p.length,
                    }],
                    capture_snapshot: Some(false),
                    ..Default::default()
                })?;
                let mut value = self.follow(&p.session, response)?;
                if value["page"]["ok"] == true {
                    let capture = self
                        .session_with_layout(&p.session, false)?
                        .capture
                        .as_ref()
                        .ok_or("stale or foreign PNG frame")?;
                    value["page"]["result"] =
                        capture.chunk(&value, &p.frame, p.offset, p.length)?.into();
                }
                Ok(value)
            }
            "render_svg" => {
                let p: SessionParam = params(call.params)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![Action::RenderSvg],
                    ..Default::default()
                })?;
                self.follow(&p.session, response)
            }
            "render_pdf" => {
                let p: SessionParam = params(call.params)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![Action::RenderPdf],
                    capture_snapshot: Some(false),
                    ..Default::default()
                })?;
                self.follow_with_snapshot(&p.session, response, Some(false))
            }
            "inspect_a11y" => {
                let p: InspectA11y = params(call.params)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![Action::InspectA11y {
                        visible_only: p.visible_only,
                    }],
                    capture_snapshot: Some(false),
                    ..Default::default()
                })?;
                let mut value = self.follow_with_snapshot(&p.session, response, Some(false))?;
                // Attach live refs directly onto each A11y node so agents can
                // click/fill/hover/select directly from rook_inspect_a11y!
                if value["page"]["ok"] == true
                    && let Some(raw_json) = value["page"]["result"].as_str()
                {
                    let payload_bytes = raw_json.len();
                    let hash_input = raw_json.as_bytes().to_vec();
                    if let Ok(mut report) = serde_json::from_str::<Value>(raw_json)
                        && let Some(revision) = value["page"]["dom_revision"].as_u64()
                    {
                        let normalized_text = Self::normalized_json_text(&report);
                        self.account_untrusted_output(
                            &p.session,
                            &mut value,
                            payload_bytes,
                            &hash_input,
                            &normalized_text,
                        )?;
                        if let Some(page) = self.sessions.get_mut(&p.session) {
                            let generation = page.generation;
                            let epoch = page.epoch;
                            if let Some(nodes) =
                                report.get_mut("nodes").and_then(Value::as_array_mut)
                            {
                                for node in nodes {
                                    if let Some(id) = node.get("id").and_then(Value::as_u64) {
                                        let id = id as usize;
                                        let reference = format!(
                                            "{}:d{generation}:r{revision}:s{epoch}:n{id}",
                                            p.session
                                        );
                                        let contact = node
                                            .get("contact_field")
                                            .and_then(|v| serde_json::from_value(v.clone()).ok());
                                        node["ref"] = json!(reference);
                                        page.references.insert(
                                            reference,
                                            Target {
                                                node: id,
                                                revision,
                                                contact,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                        value["a11y"] = report;
                        value["page"]["result"] = Value::Null;
                    }
                }
                Ok(value)
            }
            "extract_markdown" => {
                let p: ExtractMarkdown = params(call.params)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![Action::ExtractMarkdown {
                        selector: p.selector,
                    }],
                    capture_snapshot: Some(false),
                    ..Default::default()
                })?;
                let mut value = self.follow_with_snapshot(&p.session, response, Some(false))?;
                if value["page"]["ok"] == true
                    && let Some(raw_json) = value["page"]["result"].as_str()
                {
                    let payload_bytes = raw_json.len();
                    if let Ok(md) = serde_json::from_str::<Value>(raw_json) {
                        let md_text = md
                            .get("markdown")
                            .and_then(Value::as_str)
                            .unwrap_or(raw_json)
                            .to_string();
                        self.account_untrusted_output(
                            &p.session,
                            &mut value,
                            payload_bytes,
                            md_text.as_bytes(),
                            &md_text,
                        )?;
                        value["markdown"] = md;
                        value["page"]["result"] = Value::Null;
                    }
                }
                Ok(value)
            }
            "extract_metadata" => {
                let p: SessionParam = params(call.params)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![Action::ExtractMetadata],
                    capture_snapshot: Some(false),
                    ..Default::default()
                })?;
                let mut value = self.follow_with_snapshot(&p.session, response, Some(false))?;
                if value["page"]["ok"] == true
                    && let Some(raw_json) = value["page"]["result"].as_str()
                {
                    let payload_bytes = raw_json.len();
                    let hash_input = raw_json.as_bytes().to_vec();
                    if let Ok(meta) = serde_json::from_str::<Value>(raw_json) {
                        let normalized_text = Self::normalized_json_text(&meta);
                        self.account_untrusted_output(
                            &p.session,
                            &mut value,
                            payload_bytes,
                            &hash_input,
                            &normalized_text,
                        )?;
                        value["metadata"] = meta;
                        value["page"]["result"] = Value::Null;
                    }
                }
                Ok(value)
            }
            "diagnose" => {
                let p: SessionParam = params(call.params)?;
                let policy = self.service.policy();
                let transport = json!({
                    "proxy_configured": policy.proxy().is_some(),
                    "proxy": policy.proxy().map(rook_net::ProxyConfig::redacted_label),
                    "compat_profile": policy.compat_profile_name(),
                    "user_agent": policy
                        .effective_user_agent()
                        .unwrap_or(rook_protocol::USER_AGENT),
                    "accept_language": policy
                        .effective_accept_language()
                        .unwrap_or(rook_protocol::LANGUAGE),
                });
                let (diag, loaded) = {
                    let page = self.session(&p.session)?;
                    (page.last_diagnostic.clone(), page.loaded)
                };
                let mut modal_overlay_suspected = false;
                if loaded
                    && let Ok(resp) = self.session(&p.session)?.execute(Request {
                        actions: vec![Action::ExtractMetadata],
                        capture_snapshot: Some(false),
                        ..Default::default()
                    })
                    && resp.ok
                    && let Some(raw) = resp.result.as_deref()
                    && let Ok(meta) = serde_json::from_str::<Value>(raw)
                {
                    modal_overlay_suspected = meta
                        .get("modal_overlay_suspected")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                }
                Ok(json!({
                    "session": p.session,
                    "diagnostic": diag,
                    "modal_overlay_suspected": modal_overlay_suspected,
                    "transport": transport,
                }))
            }
            "select_option" => {
                let p: SelectOption = params(call.params)?;
                let target = self.session(&p.session)?.target(&p.reference)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![Action::SelectOptionNode {
                        node: target.node,
                        revision: target.revision,
                        value: p.value,
                        label: p.label,
                        index: p.index,
                    }],
                    ..Default::default()
                })?;
                self.follow(&p.session, response)
            }
            "hover" => {
                let p: Click = params(call.params)?;
                let target = self.session(&p.session)?.target(&p.reference)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![Action::HoverNode {
                        node: target.node,
                        revision: target.revision,
                    }],
                    ..Default::default()
                })?;
                self.follow(&p.session, response)
            }
            "console_logs" => {
                let p: ClearableLog = params(call.params)?;
                let page = self.session_with_layout(&p.session, false)?;
                let lines: Vec<String> = page.console_history.iter().cloned().collect();
                if p.clear {
                    page.console_history.clear();
                    page.console_history_bytes = 0;
                }
                Ok(json!({
                    "session": p.session,
                    "count": lines.len(),
                    "lines": lines,
                }))
            }
            "network_log" => {
                let p: ClearableLog = params(call.params)?;
                let page = self.session_with_layout(&p.session, false)?;
                let entries = page.worker()?.network_log(p.clear);
                Ok(json!({
                    "session": p.session,
                    "count": entries.len(),
                    "entries": entries,
                }))
            }
            "set_request_policy" => {
                let p: SetRequestPolicy = params(call.params)?;
                let page = self.session_with_layout(&p.session, false)?;
                let policy = page
                    .worker()?
                    .set_request_policy(p.block_resource_types, p.block_url_patterns)?;
                Ok(json!({
                    "session": p.session,
                    "policy": policy,
                }))
            }
            "snapshot" => {
                let p: SnapshotParams = params(call.params)?;
                let page = self.session(&p.session)?;
                let snapshot_page = p
                    .cursor
                    .map(|cursor| {
                        page.snapshot_cursor
                            .as_ref()
                            .filter(|(current, _)| *current == cursor)
                            .map(|(_, page)| *page)
                            .ok_or("stale or foreign snapshot cursor; request a fresh snapshot")
                    })
                    .transpose()?;
                let response = page.execute(Request {
                    snapshot_page,
                    ..Default::default()
                })?;
                let mut value = self.follow(&p.session, response)?;
                if value["page"]["ok"] == true {
                    let snapshot_json = Self::snapshot_payload_json(&value).unwrap_or_default();
                    let snapshot_text = value
                        .pointer("/page/snapshot/text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let payload_bytes = snapshot_json.len();
                    self.account_untrusted_output(
                        &p.session,
                        &mut value,
                        payload_bytes,
                        snapshot_json.as_bytes(),
                        &snapshot_text,
                    )?;
                }
                Ok(value)
            }
            "evaluate" => {
                let p: Evaluate = params(call.params)?;
                if p.timeout_ms > 2000 {
                    return Err("evaluate timeout must be 0..2000 ms".into());
                }
                if p.await_promise {
                    let response = self.session(&p.session)?.execute(Request {
                        actions: vec![Action::Evaluate {
                            source: p.source,
                            await_promise: true,
                        }],
                        capture_snapshot: Some(false),
                        ..Default::default()
                    })?;
                    if response.ok && response.pending_promise && response.navigation.is_none() {
                        let awaited = self.wait_with_frame_messages(
                            &p.session,
                            WaitSpec {
                                selector: None,
                                text: None,
                                text_gone: None,
                                network_idle: false,
                                await_promise: true,
                                capture_snapshot: p.capture_snapshot,
                            },
                            p.timeout_ms,
                        )?;
                        return self.follow_with_snapshot(
                            &p.session,
                            awaited,
                            Some(p.capture_snapshot),
                        );
                    }
                    if response.ok && p.capture_snapshot && response.navigation.is_none() {
                        // Refresh snapshot if evaluate settled synchronously
                        let snap = self.session(&p.session)?.execute(Request {
                            capture_snapshot: Some(true),
                            ..Default::default()
                        })?;
                        let mut merged = response;
                        merged.snapshot = snap.snapshot;
                        merged.dom_revision = snap.dom_revision;
                        return self.follow_with_snapshot(
                            &p.session,
                            merged,
                            Some(p.capture_snapshot),
                        );
                    }
                    return self.follow_with_snapshot(
                        &p.session,
                        response,
                        Some(p.capture_snapshot),
                    );
                }
                let response = self.session(&p.session)?.execute(Request {
                    source: p.source,
                    capture_snapshot: Some(p.capture_snapshot),
                    ..Default::default()
                })?;
                self.follow_with_snapshot(&p.session, response, Some(p.capture_snapshot))
            }
            "click" | "focus" => {
                let p: Click = params(call.params)?;
                let target = self.session(&p.session)?.target(&p.reference)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![if call.method == "focus" {
                        Action::FocusNode {
                            node: target.node,
                            revision: target.revision,
                        }
                    } else {
                        Action::ClickNode {
                            node: target.node,
                            revision: target.revision,
                        }
                    }],
                    ..Default::default()
                })?;
                self.follow(&p.session, response)
            }
            "press_key" => {
                let p: PressKey = params(call.params)?;
                rook_protocol::key_modifier_mask(&p.modifiers)?;
                let action = if let Some(reference) = p.reference {
                    let target = self.session(&p.session)?.target(&reference)?;
                    Action::PressKeyNode {
                        node: target.node,
                        revision: target.revision,
                        key: p.key,
                        modifiers: p.modifiers,
                    }
                } else {
                    Action::PressKeyCurrent {
                        key: p.key,
                        modifiers: p.modifiers,
                    }
                };
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![action],
                    ..Default::default()
                })?;
                self.follow(&p.session, response)
            }
            "fill" => {
                let p: Fill = params(call.params)?;
                let target = self.session(&p.session)?.target(&p.reference)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![Action::FillNode {
                        node: target.node,
                        revision: target.revision,
                        value: p.value,
                    }],
                    ..Default::default()
                })?;
                self.follow(&p.session, response)
            }
            "type_text" => {
                let p: TypeText = params(call.params)?;
                let target = self.session(&p.session)?.target(&p.reference)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![Action::TypeTextNode {
                        node: target.node,
                        revision: target.revision,
                        text: p.text,
                    }],
                    ..Default::default()
                })?;
                self.follow(&p.session, response)
            }
            "select_text" => {
                let p: SelectText = params(call.params)?;
                let target = self.session(&p.session)?.target(&p.reference)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![Action::SelectTextNode {
                        node: target.node,
                        revision: target.revision,
                        start: p.start,
                        end: p.end,
                        direction: p.direction,
                    }],
                    ..Default::default()
                })?;
                self.follow(&p.session, response)
            }
            "extract" => {
                let p: Extract = params(call.params)?;
                let response = self.session(&p.session)?.execute(Request {
                    actions: vec![Action::Extract {
                        selector: p.selector,
                    }],
                    ..Default::default()
                })?;
                let mut value = self.follow(&p.session, response)?;
                if value["page"]["ok"] == true {
                    let result_str = value
                        .pointer("/page/result")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let normalized_text = serde_json::from_str::<Vec<String>>(&result_str)
                        .map(|items| items.join(" "))
                        .unwrap_or_else(|_| result_str.clone());
                    let snapshot_bytes = Self::snapshot_payload_json(&value)
                        .map(|s| s.len())
                        .unwrap_or(0);
                    let payload_bytes = result_str.len().saturating_add(snapshot_bytes);
                    self.account_untrusted_output(
                        &p.session,
                        &mut value,
                        payload_bytes,
                        result_str.as_bytes(),
                        &normalized_text,
                    )?;
                }
                Ok(value)
            }
            "wait" => {
                let p: Wait = params(call.params)?;
                if p.timeout_ms > 2000 {
                    return Err("wait timeout must be 0..2000 ms".into());
                }
                if p.selector.is_none()
                    && p.text.is_none()
                    && p.text_gone.is_none()
                    && !p.network_idle
                {
                    return Err(
                        "wait requires at least one of selector, text, text_gone, or network_idle"
                            .into(),
                    );
                }
                let response = self.wait_with_frame_messages(
                    &p.session,
                    WaitSpec {
                        selector: p.selector,
                        text: p.text,
                        text_gone: p.text_gone,
                        network_idle: p.network_idle,
                        await_promise: false,
                        capture_snapshot: true,
                    },
                    p.timeout_ms,
                )?;
                let found = response.condition_met.unwrap_or(false);
                let mut value = self.follow(&p.session, response)?;
                value["condition_met"] = json!(found);
                Ok(value)
            }
            _ => Err("unknown method".into()),
        }
    }
}

pub fn serve(
    policy: rook_net::Policy,
    profile: Option<crate::profiles::ProfileStore>,
) -> Result<(), String> {
    let mut agent = Agent::with_profile(policy, profile)?;
    let mut input = crate::transport::ClientInput::stdin()?;
    let mut output = io::BufWriter::new(io::stdout().lock());
    while let Some(frame) = input.read(&mut agent)? {
        let call = serde_json::from_slice::<Call>(&frame);
        let response = match call {
            Ok(call) => {
                let id = call.id;
                match agent.dispatch(call) {
                    Ok(value) => {
                        let ok = value
                            .pointer("/page/ok")
                            .and_then(Value::as_bool)
                            .unwrap_or(true);
                        json!({"id":id,"ok":ok,"result":value})
                    }
                    Err(error) => json!({"id":id,"ok":false,"error":error}),
                }
            }
            Err(error) => json!({"id":null,"ok":false,"error":format!("invalid call: {error}")}),
        };
        let bytes = serde_json::to_vec(&response).map_err(|e| e.to_string())?;
        if bytes.len() >= rook_protocol::MAX_RESPONSE_BYTES {
            return Err("agent response size limit exceeded".into());
        }
        output
            .write_all(&bytes)
            .and_then(|_| output.write_all(b"\n"))
            .and_then(|_| output.flush())
            .map_err(|e| e.to_string())?;
    }
    // Save profile before dropping sessions (reaping workers cleanly).
    agent.save_profile_all();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_parameters_require_an_object_before_serde_struct_conversion() {
        assert!(params::<Empty>(json!({})).is_ok());
        for value in [
            json!([]),
            json!([1]),
            json!(null),
            json!(true),
            json!(""),
            json!(0),
        ] {
            assert!(params::<Empty>(value).is_err());
        }
    }

    #[test]
    fn untrusted_content_envelope_tags_origin_site_final_url_and_sha256() {
        let mut agent = Agent::new(rook_net::Policy::default()).expect("agent");
        let mut page = Page::new(None, true);
        page.message_origin = Some("https://sub.docs.example.co.uk".into());
        page.fetched_final_url = Some("https://sub.docs.example.co.uk/after-redirect?v=2".into());
        agent.sessions.insert("s1".into(), page);

        let body = "# Heading\nCited passage";
        let mut verified = json!({"page": {"ok": true, "url": "https://ignored.example/"}});
        agent
            .account_untrusted_output("s1", &mut verified, 1_024, body.as_bytes(), body)
            .expect("verified origin within budget");
        let prov = &verified["content_provenance"];
        assert_eq!(prov["trust_boundary"], "untrusted_web_page");
        assert_eq!(prov["untrusted_content"], true);
        assert_eq!(prov["origin"], "https://sub.docs.example.co.uk");
        assert_eq!(prov["origin_verified"], true);
        assert_eq!(prov["site"], "https://example.co.uk");
        assert_eq!(
            prov["final_url"],
            "https://sub.docs.example.co.uk/after-redirect?v=2"
        );
        assert_eq!(
            prov["content_sha256"],
            rook_net::sha256_hex(body.as_bytes())
        );
        assert_eq!(
            prov["normalized_content_sha256"],
            rook_net::sha256_hex(b"# Heading Cited passage")
        );
        assert_eq!(prov["budget_scope"], "session");
        assert_eq!(prov["site_bytes_used"], 1_024);
        assert_eq!(
            prov["site_bytes_limit"],
            rook_protocol::MAX_ORIGIN_OUTPUT_BYTES
        );

        // Synthetic load in a fresh session gets unverified provenance and opaque fallback.
        agent.sessions.insert("s2".into(), Page::new(None, true));
        let mut synthetic = json!({"page": {"ok": true, "url": "https://a.user.github.io/post"}});
        agent
            .account_untrusted_output("s2", &mut synthetic, 512, b"synthetic", "synthetic")
            .expect("synthetic origin within budget");
        assert_eq!(
            synthetic["content_provenance"]["origin"],
            "https://a.user.github.io"
        );
        assert_eq!(synthetic["content_provenance"]["origin_verified"], false);
        assert_eq!(
            synthetic["content_provenance"]["site"],
            "https://user.github.io"
        );
        assert_eq!(
            synthetic["content_provenance"]["final_url"],
            "https://a.user.github.io/post"
        );

        let mut opaque = json!({"page": {"ok": true, "url": "about:blank"}});
        agent
            .account_untrusted_output("s2", &mut opaque, 256, b"opaque", "opaque")
            .expect("opaque origin within budget");
        assert_eq!(opaque["content_provenance"]["origin"], "opaque");
        assert_eq!(opaque["content_provenance"]["site"], "opaque");
        assert_eq!(opaque["content_provenance"]["origin_verified"], false);
    }

    #[test]
    fn normalized_content_sha256_is_stable_across_whitespace_rerenders() {
        let mut agent = Agent::new(rook_net::Policy::default()).expect("agent");
        let mut page = Page::new(None, true);
        page.message_origin = Some("https://docs.example.test".into());
        page.fetched_final_url = Some("https://docs.example.test/article".into());
        agent.sessions.insert("s1".into(), page);

        let render_a = "  # Heading\r\n\nFirst   \t line\u{00A0}here.  ";
        let render_b = "# Heading\nFirst line here.";
        let render_changed = "# Heading\nSecond line here.";

        let mut out_a = json!({"page": {"ok": true}});
        agent
            .account_untrusted_output(
                "s1",
                &mut out_a,
                render_a.len(),
                render_a.as_bytes(),
                render_a,
            )
            .expect("render_a fits");

        let mut out_b = json!({"page": {"ok": true}});
        agent
            .account_untrusted_output(
                "s1",
                &mut out_b,
                render_b.len(),
                render_b.as_bytes(),
                render_b,
            )
            .expect("render_b fits");

        let mut out_changed = json!({"page": {"ok": true}});
        agent
            .account_untrusted_output(
                "s1",
                &mut out_changed,
                render_changed.len(),
                render_changed.as_bytes(),
                render_changed,
            )
            .expect("render_changed fits");

        // Raw byte digest distinguishes exact formatting for strict auditing.
        assert_ne!(
            out_a["content_provenance"]["content_sha256"],
            out_b["content_provenance"]["content_sha256"]
        );
        // Whitespace-normalized digest stays identical across whitespace-only re-renders.
        assert_eq!(
            out_a["content_provenance"]["normalized_content_sha256"],
            out_b["content_provenance"]["normalized_content_sha256"]
        );
        // Real content change updates both digests.
        assert_ne!(
            out_b["content_provenance"]["normalized_content_sha256"],
            out_changed["content_provenance"]["normalized_content_sha256"]
        );
    }

    #[test]
    fn session_site_budget_blocks_subdomain_shuffling_and_isolates_sessions() {
        let mut agent = Agent::new(rook_net::Policy::default()).expect("agent");
        let mut page1 = Page::new(None, true);
        page1.message_origin = Some("https://a1.flood.example.co.uk".into());
        page1.fetched_final_url = Some("https://a1.flood.example.co.uk/p1".into());
        agent.sessions.insert("s1".into(), page1);

        let half = rook_protocol::MAX_ORIGIN_OUTPUT_BYTES / 2;
        let mut first = json!({"page": {"ok": true}});
        agent
            .account_untrusted_output("s1", &mut first, half, b"chunk-1", "chunk-1")
            .expect("first subdomain chunk fits");

        // Navigating to a different subdomain of the same registrable domain
        // must share the exact same session site budget.
        let page1_mut = agent.sessions.get_mut("s1").expect("s1");
        page1_mut.message_origin = Some("https://a2.flood.example.co.uk".into());
        page1_mut.fetched_final_url = Some("https://a2.flood.example.co.uk/p2".into());

        let mut second = json!({"page": {"ok": true}});
        agent
            .account_untrusted_output(
                "s1",
                &mut second,
                rook_protocol::MAX_ORIGIN_OUTPUT_BYTES - half,
                b"chunk-2",
                "chunk-2",
            )
            .expect("second subdomain hits exact registrable-domain limit");
        assert_eq!(
            second["content_provenance"]["site"],
            "https://example.co.uk"
        );
        assert_eq!(
            second["content_provenance"]["site_bytes_used"],
            rook_protocol::MAX_ORIGIN_OUTPUT_BYTES
        );

        let page1_mut = agent.sessions.get_mut("s1").expect("s1");
        page1_mut.message_origin = Some("https://a3.flood.example.co.uk".into());
        page1_mut.fetched_final_url = Some("https://a3.flood.example.co.uk/p3".into());
        let mut overflow = json!({"page": {"ok": true}});
        let err = agent
            .account_untrusted_output("s1", &mut overflow, 1, b"overflow", "overflow")
            .expect_err("subdomain shuffling cannot bypass registrable-domain budget");
        assert!(err.contains("per-site extracted output budget exceeded"));
        assert!(overflow.get("content_provenance").is_none());

        // A separate session starts with a clean site budget, so one hostile
        // task cannot exhaust the budget for later sessions.
        let mut page2 = Page::new(None, true);
        page2.message_origin = Some("https://a1.flood.example.co.uk".into());
        page2.fetched_final_url = Some("https://a1.flood.example.co.uk/fresh".into());
        agent.sessions.insert("s2".into(), page2);
        let mut isolated = json!({"page": {"ok": true}});
        agent
            .account_untrusted_output("s2", &mut isolated, 128, b"fresh-session", "fresh-session")
            .expect("separate session must keep independent site budget");
        assert_eq!(isolated["content_provenance"]["site_bytes_used"], 128);
    }
}
