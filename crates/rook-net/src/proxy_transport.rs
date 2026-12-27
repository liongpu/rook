//! Explicit user-configured HTTP/HTTPS/SOCKS5 proxy transport.
//! Runs ONLY when the user explicitly supplies `--proxy <url>` (for example,
//! a corporate HTTP proxy or Cloudflare WARP running in local SOCKS5 proxy
//! mode `socks5://127.0.0.1:40000`). Uses Rook's exact pinned `rustls::ClientConfig`
//! (`rustls::ClientConnection` + `StreamOwned`, zero extra crates, no platform
//! cert verifier) and enforces strict timeouts and body bounds.
use super::Result;
use base64::Engine;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use std::{
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
    sync::Arc,
    time::{Duration, Instant},
};
use url::{Host, Url};

const MAX_HEADER_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxyScheme {
    Http,
    Socks5,
}

#[derive(Debug, Clone)]
pub struct ProxyConfig {
    pub scheme: ProxyScheme,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl ProxyConfig {
    pub fn parse(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 2048 {
            return Err("proxy URL must be 1..2048 bytes".into());
        }
        let parsed = Url::parse(trimmed).map_err(|e| format!("invalid proxy URL: {e}"))?;
        let scheme = match parsed.scheme() {
            "http" => ProxyScheme::Http,
            "socks5" | "socks5h" => ProxyScheme::Socks5,
            other => {
                return Err(format!(
                    "unsupported proxy scheme '{other}'; use http://, socks5://, or socks5h://"
                ));
            }
        };
        let host = parsed
            .host_str()
            .ok_or("proxy URL missing host")?
            .to_owned();
        let port = parsed.port().unwrap_or(match scheme {
            ProxyScheme::Http => 8080,
            ProxyScheme::Socks5 => 1080,
        });
        let username = (!parsed.username().is_empty()).then(|| parsed.username().to_owned());
        let password = parsed.password().map(str::to_owned);
        Ok(Self {
            scheme,
            host,
            port,
            username,
            password,
        })
    }

    pub fn redacted_label(&self) -> String {
        let scheme = match self.scheme {
            ProxyScheme::Http => "http",
            ProxyScheme::Socks5 => "socks5",
        };
        format!("{scheme}://{}:{}", self.host, self.port)
    }
}

pub(super) struct ProxyResponse {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn send_via_proxy(
    proxy: &ProxyConfig,
    tls: &rustls::ClientConfig,
    url: &Url,
    method: &str,
    headers: &[(String, String)],
    body: Option<&[u8]>,
    limit: usize,
    budget: Duration,
    head_only: bool,
) -> Result<ProxyResponse> {
    let deadline = Instant::now() + budget;
    let addr_str = format!("{}:{}", proxy.host, proxy.port);
    let addr = addr_str
        .to_socket_addrs()
        .map_err(|e| format!("resolve proxy {} failed: {e}", proxy.redacted_label()))?
        .next()
        .ok_or_else(|| format!("proxy {} resolved to no addresses", proxy.redacted_label()))?;

    let connect_timeout = deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1));
    let mut stream = TcpStream::connect_timeout(&addr, connect_timeout)
        .map_err(|e| format!("proxy connect failed ({}): {e}", proxy.redacted_label()))?;
    let io_timeout = deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1));
    let _ = stream.set_read_timeout(Some(io_timeout));
    let _ = stream.set_write_timeout(Some(io_timeout));

    let target_host = url.host_str().ok_or("target URL missing host")?;
    let target_port = url
        .port_or_known_default()
        .ok_or("target URL missing port")?;
    let is_https = url.scheme() == "https";

    match proxy.scheme {
        ProxyScheme::Socks5 => {
            socks5_handshake(&mut stream, proxy, target_host, target_port)?;
            if is_https {
                let tls_stream = tls_upgrade(stream, tls, target_host)?;
                http1_exchange(
                    tls_stream, url, method, headers, body, limit, head_only, false, deadline,
                )
            } else {
                http1_exchange(
                    stream, url, method, headers, body, limit, head_only, false, deadline,
                )
            }
        }
        ProxyScheme::Http => {
            if is_https {
                http_connect_tunnel(&mut stream, proxy, target_host, target_port)?;
                let tls_stream = tls_upgrade(stream, tls, target_host)?;
                http1_exchange(
                    tls_stream, url, method, headers, body, limit, head_only, false, deadline,
                )
            } else {
                let mut proxy_headers = headers.to_vec();
                if let Some(auth) = proxy_basic_auth(proxy) {
                    proxy_headers.push(("proxy-authorization".into(), auth));
                }
                http1_exchange(
                    stream,
                    url,
                    method,
                    &proxy_headers,
                    body,
                    limit,
                    head_only,
                    true,
                    deadline,
                )
            }
        }
    }
}

