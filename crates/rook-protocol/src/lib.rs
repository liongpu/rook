pub mod execution_profile;
pub mod startup_profile;
use serde::{Deserialize, Serialize};
mod fetch_request;
mod source_stream;
mod storage;
mod style_policy;
pub use fetch_request::{
    cors_safelisted_header, forbidden_request_header, no_cors_header, normalize_method,
    valid_http_token,
};
pub use source_stream::*;
pub use storage::*;
pub use style_policy::{FramePolicy, StyleAccess, StylesheetPolicy};

pub const USER_AGENT: &str = concat!(
    "Rook/",
    env!("CARGO_PKG_VERSION"),
    " (Rust browser foundation)"
);
pub const LANGUAGE: &str = "en-US";

pub const MAX_SOURCE_BYTES: usize = 64 * 1024;
pub const MAX_SCRIPT_RESOURCE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_PAGE_SCRIPT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_REQUEST_BYTES: usize = 512 * 1024;
pub const MAX_RESPONSE_BYTES: usize = 512 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 64 * 1024;
pub const MAX_ORIGIN_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
pub const EXECUTION_TIMEOUT_MS: u64 = 250;
pub const WORKER_TIMEOUT_MS: u64 = 3_000;
// Private broker/worker startup barrier, before any request/probe/page input.
// Version 2 requires the bounded Rust allocator in the paired worker.
pub const WORKER_BOOTSTRAP_READY: &[u8] = b"rook-worker-ready-v2\n";
pub const PARENT_BOOTSTRAP_START: &[u8] = b"rook-parent-start-v1\n";
pub const PARENT_BOOTSTRAP_PRIME: &[u8; PARENT_BOOTSTRAP_START.len()] = b"rook-parent-prime-v1\n";
pub const WORKER_CPU_SECONDS: u64 = 30;
// The broker's cumulative sampler remains the first limit. The kernel's
// process-local ceiling also applies when the broker is off CPU.
pub const WORKER_CPU_CEILING_SECONDS: u64 = WORKER_CPU_SECONDS + 1;
pub const WORKER_RUST_HEAP_BYTES: usize = 224 * 1024 * 1024;
pub const HEAP_LIMIT_BYTES: usize = 32 * 1024 * 1024;

