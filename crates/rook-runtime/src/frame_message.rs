use super::{Engine, dom::HostSlot, frame, history};
use rook_protocol::{
    FrameMessage, FrameMessageDelivery, FrameMessagePeer, MAX_FRAME_MESSAGE_BYTES,
    MAX_FRAME_MESSAGE_TOTAL_BYTES, MAX_FRAME_MESSAGES, WorkerOutput, valid_frame_clone,
};
use serde::{Deserialize, Serialize};

#[derive(Default)]
pub(crate) struct Messages {
    pub(crate) depth: u8,
    sent: u64,
    bytes: usize,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DeliveryTicket {
    target: FrameMessagePeer,
    target_origin: String,
}

pub(super) fn prepare<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    host: &HostSlot,
    node: usize,
    peer: &str,
    input_origin: &str,
    brand: v8::Local<'s, v8::Value>,
    result: &mut v8::ReturnValue,
) {
    let Ok(check) = v8::Local::<v8::Function>::try_from(brand) else {
        return;
    };
    let target_origin = match input_origin {
        "*" | "/" => input_origin.to_owned(),
        input if input.len() <= 4096 => match url::Url::parse(input) {
            Ok(url) => url.origin().ascii_serialization(),
            Err(_) => {
                history::history_error(
                    scope,
                    check,
                    "SyntaxError: invalid postMessage target origin",
                );
                return;
            }
        },
        _ => {
            history::history_error(
                scope,
                check,
                "SyntaxError: postMessage target origin exceeds limit",
            );
            return;
        }
    };
    let destination = match peer {
        "local" => Some(FrameMessagePeer::Local),
        "ancestor" => u8::try_from(node)
            .ok()
            .filter(|levels| *levels > 0 && *levels <= host.borrow().frame_messages.depth)
            .map(|levels| FrameMessagePeer::Ancestor { levels }),
        "child" => frame::message_signature(&host.borrow(), node)
            .map(|signature| FrameMessagePeer::Child { node, signature }),
        "endpoint" => Some(FrameMessagePeer::Endpoint { id: node }).filter(FrameMessagePeer::valid),
        _ => None,
    };
    let Some(target) = destination else { return };
    if let Ok(ticket) = serde_json::to_string(&DeliveryTicket {
        target,
        target_origin,
    }) && let Some(value) = v8::String::new(scope, &ticket)
    {
        result.set(value.into());
    }
}

pub(super) fn send<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    host: &HostSlot,
    ticket: &str,
    data: &str,
    brand: v8::Local<'s, v8::Value>,
) {
    let Ok(check) = v8::Local::<v8::Function>::try_from(brand) else {
        return;
    };
    let Ok(DeliveryTicket {
        target,
        target_origin,
    }) = serde_json::from_str(ticket)
    else {
        return;
    };
    let mut h = host.borrow_mut();
    // Cloning can invoke author getters and change an iframe's source.
    if matches!(&target, FrameMessagePeer::Child { node, signature }
        if frame::message_signature(&h, *node).as_ref() != Some(signature))
    {
        return;
    }
    let Some((generation, sender)) = h.script_events.clone() else {
        drop(h);
        history::history_error(
            scope,
            check,
            "NotSupportedError: postMessage requires a browsing session",
        );
        return;
    };
    let budget = &mut h.frame_messages;
    if !valid_frame_clone(data)
        || budget.sent >= MAX_FRAME_MESSAGES
        || budget.bytes + data.len() > MAX_FRAME_MESSAGE_TOTAL_BYTES
    {
        drop(h);
        history::history_error(
            scope,
            check,
            "QuotaExceededError: postMessage document budget exceeded",
        );
        return;
    }
    budget.sent += 1;
    budget.bytes += data.len();
    let message = FrameMessage {
        token: budget.sent,
        target,
        target_origin,
        data: data.to_owned(),
    };
    if sender
        .try_send(WorkerOutput::FrameMessage {
            generation,
            message,
        })
        .is_err()
    {
        h.quota_error = Some("postMessage worker output unavailable".into());
    }
}

pub(super) fn clone_local<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
    brand: v8::Local<'s, v8::Value>,
    result: &mut v8::ReturnValue,
) {
    let Ok(check) = v8::Local::<v8::Function>::try_from(brand) else {
        return;
    };
    let Some(bytes) = history::encode(scope, value, check) else {
        return;
    };
    if bytes.len() > MAX_FRAME_MESSAGE_BYTES {
        history::history_error(
            scope,
            check,
            "QuotaExceededError: postMessage serialized state exceeds limit",
        );
        return;
    }
    if let Some(value) = history::decode(scope, Some(&bytes)) {
        result.set(value);
    }
}

impl Engine {
    pub(super) fn deliver_frame_message(
        &mut self,
        delivery: &FrameMessageDelivery,
    ) -> Result<(), String> {
        let (peer, id) = {
            let host = self.host.borrow();
            match &delivery.source {
                FrameMessagePeer::Local => ("local", 0),
                FrameMessagePeer::Ancestor { levels }
                    if *levels > 0 && *levels <= host.frame_messages.depth =>
                {
                    ("ancestor", usize::from(*levels))
                }
                FrameMessagePeer::Child { node, signature }
                    if frame::message_signature(&host, *node).as_ref() == Some(signature) =>
                {
                    ("child", *node)
                }
                FrameMessagePeer::Endpoint { id } if delivery.source.valid() => ("endpoint", *id),
                _ => return Ok(()),
            }
        };
        if !valid_frame_clone(&delivery.data) || delivery.origin.len() > 4096 {
            return Err("invalid frame message delivery".into());
        }
        let value = serde_json::json!({
            "origin": delivery.origin,
            "data": delivery.data,
            "peer": peer,
        });
        super::call_control(
            &mut self.isolate,
            &self.context,
            self.lifecycle.as_ref().ok_or("missing page controller")?,
            "frame_message",
            id,
            &value.to_string(),
        )
    }
}
