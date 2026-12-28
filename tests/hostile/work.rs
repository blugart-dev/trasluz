//! The cases are tried in programs apart, so that one that ends all of a sudden, never
//! ends or fills the memory is known by its number, and the rest go on.

use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::chance::Chance;
use crate::common::TempDir;
use crate::counting::{self, MB};
use crate::seeds::Seeds;
use crate::targets::{DECODING_MB, Target, named};

/// What is to be done, for the program that does it, and where.
pub const ORDER: &str = "TRASLUZ_HOSTILE_ORDER";
pub const PLACE: &str = "TRASLUZ_HOSTILE_PLACE";
/// So that this program does the work of an order.
pub const WORKER: [&str; 4] = ["--exact", "worker", "--nocapture", "--test-threads=1"];

/// No case takes a second. If one takes this, it is that it does not end: it is not
/// a measure of how fast this computer is.
const NEVER_ENDS: Duration = Duration::from_secs(180);
/// Past this the memory is refused, so as not to do without that of the computer.
const TOO_MUCH: usize = 1200 * MB;
/// As that of the program in Windows, the smallest one.
const STACK: usize = 1 << 20;

/// What any thread has said when it panicked.
static PANICS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn panics() -> Vec<String> {
    std::mem::take(&mut PANICS.lock().unwrap_or_else(PoisonError::into_inner))
}

/// A range of the cases of a target.
#[derive(Clone, Copy)]
struct Cases {
    target: &'static Target,
    seed: u64,
    from: u64,
    to: u64,
}

/// What `worker` does when it has an order.
pub fn worker() {
    let Ok(order) = std::env::var(ORDER) else {
        return;
    };
    let place = PathBuf::from(std::env::var_os(PLACE).expect("a place"));
    std::panic::set_hook(Box::new(|info| {
        let said = info.to_string();
        let _ = writeln!(std::io::stderr(), "{said}");
        let mut all = PANICS.lock().unwrap_or_else(PoisonError::into_inner);
        all.push(said);
    }));
    counting::never_over(TOO_MUCH);
    let work = move || match order.as_str() {
        "serve" => serve(&place),
        _ => {
            let words: Vec<&str> = order.split(' ').collect();
            let [target, numbers @ ..] = &words[..] else {
                panic!("{order}");
            };
            let numbers: Vec<u64> = numbers.iter().filter_map(|one| one.parse().ok()).collect();
            let &[seed, from, to] = &numbers[..] else {
                panic!("{order}");
            };
            let target = named(target);
            #[rustfmt::skip]
            try_them(&place, Cases { target, seed, from, to });
        }
    };
    let thread = std::thread::Builder::new().stack_size(STACK);
    let ended = thread.spawn(work).expect("a thread").join();
    // Not to be taken for a test that goes on.
    std::process::exit(if ended.is_ok() { 0 } else { 4 });
}

fn serve(root: &Path) {
    let limits = [512, DECODING_MB, DECODING_MB];
    std::thread::spawn(|| {
        // Whoever asked may have gone.
        std::thread::sleep(2 * NEVER_ENDS);
        std::process::abort();
    });
    let before = counting::start();
    let _ = trasluz::mcp::serve_stdio_with_limits(root, limits[0], limits[1], limits[2]);
    let most = counting::most_since(before);
    assert!(most <= named("mcp").most, "{} MB of memory", most / MB);
    assert!(panics().is_empty(), "a thread panicked");
}

fn try_them(place: &Path, cases: Cases) {
    let seeds = Seeds::new();
    let mut now = fs::File::create(place.join("now")).expect("a file");
    let mut found = fs::File::create(place.join("found")).expect("a file");
    let (mut highest, mut slowest) = ((0, 0), (0, 0));
    for case in cases.from..cases.to {
        now.seek(SeekFrom::Start(0)).expect("a place");
        now.write_all(&case.to_le_bytes()).expect("written");
        let files =
            (cases.target.make)(&mut Chance::of(cases.seed, cases.target.name, case), &seeds);
        let given: usize = files.iter().map(|(_, bytes)| bytes.len()).sum();
        let folder = place.join("work");
        fs::create_dir_all(&folder).expect("a folder");
        let before = counting::start();
        let start = Instant::now();
        let ended = catch_unwind(AssertUnwindSafe(|| (cases.target.run)(&folder, &files)));
        let took = start.elapsed().as_millis();
        let most = counting::most_since(before);
        let mut wrong = panics();
        if ended.is_err() && wrong.is_empty() {
            wrong.push("a panic without a word".to_string());
        }
        // A file may be read whole, twice, by several at once.
        if most > cases.target.most + 8 * given {
            wrong.push(format!("{} MB of memory", most / MB));
        }
        for what in wrong {
            let what = what.replace('\n', " ");
            writeln!(found, "{case} {what}").expect("written");
        }
        highest = highest.max((most / MB, case));
        slowest = slowest.max((took, case));
        let _ = fs::remove_dir_all(&folder);
    }
    let (mb, large) = highest;
    let (ms, slow) = slowest;
    let done = format!("{mb} {large} {ms} {slow}");
    fs::write(place.join("done"), done).expect("written");
}

