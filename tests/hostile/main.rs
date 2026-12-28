//! Broken files and files made to do harm: whatever they are, the program answers. It
//! does not panic, nor stop, nor use up the stack or the memory.
//!
//! The cases come from a seed: the same ones each time, in any computer. A few are tried
//! with the rest of the tests. To try many more:
//!
//! ```text
//! cargo test --release --test hostile many -- --ignored --nocapture
//! ```
//!
//! with `TRASLUZ_HOSTILE_CASES=codecs:2000000,folder:50000` to say which ones, another
//! `TRASLUZ_HOSTILE_SEED`, and `TRASLUZ_HOSTILE_DATA` with a folder of public studies. To
//! have the files of a case and try only it, `TRASLUZ_HOSTILE_CASE=codecs:1:1234` (target, seed
//! and number) and `one` instead of `many`.

mod asking;
mod chance;
mod change;
#[path = "../common/mod.rs"]
mod common;
#[allow(dead_code)]
#[path = "../common/counting.rs"]
mod counting;
mod seeds;
mod targets;
mod work;

use std::collections::BTreeSet;
use std::path::PathBuf;

use chance::Chance;
use seeds::Seeds;
use serde_json::{Value, json};
use targets::{ALL, named};

const SEED: u64 = 1;

/// Not a test: what tries the cases, in a program of its own.
#[test]
fn worker() {
    work::worker();
}

