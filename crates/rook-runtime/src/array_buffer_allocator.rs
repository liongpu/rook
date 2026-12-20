#![allow(unsafe_code)]

const FIXED_BACKING_STORE_LIMIT: usize = 64 * 1024 * 1024;

unsafe extern "C" {
    fn rook_new_array_buffer_allocator(limit: usize) -> *mut v8::Allocator;
}

pub(crate) fn new() -> v8::UniqueRef<v8::Allocator> {
    // The C++ shim returns ownership of a native V8 allocator. The CreateParams
    // conversion gives V8 shared ownership, including any surviving stores.
    unsafe { v8::UniquePtr::from_raw(rook_new_array_buffer_allocator(FIXED_BACKING_STORE_LIMIT)) }
        .unwrap()
}
