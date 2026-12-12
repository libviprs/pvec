//! A counting allocator for a test binary: the bytes requested on the current thread.
//!
//! A `#[global_allocator]` has to be `unsafe impl GlobalAlloc`, and the library crates deny `unsafe`
//! (the guard pins `aligned.rs` at 3), so this lives with the tests, as `pvec-container`'s
//! `hot_allocations.rs` does. A test binary includes it with `mod support;` and installs it:
//!
//! ```ignore
//! #[global_allocator]
//! static A: support::counting_alloc::Counting = support::counting_alloc::Counting;
//! ```
#![allow(unsafe_code, dead_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static BYTES: Cell<usize> = const { Cell::new(0) };
    static CALLS: Cell<usize> = const { Cell::new(0) };
    static BIG: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

/// An allocation of at least this many bytes is a buffer, not bookkeeping, for [`big`].
pub const BIG_BYTES: usize = 1024;

/// The allocator.
pub struct Counting;

fn add(n: usize) {
    // `try_with`: the counter is being torn down on a thread that is exiting.
    let _ = BYTES.try_with(|c| c.set(c.get().saturating_add(n)));
    let _ = CALLS.try_with(|c| c.set(c.get() + 1));
    if n >= BIG_BYTES {
        let _ = BIG.try_with(|c| c.set((c.get().0 + 1, c.get().1.saturating_add(n))));
    }
}

/// Allocation calls and bytes of at least [`BIG_BYTES`] so far on this thread.
pub fn big() -> (usize, usize) {
    BIG.with(Cell::get)
}

/// Allocation calls so far on this thread (reallocations included).
pub fn calls() -> usize {
    CALLS.with(Cell::get)
}

/// Bytes requested so far on this thread.
pub fn requested() -> usize {
    BYTES.with(Cell::get)
}

// SAFETY: every call is forwarded unchanged to the system allocator. The only addition is a
// thread-local counter update, which does not allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        add(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        add(l.size());
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        add(n);
        unsafe { System.realloc(p, l, n) }
    }
}
