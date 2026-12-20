//! Startup for the source-built macOS V8 heap sandbox. Shared with the host
//! build script so that the snapshot and worker use identical V8 settings.
#![allow(unsafe_code)]

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn v8__V8__IsSandboxEnabled() -> bool;

    // Pinned arm64 Apple C++ ABI from the PartitionAlloc shipped with V8 158.1.0.
    #[link_name = "_ZN15partition_alloc8internal21PartitionAddressSpace4InitEv"]
    fn init_partition_address_space();

    // v8::V8::SandboxMode is an enum with uint8_t as its underlying type.
    #[link_name = "_ZN2v82V814GetSandboxModeEv"]
    fn sandbox_mode() -> u8;
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {}

pub fn configure() {
    // SAFETY: these pinned, argument-free functions either inspect build
    // configuration or initialize process-wide address reservations. Both
    // callers run once before creating the V8 platform or any isolates.
    unsafe {
        assert!(
            v8__V8__IsSandboxEnabled(),
            "linked V8 is missing its heap sandbox"
        );
        // The static Rust embedder must initialize the allocator's protected
        // low-address segment before V8 asks its default platform for it.
        init_partition_address_space();
    }
    v8::V8::set_flags_from_string("--sandbox-prohibit-insecure-mode");
}

pub fn verify() {
    // SAFETY: both callers have successfully initialized V8 on this process.
    assert_eq!(
        unsafe { sandbox_mode() },
        0,
        "V8 heap sandbox is not in strict mode"
    );
}
