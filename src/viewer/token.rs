//! The secret of the address, from the random numbers of the system.

use std::io;

const BYTES: usize = 16;

#[cfg(unix)]
fn random() -> io::Result<[u8; BYTES]> {
    let mut bytes = [0; BYTES];
    io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut bytes)?;
    Ok(bytes)
}

#[cfg(windows)]
fn random() -> io::Result<[u8; BYTES]> {
    /// Without choosing one algorithm: the one the system prefers.
    const USE_SYSTEM_PREFERRED_RNG: u32 = 2;

    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(
            algorithm: *mut std::ffi::c_void,
            buffer: *mut u8,
            length: u32,
            flags: u32,
        ) -> i32;
    }

    let mut bytes = [0; BYTES];
    // SAFETY: the buffer is ours and as long as said, and with this flag the
    // algorithm must be null.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            BYTES as u32,
            USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status == 0 {
        Ok(bytes)
    } else {
        Err(io::Error::other("no random numbers"))
    }
}

#[cfg(not(any(unix, windows)))]
fn random() -> io::Result<[u8; BYTES]> {
    Err(io::ErrorKind::Unsupported.into())
}

/// 128 bits that nobody can guess, as 32 digits.
pub(super) fn new() -> io::Result<String> {
    Ok(random()?.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_never_the_same_nor_empty() {
        let mut found: Vec<String> = (0..200).map(|_| new().unwrap()).collect();
        assert!(found.iter().all(|token| token.len() == 32));
        found.sort();
        found.dedup();
        assert_eq!(found.len(), 200);
        // Every digit takes many values: no part of it is fixed.
        for at in 0..32 {
            let mut digits: Vec<u8> = found.iter().map(|token| token.as_bytes()[at]).collect();
            digits.sort_unstable();
            digits.dedup();
            assert!(digits.len() > 8, "{at}");
        }
    }
}
