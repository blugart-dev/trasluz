//! Memory in use during a test, counted. Not part of `common`, as every test
//! that includes this file has its allocator replaced.

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// Counts the bytes in use, and the most there were at once.
struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);
/// All that was ever asked for.
static EVER: AtomicUsize = AtomicUsize::new(0);
/// What cannot be had.
static CEILING: AtomicUsize = AtomicUsize::new(usize::MAX);

/// Whether so much more would be too much.
fn is_too_much(bytes: usize) -> bool {
    NOW.load(Ordering::Relaxed).saturating_add(bytes) > CEILING.load(Ordering::Relaxed)
}

fn taken(bytes: usize) {
    let now = NOW.fetch_add(bytes, Ordering::Relaxed) + bytes;
    MOST.fetch_max(now, Ordering::Relaxed);
    EVER.fetch_add(bytes, Ordering::Relaxed);
}

// SAFETY: everything is left to the system; this only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if is_too_much(layout.size()) {
            return std::ptr::null_mut();
        }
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
        if is_too_much(size) {
            return std::ptr::null_mut();
        }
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

/// Memory past this is refused, as if the computer had no more.
#[allow(dead_code)]
pub fn never_over(bytes: usize) {
    CEILING.store(bytes, Ordering::Relaxed);
}

/// Begins to look for the most there is at once: what there is now.
#[allow(dead_code)]
pub fn start() -> usize {
    let now = NOW.load(Ordering::Relaxed);
    MOST.store(now, Ordering::Relaxed);
    now
}

/// The most there has been over what there was `before`.
#[allow(dead_code)]
pub fn most_since(before: usize) -> usize {
    MOST.load(Ordering::Relaxed).saturating_sub(before)
}

/// Bytes that `work` asks for, even if it gives them back: how much it does.
#[allow(dead_code)]
pub fn asked_for<T>(work: impl FnOnce() -> T) -> (usize, T) {
    let before = EVER.load(Ordering::Relaxed);
    let result = work();
    (EVER.load(Ordering::Relaxed) - before, result)
}

/// To the log of the CI, past what keeps the output of a test until it ends: if
/// the program is killed, the last line says where it was.
fn report(line: std::fmt::Arguments<'_>) {
    if std::env::var_os("CI").is_some() {
        let thread = std::thread::current();
        let test = thread.name().unwrap_or("?");
        // In one go, not to be mixed with others.
        let line = format!("[memory] {test}: {line}\n");
        let _ = std::io::stderr().write_all(line.as_bytes());
    }
}

/// Says how a piece of work ended, also if it panicked.
struct Watch<'a> {
    what: &'a str,
    limit: usize,
    before: usize,
    start: Instant,
}

impl Watch<'_> {
    fn most(&self) -> usize {
        MOST.load(Ordering::Relaxed).saturating_sub(self.before)
    }
}

impl Drop for Watch<'_> {
    fn drop(&mut self) {
        let end = match std::thread::panicking() {
            true => "PANICKED",
            false => "done",
        };
        report(format_args!(
            "{}, {end}: {:.1} MB of {} MB, {:.1} s",
            self.what,
            self.most() as f64 / MB as f64,
            self.limit / MB,
            self.start.elapsed().as_secs_f64()
        ));
    }
}

#[track_caller]
pub fn within<T>(limit: usize, what: &str, work: impl FnOnce() -> T) -> T {
    report(format_args!("{what}, begins"));
    let before = NOW.load(Ordering::Relaxed);
    MOST.store(before, Ordering::Relaxed);
    let watch = Watch {
        what,
        limit,
        before,
        start: Instant::now(),
    };
    let result = work();
    let most = watch.most();
    drop(watch);
    assert!(
        most <= limit,
        "{what}: {} MB, over {} MB",
        most / MB,
        limit / MB
    );
    result
}
