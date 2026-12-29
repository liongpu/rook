//! Broker-side bounded HTTP(S) navigation. No page JavaScript runs in this crate.
use std::{
    collections::BTreeSet,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::{Duration, Instant},
};
use url::{Host, Url};
mod cookies;
mod csp;
pub mod diagnostics;
mod encoding;
mod fetch;
pub mod profile_crypto;
pub mod proxy_transport;
mod site;
pub use cookies::{CookieAccess, CookieStore, PersistedCookie};
pub use diagnostics::AccessDiagnostic;
pub use proxy_transport::ProxyConfig;
mod form;
mod resource;
#[cfg(test)]
mod tls_gate;
mod transport;
pub use fetch::FetchContext;
pub use resource::TextResource;
pub type Result<T> = std::result::Result<T, String>;
const NAV_TIMEOUT: Duration = Duration::from_secs(10);

/// Return the schemeful registrable site (`scheme://eTLD+1` or `scheme://ip`)
/// using Rook's pinned Public Suffix List, or `None` for non-HTTP(S) / hostless URLs.
pub fn registrable_site(url: &Url) -> Option<String> {
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return None;
    }
    Some(site::site(url))
}

/// Compute a lowercase hexadecimal SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, bytes);
    let mut out = String::with_capacity(64);
    for byte in digest.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Count the normalized HTML before allocating the escaped representation.
fn document_preformatted(text: &str) -> Result<String> {
    let mut bytes = text.len() + "<pre></pre>".len();
    for byte in text.bytes() {
        bytes += match byte {
            b'&' => 4,
            b'<' | b'>' => 3,
            _ => 0,
        };
        if bytes > rook_dom::MAX_DOCUMENT_BYTES {
            return Err("normalized document limit exceeded".into());
        }
    }
    let mut html = String::with_capacity(bytes);
    html.push_str("<pre>");
    let mut start = 0;
    for (index, byte) in text.bytes().enumerate() {
        let entity = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            _ => continue,
        };
        html.push_str(&text[start..index]);
        html.push_str(entity);
        start = index + 1;
    }
    html.push_str(&text[start..]);
    html.push_str("</pre>");
    Ok(html)
}

pub const STANDARD_WEB_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum CompatProfile {
    #[default]
    Default,
    StandardWeb,
    Custom,
}

impl CompatProfile {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::StandardWeb => "standard",
            Self::Custom => "custom",
        }
    }
}

#[derive(Clone)]
struct CachedDocument {
    etag: Option<String>,
    last_modified: Option<String>,
    body: Vec<u8>,
    mime: String,
    scripts_allowed: bool,
    inline_csp_sha256: Vec<[u8; 32]>,
    stylesheet_policy: Option<rook_protocol::StylesheetPolicy>,
    frame_policy: rook_protocol::FramePolicy,
}

#[derive(Default)]
struct EtagCache {
    entries: std::collections::BTreeMap<String, CachedDocument>,
    total_bytes: usize,
}

const MAX_ETAG_ENTRIES: usize = 32;
const MAX_ETAG_TOTAL_BYTES: usize = 2 * 1024 * 1024;

impl EtagCache {
    fn get(&self, url: &str) -> Option<CachedDocument> {
        self.entries.get(url).cloned()
    }
    fn insert(&mut self, url: String, doc: CachedDocument) {
        let size = doc.body.len();
        if size > MAX_ETAG_TOTAL_BYTES / 2 {
            return;
        }
        if let Some(old) = self.entries.remove(&url) {
            self.total_bytes = self.total_bytes.saturating_sub(old.body.len());
        }
        while self.entries.len() >= MAX_ETAG_ENTRIES
            || self.total_bytes.saturating_add(size) > MAX_ETAG_TOTAL_BYTES
        {
            let Some(first_key) = self.entries.keys().next().cloned() else {
                break;
            };
            if let Some(evicted) = self.entries.remove(&first_key) {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.body.len());
            }
        }
        self.total_bytes += size;
        self.entries.insert(url, doc);
    }
}

#[derive(Clone)]
pub struct Policy {
    loopback_origins: BTreeSet<String>,
    proxy: Option<ProxyConfig>,
    compat_profile: CompatProfile,
    user_agent: Option<String>,
    accept_language: Option<String>,
    retry_on_rate_limit: bool,
    etag_cache: Arc<Mutex<EtagCache>>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            loopback_origins: BTreeSet::new(),
            proxy: None,
            compat_profile: CompatProfile::Default,
            user_agent: None,
            accept_language: None,
            retry_on_rate_limit: true,
            etag_cache: Arc::new(Mutex::new(EtagCache::default())),
        }
    }
}

