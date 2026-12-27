//! V8 execution in a dedicated OS-sandboxed worker. The library itself does
//! not establish that OS boundary; launch through the broker.
pub mod allocation_budget;
mod array_buffer_allocator;
mod bootstrap;
mod canvas;
mod collections;
mod cookies;
mod dataset;
mod dom;
mod encoding;
mod fetch;
mod focus;
mod form;
mod frame;
mod frame_message;
mod geometry;
#[cfg(feature = "v8-heap-sandbox")]
mod heap_sandbox;
mod history;
mod images;
mod import_maps;
mod intersection;
mod jobs;
mod loader;
mod masks;
mod module_callbacks;
mod modules;
mod mutation_observer;
mod navigator;
mod paint;
mod scripts;
mod scroll;
mod select;
mod storage;
mod style;
mod style_properties;
mod stylesheets;
mod url_api;
#[cfg(all(
    feature = "startup-profile",
    target_os = "macos",
    target_arch = "aarch64"
))]
mod wait_profile;
mod watchdog;
use rook_dom::Document;
use rook_protocol::{
    Action, EXECUTION_TIMEOUT_MS, HEAP_LIMIT_BYTES, MAX_OUTPUT_BYTES, MAX_SOURCE_BYTES, Request,
    Response,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::Once,
    time::{Duration, Instant},
};

// Bound V8 background job workers per OS worker; this is not an OS CPU quota.
const V8_BACKGROUND_THREADS: u32 = 1;
static INITIALIZE: Once = Once::new();

fn broker_reply_deadline(execution_deadline: Option<Instant>) -> Option<Instant> {
    let now = Instant::now();
    let broker_deadline = now + Duration::from_millis(150);
    let deadline = execution_deadline.map_or(broker_deadline, |end| end.min(broker_deadline));
    (now < deadline).then_some(deadline)
}

/// A fresh V8 isolate for a single first document. It has no context, host
/// callbacks, URL, storage state or network grants before it is consumed.
pub struct PreparedIsolate {
    isolate: v8::OwnedIsolate,
    has_snapshot: bool,
}

pub fn prepare_worker() -> Result<(), String> {
    initialize_platform();
    bootstrap::current_startup_data().map(|_| ())
}

pub fn prepare_isolate() -> Result<PreparedIsolate, String> {
    initialize_platform();
    let startup = bootstrap::current_startup_data()?;
    let has_snapshot = startup.is_some();
    let params = v8::CreateParams::default()
        .heap_limits(0, HEAP_LIMIT_BYTES)
        .array_buffer_allocator(array_buffer_allocator::new());
    let params = if let Some(data) = startup {
        params.snapshot_blob(data)
    } else {
        params
    };
    rook_protocol::startup_profile::mark("worker.isolate.begin");
    let isolate = v8::Isolate::new(params);
    #[cfg(feature = "startup-profile")]
    let isolate = {
        let mut isolate = isolate;
        profile_v8_gc(&mut isolate);
        isolate
    };
    rook_protocol::startup_profile::mark("worker.isolate.end");
    Ok(PreparedIsolate {
        isolate,
        has_snapshot,
    })
}

#[cfg(feature = "startup-profile")]
fn profile_v8_gc(isolate: &mut v8::Isolate) {
    use std::ffi::c_void;
    extern "C" fn begin(
        _: v8::UnsafeRawIsolatePtr,
        _: v8::GCType,
        _: v8::GCCallbackFlags,
        _: *mut c_void,
    ) {
        rook_protocol::execution_profile::cpu_mark("v8.gc.begin");
    }
    extern "C" fn end(
        _: v8::UnsafeRawIsolatePtr,
        _: v8::GCType,
        _: v8::GCCallbackFlags,
        _: *mut c_void,
    ) {
        rook_protocol::execution_profile::cpu_mark("v8.gc.end");
    }
    isolate.add_gc_prologue_callback(begin, std::ptr::null_mut(), v8::GCType::kGCTypeAll);
    isolate.add_gc_epilogue_callback(end, std::ptr::null_mut(), v8::GCType::kGCTypeAll);
}

/// Native-only diagnostic. Successful initialization in this build includes
/// V8's strict checks on the address reservation and inaccessible zero segment.
pub fn heap_sandbox_enforced() -> bool {
    if cfg!(feature = "v8-heap-sandbox") {
        initialize_platform();
        return true;
    }
    false
}

fn initialize_platform() {
    INITIALIZE.call_once(|| {
        rook_protocol::startup_profile::mark("worker.v8_platform.begin");
        #[cfg(feature = "v8-heap-sandbox")]
        heap_sandbox::configure();
        let platform = v8::new_default_platform(V8_BACKGROUND_THREADS, false).make_shared();
        v8::V8::initialize_platform(platform);
        v8::V8::initialize();
        #[cfg(feature = "v8-heap-sandbox")]
        heap_sandbox::verify();
        rook_protocol::startup_profile::mark("worker.v8_platform.end");
    });
}
enum Mode {
    InspectParserFrame(usize),
    Command,
    Background,
    Report,
    Delivery(rook_protocol::ResourceReply),
    FetchDelivery,
}

#[derive(Default)]
struct Console {
    lines: Vec<String>,
    bytes: usize,
    exceeded: bool,
}
type ConsoleSlot = Rc<RefCell<Console>>;

type ExecutionWatchdog = watchdog::Watchdog<v8::IsolateHandle>;
type ExecutionReporter = Rc<dyn Fn(Option<u64>) -> Result<(), String>>;

/// Deadline enforcement for consecutive documents in one worker. Each load
/// still creates a fresh Engine, and the idle watchdog holds no isolate handle.
#[derive(Default)]
pub struct DocumentRuntime {
    watchdog: Option<Rc<ExecutionWatchdog>>,
    execution_reporter: Option<ExecutionReporter>,
}

struct RealmOptions<'a> {
    page: bool,
    url: &'a str,
    scripts_allowed: bool,
    scripting_enabled: bool,
    style_access: Option<rook_protocol::StyleAccess>,
    user_agent_override: Option<String>,
    language_override: Option<String>,
    use_snapshot: bool,
}

impl DocumentRuntime {
    pub fn set_execution_reporter(
        &mut self,
        reporter: impl Fn(Option<u64>) -> Result<(), String> + 'static,
    ) {
        self.execution_reporter = Some(Rc::new(reporter));
    }

    pub fn new_document(
        &mut self,
        request: &Request,
        mut inline_csp_sha256: Vec<[u8; 32]>,
        style_access: Option<rook_protocol::StyleAccess>,
        prepared: Option<PreparedIsolate>,
    ) -> Result<Engine, String> {
        if inline_csp_sha256.len() > rook_protocol::MAX_INLINE_CSP_HASHES {
            return Err("inline CSP hash limit exceeded".into());
        }
        let scripts_allowed = request.scripts_allowed.unwrap_or(true);
        let scripting_enabled = request.scripting_enabled.unwrap_or(true);
        if scripts_allowed
            || !scripting_enabled
            || request.document_encoding.is_none()
            || request.decoding_errors
        {
            inline_csp_sha256.clear();
        }
        Engine::new_with_bootstrap(
            RealmOptions {
                page: true,
                url: request.url.as_deref().unwrap_or("about:blank"),
                scripts_allowed,
                scripting_enabled,
                style_access,
                user_agent_override: request.user_agent_override.clone(),
                language_override: request.language_override.clone(),
                use_snapshot: true,
            },
            inline_csp_sha256,
            prepared,
            self,
        )
    }

    fn watchdog(&mut self) -> Result<Rc<ExecutionWatchdog>, String> {
        if let Some(watchdog) = &self.watchdog {
            return Ok(watchdog.clone());
        }
        let watchdog = Rc::new(ExecutionWatchdog::new(|handle| {
            handle.terminate_execution();
        })?);
        self.watchdog = Some(watchdog.clone());
        Ok(watchdog)
    }
}

/// One JS realm and Rust DOM. A navigation must construct a fresh Engine,
/// including a fresh isolate; old jobs and native references cannot cross it.
pub struct Engine {
    context: v8::Global<v8::Context>,
    lifecycle: Option<v8::Global<v8::Function>>,
    fetch_control: Option<v8::Global<v8::Function>>,
    fetch_delivery: Option<rook_protocol::FetchReply>,
    host: dom::HostSlot,
    modules: modules::ModuleSlot,
    console: ConsoleSlot,
    page: bool,
    poisoned: bool,
    loading: Option<loader::Loading>,
    capture_snapshot: bool,
    rejected: bool,
    last_error: Option<String>,
    // A background load failure is observed later through report().
    pending_failure_us: Option<u128>,
    interrupted: bool,
    dom_ready: bool,
    document_complete: bool,
    frame_load_gate: frame::LoadGate,
    frame_prefetch_limit: usize,
    load_execution_us: u128,
    deferred_actions: Option<Request>,
    completion_result: Option<String>,
    pending_eval_promise: Option<v8::Global<v8::Promise>>,
    last_promise_pending: bool,
    watchdog: Rc<ExecutionWatchdog>,
    execution_reporter: Option<ExecutionReporter>,
    // Global handles must be dropped before their owning isolate.
    isolate: v8::OwnedIsolate,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.isolate.remove_slot::<modules::ModuleSlot>();
        self.isolate.remove_slot::<dom::HostSlot>();
    }
}

