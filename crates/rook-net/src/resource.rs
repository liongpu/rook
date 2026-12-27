use super::{Broker, Result};
use base64::Engine as _;
use reqwest::header::{ACCESS_CONTROL_ALLOW_CREDENTIALS, ACCESS_CONTROL_ALLOW_ORIGIN, HeaderMap};
use rook_protocol::{CorsMode, MAX_SOURCE_BYTES, ModuleKind, ScriptRequest};
use std::sync::Arc;
use std::time::Duration;
use url::Url;

pub(super) struct Raw {
    pub url: String,
    pub body: Vec<u8>,
    pub mime: String,
    pub status: u16,
    pub scripts_allowed: bool,
    pub inline_csp_sha256: Vec<[u8; 32]>,
    pub stylesheet_policy: Option<rook_protocol::StylesheetPolicy>,
    pub frame_policy: rook_protocol::FramePolicy,
    pub response_headers: HeaderMap,
    pub cache_hit: bool,
}
#[derive(Debug)]
pub struct TextResource {
    pub source: String,
    pub url: String,
    pub encoding: String,
    pub decoding_errors: bool,
}
pub(super) struct ResourcePolicy {
    document: Url,
    mode: CorsMode,
    origin: String,
    tainted: bool,
    crossed: bool,
    integrity: bool,
    force_origin: bool,
    kind: ModuleKind,
    stylesheet: bool,
    stylesheet_policy: Option<Arc<rook_protocol::StylesheetPolicy>>,
    pub(super) image: bool,
    mask: bool,
}
impl ResourcePolicy {
    pub(super) fn document(&self) -> &Url {
        &self.document
    }
    pub(super) fn cookie_credentials(&self, url: &Url) -> bool {
        self.mode != CorsMode::Anonymous || !self.cross(url)
    }
    pub fn mime_allowed(&self, mime: &str) -> bool {
        if self.image {
            let essence = mime.split(';').next().unwrap_or("").trim();
            return matches!(
                essence,
                "image/png" | "image/jpeg" | "image/gif" | "image/webp"
            ) || self.mask && essence == "image/svg+xml";
        }
        if self.stylesheet {
            return mime.split(';').next().unwrap_or("").trim() == "text/css";
        }
        if self.kind == ModuleKind::JavaScript {
            return javascript_mime(mime);
        }
        json_mime(mime)
    }
    fn cross(&self, url: &Url) -> bool {
        self.tainted || url.origin() != self.document.origin()
    }
    pub fn before(&mut self, url: &Url) -> Result<()> {
        if let Some(policy) = &self.stylesheet_policy {
            if self.mask && !policy.allows_mask(&self.document, url) {
                return Err("CSP blocked CSS mask URL".into());
            }
            if self.stylesheet && !policy.allows_url(&self.document, url) {
                return Err("CSP blocked stylesheet URL".into());
            }
        }
        if self.document.scheme() == "https" && url.scheme() != "https" {
            return Err("mixed-content script blocked".into());
        }
        self.crossed |= self.cross(url);
        if self.integrity && self.crossed && self.mode == CorsMode::None {
            return Err("cross-origin integrity script requires CORS".into());
        }
        Ok(())
    }
    pub fn origin_header(&self, url: &Url) -> Option<&str> {
        (self.force_origin || self.mode != CorsMode::None && self.cross(url))
            .then_some(self.origin.as_str())
    }
    pub fn redirect(&mut self, previous: &Url, next: &Url) {
        if previous.origin() != next.origin() && previous.origin() != self.document.origin() {
            self.tainted = true;
            self.origin = "null".into();
        }
    }
    pub fn check_response(&self, url: &Url, headers: &HeaderMap) -> Result<()> {
        if !self.cross(url) {
            return Ok(());
        }
        if self.mode != CorsMode::None {
            let origin = single_header(headers, ACCESS_CONTROL_ALLOW_ORIGIN.as_str())
                .ok_or("script CORS missing/duplicate/invalid allow-origin")?;
            if !(origin == self.origin || (origin == "*" && self.mode != CorsMode::Credentials)) {
                return Err("script CORS origin rejected".into());
            }
            if self.mode == CorsMode::Credentials
                && single_header(headers, ACCESS_CONTROL_ALLOW_CREDENTIALS.as_str()) != Some("true")
            {
                return Err("script CORS credentials rejected".into());
            }
        } else if matches!(
            single_header(headers, "cross-origin-resource-policy"),
            Some("same-origin" | "same-site")
        ) {
            // same-site is conservative until registrable-domain/PSL support.
            return Err(
                "script Cross-Origin-Resource-Policy blocked (same-site conservative)".into(),
            );
        }
        Ok(())
    }
}
fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut all = headers.get_all(name).iter();
    let value = all.next()?.to_str().ok()?;
    if all.next().is_some() {
        None
    } else {
        Some(value)
    }
}
pub(super) fn javascript_mime(input: &str) -> bool {
    rook_protocol::is_javascript_mime(input.split(';').next().unwrap_or("").trim())
}
fn json_mime(input: &str) -> bool {
    let essence = input.split(';').next().unwrap_or("").trim();
    essence.split_once('/').is_some_and(|(ty, sub)| {
        rook_protocol::valid_http_token(ty)
            && rook_protocol::valid_http_token(sub)
            && (matches!(essence, "application/json" | "text/json") || sub.ends_with("+json"))
    })
}
impl Broker {
    pub fn fetch_script(
        &self,
        request: &ScriptRequest,
        document_url: &str,
        budget: Duration,
    ) -> Result<String> {
        self.fetch_script_source(request, document_url, budget)
            .map(|(source, _)| source)
    }
    pub fn fetch_script_source(
        &self,
        request: &ScriptRequest,
        document_url: &str,
        budget: Duration,
    ) -> Result<(String, String)> {
        if request.kind != rook_protocol::ResourceKind::Script {
            return Err("stylesheet resource cannot use script source API".into());
        }
        self.fetch_resource_source(request, document_url, budget)
    }
    pub fn fetch_resource_source(
        &self,
        request: &ScriptRequest,
        document_url: &str,
        budget: Duration,
    ) -> Result<(String, String)> {
        self.fetch_text_resource(request, document_url, budget)
            .map(|resource| (resource.source, resource.url))
    }
    pub fn fetch_text_resource(
        &self,
        request: &ScriptRequest,
        document_url: &str,
        budget: Duration,
    ) -> Result<TextResource> {
        self.fetch_text_resource_checked(request, document_url, budget, None)
    }

