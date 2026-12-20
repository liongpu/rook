//! Per-realm ES module map and async graph loader. Only the broker performs IO.
use crate::dom::HostSlot;
use rook_protocol::{CorsMode, ModuleKind, ResourceReply};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

const MAX_ENTRIES: usize = 64;
const MAX_ROOTS: usize = 128;
pub(super) type ModuleSlot = Rc<RefCell<Modules>>;
pub(super) struct Prepared {
    pub url: String,
    pub source: Option<String>,
    pub cors: CorsMode,
    pub integrity: Option<String>,
    pub deferred: bool,
    pub ordered: bool,
}
struct Entry {
    url: String,
    cors: CorsMode,
    kind: ModuleKind,
    json: Option<v8::Global<v8::Value>>,
    module: Option<v8::Global<v8::Module>>,
    deps: Vec<(crate::import_maps::Key, ModuleKind, usize)>,
    failure: Option<v8::Global<v8::Value>>,
    fetch_failure: bool,
    evaluation: Option<v8::Global<v8::Promise>>,
    report_errors: bool,
    reported: bool,
}
struct Root {
    entry: usize,
    node: Option<usize>,
    external: bool,
    deferred: bool,
    ordered: bool,
    resolver: Option<v8::Global<v8::PromiseResolver>>,
    awaiting_evaluation: bool,
}
#[derive(Default)]
pub(super) struct Modules {
    enabled: bool,
    ready: bool,
    maps: crate::import_maps::ImportMaps,
    entries: Vec<Entry>,
    urls: BTreeMap<(String, ModuleKind), usize>,
    pending: BTreeMap<u64, usize>,
    roots: Vec<Option<Root>>,
}
impl Modules {
    pub fn ready(&self) -> bool {
        self.ready
    }
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }
}

pub(super) fn register_import_map(
    scope: &mut v8::PinScope,
    source: &str,
    base: &str,
) -> Result<(), String> {
    let state = slot(scope)?;
    state.borrow_mut().maps.charge(source.len())?;
    v8::tc_scope!(let scope, scope);
    let code = v8::String::new(scope, source).ok_or("cannot allocate import map source")?;
    let Some(value) = v8::json::parse(scope, code) else {
        if scope.is_execution_terminating() {
            return Err("import map parsing deadline exceeded".into());
        }
        host(scope)?
            .borrow_mut()
            .warn("Import map JSON parse failed".into());
        return Ok(());
    };
    let parsed = crate::import_maps::snapshot(scope, value, 0, &mut 0);
    let result = parsed.and_then(|input| state.borrow_mut().maps.register(input, base));
    if let Err(error) = result {
        host(scope)?
            .borrow_mut()
            .warn(format!("Import map rejected: {error}"));
    }
    Ok(())
}

fn slot(scope: &v8::PinScope) -> Result<ModuleSlot, String> {
    scope
        .get_slot::<ModuleSlot>()
        .cloned()
        .ok_or("missing module map".into())
}
fn host(scope: &v8::PinScope) -> Result<HostSlot, String> {
    scope
        .get_slot::<HostSlot>()
        .cloned()
        .ok_or("missing module host".into())
}
fn type_error<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    message: &str,
) -> Option<v8::Local<'s, v8::Value>> {
    let text = v8::String::new(scope, message)?;
    Some(v8::Exception::type_error(scope, text))
}

enum ImportAttributeError {
    UnsupportedKey,
    UnsupportedType,
}

