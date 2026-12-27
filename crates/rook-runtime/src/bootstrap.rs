//! Build-only original JS image and code caches. The image holds only builtins,
//! empty wrapper brands and static CSS names; Rust host callbacks/state are fresh.
include!(concat!(env!("OUT_DIR"), "/bootstrap_tag.rs"));
pub(super) const SNAPSHOT: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/browser.snapshot.bin"));

pub(super) fn startup_data(enabled: bool, tag: u32) -> Option<v8::StartupData> {
    use std::sync::OnceLock;
    static VALID: OnceLock<bool> = OnceLock::new();
    if !enabled
        || tag != BUILD_TAG
        || tag != v8::script_compiler::cached_data_version_tag()
        || BUILD_V8_VERSION != v8::V8::get_version()
        || !(256..=4 * 1024 * 1024).contains(&SNAPSHOT.len())
    {
        return None;
    }
    let data = v8::StartupData::from(SNAPSHOT);
    VALID
        .get_or_init(|| data.is_valid() && data.can_be_rehashed())
        .then_some(data)
}
pub(super) fn current_startup_data() -> Result<Option<v8::StartupData>, String> {
    use std::sync::OnceLock;
    // A process cannot alternate different startup images in V8's shared
    // isolate group. Fix the image once, including bare/non-page engines.
    static MODE: OnceLock<(u32, bool)> = OnceLock::new();
    let tag = v8::script_compiler::cached_data_version_tag();
    let (selected, enabled) = MODE.get_or_init(|| (tag, startup_data(true, BUILD_TAG).is_some()));
    if *selected != tag {
        return Err("V8 flags changed after startup image selection".into());
    }
    Ok(enabled.then(|| v8::StartupData::from(SNAPSHOT)))
}

type Controllers = (v8::Global<v8::Function>, v8::Global<v8::Function>);
pub(super) fn hydrate(
    scope: &mut v8::PinnedRef<'_, v8::TryCatch<v8::HandleScope>>,
) -> Result<Controllers, String> {
    let binder = scope
        .get_context_data_from_snapshot_once::<v8::Function>(0)
        .map_err(|_| "missing snapshot binder")?;
    let flush = v8::Function::new(scope, super::scripts::flush).ok_or("snapshot flush callback")?;
    let microtask = v8::Function::new(scope, super::jobs::queue_microtask)
        .ok_or("snapshot microtask callback")?;
    let dom = v8::Function::new(scope, super::dom::callback).ok_or("snapshot DOM callback")?;
    let storage =
        v8::Function::new(scope, super::storage::callback).ok_or("snapshot storage callback")?;
    let cookie =
        v8::Function::new(scope, super::cookies::callback).ok_or("snapshot cookie callback")?;
    let fetch =
        v8::Function::new(scope, super::fetch::callback).ok_or("snapshot Fetch callback")?;
    let receiver = v8::undefined(scope).into();
    let result = binder
        .call(
            scope,
            receiver,
            &[
                flush.into(),
                microtask.into(),
                dom.into(),
                storage.into(),
                cookie.into(),
                fetch.into(),
            ],
        )
        .ok_or_else(|| super::exception(scope))?;
    let result =
        v8::Local::<v8::Array>::try_from(result).map_err(|_| "invalid snapshot controllers")?;
    let lifecycle = result
        .get_index(scope, 0)
        .ok_or("missing snapshot lifecycle")?;
    let fetch = result
        .get_index(scope, 1)
        .ok_or("missing snapshot Fetch controller")?;
    let lifecycle =
        v8::Local::<v8::Function>::try_from(lifecycle).map_err(|_| "invalid snapshot lifecycle")?;
    let fetch = v8::Local::<v8::Function>::try_from(fetch)
        .map_err(|_| "invalid snapshot Fetch controller")?;
    Ok((
        v8::Global::new(scope, lifecycle),
        v8::Global::new(scope, fetch),
    ))
}

#[derive(Clone, Copy)]
pub(super) enum Builtin {
    Dom,
    Navigator,
    Fetch,
}
impl Builtin {
    fn data(self) -> (&'static str, &'static [u8]) {
        match self {
            Self::Dom => (
                include_str!("dom.js"),
                include_bytes!(concat!(env!("OUT_DIR"), "/dom.cache.bin")),
            ),
            Self::Navigator => (
                include_str!("navigator.js"),
                include_bytes!(concat!(env!("OUT_DIR"), "/navigator.cache.bin")),
            ),
            Self::Fetch => (
                include_str!("fetch.js"),
                include_bytes!(concat!(env!("OUT_DIR"), "/fetch.cache.bin")),
            ),
        }
    }
}

pub(super) fn compile<'s>(
    scope: &mut v8::PinnedRef<'s, v8::TryCatch<v8::HandleScope>>,
    builtin: Builtin,
) -> Result<v8::Local<'s, v8::Script>, String> {
    compile_data(scope, builtin, BUILD_TAG).map(|(script, _)| script)
}

