#![deny(unsafe_code)]
use std::{env, fs, path::PathBuf};
#[cfg(feature = "v8-heap-sandbox")]
#[path = "src/heap_sandbox.rs"]
mod heap_sandbox;
#[path = "src/style_properties.rs"]
mod style_properties;

fn main() {
    build_array_buffer_allocator();
    if cfg!(feature = "startup-profile")
        && env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos")
        && env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64")
    {
        println!("cargo:rerun-if-changed=src/wait_profile.c");
        cc::Build::new()
            .file("src/wait_profile.c")
            .compile("rook_wait_profile");
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    #[cfg(feature = "v8-heap-sandbox")]
    heap_sandbox::configure();
    let platform = v8::new_default_platform(2, false).make_shared();
    v8::V8::initialize_platform(platform);
    v8::V8::initialize();
    #[cfg(feature = "v8-heap-sandbox")]
    heap_sandbox::verify();
    let matching_host = env::var_os("HOST") == env::var_os("TARGET");
    let tag = v8::script_compiler::cached_data_version_tag();
    for name in ["dom", "navigator", "fetch", "snapshot_frame"] {
        println!("cargo:rerun-if-changed=src/{name}.js");
    }
    println!("cargo:rerun-if-changed=src/style_properties.rs");
    let snapshot = if matching_host {
        make_snapshot()
    } else {
        Vec::new()
    };
    assert!(
        snapshot.len() <= 4 * 1024 * 1024,
        "bootstrap snapshot size bound"
    );
    fs::write(output.join("browser.snapshot.bin"), &snapshot).expect("write bootstrap snapshot");
    let params = if snapshot.is_empty() {
        v8::CreateParams::default()
    } else {
        v8::CreateParams::default().snapshot_blob(v8::StartupData::from(snapshot))
    };
    // Code caches and every runtime isolate must use the SAME startup image:
    // V8 shares read-only/shared heap references across isolates in a group.
    let mut isolate = v8::Isolate::new(params);
    for name in ["dom", "navigator", "fetch"] {
        let path = format!("src/{name}.js");
        let code = fs::read_to_string(&path).expect("trusted bootstrap source");
        let bytes = if matching_host {
            v8::scope!(let handles, &mut isolate);
            let context = v8::Context::new(handles, Default::default());
            let scope = &mut v8::ContextScope::new(handles, context);
            let text = v8::String::new(scope, &code).expect("bootstrap string");
            let mut source = v8::script_compiler::Source::new(text, None);
            // Compile, never execute: no page, DOM state, callbacks or secrets
            // are serialized into these build artifacts.
            v8::script_compiler::compile_unbound_script(
                scope,
                &mut source,
                v8::script_compiler::CompileOptions::EagerCompile,
                v8::script_compiler::NoCacheReason::NoReason,
            )
            .expect("trusted bootstrap syntax")
            .create_code_cache()
            .expect("bootstrap code cache")
            .to_vec()
        } else {
            Vec::new()
        };
        assert!(
            bytes.len() <= 1024 * 1024,
            "bootstrap code-cache size bound"
        );
        fs::write(output.join(format!("{name}.cache.bin")), bytes).expect("write code cache");
    }
    fs::write(
        output.join("bootstrap_tag.rs"),
        format!(
            "const BUILD_TAG: u32 = {tag};\nconst BUILD_V8_VERSION: &str = {:?};\n",
            v8::V8::get_version()
        ),
    )
    .expect("write cache compatibility tag");
}

fn build_array_buffer_allocator() {
    println!("cargo:rerun-if-env-changed=ROOK_V8_INCLUDE");
    println!("cargo:rerun-if-env-changed=CARGO_HOME");
    let include = env::var_os("ROOK_V8_INCLUDE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let cargo_home = env::var_os("CARGO_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(
                        env::var_os("HOME")
                            .or_else(|| env::var_os("USERPROFILE"))
                            .expect("Cargo home"),
                    )
                    .join(".cargo")
                });
            let registry_src = cargo_home.join("registry/src");
            if let Ok(entries) = fs::read_dir(&registry_src) {
                for entry in entries.flatten() {
                    let candidate = entry.path().join("v8-158.1.0/v8/include");
                    if candidate.join("v8-array-buffer.h").is_file() {
                        return candidate;
                    }
                }
            }
            registry_src.join("index.crates.io-1949cf8c6b5b557f/v8-158.1.0/v8/include")
        });
    let header = include.join("v8-array-buffer.h");
    assert!(
        header.is_file(),
        "Set ROOK_V8_INCLUDE to the pinned v8 158.1.0 crate's v8/include directory. Missing {}",
        header.display()
    );
    println!("cargo:rerun-if-changed={}", include.display());
    println!("cargo:rerun-if-changed=src/array_buffer_allocator.cc");
    let mut native = cc::Build::new();
    if cfg!(feature = "v8-heap-sandbox") {
        println!("cargo:rerun-if-env-changed=RUSTY_V8_ARCHIVE");
        let archive = PathBuf::from(env::var_os("RUSTY_V8_ARCHIVE").expect(
            "Use scripts/build.sh --heap-sandbox to prepare the Rook V8 archive and header",
        ));
        let headers = archive.parent().expect("V8 archive parent directory");
        let overlay = headers.join("v8-array-buffer.h");
        assert!(
            overlay.is_file(),
            "Missing Rook V8 header {}",
            overlay.display()
        );
        println!("cargo:rerun-if-changed={}", overlay.display());
        native
            .define("V8_ENABLE_SANDBOX", None)
            .include_external(headers);
    }
    native
        .cpp(true)
        .std("c++20")
        .flag_if_supported("/Zc:__cplusplus")
        .include_external(include);
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        native
            .define("V8_COMPRESS_POINTERS", None)
            .define("V8_COMPRESS_POINTERS_IN_SHARED_CAGE", None);
    }
    native
        .file("src/array_buffer_allocator.cc")
        .compile("rook_array_buffer_allocator");
}