impl ImportAttributeError {
    fn message(&self) -> &'static str {
        match self {
            Self::UnsupportedKey => "unsupported module import attribute key",
            Self::UnsupportedType => "unsupported module import type",
        }
    }

    fn static_exception<'s>(
        self,
        scope: &mut v8::PinScope<'s, '_>,
    ) -> Option<v8::Local<'s, v8::Value>> {
        let message = v8::String::new(scope, self.message())?;
        Some(match self {
            Self::UnsupportedKey => v8::Exception::syntax_error(scope, message),
            Self::UnsupportedType => v8::Exception::type_error(scope, message),
        })
    }
}
fn record_failure(
    scope: &mut v8::PinScope,
    id: usize,
    error: v8::Local<v8::Value>,
    fetch: bool,
) -> Result<(), String> {
    let state = slot(scope)?;
    let mut state = state.borrow_mut();
    state.entries[id].failure = Some(v8::Global::new(scope, error));
    state.entries[id].fetch_failure = fetch;
    Ok(())
}
fn fail(scope: &mut v8::PinScope, id: usize, message: &str, fetch: bool) -> Result<(), String> {
    let error = type_error(scope, message).ok_or("cannot allocate module error")?;
    record_failure(scope, id, error, fetch)
}
/// Validate a resolved URL for module transport after native import-map resolution.
fn resolve(specifier: &str, base: &str) -> Result<String, String> {
    if specifier.len() > 4096 {
        return Err("module specifier size limit exceeded".into());
    }
    let url = match url::Url::parse(specifier) {
        Ok(url) => url,
        Err(_)
            if specifier.starts_with('/')
                || specifier.starts_with("./")
                || specifier.starts_with("../") =>
        {
            url::Url::parse(base)
                .and_then(|base| base.join(specifier))
                .map_err(|_| "invalid module URL")?
        }
        _ => return Err("bare module specifier requires an import map".into()),
    };
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().len() > 4096
    {
        return Err("unsupported module URL".into());
    }
    Ok(url.into())
}
fn insert(
    scope: &mut v8::PinScope,
    url: String,
    cors: CorsMode,
    kind: ModuleKind,
) -> Result<usize, String> {
    let state = slot(scope)?;
    let mut state = state.borrow_mut();
    if state.entries.len() >= MAX_ENTRIES {
        return Err("module map entry budget exceeded".into());
    }
    let id = state.entries.len();
    state.entries.push(Entry {
        url,
        cors,
        kind,
        json: None,
        module: None,
        deps: Vec::new(),
        failure: None,
        fetch_failure: false,
        evaluation: None,
        report_errors: false,
        reported: false,
    });
    Ok(id)
}
fn ensure_url(
    scope: &mut v8::PinScope,
    url: String,
    cors: CorsMode,
    integrity: Option<String>,
    kind: ModuleKind,
) -> Result<usize, String> {
    let state = slot(scope)?;
    if let Some(id) = state.borrow().urls.get(&(url.clone(), kind)).copied() {
        return Ok(id);
    }
    let id = insert(scope, url.clone(), cors, kind)?;
    state.borrow_mut().urls.insert((url.clone(), kind), id);
    if url.len() > 4096 || integrity.as_ref().is_some_and(|v| v.len() > 64 * 1024) {
        fail(scope, id, "module URL/integrity size limit exceeded", true)?;
        return Ok(id);
    }
    let integrity = integrity
        .filter(|v| !v.is_empty())
        .or_else(|| state.borrow().maps.integrity(&url));
    let request = match host(scope)?
        .borrow_mut()
        .module_request(url, cors, integrity, kind)
    {
        Ok(request) => request,
        Err(error) => {
            fail(scope, id, &error, true)?;
            return Err(error);
        }
    };
    state.borrow_mut().pending.insert(request.token, id);
    Ok(id)
}
fn compile(scope: &mut v8::PinScope, id: usize, source: &str) -> Result<(), String> {
    if !host(scope)?.borrow().scripts_allowed {
        return fail(scope, id, "module blocked by page policy", true);
    }
    let state = slot(scope)?;
    let (url, cors, kind) = {
        let s = state.borrow();
        (
            s.entries[id].url.clone(),
            s.entries[id].cors,
            s.entries[id].kind,
        )
    };
    v8::tc_scope!(let scope, scope);
    let code = v8::String::new(scope, source).ok_or("cannot allocate module source")?;
    if kind == ModuleKind::Json {
        let Some(value) = v8::json::parse(scope, code) else {
            if scope.is_execution_terminating() {
                return Err("JSON module parsing deadline exceeded".into());
            }
            let error = scope
                .exception()
                .ok_or("JSON parse failed without exception")?;
            record_failure(scope, id, error, false)?;
            return Ok(());
        };
        let name = v8::String::new(scope, &url).ok_or("cannot allocate JSON module URL")?;
        let export =
            v8::String::new(scope, "default").ok_or("cannot allocate JSON module export")?;
        let module = v8::Module::create_synthetic_module(
            scope,
            name,
            &[export],
            crate::module_callbacks::json_evaluate,
        );
        let mut state = state.borrow_mut();
        state.entries[id].json = Some(v8::Global::new(scope, value));
        state.entries[id].module = Some(v8::Global::new(scope, module));
        return Ok(());
    }
    let name = v8::String::new(scope, &url).ok_or("cannot allocate module URL")?;
    let origin = v8::ScriptOrigin::new(
        scope,
        name.into(),
        0,
        0,
        false,
        -1,
        None,
        false,
        false,
        true,
        None,
    );
    let mut source = v8::script_compiler::Source::new(code, Some(&origin));
    let Some(module) = v8::script_compiler::compile_module(scope, &mut source) else {
        if scope.is_execution_terminating() {
            return Err("module compilation deadline exceeded".into());
        }
        let error = scope
            .exception()
            .ok_or("module compilation failed without exception")?;
        record_failure(scope, id, error, false)?;
        return Ok(());
    };
    state.borrow_mut().entries[id].module = Some(v8::Global::new(scope, module));
    let requests = module.get_module_requests();
    if requests.length() > MAX_ENTRIES {
        return Err("module dependency count limit exceeded".into());
    }
    let mut dependencies = Vec::with_capacity(requests.length());
    for index in 0..requests.length() {
        let request = requests
            .get(scope, index)
            .and_then(|v| v8::Local::<v8::ModuleRequest>::try_from(v).ok())
            .ok_or("invalid V8 module request")?;
        if request.get_phase() != v8::ModuleImportPhase::kEvaluation {
            fail(
                scope,
                id,
                "module source/defer phases are not implemented",
                false,
            )?;
            break;
        }
        let kind = match import_kind(scope, request.get_import_attributes(), 3) {
            Ok(kind) => kind,
            Err(error) => {
                let error = error
                    .static_exception(scope)
                    .ok_or("cannot allocate module import attribute error")?;
                record_failure(scope, id, error, false)?;
                break;
            }
        };
        dependencies.push((request.get_specifier(), kind));
    }
    if state.borrow().entries[id].failure.is_some() {
        return Ok(());
    }
    for (specifier, kind) in dependencies {
        if specifier.length() > 4096 {
            fail(scope, id, "module specifier size limit exceeded", false)?;
            break;
        }
        let specifier = crate::import_maps::units(scope, specifier)?;
        let resolution = state
            .borrow_mut()
            .maps
            .resolve(&specifier, &url)
            .and_then(|url| resolve(&url, &url));
        let url = match resolution {
            Ok(url) => url,
            Err(error) => {
                fail(scope, id, &error, false)?;
                break;
            }
        };
        let dep = ensure_url(scope, url, cors, None, kind)?;
        state.borrow_mut().entries[id]
            .deps
            .push((specifier, kind, dep));
    }
    Ok(())
}
pub(super) fn start(
    scope: &mut v8::PinScope,
    node: usize,
    prepared: Prepared,
) -> Result<usize, String> {
    let state = slot(scope)?;
    if state.borrow().roots.len() >= MAX_ROOTS {
        return Err("module root budget exceeded".into());
    }
    let external = prepared.source.is_none();
    let entry = if let Some(source) = prepared.source {
        host(scope)?
            .borrow_mut()
            .charge_script(source.len(), true)?;
        let id = insert(scope, prepared.url, prepared.cors, ModuleKind::JavaScript)?;
        compile(scope, id, &source)?;
        id
    } else {
        ensure_url(
            scope,
            prepared.url,
            prepared.cors,
            prepared.integrity,
            ModuleKind::JavaScript,
        )?
    };
    let mut state = state.borrow_mut();
    let root = state.roots.len();
    state.ready = true;
    state.roots.push(Some(Root {
        entry,
        node: Some(node),
        external,
        deferred: prepared.deferred,
        ordered: prepared.ordered,
        resolver: None,
        awaiting_evaluation: false,
    }));
    let host = host(scope)?;
    let mut host = host.borrow_mut();
    host.module_pending += 1;
    if prepared.ordered {
        host.enqueue_module_order(root);
    }
    Ok(root)
}
pub(super) fn receives(scope: &v8::PinScope, token: u64) -> bool {
    slot(scope).is_ok_and(|state| state.borrow().pending.contains_key(&token))
}
pub(super) fn receive(scope: &mut v8::PinScope, reply: &ResourceReply) -> Result<(), String> {
    let state = slot(scope)?;
    state.borrow_mut().ready = true;
    let id = state
        .borrow_mut()
        .pending
        .remove(&reply.token)
        .ok_or("unknown module reply token")?;
    if reply.source.is_some() == reply.error.is_some()
        || reply.encoding.is_some()
        || reply.image.is_some()
    {
        return Err("module reply payload/state mismatch".into());
    }
    if let Some(source) = &reply.source {
        host(scope)?
            .borrow_mut()
            .charge_script(source.len(), false)?;
        let url = reply.url.as_ref().ok_or("module reply missing final URL")?;
        if resolve(url, url).as_deref() != Ok(url.as_str()) {
            return Err("invalid module response URL".into());
        }
        state.borrow_mut().entries[id].url = url.clone();
        compile(scope, id, source)
    } else {
        fail(scope, id, "Failed to fetch module", true)
    }
}
fn graph(state: &Modules, entry: usize) -> Result<bool, usize> {
    let mut stack = vec![entry];
    let mut seen = BTreeSet::new();
    let mut ready = true;
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        let entry = &state.entries[id];
        if entry.failure.is_some() {
            return Err(id);
        }
        if entry.module.is_none() {
            ready = false;
        }
        stack.extend(entry.deps.iter().map(|(_, _, id)| *id));
    }
    Ok(ready)
}
fn entry_error<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    id: usize,
) -> Result<v8::Local<'s, v8::Value>, String> {
    let state = slot(scope)?;
    let state = state.borrow();
    state.entries[id]
        .failure
        .as_ref()
        .map(|e| v8::Local::new(scope, e))
        .ok_or("missing module error".into())
}
fn evaluate<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    id: usize,
) -> Result<Option<v8::Local<'s, v8::Promise>>, String> {
    let state = slot(scope)?;
    if let Some(promise) = state.borrow().entries[id].evaluation.as_ref() {
        return Ok(Some(v8::Local::new(scope, promise)));
    }
    let module = {
        let s = state.borrow();
        v8::Local::new(
            scope,
            s.entries[id]
                .module
                .as_ref()
                .ok_or("missing compiled module")?,
        )
    };
    v8::tc_scope!(let scope,scope);
    if module.get_status() == v8::ModuleStatus::Uninstantiated
        && module.instantiate_module(scope, crate::module_callbacks::resolve) != Some(true)
    {
        if scope.is_execution_terminating() {
            return Err("module linking deadline exceeded".into());
        }
        let error = scope
            .exception()
            .ok_or("module linking failed without exception")?;
        record_failure(scope, id, error, false)?;
        return Ok(None);
    }
    if module.get_status() == v8::ModuleStatus::Errored {
        record_failure(scope, id, module.get_exception(), false)?;
        return Ok(None);
    }
    let Some(result) = module.evaluate(scope) else {
        if scope.is_execution_terminating() {
            return Err("module evaluation deadline exceeded".into());
        }
        let error = scope
            .exception()
            .ok_or("module evaluation failed without exception")?;
        record_failure(scope, id, error, false)?;
        return Ok(None);
    };
    let promise = v8::Local::<v8::Promise>::try_from(result)
        .map_err(|_| "module did not return evaluation promise")?;
    promise.mark_as_handled();
    state.borrow_mut().entries[id].evaluation = Some(v8::Global::new(scope, promise));
    Ok(Some(promise))
}
/// Begin ready scripts and settle dynamic imports. TLA does not delay DOMContentLoaded/load.
pub(super) fn pump(
    scope: &mut v8::PinScope,
    deferred: Option<usize>,
) -> Result<Vec<(usize, &'static str)>, String> {
    let state = slot(scope)?;
    state.borrow_mut().ready = false;
    let mut events = Vec::new();
    let mut index = 0;
    while index < state.borrow().roots.len() {
        let allowed = host(scope)?.borrow().scripts_allowed;
        let eligible = {
            let s = state.borrow();
            s.roots[index].as_ref().is_some_and(|r| {
                (!r.awaiting_evaluation && (!(r.deferred || r.ordered) || deferred == Some(index)))
                    || !allowed
            })
        };
        if !eligible {
            index += 1;
            continue;
        }
        let entry = state.borrow().roots[index].as_ref().unwrap().entry;
        if !allowed && state.borrow().entries[entry].failure.is_none() {
            fail(scope, entry, "module blocked by page policy", true)?;
        }
        let status = graph(&state.borrow(), entry);
        if status == Ok(false) {
            index += 1;
            continue;
        }
        let mut root = state.borrow_mut().roots[index].take().unwrap();
        let moved = if let Some(node) = root.node {
            host(scope)?.borrow().document.node_document(node)? != 0
        } else {
            false
        };
        if moved {
            host(scope)?.borrow_mut().module_pending -= 1;
            index += 1;
            continue;
        }
        let failed = status.err();
        super::mutation_observer::before_checkpoint(scope);
        let promise = if failed.is_some() {
            None
        } else {
            evaluate(scope, entry)?
        };
        if root.resolver.is_none() {
            super::mutation_observer::checkpoint(scope);
        }
        if scope.is_execution_terminating() {
            return Err("module execution deadline exceeded".into());
        }
        let error = if let Some(id) = failed {
            Some(entry_error(scope, id)?)
        } else if state.borrow().entries[entry].failure.is_some() {
            Some(entry_error(scope, entry)?)
        } else {
            None
        };
        if let Some(resolver) = root.resolver.as_ref() {
            let resolver = v8::Local::new(scope, resolver);
            if let Some(error) = error {
                resolver
                    .reject(scope, error)
                    .ok_or("cannot reject dynamic import")?;
            } else if let Some(promise) = promise {
                // Reactions run in V8's promise settlement order, including
                // when a dependency and its importer settle at one checkpoint.
                let data = v8::Integer::new_from_unsigned(scope, index as u32);
                let fulfilled = v8::Function::builder(import_fulfilled)
                    .data(data.into())
                    .build(scope)
                    .ok_or("cannot allocate dynamic import fulfillment handler")?;
                let rejected = v8::Function::builder(import_rejected)
                    .data(data.into())
                    .build(scope)
                    .ok_or("cannot allocate dynamic import rejection handler")?;
                promise
                    .then2(scope, fulfilled, rejected)
                    .ok_or("cannot attach dynamic import settlement handlers")?
                    .mark_as_handled();
                root.awaiting_evaluation = true;
                state.borrow_mut().roots[index] = Some(root);
            }
        } else {
            state.borrow_mut().entries[entry].report_errors = true;
            host(scope)?.borrow_mut().module_pending -= 1;
            if root.external {
                let fetch = failed.is_some_and(|id| state.borrow().entries[id].fetch_failure);
                events.push((
                    root.node.unwrap(),
                    if fetch { "script_error" } else { "script_load" },
                ));
            }
            if let Some(error) = error {
                warning(scope, error)?;
                state.borrow_mut().entries[entry].reported = true;
            }
        }
        super::mutation_observer::checkpoint(scope);
        if scope.is_execution_terminating() {
            return Err("module execution deadline exceeded".into());
        }
        index += 1;
    }
    let len = state.borrow().entries.len();
    for id in 0..len {
        let promise = {
            let s = state.borrow();
            let e = &s.entries[id];
            if e.report_errors && !e.reported {
                e.evaluation.as_ref().map(|p| v8::Local::new(scope, p))
            } else {
                None
            }
        };
        if let Some(promise) = promise
            && promise.state() == v8::PromiseState::Rejected
        {
            warning(scope, promise.result(scope))?;
            state.borrow_mut().entries[id].reported = true;
        }
    }
    Ok(events)
}

