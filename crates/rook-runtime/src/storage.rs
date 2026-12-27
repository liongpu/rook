//! Private synchronous UTF-16 mirror; only ordered broker events can persist writes.
use crate::dom::{Host, HostSlot};
use rook_protocol::{
    MAX_STORAGE_WRITE_UNITS, MAX_STORAGE_WRITES, StorageChange, StorageKind, StorageMutation,
    StorageSeed, WorkerOutput,
};
use std::sync::mpsc::TrySendError;
#[derive(Default)]
pub(crate) struct Storage {
    pub seed: StorageSeed,
    sequence: u64,
    spent: usize,
}
enum Output {
    Void,
    Number(u32),
    Text(Option<Vec<u16>>),
    Keys(Vec<Vec<u16>>),
}
fn invoke(
    host: &mut Host,
    op: &str,
    kind: StorageKind,
    a: Vec<u16>,
    b: Vec<u16>,
) -> Result<Output, String> {
    host.storage.seed.require()?;
    let area = host.storage.seed.area(kind);
    match op {
        "check" => return Ok(Output::Void),
        "length" => return Ok(Output::Number(area.entries.len() as u32)),
        "get" => return Ok(Output::Text(area.get(&a).map(<[u16]>::to_vec))),
        "key" => {
            let index = String::from_utf16(&a)
                .map_err(|_| "invalid storage key index")?
                .parse::<u32>()
                .map_err(|_| "invalid storage key index")?;
            return Ok(Output::Text(
                area.entries.get(index as usize).map(|(k, _)| k.clone()),
            ));
        }
        "keys" => {
            return Ok(Output::Keys(
                area.entries.iter().map(|(k, _)| k.clone()).collect(),
            ));
        }
        _ => {}
    }
    let mutation = match op {
        "set" => StorageMutation::Set { key: a, value: b },
        "remove" => StorageMutation::Remove { key: a },
        "clear" => StorageMutation::Clear,
        _ => return Err("unknown storage operation".into()),
    };
    let storage = &mut host.storage;
    let mut next = storage.seed.clone();
    if !next.apply(kind, &mutation)? {
        return Ok(Output::Void);
    }
    let sequence = storage.sequence + 1;
    let spent = storage.spent.saturating_add(mutation.units());
    if sequence > MAX_STORAGE_WRITES || spent > MAX_STORAGE_WRITE_UNITS {
        return Err("QuotaExceededError: document storage mutation budget exceeded".into());
    }
    let (generation, sender) = host
        .script_events
        .as_ref()
        .ok_or("SecurityError: storage broker unavailable")?;
    rook_protocol::execution_profile::cpu_mark("storage.send.begin");
    let queued = sender.try_send(WorkerOutput::Storage {
        generation: *generation,
        change: StorageChange {
            sequence,
            kind,
            mutation,
        },
    });
    rook_protocol::execution_profile::cpu_mark("storage.send.end");
    // Never park inside a V8 callback while the broker drains earlier writes.
    queued.map_err(|error| match error {
        TrySendError::Full(_) => "QuotaExceededError: storage broker queue is full",
        TrySendError::Disconnected(_) => "storage broker channel closed",
    })?;
    storage.seed = next;
    storage.sequence = sequence;
    storage.spent = spent;
    Ok(Output::Void)
}
fn error(scope: &mut v8::PinScope, message: &str) {
    if let Some(text) = v8::String::new(scope, message) {
        let error = v8::Exception::error(scope, text);
        scope.throw_exception(error);
    }
}
fn units(scope: &mut v8::PinScope, value: v8::Local<v8::Value>) -> Option<Vec<u16>> {
    let text = value.to_string(scope)?;
    if text.length() > 64 * 1024 {
        error(scope, "QuotaExceededError: storage argument limit exceeded");
        return None;
    }
    let mut out = vec![0; text.length()];
    text.write_v2(scope, 0, &mut out, v8::WriteFlags::empty());
    Some(out)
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
    let Some(op) = args.get(0).to_string(scope) else {
        return;
    };
    if op.length() > 16 {
        error(scope, "invalid storage operation");
        return;
    }
    let op = op.to_rust_string_lossy(scope);
    let Some(kind) = args.get(1).uint32_value(scope) else {
        return;
    };
    let kind = match kind {
        0 => StorageKind::Local,
        1 => StorageKind::Session,
        _ => {
            error(scope, "invalid storage type");
            return;
        }
    };
    // Conversion may reenter JS; never keep the host borrow across it.
    let Some(a) = units(scope, args.get(2)) else {
        return;
    };
    let Some(b) = units(scope, args.get(3)) else {
        return;
    };
    let output = invoke(&mut host.borrow_mut(), &op, kind, a, b);
    match output {
        Ok(Output::Void) => {}
        Ok(Output::Number(n)) => result.set(v8::Integer::new_from_unsigned(scope, n).into()),
        Ok(Output::Text(None)) => result.set(v8::null(scope).into()),
        Ok(Output::Text(Some(text))) => {
            if let Some(s) = v8::String::new_from_two_byte(scope, &text, v8::NewStringType::Normal)
            {
                result.set(s.into())
            } else {
                scope.terminate_execution();
            }
        }
        Ok(Output::Keys(keys)) => {
            let list = v8::Array::new(scope, keys.len() as i32);
            for (i, key) in keys.iter().enumerate() {
                let Some(s) = v8::String::new_from_two_byte(scope, key, v8::NewStringType::Normal)
                else {
                    scope.terminate_execution();
                    return;
                };
                let Some(index) = v8::String::new(scope, &i.to_string()) else {
                    scope.terminate_execution();
                    return;
                };
                if list
                    .create_data_property(scope, index.into(), s.into())
                    .is_none()
                {
                    scope.terminate_execution();
                    return;
                }
            }
            result.set(list.into())
        }
        Err(message) => error(scope, &message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn storage_backpressure_leaves_the_mirror_and_sequence_unchanged() {
        let mut engine = crate::Engine::new(true, "https://example.test/", true, true).unwrap();
        let (sender, receiver) = mpsc::sync_channel(1);
        engine.set_script_sender(1, sender);
        engine
            .set_storage(StorageSeed {
                allowed: true,
                writable: true,
                allowance: 128,
                ..StorageSeed::default()
            })
            .unwrap();

        let mut host = engine.host.borrow_mut();
        let key: Vec<_> = "k".encode_utf16().collect();
        let first: Vec<_> = "first".encode_utf16().collect();
        let second: Vec<_> = "second".encode_utf16().collect();
        invoke(
            &mut host,
            "set",
            StorageKind::Local,
            key.clone(),
            first.clone(),
        )
        .unwrap();
        let error = invoke(
            &mut host,
            "set",
            StorageKind::Local,
            key.clone(),
            second.clone(),
        )
        .err();
        assert_eq!(
            error.as_deref(),
            Some("QuotaExceededError: storage broker queue is full")
        );
        assert_eq!(host.storage.seed.local.get(&key), Some(first.as_slice()));
        assert_eq!(host.storage.spent, key.len() + first.len());
        assert!(matches!(
            receiver.try_recv(),
            Ok(WorkerOutput::Storage {
                change: StorageChange { sequence: 1, .. },
                ..
            })
        ));

        invoke(
            &mut host,
            "set",
            StorageKind::Local,
            key.clone(),
            second.clone(),
        )
        .unwrap();
        assert_eq!(host.storage.seed.local.get(&key), Some(second.as_slice()));
        assert!(matches!(
            receiver.try_recv(),
            Ok(WorkerOutput::Storage {
                change: StorageChange { sequence: 2, .. },
                ..
            })
        ));
    }
}
