//! Test aid for `tools/oracle`: reads DICOM paths on stdin, decodes each one
//! and writes `<path>.out` (all frames, samples as little-endian `i32`).
//! Prints one `OK`, `ERR <reason>` or `PANIC` line per path, in input order.

use std::io::BufRead;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

fn decode(path: &str) -> String {
    let result = std::panic::catch_unwind(|| -> Result<Vec<u8>, String> {
        let bytes = std::fs::read(path).map_err(|err| err.to_string())?;
        let image = trasluz::dicom::parse_dicom(&bytes).map_err(|err| err.to_string())?;
        Ok(image
            .frames
            .iter()
            .flat_map(|frame| frame.samples.iter())
            .flat_map(|&sample| sample.to_le_bytes())
            .collect())
    });
    match result {
        Ok(Ok(samples)) => match std::fs::write(format!("{path}.out"), samples) {
            Ok(()) => "OK".to_owned(),
            Err(err) => format!("ERR cannot write output: {err}"),
        },
        Ok(Err(reason)) => format!("ERR {}", reason.replace('\n', " ")),
        Err(_) => "PANIC".to_owned(),
    }
}

fn main() {
    let paths: Vec<String> = std::io::stdin()
        .lock()
        .lines()
        .map_while(Result::ok)
        .filter(|line| !line.is_empty())
        .collect();
    let results: Vec<Mutex<String>> = paths.iter().map(|_| Mutex::new(String::new())).collect();
    let next = AtomicUsize::new(0);
    // The decoder already uses threads internally; a few files at a time is
    // enough to keep the machine busy without flooding it.
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = paths.get(index) else { break };
                    *results[index].lock().expect("result slot") = decode(path);
                }
            });
        }
    });
    for result in results {
        println!("{}", result.into_inner().expect("result slot"));
    }
}