impl Engine {
    pub fn new(
        page: bool,
        url: &str,
        scripts_allowed: bool,
        scripting_enabled: bool,
    ) -> Result<Self, String> {
        Self::new_with_bootstrap(
            RealmOptions {
                page,
                url,
                scripts_allowed,
                scripting_enabled,
                style_access: None,
                user_agent_override: None,
                language_override: None,
                use_snapshot: true,
            },
            Vec::new(),
            None,
            &mut DocumentRuntime::default(),
        )
    }

    pub fn new_document(
        request: &Request,
        inline_csp_sha256: Vec<[u8; 32]>,
        prepared: Option<PreparedIsolate>,
    ) -> Result<Self, String> {
        DocumentRuntime::default().new_document(request, inline_csp_sha256, None, prepared)
    }

    fn new_with_bootstrap(
        options: RealmOptions<'_>,
        inline_csp_sha256: Vec<[u8; 32]>,
        prepared: Option<PreparedIsolate>,
        runtime: &mut DocumentRuntime,
    ) -> Result<Self, String> {
        let RealmOptions {
            page,
            url,
            scripts_allowed,
            scripting_enabled,
            style_access,
            user_agent_override,
            language_override,
            use_snapshot,
        } = options;
        if url.len() > 4096 {
            return Err("URL byte limit exceeded".into());
        }
        let PreparedIsolate {
            mut isolate,
            has_snapshot,
        } = match prepared {
            Some(isolate) => isolate,
            None => prepare_isolate()?,
        };
        let restored = has_snapshot && page && use_snapshot;
        isolate.set_microtasks_policy(v8::MicrotasksPolicy::Explicit);
        isolate.set_allow_wasm_code_generation_callback(allow_wasm);
        let console = Rc::new(RefCell::new(Console::default()));
        let style_access = style_access.unwrap_or(rook_protocol::StyleAccess {
            external: scripts_allowed && scripting_enabled,
            mask_images: scripts_allowed && scripting_enabled,
            inline_elements: true,
            inline_attributes: true,
        });
        let mut document = Document::with_scripting(scripting_enabled);
        let mut styles = rook_dom::Styles::default();
        styles.set_inline_permissions(
            &mut document,
            style_access.inline_elements,
            style_access.inline_attributes,
        );
        let host = Rc::new(RefCell::new(dom::Host {
            styles,
            style_external: style_access.external,
            mask_images: style_access.mask_images,
            masks: masks::Masks::default(),
            canvases: canvas::Canvases::default(),
            layout: geometry::Layout::default(),
            intersections: intersection::Observers::default(),
            frames: paint::Frames::default(),
            frame_probe: frame::Probe::default(),
            frame_messages: frame_message::Messages::default(),
            focus: focus::Focus::default(),
            scrolls: scroll::Scrolls::default(),
            sheets: stylesheets::Sheets::default(),
            images: images::Images::default(),
            document,
            cookies: cookies::Cookies::default(),
            storage: storage::Storage::default(),
            collections: collections::Collections::default(),
            url: url.into(),
            user_agent_override,
            language_override,
            history: history::History::new(url),
            navigation: None,
            form_submission: None,
            scripts_allowed: scripts_allowed && scripting_enabled,
            meta_csp: false,
            inline_csp_sha256,
            current_script: None,
            module_pending: 0,
            jobs: jobs::Jobs::default(),
            scripts: scripts::Scripts::default(),
            fetches: fetch::Fetches::default(),
            urls: url_api::Budget::default(),
            dataset: dataset::Budget::default(),
            quota_error: None,
            script_events: None,
        }));
        if page && !scripting_enabled {
            host.borrow_mut()
                .document
                .warnings
                .push("Page scripting disabled by trusted browser setting".into());
        }
        if page && !scripts_allowed {
            let mut host = host.borrow_mut();
            let warning = if host.inline_csp_sha256.is_empty() {
                "CSP present: page scripts blocked conservatively until full policy support"
            } else {
                "CSP present: only hash-authorized classic parser scripts can run"
            };
            host.warn(warning.into());
        }
        let modules = Rc::new(RefCell::new(modules::Modules::new(page)));
        isolate.set_slot(modules.clone());
        isolate.set_host_import_module_dynamically_callback(modules::dynamic_import);
        isolate.set_host_initialize_import_meta_object_callback(module_callbacks::import_meta);
        isolate.set_slot(console.clone());
        isolate.set_slot(host.clone());
        rook_protocol::startup_profile::mark("worker.context.begin");
        let (context, lifecycle, fetch_control) = initialize(
            &mut isolate,
            page,
            !page || (scripts_allowed && scripting_enabled),
            restored,
        )?;
        rook_protocol::startup_profile::mark("worker.context.end");
        let watchdog = runtime.watchdog()?;
        Ok(Self {
            watchdog,
            execution_reporter: runtime.execution_reporter.clone(),
            isolate,
            context,
            lifecycle,
            fetch_control,
            fetch_delivery: None,
            host,
            modules,
            console,
            page,
            poisoned: false,
            loading: None,
            capture_snapshot: true,
            rejected: false,
            last_error: None,
            pending_failure_us: None,
            interrupted: false,
            dom_ready: false,
            document_complete: !page,
            frame_load_gate: frame::LoadGate::Disabled,
            frame_prefetch_limit: 0,
            load_execution_us: 0,
            deferred_actions: None,
            completion_result: None,
            pending_eval_promise: None,
            last_promise_pending: false,
        })
    }
    pub fn set_cookie_inbox(
        &mut self,
        inbox: std::sync::Arc<
            std::sync::Mutex<std::sync::mpsc::Receiver<rook_protocol::CookieDelivery>>,
        >,
    ) {
        self.host.borrow_mut().cookies.inbox = Some(inbox);
    }
    pub fn set_history_inbox(
        &mut self,
        inbox: std::sync::Arc<
            std::sync::Mutex<std::sync::mpsc::Receiver<rook_protocol::HistoryDelivery>>,
        >,
    ) {
        self.host.borrow_mut().history.inbox = Some(inbox);
    }
    pub fn set_storage(&mut self, seed: rook_protocol::StorageSeed) -> Result<(), String> {
        seed.validate()?;
        self.host.borrow_mut().storage.seed = seed;
        Ok(())
    }
    pub fn execute(&mut self, request: &Request) -> Response {
        self.operation(request, Mode::Command)
            .expect("command emits a response")
    }
    pub fn set_script_sender(
        &mut self,
        generation: u64,
        sender: std::sync::mpsc::SyncSender<rook_protocol::WorkerOutput>,
    ) {
        self.host.borrow_mut().script_events = Some((generation, sender));
    }
    pub fn initial_load_checkpoint_ready(&self) -> bool {
        self.document_complete
            || self.frame_load_gate == frame::LoadGate::Waiting
            || self.loading.as_ref().is_some_and(|l| l.pending.is_some())
            || (self.frame_prefetch_limit > 0
                && frame::prefetch_update_ready(&mut self.host.borrow_mut()))
    }
    pub fn take_script_requests(&mut self) -> Vec<rook_protocol::ScriptRequest> {
        let mut host = self.host.borrow_mut();
        let mut out = host.take_script_requests();
        out.extend(host.sheets.take_requests());
        out.extend(host.images.take_requests());
        out.extend(host.masks.take_requests());
        out
    }
    pub fn deliver(&mut self, reply: rook_protocol::ResourceReply) {
        if !self.poisoned && !self.has_navigation() {
            let _ = self.operation(&Request::default(), Mode::Delivery(reply));
        }
    }
    fn receive_async(&mut self, reply: rook_protocol::ResourceReply) -> Result<(), String> {
        if self.host.borrow().masks.receives(reply.token) {
            self.host.borrow_mut().receive_mask(&reply)?;
            return self.maybe_complete_document();
        }
        if self.host.borrow().images.receives(reply.token) {
            self.host.borrow_mut().receive_image(&reply)?;
            self.pump_ready()?;
            return self.maybe_complete_document();
        }
        if reply.image.is_some() {
            return Err("image payload cannot enter script/stylesheet receiver".into());
        }
        if self.host.borrow().sheets.receives(reply.token) {
            self.host.borrow_mut().receive_sheet(&reply)?;
            self.pump_ready()?;
            return self.maybe_complete_document();
        }
        if self.modules.borrow().receives(reply.token) {
            v8::scope!(let handles, &mut self.isolate);
            let context = v8::Local::new(handles, &self.context);
            let scope = &mut v8::ContextScope::new(handles, context);
            modules::receive(scope, &reply)?;
        } else {
            let ready = { self.host.borrow_mut().receive_script(reply)? };
            if let Some((node, reply)) = ready {
                self.run_async(node, reply)?;
            }
        }
        self.pump_ready()?;
        self.maybe_complete_document()
    }
    fn run_async(
        &mut self,
        node: usize,
        reply: rook_protocol::ResourceReply,
    ) -> Result<(), String> {
        if self.host.borrow().document.node_document(node)? != 0 {
            return Ok(());
        }
        if !self.host.borrow().scripts_allowed {
            self.host
                .borrow_mut()
                .warn("Script blocked by page policy before execution".into());
            self.script_event(node, "script_error")?;
            return Ok(());
        }
        if let Some(source) = reply.source {
            self.page_script(node, &source, reply.url.as_deref())?;
            self.script_event(node, "script_load")?;
        } else {
            self.host.borrow_mut().warn(format!(
                "External script failed: {}",
                reply.error.as_deref().unwrap_or("unknown error")
            ));
            self.script_event(node, "script_error")?;
        }
        Ok(())
    }
    fn drain_ordered_scripts(&mut self) -> Result<(), String> {
        for _ in 0..144 {
            if self.has_navigation() {
                return Ok(());
            }
            let next = { self.host.borrow().next_ordered() };
            match next {
                Some(scripts::OrderedScript::Classic(_)) => {
                    let ready = { self.host.borrow_mut().next_ordered_script() };
                    let Some((node, reply)) = ready else {
                        return Ok(());
                    };
                    self.run_async(node, reply)?;
                }
                Some(scripts::OrderedScript::Module(root)) => {
                    if !self.pump_modules(Some(root))? {
                        return Ok(());
                    }
                    self.host.borrow_mut().finish_ordered_module(root)?;
                }
                None => return Ok(()),
            }
        }
        Err("ordered script tasks per operation exceeded".into())
    }
    fn register_import_map(&mut self, source: &str, base: &str) -> Result<(), String> {
        v8::scope!(let handles, &mut self.isolate);
        let context = v8::Local::new(handles, &self.context);
        let scope = &mut v8::ContextScope::new(handles, context);
        modules::register_import_map(scope, source, base)
    }
    fn start_module(&mut self, node: usize, prepared: modules::Prepared) -> Result<usize, String> {
        v8::scope!(let handles, &mut self.isolate);
        let context = v8::Local::new(handles, &self.context);
        let scope = &mut v8::ContextScope::new(handles, context);
        modules::start(scope, node, prepared)
    }
    fn pump_modules(&mut self, deferred: Option<usize>) -> Result<bool, String> {
        let (events, done) = {
            v8::scope!(let handles, &mut self.isolate);
            let context = v8::Local::new(handles, &self.context);
            let scope = &mut v8::ContextScope::new(handles, context);
            let events = modules::pump(scope, deferred)?;
            let done = deferred.is_none_or(|root| modules::root_done(scope, root));
            (events, done)
        };
        for (node, kind) in events {
            self.script_event(node, kind)?;
        }
        self.host.borrow_mut().sync_sheets()?;
        Ok(done)
    }
    fn maybe_complete_document(&mut self) -> Result<(), String> {
        let sheets_pending = self.host.borrow().sheets.pending();
        // During the initial load, each sheet delivery can change which mask wins.
        // Discover assets once the current stylesheet graph and its events settle.
        if self.dom_ready && (self.document_complete || !sheets_pending) {
            self.host.borrow_mut().sync_masks()?;
        }
        if self.dom_ready
            && !self.document_complete
            && !self.host.borrow().script_pending()
            && self.host.borrow().module_pending == 0
            && !sheets_pending
            && !self.host.borrow().images.pending()
            && !self.host.borrow().masks.pending()
            && !self.has_navigation()
        {
            use frame::LoadGate;
            if self.frame_load_gate == LoadGate::Observe {
                self.frame_load_gate = if frame::eager_present(&mut self.host.borrow_mut()) {
                    LoadGate::Waiting
                } else {
                    LoadGate::Disabled
                };
            }
            if self.frame_load_gate == LoadGate::Waiting {
                return Ok(());
            }
            self.document_complete = true;
            self.script_event(0, "complete")?;
            if let Some(after) = self.deferred_actions.take() {
                self.completion_result = Some(self.perform_actions(&after)?);
            }
        }
        Ok(())
    }
    pub fn report(&mut self, capture_snapshot: bool) -> Response {
        self.operation(
            &Request {
                capture_snapshot: Some(capture_snapshot),
                ..Default::default()
            },
            Mode::Report,
        )
        .expect("report emits a response")
    }
    pub fn inspect_parser_frame(&mut self, node: usize) -> Response {
        self.operation(
            &Request {
                capture_snapshot: Some(false),
                ..Default::default()
            },
            Mode::InspectParserFrame(node),
        )
        .expect("frame inspection emits a response")
    }
    /// Verify attachment in the native DOM without running script or taking a
    /// pending navigation. This check returns no document data to the broker.
    pub fn check_frame_binding(
        &self,
        parent_url: &str,
        binding: &rook_protocol::FrameLoadEvent,
    ) -> Option<bool> {
        self.is_valid().then(|| {
            let host = self.host.borrow();
            self.page
                && self.loading.is_none()
                && host.navigation.is_none()
                && frame::load_target(&host, parent_url, binding)
        })
    }
    pub fn is_valid(&self) -> bool {
        !self.poisoned
    }
    pub fn saved_history_scroll(&self) -> Option<rook_protocol::HistoryScroll> {
        let host = self.host.borrow();
        (self.page && self.is_valid() && host.history.restores_scroll())
            .then(|| host.scrolls.history_offset())
            .filter(|offset| offset.is_valid())
    }
    pub fn has_navigation(&self) -> bool {
        self.host.borrow().navigation.is_some()
    }
    pub fn next_timer_delay(&self) -> Option<Duration> {
        if self.poisoned || self.host.borrow().navigation.is_some() {
            None
        } else if !self.host.borrow().scripts.errors.is_empty()
            || !self.host.borrow().sheets.events.is_empty()
            || !self.host.borrow().images.events.is_empty()
            || !self.host.borrow().scrolls.pending.is_empty()
            || self.modules.borrow().ready()
        {
            Some(Duration::ZERO)
        } else {
            let host = self.host.borrow();
            host.jobs
                .next_delay()
                .into_iter()
                .chain(host.intersections.next_delay(host.intersection_stamp()))
                .min()
        }
    }
    pub fn idle(&mut self) {
        if self.next_timer_delay().is_some_and(|delay| delay.is_zero()) {
            let _ = self.operation(&Request::default(), Mode::Background);
        }
    }
    pub fn matches(&self, selector: &str) -> Result<bool, String> {
        self.host
            .borrow()
            .document
            .query(0, selector)
            .map(|nodes| !nodes.is_empty())
    }
    pub fn matches_text(&self, needle: &str) -> bool {
        self.host
            .borrow()
            .document
            .snapshot()
            .is_ok_and(|snap| snap.text.contains(needle))
    }
    pub fn is_network_idle(&self) -> bool {
        let host = self.host.borrow();
        self.document_complete
            && self.loading.is_none()
            && host.fetches.active_count() == 0
            && host.module_pending == 0
    }
    pub fn poll_eval_promise(&mut self) -> Result<Option<String>, String> {
        let Some(promise_global) = self.pending_eval_promise.as_ref() else {
            return Ok(Some(
                self.completion_result
                    .clone()
                    .unwrap_or_else(|| "undefined".into()),
            ));
        };
        v8::scope!(let handles, &mut self.isolate);
        let context = v8::Local::new(handles, &self.context);
        let scope = &mut v8::ContextScope::new(handles, context);
        v8::tc_scope!(let scope, scope);
        scope.perform_microtask_checkpoint();
        let promise = v8::Local::new(scope, promise_global);
        match promise.state() {
            v8::PromiseState::Pending => Ok(None),
            v8::PromiseState::Fulfilled => {
                let val = promise.result(scope);
                let text = format_js_value(scope, val)?;
                self.pending_eval_promise = None;
                self.completion_result = Some(text.clone());
                Ok(Some(text))
            }
            v8::PromiseState::Rejected => {
                let err = promise.result(scope);
                let msg = err
                    .to_string(scope)
                    .map(|s| s.to_rust_string_lossy(scope))
                    .unwrap_or_else(|| "Promise rejected".into());
                let truncated: String = msg.chars().take(2048).collect();
                self.pending_eval_promise = None;
                Err(truncated)
            }
        }
    }
    fn operation(&mut self, request: &Request, mode: Mode) -> Option<Response> {
        let inspecting = matches!(mode, Mode::InspectParserFrame(_));
        let background = matches!(
            mode,
            Mode::Background | Mode::Delivery(_) | Mode::FetchDelivery
        );
        if self.poisoned {
            if background {
                return None;
            }
            let mut response = Response::failure(
                self.last_error
                    .as_deref()
                    .unwrap_or("execution realm invalidated; navigate to create a fresh realm"),
            );
            if matches!(mode, Mode::Report) {
                response.execution_us = self.pending_failure_us.take().unwrap_or_default();
            }
            response.console = std::mem::take(&mut self.console.borrow_mut().lines);
            return Some(response);
        }
        if request.source.len() > MAX_SOURCE_BYTES || request.actions.len() > 64 {
            return (!background).then(|| Response::failure("source/action limit exceeded"));
        }
        if !background && request.resource_reply.is_none() {
            // A finite Wait may expire while the parser still awaits a sheet,
            // image or deferred module. Reporting that state must not turn a
            // healthy, unfinished document into an invalid realm. Commands
            // remain forbidden until loading resumes through its typed reply.
            if self.loading.is_some() && !matches!(mode, Mode::Report | Mode::InspectParserFrame(_))
            {
                return Some(Response::failure("document is awaiting a resource reply"));
            }
            if !inspecting {
                self.interrupted = false;
                self.capture_snapshot = request.capture_snapshot.unwrap_or(true);
            }
        }
        self.rejected = false;
        let in_load = self.page && !self.document_complete;
        let previous_us = if in_load { self.load_execution_us } else { 0 };
        let remaining_us = (u128::from(EXECUTION_TIMEOUT_MS) * 1000)
            .saturating_sub(previous_us)
            .max(1) as u64;
        let started = Instant::now();
        let deadline = started + Duration::from_micros(remaining_us);
        use rook_protocol::execution_profile as profile;
        profile::start(
            match &mode {
                Mode::Command if request.html.is_some() => "load",
                Mode::Command if request.resource_reply.is_some() => "resume",
                Mode::Command => "command",
                Mode::InspectParserFrame(_) => "inspect_frame",
                Mode::Background => "background",
                Mode::Report => "report",
                Mode::FetchDelivery => "fetch_delivery",
                Mode::Delivery(_) => "resource_delivery",
            },
            previous_us,
        );
        #[cfg(all(
            feature = "startup-profile",
            target_os = "macos",
            target_arch = "aarch64"
        ))]
        let wait_watchdog = self.watchdog.clone();
        #[cfg(all(
            feature = "startup-profile",
            target_os = "macos",
            target_arch = "aarch64"
        ))]
        let waits = wait_watchdog.observe_waits();
        profile::cpu_mark("operation.arm.begin");
        let guard = match self
            .watchdog
            .arm(deadline, self.isolate.thread_safe_handle())
        {
            Ok(guard) => guard,
            Err(error) => {
                self.poisoned = true;
                self.last_error = Some(error.clone());
                profile::finish(started.elapsed().as_micros(), false);
                return (!background).then(|| Response::failure(error));
            }
        };
        profile::cpu_mark("operation.armed");
        if let Some(reporter) = &self.execution_reporter
            && let Err(error) = reporter(Some(remaining_us))
        {
            guard.finish();
            self.poisoned = true;
            self.last_error = Some(error.clone());
            profile::finish(started.elapsed().as_micros(), false);
            return (!background).then(|| Response::failure(error));
        }
        self.host
            .borrow_mut()
            .set_execution_deadline(Some(deadline));
        let mut result = match mode {
            Mode::Command => self.perform(request),
            Mode::InspectParserFrame(node) => {
                if self.frame_prefetch_limit > 0
                    && !self.has_navigation()
                    && self.loading.as_ref().is_some_and(|loading| {
                        loading.parser_frame_waiting(self.host.borrow().sheets.blocking())
                    })
                {
                    frame::parser_descriptor(&mut self.host.borrow_mut(), node)
                        .or_else(|_| Ok("null".into()))
                } else {
                    Ok("null".into())
                }
            }
            Mode::Background => self.pump_ready().map(|_| "undefined".into()),
            Mode::Report => Ok(self
                .completion_result
                .take()
                .unwrap_or_else(|| "undefined".into())),
            Mode::FetchDelivery => self.receive_fetch(),
            Mode::Delivery(reply) => self.receive_async(reply).map(|_| "undefined".into()),
        };
        profile::mark("operation.body_done");
        let mut snapshot = None;
        if !background
            && !inspecting
            && result.is_ok()
            && self.page
            && self.capture_snapshot
            && self.loading.is_none()
        {
            let host = self.host.borrow();
            if let Some(page) = request.snapshot_page
                && (host.navigation.is_some() || host.document.revision() != page.revision)
            {
                self.rejected = true;
                result = Err("stale snapshot cursor; request a fresh snapshot".into());
            } else {
                let offset = request.snapshot_page.map_or(0, |page| page.offset);
                match host.document.snapshot_at(offset) {
                    Ok(value) => snapshot = Some(value),
                    Err(error) => {
                        self.rejected = true;
                        result = Err(error);
                    }
                }
            }
        }
        self.host.borrow_mut().set_execution_deadline(None);
        profile::cpu_mark("operation.disarm");
        let expired = guard.finish();
        let segment_elapsed = started.elapsed().as_micros();
        let report_error = self
            .execution_reporter
            .as_ref()
            .and_then(|report| report(None).err());
        let report_failed = report_error.is_some();
        let elapsed = previous_us.saturating_add(segment_elapsed);
        profile::cpu_mark("operation.disarmed");
        #[cfg(all(
            feature = "startup-profile",
            target_os = "macos",
            target_arch = "aarch64"
        ))]
        if let Some(waits) = waits {
            waits.finish();
        }
        profile::finish(
            segment_elapsed,
            expired || elapsed >= u128::from(EXECUTION_TIMEOUT_MS) * 1000,
        );
        if in_load {
            self.load_execution_us = elapsed;
        }
        let mut console = self.console.borrow_mut();
        let fatal_quota = self.host.borrow().quota_error.clone();
        let result = if let Some(error) = &fatal_quota {
            Err(error.clone())
        } else if console.exceeded {
            Err("console output limit exceeded".into())
        } else if expired
            || elapsed >= u128::from(EXECUTION_TIMEOUT_MS) * 1000
            || self.isolate.is_execution_terminating()
        {
            Err("execution deadline exceeded".into())
        } else if let Some(error) = report_error {
            Err(error)
        } else {
            result
        };
        let (result, error) = match result {
            Ok(result) => (Some(result), None),
            Err(error) => (None, Some(error)),
        };
        let ok = error.is_none();
        if !ok
            && (!self.rejected
                || fatal_quota.is_some()
                || report_failed
                || console.exceeded
                || expired
                || elapsed >= u128::from(EXECUTION_TIMEOUT_MS) * 1000
                || self.isolate.is_execution_terminating())
        {
            self.poisoned = true;
            self.last_error = error.clone();
            if background {
                self.pending_failure_us = Some(elapsed);
            }
        }
        let host = &mut *self.host.borrow_mut();
        host.layout
            .discard_stale(&host.document, host.scrolls.serial);
        // Resource and timer callbacks publish their state on the next report.
        // Keep their buffered console and errors without preparing a reply.
        if background {
            return None;
        }
        let stats = self.isolate.get_heap_statistics();
        let frame_stamp = if self.page { frame::stamp(host) } else { None };
        let frame_prefetches = if self.frame_prefetch_limit > 0 && !inspecting {
            let limit = self.frame_prefetch_limit;
            let admit = !self.document_complete;
            if !admit
                || self.frame_load_gate == frame::LoadGate::Waiting
                || !ok
                || host.navigation.is_some()
            {
                self.frame_prefetch_limit = 0;
            }
            if ok && host.navigation.is_none() {
                frame::prefetches(host, admit, limit)
            } else {
                None
            }
        } else {
            None
        };
        let lines = if inspecting {
            Vec::new()
        } else {
            std::mem::take(&mut console.lines)
        };
        if self.document_complete {
            console.bytes = 0;
            console.exceeded = false;
        }
        Some(Response {
            ok,
            result,
            console: lines,
            error,
            v8_version: v8::V8::get_version().into(),
            execution_us: elapsed,
            heap_used_bytes: stats.used_heap_size(),
            snapshot: if ok { snapshot } else { None },
            navigation: host.navigation.clone(),
            form_submission: host.form_submission.clone(),
            url: if self.page {
                Some(host.url.clone())
            } else {
                None
            },
            http_status: None,
            dom_revision: self.page.then(|| host.document.revision()),
            resource_request: if ok {
                self.loading
                    .as_ref()
                    .and_then(|l| l.pending.as_ref())
                    .map(|p| p.request.clone())
            } else {
                None
            },
            realm_valid: self.page && !self.poisoned,
            condition_met: None,
            interrupted_by_navigation: self.interrupted,
            // The internal lifecycle marker precedes the load event so it
            // cannot fire twice. A fatal event handler invalidates the page.
            document_complete: self.document_complete && !self.poisoned,
            frame_stamp,
            frame_load_pending: self.frame_load_gate == frame::LoadGate::Waiting,
            frame_prefetches,
            saved_history_scroll: None,
            pending_promise: self.last_promise_pending,
            warnings: if self.page {
                host.document.warnings.clone()
            } else {
                Vec::new()
            },
        })
    }
    fn block_dynamic_code(&mut self) {
        v8::scope!(let handles,&mut self.isolate);
        let context = v8::Local::new(handles, &self.context);
        context.set_allow_generation_from_strings(false);
    }
    fn perform(&mut self, request: &Request) -> Result<String, String> {
        if request.html.is_some() {
            if let Some(viewport) = request.viewport {
                viewport.validate()?;
                let mut host = self.host.borrow_mut();
                let dom::Host {
                    styles, document, ..
                } = &mut *host;
                styles.set_environment(
                    document,
                    rook_css::Environment {
                        width: viewport.width,
                        height: viewport.height,
                    },
                )?;
            }
            self.begin_load(request)?;
        }
        if let Some(reply) = &request.resource_reply {
            if self.host.borrow().navigation.is_some() {
                self.loading = None;
                self.interrupted = true;
                return Ok("undefined".into());
            }
            self.resume_resource(reply)?;
        }
        if self.loading.is_some() {
            rook_protocol::execution_profile::mark("parser.begin");
            let advance = self.advance_load();
            rook_protocol::execution_profile::mark("parser.end");
            if !advance? {
                return Ok("undefined".into());
            }
            let after = self.loading.take().ok_or("missing load state")?.after;
            if !self.document_complete && !self.has_navigation() {
                self.deferred_actions = Some(after);
                return Ok("undefined".into());
            }
            return self.perform_actions(&after);
        }
        self.perform_actions(request)
    }
    fn perform_actions(&mut self, request: &Request) -> Result<String, String> {
        self.pump_ready()?;
        if self.host.borrow().navigation.is_some() {
            self.interrupted = !request.source.is_empty() || !request.actions.is_empty();
            return Ok("undefined".into());
        }
        let mut result = "undefined".into();
        if !request.source.is_empty() {
            result = run_code(&mut self.isolate, &self.context, &request.source, true)?;
        }
        for action in &request.actions {
            if self.host.borrow().navigation.is_some() {
                self.interrupted = true;
                break;
            }
            match action {
                Action::FrameMessage(delivery) => self.deliver_frame_message(delivery)?,
                Action::InspectFrame {
                    node,
                    revision,
                    layout_since,
                } => {
                    result = frame::descriptor(
                        &mut self.host.borrow_mut(),
                        *node,
                        *revision,
                        *layout_since,
                    )
                    .inspect_err(|_| self.rejected = true)?;
                }
                Action::FrameLoadEvents {
                    parent_url,
                    events,
                    finish_if_unchanged,
                } => {
                    if events.len() > 16 {
                        self.rejected = true;
                        return Err("iframe load event batch limit exceeded".into());
                    }
                    for event in events {
                        if self.has_navigation() {
                            break;
                        }
                        if frame::load_target(&self.host.borrow(), parent_url, event) {
                            self.script_event(event.node, "frame_load")?;
                        }
                    }
                    let unchanged = finish_if_unchanged.is_some_and(|stamp| {
                        let host = self.host.borrow();
                        host.url == *parent_url && frame::current_stamp(&host) == stamp
                    });
                    if unchanged
                        && !self.has_navigation()
                        && self.frame_load_gate == frame::LoadGate::Waiting
                    {
                        self.frame_load_gate = frame::LoadGate::Disabled;
                        self.maybe_complete_document()?;
                    }
                }
                Action::ReleaseFrameLoad {
                    parent_url,
                    if_unchanged,
                } => {
                    let current = {
                        let host = self.host.borrow();
                        host.url == *parent_url
                            && if_unchanged.is_none_or(|stamp| frame::current_stamp(&host) == stamp)
                    };
                    if current {
                        self.frame_load_gate = frame::LoadGate::Disabled;
                        self.maybe_complete_document()?;
                    }
                }
                Action::DiscoverFrames { since } => {
                    result = frame::discover(&mut self.host.borrow_mut(), *since)
                        .inspect_err(|_| self.rejected = true)?;
                }
                Action::RestoreHistoryScroll { offset } => {
                    let restored =
                        scroll::restore_history_offset(&mut self.host.borrow_mut(), *offset);
                    match restored {
                        Ok(true) => self.pump_ready()?,
                        Ok(false) => {}
                        Err(error) => self
                            .host
                            .borrow_mut()
                            .warn(format!("History scroll restoration: {error}")),
                    }
                }
                Action::Scroll {
                    node,
                    revision,
                    x,
                    y,
                    relative,
                } => {
                    if !x.is_finite()
                        || !y.is_finite()
                        || x.abs() > 10_000_000.
                        || y.abs() > 10_000_000.
                    {
                        self.rejected = true;
                        return Err(
                            "scroll coordinates must be finite and within +/-10000000".into()
                        );
                    }
                    if node.is_some() && revision != &Some(self.host.borrow().document.revision()) {
                        self.rejected = true;
                        return Err("stale scroll target revision".into());
                    }
                    let id = node.unwrap_or(0);
                    scroll::operation(
                        &mut self.host.borrow_mut(),
                        if *relative { "scroll_by" } else { "scroll_to" },
                        id,
                        &x.to_string(),
                        &y.to_string(),
                    )
                    .inspect_err(|_| {
                        self.rejected = true;
                    })?;
                    self.pump_ready()?;
                    result =
                        scroll::operation(&mut self.host.borrow_mut(), "scroll_info", id, "", "")?
                            .to_string();
                }
                Action::ClickPoint { frame, x, y } => {
                    let (node, offset_x, offset_y) =
                        paint::hit(&mut self.host.borrow_mut(), frame, *x, *y).inspect_err(
                            |_| {
                                self.rejected = true;
                            },
                        )?;
                    if !self.host.borrow().document.action_available(node) {
                        self.rejected = true;
                        return Err("action target disabled/detached/hidden/inert".into());
                    }
                    let control = self.lifecycle.as_ref().ok_or("action requires HTML page")?;
                    let value =
                        serde_json::json!({"x":x,"y":y,"offsetX":offset_x,"offsetY":offset_y})
                            .to_string();
                    call_control(
                        &mut self.isolate,
                        &self.context,
                        control,
                        "click_at",
                        node,
                        &value,
                    )?;
                    result = "undefined".into();
                }
                Action::RenderPng
                | Action::RenderChildSurface
                | Action::RenderComposedChildSurface
                | Action::RenderComposedPng => {
                    let kind = match action {
                        Action::RenderChildSurface => paint::RenderKind::Child,
                        Action::RenderComposedChildSurface => paint::RenderKind::ComposedChild,
                        Action::RenderComposedPng => paint::RenderKind::Composed,
                        _ => paint::RenderKind::Page,
                    };
                    result =
                        paint::render(&mut self.host.borrow_mut(), kind).inspect_err(|_| {
                            self.rejected = true;
                        })?;
                }
                Action::BeginFrameComposition { nodes } => {
                    result = paint::begin_composition(&mut self.host.borrow_mut(), nodes)
                        .inspect_err(|_| self.rejected = true)?;
                }
                Action::UploadFrameSurface {
                    node,
                    viewport,
                    total_bytes,
                    offset,
                    data,
                } => {
                    self.host
                        .borrow_mut()
                        .frames
                        .upload(*node, *viewport, *total_bytes, *offset, data)
                        .inspect_err(|_| self.rejected = true)?;
                }
                Action::RouteFramePoint { frame, x, y } => {
                    result = paint::route(&mut self.host.borrow_mut(), frame, *x, *y)
                        .inspect_err(|_| self.rejected = true)?;
                }
                Action::ReadPng {
                    frame,
                    offset,
                    length,
                } => {
                    result = self
                        .host
                        .borrow_mut()
                        .frames
                        .read(frame, *offset, *length)
                        .inspect_err(|_| {
                            self.rejected = true;
                        })?;
                }
                Action::RenderSvg => {
                    result = geometry::render_svg(&mut self.host.borrow_mut())?;
                }
                Action::RenderPdf => {
                    result = geometry::render_pdf(&mut self.host.borrow_mut())?;
                }
                Action::InspectA11y { visible_only } => {
                    result = geometry::inspect_a11y(&mut self.host.borrow_mut(), *visible_only)?;
                }
                Action::ExtractMarkdown { selector } => {
                    result = geometry::extract_markdown(
                        &mut self.host.borrow_mut(),
                        selector.as_deref(),
                    )?;
                }
                Action::ExtractMetadata => {
                    let meta = self.host.borrow().document.extract_metadata()?;
                    result = serde_json::to_string(&meta).map_err(|e| e.to_string())?;
                }
                Action::HoverNode { node, revision } => {
                    let target = (|| -> Result<usize, String> {
                        let mut host = self.host.borrow_mut();
                        let doc = &mut host.document;
                        if *revision == u64::MAX || *revision != doc.revision() {
                            return Err("stale DOM reference; request a fresh snapshot".into());
                        }
                        doc.node(*node)?;
                        doc.set_hover(Some(*node))?;
                        Ok(*node)
                    })();
                    let id = match target {
                        Ok(id) => id,
                        Err(error) => {
                            self.rejected = true;
                            return Err(error);
                        }
                    };
                    let control = self.lifecycle.as_ref().ok_or("action requires HTML page")?;
                    call_control(&mut self.isolate, &self.context, control, "hover", id, "")?;
                    result = "undefined".into();
                }
                Action::SelectOptionNode {
                    node,
                    revision,
                    value,
                    label,
                    index,
                } => {
                    let selected = (|| -> Result<(usize, String), String> {
                        let mut host = self.host.borrow_mut();
                        let doc = &mut host.document;
                        if *revision == u64::MAX || *revision != doc.revision() {
                            return Err("stale DOM reference; request a fresh snapshot".into());
                        }
                        doc.node(*node)?;
                        let chosen =
                            doc.select_option(*node, value.as_deref(), label.as_deref(), *index)?;
                        Ok((*node, chosen))
                    })();
                    let (id, chosen) = match selected {
                        Ok(pair) => pair,
                        Err(error) => {
                            self.rejected = true;
                            return Err(error);
                        }
                    };
                    let control = self.lifecycle.as_ref().ok_or("action requires HTML page")?;
                    call_control(
                        &mut self.isolate,
                        &self.context,
                        control,
                        "select_option",
                        id,
                        &chosen,
                    )?;
                    result = chosen;
                }
                Action::SetViewport { viewport } => {
                    viewport.validate()?;
                    let changed = {
                        let mut host = self.host.borrow_mut();
                        let dom::Host {
                            styles, document, ..
                        } = &mut *host;
                        styles.set_environment(
                            document,
                            rook_css::Environment {
                                width: viewport.width,
                                height: viewport.height,
                            },
                        )?
                    };
                    if changed {
                        self.host.borrow_mut().sync_sheets()?;
                        call_control(
                            &mut self.isolate,
                            &self.context,
                            self.lifecycle
                                .as_ref()
                                .ok_or("viewport control requires a page")?,
                            "resize",
                            0,
                            "",
                        )?;
                        self.pump_ready()?;
                    }
                }
                Action::Evaluate {
                    source,
                    await_promise,
                } => {
                    if source.len() > MAX_SOURCE_BYTES {
                        return Err("action byte limit exceeded".into());
                    }
                    self.pending_eval_promise = None;
                    self.last_promise_pending = false;
                    if *await_promise {
                        match run_code_awaitable(&mut self.isolate, &self.context, source)? {
                            EvalOutcome::Ready(text) => result = text,
                            EvalOutcome::Pending(promise) => {
                                self.pending_eval_promise = Some(promise);
                                self.last_promise_pending = true;
                                result = "undefined".into();
                            }
                        }
                    } else {
                        result = run_code(&mut self.isolate, &self.context, source, true)?;
                    }
                }
                Action::Query { selector } | Action::Extract { selector } => {
                    let host = self.host.borrow();
                    let nodes = host.document.query(0, selector)?;
                    result = if matches!(action, Action::Query { .. }) {
                        serde_json::to_string(&nodes).map_err(|e| e.to_string())?
                    } else {
                        let mut values = Vec::new();
                        let mut bytes = 0usize;
                        for id in nodes {
                            let text = host.document.text_content(id)?;
                            bytes = bytes.saturating_add(text.len());
                            if bytes > MAX_OUTPUT_BYTES {
                                return Err("extraction result limit exceeded".into());
                            }
                            values.push(text);
                        }
                        serde_json::to_string(&values).map_err(|e| e.to_string())?
                    };
                    if result.len() > MAX_OUTPUT_BYTES {
                        return Err("extraction result limit exceeded".into());
                    }
                }
                Action::Click { .. }
                | Action::Fill { .. }
                | Action::ClickNode { .. }
                | Action::FillNode { .. }
                | Action::FillContactNode { .. }
                | Action::FocusNode { .. }
                | Action::PressKeyNode { .. }
                | Action::PressKeyCurrent { .. }
                | Action::TypeTextNode { .. }
                | Action::SelectTextNode { .. } => {
                    let target = (|| -> Result<usize, String> {
                        let mut host = self.host.borrow_mut();
                        let dom::Host {
                            document: doc,
                            styles,
                            ..
                        } = &mut *host;
                        let id = match action {
                            Action::Click { selector } | Action::Fill { selector, .. } => *doc
                                .query(0, selector)?
                                .first()
                                .ok_or("action target not found")?,
                            Action::ClickNode { node, revision }
                            | Action::FillNode { node, revision, .. }
                            | Action::FillContactNode { node, revision, .. }
                            | Action::FocusNode { node, revision }
                            | Action::PressKeyNode { node, revision, .. }
                            | Action::TypeTextNode { node, revision, .. }
                            | Action::SelectTextNode { node, revision, .. } => {
                                if *revision == u64::MAX || *revision != doc.revision() {
                                    return Err(
                                        "stale DOM reference; request a fresh snapshot".into()
                                    );
                                }
                                doc.node(*node)?;
                                *node
                            }
                            Action::PressKeyCurrent { .. } => {
                                doc.focused().or_else(|| doc.active_element()).unwrap_or(0)
                            }
                            _ => unreachable!(),
                        };
                        if !(matches!(action, Action::PressKeyCurrent { .. }) && id == 0)
                            && !doc.action_available(id)
                        {
                            return Err("action target disabled/detached/hidden/inert".into());
                        }
                        if matches!(
                            action,
                            Action::FocusNode { .. }
                                | Action::FillContactNode { .. }
                                | Action::PressKeyNode { .. }
                                | Action::TypeTextNode { .. }
                                | Action::SelectTextNode { .. }
                        ) && !doc.focusable_with_styles(styles, id)?
                        {
                            return Err("invalid focus target".into());
                        }
                        if let Action::PressKeyNode { key, .. }
                        | Action::PressKeyCurrent { key, .. } = action
                            && !matches!(
                                key.as_str(),
                                "Tab"
                                    | "Enter"
                                    | "Escape"
                                    | " "
                                    | "ArrowUp"
                                    | "ArrowDown"
                                    | "ArrowLeft"
                                    | "ArrowRight"
                                    | "Home"
                                    | "End"
                                    | "PageUp"
                                    | "PageDown"
                                    | "Backspace"
                                    | "Delete"
                            )
                            && !(key.chars().count() == 1 && key.chars().all(|c| !c.is_control()))
                        {
                            return Err("unsupported key; use one printable scalar or a supported control key".into());
                        }
                        if let Action::PressKeyNode { modifiers, .. }
                        | Action::PressKeyCurrent { modifiers, .. } = action
                        {
                            rook_protocol::key_modifier_mask(modifiers)?;
                        }
                        if let Action::TypeTextNode { text, .. } = action {
                            if !doc.editable(id) {
                                return Err("invalid editable target".into());
                            }
                            if text.len() > 4096 || text.chars().count() > 1024 {
                                return Err(
                                    "type_text accepts at most 4096 UTF-8 bytes and 1024 scalars"
                                        .into(),
                                );
                            }
                            if text
                                .chars()
                                .any(|c| c.is_control() && c != '\n' && c != '\r')
                            {
                                return Err("unsupported control character in type_text".into());
                            }
                        }
                        if let Action::SelectTextNode { direction, .. } = action {
                            if !doc.selection_supported(id) {
                                return Err("invalid selection target".into());
                            }
                            if !matches!(direction.as_str(), "none" | "forward" | "backward") {
                                return Err("invalid selection direction".into());
                            }
                        }
                        if let Action::FillContactNode { field, .. } = action
                            && doc.contact_field(id) != Some(*field)
                        {
                            return Err("contact field unavailable".into());
                        }
                        if matches!(action, Action::Fill { .. } | Action::FillNode { .. })
                            && (!(doc.is_html(id, "input") || doc.is_html(id, "textarea"))
                                || doc.attr_ns(id, "", "readonly")?.is_some()
                                || matches!(
                                    doc.attr_ns(id, "", "type")?
                                        .unwrap_or("text")
                                        .to_ascii_lowercase()
                                        .as_str(),
                                    "file"
                                        | "hidden"
                                        | "button"
                                        | "submit"
                                        | "checkbox"
                                        | "radio"
                                        | "reset"
                                        | "image"
                                ))
                        {
                            return Err("invalid fill target".into());
                        }
                        Ok(id)
                    })();
                    let id = match target {
                        Ok(id) => id,
                        Err(error) => {
                            self.rejected = true;
                            return Err(error);
                        }
                    };
                    let encoded;
                    let (kind, value) = match action {
                        Action::Fill { value, .. }
                        | Action::FillNode { value, .. }
                        | Action::FillContactNode { value, .. } => ("fill", value.as_str()),
                        Action::FocusNode { .. } => ("focus", ""),
                        Action::PressKeyNode { key, modifiers, .. }
                        | Action::PressKeyCurrent { key, modifiers } => {
                            encoded=serde_json::to_string(&serde_json::json!({"key":key,"modifiers":rook_protocol::key_modifier_mask(modifiers)?,"focus":matches!(action,Action::PressKeyNode {..})})).map_err(|e|e.to_string())?;
                            ("press_key", encoded.as_str())
                        }
                        Action::TypeTextNode { text, .. } => {
                            encoded = text.replace("\r\n", "\n").replace('\r', "\n");
                            ("type_text", encoded.as_str())
                        }
                        Action::SelectTextNode {
                            start,
                            end,
                            direction,
                            ..
                        } => {
                            encoded =
                                serde_json::json!({"start":start,"end":end,"direction":direction})
                                    .to_string();
                            ("select_text", encoded.as_str())
                        }
                        _ => ("click", ""),
                    };
                    if value.len() > 64 * 1024 {
                        return Err("fill value limit exceeded".into());
                    }
                    let control = self.lifecycle.as_ref().ok_or("action requires HTML page")?;
                    call_control(&mut self.isolate, &self.context, control, kind, id, value)?;
                    result = "undefined".into();
                }
            }
        }
        self.pump_ready()?;
        Ok(result)
    }
}

