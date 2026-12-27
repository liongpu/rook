//! Synchronous document.cookie uses a private reply lane, never a stale mirror.
use crate::dom::HostSlot;
use rook_protocol::{CookieDelivery, CookieRequest, WorkerOutput};
use std::sync::{Arc, Mutex, mpsc};
#[derive(Default)]
pub(crate) struct Cookies {
    pub inbox: Option<Arc<Mutex<mpsc::Receiver<CookieDelivery>>>>,
    token: u64,
}
fn fail(scope: &mut v8::PinScope, message: &str) {
    if let Some(text) = v8::String::new(scope, message) {
        let error = v8::Exception::error(scope, text);
        scope.throw_exception(error);
    }
}
pub(crate) fn callback(
    scope: &mut v8::PinScope,
    args: v8::FunctionCallbackArguments,
    mut result: v8::ReturnValue,
) {
    let Some(host) = scope.get_slot::<HostSlot>().cloned() else {
        scope.terminate_execution();
        return;
    };
    let set = args.get(0).boolean_value(scope);
    let value = if set {
        let Some(text) = args.get(1).to_string(scope) else {
            return;
        };
        if text.length() > 16 * 1024 {
            return;
        }
        let value = text.to_rust_string_lossy(scope);
        if value.len() > 16 * 1024 {
            return;
        }
        Some(value)
    } else {
        None
    };
    let (generation, sender, inbox, token, deadline) = {
        let mut host = host.borrow_mut();
        if !host.storage.seed.allowed {
            fail(scope, "SecurityError: document has no cookie origin grant");
            return;
        }
        let Some((generation, sender)) = host.script_events.clone() else {
            fail(scope, "SecurityError: cookie broker unavailable");
            return;
        };
        let Some(inbox) = host.cookies.inbox.clone() else {
            fail(scope, "SecurityError: cookie reply lane unavailable");
            return;
        };
        if host.cookies.token >= 4096 {
            fail(
                scope,
                "QuotaExceededError: document cookie operation budget exceeded",
            );
            return;
        }
        let Some(deadline) = super::broker_reply_deadline(host.layout.deadline) else {
            scope.terminate_execution();
            return;
        };
        host.cookies.token += 1;
        (generation, sender, inbox, host.cookies.token, deadline)
    };
    let Ok(inbox) = inbox.lock() else {
        scope.terminate_execution();
        return;
    };
    // A timed-out old realm cannot deliver a value into its successor.
    for old in inbox.try_iter() {
        if old.generation >= generation {
            scope.terminate_execution();
            return;
        }
    }
    if sender
        .try_send(WorkerOutput::Cookie {
            generation,
            request: CookieRequest { token, set: value },
        })
        .is_err()
    {
        scope.terminate_execution();
        return;
    }
    rook_protocol::execution_profile::mark("cookie.wait");
    let reply = inbox.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()));
    rook_protocol::execution_profile::mark("cookie.reply");
    let reply = match reply {
        Ok(reply) if reply.generation == generation && reply.token == token => reply,
        _ => {
            scope.terminate_execution();
            return;
        }
    };
    if let Some(error) = reply.error {
        fail(scope, &error);
        return;
    }
    if let Some(value) = reply.value
        && let Some(text) = v8::String::new(scope, &value)
    {
        result.set(text.into());
    }
}