fn proxy_basic_auth(proxy: &ProxyConfig) -> Option<String> {
    let user = proxy.username.as_deref()?;
    let pass = proxy.password.as_deref().unwrap_or("");
    let encoded = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
    Some(format!("Basic {encoded}"))
}

fn is_http_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

fn validate_header_value(value: &str) -> Result<()> {
    if value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return Err("proxy HTTP header contains forbidden control character".into());
    }
    Ok(())
}

fn http_connect_tunnel(
    stream: &mut TcpStream,
    proxy: &ProxyConfig,
    target_host: &str,
    target_port: u16,
) -> Result<()> {
    if target_host.is_empty()
        || target_host
            .bytes()
            .any(|b| b <= 0x20 || b == 0x7f || b == b'/' || b == b'\\')
    {
        return Err("invalid target host for proxy CONNECT".into());
    }
    let host_port = format!("{target_host}:{target_port}");
    let mut req = format!("CONNECT {host_port} HTTP/1.1\r\nHost: {host_port}\r\n");
    if let Some(auth) = proxy_basic_auth(proxy) {
        req.push_str(&format!("Proxy-Authorization: {auth}\r\n"));
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("proxy CONNECT write failed: {e}"))?;
    let (status, _, _) = read_http_head(stream)?;
    if !(200..300).contains(&status) {
        return Err(format!("proxy CONNECT rejected with HTTP {status}"));
    }
    Ok(())
}

