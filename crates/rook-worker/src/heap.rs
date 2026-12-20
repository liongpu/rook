//! Charge requested Rust allocations before calling the system allocator.
use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[global_allocator]
static WORKER_HEAP: BoundedHeap = BoundedHeap::new(rook_protocol::WORKER_RUST_HEAP_BYTES);

struct BoundedHeap {
    used: AtomicUsize,
    limit: usize,
}

impl BoundedHeap {
    const fn new(limit: usize) -> Self {
        Self {
            used: AtomicUsize::new(0),
            limit,
        }
    }

    fn reserve(&self, bytes: usize) -> bool {
        self.used
            .try_update(Relaxed, Relaxed, |used| {
                used.checked_add(bytes).filter(|&total| total <= self.limit)
            })
            .is_ok()
    }

    fn release(&self, bytes: usize) {
        self.used.fetch_sub(bytes, Relaxed);
    }
}

// SAFETY: System owns every successful allocation. Forwarded layouts and
// pointers retain the GlobalAlloc contract. Each live charge is installed
// before allocation and released once, after System relinquishes the block.
// The counters need atomicity for their sum and do not synchronize contents.
unsafe impl GlobalAlloc for BoundedHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !self.reserve(layout.size()) {
            return null_mut();
        }
        // SAFETY: The caller supplied a valid, nonzero layout.
        let ptr = unsafe { System.alloc(layout) };
        if ptr.is_null() {
            self.release(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !self.reserve(layout.size()) {
            return null_mut();
        }
        // SAFETY: The caller supplied a valid, nonzero layout.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if ptr.is_null() {
            self.release(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: The caller supplied a live block and its original layout.
        unsafe { System.dealloc(ptr, layout) };
        self.release(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // Reserve the full replacement while the old block is still live.
        // System may allocate and copy before releasing the original block.
        if !self.reserve(size) {
            return null_mut();
        }
        // SAFETY: The caller supplied a live block, its layout and a valid size.
        let replacement = unsafe { System.realloc(ptr, layout, size) };
        self.release(if replacement.is_null() {
            size
        } else {
            layout.size()
        });
        replacement
    }
}

/// Physical pages for the local RSS diagnostics, which exercise the budget
/// outside Rust's global allocator. The browser execution path uses the quota.
pub(super) struct RssProbeBlock {
    ptr: NonNull<u8>,
    layout: Layout,
}

impl RssProbeBlock {
    pub(super) fn allocate() -> Option<Self> {
        let layout = Layout::array::<u8>(4 * 1024 * 1024).ok()?;
        // SAFETY: The layout is nonzero. Touch each page so the allocation is
        // physically backed. The probe owns the block until it is dropped.
        let ptr = NonNull::new(unsafe { System.alloc(layout) })?;
        for offset in (0..layout.size()).step_by(4096) {
            // SAFETY: Each offset is inside the newly allocated block.
            unsafe { ptr.as_ptr().add(offset).write_volatile(0x5a) };
        }
        Some(Self { ptr, layout })
    }
}

impl Drop for RssProbeBlock {
    fn drop(&mut self) {
        // SAFETY: The probe owns this System allocation and its exact layout.
        unsafe { System.dealloc(self.ptr.as_ptr(), self.layout) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_and_reallocation_preserve_charges_and_data() {
        let heap = BoundedHeap::new(64);
        let small = Layout::from_size_align(24, 8).unwrap();
        let rest = Layout::from_size_align(40, 8).unwrap();
        // SAFETY: Each allocation uses a nonzero layout. Successful pointers
        // are accessed within their blocks and released with the right layout.
        unsafe {
            let original = heap.alloc(small);
            assert!(!original.is_null());
            original.write(73);
            let zeroed = heap.alloc_zeroed(rest);
            assert!(!zeroed.is_null());
            assert_eq!(zeroed.add(39).read(), 0);
            assert!(heap.alloc(small).is_null());
            assert!(heap.realloc(original, small, 40).is_null());
            assert_eq!(original.read(), 73);
            assert_eq!(heap.used.load(Relaxed), 64);
            heap.dealloc(zeroed, rest);
            let grown = heap.realloc(original, small, 40);
            assert!(!grown.is_null());
            assert_eq!(grown.read(), 73);
            assert_eq!(heap.used.load(Relaxed), 40);
            heap.dealloc(grown, rest);
        }
        assert_eq!(heap.used.load(Relaxed), 0);
    }

    #[test]
    fn concurrent_reservations_never_overcommit() {
        let heap = BoundedHeap::new(64);
        let barrier = std::sync::Barrier::new(9);
        std::thread::scope(|threads| {
            for _ in 0..8 {
                threads.spawn(|| {
                    let reserved = heap.reserve(16);
                    barrier.wait();
                    barrier.wait();
                    if reserved {
                        heap.release(16);
                    }
                });
            }
            barrier.wait();
            let total = heap.used.load(Relaxed);
            barrier.wait();
            assert_eq!(total, 64);
        });
        assert_eq!(heap.used.load(Relaxed), 0);
    }
}
