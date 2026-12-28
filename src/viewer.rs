//! The viewer: a page with every image of a copy, for the browser of this
//! computer. Not a medical device, and not enough for a diagnosis.
//!
//! It is a small web server that only this computer can reach, at an address
//! with a secret that changes every time. It writes nothing on disk and ends
//! when the person closes it or stops looking.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crate::doctor::{Checked, DoctorOptions, Language, check_path, render_live_report};
use crate::error::Error;

mod choices;
mod crowd;
mod cuts;
mod fusion;
mod http;
mod images;
mod measure;
mod overall;
mod page;
mod parts;
mod places;
mod scripts;
mod sides;
mod solid;
mod token;
mod uptake;
mod voi;

use crowd::{Crowd, Guest};
use http::{Answer, Refusal};
use images::Images;
pub(crate) use measure::{Asked, Measured, Meter, Refusal as Unmeasured};
use parts::Parts;
use places::Places;
pub(crate) use voi::{MOST_RADIUS, Rule};

/// Without news of the page for this long, nobody is looking. Browsers slow
/// hidden pages down to one message a minute.
const IDLE: Duration = Duration::from_secs(180);
/// How often it looks whether to end.
const TICK: Duration = Duration::from_millis(200);
/// Time to say what is wanted.
const ASKING: Duration = Duration::from_secs(5);
/// Time without taking any of the answer.
const TAKING: Duration = Duration::from_secs(5);

/// A copy, checked and ready to be seen.
#[derive(Debug)]
pub struct Viewer {
    listener: TcpListener,
    /// The only `Host` of its requests: the browser gives another one to a
    /// page that has made its own name point here.
    host: String,
    address: String,
    token: String,
    idle_ticks: u32,
    images: Images,
    page: String,
    style: String,
    report: String,
}

/// What its threads share while it is open.
#[derive(Default)]
struct State {
    stopping: AtomicBool,
    /// Ticks since the page last asked for something. The time that the
    /// computer is asleep has none.
    quiet: AtomicU32,
    crowd: Crowd,
}

impl Viewer {
    /// Checks the copy as `trasluz doctor` does.
    pub fn open(path: &Path, options: &DoctorOptions) -> Result<Self, Error> {
        Self::of(check_path(path, options)?, options.lang)
    }

    pub(crate) fn of(checked: Checked, lang: Language) -> Result<Self, Error> {
        let token = token::new()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let host = listener.local_addr()?.to_string();
        let places = Places::new(&checked.report, &checked.albums);
        Ok(Self {
            address: format!("http://{host}/{token}/"),
            listener,
            host,
            token,
            idle_ticks: 0,
            page: page::html(&checked.report, &checked.albums, &places, lang),
            report: render_live_report(&checked.report),
            style: Parts::style(include_str!("viewer/viewer.css")),
            images: Images::new(checked, places),
        }
        .idle_after(IDLE))
    }

    /// For the browser. Whoever has it can see the images.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Ends after this long without news of the page.
    pub fn idle_after(mut self, idle: Duration) -> Self {
        let ticks = idle.as_millis().div_ceil(TICK.as_millis());
        self.idle_ticks = u32::try_from(ticks).unwrap_or(u32::MAX);
        self
    }

    /// Answers until the person closes it or stops looking.
    pub fn serve(self) {
        let state = State::default();
        std::thread::scope(|scope| {
            let watch = std::thread::Builder::new().spawn_scoped(scope, || self.watch(&state));
            if watch.is_err() {
                // It could never end.
                return;
            }
            while !state.stopping.load(Ordering::SeqCst) {
                let Ok((stream, _)) = self.listener.accept() else {
                    // Too many open files, or one that has already gone.
                    std::thread::sleep(TICK);
                    continue;
                };
                let (viewer, state) = (&self, &state);
                let Some(mut guest) = state.crowd.enter(stream) else {
                    continue;
                };
                // Whoever asked may have gone, or there may be no more
                // threads; the rest go on.
                let attend = move || viewer.attend(&mut guest, state);
                let _ = std::thread::Builder::new().spawn_scoped(scope, attend);
            }
        });
    }

    /// Waits until it has to end, and wakes up who waits for connections.
    fn watch(&self, state: &State) {
        while !state.stopping.load(Ordering::SeqCst) {
            std::thread::sleep(TICK);
            if state.quiet.fetch_add(1, Ordering::SeqCst) >= self.idle_ticks {
                state.stopping.store(true, Ordering::SeqCst);
            }
        }
        if let Ok(address) = self.listener.local_addr() {
            until_done(|| TcpStream::connect(address));
        }
    }

