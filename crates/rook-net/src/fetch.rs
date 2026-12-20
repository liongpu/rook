//! Bounded Fetch API transport. Origin comes from the trusted document scope.
use super::{Broker, Result, transport::Transport};
use reqwest::header::HeaderMap;
use rook_protocol::{FetchRequest, FetchResponse, MAX_FETCH_BODY_BYTES};
use std::{
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
type PreflightKey = (String, String, String, Vec<String>, bool);
#[derive(Default)]
pub struct FetchContext {
    cache: Mutex<BTreeMap<PreflightKey, Instant>>,
    upload: AtomicUsize,
}
impl FetchContext {
    fn charge(&self, size: usize) -> Result<()> {
        self.upload
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_add(size)
                    .filter(|&n| n <= rook_protocol::MAX_FETCH_TOTAL_BYTES)
            })
            .map(|_| ())
            .map_err(|_| "fetch document upload budget exceeded".into())
    }
    fn cached(&self, key: &PreflightKey) -> bool {
        self.cache.lock().is_ok_and(|mut cache| {
            let now = Instant::now();
            cache.retain(|_, expires| *expires > now);
            cache.contains_key(key)
        })
    }
    fn remember(&self, key: PreflightKey, age: u64) {
        if age == 0 {
            return;
        }
        if let Ok(mut cache) = self.cache.lock() {
            let now = Instant::now();
            cache.retain(|_, expires| *expires > now);
            if cache.len() >= 32
                && let Some(oldest) = cache
                    .iter()
                    .min_by_key(|(_, v)| **v)
                    .map(|(k, _)| k.clone())
            {
                cache.remove(&oldest);
            }
            cache.insert(key, now + Duration::from_secs(age.min(7200)));
        }
    }
}

use url::Url;

