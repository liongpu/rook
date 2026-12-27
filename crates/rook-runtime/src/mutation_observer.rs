use super::dom::{Host, HostSlot};
use rook_dom::{NodeId, ObserverOptions};
use serde_json::{Value, json};

struct Delivery(v8::Global<v8::Function>);

pub(super) fn bind(scope: &mut v8::PinScope, callback: v8::Local<v8::Value>) -> bool {
    if scope.get_slot::<Delivery>().is_some() {
        return true;
    }
    let Ok(callback) = v8::Local::<v8::Function>::try_from(callback) else {
        super::dom::fail(scope, "invalid mutation observer delivery callback");
        return false;
    };
    let callback = v8::Global::new(scope, callback);
    scope.set_slot(Delivery(callback));
    true
}

pub(super) fn schedule(scope: &mut v8::PinScope, host: &HostSlot) {
    let Some(delivery) = scope.get_slot::<Delivery>() else {
        return;
    };
    let result = {
        let mut host = host.borrow_mut();
        host.document
            .schedule_mutation_delivery()
            .and_then(|needed| {
                if needed {
                    host.jobs.charge_microtask()?;
                }
                Ok(needed)
            })
    };
    match result {
        Ok(false) => {}
        Ok(true) => {
            let delivery = delivery.0.clone();
            let callback = v8::Local::new(scope, &delivery);
            scope.enqueue_microtask(callback);
        }
        Err(error) => {
            host.borrow_mut().quota_error = Some(error);
            scope.terminate_execution();
        }
    }
}

pub(super) fn before_checkpoint(scope: &mut v8::PinScope) {
    if let Some(host) = scope.get_slot::<HostSlot>().cloned() {
        schedule(scope, &host);
    }
}

pub(super) fn checkpoint(scope: &mut v8::PinScope) {
    use rook_protocol::execution_profile::cpu_mark;
    cpu_mark("v8.checkpoint.enter");
    before_checkpoint(scope);
    cpu_mark("v8.microtasks.begin");
    scope.perform_microtask_checkpoint();
    cpu_mark("v8.microtasks.end");
    if scope.get_slot::<Delivery>().is_some()
        && let Some(host) = scope.get_slot::<HostSlot>()
    {
        host.borrow_mut().document.finish_mutation_checkpoint();
    }
}

pub(super) fn operation(
    host: &mut Host,
    task: &str,
    id: NodeId,
    a: &str,
    b: &str,
) -> Result<Value, String> {
    if task == "mutation_observe" {
        host.document.node(id)?;
        let observer = a.parse().map_err(|_| "invalid native observer ID")?;
        let options: ObserverOptions =
            serde_json::from_str(b).map_err(|_| "invalid mutation observer options")?;
        host.document
            .mutation_observers()
            .observe(observer, id, options)?;
        return Ok(Value::Null);
    }
    let observers = host.document.mutation_observers();
    let id = id as u32;
    match task {
        "mutation_create" => Ok(json!(observers.create()?)),
        "mutation_disconnect" => {
            observers.disconnect(id)?;
            Ok(Value::Null)
        }
        "mutation_take" | "mutation_deliver" => {
            serde_json::to_value(observers.take(id, task == "mutation_deliver")?)
                .map_err(|error| error.to_string())
        }
        "mutation_begin" => Ok(json!(observers.begin_delivery())),
        _ => Err("unknown mutation observer operation".into()),
    }
}
