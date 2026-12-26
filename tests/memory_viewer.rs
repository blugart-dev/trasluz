//! The viewer takes little memory, however many images are asked for at once.
//! Without its limit this only fails when optimised (`cargo test --release`,
//! 384 MB): otherwise it does not prepare them as fast as they are sent.

mod common;
#[path = "common/counting.rs"]
mod counting;

use std::io::Write;
use std::net::TcpStream;
use std::time::{Duration, Instant};

use common::viewer::{Open, get};
use common::*;
use counting::{MB, alone, within};
use trasluz::doctor::Language;

#[test]
fn images_that_nobody_takes_do_not_pile_up() {
    let _alone = alone();
    let dir = TempDir::new("memory-viewer");
    let mut spec = ImageSpec::new("1.2.3.960", 4096, 4096, Vec::new());
    spec.samples = (0..4096 * 4096).map(|p| p % 4096).collect();
    dir.write("IM0", &image_bytes(&spec));
    drop(spec);
    let open = Open::new(dir.path(), Language::En);
    let request = format!(
        "GET /{}/i/1/0 HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
        open.token, open.port
    );
    // Each one is 32 MB: two being sent, the file, and one being prepared.
    within(250 * MB, "ten that do not read", || {
        let silent: Vec<TcpStream> = (0..10)
            .map(|_| {
                let mut stream = TcpStream::connect(("127.0.0.1", open.port)).unwrap();
                stream.write_all(request.as_bytes()).unwrap();
                stream
            })
            .collect();
        std::thread::sleep(Duration::from_secs(3));
        // The rest of the page does not wait for them.
        let start = Instant::now();
        assert_eq!(get(open.port, &open.token, "alive").status, 204);
        assert!(start.elapsed() < Duration::from_secs(1));
        drop(silent);
    });
    // Nor does the end: those that still waited are forgotten.
    let start = Instant::now();
    drop(open);
    assert!(start.elapsed() < Duration::from_secs(20));
}
