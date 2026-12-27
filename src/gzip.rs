//! Writes a gzip file (RFC 1952), compressed here (`gzip/squeeze.rs`).
//!
//! What comes in is cut in pieces of 1 MiB. Each one is compressed on its own,
//! several at a time, and ends at a whole byte: put one after another they are
//! one stream, as any program reads it. The cuts do not depend on how many
//! threads there are, so the file does not either.

use std::io::{self, Write};
use std::thread;

use crate::crc::add_to_crc;

mod squeeze;

const PIECE: usize = 1 << 20;
const MOST_THREADS: usize = 8;
/// Of deflate, with no name of a file, no date and no system.
const HEADER: [u8; 10] = [0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 255];
/// The last block, with nothing in it.
const LAST_BLOCK: [u8; 2] = [3, 0];

pub(crate) struct Gzip<W> {
    out: W,
    /// Not compressed yet, and how much there may be of it: whole pieces.
    held: Vec<u8>,
    most: usize,
    crc: u32,
    size: u64,
}

impl<W: Write> Gzip<W> {
    pub(crate) fn new(out: W) -> io::Result<Self> {
        let threads = thread::available_parallelism().map_or(1, usize::from);
        Self::with_threads(out, threads.min(MOST_THREADS))
    }

    fn with_threads(mut out: W, threads: usize) -> io::Result<Self> {
        out.write_all(&HEADER)?;
        Ok(Self {
            out,
            held: Vec::new(),
            most: threads * PIECE,
            crc: u32::MAX,
            size: 0,
        })
    }

    fn squeeze(&mut self) -> io::Result<()> {
        let pieces: Vec<Vec<u8>> = thread::scope(|scope| {
            let mut pieces = self.held.chunks(PIECE);
            let first = pieces.next();
            let others: Vec<_> = pieces
                .map(|piece| scope.spawn(move || squeeze::squeeze(piece)))
                .collect();
            (first.map(squeeze::squeeze).into_iter())
                .chain(others.into_iter().map(|one| one.join().expect("a piece")))
                .collect()
        });
        self.held.clear();
        (pieces.iter()).try_for_each(|piece| self.out.write_all(piece))
    }

    /// Without this the file is not whole.
    pub(crate) fn finish(mut self) -> io::Result<()> {
        self.squeeze()?;
        self.out.write_all(&LAST_BLOCK)?;
        self.out.write_all(&(!self.crc).to_le_bytes())?;
        // Of a larger one, the format only says the last 32 bits.
        self.out.write_all(&(self.size as u32).to_le_bytes())?;
        self.out.flush()
    }
}

impl<W: Write> Write for Gzip<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.held.len() == self.most {
            self.squeeze()?;
        }
        let taken = &bytes[..bytes.len().min(self.most - self.held.len())];
        self.held.extend_from_slice(taken);
        self.crc = add_to_crc(self.crc, taken);
        self.size += taken.len() as u64;
        Ok(taken.len())
    }

    /// What is held waits for the rest of its piece.
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crc::crc32;
    use crate::dicom::inflate_raw;

    fn packed(data: &[u8], threads: usize, at_a_time: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut gzip = Gzip::with_threads(&mut out, threads).unwrap();
        for part in data.chunks(at_a_time) {
            gzip.write_all(part).unwrap();
        }
        gzip.finish().unwrap();
        out
    }

    #[test]
    fn the_file_is_the_same_with_any_number_of_threads() {
        // Neither noise nor all alike, and more than three pieces.
        let mut state = 7u32;
        let data: Vec<u8> = (0..3 * PIECE + 12_345)
            .map(|at| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (at / 5000) as u8 ^ (state >> 29) as u8
            })
            .collect();
        let one = packed(&data, 1, 1000);
        for (threads, at_a_time) in [(2, 77_777), (3, data.len()), (8, 1000)] {
            assert!(packed(&data, threads, at_a_time) == one, "{threads}");
        }
        assert!(one.len() < data.len() * 2 / 3, "{}", one.len());
        let (head, rest) = one.split_at(HEADER.len());
        let (body, end) = rest.split_at(rest.len() - 8);
        assert_eq!(head, HEADER);
        assert!(inflate_raw(body, data.len()).unwrap() == data);
        assert_eq!(end[..4], crc32(&data).to_le_bytes());
        assert_eq!(end[4..], (data.len() as u32).to_le_bytes());
    }

    #[test]
    fn nothing_is_also_a_file() {
        let empty = packed(&[], 2, 1);
        assert_eq!(empty[..10], HEADER);
        assert_eq!(empty[empty.len() - 8..], [0; 8]);
        let body = &empty[10..empty.len() - 8];
        assert!(inflate_raw(body, 0).unwrap().is_empty());
    }

    #[test]
    fn a_disc_that_fills_up_is_an_error() {
        struct Full(usize);
        impl Write for Full {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0 = (self.0.checked_sub(bytes.len())).ok_or(io::ErrorKind::StorageFull)?;
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let whole = |room: usize| {
            let mut gzip = Gzip::with_threads(Full(room), 2)?;
            gzip.write_all(&[5; 3 * PIECE])?;
            gzip.finish()
        };
        assert!(whole(1 << 20).is_ok());
        for room in [0, 10, 100, 1000] {
            let error = whole(room).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::StorageFull, "{room}");
        }
    }
}