fn socks5_handshake(
    stream: &mut TcpStream,
    proxy: &ProxyConfig,
    target_host: &str,
    target_port: u16,
) -> Result<()> {
    let has_auth = proxy.username.is_some();
    if has_auth {
        stream
            .write_all(&[0x05, 0x02, 0x00, 0x02])
            .map_err(|e| format!("SOCKS5 greeting failed: {e}"))?;
    } else {
        stream
            .write_all(&[0x05, 0x01, 0x00])
            .map_err(|e| format!("SOCKS5 greeting failed: {e}"))?;
    }
    let mut method_reply = [0u8; 2];
    stream
        .read_exact(&mut method_reply)
        .map_err(|e| format!("SOCKS5 greeting reply failed: {e}"))?;
    if method_reply[0] != 0x05 {
        return Err("invalid SOCKS5 server version".into());
    }
    match method_reply[1] {
        0x00 => {}
        0x02 if has_auth => {
            let user = proxy.username.as_deref().unwrap_or("").as_bytes();
            let pass = proxy.password.as_deref().unwrap_or("").as_bytes();
            if user.len() > 255 || pass.len() > 255 {
                return Err("SOCKS5 credentials exceed 255 bytes".into());
            }
            let mut auth = Vec::with_capacity(3 + user.len() + pass.len());
            auth.push(0x01);
            auth.push(user.len() as u8);
            auth.extend_from_slice(user);
            auth.push(pass.len() as u8);
            auth.extend_from_slice(pass);
            stream
                .write_all(&auth)
                .map_err(|e| format!("SOCKS5 auth write failed: {e}"))?;
            let mut auth_reply = [0u8; 2];
            stream
                .read_exact(&mut auth_reply)
                .map_err(|e| format!("SOCKS5 auth reply failed: {e}"))?;
            if auth_reply[1] != 0x00 {
                return Err("SOCKS5 authentication rejected".into());
            }
        }
        _ => return Err("SOCKS5 proxy rejected authentication method".into()),
    }

    // RFC 1928 CONNECT request (ATYP=0x03 resolves domains remotely at proxy).
    let mut cmd = Vec::with_capacity(7 + target_host.len());
    cmd.extend_from_slice(&[0x05, 0x01, 0x00]);
    match Host::parse(target_host).map_err(|_| "invalid target host for SOCKS5")? {
        Host::Ipv4(ip) => {
            cmd.push(0x01);
            cmd.extend_from_slice(&ip.octets());
        }
        Host::Ipv6(ip) => {
            cmd.push(0x04);
            cmd.extend_from_slice(&ip.octets());
        }
        Host::Domain(domain) => {
            let bytes = domain.as_bytes();
            if bytes.len() > 255 {
                return Err("SOCKS5 target domain exceeds 255 bytes".into());
            }
            cmd.push(0x03);
            cmd.push(bytes.len() as u8);
            cmd.extend_from_slice(bytes);
        }
    }
    cmd.extend_from_slice(&target_port.to_be_bytes());
    stream
        .write_all(&cmd)
        .map_err(|e| format!("SOCKS5 CONNECT write failed: {e}"))?;

    let mut head = [0u8; 4];
    stream
        .read_exact(&mut head)
        .map_err(|e| format!("SOCKS5 CONNECT reply failed: {e}"))?;
    if head[0] != 0x05 || head[1] != 0x00 {
        return Err(format!("SOCKS5 CONNECT rejected (code {})", head[1]));
    }
    match head[3] {
        0x01 => {
            let mut skip = [0u8; 6];
            stream
                .read_exact(&mut skip)
                .map_err(|e| format!("SOCKS5 IPv4 bind read failed: {e}"))?;
        }
        0x04 => {
            let mut skip = [0u8; 18];
            stream
                .read_exact(&mut skip)
                .map_err(|e| format!("SOCKS5 IPv6 bind read failed: {e}"))?;
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream
                .read_exact(&mut len)
                .map_err(|e| format!("SOCKS5 domain bind len failed: {e}"))?;
            let mut skip = vec![0u8; usize::from(len[0]) + 2];
            stream
                .read_exact(&mut skip)
                .map_err(|e| format!("SOCKS5 domain bind read failed: {e}"))?;
        }
        _ => return Err("invalid SOCKS5 ATYP in reply".into()),
    }
    Ok(())
}

fn tls_upgrade(
    stream: TcpStream,
    tls: &rustls::ClientConfig,
    target_host: &str,
) -> Result<rustls::StreamOwned<rustls::ClientConnection, TcpStream>> {
    let server_name = rustls::pki_types::ServerName::try_from(target_host.to_owned())
        .map_err(|_| "invalid TLS server name")?;
    let conn = rustls::ClientConnection::new(Arc::new(tls.clone()), server_name)
        .map_err(|e| format!("TLS init via proxy failed: {e}"))?;
    Ok(rustls::StreamOwned::new(conn, stream))
}