pub fn execute_request(request: &Request) -> Response {
    match Engine::new(
        request.html.is_some(),
        request.url.as_deref().unwrap_or("about:blank"),
        request.scripts_allowed.unwrap_or(true),
        request.scripting_enabled.unwrap_or(true),
    ) {
        Ok(mut engine) => engine.execute(request),
        Err(error) => Response::failure(error),
    }
}

// Safe callback: V8 supplies live handles, and this reads only context policy.
extern "C" fn allow_wasm(context: v8::Local<v8::Context>, _: v8::Local<v8::String>) -> bool {
    context.is_code_generation_from_strings_allowed()
}

type Bootstrap = (
    v8::Global<v8::Context>,
    Option<v8::Global<v8::Function>>,
    Option<v8::Global<v8::Function>>,
);
fn initialize(
    isolate: &mut v8::OwnedIsolate,
    page: bool,
    allow_strings: bool,
    restored: bool,
) -> Result<Bootstrap, String> {
    v8::scope!(let handles,isolate);
    let context = if restored {
        v8::Context::from_snapshot(handles, 0, Default::default())
            .ok_or("cannot restore browser context")?
    } else {
        v8::Context::new(handles, Default::default())
    };
    context.set_allow_generation_from_strings(allow_strings);
    let scope = &mut v8::ContextScope::new(handles, context);
    v8::tc_scope!(let scope,scope);
    let console = v8::Object::new(scope);
    for method in ["log", "warn", "error", "info", "debug"] {
        let function = v8::Function::new(scope, log).ok_or("cannot create console method")?;
        let name = v8::String::new(scope, method).ok_or("cannot create console method name")?;
        console
            .set(scope, name.into(), function.into())
            .ok_or("cannot install console method")?;
    }
    let name = v8::String::new(scope, "console").ok_or("cannot create key")?;
    context
        .global(scope)
        .set(scope, name.into(), console.into())
        .ok_or("cannot install console")?;
    let (snapshot_lifecycle, snapshot_fetch) = if restored {
        let (lifecycle, fetch) = bootstrap::hydrate(scope)?;
        (Some(lifecycle), Some(fetch))
    } else {
        (None, None)
    };
    let lifecycle = if let Some(lifecycle) = snapshot_lifecycle {
        Some(lifecycle)
    } else if page {
        let function = v8::Function::new(scope, scripts::flush)
            .ok_or("cannot create script insertion bridge")?;
        let name = v8::String::new(scope, "__rook_flush_scripts").ok_or("cannot create key")?;
        context
            .global(scope)
            .set(scope, name.into(), function.into())
            .ok_or("cannot install script insertion")?;
        let function = v8::Function::new(scope, jobs::queue_microtask)
            .ok_or("cannot create microtask bridge")?;
        let name = v8::String::new(scope, "__rook_queue_microtask").ok_or("cannot create key")?;
        context
            .global(scope)
            .set(scope, name.into(), function.into())
            .ok_or("cannot install microtasks")?;
        let function = v8::Function::new(scope, dom::callback).ok_or("cannot create DOM bridge")?;
        let name = v8::String::new(scope, "__rook_dom").ok_or("cannot create key")?;
        context
            .global(scope)
            .set(scope, name.into(), function.into())
            .ok_or("cannot install DOM")?;
        let function =
            v8::Function::new(scope, storage::callback).ok_or("cannot create storage bridge")?;
        let name = v8::String::new(scope, "__rook_storage").ok_or("cannot create storage key")?;
        context
            .global(scope)
            .set(scope, name.into(), function.into())
            .ok_or("cannot install storage bridge")?;
        let function =
            v8::Function::new(scope, cookies::callback).ok_or("cannot create cookie bridge")?;
        let name = v8::String::new(scope, "__rook_cookie").ok_or("cannot create cookie key")?;
        context
            .global(scope)
            .set(scope, name.into(), function.into())
            .ok_or("cannot install cookie bridge")?;
        let script = bootstrap::compile(scope, bootstrap::Builtin::Dom)?;
        let value = script.run(scope).ok_or_else(|| exception(scope))?;
        let function = v8::Local::<v8::Function>::try_from(value)
            .map_err(|_| "DOM bootstrap did not return lifecycle")?;
        Some(v8::Global::new(scope, function))
    } else {
        None
    };
    if page {
        let function =
            v8::Function::new(scope, navigator::config).ok_or("cannot create navigator config")?;
        let name = v8::String::new(scope, "__rook_navigator_config").ok_or("cannot create key")?;
        context
            .global(scope)
            .set(scope, name.into(), function.into())
            .ok_or("cannot install navigator config")?;
        let script = bootstrap::compile(scope, bootstrap::Builtin::Navigator)?;
        script.run(scope).ok_or_else(|| exception(scope))?;
    }
    let fetch_control = if let Some(fetch) = snapshot_fetch {
        Some(fetch)
    } else if page {
        let function =
            v8::Function::new(scope, fetch::callback).ok_or("cannot create fetch bridge")?;
        let name = v8::String::new(scope, "__rook_fetch").ok_or("cannot create key")?;
        context
            .global(scope)
            .set(scope, name.into(), function.into())
            .ok_or("cannot install fetch")?;
        let script = bootstrap::compile(scope, bootstrap::Builtin::Fetch)?;
        let value = script.run(scope).ok_or_else(|| exception(scope))?;
        let function = v8::Local::<v8::Function>::try_from(value)
            .map_err(|_| "fetch bootstrap did not return controller")?;
        Some(v8::Global::new(scope, function))
    } else {
        None
    };
    if let Some(controller) = &lifecycle {
        let function = v8::Local::new(scope, controller);
        let receiver = v8::undefined(scope);
        let kind = v8::String::new(scope, "window_indices").ok_or("cannot create control kind")?;
        function
            .call(scope, receiver.into(), &[kind.into()])
            .ok_or_else(|| exception(scope))?;
    }
    Ok((v8::Global::new(scope, context), lifecycle, fetch_control))
}

