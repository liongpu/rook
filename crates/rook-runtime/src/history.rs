//! Bounded same-document session history. The broker approves each URL change
//! synchronously before native state commits. Serialized state never enters IPC.
use crate::dom::{Host, HostSlot};
use rook_protocol::{HistoryDelivery, HistoryRequest, WorkerOutput};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, mpsc};
use v8::{ValueDeserializerHelper, ValueSerializerHelper};

const ENTRIES: usize = 256;
const STATE_BYTES: usize = 64 * 1024;
const TOTAL_BYTES: usize = 1024 * 1024;
#[derive(Clone)]
struct Entry {
    url: String,
    state: Option<Vec<u8>>,
    scroll: rook_layout::view::Point,
    restore_scroll: bool,
}
pub(crate) struct History {
    entries: Vec<Entry>,
    index: usize,
    token: u64,
    pub inbox: Option<Arc<Mutex<mpsc::Receiver<HistoryDelivery>>>>,
}
impl History {
    pub fn new(url: &str) -> Self {
        Self {
            entries: vec![Entry {
                url: url.into(),
                state: None,
                scroll: Default::default(),
                restore_scroll: true,
            }],
            index: 0,
            token: 0,
            inbox: None,
        }
    }
    pub(crate) fn restores_scroll(&self) -> bool {
        self.entries[self.index].restore_scroll
    }
    fn updated(
        &self,
        url: String,
        state: Option<Vec<u8>>,
        replace: bool,
        position: rook_layout::view::Point,
    ) -> Result<(Vec<Entry>, usize), String> {
        let mut entries = self.entries.clone();
        let mut index = self.index;
        entries[index].scroll = position;
        let entry = Entry {
            url,
            state,
            scroll: position,
            restore_scroll: entries[index].restore_scroll,
        };
        if replace {
            entries[index] = entry;
        } else {
            entries.truncate(index + 1);
            entries.push(entry);
            index += 1;
            // Preserve the first entry, evict the oldest following entry.
            if entries.len() > ENTRIES {
                entries.remove(1);
                index -= 1;
            }
        }
        let retained = entries
            .iter()
            .map(|e| e.url.len() + e.state.as_ref().map_or(0, Vec::len))
            .sum::<usize>();
        if retained > TOTAL_BYTES {
            return Err("QuotaExceededError: history retained byte limit exceeded".into());
        }
        Ok((entries, index))
    }
}
fn broker_commit(host: &mut Host, target: &str) -> Result<(), String> {
    if target.len() > 4096 || !rook_protocol::can_rewrite_document_url(&host.url, target) {
        return Err("SecurityError: document URL cannot be rewritten".into());
    }
    if host.history.token >= 4096 {
        return Err("QuotaExceededError: history update budget exceeded".into());
    }
    // The one-shot offline page runner has no broker or origin grants. Its
    // local URL/state can change without manufacturing any authority. Served
    // sessions, including metadata-only loads, always use the broker lane.
    if host.script_events.is_none() && !host.storage.seed.allowed {
        host.history.token += 1;
        host.url = target.into();
        host.document.notify_metadata_changed();
        return Ok(());
    }
    let (generation, sender) = host
        .script_events
        .clone()
        .ok_or("SecurityError: history broker unavailable")?;
    let inbox = host
        .history
        .inbox
        .clone()
        .ok_or("SecurityError: history reply lane unavailable")?;
    let inbox = inbox
        .lock()
        .map_err(|_| "history protocol failure: reply lane poisoned")?;
    for old in inbox.try_iter() {
        if old.generation >= generation {
            return Err("history protocol failure: invalid reply generation".into());
        }
    }
    let token = host.history.token + 1;
    let exchange = (|| {
        let deadline = super::broker_reply_deadline(host.layout.deadline)
            .ok_or("execution deadline exceeded")?;
        sender
            .try_send(WorkerOutput::History {
                generation,
                request: HistoryRequest {
                    token,
                    previous: host.url.clone(),
                    url: target.into(),
                },
            })
            .map_err(|_| "history output unavailable")?;
        rook_protocol::execution_profile::mark("history.wait");
        let reply =
            inbox.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()));
        rook_protocol::execution_profile::mark("history.reply");
        let reply = reply.map_err(|_| "history broker deadline exceeded")?;
        if reply.generation != generation || reply.token != token {
            return Err("invalid history broker reply");
        }
        Ok(())
    })();
    if let Err(reason) = exchange {
        let failure = format!("history protocol failure: {reason}");
        host.quota_error = Some(failure.clone());
        return Err(failure);
    }
    host.history.token = token;
    host.url = target.into();
    host.document.notify_metadata_changed();
    Ok(())
}
fn change(
    host: &mut Host,
    url: String,
    state: Option<Vec<u8>>,
    replace: bool,
) -> Result<(), String> {
    let position = host.scrolls.positions.get(&0).copied().unwrap_or_default();
    let (entries, index) = host
        .history
        .updated(url.clone(), state, replace, position)?;
    broker_commit(host, &url)?;
    host.history.entries = entries;
    host.history.index = index;
    Ok(())
}
pub(crate) fn fragment_navigation(
    host: &mut Host,
    target: &str,
    replace: bool,
    hash_assignment: bool,
) -> Result<Option<Value>, String> {
    let old = url::Url::parse(&host.url).map_err(|e| e.to_string())?;
    let new = url::Url::parse(target).map_err(|e| e.to_string())?;
    let mut a = old.clone();
    a.set_fragment(None);
    let mut b = new.clone();
    b.set_fragment(None);
    if a != b || (new.fragment().is_none() && !hash_assignment) {
        return Ok(None);
    }
    let previous = host.url.clone();
    if old.fragment() == new.fragment() {
        return Ok(Some(json!({"same_document":true,"changed":false})));
    }
    change(host, target.into(), None, replace)?;
    Ok(Some(
        json!({"same_document":true,"changed":true,"old_url":previous,"url":host.url}),
    ))
}
pub(crate) fn location_get(host: &Host, name: &str) -> Result<Value, String> {
    let url = url::Url::parse(&host.url).map_err(|e| e.to_string())?;
    let value = match name {
        "origin" => url.origin().ascii_serialization(),
        "protocol" => format!("{}:", url.scheme()),
        "hostname" => url.host_str().unwrap_or("").into(),
        "host" => match url.port() {
            Some(port) => format!("{}:{port}", url.host_str().unwrap_or("")),
            None => url.host_str().unwrap_or("").into(),
        },
        "port" => url.port().map(|p| p.to_string()).unwrap_or_default(),
        "pathname" => url.path().into(),
        "search" => url
            .query()
            .filter(|v| !v.is_empty())
            .map(|v| format!("?{v}"))
            .unwrap_or_default(),
        "hash" => url
            .fragment()
            .filter(|v| !v.is_empty())
            .map(|v| format!("#{v}"))
            .unwrap_or_default(),
        _ => return Err("invalid Location component".into()),
    };
    Ok(json!(value))
}
pub(crate) fn location_set(host: &mut Host, name: &str, value: &str) -> Result<Value, String> {
    let mut url = url::Url::parse(&host.url).map_err(|e| e.to_string())?;
    match name {
        "protocol" => {
            if url.set_scheme(value.trim_end_matches(':')).is_err() {
                return Ok(Value::Null);
            }
        }
        "hostname" => {
            if url.set_host(Some(value)).is_err() {
                return Ok(Value::Null);
            }
        }
        "host" => {
            let Ok(authority) = url::Url::parse(&format!("{}://{value}", url.scheme())) else {
                return Ok(Value::Null);
            };
            if !authority.username().is_empty() || authority.password().is_some() {
                return Ok(Value::Null);
            }
            if url.set_host(authority.host_str()).is_err()
                || url.set_port(authority.port()).is_err()
            {
                return Ok(Value::Null);
            }
        }
        "port" => {
            let port = if value.is_empty() {
                None
            } else {
                let Ok(port) = value.parse() else {
                    return Ok(Value::Null);
                };
                Some(port)
            };
            if url.set_port(port).is_err() {
                return Ok(Value::Null);
            }
        }
        "pathname" => url.set_path(value),
        "search" => url.set_query(if value.is_empty() {
            None
        } else {
            Some(value.strip_prefix('?').unwrap_or(value))
        }),
        // Location.hash differs from URL.hash: the empty setter leaves a
        // present, empty fragment, so href retains the trailing '#'.
        "hash" => url.set_fragment(Some(value.strip_prefix('#').unwrap_or(value))),
        _ => return Err("invalid Location component".into()),
    }
    if let Some(result) = fragment_navigation(host, url.as_str(), false, name == "hash")? {
        return Ok(result);
    }
    host.navigation = Some(url.into());
    host.form_submission = None;
    Ok(Value::Null)
}
fn error(scope: &mut v8::PinScope, text: &str) {
    if let Some(text) = v8::String::new(scope, text) {
        let error = v8::Exception::error(scope, text);
        scope.throw_exception(error);
    }
}
pub(super) fn history_error<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    check: v8::Local<'s, v8::Function>,
    text: &str,
) {
    let (name, message) = text.split_once(':').unwrap_or(("Error", text));
    let allow = std::pin::pin!(v8::AllowJavascriptExecutionScope::new(scope));
    let scope = &mut allow.init();
    let Some(message) = v8::String::new(scope, message.trim()) else {
        return;
    };
    let Some(name) = v8::String::new(scope, name) else {
        return;
    };
    let receiver = v8::undefined(scope).into();
    if let Some(exception) = check.call(scope, receiver, &[message.into(), name.into()]) {
        scope.throw_exception(exception);
    }
}
struct CloneWriter {
    host_check: v8::Global<v8::Function>,
}
impl v8::ValueSerializerImpl for CloneWriter {
    fn get_shared_array_buffer_id<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        _: v8::Local<'s, v8::SharedArrayBuffer>,
    ) -> Option<u32> {
        let check = v8::Local::new(scope, &self.host_check);
        history_error(
            scope,
            check,
            "DataCloneError: shared buffers cannot be serialized",
        );
        None
    }
    fn get_wasm_module_transfer_id(
        &self,
        scope: &mut v8::PinScope<'_, '_>,
        _: v8::Local<v8::WasmModuleObject>,
    ) -> Option<u32> {
        let check = v8::Local::new(scope, &self.host_check);
        history_error(
            scope,
            check,
            "DataCloneError: Wasm modules cannot be serialized",
        );
        None
    }
    fn throw_data_clone_error<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        _message: v8::Local<'s, v8::String>,
    ) {
        let check = v8::Local::new(scope, &self.host_check);
        history_error(scope, check, "DataCloneError: value cannot be cloned");
    }
    fn has_custom_host_object(&self, _: &v8::Isolate) -> bool {
        true
    }
    fn is_host_object<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        object: v8::Local<'s, v8::Object>,
    ) -> Option<bool> {
        // The only JS invoked here is the private captured brand checker. It
        // uses captured WeakMap intrinsics and never reads page properties.
        let allow = std::pin::pin!(v8::AllowJavascriptExecutionScope::new(scope));
        let scope = &mut allow.init();
        let check = v8::Local::new(scope, &self.host_check);
        let receiver = v8::undefined(scope).into();
        check
            .call(scope, receiver, &[object.into()])
            .map(|v| v.is_true())
    }
    fn write_host_object<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        _: v8::Local<'s, v8::Object>,
        _: &dyn v8::ValueSerializerHelper,
    ) -> Option<bool> {
        let check = v8::Local::new(scope, &self.host_check);
        history_error(
            scope,
            check,
            "DataCloneError: platform objects cannot be cloned",
        );
        None
    }
}
struct CloneReader;
impl v8::ValueDeserializerImpl for CloneReader {}
pub(super) fn decode<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    bytes: Option<&[u8]>,
) -> Option<v8::Local<'s, v8::Value>> {
    let Some(bytes) = bytes else {
        return Some(v8::null(scope).into());
    };
    let reader = v8::ValueDeserializer::new(scope, Box::new(CloneReader), bytes);
    if reader.read_header(scope.get_current_context()) != Some(true) {
        return None;
    }
    reader.read_value(scope.get_current_context())
}