impl Policy {
    pub fn set_proxy(&mut self, raw: &str) -> Result<()> {
        self.proxy = Some(ProxyConfig::parse(raw)?);
        Ok(())
    }
    pub fn proxy(&self) -> Option<&ProxyConfig> {
        self.proxy.as_ref()
    }
    pub fn set_compat_profile(&mut self, name: &str) -> Result<()> {
        match name.trim().to_ascii_lowercase().as_str() {
            "default" | "rook" => {
                self.compat_profile = CompatProfile::Default;
                self.user_agent = None;
                Ok(())
            }
            "standard" | "standard-web" | "chrome-compat" => {
                self.compat_profile = CompatProfile::StandardWeb;
                self.user_agent = Some(STANDARD_WEB_USER_AGENT.to_owned());
                Ok(())
            }
            other => Err(format!(
                "unsupported compat profile '{other}'; use default or standard"
            )),
        }
    }
    pub fn set_user_agent(&mut self, ua: &str) -> Result<()> {
        let trimmed = ua.trim();
        if trimmed.is_empty()
            || trimmed.len() > 512
            || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f)
        {
            return Err(
                "user-agent must be 1..512 printable ASCII/UTF-8 bytes without controls".into(),
            );
        }
        self.compat_profile = CompatProfile::Custom;
        self.user_agent = Some(trimmed.to_owned());
        Ok(())
    }
    pub fn set_accept_language(&mut self, lang: &str) -> Result<()> {
        let trimmed = lang.trim();
        if trimmed.is_empty()
            || trimmed.len() > 128
            || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f)
        {
            return Err("accept-language must be 1..128 printable bytes".into());
        }
        self.accept_language = Some(trimmed.to_owned());
        Ok(())
    }
    pub fn set_retry_on_rate_limit(&mut self, enabled: bool) {
        self.retry_on_rate_limit = enabled;
    }
    pub fn compat_profile_name(&self) -> &'static str {
        self.compat_profile.as_str()
    }
    pub fn effective_user_agent(&self) -> Option<&str> {
        self.user_agent.as_deref()
    }
    pub fn effective_accept_language(&self) -> Option<&str> {
        self.accept_language.as_deref()
    }
    pub fn effective_navigator_language(&self) -> Option<String> {
        let lang = self.accept_language.as_deref()?;
        let primary = lang.split(',').next()?.split(';').next()?.trim();
        (!primary.is_empty()).then(|| primary.to_owned())
    }
    pub fn allow_loopback_origin(&mut self, input: &str) -> Result<()> {
        let url = checked_url(input)?;
        if !matches!(url.host(),Some(Host::Ipv4(ip)) if ip.is_loopback())
            && !matches!(url.host(),Some(Host::Ipv6(ip)) if ip.is_loopback())
        {
            return Err("loopback capability must use a literal loopback IP".into());
        }
        self.loopback_origins
            .insert(url.origin().ascii_serialization());
        Ok(())
    }
    pub fn validate_proxy_target(&self, url: &Url) -> Result<()> {
        checked_url(url.as_str())?;
        let local = self
            .loopback_origins
            .contains(&url.origin().ascii_serialization());
        if !local && !matches!(url.port_or_known_default(), Some(80 | 443)) {
            return Err("public navigation port is not allowed in this milestone".into());
        }
        match url.host().ok_or("URL host missing")? {
            Host::Ipv4(ip) => {
                let ip = canonical_ip(IpAddr::V4(ip));
                if !(public_ip(ip) || (local && ip.is_loopback())) {
                    return Err("network policy blocked a non-public address via proxy".into());
                }
            }
            Host::Ipv6(ip) => {
                let ip = canonical_ip(IpAddr::V6(ip));
                if !(public_ip(ip) || (local && ip.is_loopback())) {
                    return Err("network policy blocked a non-public address via proxy".into());
                }
            }
            Host::Domain(domain) => {
                let lower = domain.trim_end_matches('.').to_ascii_lowercase();
                let is_local_name = lower == "localhost"
                    || lower.ends_with(".localhost")
                    || lower.ends_with(".local")
                    || lower.ends_with(".internal")
                    || lower == "metadata.google.internal";
                if is_local_name && !local {
                    return Err("network policy blocked local/internal domain via proxy".into());
                }
            }
        }
        Ok(())
    }

    pub fn validate(&self, url: &Url, addresses: &[SocketAddr]) -> Result<()> {
        checked_url(url.as_str())?;
        if addresses.is_empty() || addresses.len() > 64 {
            return Err("DNS result count invalid".into());
        }
        let local = self
            .loopback_origins
            .contains(&url.origin().ascii_serialization());
        if !local && !matches!(url.port_or_known_default(), Some(80 | 443)) {
            return Err("public navigation port is not allowed in this milestone".into());
        }
        for address in addresses {
            if address.port() != url.port_or_known_default().ok_or("URL port missing")? {
                return Err("resolved port mismatch".into());
            }
            let ip = canonical_ip(address.ip());
            if !(public_ip(ip) || (local && ip.is_loopback())) {
                return Err("network policy blocked a non-public address".into());
            }
        }
        Ok(())
    }
}