fn run_code(
    isolate: &mut v8::OwnedIsolate,
    context: &v8::Global<v8::Context>,
    source: &str,
    display: bool,
) -> Result<String, String> {
    run_code_at(isolate, context, source, display, None)
}
fn run_code_at(
    isolate: &mut v8::OwnedIsolate,
    context: &v8::Global<v8::Context>,
    source: &str,
    display: bool,
    origin_url: Option<&str>,
) -> Result<String, String> {
    use rook_protocol::execution_profile::cpu_mark;
    cpu_mark("v8.script.enter");
    v8::scope!(let handles,isolate);
    let context = v8::Local::new(handles, context);
    let scope = &mut v8::ContextScope::new(handles, context);
    v8::tc_scope!(let scope,scope);
    struct ClearCurrent(dom::HostSlot);
    impl Drop for ClearCurrent {
        fn drop(&mut self) {
            self.0.borrow_mut().current_script = None;
        }
    }
    let current = scope.get_slot::<dom::HostSlot>().cloned().map(ClearCurrent);
    let source = v8::String::new(scope, source).ok_or("cannot allocate source")?;
    let base = origin_url
        .map(str::to_owned)
        .or_else(|| {
            scope
                .get_slot::<dom::HostSlot>()
                .and_then(|host| host.borrow().base_url().ok().map(String::from))
        })
        .unwrap_or_default();
    let name = v8::String::new(scope, &base).ok_or("cannot allocate script origin")?;
    let origin = v8::ScriptOrigin::new(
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
    );
    cpu_mark("v8.compile.begin");
    let script = v8::Script::compile(scope, source, Some(&origin));
    cpu_mark("v8.compile.end");
    let script = script.ok_or_else(|| exception(scope))?;
    mutation_observer::before_checkpoint(scope);
    cpu_mark("v8.script.run");
    let value = script.run(scope);
    cpu_mark("v8.script.return");
    let value = value.ok_or_else(|| exception(scope));
    if !scope.is_execution_terminating() {
        if value.is_err() {
            scope.reset();
        }
        mutation_observer::checkpoint(scope);
    }
    drop(current);
    if scope.is_execution_terminating() {
        return Err("execution deadline exceeded".into());
    }
    let value = value?;
    if !display {
        return Ok("undefined".into());
    }
    format_js_value(scope, value)
}