fn settle_import(
    scope: &mut v8::PinScope,
    args: v8::FunctionCallbackArguments,
    rejected: bool,
) -> Option<()> {
    let index = v8::Local::<v8::Uint32>::try_from(args.data()).ok()?.value() as usize;
    let state = slot(scope).ok()?;
    let root = state.borrow_mut().roots.get_mut(index)?.take()?;
    let resolver = v8::Local::new(scope, root.resolver.as_ref()?);
    if !host(scope).ok()?.borrow().scripts_allowed {
        let error = type_error(scope, "module blocked by page policy")?;
        return resolver.reject(scope, error).map(|_| ());
    }
    if rejected {
        return resolver.reject(scope, args.get(0)).map(|_| ());
    }
    let module = {
        let state = state.borrow();
        v8::Local::new(scope, state.entries[root.entry].module.as_ref()?)
    };
    resolver
        .resolve(scope, module.get_module_namespace())
        .map(|_| ())
}

fn import_fulfilled(
    scope: &mut v8::PinScope,
    args: v8::FunctionCallbackArguments,
    _: v8::ReturnValue,
) {
    settle_import(scope, args, false);
}

fn import_rejected(
    scope: &mut v8::PinScope,
    args: v8::FunctionCallbackArguments,
    _: v8::ReturnValue,
) {
    settle_import(scope, args, true);
}