pub(super) struct FetchPolicy<'a> {
    document: Url,
    request: FetchRequest,
    origin: String,
    crossed: bool,
    result: FetchResponse,
    context: &'a FetchContext,
    active: &'a dyn Fn() -> bool,
}
impl FetchPolicy<'_> {
    pub(super) fn document(&self) -> &Url {
        &self.document
    }
    fn credentialed(&self) -> bool {
        self.request.credentials == "include"
    }
    pub(super) fn cookie_credentials(&self) -> bool {
        self.credentialed() || self.request.credentials == "same-origin" && !self.crossed
    }
    pub fn active(&self) -> bool {
        (self.active)()
    }
    pub fn method(&self) -> &str {
        &self.request.method
    }
    pub fn body(&self) -> Option<&[u8]> {
        self.request.body.as_deref()
    }
    pub fn charge_upload(&self) -> Result<()> {
        self.context.charge(self.body().map_or(0, <[u8]>::len))
    }
    pub fn request_headers(&self, url: &Url) -> Vec<(String, String)> {
        let mut out = self.request.headers.clone();
        if !out.iter().any(|(k, _)| k == "accept") {
            out.push(("accept".into(), "*/*".into()));
        }
        if let Some(origin) = self.origin_header(url) {
            out.push(("origin".into(), origin.into()));
        }
        out
    }

    pub fn head(&self) -> bool {
        self.request.method == "HEAD"
    }
    pub fn before(&mut self, url: &Url) -> Result<()> {
        if !self.active() {
            return Err("fetch canceled before hop".into());
        }
        if self.document.scheme() == "https" && url.scheme() != "https" {
            return Err("mixed-content fetch blocked".into());
        }
        self.crossed |= url.origin() != self.document.origin();
        if self.request.mode == "same-origin" && self.crossed {
            return Err("same-origin fetch crossed an origin".into());
        }
        Ok(())
    }
    pub fn origin_header(&self, _: &Url) -> Option<&str> {
        (self.crossed && self.request.mode == "cors"
            || !matches!(self.request.method.as_str(), "GET" | "HEAD"))
        .then_some(self.origin.as_str())
    }
    pub fn check_response(&self, _: &Url, headers: &HeaderMap) -> Result<()> {
        if self.crossed
            && self.request.mode == "no-cors"
            && headers
                .get("cross-origin-resource-policy")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| matches!(v, "same-origin" | "same-site"))
        {
            return Err("fetch CORP blocked (same-site conservative)".into());
        }
        if self.crossed && self.request.mode == "cors" {
            let mut values = headers.get_all("access-control-allow-origin").iter();
            let value = values.next().and_then(|v| v.to_str().ok());
            if values.next().is_some()
                || !value.is_some_and(|v| v == self.origin || v == "*" && !self.credentialed())
            {
                return Err("fetch CORS origin rejected".into());
            }
            if self.credentialed()
                && single_header(headers, "access-control-allow-credentials") != Some("true")
            {
                return Err("fetch CORS credentials rejected".into());
            }
        }
        Ok(())
    }
    pub fn redirect_response(&mut self, _: &Url, _: u16, _: usize) -> Result<bool> {
        match self.request.redirect.as_str() {
            "error" => Err("fetch redirect mode forbids redirects".into()),
            "manual" => {
                self.result.response_type = "opaqueredirect".into();
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    pub fn redirect(&mut self, previous: &Url, next: &Url, status: u16) {
        if (matches!(status, 301 | 302) && self.request.method == "POST")
            || (status == 303 && !matches!(self.request.method.as_str(), "GET" | "HEAD"))
        {
            self.request.method = "GET".into();
            self.request.body = None;
            self.request.headers.retain(|(name, _)| {
                !matches!(
                    name.as_str(),
                    "content-encoding" | "content-language" | "content-location" | "content-type"
                )
            });
        }
        if previous.origin() != next.origin() {
            self.request
                .headers
                .retain(|(name, _)| name != "authorization");
        }
        if previous.origin() != next.origin() && previous.origin() != self.document.origin() {
            self.origin = "null".into();
        }
    }
    pub async fn preflight(
        &self,
        transport: &mut Transport<'_>,
        url: &Url,
        started: Instant,
        budget: Duration,
    ) -> Result<()> {
        if !self.crossed || self.request.mode != "cors" {
            return Ok(());
        }
        let unsafe_names = self
            .request
            .headers
            .iter()
            .filter(|(n, v)| !rook_protocol::cors_safelisted_header(n, v))
            .map(|(n, _)| n.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let simple = matches!(self.request.method.as_str(), "GET" | "HEAD" | "POST");
        if simple && unsafe_names.is_empty() {
            return Ok(());
        }
        let mut key_url = url.clone();
        key_url.set_fragment(None);
        let key = (
            self.origin.clone(),
            key_url.to_string(),
            self.request.method.clone(),
            unsafe_names.clone(),
            self.credentialed(),
        );
        if self.context.cached(&key) {
            return Ok(());
        }
        let remaining = budget
            .min(super::NAV_TIMEOUT)
            .checked_sub(started.elapsed())
            .ok_or("fetch preflight deadline exceeded")?;
        let mut headers = vec![
            ("origin".into(), self.origin.clone()),
            (
                "access-control-request-method".into(),
                self.request.method.clone(),
            ),
            ("accept".into(), "*/*".into()),
        ];
        if !unsafe_names.is_empty() {
            headers.push((
                "access-control-request-headers".into(),
                unsafe_names.join(","),
            ));
        }
        let response = transport
            .send_checked(url, "OPTIONS", &headers, None, remaining, self.active)
            .await?;
        if !self.active() {
            return Err("fetch canceled during preflight".into());
        }
        if !response.status().is_success() {
            return Err("fetch preflight status rejected".into());
        }
        self.check_response(url, response.headers())?;
        let methods = allow_list(response.headers(), "access-control-allow-methods", false)?;
        let allowed = allow_list(response.headers(), "access-control-allow-headers", true)?;
        if !simple
            && !methods
                .iter()
                .any(|v| v == &self.request.method || v == "*" && !self.credentialed())
        {
            return Err("fetch preflight method rejected".into());
        }
        for name in &unsafe_names {
            if !allowed
                .iter()
                .any(|v| v == name || v == "*" && name != "authorization" && !self.credentialed())
            {
                return Err("fetch preflight header rejected".into());
            }
        }
        let age = if response.headers().contains_key("access-control-max-age") {
            single_header(response.headers(), "access-control-max-age")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0)
        } else {
            5
        };
        transport.discard_unread(&response);
        self.context.remember(key, age);
        Ok(())
    }
    pub fn finish(
        &mut self,
        url: &Url,
        status: u16,
        hops: usize,
        headers: &HeaderMap,
    ) -> Result<()> {
        if self.crossed && self.request.mode == "no-cors" {
            self.result.response_type = "opaque".into();
            return Ok(());
        }
        self.result.url = url.as_str().split('#').next().unwrap_or("").into();
        self.result.status = status;
        self.result.status_text = reqwest::StatusCode::from_u16(status)
            .ok()
            .and_then(|s| s.canonical_reason())
            .unwrap_or("")
            .into();
        self.result.response_type = if self.crossed { "cors" } else { "basic" }.into();
        self.result.redirected = hops > 0;
        let exposed = headers
            .get_all("access-control-expose-headers")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|s| s.split(','))
            .map(|s| s.trim().to_ascii_lowercase())
            .collect::<Vec<_>>();
        let mut bytes = 0usize;
        for name in headers.keys() {
            let name = name.as_str();
            if matches!(name, "set-cookie" | "set-cookie2") {
                continue;
            }
            if self.crossed
                && !matches!(
                    name,
                    "cache-control"
                        | "content-language"
                        | "content-length"
                        | "content-type"
                        | "expires"
                        | "last-modified"
                        | "pragma"
                )
                && !exposed
                    .iter()
                    .any(|s| s == name || s == "*" && !self.credentialed())
            {
                continue;
            }
            let value = headers
                .get_all(name)
                .iter()
                .filter_map(|v| v.to_str().ok())
                .collect::<Vec<_>>()
                .join(", ");
            bytes = bytes.saturating_add(name.len() + value.len());
            if bytes > 16 * 1024 {
                return Err("fetch response header limit exceeded".into());
            }
            self.result.headers.push((name.into(), value));
        }
        Ok(())
    }
}
impl Broker {
    pub fn fetch_api(
        &self,
        request: &FetchRequest,
        document_url: &str,
        budget: Duration,
    ) -> Result<FetchResponse> {
        self.fetch_api_scoped(
            request,
            document_url,
            budget,
            &FetchContext::default(),
            &|| true,
        )
    }
    pub fn fetch_api_scoped(
        &self,
        request: &FetchRequest,
        document_url: &str,
        budget: Duration,
        context: &FetchContext,
        active: &dyn Fn() -> bool,
    ) -> Result<FetchResponse> {
        request.validate()?;
        let document = Url::parse(document_url).map_err(|e| e.to_string())?;
        if !matches!(document.scheme(), "http" | "https") {
            return Err("fetch requires an HTTP(S) document origin".into());
        }
        let mut policy = FetchPolicy {
            origin: document.origin().ascii_serialization(),
            document,
            request: request.clone(),
            crossed: false,
            context,
            active,
            result: FetchResponse {
                url: String::new(),
                status: 0,
                status_text: String::new(),
                response_type: String::new(),
                redirected: false,
                headers: Vec::new(),
                body: None,
            },
        };
        let raw = match self.fetch_raw(
            &request.url,
            MAX_FETCH_BODY_BYTES,
            budget,
            None,
            Some(&mut policy),
            None,
        ) {
            Ok(raw) => raw,
            Err(error) => {
                if let Ok(mut cache) = context.cache.lock() {
                    cache.clear();
                }
                return Err(error);
            }
        };
        if !matches!(
            policy.result.response_type.as_str(),
            "opaque" | "opaqueredirect"
        ) && !policy.head()
            && !matches!(raw.status, 204 | 205 | 304)
        {
            policy.result.body = Some(raw.body);
        }
        Ok(policy.result)
    }
}

fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?.to_str().ok()?;
    if values.next().is_some() {
        None
    } else {
        Some(first)
    }
}
fn allow_list(headers: &HeaderMap, name: &str, lower: bool) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut size = 0usize;
    for value in headers.get_all(name) {
        let value = value.to_str().map_err(|_| "invalid CORS allow list")?;
        size += value.len();
        if size > 16384 {
            return Err("CORS allow list limit exceeded".into());
        }
        for token in value.split(',').map(str::trim) {
            if token.is_empty() {
                continue;
            }
            if !rook_protocol::valid_http_token(token) {
                return Err("invalid CORS allow token".into());
            }
            out.push(if lower {
                token.to_ascii_lowercase()
            } else {
                token.into()
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(n: usize) -> PreflightKey {
        (
            "https://source.example".into(),
            format!("https://target.example/{n}"),
            "PUT".into(),
            vec!["x-owned".into()],
            false,
        )
    }
    #[test]
    fn preflight_cache_is_context_scoped_bounded_and_expires() {
        let a = FetchContext::default();
        let b = FetchContext::default();
        a.remember(key(1), 10);
        assert!(a.cached(&key(1)));
        assert!(!b.cached(&key(1)));
        a.remember(key(2), 0);
        assert!(!a.cached(&key(2)));
        a.cache
            .lock()
            .unwrap()
            .insert(key(3), Instant::now() - Duration::from_millis(1));
        assert!(!a.cached(&key(3)));
        for n in 4..100 {
            a.remember(key(n), 10);
        }
        assert_eq!(a.cache.lock().unwrap().len(), 32);
    }
    #[test]
    fn preflight_allow_lists_handle_empty_tokens_and_reject_bad_tokens() {
        let mut h = HeaderMap::new();
        h.insert(
            "access-control-allow-headers",
            reqwest::header::HeaderValue::from_static(" , X-Owned, Authorization, "),
        );
        assert_eq!(
            allow_list(&h, "access-control-allow-headers", true).unwrap(),
            vec!["x-owned", "authorization"]
        );
        h.insert(
            "access-control-allow-headers",
            reqwest::header::HeaderValue::from_static("bad name"),
        );
        assert!(allow_list(&h, "access-control-allow-headers", true).is_err());
    }
    #[test]
    fn shared_upload_reservation_is_atomic_including_redirect_replays() {
        let context = std::sync::Arc::new(FetchContext::default());
        let threads = (0..8)
            .map(|_| {
                let c = context.clone();
                std::thread::spawn(move || c.charge(MAX_FETCH_BODY_BYTES).is_ok())
            })
            .collect::<Vec<_>>();
        let successes = threads
            .into_iter()
            .map(|t| usize::from(t.join().unwrap()))
            .sum::<usize>();
        assert_eq!(successes, 4);
        assert_eq!(
            context.upload.load(Ordering::Relaxed),
            rook_protocol::MAX_FETCH_TOTAL_BYTES
        );
        assert!(context.charge(1).is_err());
    }
}
