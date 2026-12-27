//! The only runtime unsafe boundary: reconstruct a scope supplied by V8 callbacks.
//! No raw pointers, IO, page authority or graph mutation lives in this bridge.

#[allow(unsafe_code)]
pub(super) fn resolve<'s>(
    context: v8::Local<'s, v8::Context>,
    specifier: v8::Local<'s, v8::String>,
    attributes: v8::Local<'s, v8::FixedArray>,
    referrer: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Module>> {
    // SAFETY: invoked only by V8 during instantiate_module on the owning isolate
    // thread. These live callback handles/context stay within this callback; no
    // Rust borrow survives execution of V8 code. This is rusty_v8's documented
    // ResolveModuleCallback contract, pinned to 158.1.0.
    v8::callback_scope!(unsafe scope, context);
    super::modules::resolve_callback(scope, specifier, attributes, referrer)
}

#[allow(unsafe_code)]
pub(super) extern "C" fn import_meta(
    context: v8::Local<v8::Context>,
    module: v8::Local<v8::Module>,
    meta: v8::Local<v8::Object>,
) {
    // SAFETY: V8 invokes HostInitializeImportMetaObjectCallback with live handles
    // in its current context on the owning thread. Scope/locals never escape.
    v8::callback_scope!(unsafe scope, context);
    super::modules::initialize_meta(scope, module, meta);
}

#[allow(unsafe_code)]
pub(super) fn json_evaluate<'s>(
    context: v8::Local<'s, v8::Context>,
    module: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Value>> {
    // SAFETY: V8 invokes SyntheticModuleEvaluationSteps in the current owning
    // context/thread with live module handles. Locals stay in this callback;
    // no Rust borrow survives export installation or promise resolution.
    v8::callback_scope!(unsafe scope, context);
    super::modules::evaluate_json(scope, module)
}