fn checked_url(input: &str) -> Result<Url> {
    if input.len() > 4096 {
        return Err("URL byte limit exceeded".into());
    }
    let url = Url::parse(input).map_err(|e| format!("invalid URL: {e}"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err("only HTTP/HTTPS navigation is supported".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("credentials in URLs are not allowed".into());
    }
    Ok(url)
}
fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(ip) => ip
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(ip)),
        _ => ip,
    }
}
fn public_ip(ip: IpAddr) -> bool {
    match canonical_ip(ip) {
        IpAddr::V4(ip) => {
            let n = u32::from(ip);
            for (base, bits) in [
                (0x00000000, 8),
                (0x0a000000, 8),
                (0x64400000, 10),
                (0x7f000000, 8),
                (0xa9fe0000, 16),
                (0xac100000, 12),
                (0xc0000000, 24),
                (0xc0000200, 24),
                (0xc0586300, 24),
                (0xc0a80000, 16),
                (0xc6120000, 15),
                (0xc6336400, 24),
                (0xcb007100, 24),
                (0xe0000000, 3),
            ] {
                let mask = u32::MAX << (32 - bits);
                if n & mask == base & mask {
                    return false;
                }
            }
            true
        }
        IpAddr::V6(ip) => {
            let n = u128::from(ip);
            // Conservative global-unicast-only policy, excluding special-use,
            // documentation and transition mechanisms. Some globally routed
            // anycast exceptions are deliberately rejected until reviewed.
            if n >> (128 - 3) != 1 {
                return false;
            }
            for (base, bits) in [
                (0x20010000000000000000000000000000, 23),
                (0x20010db8000000000000000000000000, 32),
                (0x20020000000000000000000000000000, 16),
                (0x3fff0000000000000000000000000000, 20),
            ] {
                let mask = u128::MAX << (128 - bits);
                if n & mask == base & mask {
                    return false;
                }
            }
            true
        }
    }
}

type DnsReply = mpsc::SyncSender<Result<Vec<SocketAddr>>>;
struct DnsJob {
    host: String,
    port: u16,
    reply: DnsReply,
}
#[derive(Clone)]
struct Resolver {
    queue: Arc<OnceLock<mpsc::SyncSender<DnsJob>>>,
}
impl Resolver {
    fn new() -> Self {
        Self {
            queue: Arc::new(OnceLock::new()),
        }
    }
    fn queue(&self) -> &mpsc::SyncSender<DnsJob> {
        self.queue.get_or_init(|| {
            let (queue, jobs) = mpsc::sync_channel::<DnsJob>(4);
            let jobs = Arc::new(Mutex::new(jobs));
            for _ in 0..2 {
                let jobs = jobs.clone();
                std::thread::spawn(move || {
                    loop {
                        let job = match jobs.lock() {
                            Ok(jobs) => match jobs.recv() {
                                Ok(job) => job,
                                Err(_) => return,
                            },
                            Err(_) => return,
                        };
                        let result = (job.host.as_str(), job.port)
                            .to_socket_addrs()
                            .map(|addresses| addresses.take(65).collect())
                            .map_err(|e| format!("DNS failed: {e}"));
                        let _ = job.reply.send(result);
                    }
                });
            }
            queue
        })
    }
    fn resolve(&self, url: &Url, remaining: Duration) -> Result<Vec<SocketAddr>> {
        let port = url.port_or_known_default().ok_or("URL port missing")?;
        match url.host().ok_or("URL host missing")? {
            Host::Ipv4(ip) => Ok(vec![SocketAddr::new(ip.into(), port)]),
            Host::Ipv6(ip) => Ok(vec![SocketAddr::new(ip.into(), port)]),
            Host::Domain(host) => {
                if host.len() > 253 {
                    return Err("hostname limit exceeded".into());
                }
                let (reply, result) = mpsc::sync_channel(1);
                self.queue()
                    .try_send(DnsJob {
                        host: host.into(),
                        port,
                        reply,
                    })
                    .map_err(|_| "DNS queue full/closed")?;
                result
                    .recv_timeout(remaining.min(Duration::from_secs(3)))
                    .map_err(|_| "DNS deadline exceeded")?
            }
        }
    }
}

pub struct Fetched {
    pub url: String,
    pub html: String,
    pub status: u16,
    pub scripts_allowed: bool,
    pub inline_csp_sha256: Vec<[u8; 32]>,
    pub stylesheet_policy: Option<rook_protocol::StylesheetPolicy>,
    pub frame_policy: rook_protocol::FramePolicy,
    pub encoding: String,
    pub decode_errors: bool,
    pub diagnostic: AccessDiagnostic,
}
#[derive(Clone)]
pub struct Broker {
    policy: Policy,
    resolver: Resolver,
    tls: rustls::ClientConfig,
    cookies: Arc<CookieStore>,
    cookie_authorized: bool,
    cookie_active: Option<Arc<std::sync::atomic::AtomicBool>>,
    navigation_access: Option<CookieAccess>,
    document_scripting: bool,
    embedding: Option<Arc<FrameEmbedding>>,
}