    pub fn fetch_stylesheet_with_policy(
        &self,
        request: &ScriptRequest,
        document_url: &str,
        budget: Duration,
        policy: Arc<rook_protocol::StylesheetPolicy>,
    ) -> Result<TextResource> {
        if request.kind != rook_protocol::ResourceKind::Stylesheet {
            return Err("stylesheet policy requires a stylesheet resource".into());
        }
        self.fetch_text_resource_checked(request, document_url, budget, Some(policy))
    }

    fn fetch_text_resource_checked(
        &self,
        request: &ScriptRequest,
        document_url: &str,
        budget: Duration,
        stylesheet_policy: Option<Arc<rook_protocol::StylesheetPolicy>>,
    ) -> Result<TextResource> {
        request.validate_encoding_metadata()?;
        if let Some(label) = &request.fallback_encoding {
            super::encoding::canonical(label)?;
        }
        if request.kind.binary() {
            return Err("image resource cannot enter text source API".into());
        }
        if request.kind == rook_protocol::ResourceKind::Stylesheet
            && (request.module || request.module_kind != ModuleKind::JavaScript)
        {
            return Err(
                "stylesheet resource cannot request JavaScript/JSON module semantics".into(),
            );
        }
        if request.module && request.cors == CorsMode::None {
            return Err("module scripts require CORS mode".into());
        }
        if !request.module && request.module_kind != ModuleKind::JavaScript {
            return Err("non-JavaScript module kind requires module request".into());
        }
        let document = Url::parse(document_url).map_err(|e| e.to_string())?;
        let integrity = request.integrity.as_deref().unwrap_or("").trim();
        let mut policy = ResourcePolicy {
            origin: document.origin().ascii_serialization(),
            document,
            mode: request.cors,
            tainted: false,
            crossed: false,
            integrity: !integrity.is_empty(),
            force_origin: request.module
                || request.kind == rook_protocol::ResourceKind::Stylesheet
                    && request.cors != CorsMode::None,
            kind: request.module_kind,
            stylesheet: request.kind == rook_protocol::ResourceKind::Stylesheet,
            stylesheet_policy,
            image: false,
            mask: false,
        };
        let raw = self.fetch_raw(
            &request.url,
            if request.kind == rook_protocol::ResourceKind::Stylesheet {
                MAX_SOURCE_BYTES
            } else {
                rook_protocol::MAX_SCRIPT_RESOURCE_BYTES
            },
            budget,
            Some(&mut policy),
            None,
            None,
        )?;
        verify_integrity(&raw.body, integrity)?;
        let decoded = super::encoding::resource(
            raw.body,
            &raw.mime,
            request.fallback_encoding.as_deref(),
            request.kind == rook_protocol::ResourceKind::Stylesheet,
            request.module,
        )?;
        Ok(TextResource {
            source: decoded.text,
            url: raw.url,
            encoding: decoded.encoding.into(),
            decoding_errors: decoded.malformed,
        })
    }
    pub fn fetch_image_source(
        &self,
        request: &ScriptRequest,
        document_url: &str,
        budget: Duration,
        policy: Option<Arc<rook_protocol::StylesheetPolicy>>,
    ) -> Result<(rook_protocol::ImageSource, String)> {
        request.validate_encoding_metadata()?;
        let mask = request.kind == rook_protocol::ResourceKind::Mask;
        if !request.kind.binary()
            || mask && request.cors != CorsMode::Anonymous
            || request.module
            || request.module_kind != ModuleKind::JavaScript
            || request.integrity.is_some()
        {
            return Err("invalid image resource metadata".into());
        }
        let document = Url::parse(document_url).map_err(|e| e.to_string())?;
        let mut policy = ResourcePolicy {
            origin: document.origin().ascii_serialization(),
            document,
            mode: request.cors,
            tainted: false,
            crossed: false,
            integrity: false,
            force_origin: request.cors != CorsMode::None,
            kind: ModuleKind::JavaScript,
            stylesheet: false,
            stylesheet_policy: if mask { policy } else { None },
            image: true,
            mask,
        };
        let raw = self.fetch_raw(
            &request.url,
            rook_protocol::MAX_IMAGE_BYTES,
            budget,
            Some(&mut policy),
            None,
            None,
        )?;
        let mime = raw.mime.split(';').next().unwrap_or("").trim().to_string();
        Ok((
            rook_protocol::ImageSource {
                mime,
                data: base64::engine::general_purpose::STANDARD.encode(&raw.body),
                bytes: raw.body.len(),
            },
            raw.url,
        ))
    }
}
fn verify_integrity(body: &[u8], metadata: &str) -> Result<()> {
    if metadata.is_empty() {
        return Ok(());
    }
    let mut strongest = 0;
    let mut digests = Vec::new();
    for token in metadata.split_ascii_whitespace() {
        let Some((name, value)) = token.split_once('-') else {
            continue;
        };
        let rank = match name {
            "sha256" => 1,
            "sha384" => 2,
            "sha512" => 3,
            _ => continue,
        };
        let value = value.split('?').next().unwrap_or("");
        let value = base64::engine::general_purpose::STANDARD
            .decode(value)
            .map_err(|_| "invalid script integrity digest")?;
        if rank > strongest {
            strongest = rank;
            digests.clear();
        }
        if rank == strongest {
            digests.push(value);
        }
    }
    let algorithm = match strongest {
        1 => &aws_lc_rs::digest::SHA256,
        2 => &aws_lc_rs::digest::SHA384,
        3 => &aws_lc_rs::digest::SHA512,
        _ => return Err("no supported script integrity metadata".into()),
    };
    let actual = aws_lc_rs::digest::digest(algorithm, body);
    if digests
        .iter()
        .any(|digest| digest.as_slice() == actual.as_ref())
    {
        Ok(())
    } else {
        Err("script integrity mismatch".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_canonical_fallback_is_rejected_before_transport() {
        let broker = Broker::new(super::super::Policy::default()).unwrap();
        let request = ScriptRequest {
            fallback_encoding: Some("utf-8".into()),
            kind: rook_protocol::ResourceKind::Script,
            token: 1,
            url: "https://example.com/x.js".into(),
            cors: CorsMode::None,
            integrity: None,
            module: false,
            module_kind: ModuleKind::JavaScript,
        };
        assert_eq!(
            broker
                .fetch_text_resource(&request, "https://example.com/", Duration::ZERO)
                .unwrap_err(),
            "invalid canonical resource encoding"
        );
    }
    #[test]
    fn module_cannot_downgrade_to_classic_no_cors_before_transport() {
        let broker = Broker::new(super::super::Policy::default()).unwrap();
        let request = ScriptRequest {
            fallback_encoding: None,
            kind: rook_protocol::ResourceKind::Script,
            token: 1,
            url: "https://example.com/module.js".into(),
            cors: CorsMode::None,
            integrity: None,
            module: true,
            module_kind: ModuleKind::JavaScript,
        };
        assert_eq!(
            broker
                .fetch_script_source(&request, "https://source.example/", Duration::ZERO)
                .unwrap_err(),
            "module scripts require CORS mode"
        );
    }
    #[test]
    fn json_mime_and_classic_kind_are_checked_before_parsing() {
        for mime in [
            "application/json",
            "text/json",
            "application/owned+json;charset=utf-8",
        ] {
            assert!(json_mime(mime));
        }
        for mime in [
            "text/javascript",
            "application/ bad+json",
            "application/a/b+json",
            "/json",
        ] {
            assert!(!json_mime(mime));
        }
        let broker = Broker::new(super::super::Policy::default()).unwrap();
        let request = ScriptRequest {
            fallback_encoding: None,
            kind: rook_protocol::ResourceKind::Script,
            token: 1,
            url: "https://example.com/data.json".into(),
            cors: CorsMode::None,
            integrity: None,
            module: false,
            module_kind: ModuleKind::Json,
        };
        assert_eq!(
            broker
                .fetch_script_source(&request, "https://source.example/", Duration::ZERO)
                .unwrap_err(),
            "non-JavaScript module kind requires module request"
        );
    }
    #[test]
    fn stylesheet_kind_cannot_enter_script_api_or_module_policy() {
        let broker = Broker::new(super::super::Policy::default()).unwrap();
        let mut request = ScriptRequest {
            fallback_encoding: None,
            kind: rook_protocol::ResourceKind::Stylesheet,
            token: 17,
            url: "https://example.com/a.css".into(),
            cors: CorsMode::None,
            integrity: None,
            module: false,
            module_kind: ModuleKind::JavaScript,
        };
        assert_eq!(
            broker
                .fetch_script_source(&request, "https://example.com/", Duration::ZERO)
                .unwrap_err(),
            "stylesheet resource cannot use script source API"
        );
        request.module = true;
        assert!(
            broker
                .fetch_resource_source(&request, "https://example.com/", Duration::ZERO)
                .unwrap_err()
                .contains("stylesheet resource cannot request")
        );
        let doc = Url::parse("https://example.com/").unwrap();
        let p = ResourcePolicy {
            document: doc,
            mode: CorsMode::None,
            origin: "https://example.com".into(),
            tainted: false,
            crossed: false,
            integrity: false,
            force_origin: false,
            kind: ModuleKind::JavaScript,
            stylesheet: true,
            stylesheet_policy: None,
            image: false,
            mask: false,
        };
        assert!(p.mime_allowed("text/css; charset=utf-8"));
        for mime in [
            "text/html",
            "text/javascript",
            "application/json",
            "text/cssx",
            "",
        ] {
            assert!(!p.mime_allowed(mime));
        }
    }
    #[test]
    fn integrity_uses_strongest_algorithm_and_accepts_any_matching_digest_at_that_strength() {
        let body = b"window.ready=true";
        let good = base64::engine::general_purpose::STANDARD
            .encode(aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, body));
        assert!(verify_integrity(body, &format!("sha256-{good}")).is_ok());
        assert!(verify_integrity(body, &format!("sha256-bm8= sha256-{good}")).is_ok());
        assert!(verify_integrity(body, &format!("sha256-{good} sha512-bm8=")).is_err());
        assert!(verify_integrity(b"modified", &format!("sha256-{good}")).is_err());
        assert!(verify_integrity(body, "unknown-abc").is_err());
    }
}