/// What the cases of a target have shown.
#[derive(Default)]
pub struct Shown {
    /// The number of each one that is wrong, and what is.
    pub wrong: Vec<(u64, String)>,
    /// Megabytes and case, and milliseconds and case.
    pub highest: (u64, u64),
    pub slowest: (u64, u64),
}

/// How it goes on: this case is wrong and why, or it has ended.
fn follow(child: &mut Child, place: &Path) -> Result<(), String> {
    let mut last = (None, Instant::now());
    loop {
        if let Some(status) = child.try_wait().expect("a program") {
            return match status.success() && place.join("done").exists() {
                true => Ok(()),
                false => Err(format!("it ended all of a sudden: {status}")),
            };
        }
        let now = fs::read(place.join("now")).ok();
        if now != last.0 {
            last = (now, Instant::now());
        } else if last.1.elapsed() > NEVER_ENDS {
            let _ = child.kill();
            let _ = child.wait();
            return Err("it does not end".to_string());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn read(place: &Path, name: &str) -> String {
    let text = fs::read(place.join(name)).unwrap_or_default();
    String::from_utf8_lossy(&text).into_owned()
}

/// Tries some of the cases, and those after one that ends the program too.
fn try_apart(mut cases: Cases, shown: &Mutex<Shown>) {
    while cases.from < cases.to {
        let place = TempDir::new("hostile");
        let place = place.path();
        let Cases {
            target,
            seed,
            from,
            to,
        } = cases;
        let errors = fs::File::create(place.join("errors")).expect("a file");
        let mut child = Command::new(std::env::current_exe().expect("this program"))
            .args(WORKER)
            .env(ORDER, format!("{} {seed} {from} {to}", target.name))
            .env(PLACE, place)
            .env("TRASLUZ_DECODE_MEMORY_MB", DECODING_MB.to_string())
            .env("TRASLUZ_NO_BROWSER", "1")
            // What is read of its end is the last thing it said, not a trace of it.
            .env("RUST_BACKTRACE", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(errors)
            .spawn()
            .expect("a worker");
        let ended = follow(&mut child, place);
        let mut shown = shown.lock().unwrap_or_else(PoisonError::into_inner);
        for line in read(place, "found").lines() {
            if let Some((case, what)) = line.split_once(' ') {
                let case = case.parse().unwrap_or(u64::MAX);
                shown.wrong.push((case, what.to_string()));
            }
        }
        let done: Vec<u64> = read(place, "done")
            .split(' ')
            .filter_map(|one| one.parse().ok())
            .collect();
        if let &[mb, large, ms, slow] = &done[..] {
            shown.highest = shown.highest.max((mb, large));
            shown.slowest = shown.slowest.max((ms, slow));
        }
        let Err(why) = ended else { return };
        let now = fs::read(place.join("now")).unwrap_or_default();
        let case = now.try_into().map_or(from, u64::from_le_bytes);
        let said = read(place, "errors");
        let last = said
            .lines()
            .rfind(|line| !line.trim().is_empty() && !line.starts_with("note:"));
        shown
            .wrong
            .push((case, format!("{why}. {}", last.unwrap_or(""))));
        cases.from = case + 1;
        // Enough to look at.
        if shown.wrong.len() > 200 {
            return;
        }
    }
}

/// Tries this many cases, several at once. Which ones are wrong does not depend on how
/// many programs there are, nor on how fast they go.
pub fn try_all(target: &'static Target, seed: u64, cases: std::ops::Range<u64>) -> Shown {
    let workers = std::thread::available_parallelism().map_or(2, usize::from);
    // Those of large targets have threads of their own.
    let workers = (workers * 3 / 4).clamp(1, 12) as u64;
    let count = cases.end - cases.start;
    let piece = count.div_ceil(workers * 4).clamp(1, 20_000);
    let next = AtomicU64::new(cases.start);
    let shown = Mutex::new(Shown::default());
    std::thread::scope(|scope| {
        for _ in 0..workers.min(count.div_ceil(piece)) {
            scope.spawn(|| {
                loop {
                    let from = next.fetch_add(piece, Ordering::Relaxed);
                    if from >= cases.end {
                        return;
                    }
                    let to = (from + piece).min(cases.end);
                    #[rustfmt::skip]
                    try_apart(Cases { target, seed, from, to }, &shown);
                }
            });
        }
    });
    let mut shown = shown.into_inner().unwrap_or_else(PoisonError::into_inner);
    shown.wrong.sort();
    shown
}