enum EvalOutcome {
    Ready(String),
    Pending(v8::Global<v8::Promise>),
}

fn format_js_value(
    scope: &mut v8::PinnedRef<'_, v8::TryCatch<v8::HandleScope>>,
    value: v8::Local<v8::Value>,
) -> Result<String, String> {
    let value = value.to_string(scope).ok_or_else(|| exception(scope))?;
    if value.length() > MAX_OUTPUT_BYTES {
        return Err("result limit exceeded".into());
    }
    let value = value.to_rust_string_lossy(scope);
    if value.len() > MAX_OUTPUT_BYTES {
        return Err("result limit exceeded".into());
    }
    Ok(value)
}

fn run_code_awaitable(
    isolate: &mut v8::OwnedIsolate,
    context: &v8::Global<v8::Context>,
    source: &str,
) -> Result<EvalOutcome, String> {
    use rook_protocol::execution_profile::cpu_mark;
    cpu_mark("v8.script.enter");
    v8::scope!(let handles, isolate);
    let context = v8::Local::new(handles, context);
    let scope = &mut v8::ContextScope::new(handles, context);
    v8::tc_scope!(let scope, scope);
    let source = v8::String::new(scope, source).ok_or("cannot allocate source")?;
    let base = scope
        .get_slot::<dom::HostSlot>()
        .and_then(|host| host.borrow().base_url().ok().map(String::from))
        .unwrap_or_default();
    let name = v8::String::new(scope, &base).ok_or("cannot allocate script origin")?;
    let origin = v8::ScriptOrigin::new(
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
    );
    let script =
        v8::Script::compile(scope, source, Some(&origin)).ok_or_else(|| exception(scope))?;
    mutation_observer::before_checkpoint(scope);
    let value = script.run(scope).ok_or_else(|| exception(scope));
    if !scope.is_execution_terminating() {
        if value.is_err() {
            scope.reset();
        }
        scope.perform_microtask_checkpoint();
        mutation_observer::checkpoint(scope);
    }
    if scope.is_execution_terminating() {
        return Err("execution deadline exceeded".into());
    }
    let value = value?;
    if let Ok(promise) = v8::Local::<v8::Promise>::try_from(value) {
        match promise.state() {
            v8::PromiseState::Fulfilled => {
                let resolved = promise.result(scope);
                Ok(EvalOutcome::Ready(format_js_value(scope, resolved)?))
            }
            v8::PromiseState::Rejected => {
                let err = promise.result(scope);
                let msg = err
                    .to_string(scope)
                    .map(|s| s.to_rust_string_lossy(scope))
                    .unwrap_or_else(|| "Promise rejected".into());
                Err(msg.chars().take(2048).collect())
            }
            v8::PromiseState::Pending => Ok(EvalOutcome::Pending(v8::Global::new(scope, promise))),
        }
    } else {
        Ok(EvalOutcome::Ready(format_js_value(scope, value)?))
    }
}

