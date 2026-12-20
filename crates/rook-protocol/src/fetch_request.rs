//! Request envelope policy is rechecked in the broker, independent of JS guards.
use crate::{FetchRequest, MAX_FETCH_BODY_BYTES, MAX_FETCH_HEADER_BYTES, MAX_FETCH_REQUESTS};
use std::collections::BTreeSet;
pub fn valid_http_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}
pub fn normalize_method(value: &str) -> Result<String, String> {
    if value.len() > 64
        || !valid_http_token(value)
        || matches!(
            value.to_ascii_uppercase().as_str(),
            "CONNECT" | "TRACE" | "TRACK"
        )
    {
        return Err("invalid or forbidden fetch method".into());
    }
    let upper = value.to_ascii_uppercase();
    Ok(
        if matches!(
            upper.as_str(),
            "DELETE" | "GET" | "HEAD" | "OPTIONS" | "POST" | "PUT"
        ) {
            upper
        } else {
            value.into()
        },
    )
}
pub fn forbidden_request_header(name: &str, value: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("proxy-")
        || name.starts_with("sec-")
        || matches!(
            name.as_str(),
            "accept-charset"
                | "accept-encoding"
                | "access-control-request-headers"
                | "access-control-request-method"
                | "connection"
                | "content-length"
                | "cookie"
                | "cookie2"
                | "date"
                | "dnt"
                | "expect"
                | "host"
                | "keep-alive"
                | "origin"
                | "permissions-policy"
                | "referer"
                | "set-cookie"
                | "te"
                | "trailer"
                | "transfer-encoding"
                | "upgrade"
                | "via"
                | "user-agent"
        )
        || matches!(
            name.as_str(),
            "x-http-method" | "x-http-method-override" | "x-method-override"
        ) && value.split(',').any(|v| {
            matches!(
                v.trim().to_ascii_uppercase().as_str(),
                "CONNECT" | "TRACE" | "TRACK"
            )
        })
}
fn unsafe_byte(byte: u8) -> bool {
    byte < 32 && byte != 9 || byte == 127 || b"\"():<>?@[\\]{}".contains(&byte)
}
pub fn cors_safelisted_header(name: &str, value: &str) -> bool {
    if value.chars().any(|c| c as u32 > 255) || value.chars().count() > 128 {
        return false;
    }
    match name.to_ascii_lowercase().as_str() {
        "accept" => value.chars().all(|c| !unsafe_byte(c as u8)),
        "accept-language" | "content-language" => value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" *,-.;=".contains(&b)),
        "content-type" => {
            value.chars().all(|c| !unsafe_byte(c as u8))
                && matches!(
                    value
                        .split(';')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase()
                        .as_str(),
                    "application/x-www-form-urlencoded" | "multipart/form-data" | "text/plain"
                )
        }
        "range" => {
            let Some(range) = value.strip_prefix("bytes=") else {
                return false;
            };
            let Some((start, end)) = range.split_once('-') else {
                return false;
            };
            !start.is_empty()
                && start.bytes().all(|b| b.is_ascii_digit())
                && end.bytes().all(|b| b.is_ascii_digit())
                && (end.is_empty()
                    || start
                        .parse::<u64>()
                        .ok()
                        .zip(end.parse::<u64>().ok())
                        .is_some_and(|(a, b)| a <= b))
        }
        _ => false,
    }
}
pub fn no_cors_header(name: &str, value: &str) -> bool {
    matches!(
        name,
        "accept" | "accept-language" | "content-language" | "content-type"
    ) && cors_safelisted_header(name, value)
}
impl FetchRequest {
    pub fn validate(&self) -> Result<(), String> {
        if self.token == 0 || self.token > MAX_FETCH_REQUESTS as u64 || self.url.len() > 4096 {
            return Err("invalid fetch token/URL bounds".into());
        }
        if normalize_method(&self.method)? != self.method
            || !matches!(self.mode.as_str(), "cors" | "same-origin" | "no-cors")
            || !matches!(self.redirect.as_str(), "follow" | "error" | "manual")
            || !matches!(
                self.credentials.as_str(),
                "omit" | "same-origin" | "include"
            )
            || self.mode == "no-cors"
                && (self.redirect != "follow"
                    || !matches!(self.method.as_str(), "GET" | "HEAD" | "POST"))
        {
            return Err("unsupported fetch method/mode/redirect/credentials".into());
        }
        if self
            .body
            .as_ref()
            .is_some_and(|v| v.len() > MAX_FETCH_BODY_BYTES)
            || matches!(self.method.as_str(), "GET" | "HEAD") && self.body.is_some()
        {
            return Err("invalid fetch request body/method bounds".into());
        }
        if self.headers.len() > 128 {
            return Err("fetch header count limit exceeded".into());
        }
        let mut names = BTreeSet::new();
        let mut size = 0usize;
        for (name, value) in &self.headers {
            if name.len() > 256
                || !valid_http_token(name)
                || name != &name.to_ascii_lowercase()
                || !names.insert(name)
                || forbidden_request_header(name, value)
                || value
                    .chars()
                    .any(|c| c as u32 > 255 || c == '\u{7f}' || (c < ' ' && c != '\t'))
                || value.starts_with([' ', '\t'])
                || value.ends_with([' ', '\t'])
                || self.mode == "no-cors" && !no_cors_header(name, value)
            {
                return Err("invalid or forbidden fetch header".into());
            }
            size = size
                .checked_add(name.len() + value.chars().count())
                .ok_or("fetch header overflow")?;
        }
        if size > MAX_FETCH_HEADER_BYTES {
            return Err("fetch request header limit exceeded".into());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> FetchRequest {
        FetchRequest {
            token: 1,
            url: "https://example.com/".into(),
            method: "POST".into(),
            mode: "cors".into(),
            redirect: "follow".into(),
            credentials: "omit".into(),
            headers: vec![("content-type".into(), "application/json".into())],
            body: Some(b"{}".to_vec()),
        }
    }
    #[test]
    fn method_token_normalization_and_forbidden_methods() {
        for (a, b) in [
            ("get", "GET"),
            ("PoSt", "POST"),
            ("patch", "patch"),
            ("PATCH", "PATCH"),
        ] {
            assert_eq!(normalize_method(a).unwrap(), b);
        }
        for m in ["CONNECT", "trace", "TRACK", "G ET", "GET\r\n", ""] {
            assert!(normalize_method(m).is_err());
        }
    }
    #[test]
    fn envelope_rejects_header_authority_injection_and_bounds() {
        assert!(request().validate().is_ok());
        for (n, v) in [
            ("host", "evil"),
            ("cookie", "secret"),
            ("origin", "https://forged"),
            ("sec-fetch-mode", "cors"),
            ("x-method-override", "GET, TRACE"),
            ("x-test", "bad\r\nHeader: x"),
            ("x-test", "\u{100}"),
            ("x-test", " padded"),
        ] {
            let mut r = request();
            r.headers = vec![(n.into(), v.into())];
            assert!(r.validate().is_err(), "{n} {v}");
        }
        let mut r = request();
        r.method = "GET".into();
        assert!(r.validate().is_err());
        r.method = "POST".into();
        r.body = Some(vec![0; MAX_FETCH_BODY_BYTES + 1]);
        assert!(r.validate().is_err());
    }
    #[test]
    fn simple_headers_and_no_cors_guard_are_distinct() {
        for (n, v) in [
            ("accept", "*/*"),
            ("content-type", "text/plain;charset=UTF-8"),
            ("accept-language", "en-US,vi;q=0.9"),
            ("range", "bytes=0-9"),
        ] {
            assert!(cors_safelisted_header(n, v));
        }
        for (n, v) in [
            ("content-type", "application/json"),
            ("accept", "(unsafe)"),
            ("accept-language", "vi:bad"),
            ("range", "bytes=-9"),
            ("range", "bytes=9-0"),
            ("x-test", "yes"),
        ] {
            assert!(!cors_safelisted_header(n, v));
        }
        assert!(!no_cors_header("range", "bytes=0-9"));
        let mut r = request();
        r.mode = "no-cors".into();
        assert!(r.validate().is_err());
        r.headers = vec![("content-type".into(), "text/plain".into())];
        assert!(r.validate().is_ok());
    }
}