#[allow(clippy::too_many_arguments)]
fn http1_exchange<S: Read + Write>(
    mut stream: S,
    url: &Url,
    method: &str,
    headers: &[(String, String)],
    body: Option<&[u8]>,
    limit: usize,
    head_only: bool,
    absolute_form: bool,
    deadline: Instant,
) -> Result<ProxyResponse> {
    let target = if absolute_form {
        let mut clean = url.clone();
        clean.set_fragment(None);
        clean.to_string()
    } else {
        let mut path = url.path().to_owned();
        if path.is_empty() {
            path.push('/');
        }
        if let Some(q) = url.query() {
            path.push('?');
            path.push_str(q);
        }
        path
    };
    if !is_http_token(method) {
        return Err("invalid HTTP method for proxy transport".into());
    }
    if target.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err("invalid HTTP request-target for proxy transport".into());
    }
    let host_header = match (url.host_str(), url.port()) {
        (Some(h), Some(p)) => format!("{h}:{p}"),
        (Some(h), None) => h.to_owned(),
        _ => return Err("missing target host".into()),
    };
    if host_header.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err("invalid Host header for proxy transport".into());
    }
    let mut req = format!("{method} {target} HTTP/1.1\r\nHost: {host_header}\r\n");
    let mut has_ua = false;
    let mut has_accept_enc = false;
    let mut has_conn = false;
    for (k, v) in headers {
        if !is_http_token(k) {
            return Err("invalid HTTP header name for proxy transport".into());
        }
        validate_header_value(v)?;
        if k.eq_ignore_ascii_case("host")
            || k.eq_ignore_ascii_case("content-length")
            || k.eq_ignore_ascii_case("transfer-encoding")
        {
            continue;
        }
        if k.eq_ignore_ascii_case("proxy-authorization") && !absolute_form {
            continue;
        }
        if k.eq_ignore_ascii_case("user-agent") {
            has_ua = true;
        }
        if k.eq_ignore_ascii_case("accept-encoding") {
            has_accept_enc = true;
        }
        if k.eq_ignore_ascii_case("connection") {
            has_conn = true;
        }
        req.push_str(k);
        req.push_str(": ");
        req.push_str(v);
        req.push_str("\r\n");
    }
    if !has_ua {
        req.push_str(&format!("User-Agent: {}\r\n", rook_protocol::USER_AGENT));
    }
    if !has_accept_enc {
        req.push_str("Accept-Encoding: identity\r\n");
    }
    if !has_conn {
        req.push_str("Connection: close\r\n");
    }
    if let Some(b) = body {
        req.push_str(&format!("Content-Length: {}\r\n", b.len()));
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("proxy HTTP write failed: {e}"))?;
    if let Some(b) = body {
        stream
            .write_all(b)
            .map_err(|e| format!("proxy HTTP body write failed: {e}"))?;
    }
    stream
        .flush()
        .map_err(|e| format!("proxy HTTP flush failed: {e}"))?;

    let (status, resp_headers, leftover) = read_http_head(&mut stream)?;
    if head_only || matches!(status, 204 | 205 | 304) || (100..200).contains(&status) {
        return Ok(ProxyResponse {
            status,
            headers: resp_headers,
            body: Vec::new(),
        });
    }
    let chunked = resp_headers
        .get("transfer-encoding")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let content_len = resp_headers
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<usize>().ok());

    let resp_body = if chunked {
        read_chunked_body(&mut stream, leftover, limit, deadline)?
    } else if let Some(len) = content_len {
        if len > limit {
            return Err("response size limit exceeded".into());
        }
        let mut buf = leftover;
        if buf.len() > len {
            buf.truncate(len);
        }
        while buf.len() < len {
            if Instant::now() >= deadline {
                return Err("proxy transport deadline exceeded".into());
            }
            let mut tmp = [0u8; 8192];
            let need = (len - buf.len()).min(tmp.len());
            let n = stream
                .read(&mut tmp[..need])
                .map_err(|e| format!("proxy HTTP body read failed: {e}"))?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        buf
    } else {
        let mut buf = leftover;
        if buf.len() > limit {
            return Err("response size limit exceeded".into());
        }
        let mut tmp = [0u8; 8192];
        loop {
            if Instant::now() >= deadline {
                return Err("proxy transport deadline exceeded".into());
            }
            let n = stream
                .read(&mut tmp)
                .map_err(|e| format!("proxy HTTP body read failed: {e}"))?;
            if n == 0 {
                break;
            }
            if buf.len().saturating_add(n) > limit {
                return Err("response size limit exceeded".into());
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        buf
    };
    Ok(ProxyResponse {
        status,
        headers: resp_headers,
        body: resp_body,
    })
}

fn read_http_head<S: Read>(stream: &mut S) -> Result<(u16, HeaderMap, Vec<u8>)> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err("proxy HTTP header limit exceeded".into());
        }
        let n = stream
            .read(&mut tmp)
            .map_err(|e| format!("proxy HTTP header read failed: {e}"))?;
        if n == 0 {
            return Err("proxy closed connection before HTTP headers completed".into());
        }
        buf.extend_from_slice(&tmp[..n]);
    };
    let head_bytes = &buf[..header_end];
    let leftover = buf[header_end + 4..].to_vec();
    let head_str = std::str::from_utf8(head_bytes).map_err(|_| "non-UTF8 HTTP response headers")?;
    let mut lines = head_str.split("\r\n");
    let status_line = lines.next().ok_or("missing HTTP status line")?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or("invalid HTTP status line from proxy")?;
    let mut headers = HeaderMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':')
            && let (Ok(hn), Ok(hv)) = (
                HeaderName::from_bytes(name.trim().as_bytes()),
                HeaderValue::from_str(value.trim()),
            )
        {
            headers.append(hn, hv);
        }
    }
    Ok((status, headers, leftover))
}