fn call_control(
    isolate: &mut v8::OwnedIsolate,
    context: &v8::Global<v8::Context>,
    function: &v8::Global<v8::Function>,
    kind: &'static str,
    id: usize,
    value: &str,
) -> Result<(), String> {
    use rook_protocol::execution_profile::cpu_mark;
    cpu_mark("v8.control.enter");
    v8::scope!(let handles,isolate);
    let context = v8::Local::new(handles, context);
    let scope = &mut v8::ContextScope::new(handles, context);
    v8::tc_scope!(let scope,scope);
    let function = v8::Local::new(scope, function);
    let receiver = v8::undefined(scope);
    let command = v8::String::new(scope, kind).ok_or("cannot create control kind")?;
    let id = v8::Integer::new(scope, id as i32);
    let value = v8::String::new(scope, value).ok_or("cannot create control value")?;
    mutation_observer::before_checkpoint(scope);
    // Only the host command label is recorded. Values can contain user input.
    cpu_mark(kind);
    let outcome = function.call(
        scope,
        receiver.into(),
        &[command.into(), id.into(), value.into()],
    );
    cpu_mark("v8.control.return");
    match kind {
        "dom_ready" => cpu_mark("dom_ready.return"),
        "complete" => cpu_mark("complete.return"),
        _ => {}
    }
    outcome.ok_or_else(|| exception(scope))?;
    mutation_observer::checkpoint(scope);
    match kind {
        "dom_ready" => cpu_mark("dom_ready.checkpoint"),
        "complete" => cpu_mark("complete.checkpoint"),
        _ => {}
    }
    if scope.is_execution_terminating() {
        return Err("execution deadline exceeded".into());
    }
    Ok(())
}

