//! Native legacy property object. It has no IO authority or page-selected IDs.
const MAX_DATASET_OBJECTS: usize = 8192;
use crate::dom::{HostSlot, fail};
use rook_dom::NodeId;

#[derive(Default)]
pub(crate) struct Budget {
    template: Option<v8::Global<v8::ObjectTemplate>>,
    exception: Option<v8::Global<v8::Function>>,
    objects: usize,
    operations: usize,
    visits: usize,
    key_bytes: usize,
    output_bytes: usize,
}
impl Budget {
    fn visit(&mut self, count: usize, key_bytes: usize) -> Result<(), String> {
        self.operations = self.operations.saturating_add(1);
        self.visits = self.visits.saturating_add(count);
        self.key_bytes = self.key_bytes.saturating_add(key_bytes);
        if self.operations > 65536
            || self.visits > 4 * 1024 * 1024
            || self.key_bytes > 4 * 1024 * 1024
        {
            return Err("dataset operation/traversal/key budget exceeded".into());
        }
        Ok(())
    }
    fn output(&mut self, bytes: usize) -> Result<(), String> {
        self.output_bytes = self.output_bytes.saturating_add(bytes);
        if self.output_bytes > 8 * 1024 * 1024 {
            return Err("dataset output budget exceeded".into());
        }
        Ok(())
    }
}
fn error(scope: &mut v8::PinScope, host: &HostSlot, message: String) {
    if message.contains("limit exceeded") || message.contains("budget exceeded") {
        host.borrow_mut().quota_error = Some(message);
        scope.terminate_execution();
        return;
    }
    if let Some((name, detail)) = message.split_once(':')
        && matches!(name, "SyntaxError" | "InvalidCharacterError")
    {
        let constructor = {
            host.borrow()
                .dataset
                .exception
                .as_ref()
                .map(|c| v8::Local::new(scope, c))
        };
        if let (Some(constructor), Some(detail), Some(name)) = (
            constructor,
            v8::String::new(scope, detail.trim()),
            v8::String::new(scope, name),
        ) && let Some(exception) = constructor.new_instance(scope, &[detail.into(), name.into()])
        {
            scope.throw_exception(exception.into());
        }
        return;
    }
    fail(scope, &message);
}
fn text(scope: &mut v8::PinScope, host: &HostSlot, value: v8::Local<v8::Value>) -> Option<String> {
    // ToString can reenter page code. Callers never hold a RefCell borrow here.
    let string = value.to_string(scope)?;
    if string.length() > 64 * 1024 {
        error(scope, host, "dataset argument limit exceeded".into());
        return None;
    }
    let string = string.to_rust_string_lossy(scope);
    if string.len() > 64 * 1024 {
        error(scope, host, "dataset argument limit exceeded".into());
        return None;
    }
    Some(string)
}
fn access(
    scope: &mut v8::PinScope,
    args: &v8::PropertyCallbackArguments,
    name: v8::Local<v8::Name>,
) -> Option<(HostSlot, NodeId, String)> {
    if name.is_symbol() {
        return None;
    }
    let Some(host) = scope.get_slot::<HostSlot>().cloned() else {
        scope.terminate_execution();
        return None;
    };
    let field = args.holder().get_internal_field(scope, 0)?;
    let id = v8::Local::<v8::Uint32>::try_from(field).ok()?.value() as usize;
    let name = text(scope, &host, name.into())?;
    let check = {
        let mut h = host.borrow_mut();
        h.document
            .dataset_element(id)
            .and_then(|count| h.dataset.visit(count, name.len()))
    };
    if let Err(e) = check {
        error(scope, &host, e);
        return None;
    }
    Some((host, id, name))
}
fn value(
    scope: &mut v8::PinScope,
    host: &HostSlot,
    id: NodeId,
    name: &str,
) -> Option<Option<String>> {
    let result = {
        let mut h = host.borrow_mut();
        let result = h
            .document
            .dataset_get(id, name)
            .map(|v| v.map(str::to_owned));
        result.and_then(|v| {
            h.dataset.output(v.as_ref().map_or(0, String::len))?;
            Ok(v)
        })
    };
    match result {
        Ok(v) => Some(v),
        Err(e) => {
            error(scope, host, e);
            None
        }
    }
}
fn getter(
    scope: &mut v8::PinScope,
    name: v8::Local<v8::Name>,
    args: v8::PropertyCallbackArguments,
    mut rv: v8::ReturnValue,
) -> v8::Intercepted {
    let Some((h, id, name)) = access(scope, &args, name) else {
        return v8::Intercepted::kNo;
    };
    match value(scope, &h, id, &name) {
        Some(Some(text)) => {
            if let Some(v) = v8::String::new(scope, &text) {
                rv.set(v.into());
            }
            v8::Intercepted::kYes
        }
        Some(None) => v8::Intercepted::kNo,
        None => v8::Intercepted::kYes,
    }
}
fn write(
    scope: &mut v8::PinScope,
    args: &v8::PropertyCallbackArguments,
    name: v8::Local<v8::Name>,
    input: v8::Local<v8::Value>,
) -> Option<bool> {
    let (h, id, name) = access(scope, args, name)?;
    let Some(value) = text(scope, &h, input) else {
        return Some(false);
    };
    let result = h.borrow_mut().document.dataset_set(id, &name, &value);
    match result {
        Ok(()) => Some(true),
        Err(e) => {
            error(scope, &h, e);
            Some(false)
        }
    }
}
fn setter(
    scope: &mut v8::PinScope,
    name: v8::Local<v8::Name>,
    value: v8::Local<v8::Value>,
    args: v8::PropertyCallbackArguments,
    mut rv: v8::ReturnValue<v8::Boolean>,
) -> v8::Intercepted {
    match write(scope, &args, name, value) {
        Some(ok) => {
            rv.set_bool(ok);
            v8::Intercepted::kYes
        }
        None => v8::Intercepted::kNo,
    }
}
fn query(
    scope: &mut v8::PinScope,
    name: v8::Local<v8::Name>,
    args: v8::PropertyCallbackArguments,
    mut rv: v8::ReturnValue<v8::Integer>,
) -> v8::Intercepted {
    let Some((h, id, name)) = access(scope, &args, name) else {
        return v8::Intercepted::kNo;
    };
    let present = h
        .borrow()
        .document
        .dataset_get(id, &name)
        .map(|v| v.is_some());
    match present {
        Ok(true) => {
            rv.set_int32(0);
            v8::Intercepted::kYes
        }
        Ok(false) => v8::Intercepted::kNo,
        Err(e) => {
            error(scope, &h, e);
            v8::Intercepted::kYes
        }
    }
}
fn deleter(
    scope: &mut v8::PinScope,
    name: v8::Local<v8::Name>,
    args: v8::PropertyCallbackArguments,
    mut rv: v8::ReturnValue<v8::Boolean>,
) -> v8::Intercepted {
    let Some((h, id, name)) = access(scope, &args, name) else {
        return v8::Intercepted::kNo;
    };
    let result = {
        let mut h = h.borrow_mut();
        h.document
            .dataset_get(id, &name)
            .map(|v| v.is_some())
            .and_then(|present| {
                if present {
                    h.document.dataset_delete(id, &name)?;
                }
                Ok(present)
            })
    };
    match result {
        Ok(true) => {
            rv.set_bool(true);
            v8::Intercepted::kYes
        }
        Ok(false) => v8::Intercepted::kNo,
        Err(e) => {
            error(scope, &h, e);
            v8::Intercepted::kYes
        }
    }
}
fn enumerator(
    scope: &mut v8::PinScope,
    args: v8::PropertyCallbackArguments,
    mut rv: v8::ReturnValue<v8::Array>,
) {
    let name = v8::String::empty(scope);
    let Some((h, id, _)) = access(scope, &args, name.into()) else {
        return;
    };
    let result = {
        let mut h = h.borrow_mut();
        h.document.dataset_names(id).and_then(|names| {
            h.dataset.output(names.iter().map(String::len).sum())?;
            Ok(names)
        })
    };
    match result {
        Ok(names) => {
            let mut values = Vec::with_capacity(names.len());
            for name in names {
                let Some(v) = v8::String::new(scope, &name) else {
                    return;
                };
                values.push(v.into());
            }
            rv.set(v8::Array::new_with_elements(scope, &values));
        }
        Err(e) => error(scope, &h, e),
    }
}
fn definer(
    scope: &mut v8::PinScope,
    name: v8::Local<v8::Name>,
    desc: &v8::PropertyDescriptor,
    args: v8::PropertyCallbackArguments,
    mut rv: v8::ReturnValue<v8::Boolean>,
) -> v8::Intercepted {
    if name.is_symbol() {
        return v8::Intercepted::kNo;
    }
    if desc.has_get() || desc.has_set() || (!desc.has_value() && !desc.has_writable()) {
        rv.set_bool(false);
        return v8::Intercepted::kYes;
    }
    let value = if desc.has_value() {
        v8::Local::new(scope, desc.value())
    } else {
        v8::undefined(scope).into()
    };
    match write(scope, &args, name, value) {
        Some(ok) => {
            rv.set_bool(ok);
            v8::Intercepted::kYes
        }
        None => v8::Intercepted::kNo,
    }
}
// V8 routes canonical index strings through indexed property operations even
// though DOMStringMap has named (not indexed) Web IDL properties. Keep all
// five operations on the same native name/attribute path. Enumeration stays
// named-only, preserving attribute order rather than sorting integer keys.
fn indexed_name<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    index: u32,
) -> Option<v8::Local<'s, v8::Name>> {
    let value = v8::String::new(scope, &index.to_string());
    if value.is_none() {
        scope.terminate_execution();
    }
    value.map(Into::into)
}
fn indexed_getter(
    scope: &mut v8::PinScope,
    index: u32,
    args: v8::PropertyCallbackArguments,
    rv: v8::ReturnValue,
) -> v8::Intercepted {
    let Some(name) = indexed_name(scope, index) else {
        return v8::Intercepted::kYes;
    };
    getter(scope, name, args, rv)
}
fn indexed_setter(
    scope: &mut v8::PinScope,
    index: u32,
    value: v8::Local<v8::Value>,
    args: v8::PropertyCallbackArguments,
    rv: v8::ReturnValue<v8::Boolean>,
) -> v8::Intercepted {
    let Some(name) = indexed_name(scope, index) else {
        return v8::Intercepted::kYes;
    };
    setter(scope, name, value, args, rv)
}
fn indexed_query(
    scope: &mut v8::PinScope,
    index: u32,
    args: v8::PropertyCallbackArguments,
    rv: v8::ReturnValue<v8::Integer>,
) -> v8::Intercepted {
    let Some(name) = indexed_name(scope, index) else {
        return v8::Intercepted::kYes;
    };
    query(scope, name, args, rv)
}
fn indexed_deleter(
    scope: &mut v8::PinScope,
    index: u32,
    args: v8::PropertyCallbackArguments,
    rv: v8::ReturnValue<v8::Boolean>,
) -> v8::Intercepted {
    let Some(name) = indexed_name(scope, index) else {
        return v8::Intercepted::kYes;
    };
    deleter(scope, name, args, rv)
}
fn indexed_definer(
    scope: &mut v8::PinScope,
    index: u32,
    desc: &v8::PropertyDescriptor,
    args: v8::PropertyCallbackArguments,
    rv: v8::ReturnValue<v8::Boolean>,
) -> v8::Intercepted {
    let Some(name) = indexed_name(scope, index) else {
        return v8::Intercepted::kYes;
    };
    definer(scope, name, desc, args, rv)
}