fn read_chunked_body<S: Read>(
    stream: &mut S,
    mut buf: Vec<u8>,
    limit: usize,
    deadline: Instant,
) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut tmp = [0u8; 8192];
    loop {
        if Instant::now() >= deadline {
            return Err("proxy transport deadline exceeded".into());
        }
        let line_end = loop {
            if let Some(rel) = buf[pos..].windows(2).position(|w| w == b"\r\n") {
                break pos + rel;
            }
            if buf.len() - pos > 4096 {
                return Err("chunked transfer size line too long".into());
            }
            let n = stream
                .read(&mut tmp)
                .map_err(|e| format!("chunked read failed: {e}"))?;
            if n == 0 {
                return Err("unexpected EOF reading chunk size".into());
            }
            buf.extend_from_slice(&tmp[..n]);
        };
        let line = std::str::from_utf8(&buf[pos..line_end])
            .map_err(|_| "invalid chunk size encoding")?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(line, 16).map_err(|_| "invalid hex chunk size")?;
        pos = line_end + 2;
        if size == 0 {
            break;
        }
        if out.len().saturating_add(size) > limit {
            return Err("response size limit exceeded".into());
        }
        while buf.len() - pos < size + 2 {
            let n = stream
                .read(&mut tmp)
                .map_err(|e| format!("chunked payload read failed: {e}"))?;
            if n == 0 {
                return Err("unexpected EOF reading chunk payload".into());
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        out.extend_from_slice(&buf[pos..pos + size]);
        pos += size + 2;
        if pos > 65536 {
            buf.drain(..pos);
            pos = 0;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_and_socks5_proxy_urls_and_rejects_bad_schemes() {
        let s = ProxyConfig::parse("socks5://127.0.0.1:40000").unwrap();
        assert_eq!(s.scheme, ProxyScheme::Socks5);
        assert_eq!(s.host, "127.0.0.1");
        assert_eq!(s.port, 40000);
        assert_eq!(s.redacted_label(), "socks5://127.0.0.1:40000");

        let h = ProxyConfig::parse("http://user:secret@proxy.example:8888").unwrap();
        assert_eq!(h.scheme, ProxyScheme::Http);
        assert_eq!(h.port, 8888);
        assert_eq!(h.username.as_deref(), Some("user"));
        assert_eq!(h.redacted_label(), "http://proxy.example:8888");
        assert!(!h.redacted_label().contains("secret"));

        assert!(ProxyConfig::parse("ftp://127.0.0.1:21").is_err());
        assert!(ProxyConfig::parse("not-a-url").is_err());
    }

    #[test]
    fn rejects_crlf_header_smuggling_and_proxy_ssrf_targets() {
        assert!(!is_http_token("X-Bad\r\nInjected"));
        assert!(!is_http_token("GET / HTTP/1.1"));
        assert!(is_http_token("X-Custom-Header"));
        assert!(validate_header_value("ok; q=0.9").is_ok());
        assert!(validate_header_value("bad\r\nX-Smuggled: 1").is_err());
        assert!(validate_header_value("bad\0nul").is_err());

        let policy = crate::Policy::default();
        for blocked in [
            "http://169.254.169.254/latest/meta-data/",
            "http://127.0.0.1:8080/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://10.0.0.1/",
            "http://192.168.1.1/",
            "http://localhost/",
            "http://metadata.google.internal/",
            "http://example.com:8443/",
        ] {
            let u = Url::parse(blocked).unwrap();
            assert!(
                policy.validate_proxy_target(&u).is_err(),
                "expected proxy SSRF block for {blocked}"
            );
        }
        let public = Url::parse("https://example.com/path").unwrap();
        assert!(policy.validate_proxy_target(&public).is_ok());
    }
}
