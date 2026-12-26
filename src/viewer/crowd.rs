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
/// Nobody is sent away before this. A browser speaks as soon as it connects.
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
    since: Instant,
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

    /// Lets one in. If it is full, the oldest stranger goes out, once it has
    /// had time to say the secret; if there are none, the new one does not
    /// enter.
    pub(super) fn enter(&self, stream: TcpStream) -> Option<Guest<'_>> {
        let stream = Arc::new(stream);
        let mut inside = self.lock();
        loop {
            let mut wait = COURTESY;
            if inside.known + inside.strangers.len() >= MOST {
                let oldest = inside.strangers.front()?;
                wait = COURTESY.saturating_sub(oldest.since.elapsed());
                if wait.is_zero() {
                    // Whoever is reading from it finds the end. It may have gone.
                    let _ = oldest.stream.shutdown(Shutdown::Both);
                    inside.strangers.pop_front();
                    continue;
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
            since: Instant::now(),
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
    /// Whether it was still there.
    fn forget(&mut self, number: u64) -> bool {
        let before = self.strangers.len();
        self.strangers.retain(|other| other.number != number);
        self.strangers.len() < before
    }
}

impl Guest<'_> {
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
