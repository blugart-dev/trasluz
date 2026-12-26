//! Who is connected. Any program of this computer can connect, but only the
//! page knows the secret: those that have not said it make room for others.

use std::collections::VecDeque;
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Browsers open six at most.
const MOST: usize = 32;
/// Those that have been sent away take a moment to go.
const MOST_WITH_LEAVING: usize = 3 * MOST;
/// Nobody is sent away until it has been listened to for this long. A browser
/// speaks as soon as it connects, but a busy computer may take longer than this
/// to begin to listen.
const COURTESY: Duration = Duration::from_millis(50);

#[derive(Default)]
pub(super) struct Crowd {
    inside: Mutex<Inside>,
    left: Condvar,
}

#[derive(Default)]
struct Inside {
    /// Everybody, also those that are leaving.
    all: usize,
    /// Those that have said the secret.
    known: usize,
    /// Those that have not, the oldest first.
    strangers: VecDeque<Stranger>,
    next: u64,
}

struct Stranger {
    number: u64,
    /// Since when it is listened to.
    since: Option<Instant>,
    stream: Arc<TcpStream>,
}

/// Somebody connected, until this is forgotten.
pub(super) struct Guest<'a> {
    crowd: &'a Crowd,
    number: u64,
    known: bool,
    pub(super) stream: Arc<TcpStream>,
}

impl Crowd {
    fn lock(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets one in. If it is full, the stranger listened to for longest goes
    /// out, once it has had time to say the secret; if there are none, the new one does not
    /// enter.
    pub(super) fn enter(&self, stream: TcpStream) -> Option<Guest<'_>> {
        let stream = Arc::new(stream);
        let mut inside = self.lock();
        loop {
            let mut wait = COURTESY;
            if inside.known + inside.strangers.len() >= MOST {
                inside.strangers.front()?;
                let heard = inside.strangers.iter();
                let heard = heard.filter_map(|one| Some((one.since?, one.number)));
                if let Some((since, number)) = heard.min() {
                    wait = COURTESY.saturating_sub(since.elapsed());
                    if wait.is_zero() {
                        inside.send_away(number);
                        continue;
                    }
                }
            } else if inside.all < MOST_WITH_LEAVING {
                break;
            }
            let woken = self.left.wait_timeout(inside, wait);
            inside = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
        let number = inside.next;
        inside.next += 1;
        inside.all += 1;
        inside.strangers.push_back(Stranger {
            number,
            since: None,
            stream: Arc::clone(&stream),
        });
        Some(Guest {
            crowd: self,
            number,
            known: false,
            stream,
        })
    }
}

impl Inside {
    fn send_away(&mut self, number: u64) {
        if let Some(one) = self.strangers.iter().find(|one| one.number == number) {
            // Whoever is reading from it finds the end. It may have gone.
            let _ = one.stream.shutdown(Shutdown::Both);
        }
        self.forget(number);
    }

    /// Whether it was still there.
    fn forget(&mut self, number: u64) -> bool {
        let before = self.strangers.len();
        self.strangers.retain(|other| other.number != number);
        self.strangers.len() < before
    }
}

impl Guest<'_> {
    /// Somebody has begun to listen to it.
    pub(super) fn is_heard(&self) {
        let mut inside = self.crowd.lock();
        let mut strangers = inside.strangers.iter_mut();
        if let Some(own) = strangers.find(|one| one.number == self.number) {
            own.since = Some(Instant::now());
        }
    }

    /// It has said the secret: from now on it is not sent away.
    pub(super) fn is_known(&mut self) {
        let mut inside = self.crowd.lock();
        if inside.forget(self.number) {
            inside.known += 1;
            self.known = true;
        }
    }
}

impl Drop for Guest<'_> {
    fn drop(&mut self) {
        let mut inside = self.crowd.lock();
        inside.forget(self.number);
        inside.known -= usize::from(self.known);
        inside.all -= 1;
        self.crowd.left.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Read};
    use std::net::{Ipv4Addr, TcpListener};

    use super::*;

    /// A busy computer may take longer than the courtesy to begin to listen.
    #[test]
    fn nobody_is_sent_away_before_being_heard() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let connect = || {
            let outside = TcpStream::connect(address).unwrap();
            outside.set_nonblocking(true).unwrap();
            (outside, listener.accept().unwrap().0)
        };
        let crowd = Crowd::default();
        let (mut outside, mut guests) = (Vec::new(), Vec::new());
        for _ in 0..MOST {
            let (one, stream) = connect();
            outside.push(one);
            guests.push(crowd.enter(stream).unwrap());
        }
        let (_last, stream) = connect();
        std::thread::scope(|scope| {
            let entering = scope.spawn(|| crowd.enter(stream).is_some());
            std::thread::sleep(4 * COURTESY);
            for one in &mut outside {
                let still = one.read(&mut [0]).map_err(|error| error.kind());
                assert_eq!(still, Err(ErrorKind::WouldBlock));
            }
            assert!(!entering.is_finished());
            // Heard late, it is still in time to say the secret.
            guests[0].is_heard();
            guests[0].is_known();
            assert!(guests[0].known);
            // The next one is heard and says nothing.
            guests[1].is_heard();
            assert!(entering.join().unwrap());
        });
        guests[1].is_known();
        assert!(!guests[1].known);
    }
}
