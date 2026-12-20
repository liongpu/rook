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
mod encoding;
mod fetch;
mod site;
pub use cookies::{CookieAccess, CookieStore};
mod form;
mod resource;
#[cfg(test)]
mod tls_gate;
mod transport;
pub use fetch::FetchContext;
pub use resource::TextResource;
pub type Result<T> = std::result::Result<T, String>;
const NAV_TIMEOUT: Duration = Duration::from_secs(10);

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

#[derive(Default, Clone)]
pub struct Policy {
    loopback_origins: BTreeSet<String>,
}
impl Policy {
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
        // Drive this fetch and its preflights/redirects on that thread.
        tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .map_err(|e| format!("HTTP runtime failed: {e}"))?
            .block_on(self.fetch_raw_async(input, limit, budget, script, fetch, form))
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
            let remaining = budget
                .min(NAV_TIMEOUT)
                .checked_sub(started.elapsed())
                .ok_or("navigation deadline exceeded")?;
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
            let mut response = transport
                .send_checked(&url, &method, &headers, body, remaining, &active)
                .await?;
            if cookie_eligible {
                self.cookies
                    .response(&url, response.headers(), &cookie_access, &|| {
                        self.cookie_live() && active()
                    });
            }
            if let Some(script) = script.as_deref() {
                script.check_response(&url, response.headers())?;
            }
            if let Some(fetch) = fetch.as_deref_mut() {
                fetch.check_response(&url, response.headers())?;
            }
            let status = response.status().as_u16();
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
                    });
                }
                if hop == 5 {
                    return Err("redirect limit exceeded".into());
                }
                let location = response
                    .headers()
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
                transport.discard_unread(&response);
                url = checked_url(next.as_str())?;
                continue;
            }
            let mime = response
                .headers()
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
            let scripts_allowed = !response
                .headers()
                .get_all("content-security-policy")
                .iter()
                .any(|v| !v.as_bytes().is_empty());
            let stylesheet_policy = (script.is_none() && fetch.is_none()).then(|| {
                rook_protocol::StylesheetPolicy::from_response_headers(
                    response
                        .headers()
                        .get_all("content-security-policy")
                        .iter()
                        .map(|value| value.as_bytes()),
                )
            });
            let frame_policy = if script.is_none() && fetch.is_none() {
                rook_protocol::FramePolicy::from_response_headers(
                    response
                        .headers()
                        .get_all("content-security-policy")
                        .iter()
                        .map(|value| value.as_bytes()),
                )
            } else {
                Default::default()
            };
            if let Some(embedding) = &self.embedding {
                embedding.check_response(&url, &frame_policy, response.headers())?;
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
                csp::inline_sha256(response.headers())
            } else {
                Vec::new()
            };
            if !fetch.as_deref().is_some_and(|f| f.head())
                && response
                    .content_length()
                    .is_some_and(|size| size > limit as u64)
            {
                return Err("document body limit exceeded".into());
            }
            if let Some(fetch) = fetch.as_deref_mut() {
                fetch.finish(&url, status, hop, response.headers())?;
            }
            let mut body = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|e| format!("body read failed: {e}"))?
            {
                if chunk.len() > limit - body.len() {
                    return Err("document body limit exceeded".into());
                }
                body.extend_from_slice(&chunk);
            }
            return Ok(resource::Raw {
                url: url.into(),
                body,
                mime,
                status,
                scripts_allowed,
                inline_csp_sha256,
                stylesheet_policy,
                frame_policy,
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