fn compile_data<'s>(
    scope: &mut v8::PinnedRef<'s, v8::TryCatch<v8::HandleScope>>,
    builtin: Builtin,
    tag: u32,
) -> Result<(v8::Local<'s, v8::Script>, bool), String> {
    let (text, bytes) = builtin.data();
    let code = v8::String::new(scope, text).ok_or("cannot create bootstrap string")?;
    if tag != v8::script_compiler::cached_data_version_tag()
        || bytes.is_empty()
        || startup_data(true, BUILD_TAG).is_none()
    {
        return v8::Script::compile(scope, code, None)
            .map(|s| (s, false))
            .ok_or_else(|| super::exception(scope));
    }
    let mut source =
        v8::script_compiler::Source::new_with_cached_data(code, None, v8::CachedData::new(bytes));
    let script = v8::script_compiler::compile(
        scope,
        &mut source,
        v8::script_compiler::CompileOptions::ConsumeCodeCache,
        v8::script_compiler::NoCacheReason::NoReason,
    )
    .ok_or_else(|| super::exception(scope))?;
    // V8 compiles the supplied source itself when it rejects a cache. No state
    // or privileged controller can be skipped by a compatibility failure.
    let accepted = source
        .get_cached_data()
        .is_some_and(|cache| !cache.rejected());
    Ok((script, accepted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Engine, run_code};

    #[test]
    fn console_warn_continues_page_script_and_shares_the_output_quota() {
        use rook_protocol::{MAX_OUTPUT_BYTES, Request};

        let mut engine = Engine::new(true, "https://example.test/", true, true).unwrap();
        let response = engine.execute(&Request {
            html: Some("<script>console.log('before'); console.warn('Ignoring Event:', 'test'); console.log('after')</script>".into()),
            ..Default::default()
        });
        assert!(response.ok && response.document_complete, "{response:?}");
        assert_eq!(
            response.console,
            ["before", "Ignoring Event: test", "after"]
        );

        let half = MAX_OUTPUT_BYTES / 2;
        let excessive = engine.execute(&Request {
            source: format!(
                "console.log('a'.repeat({})); console.warn('b'.repeat({half}));",
                half - 1
            ),
            ..Default::default()
        });
        assert_eq!(
            excessive.error.as_deref(),
            Some("console output limit exceeded")
        );
        assert!(!excessive.realm_valid);
    }

    #[test]
    fn snapshot_image_is_valid_rehashable_and_gated_before_loading() {
        let engine = Engine::new(false, "about:blank", true, true).unwrap();
        let data = startup_data(true, BUILD_TAG).expect("native matching-host image required");
        assert!(data.is_valid() && data.can_be_rehashed());
        assert!(startup_data(false, BUILD_TAG).is_none());
        assert!(startup_data(true, BUILD_TAG ^ 1).is_none());
        assert_eq!(&*current_startup_data().unwrap().unwrap(), SNAPSHOT);
        drop(engine);
    }

    #[test]
    fn unhydrated_snapshot_rejects_native_authority_and_binder_is_one_time_data() {
        drop(Engine::new(false, "about:blank", true, true).unwrap());
        let mut isolate = v8::Isolate::new(
            v8::CreateParams::default()
                .heap_limits(0, rook_protocol::HEAP_LIMIT_BYTES)
                .snapshot_blob(current_startup_data().unwrap().unwrap()),
        );
        let context = {
            v8::scope!(let scope,&mut isolate);
            let context = v8::Context::from_snapshot(scope, 0, Default::default()).unwrap();
            v8::Global::new(scope, context)
        };
        let source = "JSON.stringify([()=>document.URL,()=>document.createElement('p'),()=>document.cookie,()=>localStorage.getItem('x'),()=>new Request('/x'),()=>queueMicrotask(()=>{}),()=>{const s=document.createElement('script');s.text='1';document.append(s)}].map(f=>{try{f();return false}catch(e){return e.message.includes('Native callback before snapshot hydration')}}))";
        assert_eq!(
            run_code(&mut isolate, &context, source, true).unwrap(),
            "[true,true,true,true,true,true,true]"
        );
        v8::scope!(let handles,&mut isolate);
        let context = v8::Local::new(handles, &context);
        let scope = &mut v8::ContextScope::new(handles, context);
        assert!(
            scope
                .get_context_data_from_snapshot_once::<v8::Function>(0)
                .is_ok()
        );
        assert!(
            scope
                .get_context_data_from_snapshot_once::<v8::Function>(0)
                .is_err()
        );
    }

    #[test]
    fn simultaneous_snapshot_source_and_bare_worlds_share_one_image_and_fresh_hosts() {
        use std::sync::{Arc, Barrier};
        let gate = Arc::new(Barrier::new(5));
        let threads:Vec<_>=[(true,true),(true,false),(false,true),(false,false)].into_iter().enumerate().map(|(index,(page,snapshot))|{
            let gate=gate.clone();
            std::thread::spawn(move||{
                let url=format!("https://world{index}.example/");
                let mut engine = Engine::new_with_bootstrap(
                    crate::RealmOptions {
                        page,
                        url: &url,
                        scripts_allowed: true,
                        scripting_enabled: true,
                        style_access: None,
                        user_agent_override: None,
                        language_override: None,
                        use_snapshot: snapshot,
                    },
                    Vec::new(),
                    None,
                    &mut crate::DocumentRuntime::default(),
                );
                gate.wait();
                let actual=match &mut engine {
                    Ok(engine)=>run_code(&mut engine.isolate,&engine.context,if page {"JSON.stringify([document.URL,new Request('/x').url,typeof __rook_dom,document.createElement('input').value,window===globalThis,dispatchEvent(new Event('probe'))])"} else {"JSON.stringify([typeof document,typeof Request,typeof __rook_dom])"},true),
                    Err(error)=>Err(error.clone()),
                };
                gate.wait();
                let expected=if page {format!("[\"{url}\",\"{url}x\",\"undefined\",\"\",true,true]")} else {"[\"undefined\",\"undefined\",\"undefined\"]".into()};
                assert_eq!(actual.unwrap(),expected);
            })
        }).collect();
        gate.wait();
        gate.wait();
        for thread in threads {
            thread.join().unwrap();
        }
    }

    #[test]
    fn restored_code_obeys_current_context_codegen_policy_and_consumes_binder() {
        let mut engine = Engine::new(true, "https://policy.example/", false, true).unwrap();
        let source = "JSON.stringify([typeof document,(()=>{try{eval('1');return false}catch(e){return e.name==='EvalError'}})(),(()=>{try{new Function('return 1');return false}catch(e){return e.name==='EvalError'}})(),(()=>{try{new WebAssembly.Module(new Uint8Array([0,97,115,109,1,0,0,0]));return false}catch(e){return e instanceof WebAssembly.CompileError}})()])";
        assert_eq!(
            run_code(&mut engine.isolate, &engine.context, source, true).unwrap(),
            "[\"object\",true,true,true]"
        );
        v8::scope!(let handles,&mut engine.isolate);
        let context = v8::Local::new(handles, &engine.context);
        let scope = &mut v8::ContextScope::new(handles, context);
        assert!(
            scope
                .get_context_data_from_snapshot_once::<v8::Function>(0)
                .is_err()
        );
    }

    #[test]
    fn embedded_original_bootstraps_are_accepted_by_current_v8() {
        let mut engine = Engine::new(false, "about:blank", true, true).unwrap();
        v8::scope!(let handles, &mut engine.isolate);
        let context = v8::Local::new(handles, &engine.context);
        let scope = &mut v8::ContextScope::new(handles, context);
        v8::tc_scope!(let scope, scope);
        for builtin in [Builtin::Dom, Builtin::Navigator, Builtin::Fetch] {
            let (_, bytes) = builtin.data();
            assert!(!bytes.is_empty() && bytes.len() <= 1024 * 1024);
            assert!(compile_data(scope, builtin, BUILD_TAG).unwrap().1);
        }
    }

    #[test]
    fn incompatible_build_tag_compiles_source_without_consuming_cache() {
        let mut engine = Engine::new(false, "about:blank", true, true).unwrap();
        v8::scope!(let handles, &mut engine.isolate);
        let context = v8::Local::new(handles, &engine.context);
        let scope = &mut v8::ContextScope::new(handles, context);
        v8::tc_scope!(let scope, scope);
        for builtin in [Builtin::Dom, Builtin::Navigator, Builtin::Fetch] {
            assert!(!compile_data(scope, builtin, BUILD_TAG ^ 1).unwrap().1);
        }
    }

    #[test]
    fn cached_code_does_not_share_page_globals_prototypes_or_dom() {
        let mut first = Engine::new(true, "https://one.example/", true, true).unwrap();
        let source = "globalThis.privateMarker='private';Object.prototype.privateMarker=42;globalThis.retained=document.createElement('input');retained.value='private';JSON.stringify([privateMarker,retained.value])";
        assert_eq!(
            run_code(&mut first.isolate, &first.context, source, true).unwrap(),
            "[\"private\",\"private\"]"
        );
        drop(first);
        let mut second = Engine::new(true, "https://two.example/", true, true).unwrap();
        assert_eq!(run_code(&mut second.isolate, &second.context, "JSON.stringify([typeof privateMarker,Object.hasOwn(Object.prototype,'privateMarker'),typeof retained,document.createElement('input').value,typeof __rook_dom])", true).unwrap(), "[\"undefined\",false,\"undefined\",\"\",\"undefined\"]");
    }
}
