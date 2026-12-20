//! Form navigation shares DNS pinning/TLS/redirect limits with all other IO.
use super::{Broker, Fetched, Result};
use rook_protocol::FormSubmission;
use url::Url;
pub(super) struct FormPolicy {
    pub request: FormSubmission,
    origin: String,
}
impl FormPolicy {
    pub fn origin(&self) -> Option<&str> {
        (self.request.method == "POST").then_some(self.origin.as_str())
    }
    pub fn redirect(&mut self, previous: &Url, next: &Url, status: u16) {
        if status == 303 || (matches!(status, 301 | 302) && self.request.method == "POST") {
            self.request.method = "GET".into();
            self.request.body.clear();
            self.request.wire_body = None;
            self.request.content_type.clear();
        }
        if previous.origin() != next.origin() {
            self.origin = "null".into();
        }
    }
}
impl Broker {
    pub fn fetch_form(
        &self,
        input: &str,
        submission: &FormSubmission,
        document_url: &str,
    ) -> Result<Fetched> {
        self.fetch_form_context(input, submission, document_url, Some(document_url))
    }
    pub fn fetch_form_context(
        &self,
        input: &str,
        submission: &FormSubmission,
        document_url: &str,
        cookie_source: Option<&str>,
    ) -> Result<Fetched> {
        submission.validate()?;
        let document = Url::parse(document_url).map_err(|_| "invalid form source URL")?;
        let destination = super::checked_url(input)?;
        if document.scheme() == "https" && destination.scheme() != "https" {
            return Err("HTTPS downgrade form navigation blocked".into());
        }
        let mut policy = FormPolicy {
            request: submission.clone(),
            origin: document.origin().ascii_serialization(),
        };
        let mut transport = self.clone();
        transport.navigation_access = Some(super::CookieAccess::navigation(
            &destination,
            cookie_source
                .map(Url::parse)
                .transpose()
                .map_err(|_| "invalid form cookie source")?
                .as_ref(),
            false,
        ));
        let raw = transport.fetch_raw(
            input,
            rook_dom::MAX_DOCUMENT_BYTES,
            super::NAV_TIMEOUT,
            None,
            None,
            Some(&mut policy),
        )?;
        self.document_response(raw)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn policy() -> FormPolicy {
        FormPolicy {
            request: FormSubmission {
                method: "POST".into(),
                content_type: "text/plain".into(),
                body: "secret".into(),
                wire_body: None,
            },
            origin: "https://a.test".into(),
        }
    }
    #[test]
    fn redirects_rewrite_post_or_preserve_body_and_taint_origin() {
        let a = Url::parse("https://a.test/start").unwrap();
        let same = Url::parse("https://a.test/end").unwrap();
        let cross = Url::parse("https://b.test/end").unwrap();
        for status in [301, 302, 303] {
            let mut p = policy();
            p.redirect(&a, &same, status);
            assert_eq!(p.request.method, "GET");
            assert!(p.request.body.is_empty());
            assert!(p.request.content_type.is_empty());
            assert_eq!(p.origin(), None);
        }
        for status in [307, 308] {
            let mut p = policy();
            p.redirect(&a, &same, status);
            assert_eq!(p.request.body, "secret");
            assert_eq!(p.origin(), Some("https://a.test"));
            p.redirect(&same, &cross, status);
            assert_eq!(p.origin(), Some("null"));
            assert_eq!(p.request.body, "secret");
        }
    }
}
