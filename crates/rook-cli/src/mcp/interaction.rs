//! One outstanding prompt per stdio connection. No page-controlled prompt text,
//! sign-in destinations, raw form replies or identity claims in tool results.
use super::{Agent, ToolCall, error, result};
use rook_dom::ContactField;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use url::Url;

const FORM: &str = "rook_request_input";
const EXTERNAL: &str = "rook_open_user_flow";
const TTL: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(super) struct Interaction {
    form: bool,
    external: Option<Url>,
    sequence: u64,
    pending: Option<Pending>,
}

struct Pending {
    call: Value,
    id: String,
    deadline: Instant,
    target: Option<Field>,
}
struct Field {
    session: String,
    reference: String,
    origin: String,
    kind: ContactField,
}

fn label(kind: ContactField) -> &'static str {
    match kind {
        ContactField::Name => "Full name",
        ContactField::GivenName => "Given name",
        ContactField::FamilyName => "Family name",
        ContactField::Email => "Email address",
        ContactField::Organization => "Organization",
        ContactField::Tel => "Phone number",
    }
}

fn status(id: Value, state: &str, failed: bool) -> Value {
    let text = json!({"status":state}).to_string();
    result(
        id,
        json!({"content":[{"type":"text","text":text}],"isError":failed}),
    )
}

fn cancel_prompt(id: String, reason: &str) -> Value {
    json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":id,"reason":reason}})
}

pub(super) fn waiting_progress(call: &ToolCall, prompt: &Value) -> Option<Value> {
    let token = call.meta.as_ref()?.get("progressToken")?;
    if prompt["method"] != "elicitation/create" || !super::valid_id(token) {
        return None;
    }
    let message = if call.name == FORM {
        "Waiting for the user to confirm a contact value."
    } else {
        "Waiting for the user to approve opening their browser."
    };
    Some(json!({"jsonrpc":"2.0","method":"notifications/progress",
                "params":{"progressToken":token,"progress":1,"message":message}}))
}