#[track_caller]
fn a_few_of(name: &str) {
    let target = named(name);
    let shown = work::try_all(target, SEED, 0..target.few);
    let wrong: Vec<String> = shown
        .wrong
        .iter()
        .map(|(case, what)| format!("{name}:{SEED}:{case} {what}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_header_that_is_not_right() {
    a_few_of("headers");
}

#[test]
fn a_compressed_image_that_is_not_right() {
    a_few_of("codecs");
}

#[test]
fn a_data_set_that_is_not_right_and_is_deflated() {
    a_few_of("deflated");
}

#[test]
fn a_folder_with_something_wrong() {
    a_few_of("folder");
}

#[test]
fn a_disc_whose_index_is_wrong() {
    a_few_of("disc");
}

#[test]
fn a_zip_that_is_not_right() {
    a_few_of("zip");
}

#[test]
fn what_nobody_should_ask_of_the_viewer() {
    a_few_of("viewer");
}

#[test]
fn what_nobody_should_ask_of_the_server() {
    a_few_of("mcp");
}

/// A harness that sees nothing would say that all is well.
#[test]
fn what_goes_wrong_is_seen() {
    let shown = work::try_all(named("wrong"), SEED, 0..12);
    let seen: Vec<(u64, bool)> = shown
        .wrong
        .iter()
        .map(|(case, what)| {
            let expected = match case {
                2 => "on purpose",
                4 => "in a thread",
                7 => "20 MB of memory",
                8 => "memory allocation of",
                _ => "all of a sudden",
            };
            (*case, what.contains(expected))
        })
        .collect();
    assert_eq!(
        seen,
        [2, 4, 5, 7, 8, 9].map(|case| (case, true)),
        "{:?}",
        shown.wrong
    );
}

/// If they did not open, there would be nothing to spoil.
#[test]
fn what_is_spoilt_was_good() {
    let seeds = Seeds::new();
    assert!(seeds.files.len() > 90, "{}", seeds.files.len());
    for seed in &seeds.files {
        let opens = trasluz::dicom::parse_dicom(&seed.bytes);
        let has_no_image = ["words", "bare", "dicomdir"].contains(&seed.name.as_str());
        assert_eq!(
            opens.is_err(),
            has_no_image,
            "{}: {:?}",
            seed.name,
            opens.err()
        );
    }
}

/// A PET that can be measured, with a CT under it.
fn good_files() -> targets::Files {
    let slices = targets::of_a_series(0, 9).into_iter().enumerate();
    let under = (0..9).map(|at| (format!("CT/I{at}"), targets::under(at)));
    slices.map(targets::numbered).chain(under).collect()
}

/// If all of it was refused at the door, nothing would be tried behind it.
#[test]
fn what_is_asked_of_the_viewer_can_be_done() {
    let folder = common::TempDir::new("hostile-good");
    targets::write(folder.path(), &good_files());
    let answers = asking::answers_of_the_viewer(folder.path(), &[]).expect("it opens");
    let routes = asking::of_the_page();
    for (start, end) in [
        ("p/", "-sag"),
        ("i/", "-cor/1"),
        ("f/", "/1"),
        ("f/", "-cor/1"),
        ("v/", "/41p"),
    ] {
        let is_done = routes.iter().zip(&answers).any(|(route, answer)| {
            route.starts_with(start) && route.ends_with(end) && answer.starts_with(b"HTTP/1.1 200")
        });
        assert!(is_done, "{start}{end}");
    }
}

#[test]
fn what_is_asked_of_the_server_can_be_done() {
    let folder = common::TempDir::new("hostile-good");
    targets::write(folder.path(), &good_files());
    let mut chance = Chance::of(SEED, "calls", 0);
    let calls: Vec<Value> = (0..150).map(|_| asking::a_call(&mut chance)).collect();
    let messages: Vec<Vec<u8>> = calls
        .iter()
        .map(|call| json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": call}))
        .map(|message| message.to_string().into_bytes())
        .collect();
    let messages: Vec<&[u8]> = messages.iter().map(|one| &one[..]).collect();
    let answers = asking::answers_of_the_server(folder.path(), &messages);
    assert_eq!(answers.len(), calls.len());
    let is_done = |answer: &Option<Value>| {
        let result = answer.as_ref().map(|one| &one["result"]);
        result.is_some_and(|result| result.is_object() && result["isError"] != true)
    };
    let done: BTreeSet<&str> = calls
        .iter()
        .zip(&answers)
        .filter(|(_, answer)| is_done(answer))
        .filter_map(|(call, _)| call["name"].as_str())
        .collect();
    assert_eq!(done.len(), 10, "{done:?}");
}

/// The same case is the same bytes, and another one is not.
#[test]
fn a_case_can_be_repeated() {
    let (seeds, again) = (Seeds::new(), Seeds::new());
    for target in &ALL {
        let make =
            |seeds, seed, case| (target.make)(&mut Chance::of(seed, target.name, case), seeds);
        assert!(
            make(&seeds, 5, 77) == make(&again, 5, 77),
            "{}",
            target.name
        );
        assert!(
            make(&seeds, 5, 77) != make(&seeds, 5, 78),
            "{}",
            target.name
        );
        assert!(
            make(&seeds, 5, 77) != make(&seeds, 6, 77),
            "{}",
            target.name
        );
    }
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|text| !text.is_empty())
}

#[test]
#[ignore = "for as long as it is told"]
fn many() {
    let seed = setting("TRASLUZ_HOSTILE_SEED").map_or(SEED, |text| text.parse().expect("a seed"));
    let cases = setting("TRASLUZ_HOSTILE_CASES").unwrap_or_else(|| {
        let ten = ALL
            .iter()
            .map(|one| format!("{}:{}", one.name, 10 * one.few));
        ten.collect::<Vec<_>>().join(",")
    });
    let mut wrong = 0;
    for part in cases.split(',') {
        let (name, count) = part.split_once(':').expect("a target and how many");
        let shown = work::try_all(named(name), seed, 0..count.parse().expect("how many"));
        let ((mb, large), (ms, slow)) = (shown.highest, shown.slowest);
        println!(
            "{part}, seed {seed}: {} wrong; at most {mb} MB ({large}) and {ms} ms ({slow})",
            shown.wrong.len()
        );
        for (case, what) in &shown.wrong {
            println!("  {name}:{seed}:{case} {what}");
        }
        wrong += shown.wrong.len();
    }
    assert_eq!(wrong, 0);
}

/// Leaves the files of a case in `target/hostile`, and tries it.
#[test]
#[ignore = "for a case that is known"]
fn one() {
    let case = setting("TRASLUZ_HOSTILE_CASE").expect("TRASLUZ_HOSTILE_CASE=target:seed:number");
    let words: Vec<&str> = case.split(':').collect();
    let [name, seed, number] = words[..] else {
        panic!("{case}");
    };
    let [seed, number] = [seed, number].map(|text| text.parse().expect("a number"));
    let files = (named(name).make)(&mut Chance::of(seed, name, number), &Seeds::new());
    let folder = PathBuf::from("target/hostile").join(case.replace(':', "-"));
    for (at, (name, bytes)) in files.iter().enumerate() {
        std::fs::create_dir_all(&folder).expect("a folder");
        let name = name.replace(|ch: char| !ch.is_ascii_alphanumeric() && ch != '.', "_");
        std::fs::write(folder.join(format!("{at:02}-{name}")), bytes).expect("a file");
    }
    println!("{} files in {}", files.len(), folder.display());
    let shown = work::try_all(named(name), seed, number..number + 1);
    let ((mb, _), (ms, _)) = (shown.highest, shown.slowest);
    assert!(shown.wrong.is_empty(), "{:?}", shown.wrong);
    println!("nothing wrong: {mb} MB, {ms} ms");
}
