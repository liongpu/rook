//! Shared bounded network service. A worker cannot supply its document origin.
use rook_protocol::{
    FetchReply, FetchRequest, FrameMessage, MAX_FETCH_REQUESTS, MAX_FETCH_TOTAL_BYTES,
    MAX_FRAME_MESSAGE_TOTAL_BYTES, MAX_FRAME_MESSAGES, MAX_SCRIPT_RESOURCES, ResourceReply,
    ScriptRequest, StylesheetPolicy, WorkerCommand, valid_frame_clone,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const MAX_NETWORK_LOG: usize = 128;
const MAX_BLOCK_PATTERNS: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkLogEntry {
    pub method: String,
    pub url: String,
    pub resource_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    pub bytes: usize,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestPolicy {
    pub block_resource_types: BTreeSet<String>,
    pub block_url_patterns: Vec<String>,
}

impl RequestPolicy {
    pub fn should_block(&self, resource_type: &str, url: &str) -> Option<&'static str> {
        if self.block_resource_types.contains(resource_type) {
            return Some("blocked by session resource type policy");
        }
        if self
            .block_url_patterns
            .iter()
            .any(|pat| !pat.is_empty() && url.contains(pat.as_str()))
        {
            return Some("blocked by session URL policy");
        }
        None
    }
}

pub fn push_network_log(log: &Arc<Mutex<VecDeque<NetworkLogEntry>>>, entry: NetworkLogEntry) {
    if let Ok(mut entries) = log.lock() {
        if entries.len() >= MAX_NETWORK_LOG {
            entries.pop_front();
        }
        entries.push_back(entry);
    }
}

#[derive(Default)]
pub struct Scope {
    generation: u64,
    pub cookies: Arc<rook_net::CookieStore>,
    pub network_log: Arc<Mutex<VecDeque<NetworkLogEntry>>>,
    pub request_policy: Arc<Mutex<RequestPolicy>>,
    pub cookie_document: Option<String>,
    cookie_token: u64,
    cookie_reset: Option<u64>,
    history_token: u64,
    frame_message_token: u64,
    frame_message_bytes: usize,
    frame_messages: VecDeque<FrameMessage>,
    url: String,
    seen: BTreeSet<u64>,
    active: Arc<AtomicBool>,
    stale_generation: u64,
    stale_seen: BTreeSet<u64>,
    fetch_seen: BTreeSet<u64>,
    stale_fetch_seen: BTreeSet<u64>,
    fetch_bytes: Arc<AtomicUsize>,
    style_bytes: Arc<AtomicUsize>,
    script_bytes: Arc<AtomicUsize>,
    image_bytes: Arc<AtomicUsize>,
    fetch_allowed: bool,
    stylesheet_policy: Option<Arc<StylesheetPolicy>>,
    fetch_context: Arc<rook_net::FetchContext>,
    fetch_upload_bytes: usize,
    fetch_cancels: BTreeMap<u64, Arc<AtomicBool>>,
    stale_cancels: BTreeSet<u64>,
}
struct Permit {
    generation: u64,
    cookies: Arc<rook_net::CookieStore>,
    cookie_authorized: bool,
    url: String,
    deadline: Instant,
    active: Arc<AtomicBool>,
    canceled: Option<Arc<AtomicBool>>,
    style_bytes: Option<Arc<AtomicUsize>>,
    stylesheet_policy: Option<Arc<StylesheetPolicy>>,
    script_bytes: Option<Arc<AtomicUsize>>,
    image_bytes: Option<Arc<AtomicUsize>>,
    network_log: Arc<Mutex<VecDeque<NetworkLogEntry>>>,
    request_policy: Arc<Mutex<RequestPolicy>>,
}
impl Permit {
    fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
            && !self
                .canceled
                .as_ref()
                .is_some_and(|v| v.load(Ordering::Relaxed))
    }
}
impl Scope {
    pub(crate) fn queue_frame_message(
        &mut self,
        generation: u64,
        message: FrameMessage,
    ) -> Result<bool, String> {
        let valid = generation != 0
            && message.token > 0
            && message.token <= MAX_FRAME_MESSAGES
            && valid_frame_clone(&message.data)
            && message.target_origin.len() <= 4096
            && message.target.valid();
        if !valid {
            return Err("invalid frame message bounds".into());
        }
        if generation != self.generation || !self.active.load(Ordering::Acquire) {
            return if generation == self.stale_generation {
                Ok(false)
            } else {
                Err("invalid frame message document generation".into())
            };
        }
        let bytes = self.frame_message_bytes + message.data.len();
        if message.token != self.frame_message_token + 1 || bytes > MAX_FRAME_MESSAGE_TOTAL_BYTES {
            return Err("invalid frame message sequence or document budget".into());
        }
        self.frame_message_token = message.token;
        self.frame_message_bytes = bytes;
        self.frame_messages.push_back(message);
        Ok(true)
    }

    pub(crate) fn pop_frame_message(&mut self) -> Option<FrameMessage> {
        self.frame_messages.pop_front()
    }