fn make_snapshot() -> Vec<u8> {
    let frame = fs::read_to_string("src/snapshot_frame.js").expect("snapshot frame");
    let dom = fs::read_to_string("src/dom.js").expect("DOM bootstrap");
    let fetch = fs::read_to_string("src/fetch.js").expect("Fetch bootstrap");
    // Parenthesized expressions avoid automatic semicolon insertion after a
    // leading source comment. Only the optional final expression semicolon is
    // removed; the original source files/code caches remain byte-for-byte.
    let dom = dom.trim().trim_end_matches(';');
    let fetch = fetch.trim().trim_end_matches(';');
    let properties = serde_json::to_string(&style_properties::names()).expect("static CSS names");
    let code = format!("({frame})(()=>({dom}),()=>({fetch}),{properties})");
    // No external references, host pointers, native callback functions,
    // navigator identity, network state or untrusted page code are present.
    let mut creator = v8::Isolate::snapshot_creator(None, None);
    let initialized = {
        v8::scope!(let handles,&mut creator);
        // Preserve a bare default context for CLI JavaScript and source
        // fallback. The DOM context is explicit, never the default world.
        let bare = v8::Context::new(handles, Default::default());
        handles.set_default_context(bare);
        let context = v8::Context::new(handles, Default::default());
        let scope = &mut v8::ContextScope::new(handles, context);
        v8::tc_scope!(let scope,scope);
        let text = v8::String::new(scope, &code).expect("snapshot source");
        let mut source = v8::script_compiler::Source::new(text, None);
        (|| -> Result<(), String> {
            let script = v8::script_compiler::compile(
                scope,
                &mut source,
                v8::script_compiler::CompileOptions::EagerCompile,
                v8::script_compiler::NoCacheReason::NoReason,
            )
            .ok_or("snapshot syntax")?;
            let value = script.run(scope).ok_or_else(|| {
                let exception = scope.exception().expect("snapshot exception");
                format!(
                    "snapshot initialization: {}",
                    exception.to_rust_string_lossy(scope)
                )
            })?;
            let binder =
                v8::Local::<v8::Function>::try_from(value).map_err(|_| "snapshot binder")?;
            assert_eq!(scope.add_context(context), 0, "browser context index");
            assert_eq!(
                scope.add_context_data(context, binder),
                0,
                "private binder index"
            );
            Ok(())
        })()
    };
    let blob = creator
        .create_blob(v8::FunctionCodeHandling::Keep)
        .expect("snapshot serialization");
    initialized.expect("trusted snapshot initialization");
    assert!(
        blob.is_valid() && blob.can_be_rehashed(),
        "snapshot must support fresh hash seeds"
    );
    blob.to_vec()
}