// A fixed public entry point of the host application's choosing. Credentials,
// OAuth state and redirect parameters belong to that application in the browser.
fn entry(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let domain = url.domain()?;
    (raw.len() <= 512
        && url.scheme() == "https"
        && domain.contains('.')
        && !domain.ends_with(".local")
        && !domain.ends_with(".localhost")
        && domain.split('.').all(|s| {
            !s.is_empty()
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url
            .path()
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_-".contains(&b))
        && url.as_str() == raw)
        .then_some(url)
}

impl Interaction {
    pub(super) fn new(raw: Option<&str>) -> Result<Self, String> {
        let external = raw
            .map(|raw| {
                entry(raw)
                    .ok_or("expected canonical public HTTPS sign-in entry point without parameters")
            })
            .transpose()?;
        Ok(Self {
            external,
            ..Self::default()
        })
    }
    pub(super) fn negotiate(&mut self, capability: &Value) {
        self.form =
            capability["form"].is_object() || capability.as_object().is_some_and(|v| v.is_empty());
        if !capability["url"].is_object() {
            self.external = None;
        }
    }
    pub(super) fn list(&self, mut tools: Value) -> Value {
        let list = tools.as_array_mut().unwrap();
        if self.form {
            list.push(json!({"name":FORM,"description":"Ask the user for one non-secret profile value on a top-level network input with contact_field. Uses a current ref. Page and agent can read the value. Never request credentials, codes or tokens. Refresh snapshot afterwards.","inputSchema":{"type":"object","properties":{"session":{"type":"string"},"ref":{"type":"string"}},"required":["session","ref"],"additionalProperties":false}}));
        }
        if self.external.is_some() {
            list.push(json!({"name":EXTERNAL,"description":"Ask permission to open the host-configured external sign-in or OAuth page. Acceptance does not establish login or transfer a session.","inputSchema":{"type":"object","properties":{},"additionalProperties":false}}));
        }
        tools
    }
    pub(super) fn handles(&self, name: &str) -> bool {
        (name == FORM && self.form) || (name == EXTERNAL && self.external.is_some())
    }

    pub(super) fn start(&mut self, agent: &Agent, id: Value, call: &ToolCall) -> Value {
        if self.pending.is_some() {
            return status(id, "prompt_pending", true);
        }
        let args = call.arguments.as_object().unwrap();
        let Some(n) = self.sequence.checked_add(1) else {
            return status(id, "unavailable", true);
        };
        self.sequence = n;
        let prompt = format!("rook-input-{n}");
        let (params, target) = if call.name == FORM {
            let (Some(session), Some(reference)) = (
                call.arguments["session"].as_str(),
                call.arguments["ref"].as_str(),
            ) else {
                return error(id, -32602, "expected session and ref");
            };
            if args.len() != 2 {
                return error(id, -32602, "expected only session and ref");
            }
            let Some((origin, kind)) = agent.contact(session, reference) else {
                return status(id, "field_unavailable", true);
            };
            let title = label(kind);
            let message = format!(
                "Share {title} with {origin}? The page and agent can read it immediately. Never enter passwords, verification codes or tokens here."
            );
            (
                json!({"mode":"form","message":message,"requestedSchema":{"type":"object","properties":{"value":{"type":"string","title":title,"minLength":1,"maxLength":256}},"required":["value"]}}),
                Some(Field {
                    session: session.into(),
                    reference: reference.into(),
                    origin: origin.into(),
                    kind,
                }),
            )
        } else {
            if !args.is_empty() {
                return error(id, -32602, "external flow takes no arguments");
            }
            let Some(url) = &self.external else {
                return status(id, "unavailable", true);
            };
            let message = format!(
                "Continue sign-in or authorization at {} in your system browser? Check the destination before continuing. No credentials or sessions will be imported into Rook.",
                url.origin().ascii_serialization()
            );
            (
                json!({"mode":"url","message":message,"url":url.as_str(),"elicitationId":prompt}),
                None,
            )
        };
        let request =
            json!({"jsonrpc":"2.0","id":prompt,"method":"elicitation/create","params":params});
        self.pending = Some(Pending {
            call: id,
            id: prompt,
            deadline: Instant::now() + TTL,
            target,
        });
        request
    }
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.pending.as_ref().map(|p| p.deadline)
    }
    pub(super) fn expire(&mut self) -> Option<[Value; 2]> {
        if Instant::now() < self.deadline()? {
            return None;
        }
        let pending = self.pending.take()?;
        Some([
            cancel_prompt(pending.id, "The prompt has expired."),
            status(pending.call, "expired", true),
        ])
    }
    pub(super) fn cancel(&mut self, id: &Value) -> Option<Value> {
        if self.pending.as_ref()?.call != *id {
            return None;
        }
        let prompt = self.pending.take()?.id;
        Some(cancel_prompt(prompt, "The original request was cancelled."))
    }
    pub(super) fn revoke_unavailable(&mut self, agent: &Agent) -> Option<[Value; 2]> {
        let field = self.pending.as_ref()?.target.as_ref()?;
        if agent.contact(&field.session, &field.reference) == Some((&field.origin, field.kind)) {
            return None;
        }
        let pending = self.pending.take()?;
        Some([
            cancel_prompt(pending.id, "The document field is no longer current."),
            status(pending.call, "field_unavailable", true),
        ])
    }
    pub(super) fn finish(&mut self, agent: &mut Agent, reply: Value) -> Option<Value> {
        if reply["id"] != self.pending.as_ref()?.id {
            return None;
        }
        let pending = self.pending.take()?;
        let id = pending.call;
        if Instant::now() >= pending.deadline {
            return Some(status(id, "expired", true));
        }
        let invalid = || status(id.clone(), "invalid_reply", true);
        if reply["jsonrpc"] != "2.0"
            || reply.get("error").is_some()
            || reply.get("method").is_some()
        {
            return Some(invalid());
        }
        let answer = &reply["result"];
        match answer["action"].as_str() {
            Some("cancel") => return Some(status(id, "cancelled", false)),
            Some("decline") => return Some(status(id, "declined", false)),
            Some("accept") => {}
            _ => return Some(invalid()),
        }
        let Some(field) = pending.target else {
            return Some(if answer.get("content").is_none() {
                status(id, "accepted_external", false)
            } else {
                invalid()
            });
        };
        let content = &answer["content"];
        let Some(value) = content["value"].as_str() else {
            return Some(invalid());
        };
        if !content.as_object().is_some_and(|o| o.len() == 1)
            || value.trim().is_empty()
            || value.chars().count() > 256
            || value.chars().any(char::is_control)
        {
            return Some(invalid());
        }
        let ok = agent
            .fill_contact(
                &field.session,
                &field.reference,
                &field.origin,
                field.kind,
                value.to_owned(),
            )
            .unwrap_or(false);
        Some(status(id, if ok { "filled" } else { "fill_failed" }, !ok))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_fixed_https_entry_points() {
        assert!(entry("https://account.example.org/connect").is_some());
        for bad in [
            "http://account.example.org/connect",
            "https://username@account.example.org/",
            "https://localhost/",
            "https://127.0.0.1/",
            "https://app.local/",
            "https://account.example.org/auth?token=example",
            "https://account.example.org/#state",
            "https://account.example.org:4443/",
            "https://account.example.org/../login",
        ] {
            assert!(entry(bad).is_none());
        }
    }
    #[test]
    fn timeout_completes_original_once_and_drops_late_replies() {
        let mut i = Interaction::default();
        let mut agent = Agent::new(Default::default()).unwrap();
        i.pending = Some(Pending {
            call: json!("original"),
            id: "prompt".into(),
            deadline: Instant::now(),
            target: None,
        });
        let [cancel, result] = i.expire().unwrap();
        assert_eq!(cancel["method"], "notifications/cancelled");
        assert_eq!(cancel["params"]["requestId"], "prompt");
        assert_eq!(result["id"], "original");
        assert_eq!(result["result"]["isError"], true);
        assert!(i.expire().is_none());
        assert!(
            i.finish(
                &mut agent,
                json!({"id":"prompt","jsonrpc":"2.0","result":{"action":"accept"}})
            )
            .is_none()
        );
    }
}