/// Bounded NDJSON framing, including before deserialization. An oversized or
/// unterminated frame closes the transport; do not try to resynchronize it.
pub fn read_frame(
    reader: &mut impl std::io::BufRead,
    limit: usize,
) -> Result<Option<Vec<u8>>, String> {
    let mut frame = Vec::new();
    loop {
        let chunk = reader.fill_buf().map_err(|e| e.to_string())?;
        if chunk.is_empty() {
            return if frame.is_empty() {
                Ok(None)
            } else {
                Err("unterminated JSON frame".into())
            };
        }
        let end = chunk.iter().position(|&c| c == b'\n');
        let count = end.map_or(chunk.len(), |index| index + 1);
        if frame.len().saturating_add(count) > limit {
            return Err("JSON frame size limit exceeded".into());
        }
        frame.extend_from_slice(&chunk[..count]);
        reader.consume(count);
        if end.is_some() {
            return Ok(Some(frame));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}
impl Default for Viewport {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
        }
    }
}
impl Viewport {
    pub fn validate(self) -> Result<Self, String> {
        if !(1..=16384).contains(&self.width) || !(1..=16384).contains(&self.height) {
            Err("viewport dimensions must be 1..16384 CSS pixels".into())
        } else {
            Ok(self)
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotPage {
    pub offset: usize,
    pub revision: u64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// Broker-only provenance, never accepted from a JSON client or sent to a page.
    #[serde(skip)]
    pub storage_origin: Option<String>,
    /// Verified response-header grants, sent only in private document load commands.
    #[serde(skip)]
    pub inline_csp_sha256: Vec<[u8; 32]>,
    /// Response-header policy belongs to the trusted broker only.
    #[serde(skip)]
    pub stylesheet_policy: Option<StylesheetPolicy>,
    /// Trusted user-configured compatibility profile overrides (broker-only).
    #[serde(skip)]
    pub user_agent_override: Option<String>,
    #[serde(skip)]
    pub language_override: Option<String>,
    #[serde(default)]
    pub viewport: Option<Viewport>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub html: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub actions: Vec<Action>,
    #[serde(default)]
    pub scripts_allowed: Option<bool>,
    /// Trusted browser setting; CSP does not change the HTML parser flag.
    #[serde(default)]
    pub scripting_enabled: Option<bool>,
    /// Buffered transport decoder metadata; trusted Unicode loads default to UTF-8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_encoding: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub decoding_errors: bool,
    #[serde(default)]
    pub capture_snapshot: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_page: Option<SnapshotPage>,
    /// Managed documents can wait for eager iframe notifications before window load.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manage_frame_load: bool,
    /// Depth of the broker-managed document in its frame tree.
    #[serde(default, skip_serializing_if = "zero_depth")]
    pub frame_depth: u8,
    /// The broker can consume document requests while this managed parser waits.
    #[serde(default, skip_serializing_if = "no_frame_prefetch")]
    pub frame_prefetch_limit: usize,
    #[serde(default)]
    pub resource_reply: Option<ResourceReply>,
}

fn no_frame_prefetch(limit: &usize) -> bool {
    *limit == 0
}

fn zero_depth(depth: &u8) -> bool {
    *depth == 0
}

pub const MAX_INLINE_CSP_HASHES: usize = 32;

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryScroll {
    pub x: f64,
    pub y: f64,
}

impl HistoryScroll {
    pub fn is_valid(self) -> bool {
        (0.0..=10_000_000.0).contains(&self.x) && (0.0..=10_000_000.0).contains(&self.y)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    InspectFrame {
        node: usize,
        revision: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layout_since: Option<u64>,
    },
    DiscoverFrames {
        since: Option<FrameStamp>,
    },
    FrameLoadEvents {
        parent_url: String,
        events: Vec<FrameLoadEvent>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finish_if_unchanged: Option<FrameStamp>,
    },
    ReleaseFrameLoad {
        parent_url: String,
        if_unchanged: Option<FrameStamp>,
    },
    #[serde(skip)]
    FrameMessage(FrameMessageDelivery),
    Scroll {
        node: Option<usize>,
        revision: Option<u64>,
        x: f64,
        y: f64,
        #[serde(default)]
        relative: bool,
    },
    RestoreHistoryScroll {
        offset: HistoryScroll,
    },
    RenderSvg,
    RenderPdf,
    InspectA11y {
        #[serde(default = "default_true")]
        visible_only: bool,
    },
    ExtractMarkdown {
        #[serde(default)]
        selector: Option<String>,
    },
    ExtractMetadata,
    RenderPng,
    RenderChildSurface,
    RenderComposedChildSurface,
    BeginFrameComposition {
        nodes: Vec<usize>,
    },
    UploadFrameSurface {
        node: usize,
        viewport: Viewport,
        total_bytes: usize,
        offset: usize,
        data: String,
    },
    RenderComposedPng,
    RouteFramePoint {
        frame: String,
        x: f64,
        y: f64,
    },
    ClickPoint {
        frame: String,
        x: f64,
        y: f64,
    },
    ReadPng {
        frame: String,
        offset: usize,
        length: usize,
    },
    SetViewport {
        viewport: Viewport,
    },
    Evaluate {
        source: String,
        #[serde(default)]
        await_promise: bool,
    },
    HoverNode {
        node: usize,
        revision: u64,
    },
    SelectOptionNode {
        node: usize,
        revision: u64,
        #[serde(default)]
        value: Option<String>,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        index: Option<usize>,
    },
    Click {
        selector: String,
    },
    Fill {
        selector: String,
        value: String,
    },
    ClickNode {
        node: usize,
        revision: u64,
    },
    FillNode {
        node: usize,
        revision: u64,
        value: String,
    },
    FillContactNode {
        node: usize,
        revision: u64,
        field: rook_dom::ContactField,
        value: String,
    },
    FocusNode {
        node: usize,
        revision: u64,
    },
    PressKeyNode {
        node: usize,
        revision: u64,
        key: String,
        #[serde(default)]
        modifiers: Vec<KeyModifier>,
    },
    PressKeyCurrent {
        key: String,
        #[serde(default)]
        modifiers: Vec<KeyModifier>,
    },
    TypeTextNode {
        node: usize,
        revision: u64,
        text: String,
    },
    SelectTextNode {
        node: usize,
        revision: u64,
        start: u32,
        end: u32,
        direction: String,
    },
    Query {
        selector: String,
    },
    Extract {
        selector: String,
    },
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameSource {
    Blank,
    Url(String),
    Inline(String),
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrameDescriptor {
    pub source: FrameSource,
    pub parent_url: String,
    pub sandboxed: bool,
    pub viewport: Option<Viewport>,
    pub layout_revision: u64,
    pub signature: [u8; 32],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrameStamp {
    pub revision: u64,
    pub view: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrameDiscovery {
    pub stamp: FrameStamp,
    pub parent_url: String,
    pub candidates: Vec<FrameCandidate>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrameCandidate {
    pub node: usize,
    pub signature: [u8; 32],
    pub eligible: bool,
    pub lazy: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrameLoadEvent {
    pub node: usize,
    pub signature: [u8; 32],
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FramePrefetches {
    pub parent_url: String,
    pub targets: Vec<FramePrefetchTarget>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FramePrefetchTarget {
    pub node: usize,
    pub url: String,
    pub sandboxed: bool,
    pub signature: [u8; 32],
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrameCompositionLayout {
    pub revision: u64,
    pub frames: Vec<VisibleFrame>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VisibleFrame {
    pub node: usize,
    pub viewport: Option<Viewport>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FramePoint {
    pub node: usize,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum KeyModifier {
    Shift,
    Control,
    Alt,
    Meta,
}
pub fn key_modifier_mask(modifiers: &[KeyModifier]) -> Result<u8, String> {
    let mut mask = 0;
    for modifier in modifiers {
        let bit = match modifier {
            KeyModifier::Shift => 1,
            KeyModifier::Control => 2,
            KeyModifier::Alt => 4,
            KeyModifier::Meta => 8,
        };
        if mask & bit != 0 {
            return Err("duplicate keyboard modifier".into());
        }
        mask |= bit;
    }
    Ok(mask)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(
    tag = "command",
    content = "request",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum WorkerCommand {
    Load {
        generation: u64,
        request: Request,
        #[serde(default)]
        storage: StorageSeed,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        inline_csp_sha256: Vec<[u8; 32]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style_access: Option<StyleAccess>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user_agent_override: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language_override: Option<String>,
    },
    DocumentStart {
        generation: u64,
        bytes: usize,
        request: Request,
        storage: StorageSeed,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        inline_csp_sha256: Vec<[u8; 32]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style_access: Option<StyleAccess>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user_agent_override: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language_override: Option<String>,
    },
    Execute(Request),
    InspectParserFrame {
        node: usize,
    },
    CheckFrameBinding {
        parent_url: String,
        binding: FrameLoadEvent,
    },
    DeliverFrameMessage {
        generation: u64,
        delivery: FrameMessageDelivery,
    },
    Resume {
        generation: u64,
        reply: ResourceReply,
    },
    Deliver {
        generation: u64,
        reply: ResourceReply,
    },
    SourceStart {
        generation: u64,
        resume: bool,
        bytes: usize,
        reply: ResourceReply,
    },
    SourceChunk {
        generation: u64,
        token: u64,
        offset: usize,
        source: String,
    },
    SourceEnd {
        generation: u64,
        token: u64,
    },
    DeliverCookie {
        reply: CookieDelivery,
    },
    DeliverHistory {
        reply: HistoryDelivery,
    },
    DeliverFetch {
        generation: u64,
        reply: FetchReply,
    },
    Wait {
        selector: Option<String>,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        text_gone: Option<String>,
        #[serde(default)]
        network_idle: bool,
        #[serde(default)]
        await_promise: bool,
        document_complete: bool,
        timeout_ms: u64,
        capture_snapshot: bool,
    },
    /// Unnumbered broker wake for the matching in-flight wait.
    WakeWait {
        wait_id: u64,
    },
    Reset,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub ok: bool,
    pub result: Option<String>,
    pub console: Vec<String>,
    pub error: Option<String>,
    pub v8_version: String,
    pub execution_us: u128,
    pub heap_used_bytes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<rook_dom::Snapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form_submission: Option<FormSubmission>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dom_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_request: Option<ScriptRequest>,
    #[serde(default)]
    pub realm_valid: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition_met: Option<bool>,
    #[serde(default)]
    pub interrupted_by_navigation: bool,
    #[serde(default)]
    pub document_complete: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_stamp: Option<FrameStamp>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub frame_load_pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_prefetches: Option<FramePrefetches>,
    /// Private reset reply metadata for the document being retired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_history_scroll: Option<HistoryScroll>,
    /// True when `evaluate(await_promise=true)` returned an unsettled Promise
    /// that the broker should poll via `WorkerCommand::Wait { await_promise: true }`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pending_promise: bool,
}

impl Response {
    pub fn failure(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            result: None,
            console: Vec::new(),
            error: Some(error.into()),
            v8_version: String::new(),
            execution_us: 0,
            heap_used_bytes: 0,
            snapshot: None,
            navigation: None,
            form_submission: None,
            url: None,
            http_status: None,
            warnings: Vec::new(),
            dom_revision: None,
            resource_request: None,
            realm_valid: false,
            condition_met: None,
            interrupted_by_navigation: false,
            document_complete: false,
            frame_stamp: None,
            frame_load_pending: false,
            frame_prefetches: None,
            saved_history_scroll: None,
            pending_promise: false,
        }
    }
}

fn default_true() -> bool {
    true
}

pub const MAX_SCRIPT_RESOURCES: usize = 16;
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CorsMode {
    #[default]
    None,
    Anonymous,
    Credentials,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ModuleKind {
    #[default]
    JavaScript,
    Json,
}
pub const MAX_IMAGE_RESOURCES: usize = 32;
pub const IMAGE_TOKEN_START: u64 = STYLE_TOKEN_START + MAX_STYLE_RESOURCES as u64;
pub const MAX_MASK_RESOURCES: usize = 32;
pub const MASK_TOKEN_START: u64 = IMAGE_TOKEN_START + MAX_IMAGE_RESOURCES as u64;
pub const MAX_RESOURCES: usize =
    MAX_SCRIPT_RESOURCES + MAX_STYLE_RESOURCES + MAX_IMAGE_RESOURCES + MAX_MASK_RESOURCES;
pub const MAX_IMAGE_BYTES: usize = 192 * 1024;
pub const MAX_IMAGE_TOTAL_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_STYLE_RESOURCES: usize = 32;
pub const STYLE_TOKEN_START: u64 = MAX_SCRIPT_RESOURCES as u64 + 1;
pub const MAX_STYLE_TOTAL_BYTES: usize = 256 * 1024;
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    #[default]
    Script,
    Stylesheet,
    Image,
    Mask,
}
impl ResourceKind {
    pub fn binary(self) -> bool {
        matches!(self, Self::Image | Self::Mask)
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptRequest {
    /// Canonical fallback selected by native preparation; modules/images omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_encoding: Option<String>,
    #[serde(default)]
    pub kind: ResourceKind,
    pub token: u64,
    pub url: String,
    pub cors: CorsMode,
    pub integrity: Option<String>,
    #[serde(default)]
    pub module: bool,
    #[serde(default)]
    pub module_kind: ModuleKind,
}
impl ScriptRequest {
    pub fn validate_encoding_metadata(&self) -> Result<(), String> {
        if let Some(label) = &self.fallback_encoding
            && (self.module
                || self.kind.binary()
                || label.is_empty()
                || label.len() > 63
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
        {
            return Err("invalid resource encoding metadata".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ImageSource {
    pub mime: String,
    pub data: String,
    pub bytes: usize,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceReply {
    /// Broker-selected encoding for stylesheet import environments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageSource>,
    pub token: u64,
    pub source: Option<String>,
    pub error: Option<String>,
    /// Final response URL is supplied by the broker, not page JavaScript.
    #[serde(default)]
    pub url: Option<String>,
}

/// MIME essence matching shared by tag preparation and HTTP resource checks.
/// HTTP parameters must be removed by the caller; script type parameters are
/// deliberately not accepted as an essence match.
pub fn is_javascript_mime(input: &str) -> bool {
    matches!(
        input,
        "text/javascript"
            | "application/javascript"
            | "application/ecmascript"
            | "text/ecmascript"
            | "application/x-javascript"
            | "application/x-ecmascript"
            | "text/x-javascript"
            | "text/x-ecmascript"
            | "text/jscript"
            | "text/livescript"
            | "text/javascript1.0"
            | "text/javascript1.1"
            | "text/javascript1.2"
            | "text/javascript1.3"
            | "text/javascript1.4"
            | "text/javascript1.5"
    )
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "event",
    content = "data",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum WorkerOutput {
    /// Native execution is bracketed separately from queued input and HTTP waits.
    ExecutionWindow {
        sequence: u64,
        remaining_us: Option<u64>,
    },
    FrameMessage {
        generation: u64,
        message: FrameMessage,
    },
    History {
        generation: u64,
        request: HistoryRequest,
    },
    Cookie {
        generation: u64,
        request: CookieRequest,
    },
    Storage {
        generation: u64,
        change: StorageChange,
    },
    Reply {
        id: u64,
        response: Box<Response>,
    },
    Resource {
        generation: u64,
        request: ScriptRequest,
    },
    CancelFetch {
        generation: u64,
        token: u64,
    },
    Fetch {
        generation: u64,
        request: FetchRequest,
    },
}

pub const MAX_FRAME_MESSAGES: u64 = 64;
pub const MAX_FRAME_MESSAGE_BYTES: usize = 8 * 1024;
pub const MAX_FRAME_MESSAGE_TOTAL_BYTES: usize = 128 * 1024;
pub const MAX_FRAME_DEPTH: u8 = 3;
pub const MAX_FRAME_ENDPOINTS: usize = 64;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FrameMessagePeer {
    Local,
    Ancestor { levels: u8 },
    Child { node: usize, signature: [u8; 32] },
    Endpoint { id: usize },
}

impl FrameMessagePeer {
    pub fn valid(&self) -> bool {
        match self {
            Self::Local => true,
            Self::Ancestor { levels } => (1..=MAX_FRAME_DEPTH).contains(levels),
            Self::Child { node, .. } => (1..rook_dom::MAX_NODES).contains(node),
            Self::Endpoint { id } => (1..=MAX_FRAME_ENDPOINTS).contains(id),
        }
    }
}

#[cfg(test)]
#[test]
fn frame_peers_bound_ancestor_addresses_and_endpoint_ids() {
    assert!(
        FrameMessagePeer::Ancestor {
            levels: MAX_FRAME_DEPTH
        }
        .valid()
    );
    assert!(!FrameMessagePeer::Ancestor { levels: 0 }.valid());
    assert!(
        !FrameMessagePeer::Ancestor {
            levels: MAX_FRAME_DEPTH + 1
        }
        .valid()
    );
    assert!(
        FrameMessagePeer::Endpoint {
            id: MAX_FRAME_ENDPOINTS
        }
        .valid()
    );
    assert!(!FrameMessagePeer::Endpoint { id: 0 }.valid());
    assert!(
        !FrameMessagePeer::Endpoint {
            id: MAX_FRAME_ENDPOINTS + 1
        }
        .valid()
    );
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrameMessage {
    pub token: u64,
    pub target: FrameMessagePeer,
    pub target_origin: String,
    pub data: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrameMessageDelivery {
    pub source: FrameMessagePeer,
    pub origin: String,
    pub data: String,
}

/// A bounded graph from which a receiving realm reconstructs its own data.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrameClone {
    root: CloneAtom,
    nodes: Vec<CloneNode>,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum CloneAtom {
    Null,
    Undefined,
    True,
    False,
    Number(f64),
    NegativeZero,
    Nan,
    Infinity,
    NegativeInfinity,
    String(String),
    Utf16(Vec<u16>),
    Bigint(String),
    Ref(usize),
}

impl CloneAtom {
    fn valid(&self, nodes: usize) -> bool {
        match self {
            Self::Ref(index) => *index < nodes,
            Self::Bigint(value) => {
                let digits = value.strip_prefix('-').unwrap_or(value);
                !digits.is_empty()
                    && digits.len() <= 1024
                    && digits.bytes().all(|x| x.is_ascii_digit())
            }
            Self::Number(value) => value.is_finite(),
            Self::String(value) => value.len() <= MAX_FRAME_MESSAGE_BYTES,
            Self::Utf16(value) => value.len() <= 4096,
            _ => true,
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CloneKey {
    String(String),
    Utf16(Vec<u16>),
}

impl CloneKey {
    fn valid(&self) -> bool {
        match self {
            Self::String(s) => s.len() <= MAX_FRAME_MESSAGE_BYTES,
            Self::Utf16(units) => {
                units.len() <= 4096
                    && char::decode_utf16(units.iter().copied()).any(|unit| unit.is_err())
            }
        }
    }

    fn array_property(&self, length: usize) -> bool {
        let Self::String(key) = self else { return true };
        key != "length"
            && key.parse::<u32>().ok().is_none_or(|index| {
                index == u32::MAX || index.to_string() != *key || (index as usize) < length
            })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum CloneNode {
    Object {
        props: Vec<(CloneKey, CloneAtom)>,
    },
    Array {
        length: usize,
        props: Vec<(CloneKey, CloneAtom)>,
    },
    Map {
        entries: Vec<(CloneAtom, CloneAtom)>,
    },
    Set {
        entries: Vec<CloneAtom>,
    },
    Date {
        time: Option<f64>,
    },
    Regexp {
        source: String,
        flags: String,
    },
    Buffer {
        bytes: Vec<u8>,
    },
    View {
        buffer: usize,
        offset: usize,
        length: usize,
        name: String,
    },
}

impl CloneNode {
    fn valid(&self, nodes: &[Self]) -> bool {
        let count = nodes.len();
        let props_valid = |props: &[(CloneKey, CloneAtom)]| {
            props
                .iter()
                .all(|(key, value)| key.valid() && value.valid(count))
        };
        match self {
            Self::Object { props } => props_valid(props),
            Self::Array { length, props } => {
                *length <= 4096
                    && props_valid(props)
                    && props.iter().all(|(key, _)| key.array_property(*length))
            }
            Self::Map { entries } => entries
                .iter()
                .all(|(key, value)| key.valid(count) && value.valid(count)),
            Self::Set { entries } => entries.iter().all(|entry| entry.valid(count)),
            Self::Date { time } => time.is_none_or(f64::is_finite),
            Self::Regexp { source, flags } => {
                source.len() <= MAX_FRAME_MESSAGE_BYTES
                    && flags.len() <= 8
                    && flags.bytes().all(|flag| b"dgimsuvy".contains(&flag))
            }
            Self::Buffer { bytes } => bytes.len() <= MAX_FRAME_MESSAGE_BYTES,
            Self::View {
                buffer,
                offset,
                length,
                name,
            } => {
                let width = match name.as_str() {
                    "DataView" | "Int8Array" | "Uint8Array" | "Uint8ClampedArray" => 1,
                    "Int16Array" | "Uint16Array" | "Float16Array" => 2,
                    "Int32Array" | "Uint32Array" | "Float32Array" => 4,
                    "BigInt64Array" | "BigUint64Array" | "Float64Array" => 8,
                    _ => return false,
                };
                let Some(Self::Buffer { bytes }) = nodes.get(*buffer) else {
                    return false;
                };
                offset % width == 0
                    && length
                        .checked_mul(width)
                        .and_then(|size| offset.checked_add(size))
                        .is_some_and(|end| end <= bytes.len())
            }
        }
    }
}

pub fn valid_frame_clone(data: &str) -> bool {
    if data.len() > MAX_FRAME_MESSAGE_BYTES {
        return false;
    }
    serde_json::from_str::<FrameClone>(data).is_ok_and(|graph| {
        let count = graph.nodes.len();
        count <= 256
            && graph.root.valid(count)
            && graph.nodes.iter().all(|node| node.valid(&graph.nodes))
    })
}

#[cfg(test)]
#[test]
fn frame_clone_validates_graph_references_and_binary_view_bounds() {
    let graph = |nodes: serde_json::Value| {
        serde_json::json!({"root":{"kind":"ref","value":0},"nodes":nodes}).to_string()
    };
    assert!(valid_frame_clone(&graph(serde_json::json!([
        {"kind":"object","props":[["cycle",{"kind":"ref","value":0}]]}
    ]))));
    assert!(!valid_frame_clone(&graph(serde_json::json!([
        {"kind":"object","props":[["absent",{"kind":"ref","value":1}]]}
    ]))));
    for (offset, length) in [(2, 1), (1, 1), (2, usize::MAX)] {
        let data = graph(serde_json::json!([
            {"kind":"view","name":"Uint16Array","buffer":1,"offset":offset,"length":length},
            {"kind":"buffer","bytes":[0,0,0,0]}
        ]));
        assert_eq!(valid_frame_clone(&data), (offset, length) == (2, 1));
    }
    assert!(!valid_frame_clone(&graph(serde_json::json!([
        {"kind":"array","length":1,"props":[["length",{"kind":"number","value":10000000}]]}
    ]))));
}

pub const MAX_FETCH_REQUESTS: usize = 16;
pub const MAX_FETCH_BODY_BYTES: usize = 64 * 1024;
pub const MAX_FETCH_TOTAL_BYTES: usize = 256 * 1024;
pub const MAX_FETCH_HEADER_BYTES: usize = 16 * 1024;
pub const MAX_FETCH_REQUEST_WIRE_BYTES: usize = 384 * 1024;
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FetchRequest {
    pub token: u64,
    pub url: String,
    pub method: String,
    pub mode: String,
    pub redirect: String,
    pub credentials: String,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub body: Option<Vec<u8>>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FetchResponse {
    pub url: String,
    pub status: u16,
    pub status_text: String,
    pub response_type: String,
    pub redirected: bool,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FetchReply {
    pub token: u64,
    pub response: Option<FetchResponse>,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerInput {
    pub id: Option<u64>,
    pub command: WorkerCommand,
}

/// No arbitrary headers, credentials, paths or methods may cross this boundary.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormSubmission {
    pub method: String,
    pub content_type: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wire_body: Option<Vec<u8>>,
}
pub const MAX_FORM_BODY_BYTES: usize = 256 * 1024;
impl FormSubmission {
    pub fn body_bytes(&self) -> &[u8] {
        self.wire_body.as_deref().unwrap_or(self.body.as_bytes())
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.wire_body.is_some() && !self.body.is_empty() {
            return Err("ambiguous form body representation".into());
        }
        if self.body_bytes().len() > MAX_FORM_BODY_BYTES {
            return Err("form body limit exceeded".into());
        }
        if self.method == "GET" && self.body_bytes().is_empty() && self.content_type.is_empty() {
            return Ok(());
        }
        if self.method != "POST" {
            return Err("invalid form navigation method/body".into());
        }
        if matches!(
            self.content_type.as_str(),
            "application/x-www-form-urlencoded" | "text/plain"
        ) {
            return Ok(());
        }
        if let Some(boundary) = self
            .content_type
            .strip_prefix("multipart/form-data; boundary=")
            && (1..=70).contains(&boundary.len())
            && boundary
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Ok(());
        }
        Err("invalid form navigation Content-Type".into())
    }
}

/// No URL/origin/HttpOnly selector can be supplied by a document cookie call.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CookieRequest {
    pub token: u64,
    pub set: Option<String>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CookieDelivery {
    pub generation: u64,
    pub token: u64,
    pub value: Option<String>,
    pub error: Option<String>,
}

/// Same-document URL changes carry no new network/storage/cookie grant.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryRequest {
    pub token: u64,
    pub previous: String,
    pub url: String,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryDelivery {
    pub generation: u64,
    pub token: u64,
}

/// HTML's URL-rewrite restriction. Both native history and its broker check
/// this; passing it does not authorize an HTTP request or an opaque origin.
pub fn can_rewrite_document_url(current: &str, target: &str) -> bool {
    let (Ok(a), Ok(b)) = (url::Url::parse(current), url::Url::parse(target)) else {
        return false;
    };
    if a.scheme() != b.scheme()
        || a.username() != b.username()
        || a.password() != b.password()
        || a.host() != b.host()
        || a.port() != b.port()
    {
        return false;
    }
    match a.scheme() {
        "http" | "https" => true,
        "file" => a.path() == b.path(),
        _ => a.path() == b.path() && a.query() == b.query(),
    }
}

#[cfg(test)]
mod history_url_tests {
    use super::can_rewrite_document_url;
    #[test]
    fn rewrite_checks_components_not_just_origin_or_prefix() {
        for (a, b, expected) in [
            ("https://example.com/a", "https://example.com/b?q#f", true),
            ("https://example.com/a", "https://example.com:443/b", true),
            ("https://example.com/a", "http://example.com/a", false),
            ("https://example.com/a", "https://example.com.evil/a", false),
            ("https://example.com/a", "https://example.com:444/a", false),
            ("https://example.com/a", "https://user@example.com/a", false),
            (
                "https://u:p@example.com/a",
                "https://u:q@example.com/a",
                false,
            ),
            ("about:blank", "about:blank#f", true),
            ("about:blank", "about:blank?q", false),
            ("about:blank", "about:srcdoc", false),
            ("file:///a", "file:///a?q#f", true),
            ("file:///a", "file:///b", false),
            ("data:text/html,a", "data:text/html,a#f", true),
            ("data:text/html,a", "data:text/html,b", false),
            (
                "blob:https://a.test/uuid",
                "blob:https://a.test/uuid#f",
                true,
            ),
            (
                "blob:https://a.test/uuid",
                "blob:https://a.test/other",
                false,
            ),
            ("https://example.com/a", "http://[bad", false),
        ] {
            assert_eq!(can_rewrite_document_url(a, b), expected, "{a} -> {b}");
        }
    }
}