pub(super) fn encode<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
    host_check: v8::Local<'s, v8::Function>,
) -> Option<Vec<u8>> {
    let writer = v8::ValueSerializer::new(
        scope,
        Box::new(CloneWriter {
            host_check: v8::Global::new(scope, host_check),
        }),
    );
    writer.write_header();
    (writer.write_value(scope.get_current_context(), value) == Some(true)).then(|| writer.release())
}

pub(crate) fn callback<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    host: &HostSlot,
    kind: &str,
    input: &str,
    value: v8::Local<'s, v8::Value>,
    host_check: v8::Local<'s, v8::Value>,
    result: &mut v8::ReturnValue,
) {
    if kind == "history_length" {
        result.set_uint32(host.borrow().history.entries.len() as u32);
        return;
    }
    if kind == "history_restoration" {
        let mut h = host.borrow_mut();
        let index = h.history.index;
        if input == "auto" || input == "manual" {
            h.history.entries[index].restore_scroll = input == "auto";
        }
        if let Some(value) = v8::String::new(
            scope,
            if h.history.restores_scroll() {
                "auto"
            } else {
                "manual"
            },
        ) {
            result.set(value.into());
        }
        return;
    }
    if kind == "history_push" || kind == "history_replace" {
        let Ok(check) = v8::Local::<v8::Function>::try_from(host_check) else {
            error(scope, "invalid history clone brand checker");
            return;
        };
        // Serialization invokes author getters. Never hold a Rust host borrow
        // across it; a getter may reenter pushState, cookie or any DOM operation.
        let Some(bytes) = encode(scope, value, check) else {
            return;
        };
        if bytes.len() > STATE_BYTES {
            history_error(
                scope,
                check,
                "QuotaExceededError: history state byte limit exceeded",
            );
            return;
        }
        let Some(clone) = decode(scope, Some(&bytes)) else {
            return;
        };
        let target = {
            let h = host.borrow();
            if input.is_empty() {
                Ok(h.url.clone())
            } else {
                h.resolve(input)
                    .map_err(|_| "SecurityError: invalid history URL".to_string())
            }
        };
        let outcome = target.and_then(|url| {
            change(
                &mut host.borrow_mut(),
                url,
                Some(bytes),
                kind == "history_replace",
            )
        });
        match outcome {
            Ok(()) => result.set(clone),
            Err(e) => {
                if e.starts_with("history protocol failure") {
                    scope.terminate_execution();
                } else {
                    history_error(scope, check, &e);
                }
            }
        }
        return;
    }
    if kind == "history_go" {
        let Ok(check) = v8::Local::<v8::Function>::try_from(host_check) else {
            error(scope, "invalid history clone brand checker");
            return;
        };
        let Ok(delta) = input.parse::<i32>() else {
            error(scope, "invalid history traversal delta");
            return;
        };
        let (target, old) = {
            let h = host.borrow();
            let n = h.history.index as i64 + delta as i64;
            if n < 0 || n >= h.history.entries.len() as i64 || delta == 0 {
                result.set_null();
                return;
            }
            (
                (n as usize, h.history.entries[n as usize].clone()),
                h.url.clone(),
            )
        };
        let Some(state) = decode(scope, target.1.state.as_deref()) else {
            return;
        };
        if let Err(e) = broker_commit(&mut host.borrow_mut(), &target.1.url) {
            if e.starts_with("history protocol failure") {
                scope.terminate_execution();
            } else {
                history_error(scope, check, &e);
            }
            return;
        }
        {
            let mut h = host.borrow_mut();
            let index = h.history.index;
            let position = h.scrolls.positions.get(&0).copied().unwrap_or_default();
            h.history.entries[index].scroll = position;
            h.history.index = target.0;
        }
        let record = v8::Object::new(scope);
        for (name, value) in [
            ("scroll_x", target.1.scroll.x),
            ("scroll_y", target.1.scroll.y),
        ] {
            let Some(key) = v8::String::new(scope, name) else {
                return;
            };
            let value = v8::Number::new(scope, value);
            if record.create_data_property(scope, key.into(), value.into()) != Some(true) {
                return;
            }
        }
        for (name, text) in [("old_url", old.as_str()), ("url", target.1.url.as_str())] {
            let Some(key) = v8::String::new(scope, name) else {
                return;
            };
            let Some(text) = v8::String::new(scope, text) else {
                return;
            };
            if record.create_data_property(scope, key.into(), text.into()) != Some(true) {
                return;
            }
        }
        let Some(key) = v8::String::new(scope, "state") else {
            return;
        };
        if record.create_data_property(scope, key.into(), state) != Some(true) {
            return;
        }
        result.set(record.into());
        return;
    }
    error(scope, "unknown history operation");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expired_execution_does_not_send_a_history_commit() {
        let mut engine = crate::Engine::new(true, "https://a.test/initial", true, true).unwrap();
        let (send, receive) = mpsc::sync_channel(1);
        let (_send_reply, receive_reply) = mpsc::sync_channel(1);
        engine.set_script_sender(1, send);
        engine.set_history_inbox(Arc::new(Mutex::new(receive_reply)));

        let mut host = engine.host.borrow_mut();
        host.layout.deadline = Some(std::time::Instant::now());
        assert_eq!(
            broker_commit(&mut host, "https://a.test/next"),
            Err("history protocol failure: execution deadline exceeded".into())
        );
        assert!(matches!(receive.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert_eq!(host.url, "https://a.test/initial");
    }

    #[test]
    fn history_fifo_preserves_initial_and_accounts_retained_bytes() {
        let mut h = History::new("https://a.test/initial");
        for n in 0..260 {
            let (entries, index) = h
                .updated(
                    format!("https://a.test/{n}"),
                    None,
                    false,
                    Default::default(),
                )
                .unwrap();
            h.entries = entries;
            h.index = index;
        }
        assert_eq!(h.entries.len(), 256);
        assert_eq!(h.entries[0].url, "https://a.test/initial");
        assert_eq!(h.entries[1].url, "https://a.test/5");
        assert_eq!(h.index, 255);
        h.index = 2;
        let (entries, index) = h
            .updated(
                "https://a.test/branch".into(),
                None,
                false,
                Default::default(),
            )
            .unwrap();
        assert_eq!((entries.len(), index), (4, 3));
        assert!(
            h.updated(
                "https://a.test/large".into(),
                Some(vec![0; TOTAL_BYTES]),
                false,
                Default::default()
            )
            .is_err()
        );
        assert_eq!(h.entries.len(), 256);
    }
}