pub struct FrameEmbedding {
    parent: Url,
    policy: Arc<rook_protocol::FramePolicy>,
    ancestors: Vec<FrameAncestor>,
}

#[derive(Clone)]
struct FrameAncestor {
    url: Url,
    opaque: bool,
}

impl FrameEmbedding {
    pub fn new(
        parent: &str,
        opaque: bool,
        policy: Arc<rook_protocol::FramePolicy>,
        higher: Option<&Self>,
    ) -> Result<Self> {
        let parent = checked_url(parent)?;
        let mut ancestors = vec![FrameAncestor {
            url: parent.clone(),
            opaque,
        }];
        if let Some(higher) = higher {
            ancestors.extend(higher.ancestors.iter().cloned());
        }
        Ok(Self {
            parent,
            policy,
            ancestors,
        })
    }

    pub fn allows_srcdoc(&self) -> bool {
        self.policy.allows_srcdoc()
    }

    pub fn check_initial_source(&self, input: &str) -> Result<()> {
        let mut target = checked_url(input)?;
        target.set_fragment(None);
        if self.ancestors.iter().any(|frame| {
            let mut ancestor = frame.url.clone();
            ancestor.set_fragment(None);
            target == ancestor
        }) {
            return Err("iframe source repeats an ancestor document URL".into());
        }
        Ok(())
    }

    fn check_target(&self, destination: &Url) -> Result<()> {
        if destination.scheme() != "https"
            && self
                .ancestors
                .iter()
                .any(|frame| frame.url.scheme() == "https")
        {
            return Err("mixed-content iframe blocked".into());
        }
        if !self.policy.allows_url(&self.parent, destination) {
            return Err("parent CSP blocked iframe URL".into());
        }
        Ok(())
    }

    fn check_response(
        &self,
        document: &Url,
        policy: &rook_protocol::FramePolicy,
        headers: &reqwest::header::HeaderMap,
    ) -> Result<()> {
        if self
            .ancestors
            .iter()
            .any(|frame| !policy.allows_embedding(document, (!frame.opaque).then_some(&frame.url)))
        {
            return Err("child CSP blocked the embedding document".into());
        }
        if !policy.has_ancestors_policy()
            && headers.get_all("x-frame-options").iter().any(|header| {
                !header.to_str().is_ok_and(|value| {
                    value.trim().eq_ignore_ascii_case("sameorigin")
                        && self
                            .ancestors
                            .iter()
                            .all(|frame| !frame.opaque && document.origin() == frame.url.origin())
                })
            })
        {
            return Err("X-Frame-Options blocked the embedding document".into());
        }
        Ok(())
    }
}
impl Broker {
    pub fn new(policy: Policy) -> Result<Self> {
        let roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
        Ok(Self {
            policy,
            resolver: Resolver::new(),
            tls,
            cookies: Arc::new(CookieStore::default()),
            cookie_authorized: true,
            cookie_active: None,
            navigation_access: None,
            document_scripting: true,
            embedding: None,
        })
    }
    pub fn with_document_scripting(mut self, enabled: bool) -> Self {
        self.document_scripting = enabled;
        self
    }
    pub fn policy(&self) -> &Policy {
        &self.policy
    }
    pub fn cookie_store(&self) -> Arc<CookieStore> {
        self.cookies.clone()
    }
    pub fn with_cookie_store(
        &self,
        cookies: Arc<CookieStore>,
        authorized: bool,
        active: Option<Arc<std::sync::atomic::AtomicBool>>,
    ) -> Self {
        let mut broker = self.clone();
        broker.cookies = cookies;
        broker.cookie_authorized = authorized;
        broker.cookie_active = active;
        broker
    }
    fn cookie_live(&self) -> bool {
        self.cookie_authorized
            && self
                .cookie_active
                .as_ref()
                .is_none_or(|a| a.load(std::sync::atomic::Ordering::Acquire))
    }
    pub fn fetch(&self, input: &str) -> Result<Fetched> {
        self.fetch_navigation(input, None, true)
    }
    pub fn for_frame(&self, embedding: Arc<FrameEmbedding>) -> Self {
        let mut transport = self.clone();
        transport.cookie_authorized = false;
        transport.embedding = Some(embedding);
        transport
    }
    pub fn fetch_navigation(
        &self,
        input: &str,
        source: Option<&str>,
        browser: bool,
    ) -> Result<Fetched> {
        let destination = checked_url(input)?;
        let source = source.map(checked_url).transpose()?;
        let mut transport = self.clone();
        transport.navigation_access = Some(CookieAccess::navigation(
            &destination,
            source.as_ref(),
            browser,
        ));
        let raw = transport.fetch_raw(
            input,
            rook_dom::MAX_DOCUMENT_BYTES,
            NAV_TIMEOUT,
            None,
            None,
            None,
        )?;
        self.document_response(raw)
    }
    fn document_response(&self, raw: resource::Raw) -> Result<Fetched> {
        let decoded = encoding::document(raw.body, &raw.mime, self.document_scripting)?;
        let text = decoded.text;
        let html = match raw.mime.split(';').next().unwrap_or("").trim() {
            "text/html" => text,
            "text/plain" | "application/json" => document_preformatted(&text)?,
            _ => return Err("document media type not supported".into()),
        };
        if html.len() > rook_dom::MAX_DOCUMENT_BYTES {
            return Err("normalized document limit exceeded".into());
        }
        let sample_end = html.floor_char_boundary(html.len().min(8192));
        let parsed_url =
            Url::parse(&raw.url).unwrap_or_else(|_| Url::parse("https://invalid.local/").unwrap());
        let diagnostic = AccessDiagnostic::classify_response(
            &parsed_url,
            raw.status,
            &raw.response_headers,
            &html[..sample_end],
            raw.cache_hit,
            self.policy.proxy.is_some(),
            self.policy.compat_profile_name(),
        );
        Ok(Fetched {
            url: raw.url,
            html,
            status: raw.status,
            scripts_allowed: raw.scripts_allowed,
            inline_csp_sha256: raw.inline_csp_sha256,
            stylesheet_policy: raw.stylesheet_policy,
            frame_policy: raw.frame_policy,
            encoding: decoded.encoding.into(),
            decode_errors: decoded.malformed,
            diagnostic,
        })
    }
    fn fetch_raw(
        &self,
        input: &str,
        limit: usize,
        budget: Duration,
        script: Option<&mut resource::ResourcePolicy>,
        fetch: Option<&mut fetch::FetchPolicy>,
        form: Option<&mut form::FormPolicy>,
    ) -> Result<resource::Raw> {
        // The broker already calls transport on a bounded owning thread.
        // Reuse one single-threaded Tokio runtime per thread to avoid creating
        // and tearing down a kqueue/timer reactor on every HTTP transaction.
        thread_local! {
            static HTTP_RUNTIME: std::cell::RefCell<Option<tokio::runtime::Runtime>> =
                const { std::cell::RefCell::new(None) };
        }
        HTTP_RUNTIME.with(|slot| {
            let mut slot = slot.borrow_mut();
            let runtime = match slot.as_ref() {
                Some(rt) => rt,
                None => {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_io()
                        .enable_time()
                        .build()
                        .map_err(|e| format!("HTTP runtime failed: {e}"))?;
                    slot.insert(rt)
                }
            };
            runtime.block_on(self.fetch_raw_async(input, limit, budget, script, fetch, form))
        })
    }

