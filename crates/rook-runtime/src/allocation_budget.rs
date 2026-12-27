//! A per-process charge for requested Rust and V8 backing-store bytes.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

pub static WORKER_ALLOCATION_BUDGET: WorkerAllocationBudget =
    WorkerAllocationBudget::new(rook_protocol::WORKER_RUST_HEAP_BYTES);

pub struct WorkerAllocationBudget {
    used: AtomicUsize,
    limit: usize,
}

impl WorkerAllocationBudget {
    pub const fn new(limit: usize) -> Self {
        Self {
            used: AtomicUsize::new(0),
            limit,
        }
    }

    pub fn reserve(&self, bytes: usize) -> bool {
        self.used
            .try_update(Relaxed, Relaxed, |used| {
                used.checked_add(bytes).filter(|&total| total <= self.limit)
            })
            .is_ok()
    }

    /// Release bytes from a successful reservation after freeing the allocation.
    pub fn release(&self, bytes: usize) {
        self.used.fetch_sub(bytes, Relaxed);
    }

    pub fn used(&self) -> usize {
        self.used.load(Relaxed)
    }
}
