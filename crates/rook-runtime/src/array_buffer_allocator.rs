#![allow(unsafe_code)]

use crate::allocation_budget::WORKER_ALLOCATION_BUDGET;

const FIXED_BACKING_STORE_LIMIT: usize = 64 * 1024 * 1024;

unsafe extern "C" {
    fn rook_new_array_buffer_allocator(
        limit: usize,
        reserve: extern "C" fn(usize) -> bool,
        release: extern "C" fn(usize),
    ) -> *mut v8::Allocator;
}

extern "C" fn reserve(bytes: usize) -> bool {
    WORKER_ALLOCATION_BUDGET.reserve(bytes)
}

extern "C" fn release(bytes: usize) {
    WORKER_ALLOCATION_BUDGET.release(bytes);
}

pub(crate) fn new() -> v8::UniqueRef<v8::Allocator> {
    // The C++ shim returns ownership of a native V8 allocator. The CreateParams
    // conversion gives V8 shared ownership, including any surviving stores.
    // Both callbacks use a process-lifetime counter and allocate no memory.
    unsafe {
        v8::UniquePtr::from_raw(rook_new_array_buffer_allocator(
            FIXED_BACKING_STORE_LIMIT,
            reserve,
            release,
        ))
    }
    .unwrap()
}