fn warning(scope: &mut v8::PinScope, error: v8::Local<v8::Value>) -> Result<(), String> {
    // toString can reenter page JS. Never retain a module/host borrow here.
    v8::tc_scope!(let scope, scope);
    let detail = error
        .to_string(scope)
        .filter(|v| v.length() <= 2048)
        .map(|v| v.to_rust_string_lossy(scope))
        .unwrap_or_else(|| "exception (detail omitted)".into());
    host(scope)?
        .borrow_mut()
        .warn(format!("Uncaught module error: {detail}"));
    Ok(())
}
pub(super) fn root_done(scope: &v8::PinScope, root: usize) -> bool {
    slot(scope).is_ok_and(|s| s.borrow().roots.get(root).is_some_and(Option::is_none))
}
pub(super) fn resolve_callback<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    specifier: v8::Local<v8::String>,
    attributes: v8::Local<v8::FixedArray>,
    referrer: v8::Local<v8::Module>,
) -> Option<v8::Local<'s, v8::Module>> {
    let state = slot(scope).ok()?;
    let kind = match import_kind(scope, attributes, 3) {
        Ok(kind) => kind,
        Err(error) => {
            let error = error.static_exception(scope)?;
            scope.throw_exception(error);
            return None;
        }
    };
    let specifier = crate::import_maps::units(scope, specifier).ok()?;
    let result = {
        let state = state.borrow();
        state
            .entries
            .iter()
            .find(|e| {
                e.module
                    .as_ref()
                    .is_some_and(|m| v8::Local::new(scope, m) == referrer)
            })
            .and_then(|e| {
                e.deps
                    .iter()
                    .find(|(s, k, _)| s == &specifier && *k == kind)
            })
            .and_then(|(_, _, id)| state.entries[*id].module.as_ref())
            .map(|m| v8::Local::new(scope, m))
    };
    if result.is_none() {
        let error = type_error(scope, "Unregistered module dependency")?;
        scope.throw_exception(error);
    }
    result
}
fn import_kind(
    scope: &mut v8::PinScope,
    attributes: v8::Local<v8::FixedArray>,
    stride: usize,
) -> Result<ModuleKind, ImportAttributeError> {
    if attributes.length() == 0 {
        return Ok(ModuleKind::JavaScript);
    }
    if attributes.length() != stride {
        return Err(ImportAttributeError::UnsupportedKey);
    }
    let key = attributes
        .get(scope, 0)
        .and_then(|v| v8::Local::<v8::String>::try_from(v).ok())
        .ok_or(ImportAttributeError::UnsupportedKey)?;
    let value = attributes
        .get(scope, 1)
        .and_then(|v| v8::Local::<v8::String>::try_from(v).ok())
        .ok_or(ImportAttributeError::UnsupportedType)?;
    if key.to_rust_string_lossy(scope) != "type" {
        return Err(ImportAttributeError::UnsupportedKey);
    }
    if value.to_rust_string_lossy(scope) != "json" {
        return Err(ImportAttributeError::UnsupportedType);
    }
    Ok(ModuleKind::Json)
}
pub(super) fn evaluate_json<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    module: v8::Local<v8::Module>,
) -> Option<v8::Local<'s, v8::Value>> {
    let state = slot(scope).ok()?;
    let value = {
        let s = state.borrow();
        s.entries
            .iter()
            .find(|e| {
                e.module
                    .as_ref()
                    .is_some_and(|m| v8::Local::new(scope, m) == module)
            })
            .and_then(|e| e.json.as_ref())
            .map(|v| v8::Local::new(scope, v))
    };
    let Some(value) = value else {
        let error = type_error(scope, "unregistered JSON module")?;
        scope.throw_exception(error);
        return None;
    };
    let name = v8::String::new(scope, "default")?;
    module.set_synthetic_module_export(scope, name, value)?;
    let resolver = v8::PromiseResolver::new(scope)?;
    let undefined = v8::undefined(scope);
    resolver.resolve(scope, undefined.into())?;
    Some(resolver.get_promise(scope).into())
}

