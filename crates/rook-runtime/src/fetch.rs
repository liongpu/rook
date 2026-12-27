//! Fetch promises are page-facing JS; credits, URL resolution and delivery are native.
use crate::dom::HostSlot;
use rook_protocol::{
    FetchReply, FetchRequest, MAX_FETCH_BODY_BYTES, MAX_FETCH_REQUESTS, MAX_FETCH_TOTAL_BYTES,
};
use std::collections::BTreeMap;
#[derive(Default)]
pub(super) struct Fetches {
    next: u64,
    pending: BTreeMap<u64, bool>,
    bytes: usize,
    prepared_bytes: usize,
}
impl Fetches {
    pub(super) fn active_count(&self) -> usize {
        self.pending.values().filter(|&&aborted| !aborted).count()
    }
}
pub(super) fn callback(
    scope: &mut v8::PinScope,
    args: v8::FunctionCallbackArguments,
    mut result: v8::ReturnValue,
) {
    let Some(host) = scope.get_slot::<HostSlot>().cloned() else {
        scope.terminate_execution();
        return;
    };
    let Some(kind) = args.get(0).to_string(scope) else {
        return;
    };
    let kind = kind.to_rust_string_lossy(scope);
    let Some(input) = args.get(1).to_string(scope) else {
        return;
    };
    if input.length() > rook_protocol::MAX_FETCH_REQUEST_WIRE_BYTES {
        crate::dom::fail(scope, "fetch argument limit exceeded");
        return;
    }
    let input = input.to_rust_string_lossy(scope);
    let outcome = (|| -> Result<serde_json::Value, String> {
        match kind.as_str() {
            "url_parse" | "url_check" | "url_set" => {
                super::url_api::operation(&mut host.borrow_mut().urls, &kind, &input)
            }
            "usv" => {
                if input.len() > MAX_FETCH_BODY_BYTES {
                    return Err("string byte limit exceeded".into());
                }
                Ok(serde_json::json!(input))
            }
            "encode" => {
                if input.len() > MAX_FETCH_BODY_BYTES {
                    return Err("body size limit exceeded".into());
                }
                Ok(serde_json::json!(input.into_bytes()))
            }
            "decode" => {
                let bytes: Vec<u8> =
                    serde_json::from_str(&input).map_err(|_| "invalid body bytes")?;
                if bytes.len() > MAX_FETCH_BODY_BYTES {
                    return Err("body size limit exceeded".into());
                }
                let text = String::from_utf8_lossy(&bytes);
                Ok(serde_json::json!(
                    text.strip_prefix('\u{feff}').unwrap_or(&text)
                ))
            }
            "abort" => {
                let token: u64 = input.parse().map_err(|_| "invalid fetch token")?;
                let mut host = host.borrow_mut();
                if let Some(aborted) = host.fetches.pending.get_mut(&token)
                    && !*aborted
                {
                    *aborted = true;
                    if let Some((generation, sender)) = &host.script_events {
                        sender
                            .try_send(rook_protocol::WorkerOutput::CancelFetch {
                                generation: *generation,
                                token,
                            })
                            .map_err(|_| "fetch cancel output unavailable")?;
                    }
                }
                Ok(serde_json::Value::Null)
            }
            "resolve" => {
                let url = host.borrow().resolve(&input)?;
                let url = url::Url::parse(&url).map_err(|_| "invalid request URL")?;
                if !matches!(url.scheme(), "http" | "https")
                    || url.host().is_none()
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url.as_str().len() > 4096
                {
                    return Err("unsupported request URL or credentials".into());
                }
                Ok(serde_json::json!(url.as_str()))
            }
            "method" => Ok(serde_json::json!(rook_protocol::normalize_method(&input)?)),
            "header" => {
                let pair: Vec<String> =
                    serde_json::from_str(&input).map_err(|_| "invalid header guard")?;
                if pair.len() != 2 {
                    return Err("invalid header pair".into());
                }
                let (name, value) = (&pair[0], &pair[1]);
                Ok(
                    serde_json::json!({"forbidden":rook_protocol::forbidden_request_header(name,value),"safe":rook_protocol::cors_safelisted_header(name,value),"no_cors":rook_protocol::no_cors_header(name,value)}),
                )
            }
            "params_parse" => {
                if input.len() > MAX_FETCH_BODY_BYTES {
                    return Err("URLSearchParams byte limit exceeded".into());
                }
                let entries = url::form_urlencoded::parse(input.as_bytes())
                    .into_owned()
                    .take(rook_dom::MAX_FORM_ENTRIES + 1)
                    .collect::<Vec<_>>();
                rook_dom::Document::validate_form_entries(&entries)?;
                Ok(serde_json::json!(entries))
            }
            "params_encode" => {
                let entries: Vec<(String, String)> =
                    serde_json::from_str(&input).map_err(|_| "invalid URLSearchParams entries")?;
                rook_dom::Document::validate_form_entries(&entries)?;
                let mut out = url::form_urlencoded::Serializer::new(String::new());
                for (name, value) in entries {
                    out.append_pair(&name, &value);
                }
                let encoded = out.finish();
                if encoded.len() > MAX_FETCH_BODY_BYTES {
                    return Err("URLSearchParams encoded byte limit exceeded".into());
                }
                Ok(serde_json::json!(encoded))
            }
            "form_body" => {
                let entries: Vec<(String, String)> =
                    serde_json::from_str(&input).map_err(|_| "invalid FormData entries")?;
                let (body, content_type) =
                    super::form::encode_multipart(&entries, MAX_FETCH_BODY_BYTES)?;
                Ok(serde_json::json!({"bytes":body.into_bytes(),"content_type":content_type}))
            }
            "start" => {
                if input.len() > rook_protocol::MAX_FETCH_REQUEST_WIRE_BYTES {
                    return Err("fetch request limit exceeded".into());
                }
                let mut request: FetchRequest =
                    serde_json::from_str(&input).map_err(|_| "invalid fetch request")?;
                let mut host = host.borrow_mut();
                if !host.scripts_allowed {
                    return Err("fetch blocked by conservative CSP policy".into());
                }
                request.url = host.resolve(&request.url)?;
                if host.fetches.next >= MAX_FETCH_REQUESTS as u64 {
                    return Err("fetch request quota exhausted".into());
                }
                request.token = host.fetches.next + 1;
                request.validate()?;
                let prepared = host
                    .fetches
                    .prepared_bytes
                    .checked_add(request.body.as_ref().map_or(0, Vec::len))
                    .ok_or("fetch upload budget overflow")?;
                if prepared > MAX_FETCH_TOTAL_BYTES {
                    return Err("fetch document prepared body budget exceeded".into());
                }
                let (generation, sender) = host
                    .script_events
                    .as_ref()
                    .ok_or("fetch requires broker session")?;
                sender
                    .try_send(rook_protocol::WorkerOutput::Fetch {
                        generation: *generation,
                        request: request.clone(),
                    })
                    .map_err(|_| "fetch output queue unavailable")?;
                host.fetches.prepared_bytes = prepared;
                host.fetches.next = request.token;
                host.fetches.pending.insert(request.token, false);
                Ok(serde_json::json!(request.token))
            }
            _ => Err("unknown fetch operation".into()),
        }
    })();
    match outcome {
        Ok(value) => {
            if let Some(text) = v8::String::new(scope, &value.to_string())
                && let Some(value) = v8::json::parse(scope, text)
            {
                result.set(value);
            }
        }
        Err(error) => crate::dom::fail(scope, &error),
    }
}
impl super::Engine {
    pub fn deliver_fetch(&mut self, reply: FetchReply) {
        if self.poisoned || self.has_navigation() {
            return;
        }
        self.fetch_delivery = Some(reply);
        let _ = self.operation(
            &rook_protocol::Request::default(),
            super::Mode::FetchDelivery,
        );
    }
    pub(super) fn receive_fetch(&mut self) -> Result<String, String> {
        let mut reply = self.fetch_delivery.take().ok_or("missing fetch reply")?;
        let aborted = self
            .host
            .borrow_mut()
            .fetches
            .pending
            .remove(&reply.token)
            .ok_or("unexpected/replayed fetch reply")?;
        if aborted {
            return Ok("undefined".into());
        }
        if reply.response.is_some() == reply.error.is_some() {
            return Err("invalid fetch reply state".into());
        }
        if let Some(response) = &reply.response {
            let size = response.body.as_ref().map_or(0, Vec::len);
            let total = {
                let mut host = self.host.borrow_mut();
                host.fetches.bytes = host.fetches.bytes.saturating_add(size);
                host.fetches.bytes
            };
            if size > MAX_FETCH_BODY_BYTES || total > MAX_FETCH_TOTAL_BYTES {
                reply.response = None;
                reply.error = Some("Failed to fetch".into());
            }
        }
        let encoded = serde_json::to_string(&reply).map_err(|e| e.to_string())?;
        super::call_control(
            &mut self.isolate,
            &self.context,
            self.fetch_control
                .as_ref()
                .ok_or("missing fetch controller")?,
            "fetch",
            reply.token as usize,
            &encoded,
        )?;
        self.pump_ready()?;
        Ok("undefined".into())
    }
}