    async fn fetch_raw_async(
        &self,
        input: &str,
        limit: usize,
        budget: Duration,
        mut script: Option<&mut resource::ResourcePolicy>,
        mut fetch: Option<&mut fetch::FetchPolicy<'_>>,
        mut form: Option<&mut form::FormPolicy>,
    ) -> Result<resource::Raw> {
        let mut url = checked_url(input)?;
        let started = Instant::now();
        let top_level_navigation = self.navigation_access.is_some()
            && self.embedding.is_none()
            && script.is_none()
            && fetch.is_none()
            && form.is_none();
        let mut transport = transport::Transport::new(self, top_level_navigation);
        let mut cookie_access = if let Some(script) = script.as_deref() {
            CookieAccess::resource(script.document())
        } else if let Some(fetch) = fetch.as_deref() {
            CookieAccess::resource(fetch.document())
        } else {
            self.navigation_access
                .clone()
                .unwrap_or_else(|| CookieAccess::navigation(&url, None, true))
        };
        for hop in 0..=5 {
            if started.elapsed() >= budget.min(NAV_TIMEOUT) {
                return Err("navigation deadline exceeded".into());
            }
            if let Some(embedding) = &self.embedding {
                embedding.check_target(&url)?;
            }
            if let Some(script) = script.as_deref_mut() {
                script.before(&url)?;
            }
            if let Some(fetch) = fetch.as_deref_mut() {
                fetch.before(&url)?;
            }
            if let Some(fetch) = fetch.as_deref_mut() {
                fetch
                    .preflight(&mut transport, &url, started, budget)
                    .await?;
            }
            let mut method = "GET".to_string();
            let mut headers = Vec::new();
            let mut body = None;
            if let Some(form) = form.as_deref() {
                method = form.request.method.clone();
                if method == "POST" {
                    headers.push(("content-type".into(), form.request.content_type.clone()));
                    body = Some(form.request.body_bytes());
                }
                if let Some(origin) = form.origin() {
                    headers.push(("origin".into(), origin.into()));
                }
            }
            if let Some(script) = script.as_deref()
                && let Some(origin) = script.origin_header(&url)
            {
                headers.push(("origin".into(), origin.into()));
            }
            if let Some(fetch) = fetch.as_deref() {
                method = fetch.method().into();
                headers = fetch.request_headers(&url);
                body = fetch.body();
            }
            let cookie_eligible = self.cookie_live()
                && script.as_deref().is_none_or(|p| p.cookie_credentials(&url))
                && fetch.as_deref().is_none_or(|p| p.cookie_credentials());
            let active = || {
                fetch.as_deref().is_none_or(|p| p.active())
                    && self
                        .cookie_active
                        .as_ref()
                        .is_none_or(|a| a.load(std::sync::atomic::Ordering::Acquire))
            };
            if cookie_eligible && active() {
                let value = self.cookies.request_header(
                    &url,
                    &cookie_access,
                    matches!(method.as_str(), "GET" | "HEAD"),
                );
                if !value.is_empty() {
                    headers.push(("cookie".into(), value));
                }
            }
            if let Some(fetch) = fetch.as_deref() {
                fetch.charge_upload()?;
            }
            // Inject user-authorized Compatibility Profile / Accept-Language headers
            // cleanly without touching the pinned transport.rs implementation.
            if let Some(ua) = self.policy.effective_user_agent()
                && !headers
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
            {
                headers.push(("user-agent".into(), ua.to_owned()));
            }
            if let Some(lang) = self.policy.effective_accept_language()
                && !headers
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case("accept-language"))
            {
                headers.push(("accept-language".into(), lang.to_owned()));
            }
            if self.policy.compat_profile != CompatProfile::Default && top_level_navigation {
                if !headers
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case("accept"))
                {
                    headers.push((
                        "accept".into(),
                        "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8".into(),
                    ));
                }
                headers.push(("sec-fetch-dest".into(), "document".into()));
                headers.push(("sec-fetch-mode".into(), "navigate".into()));
                headers.push(("sec-fetch-site".into(), "none".into()));
                headers.push(("upgrade-insecure-requests".into(), "1".into()));
            }
            // Conditional GET cache (ETag / Last-Modified) on top-level GET navigations.
            let cached = if top_level_navigation && method == "GET" {
                self.policy
                    .etag_cache
                    .lock()
                    .ok()
                    .and_then(|c| c.get(url.as_str()))
            } else {
                None
            };
            if let Some(entry) = &cached {
                if let Some(etag) = &entry.etag {
                    headers.push(("if-none-match".into(), etag.clone()));
                }
                if let Some(lm) = &entry.last_modified {
                    headers.push(("if-modified-since".into(), lm.clone()));
                }
            }