    fn attend(&self, guest: &mut Guest<'_>, state: &State) -> io::Result<()> {
        let stream = &*Arc::clone(&guest.stream);
        let own = matches!(stream.peer_addr()?, SocketAddr::V4(peer) if peer.ip().is_loopback());
        if !own {
            return Ok(());
        }
        stream.set_write_timeout(Some(TAKING))?;
        guest.is_heard();
        let head = match read_head(stream, state)? {
            Some(head) => head,
            None => return Ok(()),
        };
        let answer = head
            .and_then(|head| http::route(&head, &self.host, &self.token))
            .and_then(|route| {
                guest.is_known();
                state.quiet.store(0, Ordering::SeqCst);
                self.answer(&route, stream, state)
            });
        match answer {
            Ok(sent) => sent,
            Err(refusal) => {
                Answer::refusal(refusal).send(stream)?;
                drain(stream)
            }
        }
    }

    /// Sends what is at `route`.
    fn answer(
        &self,
        route: &str,
        stream: &TcpStream,
        state: &State,
    ) -> Result<io::Result<()>, Refusal> {
        let answer = match route {
            "" => Answer::page(self.page.as_bytes()),
            "report" => Answer::report(self.report.as_bytes()),
            "viewer.css" => Answer::style(self.style.as_bytes()),
            "alive" => Answer::nothing(),
            "rest" => {
                self.images.rest();
                Answer::nothing()
            }
            "close" => {
                state.stopping.store(true, Ordering::SeqCst);
                Answer::nothing()
            }
            _ => {
                if let Some(script) = scripts::named(route) {
                    return Ok(Answer::script(script.as_bytes()).send(stream));
                }
                if let Some(planes) = self.images.planes(route) {
                    return Ok(Answer::data(&planes).send(stream));
                }
                if let Some(ball) = self.images.ball(route) {
                    let said = self.images.uptake(ball).ok_or(Refusal::Unreadable)?;
                    return Ok(Answer::data(&said).send(stream));
                }
                let place = self.images.find(route).ok_or(Refusal::NotFound)?;
                // Held until it has been sent.
                let _permit = Images::room();
                if state.stopping.load(Ordering::SeqCst) {
                    return Ok(Ok(()));
                }
                let picture = self.images.picture(place).ok_or(Refusal::Unreadable)?;
                return Ok(Answer::data(&picture).send(stream));
            }
        };
        Ok(answer.send(stream))
    }
}

/// Tries again as long as it fails: the system may have no ports left for a while.
fn until_done<T>(mut attempt: impl FnMut() -> io::Result<T>) {
    while attempt().is_err() {
        std::thread::sleep(TICK);
    }
}

/// The head of a request, or why it is not read. Nothing if nobody spoke, was
/// too slow, or it is time to end.
fn read_head(
    mut stream: &TcpStream,
    state: &State,
) -> io::Result<Option<Result<Vec<u8>, Refusal>>> {
    stream.set_read_timeout(Some(TICK))?;
    let start = Instant::now();
    let mut head = Vec::new();
    let mut piece = [0u8; 4096];
    loop {
        match stream.read(&mut piece) {
            Ok(0) if head.is_empty() => return Ok(None),
            Ok(0) => return Ok(Some(Err(Refusal::Malformed))),
            Ok(size) => {
                // The end may be split between two pieces.
                let from = head.len().saturating_sub(3);
                head.extend_from_slice(&piece[..size]);
                let end = head[from..].windows(4).position(|four| four == b"\r\n\r\n");
                if let Some(end) = end {
                    head.truncate(from + end);
                    return Ok(Some(Ok(head)));
                }
                if head.len() > http::MAX_HEAD {
                    return Ok(Some(Err(Refusal::TooLong)));
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
        if state.stopping.load(Ordering::SeqCst) || start.elapsed() > ASKING {
            return Ok(None);
        }
    }
}

/// Reads a little of what was left: closing with something unread makes some
/// systems throw away the answer.
fn drain(mut stream: &TcpStream) -> io::Result<()> {
    stream.shutdown(Shutdown::Write)?;
    let mut piece = [0u8; 4096];
    for _ in 0..16 {
        if stream.read(&mut piece)? == 0 {
            break;
        }
    }
    Ok(())
}

impl Answer<'_> {
    fn send(self, mut stream: &TcpStream) -> io::Result<()> {
        stream.write_all(self.head().as_bytes())?;
        // Windows takes a piece of any size at once and keeps it, even if nobody
        // reads it: in small ones, it waits.
        for piece in self.body().chunks(64 * 1024) {
            stream.write_all(piece)?;
        }
        stream.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without a free port for a moment, it would have waited for ever.
    #[test]
    fn it_ends_even_if_it_cannot_wake_itself_up_at_first() {
        let mut tries = 0;
        until_done(|| {
            tries += 1;
            match tries {
                1 | 2 => Err(io::Error::from(io::ErrorKind::AddrInUse)),
                _ => Ok(()),
            }
        });
        assert_eq!(tries, 3);
    }
}