fn exception(scope: &mut v8::PinnedRef<'_, v8::TryCatch<v8::HandleScope>>) -> String {
    if scope.is_execution_terminating() {
        return "execution deadline exceeded".into();
    }
    match scope.exception().and_then(|value| value.to_string(scope)) {
        Some(value) if value.length() <= 2048 => value.to_rust_string_lossy(scope),
        _ => "JavaScript exception (detail omitted)".into(),
    }
}

fn log(scope: &mut v8::PinScope, args: v8::FunctionCallbackArguments, _: v8::ReturnValue) {
    let Some(console) = scope.get_slot::<ConsoleSlot>().cloned() else {
        scope.terminate_execution();
        return;
    };
    let mut line = String::new();
    for index in 0..args.length() {
        let arg = args.get(index);
        let Some(text) = arg.to_string(scope) else {
            return;
        };
        if text.length() > MAX_OUTPUT_BYTES {
            console.borrow_mut().exceeded = true;
            scope.terminate_execution();
            return;
        }
        let text = if arg.is_number()
            && arg
                .number_value(scope)
                .is_some_and(|n| n == 0.0 && n.is_sign_negative())
        {
            "-0".to_owned()
        } else {
            text.to_rust_string_lossy(scope)
        };
        // No RefCell borrow may survive a V8 conversion: toString can reenter log.
        let total = console
            .borrow()
            .bytes
            .saturating_add(line.len())
            .saturating_add(text.len())
            .saturating_add(usize::from(index > 0))
            .saturating_add(1);
        if total > MAX_OUTPUT_BYTES {
            console.borrow_mut().exceeded = true;
            scope.terminate_execution();
            return;
        }
        if index > 0 {
            line.push(' ');
        }
        line.push_str(&text);
    }
    let mut console = console.borrow_mut();
    if console.bytes.saturating_add(line.len()).saturating_add(1) > MAX_OUTPUT_BYTES {
        console.exceeded = true;
        drop(console);
        scope.terminate_execution();
        return;
    }
    console.bytes += line.len() + 1;
    console.lines.push(line);
    rook_protocol::execution_profile::console_written();
}
