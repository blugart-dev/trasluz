//! Why `trasluz pet-volume` gives no number, in every language, and with the
//! folder of a PET that is not alone.

mod common;

use std::collections::BTreeSet;

use common::cli::{dir_arg, trasluz};
use common::facts::*;
use common::pet::*;
use common::viewer::{STUDY, image};
use common::*;

fn said(dir: &TempDir, series: usize, lang: &str, ball: &[&str]) -> (Option<i32>, String) {
    let (folder, uid) = (dir_arg(dir.path()), format!("{STUDY}.{series}"));
    let args = ["pet-volume", &folder, "--series", &uid, "--lang", lang];
    let args: Vec<String> = args.iter().chain(ball).map(|arg| arg.to_string()).collect();
    let output = trasluz(&args);
    let words = String::from_utf8(output.stderr).unwrap();
    (output.status.code(), words)
}

#[test]
fn every_reason_is_said_in_every_language() {
    let dir = TempDir::new("pet-volume-words");
    // With a slice missing, and one of a dose that is not known.
    write(&dir, 1, |spec, slice| {
        if slice == 9 {
            spec.series_uid.clear();
        }
    });
    write(&dir, 2, |spec, slice| {
        let mut plain = image("2", slice);
        std::mem::swap(&mut spec.extra_elements, &mut plain.extra_elements);
        let dose = Dose { dose: "", ..USUAL };
        dosed(spec, slice, &dose);
    });
    write(&dir, 3, |spec, slice| {
        let mut plain = image("3", slice);
        std::mem::swap(&mut spec.extra_elements, &mut plain.extra_elements);
        spec.modality = "MR".to_string();
    });
    for (series, ball) in [
        (1, &["--voxel", "0,0,0", "--radius", "20"][..]),
        (1, &["--voxel", "10,9,8", "--radius", "12"]),
        (1, &["--point", "-20.1,-12.4,109.9", "--radius", "0.1"]),
        (
            1,
            &["--voxel", "10,9,5", "--radius", "5", "--suv", "1234.5"],
        ),
        (2, &["--voxel", "10,9,5", "--radius", "5"]),
        (3, &["--voxel", "10,9,5", "--radius", "5"]),
    ] {
        let mut all = BTreeSet::new();
        for lang in ["en", "es", "fr", "de", "pt", "it"] {
            let (code, words) = said(&dir, series, lang, ball);
            assert_eq!(code, Some(1), "{series}, {ball:?}, {lang}: {words}");
            if ball.contains(&"--suv") {
                let number = if lang == "en" { "1234.50" } else { "1234,50" };
                assert!(words.contains(number), "{lang}: {words}");
            }
            assert!(all.insert(words.clone()), "{ball:?}, {lang}: {words}");
        }
    }
}
