//! The coded data of a JPEG-LS scan, bit by bit.

use super::jls_error;
use crate::error::Error;

pub(super) struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buffer: u64,
    bits: u32,
}

impl<'a> BitReader<'a> {
    pub(super) fn new(data: &'a [u8], pos: usize) -> Self {
        Self {
            data,
            pos,
            buffer: 0,
            bits: 0,
        }
    }

    /// Load the next JPEG-LS data chunk. An 0xFF byte is followed by a
    /// 7-bit escaped byte with MSB zero; a byte with MSB one starts a marker.
    fn load_chunk(&mut self) -> Result<bool, Error> {
        let first = *self
            .data
            .get(self.pos)
            .ok_or_else(|| jls_error("truncated entropy-coded JPEG-LS scan"))?;
        if first == 0xFF {
            let second = *self
                .data
                .get(self.pos + 1)
                .ok_or_else(|| jls_error("truncated 0xFF escape in JPEG-LS scan"))?;
            if second & 0x80 != 0 {
                return Ok(false);
            }
            self.pos += 2;
            self.buffer = (self.buffer << 8) | 0xFF;
            self.buffer = (self.buffer << 7) | u64::from(second & 0x7F);
            self.bits += 15;
            Ok(true)
        } else {
            self.pos += 1;
            self.buffer = (self.buffer << 8) | u64::from(first);
            self.bits += 8;
            Ok(true)
        }
    }

    fn ensure_bits(&mut self, needed: u32) -> Result<(), Error> {
        if needed > 32 {
            return Err(jls_error("internal error: bit request exceeds 32 bits"));
        }
        while self.bits < needed {
            if !self.load_chunk()? {
                return Err(jls_error(
                    "unexpected marker before all JPEG-LS samples were decoded",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn get_bit(&mut self) -> Result<u8, Error> {
        self.ensure_bits(1)?;
        self.bits -= 1;
        let value = ((self.buffer >> self.bits) & 1) as u8;
        if self.bits == 0 {
            self.buffer = 0;
        } else {
            self.buffer &= (1u64 << self.bits) - 1;
        }
        Ok(value)
    }

    pub(super) fn get_bits(&mut self, count: u32) -> Result<u32, Error> {
        if count == 0 {
            return Ok(0);
        }
        self.ensure_bits(count)?;
        let mask = (1u64 << count) - 1;
        self.bits -= count;
        let value = ((self.buffer >> self.bits) & mask) as u32;
        if self.bits == 0 {
            self.buffer = 0;
        } else {
            self.buffer &= (1u64 << self.bits) - 1;
        }
        Ok(value)
    }

    /// Leaves the bits that fill the last byte of a scan and returns where the
    /// next marker is.
    pub(super) fn finish(self) -> usize {
        self.pos
    }
}

pub(super) fn decode_golomb(
    bits: &mut BitReader<'_>,
    k: i32,
    limit: i32,
    escape_bits: i32,
) -> Result<i64, Error> {
    if !(0..=31).contains(&k) || limit <= 0 || !(1..=31).contains(&escape_bits) {
        return Err(jls_error(format!(
            "invalid Golomb parameters k={k}, limit={limit}, escape_bits={escape_bits}"
        )));
    }
    let mut i = 0i32;
    while i < limit {
        if bits.get_bit()? == 1 {
            break;
        }
        i += 1;
    }
    if i < limit - 1 {
        let remainder = i64::from(bits.get_bits(k as u32)?);
        Ok(remainder + (i64::from(i) << k))
    } else if i == limit - 1 {
        let value = i64::from(bits.get_bits(escape_bits as u32)?);
        Ok(value + 1)
    } else {
        Err(jls_error(
            "invalid Golomb code: zero unary run reached the limit",
        ))
    }
}