    pub fn history(
        &mut self,
        generation: u64,
        request: &rook_protocol::HistoryRequest,
    ) -> Result<rook_protocol::HistoryDelivery, String> {
        if generation == 0
            || generation != self.generation
            || (!self.active.load(Ordering::Relaxed) && self.cookie_reset.is_none())
            || request.token != self.history_token + 1
            || request.token > 4096
            || request.previous != self.url
            || request.url.len() > 4096
            || !rook_protocol::can_rewrite_document_url(&self.url, &request.url)
            || !url::Url::parse(&request.url).is_ok_and(|u| u.as_str() == request.url)
        {
            return Err("invalid same-document history grant/generation/URL/credit".into());
        }
        // Preserve the existing grant; synthetic load must never acquire one.
        // Already-dispatched requests retain their original immutable Permit.
        if let Some(document) = &mut self.cookie_document {
            if document != &self.url {
                return Err("cookie/history document scope mismatch".into());
            }
            document.clone_from(&request.url);
        }
        self.url.clone_from(&request.url);
        self.history_token = request.token;
        Ok(rook_protocol::HistoryDelivery {
            generation,
            token: request.token,
        })
    }
    pub fn cookie_reset_after(&mut self, id: u64) {
        // Revoke resource IO immediately, but let an old-realm synchronous RPC
        // finish before Reset's FIFO reply. No successor Load is granted yet.
        let url = if self.active.load(Ordering::Relaxed) {
            std::mem::take(&mut self.url)
        } else {
            String::new()
        };
        self.invalidate();
        self.url = url;
        self.cookie_reset = Some(id);
    }
    pub fn document_url(&self) -> &str {
        &self.url
    }
    pub fn cookie_finish_reply(&mut self, id: u64, valid: bool) {
        let reset = self.cookie_reset == Some(id);
        if !valid || reset {
            // A poisoned/terminated realm cannot keep authorizing resources or
            // same-document URL changes after its final reply. In-flight work
            // retains this invalidated active flag; the next Load gets a new one.
            self.invalidate();
        }
        if reset || !valid {
            self.cookie_document = None;
            self.cookie_reset = None;
        }
    }
    pub fn cookie(
        &mut self,
        generation: u64,
        request: &rook_protocol::CookieRequest,
    ) -> Result<rook_protocol::CookieDelivery, String> {
        if generation != self.generation
            || generation == 0
            || request.token != self.cookie_token + 1
            || request.token > 4096
            || request.set.as_ref().is_some_and(|s| s.len() > 16 * 1024)
        {
            return Err("cookie request generation/credit/bound invalid".into());
        }
        let url = self
            .cookie_document
            .as_deref()
            .ok_or("cookie request has no document grant")?;
        let result = if let Some(value) = &request.set {
            self.cookies.document_set(url, value).map(|_| String::new())
        } else {
            self.cookies.document_get(url)
        };
        self.cookie_token = request.token;
        Ok(match result {
            Ok(value) => rook_protocol::CookieDelivery {
                generation,
                token: request.token,
                value: Some(value),
                error: None,
            },
            Err(_) => rook_protocol::CookieDelivery {
                generation,
                token: request.token,
                value: None,
                error: Some("Cookie operation failed".into()),
            },
        })
    }
    pub fn with_cookies(cookies: Arc<rook_net::CookieStore>) -> Self {
        Self {
            cookies,
            ..Default::default()
        }
    }
    pub fn begin(
        &mut self,
        url: &str,
        fetch_allowed: bool,
        stylesheet_policy: Option<StylesheetPolicy>,
    ) -> Result<u64, String> {
        self.invalidate();
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("worker document generation exhausted")?;
        self.url = url.into();
        self.cookie_document = None;
        self.cookie_token = 0;
        self.history_token = 0;
        self.frame_message_token = 0;
        self.frame_message_bytes = 0;
        self.cookie_reset = None;
        self.fetch_allowed = fetch_allowed;
        self.stylesheet_policy = stylesheet_policy.map(Arc::new);
        self.fetch_context = Arc::new(rook_net::FetchContext::default());
        self.fetch_upload_bytes = 0;
        self.fetch_bytes = Arc::new(AtomicUsize::new(0));
        self.style_bytes = Arc::new(AtomicUsize::new(0));
        self.script_bytes = Arc::new(AtomicUsize::new(0));
        self.image_bytes = Arc::new(AtomicUsize::new(0));
        self.active = Arc::new(AtomicBool::new(true));
        Ok(self.generation)
    }
    pub fn invalidate(&mut self) {
        self.active.store(false, Ordering::Relaxed);
        self.frame_messages.clear();
        if self.stale_generation != self.generation {
            self.stale_seen = std::mem::take(&mut self.seen);
            self.stale_fetch_seen = std::mem::take(&mut self.fetch_seen);
            self.stale_generation = self.generation;
            self.stale_cancels = self
                .fetch_cancels
                .iter()
                .filter_map(|(token, canceled)| canceled.load(Ordering::Relaxed).then_some(*token))
                .collect();
        } else {
            self.stale_seen.append(&mut self.seen);
            self.stale_fetch_seen.append(&mut self.fetch_seen);
        }
        self.fetch_cancels.clear();
        self.stylesheet_policy = None;
        self.url.clear();
    }
    pub fn cancel_fetch(&mut self, generation: u64, token: u64) -> Result<(), String> {
        if token == 0 || token > MAX_FETCH_REQUESTS as u64 {
            return Err("invalid fetch cancellation credit".into());
        }
        if generation != self.generation || !self.active.load(Ordering::Relaxed) {
            if generation == 0
                || generation != self.stale_generation
                || !self.stale_fetch_seen.contains(&token)
                || !self.stale_cancels.insert(token)
            {
                return Err("invalid/replayed stale fetch cancellation".into());
            }
            return Ok(());
        }
        let canceled = self
            .fetch_cancels
            .get(&token)
            .ok_or("unknown fetch cancellation")?;
        if canceled.swap(true, Ordering::Relaxed) {
            return Err("replayed fetch cancellation".into());
        }
        Ok(())
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    fn claim(
        &mut self,
        generation: u64,
        request: &ScriptRequest,
    ) -> Result<Option<Permit>, String> {
        request.validate_encoding_metadata()?;
        let style = request.kind == rook_protocol::ResourceKind::Stylesheet;
        let image = request.kind.binary();
        let mask = request.kind == rook_protocol::ResourceKind::Mask;
        let valid_token = if mask {
            (rook_protocol::MASK_TOKEN_START
                ..rook_protocol::MASK_TOKEN_START + rook_protocol::MAX_MASK_RESOURCES as u64)
                .contains(&request.token)
        } else if image {
            (rook_protocol::IMAGE_TOKEN_START
                ..rook_protocol::IMAGE_TOKEN_START + rook_protocol::MAX_IMAGE_RESOURCES as u64)
                .contains(&request.token)
        } else if style {
            (rook_protocol::STYLE_TOKEN_START
                ..rook_protocol::STYLE_TOKEN_START + rook_protocol::MAX_STYLE_RESOURCES as u64)
                .contains(&request.token)
        } else {
            request.token > 0 && request.token <= MAX_SCRIPT_RESOURCES as u64
        };
        if !valid_token
            || mask && request.cors != rook_protocol::CorsMode::Anonymous
            || image
                && (request.module
                    || request.module_kind != rook_protocol::ModuleKind::JavaScript
                    || request.integrity.is_some())
            || style
                && (request.module || request.module_kind != rook_protocol::ModuleKind::JavaScript)
            || request.url.len() > 4096
            || (request.module && request.cors == rook_protocol::CorsMode::None)
            || (!request.module && request.module_kind != rook_protocol::ModuleKind::JavaScript)
            || request
                .integrity
                .as_ref()
                .is_some_and(|v| v.len() > 64 * 1024)
        {
            return Err("script metadata size violation".into());
        }
        if generation != self.generation || !self.active.load(Ordering::Relaxed) {
            if generation == 0
                || generation != self.stale_generation
                || request.token == 0
                || !valid_token
                || self.stale_seen.len() >= rook_protocol::MAX_RESOURCES
                || !self.stale_seen.insert(request.token)
            {
                return Err("invalid/repeated obsolete script event".into());
            }
            return Ok(None);
        }
        if !(self.fetch_allowed || (style || mask) && self.stylesheet_policy.is_some()) {
            return Err("document policy forbids resource grant".into());
        }
        if request.token == 0
            || !valid_token
            || self.seen.len() >= rook_protocol::MAX_RESOURCES
            || !self.seen.insert(request.token)
        {
            return Err("broker script token/count violation".into());
        }
        Ok(Some(Permit {
            generation,
            cookies: self.cookies.clone(),
            cookie_authorized: !mask && self.cookie_document.is_some(),
            url: self.url.clone(),
            deadline: Instant::now() + Duration::from_secs(10),
            active: self.active.clone(),
            canceled: None,
            style_bytes: style.then(|| self.style_bytes.clone()),
            stylesheet_policy: if style || mask {
                self.stylesheet_policy.clone()
            } else {
                None
            },
            script_bytes: (!style && !image).then(|| self.script_bytes.clone()),
            image_bytes: image.then(|| self.image_bytes.clone()),
            network_log: self.network_log.clone(),
            request_policy: self.request_policy.clone(),
        }))
    }
}
enum NetworkRequest {
    Script(ScriptRequest),
    Fetch(
        FetchRequest,
        Arc<AtomicUsize>,
        bool,
        Arc<rook_net::FetchContext>,
    ),
}
struct Job {
    permit: Permit,
    request: NetworkRequest,
    writer: crate::wire::Sender,
    exceeded: Arc<AtomicBool>,
}
pub struct Service {
    queue: OnceLock<mpsc::SyncSender<Job>>,
    broker: Arc<rook_net::Broker>,
    pub(crate) frame_prefetches: Arc<AtomicUsize>,
    pub(crate) worker_rss: Arc<crate::resource_guard::WorkerRssPool>,
    pub(crate) frame_message_wake: crate::wait_wake::WaitWake,
}
impl Service {
    pub fn new(broker: rook_net::Broker) -> Arc<Self> {
        Arc::new(Self {
            queue: OnceLock::new(),
            broker: Arc::new(broker),
            frame_prefetches: Arc::default(),
            worker_rss: Arc::default(),
            frame_message_wake: Default::default(),
        })
    }
    pub fn session_broker(&self, cookies: Arc<rook_net::CookieStore>) -> rook_net::Broker {
        self.broker.with_cookie_store(cookies, true, None)
    }
    pub fn policy(&self) -> &rook_net::Policy {
        self.broker.policy()
    }
    pub fn pool_started(&self) -> bool {
        self.queue.get().is_some()
    }
    fn queue(&self) -> &mpsc::SyncSender<Job> {
        self.queue.get_or_init(|| {
            let (queue, jobs) = mpsc::sync_channel::<Job>(64);
            let jobs = Arc::new(Mutex::new(jobs));
            for _ in 0..2 {
                let jobs = jobs.clone();
                let broker = self.broker.clone();
                std::thread::spawn(move || {
                    loop {
                        let job = match jobs.lock() {
                            Ok(jobs) => match jobs.recv() {
                                Ok(job) => job,
                                Err(_) => return,
                            },
                            Err(_) => return,
                        };
                        if !job.permit.is_active() {
                            continue;
                        }
                        run_job(&broker, job);
                    }
                });
            }
            queue
        })
    }
    pub fn submit(
        &self,
        scope: &Arc<Mutex<Scope>>,
        generation: u64,
        request: ScriptRequest,
        writer: &crate::wire::Sender,
        exceeded: &Arc<AtomicBool>,
    ) {
        let permit = match scope
            .lock()
            .map_err(|_| ())
            .and_then(|mut scope| scope.claim(generation, &request).map_err(|_| ()))
        {
            Ok(Some(permit)) => permit,
            Ok(None) => return,
            Err(_) => {
                exceeded.store(true, Ordering::Relaxed);
                return;
            }
        };
        let job = Job {
            permit,
            request: NetworkRequest::Script(request),
            writer: writer.clone(),
            exceeded: exceeded.clone(),
        };
        if let Err(error) = self.queue().try_send(job) {
            let job = match error {
                mpsc::TrySendError::Full(job) | mpsc::TrySendError::Disconnected(job) => job,
            };
            deliver(
                writer,
                exceeded,
                generation,
                ResourceReply {
                    encoding: None,
                    image: None,
                    token: match job.request {
                        NetworkRequest::Script(r) => r.token,
                        NetworkRequest::Fetch(r, _, _, _) => r.token,
                    },
                    source: None,
                    url: None,
                    error: Some("broker script queue full/closed".into()),
                },
                None,
            );
        }
    }
    pub fn submit_fetch(
        &self,
        scope: &Arc<Mutex<Scope>>,
        generation: u64,
        request: FetchRequest,
        writer: &crate::wire::Sender,
        exceeded: &Arc<AtomicBool>,
    ) {
        let admitted = (|| -> Result<Option<Job>, String> {
            request.validate()?;
            let mut scope = scope.lock().map_err(|_| "document scope poisoned")?;
            if generation != scope.generation || !scope.active.load(Ordering::Relaxed) {
                if generation == 0
                    || generation != scope.stale_generation
                    || !scope.stale_fetch_seen.insert(request.token)
                {
                    return Err("invalid/replayed stale fetch event".into());
                }
                return Ok(None);
            }
            if scope.fetch_seen.len() >= MAX_FETCH_REQUESTS
                || !scope.fetch_seen.insert(request.token)
            {
                return Err("fetch credit/replay violation".into());
            }
            let upload = request.body.as_ref().map_or(0, Vec::len);
            let total = scope
                .fetch_upload_bytes
                .checked_add(upload)
                .ok_or("fetch upload overflow")?;
            if total > MAX_FETCH_TOTAL_BYTES {
                return Err("fetch document prepared body budget exceeded".into());
            }
            scope.fetch_upload_bytes = total;
            let canceled = Arc::new(AtomicBool::new(false));
            scope.fetch_cancels.insert(request.token, canceled.clone());
            Ok(Some(Job {
                permit: Permit {
                    generation,
                    cookies: scope.cookies.clone(),
                    cookie_authorized: scope.cookie_document.is_some(),
                    url: scope.url.clone(),
                    deadline: Instant::now() + Duration::from_secs(10),
                    active: scope.active.clone(),
                    canceled: Some(canceled),
                    style_bytes: None,
                    stylesheet_policy: None,
                    script_bytes: None,
                    image_bytes: None,
                    network_log: scope.network_log.clone(),
                    request_policy: scope.request_policy.clone(),
                },
                request: NetworkRequest::Fetch(
                    request,
                    scope.fetch_bytes.clone(),
                    scope.fetch_allowed,
                    scope.fetch_context.clone(),
                ),
                writer: writer.clone(),
                exceeded: exceeded.clone(),
            }))
        })();
        match admitted {
            Ok(Some(job)) => {
                if let Err(error) = self.queue().try_send(job) {
                    let job = match error {
                        mpsc::TrySendError::Full(job) | mpsc::TrySendError::Disconnected(job) => {
                            job
                        }
                    };
                    if let NetworkRequest::Fetch(request, _, _, _) = job.request {
                        send_fetch(
                            writer,
                            exceeded,
                            generation,
                            FetchReply {
                                token: request.token,
                                response: None,
                                error: Some("fetch queue full/closed".into()),
                            },
                        );
                    }
                }
            }
            Ok(None) => {}
            Err(_) => exceeded.store(true, Ordering::Relaxed),
        }
    }
    pub fn blocking(
        &self,
        scope: &Arc<Mutex<Scope>>,
        request: &ScriptRequest,
        budget: Duration,
    ) -> Result<ResourceReply, String> {
        let mut permit = {
            let mut scope = scope.lock().map_err(|_| "document scope poisoned")?;
            let generation = scope.generation();
            scope
                .claim(generation, request)?
                .ok_or("inactive document scope")?
        };
        permit.deadline = permit.deadline.min(Instant::now() + budget);
        let reply = fetch(&self.broker, request, &permit);
        if !permit.active.load(Ordering::Relaxed) {
            return Err("document canceled during resource fetch".into());
        }
        Ok(reply)
    }
}
fn run_job(broker: &rook_net::Broker, job: Job) {
    let broker = broker.with_cookie_store(
        job.permit.cookies.clone(),
        job.permit.cookie_authorized,
        Some(job.permit.active.clone()),
    );
    let broker = &broker;
    match job.request {
        NetworkRequest::Script(request) => {
            let reply = fetch(broker, &request, &job.permit);
            if job.permit.is_active() {
                deliver(
                    &job.writer,
                    &job.exceeded,
                    job.permit.generation,
                    reply,
                    Some(&job.permit),
                );
            }
        }
        NetworkRequest::Fetch(request, bytes, allowed, context) => {
            let started = Instant::now();
            let blocked_reason = job
                .permit
                .request_policy
                .lock()
                .ok()
                .and_then(|p| p.should_block("fetch", &request.url));
            let outcome = if let Some(reason) = blocked_reason {
                Err(reason.to_owned())
            } else if !allowed {
                Err("fetch blocked by conservative CSP policy".into())
            } else if bytes.load(Ordering::Relaxed) >= MAX_FETCH_TOTAL_BYTES {
                Err("fetch document body budget exceeded".into())
            } else {
                broker.fetch_api_scoped(
                    &request,
                    &job.permit.url,
                    job.permit
                        .deadline
                        .saturating_duration_since(Instant::now()),
                    &context,
                    &|| job.permit.is_active(),
                )
            };
            let outcome = outcome.and_then(|response| {
                let size = response.body.as_ref().map_or(0, Vec::len);
                if bytes
                    .fetch_add(size, Ordering::Relaxed)
                    .saturating_add(size)
                    > MAX_FETCH_TOTAL_BYTES
                {
                    Err("fetch document body budget exceeded".into())
                } else {
                    Ok(response)
                }
            });
            let elapsed_ms = started.elapsed().as_millis() as u64;
            match &outcome {
                Ok(resp) => push_network_log(
                    &job.permit.network_log,
                    NetworkLogEntry {
                        method: request.method.clone(),
                        url: request.url.clone(),
                        resource_type: "fetch".into(),
                        status: Some(resp.status),
                        bytes: resp.body.as_ref().map_or(0, Vec::len),
                        duration_ms: elapsed_ms,
                        blocked: false,
                        error: None,
                    },
                ),
                Err(err) => push_network_log(
                    &job.permit.network_log,
                    NetworkLogEntry {
                        method: request.method.clone(),
                        url: request.url.clone(),
                        resource_type: "fetch".into(),
                        status: None,
                        bytes: 0,
                        duration_ms: elapsed_ms,
                        blocked: blocked_reason.is_some(),
                        error: Some(err.chars().take(256).collect()),
                    },
                ),
            }
            let reply = match outcome {
                Ok(response) => FetchReply {
                    token: request.token,
                    response: Some(response),
                    error: None,
                },
                Err(_) => FetchReply {
                    token: request.token,
                    response: None,
                    error: Some("Failed to fetch".into()),
                },
            };
            if job.permit.is_active() {
                send_fetch(&job.writer, &job.exceeded, job.permit.generation, reply);
            }
        }
    }
}
fn send_fetch(
    writer: &crate::wire::Sender,
    exceeded: &Arc<AtomicBool>,
    generation: u64,
    reply: FetchReply,
) {
    let command = WorkerCommand::DeliverFetch { generation, reply };
    match serde_json::to_vec(&rook_protocol::WorkerInput { id: None, command }) {
        Ok(mut bytes) if bytes.len() < rook_protocol::MAX_REQUEST_BYTES => {
            bytes.push(b'\n');
            if writer.try_send(bytes).is_err() {
                exceeded.store(true, Ordering::Relaxed);
            }
        }
        _ => exceeded.store(true, Ordering::Relaxed),
    }
}
fn fetch(broker: &rook_net::Broker, request: &ScriptRequest, permit: &Permit) -> ResourceReply {
    let started = Instant::now();
    let rtype = match request.kind {
        rook_protocol::ResourceKind::Script => "script",
        rook_protocol::ResourceKind::Stylesheet => "stylesheet",
        rook_protocol::ResourceKind::Image => "image",
        rook_protocol::ResourceKind::Mask => "mask",
    };
    if let Some(reason) = permit
        .request_policy
        .lock()
        .ok()
        .and_then(|p| p.should_block(rtype, &request.url))
    {
        push_network_log(
            &permit.network_log,
            NetworkLogEntry {
                method: "GET".into(),
                url: request.url.clone(),
                resource_type: rtype.into(),
                status: None,
                bytes: 0,
                duration_ms: 0,
                blocked: true,
                error: Some(reason.to_owned()),
            },
        );
        return ResourceReply {
            encoding: None,
            token: request.token,
            image: None,
            source: None,
            error: Some(reason.to_owned()),
            url: None,
        };
    }
    let reply = fetch_uncached(broker, request, permit);
    let size = reply
        .source
        .as_ref()
        .map_or(0, String::len)
        .saturating_add(reply.image.as_ref().map_or(0, |img| img.bytes));
    push_network_log(
        &permit.network_log,
        NetworkLogEntry {
            method: "GET".into(),
            url: reply.url.clone().unwrap_or_else(|| request.url.clone()),
            resource_type: rtype.into(),
            status: reply.error.is_none().then_some(200),
            bytes: size,
            duration_ms: started.elapsed().as_millis() as u64,
            blocked: false,
            error: reply.error.as_ref().map(|e| e.chars().take(256).collect()),
        },
    );
    reply
}

pub fn validate_request_policy(
    block_resource_types: Vec<String>,
    block_url_patterns: Vec<String>,
) -> Result<RequestPolicy, String> {
    if block_url_patterns.len() > MAX_BLOCK_PATTERNS {
        return Err("at most 32 URL block patterns allowed".into());
    }
    let mut types = BTreeSet::new();
    for t in block_resource_types {
        let norm = t.trim().to_ascii_lowercase();
        if !matches!(
            norm.as_str(),
            "script" | "stylesheet" | "image" | "mask" | "fetch"
        ) {
            return Err(format!("unsupported block resource type: {t}"));
        }
        types.insert(norm);
    }
    let mut patterns = Vec::with_capacity(block_url_patterns.len());
    for pat in block_url_patterns {
        if pat.is_empty() || pat.len() > 256 {
            return Err("URL block pattern must be 1..256 bytes".into());
        }
        patterns.push(pat);
    }
    Ok(RequestPolicy {
        block_resource_types: types,
        block_url_patterns: patterns,
    })
}

fn fetch_uncached(
    broker: &rook_net::Broker,
    request: &ScriptRequest,
    permit: &Permit,
) -> ResourceReply {
    let broker = broker.with_cookie_store(
        permit.cookies.clone(),
        permit.cookie_authorized,
        Some(permit.active.clone()),
    );
    if request.kind.binary() {
        let outcome = if permit
            .image_bytes
            .as_ref()
            .is_some_and(|n| n.load(Ordering::Relaxed) >= rook_protocol::MAX_IMAGE_TOTAL_BYTES)
        {
            Err("broker image body budget exceeded".into())
        } else {
            broker.fetch_image_source(
                request,
                &permit.url,
                permit.deadline.saturating_duration_since(Instant::now()),
                permit.stylesheet_policy.clone(),
            )
        };
        let outcome = outcome.and_then(|(image, url)| {
            if permit.image_bytes.as_ref().is_some_and(|n| {
                n.fetch_add(image.bytes, Ordering::Relaxed)
                    .saturating_add(image.bytes)
                    > rook_protocol::MAX_IMAGE_TOTAL_BYTES
            }) {
                Err("broker image body budget exceeded".into())
            } else {
                Ok((image, url))
            }
        });
        return match outcome {
            Ok((image, url)) => ResourceReply {
                encoding: None,
                token: request.token,
                image: Some(image),
                source: None,
                error: None,
                url: Some(url),
            },
            Err(error) => ResourceReply {
                encoding: None,
                token: request.token,
                image: None,
                source: None,
                error: Some(error.chars().take(512).collect()),
                url: None,
            },
        };
    }
    let budget = permit.deadline.saturating_duration_since(Instant::now());
    let outcome = if permit
        .script_bytes
        .as_ref()
        .is_some_and(|n| n.load(Ordering::Relaxed) >= rook_protocol::MAX_PAGE_SCRIPT_BYTES)
    {
        Err("broker script source budget exceeded".into())
    } else if permit
        .style_bytes
        .as_ref()
        .is_some_and(|n| n.load(Ordering::Relaxed) >= rook_protocol::MAX_STYLE_TOTAL_BYTES)
    {
        Err("broker stylesheet source budget exceeded".into())
    } else if let Some(policy) = &permit.stylesheet_policy {
        broker.fetch_stylesheet_with_policy(request, &permit.url, budget, policy.clone())
    } else {
        broker.fetch_text_resource(request, &permit.url, budget)
    };
    let outcome = outcome.and_then(|resource| {
        if let Some(bytes) = &permit.script_bytes
            && bytes
                .fetch_add(resource.source.len(), Ordering::Relaxed)
                .saturating_add(resource.source.len())
                > rook_protocol::MAX_PAGE_SCRIPT_BYTES
        {
            return Err("broker script source budget exceeded".into());
        }
        if let Some(bytes) = &permit.style_bytes
            && bytes
                .fetch_add(resource.source.len(), Ordering::Relaxed)
                .saturating_add(resource.source.len())
                > rook_protocol::MAX_STYLE_TOTAL_BYTES
        {
            Err("broker stylesheet source budget exceeded".into())
        } else {
            Ok(resource)
        }
    });
    let (source, url, encoding, error) = match outcome {
        Ok(resource) => (
            Some(resource.source),
            Some(resource.url),
            (request.kind == rook_protocol::ResourceKind::Stylesheet).then_some(resource.encoding),
            None,
        ),
        Err(error) => (None, None, None, Some(error.chars().take(512).collect())),
    };
    ResourceReply {
        encoding,
        image: None,
        token: request.token,
        source,
        url,
        error,
    }
}
fn deliver(
    writer: &crate::wire::Sender,
    exceeded: &Arc<AtomicBool>,
    generation: u64,
    reply: ResourceReply,
    permit: Option<&Permit>,
) {
    let deadline = permit.map_or_else(
        || Instant::now() + Duration::from_millis(rook_protocol::WORKER_TIMEOUT_MS),
        |p| p.deadline,
    );
    let active = permit.map(|p| p.active.as_ref());
    let is_active = || active.is_none_or(|a| a.load(Ordering::Relaxed));
    if !is_active() {
        return;
    }
    let token = reply.token;
    let failure = reply.error.is_some() && reply.source.is_none() && reply.image.is_none();
    let mut sent_bulk = false;
    let mut expired_before_send = false;
    let mut result = rook_protocol::emit_worker_input(
        rook_protocol::WorkerInput {
            id: None,
            command: WorkerCommand::Deliver { generation, reply },
        },
        |bytes, bulk| {
            // A bodyless error resolves an existing resource request. It must
            // reach the worker even when the network permit has expired.
            if !bulk || failure {
                return writer.try_send(bytes);
            }
            writer
                .bulk(bytes, deadline, active)
                .inspect(|_| {
                    sent_bulk = true;
                })
                .map_err(|error| {
                    expired_before_send = !sent_bulk && error == crate::wire::BulkError::Deadline;
                    error.into()
                })
        },
    );
    if expired_before_send && is_active() {
        // No fragment entered the queue. A partially sent transfer must still
        // fail closed instead of completing the token a second way.
        result = rook_protocol::emit_worker_input(
            rook_protocol::WorkerInput {
                id: None,
                command: WorkerCommand::Deliver {
                    generation,
                    reply: ResourceReply {
                        token,
                        source: None,
                        image: None,
                        url: None,
                        encoding: None,
                        error: Some(crate::wire::BulkError::Deadline.into()),
                    },
                },
            },
            |bytes, _| writer.try_send(bytes),
        );
    }
    if result.is_err() && is_active() {
        exceeded.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_message_queue_rejects_replays_and_clears_at_document_reset() {
        let mut scope = Scope::default();
        let message = |token| FrameMessage {
            token,
            target: rook_protocol::FrameMessagePeer::Ancestor { levels: 1 },
            target_origin: "*".into(),
            data: r#"{"root":{"kind":"null"},"nodes":[]}"#.into(),
        };
        let original = scope.begin("https://a.example/", true, None).unwrap();
        assert!(scope.queue_frame_message(original, message(2)).is_err());
        assert!(scope.queue_frame_message(original, message(1)).unwrap());
        assert!(scope.queue_frame_message(original, message(1)).is_err());
        let current = scope.begin("https://b.example/", true, None).unwrap();
        assert!(scope.pop_frame_message().is_none());
        assert!(!scope.queue_frame_message(original, message(2)).unwrap());
        let mut malformed = message(1);
        malformed.data = r#"{"root":{"kind":"ref","value":5},"nodes":[]}"#.into();
        assert!(scope.queue_frame_message(current, malformed).is_err());
        assert!(scope.queue_frame_message(current, message(1)).unwrap());
        assert_eq!(scope.pop_frame_message().unwrap().token, 1);
    }

    fn request(token: u64) -> ScriptRequest {
        ScriptRequest {
            fallback_encoding: None,
            kind: rook_protocol::ResourceKind::Script,
            token,
            url: "https://example.org/script.js".into(),
            cors: rook_protocol::CorsMode::None,
            integrity: None,
            module: false,
            module_kind: rook_protocol::ModuleKind::JavaScript,
        }
    }

    #[test]
    fn expired_async_resources_complete_with_a_bodyless_error() {
        let mut scope = Scope::default();
        let generation = scope.begin("https://example.org/", true, None).unwrap();
        for (token, error) in [(1, Some("network deadline exceeded".to_owned())), (2, None)] {
            let mut permit = scope.claim(generation, &request(token)).unwrap().unwrap();
            permit.deadline = Instant::now();
            let reply = ResourceReply {
                token,
                source: error.is_none().then(|| " ".repeat(64 * 1024)),
                image: None,
                url: error
                    .is_none()
                    .then(|| "https://example.org/script.js".into()),
                encoding: None,
                error,
            };
            let (tx, rx) = crate::wire::channel(2);
            let exceeded = Arc::new(AtomicBool::new(false));
            deliver(&tx, &exceeded, generation, reply, Some(&permit));
            assert!(!exceeded.load(Ordering::Relaxed));
            drop(tx);
            let frame: rook_protocol::WorkerInput =
                serde_json::from_slice(&rx.recv().unwrap().bytes).unwrap();
            let WorkerCommand::Deliver {
                generation: g,
                reply,
            } = frame.command
            else {
                panic!("expected a complete resource failure");
            };
            assert_eq!(g, generation);
            assert_eq!(reply.token, token);
            assert!(reply.source.is_none() && reply.image.is_none() && reply.url.is_none());
            assert_eq!(
                reply.error.as_deref(),
                Some(if token == 1 {
                    "network deadline exceeded"
                } else {
                    "resource transfer deadline exceeded"
                })
            );
            assert!(rx.recv().is_err());
        }
    }

    #[test]
    fn expired_partial_transfer_still_fails_closed() {
        let mut scope = Scope::default();
        let generation = scope.begin("https://example.org/", true, None).unwrap();
        let mut permit = scope.claim(generation, &request(1)).unwrap().unwrap();
        let (tx, rx) = crate::wire::channel(1);
        let exceeded = Arc::new(AtomicBool::new(false));
        let reply = ResourceReply {
            token: 1,
            source: Some(" ".repeat(64 * 1024)),
            image: None,
            url: Some("https://example.org/script.js".into()),
            encoding: None,
            error: None,
        };
        permit.deadline = Instant::now() + Duration::from_millis(250);
        deliver(&tx, &exceeded, generation, reply, Some(&permit));
        assert!(exceeded.load(Ordering::Relaxed));
        drop(tx);
        let frame: rook_protocol::WorkerInput =
            serde_json::from_slice(&rx.recv().unwrap().bytes).unwrap();
        assert!(matches!(frame.command, WorkerCommand::SourceStart { .. }));
        assert!(rx.recv().is_err());
    }

    #[test]
    fn encoding_metadata_cannot_expand_typed_grants_or_spend_invalid_credits() {
        let mut scope = Scope::default();
        let generation = scope.begin("https://origin.example/", true, None).unwrap();
        let mut script = request(1);
        for label in ["", "UTF-8\r\nX: yes", &"x".repeat(64)] {
            script.fallback_encoding = Some(label.into());
            assert!(scope.claim(generation, &script).is_err());
        }
        script.fallback_encoding = Some("windows-1251".into());
        assert!(scope.claim(generation, &script).unwrap().is_some());
        let mut module = request(2);
        module.module = true;
        module.cors = rook_protocol::CorsMode::Anonymous;
        module.fallback_encoding = Some("UTF-8".into());
        assert!(scope.claim(generation, &module).is_err());
        module.fallback_encoding = None;
        assert!(scope.claim(generation, &module).unwrap().is_some());
        let mut image = request(rook_protocol::IMAGE_TOKEN_START);
        image.kind = rook_protocol::ResourceKind::Image;
        image.fallback_encoding = Some("UTF-8".into());
        assert!(scope.claim(generation, &image).is_err());
        image.fallback_encoding = None;
        assert!(scope.claim(generation, &image).unwrap().is_some());
    }
    #[test]
    fn scope_keeps_trusted_origin_and_rejects_replays_and_future_generations() {
        let mut scope = Scope::default();
        let first = scope.begin("https://origin.example/", true, None).unwrap();
        let permit = scope.claim(first, &request(1)).unwrap().unwrap();
        assert_eq!(permit.url, "https://origin.example/");
        assert!(scope.claim(first, &request(1)).is_err());
        let next = scope.begin("https://new.example/", true, None).unwrap();
        assert!(!permit.active.load(Ordering::Relaxed));
        assert!(scope.claim(first, &request(2)).unwrap().is_none());
        assert!(scope.claim(first, &request(2)).is_err());
        assert!(scope.claim(next + 1, &request(3)).is_err());
        assert!(scope.claim(next, &request(17)).is_err());
        scope.invalidate();
        scope.invalidate();
        assert!(scope.claim(first, &request(4)).is_err());
    }
    #[test]
    fn stylesheet_credits_are_typed_separate_bounded_and_policy_checked() {
        let mut scope = Scope::default();
        let generation = scope.begin("https://origin.example/", true, None).unwrap();
        for token in 1..=16 {
            assert!(scope.claim(generation, &request(token)).unwrap().is_some());
        }
        let first = rook_protocol::STYLE_TOKEN_START;
        let end = first + rook_protocol::MAX_STYLE_RESOURCES as u64;
        for token in first..end {
            let mut css = request(token);
            css.kind = rook_protocol::ResourceKind::Stylesheet;
            assert!(scope.claim(generation, &css).unwrap().is_some());
            assert!(scope.claim(generation, &css).is_err());
        }
        let mut css = request(end);
        css.kind = rook_protocol::ResourceKind::Stylesheet;
        assert!(scope.claim(generation, &css).is_err());
        let generation = scope.begin("https://origin.example/", true, None).unwrap();
        css.token = first;
        css.module = true;
        assert!(scope.claim(generation, &css).is_err());
        css.module = false;
        css.module_kind = rook_protocol::ModuleKind::Json;
        assert!(scope.claim(generation, &css).is_err());
        css.module_kind = rook_protocol::ModuleKind::JavaScript;
        assert!(scope.claim(generation, &css).unwrap().is_some());
        let generation = scope.begin("https://origin.example/", false, None).unwrap();
        assert!(scope.claim(generation, &css).is_err());
        assert!(serde_json::from_value::<ScriptRequest>(serde_json::json!({"kind":"owned-forged","token":17,"url":"https://example.com/","cors":"none","integrity":null})).is_err());
    }
    #[test]
    fn response_css_policy_grants_only_stylesheet_credits_and_retires_on_navigation() {
        let mut scope = Scope::default();
        let policy = StylesheetPolicy::from_response_headers([b"style-src 'self'".as_slice()]);
        let generation = scope
            .begin("https://origin.example/", false, Some(policy))
            .unwrap();
        let mut css = request(rook_protocol::STYLE_TOKEN_START);
        css.kind = rook_protocol::ResourceKind::Stylesheet;
        let permit = scope.claim(generation, &css).unwrap().unwrap();
        assert!(permit.stylesheet_policy.is_some());
        assert!(scope.claim(generation, &request(1)).is_err());
        let mut image = request(rook_protocol::IMAGE_TOKEN_START);
        image.kind = rook_protocol::ResourceKind::Image;
        assert!(scope.claim(generation, &image).is_err());

        let next = scope.begin("https://new.example/", false, None).unwrap();
        assert!(!permit.is_active());
        assert!(scope.claim(next, &css).is_err());
    }

    #[test]
    fn mask_credits_are_anonymous_typed_and_do_not_share_script_or_cookie_authority() {
        let mut scope = Scope::default();
        let policy = StylesheetPolicy::from_response_headers([
            b"script-src 'none'; img-src 'self'".as_slice(),
        ]);
        let generation = scope
            .begin("https://origin.example/", false, Some(policy))
            .unwrap();
        scope.cookie_document = Some("https://origin.example/".into());
        let token = rook_protocol::MASK_TOKEN_START;
        let mut mask = request(token);
        mask.kind = rook_protocol::ResourceKind::Mask;
        assert!(scope.claim(generation, &mask).is_err());
        mask.cors = rook_protocol::CorsMode::Credentials;
        assert!(scope.claim(generation, &mask).is_err());
        mask.cors = rook_protocol::CorsMode::Anonymous;
        mask.token = rook_protocol::IMAGE_TOKEN_START;
        assert!(scope.claim(generation, &mask).is_err());
        mask.token = token;
        let permit = scope.claim(generation, &mask).unwrap().unwrap();
        assert!(!permit.cookie_authorized);
        assert!(permit.image_bytes.is_some() && permit.script_bytes.is_none());
        assert!(permit.stylesheet_policy.unwrap().access().mask_images);
        assert!(scope.claim(generation, &mask).is_err());
        let next = scope
            .begin("https://origin.example/next", false, None)
            .unwrap();
        assert!(scope.claim(next, &mask).is_err());
    }

    #[test]
    fn image_credits_cannot_be_scripts_styles_or_modules() {
        let mut scope = Scope::default();
        let generation = scope.begin("https://origin.example/", true, None).unwrap();
        let first = rook_protocol::IMAGE_TOKEN_START;
        let end = first + rook_protocol::MAX_IMAGE_RESOURCES as u64;
        for token in first..end {
            assert!(scope.claim(generation, &request(token)).is_err());
            let mut r = request(token);
            r.kind = rook_protocol::ResourceKind::Image;
            let p = scope.claim(generation, &r).unwrap().unwrap();
            assert!(p.image_bytes.is_some() && p.style_bytes.is_none());
            assert!(scope.claim(generation, &r).is_err());
        }
        let next = scope
            .begin("https://origin.example/next", true, None)
            .unwrap();
        let mut r = request(first);
        r.kind = rook_protocol::ResourceKind::Image;
        r.module = true;
        assert!(scope.claim(next, &r).is_err());
        r.module = false;
        r.integrity = Some("sha256-forged".into());
        assert!(scope.claim(next, &r).is_err());
        r.integrity = None;
        r.token = first - 1;
        assert!(scope.claim(next, &r).is_err());
        r.token = end;
        assert!(scope.claim(next, &r).is_err());
        r.token = first;
        assert!(scope.claim(generation, &r).is_err());
        assert!(scope.claim(next, &r).unwrap().is_some());
        let denied = scope.begin("https://origin.example/", false, None).unwrap();
        assert!(scope.claim(denied, &r).is_err());
    }
    #[test]
    fn fetch_cancellation_is_bounded_generation_scoped_and_not_replayable() {
        let mut scope = Scope::default();
        let first = scope.begin("https://first.example/", true, None).unwrap();
        scope.fetch_seen.insert(1);
        let canceled = Arc::new(AtomicBool::new(false));
        scope.fetch_cancels.insert(1, canceled.clone());
        assert!(scope.cancel_fetch(first, 0).is_err());
        assert!(scope.cancel_fetch(first, 17).is_err());
        assert!(scope.cancel_fetch(first, 2).is_err());
        scope.cancel_fetch(first, 1).unwrap();
        assert!(canceled.load(Ordering::Relaxed));
        assert!(scope.cancel_fetch(first, 1).is_err());
        let second = scope.begin("https://second.example/", true, None).unwrap();
        assert!(scope.cancel_fetch(first, 1).is_err());
        assert!(scope.cancel_fetch(second, 1).is_err());
        scope.stale_fetch_seen.insert(2);
        scope.cancel_fetch(first, 2).unwrap();
        assert!(scope.cancel_fetch(first, 2).is_err());
        assert!(scope.cancel_fetch(second + 1, 1).is_err());
    }
    #[test]
    fn document_begin_replaces_fetch_cache_and_upload_budget() {
        let mut scope = Scope::default();
        scope.begin("https://source.example/", true, None).unwrap();
        let first = scope.fetch_context.clone();
        scope.fetch_upload_bytes = MAX_FETCH_TOTAL_BYTES;
        scope
            .begin("https://source.example/next", true, None)
            .unwrap();
        assert!(!Arc::ptr_eq(&first, &scope.fetch_context));
        assert_eq!(scope.fetch_upload_bytes, 0);
        let mut other = Scope::default();
        other.begin("https://source.example/", true, None).unwrap();
        assert!(!Arc::ptr_eq(&scope.fetch_context, &other.fetch_context));
    }
    #[test]
    fn script_grants_recheck_header_policy_and_module_cors() {
        let mut scope = Scope::default();
        let generation = scope.begin("https://source.example/", false, None).unwrap();
        assert!(scope.claim(generation, &request(1)).is_err());
        let generation = scope.begin("https://source.example/", true, None).unwrap();
        let mut module = request(1);
        module.module = true;
        assert!(scope.claim(generation, &module).is_err());
        let mut forged = request(2);
        forged.module_kind = rook_protocol::ModuleKind::Json;
        assert!(scope.claim(generation, &forged).is_err());
        module.cors = rook_protocol::CorsMode::Anonymous;
        assert!(scope.claim(generation, &module).unwrap().is_some());
    }
    #[test]
    fn cookie_requests_are_native_url_scoped_credit_checked_and_reset_revoked() {
        let mut scope = Scope::default();
        let generation = scope
            .begin("https://a.example/account/", true, None)
            .unwrap();
        let request = rook_protocol::CookieRequest {
            token: 1,
            set: Some("name=owned; Path=/".into()),
        };
        assert!(scope.cookie(generation, &request).is_err());
        scope.cookie_document = Some("https://a.example/account/".into());
        assert!(scope.cookie(generation + 1, &request).is_err());
        scope.cookie(generation, &request).unwrap();
        assert!(scope.cookie(generation, &request).is_err());
        scope.invalidate();
        scope.cookie_reset_after(42);
        assert_eq!(
            scope
                .cookie(
                    generation,
                    &rook_protocol::CookieRequest {
                        token: 2,
                        set: None
                    }
                )
                .unwrap()
                .value
                .as_deref(),
            Some("name=owned")
        );
        scope.cookie_finish_reply(41, true);
        assert!(scope.cookie_document.is_some());
        scope.cookie_finish_reply(42, true);
        assert!(
            scope
                .cookie(
                    generation,
                    &rook_protocol::CookieRequest {
                        token: 3,
                        set: None
                    }
                )
                .is_err()
        );
        let next = scope.begin("https://b.example/", true, None).unwrap();
        scope.cookie_document = Some("https://b.example/".into());
        assert_eq!(
            scope
                .cookie(
                    next,
                    &rook_protocol::CookieRequest {
                        token: 1,
                        set: None
                    }
                )
                .unwrap()
                .value
                .as_deref(),
            Some("")
        );
        let next = scope.begin("https://a.example/", true, None).unwrap();
        scope.cookie_document = Some("https://a.example/".into());
        assert_eq!(
            scope
                .cookie(
                    next,
                    &rook_protocol::CookieRequest {
                        token: 1,
                        set: None
                    }
                )
                .unwrap()
                .value
                .as_deref(),
            Some("name=owned")
        );
        scope.cookie_finish_reply(99, false);
        assert!(scope.cookie_document.is_none());
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;
    use rook_protocol::{CookieRequest, HistoryRequest};
    #[test]
    fn reset_drains_only_synchronous_metadata_before_fifo_reply() {
        let mut scope = Scope::default();
        let generation = scope.begin("https://a.test/start", true, None).unwrap();
        scope.cookie_document = Some("https://a.test/start".into());
        let old_active = scope.active.clone();
        scope.cookie_reset_after(5);
        assert!(!old_active.load(Ordering::Relaxed));
        assert!(!scope.active.load(Ordering::Relaxed));
        scope
            .history(
                generation,
                &HistoryRequest {
                    token: 1,
                    previous: "https://a.test/start".into(),
                    url: "https://a.test/drained".into(),
                },
            )
            .unwrap();
        assert!(!scope.active.load(Ordering::Relaxed));
        assert_eq!(
            scope.cookie_document.as_deref(),
            Some("https://a.test/drained")
        );
        // Even a malformed worker's valid=true cannot extend the Reset lease.
        scope.cookie_finish_reply(5, true);
        assert!(scope.cookie_document.is_none());
        assert!(scope.url.is_empty());
        assert!(
            scope
                .history(
                    generation,
                    &HistoryRequest {
                        token: 2,
                        previous: "https://a.test/drained".into(),
                        url: "https://a.test/late".into()
                    }
                )
                .is_err()
        );
    }
    #[test]
    fn invalid_realm_reply_revokes_same_document_history_scope() {
        let mut scope = Scope::default();
        let generation = scope.begin("https://a.test/start", true, None).unwrap();
        scope.cookie_finish_reply(1, false);
        assert!(
            scope
                .history(
                    generation,
                    &HistoryRequest {
                        token: 1,
                        previous: "https://a.test/start".into(),
                        url: "https://a.test/stale".into()
                    }
                )
                .is_err()
        );
        assert!(!scope.active.load(Ordering::Relaxed));
        assert!(scope.url.is_empty());
    }
    #[test]
    fn same_document_commit_updates_existing_cookie_path_without_grant_creation() {
        let mut scope = Scope::default();
        let generation = scope.begin("https://a.test/start", true, None).unwrap();
        scope
            .cookies
            .document_set("https://a.test/private/page", "private=yes; Path=/private/")
            .unwrap();
        let request = HistoryRequest {
            token: 1,
            previous: "https://a.test/start".into(),
            url: "https://a.test/private/page".into(),
        };
        scope.history(generation, &request).unwrap();
        assert_eq!(scope.url, request.url);
        assert!(scope.cookie_document.is_none());
        assert!(
            scope
                .cookie(
                    generation,
                    &CookieRequest {
                        token: 1,
                        set: None
                    }
                )
                .is_err()
        );
        let generation = scope.begin("https://a.test/start", true, None).unwrap();
        scope.cookie_document = Some("https://a.test/start".into());
        assert_eq!(
            scope
                .cookie(
                    generation,
                    &CookieRequest {
                        token: 1,
                        set: None
                    }
                )
                .unwrap()
                .value
                .as_deref(),
            Some("")
        );
        scope.history(generation, &request).unwrap();
        assert_eq!(
            scope
                .cookie(
                    generation,
                    &CookieRequest {
                        token: 2,
                        set: None
                    }
                )
                .unwrap()
                .value
                .as_deref(),
            Some("private=yes")
        );
    }
    #[test]
    fn forged_history_events_fail_without_changing_authority() {
        let mut scope = Scope::default();
        let generation = scope.begin("https://a.test/start", true, None).unwrap();
        let valid = HistoryRequest {
            token: 1,
            previous: "https://a.test/start".into(),
            url: "https://a.test/next".into(),
        };
        for request in [
            HistoryRequest {
                url: "https://b.test/next".into(),
                ..valid.clone()
            },
            HistoryRequest {
                url: "http://a.test/next".into(),
                ..valid.clone()
            },
            HistoryRequest {
                url: "https://user@a.test/next".into(),
                ..valid.clone()
            },
            HistoryRequest {
                previous: "https://a.test/forged".into(),
                ..valid.clone()
            },
            HistoryRequest {
                token: 2,
                ..valid.clone()
            },
            HistoryRequest {
                url: format!("https://a.test/{}", "a".repeat(4096)),
                ..valid.clone()
            },
        ] {
            assert!(scope.history(generation, &request).is_err());
            assert_eq!(scope.url, "https://a.test/start");
            assert_eq!(scope.history_token, 0);
        }
        assert!(scope.history(0, &valid).is_err());
        assert!(scope.history(generation + 1, &valid).is_err());
        scope.history(generation, &valid).unwrap();
        assert!(scope.history(generation, &valid).is_err());
        scope.invalidate();
        assert!(
            scope
                .history(
                    generation,
                    &HistoryRequest {
                        token: 2,
                        previous: valid.url,
                        url: "https://a.test/reset".into()
                    }
                )
                .is_err()
        );
    }
}