pub(crate) fn create<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    host: &HostSlot,
    id: NodeId,
    prototype: v8::Local<'s, v8::Value>,
    exception: v8::Local<'s, v8::Value>,
    rv: &mut v8::ReturnValue,
) {
    let (Ok(prototype), Ok(exception)) = (
        v8::Local::<v8::Object>::try_from(prototype),
        v8::Local::<v8::Function>::try_from(exception),
    ) else {
        fail(scope, "Invalid dataset prototype/exception constructor");
        return;
    };
    let check = {
        let mut h = host.borrow_mut();
        h.document.dataset_element(id).and_then(|_| {
            h.dataset.objects += 1;
            if h.dataset.objects > MAX_DATASET_OBJECTS {
                Err("dataset object limit exceeded".into())
            } else {
                Ok(())
            }
        })
    };
    if let Err(e) = check {
        error(scope, host, e);
        return;
    }
    let cached = {
        host.borrow()
            .dataset
            .template
            .as_ref()
            .map(|t| v8::Local::new(scope, t))
    };
    let template = match cached {
        Some(t) => t,
        None => {
            let t = v8::ObjectTemplate::new(scope);
            t.set_internal_field_count(1);
            t.set_named_property_handler(
                v8::NamedPropertyHandlerConfiguration::new()
                    .getter(getter)
                    .setter(setter)
                    .query(query)
                    .deleter(deleter)
                    .enumerator(enumerator)
                    .definer(definer)
                    .flags(v8::PropertyHandlerFlags::ONLY_INTERCEPT_STRINGS),
            );
            t.set_indexed_property_handler(
                v8::IndexedPropertyHandlerConfiguration::new()
                    .getter(indexed_getter)
                    .setter(indexed_setter)
                    .query(indexed_query)
                    .deleter(indexed_deleter)
                    .definer(indexed_definer),
            );
            let mut h = host.borrow_mut();
            h.dataset.template = Some(v8::Global::new(scope, t));
            h.dataset.exception = Some(v8::Global::new(scope, exception));
            t
        }
    };
    let Some(object) = template.new_instance(scope) else {
        return;
    };
    let node = v8::Integer::new_from_unsigned(scope, id as u32);
    if !object.set_internal_field(0, node.into())
        || object.set_prototype(scope, prototype.into()) != Some(true)
    {
        fail(scope, "Dataset object initialization failed");
        return;
    }
    rv.set(object.into());
}