pub(super) fn initialize_meta(
    scope: &mut v8::PinScope,
    module: v8::Local<v8::Module>,
    meta: v8::Local<v8::Object>,
) {
    let Ok(state) = slot(scope) else {
        return;
    };
    let url = {
        let s = state.borrow();
        s.entries
            .iter()
            .find(|e| {
                e.module
                    .as_ref()
                    .is_some_and(|m| v8::Local::new(scope, m) == module)
            })
            .map(|e| e.url.clone())
    };
    let Some(url) = url else {
        return;
    };
    let Some(value) = v8::String::new(scope, &url) else {
        return;
    };
    let Some(key) = v8::String::new(scope, "url") else {
        return;
    };
    meta.create_data_property(scope, key.into(), value.into());
    let Some(function) = v8::Function::builder(meta_resolve)
        .data(value.into())
        .build(scope)
    else {
        return;
    };
    let Some(key) = v8::String::new(scope, "resolve") else {
        return;
    };
    meta.create_data_property(scope, key.into(), function.into());
}
fn meta_resolve(
    scope: &mut v8::PinScope,
    args: v8::FunctionCallbackArguments,
    mut rv: v8::ReturnValue,
) {
    let Some(specifier) = args.get(0).to_string(scope) else {
        return;
    };
    let result = if specifier.length() > 4096 {
        Err("module specifier size limit exceeded".into())
    } else {
        let base = args.data().to_rust_string_lossy(scope);
        crate::import_maps::units(scope, specifier)
            .and_then(|key| slot(scope)?.borrow_mut().maps.resolve(&key, &base))
    };
    match result {
        Ok(url) => {
            if let Some(url) = v8::String::new(scope, &url) {
                rv.set(url.into());
            }
        }
        Err(error) => {
            if let Some(error) = type_error(scope, &error) {
                scope.throw_exception(error);
            }
        }
    }
}
pub(super) fn dynamic_import<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    _: v8::Local<v8::Data>,
    resource: v8::Local<v8::Value>,
    specifier: v8::Local<v8::String>,
    attributes: v8::Local<v8::FixedArray>,
) -> Option<v8::Local<'s, v8::Promise>> {
    let resolver = v8::PromiseResolver::new(scope)?;
    let promise = resolver.get_promise(scope);
    let result = (|| -> Result<(), String> {
        let host = host(scope)?;
        if !host.borrow().scripts_allowed || !slot(scope)?.borrow().enabled {
            return Err("module import blocked by page policy/profile".into());
        }
        let state = slot(scope)?;
        if state.borrow().roots.len() >= MAX_ROOTS {
            return Err("module root budget exceeded".into());
        }
        let kind = import_kind(scope, attributes, 2).map_err(|error| error.message())?;
        if specifier.length() > 4096 {
            return Err("module specifier size limit exceeded".into());
        }
        let (base, cors) = if resource.is_string() {
            let name = resource.to_rust_string_lossy(scope);
            let cors = state
                .borrow()
                .entries
                .iter()
                .find(|e| e.url == name)
                .map_or(CorsMode::Anonymous, |e| e.cors);
            (name, cors)
        } else {
            (host.borrow().base_url()?.into(), CorsMode::Anonymous)
        };
        let key = crate::import_maps::units(scope, specifier)?;
        let url = state.borrow_mut().maps.resolve(&key, &base)?;
        let url = resolve(&url, &url)?;
        let entry = ensure_url(scope, url, cors, None, kind)?;
        state.borrow_mut().ready = true;
        state.borrow_mut().roots.push(Some(Root {
            entry,
            node: None,
            external: false,
            deferred: false,
            ordered: false,
            resolver: Some(v8::Global::new(scope, resolver)),
            awaiting_evaluation: false,
        }));
        Ok(())
    })();
    if let Err(error) = result {
        let error = type_error(scope, &error)?;
        resolver.reject(scope, error)?;
    }
    Some(promise)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn module_resolution_keeps_url_identity_but_rejects_unmapped_or_privileged_specifiers() {
        assert_eq!(
            resolve("../dep.js?x#y", "https://example.com/app/main.js").unwrap(),
            "https://example.com/dep.js?x#y"
        );
        assert_eq!(
            resolve("//other.example/x", "https://example.com/a").unwrap(),
            "https://other.example/x"
        );
        for bad in [
            "react",
            "#hash",
            "?query",
            "node:fs",
            "file:///etc/passwd",
            "data:text/javascript,x",
            "https://u:p@example.com/x",
        ] {
            assert!(resolve(bad, "https://example.com/app.js").is_err(), "{bad}");
        }
    }
}
