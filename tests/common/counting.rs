//! Memory in use during a test, counted. Not part of `common`, as every test
//! that includes this file has its allocator replaced.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Counts the bytes in use, and the most there were at once.
struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);
/// All that was ever asked for.
static EVER: AtomicUsize = AtomicUsize::new(0);

fn taken(bytes: usize) {
    let now = NOW.fetch_add(bytes, Ordering::Relaxed) + bytes;
    MOST.fetch_max(now, Ordering::Relaxed);
    EVER.fetch_add(bytes, Ordering::Relaxed);
}

// SAFETY: everything is left to the system; this only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        taken(layout.size());
        // SAFETY: the caller keeps the same promises.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        // SAFETY: the caller keeps the same promises.
        unsafe { System.dealloc(place, layout) };
        NOW.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, place: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // As if both were there for a moment, which they often are.
        taken(size);
        // SAFETY: the caller keeps the same promises.
        let moved = unsafe { System.realloc(place, layout, size) };
        NOW.fetch_sub(layout.size(), Ordering::Relaxed);
        moved
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// One test at a time, or they would count each other.
pub fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub const MB: usize = 1 << 20;

/// Bytes that `work` asks for, even if it gives them back: how much it does.
#[allow(dead_code)]
pub fn asked_for<T>(work: impl FnOnce() -> T) -> (usize, T) {
    let before = EVER.load(Ordering::Relaxed);
    let result = work();
    (EVER.load(Ordering::Relaxed) - before, result)
}

#[track_caller]
pub fn within<T>(limit: usize, what: &str, work: impl FnOnce() -> T) -> T {
    let before = NOW.load(Ordering::Relaxed);
    MOST.store(before, Ordering::Relaxed);
    let result = work();
    let most = MOST.load(Ordering::Relaxed) - before;
    assert!(
        most <= limit,
        "{what}: {} MB, over {} MB",
        most / MB,
        limit / MB
    );
    result
}
