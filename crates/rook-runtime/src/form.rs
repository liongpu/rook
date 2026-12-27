//! Scalar form serialization; no page supplied HTTP headers or file authority.
use crate::dom::Host;
use rook_dom::{Document, NodeId};
use rook_protocol::FormSubmission;
use std::io::Read;
fn crlf(value: &str) -> String {
    value
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}
impl Host {
    pub(crate) fn form_action(
        &self,
        form: NodeId,
        submitter: Option<NodeId>,
    ) -> Result<String, String> {
        self.document.require_form(form)?;
        let action = submitter
            .and_then(|n| self.document.attr_ns(n, "", "formaction").ok().flatten())
            .unwrap_or(self.document.form_attr(form, "action"));
        if action.is_empty() {
            Ok(self.url.clone())
        } else {
            self.resolve_html(action)
        }
    }
    pub(crate) fn form_navigate(
        &mut self,
        form: NodeId,
        submitter: Option<NodeId>,
        entries: Vec<(String, String)>,
        encoding: &str,
    ) -> Result<(), String> {
        let doc = &self.document;
        doc.validate_submitter(form, submitter)?;
        if !doc.connected(form) {
            return Ok(());
        }
        if !self.scripts_allowed {
            return Err("form navigation blocked conservatively by CSP/script policy".into());
        }
        Document::validate_form_entries(&entries)?;
        let encoding = crate::encoding::canonical(encoding)?.output_encoding();
        let attr = |name: &str, override_name: &str| {
            submitter
                .and_then(|n| doc.attr_ns(n, "", override_name).ok().flatten())
                .unwrap_or(doc.form_attr(form, name))
                .to_string()
        };
        let target = attr("target", "formtarget");
        if !self.current_context_target(&target)? {
            return Err("NotSupportedError: form target requires browsing contexts".into());
        }
        let method = attr("method", "formmethod").to_ascii_lowercase();
        if method == "dialog" {
            return Err("NotSupportedError: dialog submission is not implemented".into());
        }
        let method = if method == "post" { "POST" } else { "GET" };
        let mut url =
            url::Url::parse(&self.form_action(form, submitter)?).map_err(|e| e.to_string())?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err("only HTTP/HTTPS form navigation is supported".into());
        }
        let entries = entries
            .into_iter()
            .map(|(k, v)| (crlf(&k), crlf(&v)))
            .collect::<Vec<_>>();
        let enctype = attr("enctype", "formenctype").to_ascii_lowercase();
        let mut submission = FormSubmission {
            method: method.into(),
            content_type: String::new(),
            body: String::new(),
            wire_body: None,
        };
        if method == "GET" || !matches!(enctype.as_str(), "multipart/form-data" | "text/plain") {
            let encoded = crate::encoding::urlencoded(
                &entries,
                encoding,
                rook_protocol::MAX_FORM_BODY_BYTES,
            )?;
            if method == "GET" {
                url.set_query(Some(&encoded));
            } else {
                submission.content_type = "application/x-www-form-urlencoded".into();
                submission.body = encoded;
            }
        } else if enctype == "text/plain" {
            submission.content_type = enctype;
            for (k, v) in &entries {
                submission.body.push_str(k);
                submission.body.push('=');
                submission.body.push_str(v);
                submission.body.push_str("\r\n");
            }
        } else {
            let (body, content_type) =
                encode_multipart(&entries, rook_protocol::MAX_FORM_BODY_BYTES)?;
            submission.body = body;
            submission.content_type = content_type;
        }
        if !submission.body.is_empty()
            && submission.content_type != "application/x-www-form-urlencoded"
        {
            let bytes = crate::encoding::encode(
                encoding,
                &submission.body,
                rook_protocol::MAX_FORM_BODY_BYTES,
            )?;
            if let std::borrow::Cow::Owned(bytes) = bytes {
                match String::from_utf8(bytes) {
                    Ok(text) => submission.body = text,
                    Err(error) => {
                        submission.wire_body = Some(error.into_bytes());
                        submission.body.clear();
                    }
                }
            }
        }
        submission.validate()?;
        if url.as_str().len() > 4096 {
            return Err("form URL byte limit exceeded".into());
        }
        self.navigation = Some(url.into());
        self.form_submission = Some(submission);
        Ok(())
    }
}

pub(crate) fn encode_multipart(
    entries: &[(String, String)],
    limit: usize,
) -> Result<(String, String), String> {
    Document::validate_form_entries(entries)?;
    let entries = entries
        .iter()
        .map(|(k, v)| (crlf(k), crlf(v)))
        .collect::<Vec<_>>();
    let mut boundary = String::new();
    for _ in 0..4 {
        let mut random = [0u8; 16];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut random))
            .map_err(|e| format!("form boundary entropy unavailable: {e}"))?;
        let mut candidate = String::from("----RookFormBoundary");
        for byte in random {
            use std::fmt::Write;
            write!(&mut candidate, "{byte:02x}").map_err(|_| "form boundary encoding failed")?;
        }
        if entries
            .iter()
            .all(|(k, v)| !k.contains(&candidate) && !v.contains(&candidate))
        {
            boundary = candidate;
            break;
        }
    }
    if boundary.is_empty() {
        return Err("form multipart boundary allocation limit exceeded".into());
    }
    let mut body = String::new();
    for (name, value) in entries {
        let name = name
            .replace('\r', "%0D")
            .replace('\n', "%0A")
            .replace('"', "%22");
        body.push_str(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        ));
        if body.len() > limit {
            return Err("multipart body limit exceeded".into());
        }
    }
    body.push_str(&format!("--{boundary}--\r\n"));
    if body.len() > limit {
        return Err("multipart body limit exceeded".into());
    }
    Ok((body, format!("multipart/form-data; boundary={boundary}")))
}