            let mut rate_limit_retried = false;
            let (status, resp_headers, resp_body) = loop {
                let hop_remaining = budget
                    .min(NAV_TIMEOUT)
                    .checked_sub(started.elapsed())
                    .ok_or("navigation deadline exceeded")?;
                let (st, hdrs, body_bytes) = if let Some(proxy) = &self.policy.proxy {
                    self.policy.validate_proxy_target(&url)?;
                    let pr = proxy_transport::send_via_proxy(
                        proxy,
                        &self.tls,
                        &url,
                        &method,
                        &headers,
                        body,
                        limit,
                        hop_remaining,
                        fetch.as_deref().is_some_and(|f| f.head()),
                    )?;
                    (pr.status, pr.headers, Some(pr.body))
                } else {
                    let mut response = transport
                        .send_checked(&url, &method, &headers, body, hop_remaining, &active)
                        .await?;
                    let st = response.status().as_u16();
                    let hdrs = response.headers().clone();
                    if matches!(st, 301 | 302 | 303 | 307 | 308 | 304) {
                        transport.discard_unread(&response);
                        (st, hdrs, Some(Vec::new()))
                    } else if top_level_navigation
                        && method == "GET"
                        && self.policy.retry_on_rate_limit
                        && !rate_limit_retried
                        && (st == 429 || st == 503)
                        && diagnostics::parse_retry_after(&hdrs).is_some_and(|s| s <= 3)
                    {
                        transport.discard_unread(&response);
                        let wait_s = diagnostics::parse_retry_after(&hdrs).unwrap_or(1);
                        let sleep_dur = Duration::from_secs(wait_s);
                        if started.elapsed() + sleep_dur < budget.min(NAV_TIMEOUT) {
                            rate_limit_retried = true;
                            tokio::time::sleep(sleep_dur).await;
                            continue;
                        }
                        (st, hdrs, Some(Vec::new()))
                    } else {
                        if !fetch.as_deref().is_some_and(|f| f.head())
                            && response
                                .content_length()
                                .is_some_and(|size| size > limit as u64)
                        {
                            return Err("document body limit exceeded".into());
                        }
                        let mut b = Vec::new();
                        while let Some(chunk) = response
                            .chunk()
                            .await
                            .map_err(|e| format!("body read failed: {e}"))?
                        {
                            if chunk.len() > limit - b.len() {
                                return Err("document body limit exceeded".into());
                            }
                            b.extend_from_slice(&chunk);
                        }
                        (st, hdrs, Some(b))
                    }
                };
                if top_level_navigation
                    && method == "GET"
                    && self.policy.proxy.is_some()
                    && self.policy.retry_on_rate_limit
                    && !rate_limit_retried
                    && (st == 429 || st == 503)
                    && let Some(wait_s) = diagnostics::parse_retry_after(&hdrs)
                    && wait_s <= 3
                    && started.elapsed() + Duration::from_secs(wait_s) < budget.min(NAV_TIMEOUT)
                {
                    rate_limit_retried = true;
                    tokio::time::sleep(Duration::from_secs(wait_s)).await;
                    continue;
                }
                break (st, hdrs, body_bytes.unwrap_or_default());
            };
            if cookie_eligible {
                self.cookies
                    .response(&url, &resp_headers, &cookie_access, &|| {
                        self.cookie_live() && active()
                    });
            }
            if let Some(script) = script.as_deref() {
                script.check_response(&url, &resp_headers)?;
            }
            if let Some(fetch) = fetch.as_deref_mut() {
                fetch.check_response(&url, &resp_headers)?;
            }
            if status == 304
                && let Some(hit) = cached
            {
                return Ok(resource::Raw {
                    url: url.into(),
                    body: hit.body,
                    mime: hit.mime,
                    status: 200,
                    scripts_allowed: hit.scripts_allowed,
                    inline_csp_sha256: hit.inline_csp_sha256,
                    stylesheet_policy: hit.stylesheet_policy,
                    frame_policy: hit.frame_policy,
                    response_headers: resp_headers,
                    cache_hit: true,
                });
            }
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if let Some(fetch) = fetch.as_deref_mut()
                    && fetch.redirect_response(&url, status, hop)?
                {
                    return Ok(resource::Raw {
                        url: String::new(),
                        body: Vec::new(),
                        mime: String::new(),
                        status: 0,
                        scripts_allowed: false,
                        inline_csp_sha256: Vec::new(),
                        stylesheet_policy: None,
                        frame_policy: Default::default(),
                        response_headers: resp_headers,
                        cache_hit: false,
                    });
                }
                if hop == 5 {
                    return Err("redirect limit exceeded".into());
                }
                let location = resp_headers
                    .get(reqwest::header::LOCATION)
                    .ok_or("redirect without Location")?
                    .to_str()
                    .map_err(|_| "invalid redirect Location")?;
                let next = url.join(location).map_err(|e| e.to_string())?;
                if url.scheme() == "https" && next.scheme() != "https" {
                    return Err("HTTPS downgrade redirect blocked".into());
                }
                cookie_access.redirect(&url, &next);
                if let Some(script) = script.as_deref_mut() {
                    script.redirect(&url, &next);
                }
                if let Some(fetch) = fetch.as_deref_mut() {
                    fetch.redirect(&url, &next, status);
                }
                if let Some(form) = form.as_deref_mut() {
                    form.redirect(&url, &next, status);
                }
                url = checked_url(next.as_str())?;
                continue;
            }
            let mime = resp_headers
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("text/html")
                .to_ascii_lowercase();
            if script.is_some() {
                if !(200..300).contains(&status) {
                    return Err(format!("script HTTP status {status}"));
                }
                if !script
                    .as_deref()
                    .is_some_and(|policy| policy.mime_allowed(&mime))
                {
                    return Err("script MIME type blocked (strict resource-kind policy)".into());
                }
            }
            let scripts_allowed = !resp_headers
                .get_all("content-security-policy")
                .iter()
                .any(|v| !v.as_bytes().is_empty());
            let stylesheet_policy = (script.is_none() && fetch.is_none()).then(|| {
                rook_protocol::StylesheetPolicy::from_response_headers(
                    resp_headers
                        .get_all("content-security-policy")
                        .iter()
                        .map(|value| value.as_bytes()),
                )
            });
            let frame_policy = if script.is_none() && fetch.is_none() {
                rook_protocol::FramePolicy::from_response_headers(
                    resp_headers
                        .get_all("content-security-policy")
                        .iter()
                        .map(|value| value.as_bytes()),
                )
            } else {
                Default::default()
            };
            if let Some(embedding) = &self.embedding {
                embedding.check_response(&url, &frame_policy, &resp_headers)?;
            }
            let inline_csp_sha256 = if !scripts_allowed
                && self.document_scripting
                && script.is_none()
                && fetch.is_none()
                && mime
                    .split(';')
                    .next()
                    .is_some_and(|v| v.trim() == "text/html")
            {
                csp::inline_sha256(&resp_headers)
            } else {
                Vec::new()
            };
            if let Some(fetch) = fetch.as_deref_mut() {
                fetch.finish(&url, status, hop, &resp_headers)?;
            }
            // Populate bounded conditional GET cache when ETag or Last-Modified is present.
            if top_level_navigation
                && method == "GET"
                && status == 200
                && !resp_headers
                    .get("cache-control")
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|cc| cc.to_ascii_lowercase().contains("no-store"))
            {
                let etag = resp_headers
                    .get("etag")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.trim().to_owned());
                let last_modified = resp_headers
                    .get("last-modified")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.trim().to_owned());
                if (etag.is_some() || last_modified.is_some())
                    && let Ok(mut cache) = self.policy.etag_cache.lock()
                {
                    cache.insert(
                        url.as_str().to_owned(),
                        CachedDocument {
                            etag,
                            last_modified,
                            body: resp_body.clone(),
                            mime: mime.clone(),
                            scripts_allowed,
                            inline_csp_sha256: inline_csp_sha256.clone(),
                            stylesheet_policy: stylesheet_policy.clone(),
                            frame_policy: frame_policy.clone(),
                        },
                    );
                }
            }
            return Ok(resource::Raw {
                url: url.into(),
                body: resp_body,
                mime,
                status,
                scripts_allowed,
                inline_csp_sha256,
                stylesheet_policy,
                frame_policy,
                response_headers: resp_headers,
                cache_hit: false,
            });
        }
        Err("redirect limit exceeded".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{self, Read, Write},
        net::{Ipv4Addr, TcpListener},
        thread,
    };
    fn check(input: &str) -> bool {
        let Ok(url) = checked_url(input) else {
            return false;
        };
        let Some(host) = url.host() else {
            return false;
        };
        let ip = match host {
            Host::Ipv4(ip) => ip.into(),
            Host::Ipv6(ip) => ip.into(),
            _ => Ipv4Addr::new(93, 184, 215, 14).into(),
        };
        Policy::default()
            .validate(
                &url,
                &[SocketAddr::new(ip, url.port_or_known_default().unwrap())],
            )
            .is_ok()
    }
    #[test]
    fn resolver_pool_is_lazy_shared_and_preserves_policy() {
        let resolver = Resolver::new();
        let clone = resolver.clone();
        assert!(Arc::ptr_eq(&resolver.queue, &clone.queue));
        let url = Url::parse("http://127.0.0.1/").unwrap();
        let addresses = clone.resolve(&url, Duration::from_secs(1)).unwrap();
        assert_eq!(addresses, vec!["127.0.0.1:80".parse().unwrap()]);
        assert!(resolver.queue.get().is_none());
        let url = Url::parse("http://localhost/").unwrap();
        let addresses = resolver.resolve(&url, Duration::from_secs(3)).unwrap();
        assert!(!addresses.is_empty());
        assert!(std::ptr::eq(resolver.queue(), clone.queue()));
        assert!(Policy::default().validate(&url, &addresses).is_err());
    }
    #[test]
    fn receiving_body_chunks_does_not_extend_the_fetch_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let mut policy = Policy::default();
        policy.allow_loopback_origin(&url).unwrap();
        let broker = Broker::new(policy).unwrap();
        let server = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(error) => panic!("owned HTTP accept: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            assert!(stream.read(&mut [0; 1024]).unwrap() > 0);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\nx")
                .unwrap();
            for _ in 1..20 {
                thread::sleep(Duration::from_millis(60));
                if stream.write_all(b"x").is_err() {
                    break;
                }
            }
        });
        let result = broker.fetch_raw(&url, 32, Duration::from_millis(350), None, None, None);
        server.join().unwrap();
        assert!(matches!(result, Err(error) if error.starts_with("body read failed:")));
    }
    #[test]
    fn rejects_ssrf_address_forms() {
        for url in [
            "file:///etc/passwd",
            "data:text/html,hi",
            "http://127.0.0.1/",
            "http://2130706433/",
            "http://0x7f000001/",
            "http://10.0.0.1/",
            "http://169.254.169.254/",
            "http://100.64.0.1/",
            "http://192.168.1.1/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[64:ff9b::7f00:1]/",
            "http://[2002:7f00:1::]/",
            "http://u:p@example.com/",
            "http://example.com:22/",
        ] {
            assert!(!check(url), "{url}");
        }
    }
    #[test]
    fn permits_public_and_exact_loopback_capability() {
        assert!(check("https://example.com/"));
        assert!(check("https://[2606:4700:4700::1111]/"));
        let mut policy = Policy::default();
        policy
            .allow_loopback_origin("http://127.0.0.1:4567")
            .unwrap();
        let url = Url::parse("http://127.0.0.1:4567/a").unwrap();
        assert!(
            policy
                .validate(&url, &["127.0.0.1:4567".parse().unwrap()])
                .is_ok()
        );
        let url = Url::parse("http://127.0.0.1:4568/a").unwrap();
        assert!(
            policy
                .validate(&url, &["127.0.0.1:4568".parse().unwrap()])
                .is_err()
        );
        assert!(
            policy
                .allow_loopback_origin("http://localhost:4567")
                .is_err()
        );
    }
    #[test]
    fn mixed_public_private_dns_result_is_rejected() {
        let url = Url::parse("https://example.com/").unwrap();
        assert!(
            Policy::default()
                .validate(
                    &url,
                    &[
                        "93.184.215.14:443".parse().unwrap(),
                        "127.0.0.1:443".parse().unwrap()
                    ]
                )
                .is_err()
        );
    }
}
