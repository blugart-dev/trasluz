//! Huffman coding as the DCT and the lossless families have it (ITU-T T.81).

use super::stream::Family;
use crate::error::Error;

#[derive(Debug, Clone)]
pub(super) struct HuffmanTable {
    mincode: [i32; 17],
    maxcode: [i32; 17],
    valptr: [usize; 17],
    symbols: Vec<u8>,
    /// 8-bit prefix lookup: (symbol, code length); length 0 means a longer
    /// code (or unused prefix) that takes the bit-by-bit path.
    fast: [(u8, u8); 256],
}

impl HuffmanTable {
    fn new(family: Family, counts: &[u8; 16], symbols: &[u8], is_dc: bool) -> Result<Self, Error> {
        let total: usize = counts.iter().map(|&count| usize::from(count)).sum();
        if total == 0 {
            return Err(family.damaged("bad Huffman table: no symbols declared"));
        }
        if total > 256 {
            return Err(family.damaged("bad Huffman table: more than 256 symbols declared"));
        }
        if symbols.len() < total {
            return Err(
                family.damaged("bad Huffman table: fewer symbols than declared by code counts")
            );
        }
        let mut mincode = [0i32; 17];
        let mut maxcode = [-1i32; 17];
        let mut valptr = [0usize; 17];
        let mut values = Vec::with_capacity(total);
        let mut fast = [(0u8, 0u8); 256];
        let mut code = 0u32;
        let mut index = 0usize;
        for len in 1..=16usize {
            let count = usize::from(counts[len - 1]);
            if count > 0 {
                let end = code
                    .checked_add(count as u32)
                    .ok_or_else(|| family.damaged("bad Huffman table: code space overflow"))?;
                if end > (1u32 << len) {
                    return Err(family.damaged(format!(
                        "bad Huffman table: oversubscribed at code length {len}"
                    )));
                }
                mincode[len] = code as i32;
                maxcode[len] = (end - 1) as i32;
                valptr[len] = index;
                let chunk = symbols
                    .get(index..index + count)
                    .ok_or_else(|| family.damaged("bad Huffman table: truncated symbol list"))?;
                for (offset, &symbol) in chunk.iter().enumerate() {
                    check_symbol(family, symbol, is_dc)?;
                    values.push(symbol);
                    if len <= 8 {
                        let code_value = code + offset as u32;
                        let shift = 8 - len;
                        let start = (code_value as usize) << shift;
                        let end = ((code_value + 1) as usize) << shift;
                        for entry in &mut fast[start..end] {
                            *entry = (symbol, len as u8);
                        }
                    }
                }
                code = end;
                index += count;
            }
            code <<= 1;
        }
        Ok(Self {
            mincode,
            maxcode,
            valptr,
            symbols: values,
            fast,
        })
    }
}

/// Whether a table may give this symbol in a stream of its family. Lossless
/// ones have no use for AC tables, whatever is in them.
fn check_symbol(family: Family, symbol: u8, is_dc: bool) -> Result<(), Error> {
    let allowed = match family {
        Family::Lossless => "lossless difference categories 0..=16",
        _ => "supported category range 0..=15",
    };
    let highest = if family == Family::Lossless { 16 } else { 15 };
    if is_dc && symbol > highest {
        return Err(family.damaged(format!(
            "bad Huffman table: DC symbol {symbol} is outside the {allowed}"
        )));
    }
    let (run, size) = (symbol >> 4, symbol & 0x0F);
    if !is_dc && family != Family::Lossless && size == 0 && run != 0 && run != 15 {
        return Err(family.damaged(format!(
            "bad Huffman table: invalid AC symbol 0x{symbol:02X}"
        )));
    }
    Ok(())
}

/// The tables that a stream has defined so far.
#[derive(Default)]
pub(super) struct HuffmanTables {
    pub(super) dc: [Option<HuffmanTable>; 4],
    pub(super) ac: [Option<HuffmanTable>; 4],
}

impl HuffmanTables {
    /// Takes the tables of a DHT segment.
    pub(super) fn read(&mut self, family: Family, payload: &[u8]) -> Result<(), Error> {
        let mut pos = 0usize;
        while pos < payload.len() {
            let info = payload[pos];
            pos += 1;
            let class = info >> 4;
            let id = info & 0x0F;
            if class > 1 {
                return Err(family.damaged(format!("bad Huffman table: invalid class {class}")));
            }
            if id > 3 {
                return Err(family.damaged(format!("bad Huffman table: invalid table id {id}")));
            }
            let counts_slice = payload
                .get(pos..pos + 16)
                .ok_or_else(|| family.damaged("bad Huffman table: truncated code counts in DHT"))?;
            let mut counts = [0u8; 16];
            counts.copy_from_slice(counts_slice);
            pos += 16;
            let total: usize = counts.iter().map(|&count| usize::from(count)).sum();
            let end = pos
                .checked_add(total)
                .ok_or_else(|| family.damaged("bad Huffman table: symbol count overflow"))?;
            let symbols = payload
                .get(pos..end)
                .ok_or_else(|| family.damaged("bad Huffman table: truncated symbols in DHT"))?;
            pos = end;
            let table = HuffmanTable::new(family, &counts, symbols, class == 0)?;
            let tables = if class == 0 {
                &mut self.dc
            } else {
                &mut self.ac
            };
            tables[usize::from(id)] = Some(table);
        }
        Ok(())
    }
}

/// Reads the coded data of a scan bit by bit.
pub(super) struct BitReader<'a> {
    family: Family,
    data: &'a [u8],
    pos: usize,
    buffer: u64,
    bits: u32,
}

impl<'a> BitReader<'a> {
    pub(super) fn new(family: Family, data: &'a [u8], pos: usize) -> Self {
        Self {
            family,
            data,
            pos,
            buffer: 0,
            bits: 0,
        }
    }

    fn marker_too_soon(&self, marker: u8) -> Error {
        self.family.damaged(format!(
            "unexpected marker FF{marker:02X} in entropy-coded scan {}",
            match self.family {
                Family::Lossless => {
                    "(truncated scan or marker before all samples were decoded)"
                }
                _ => "before all blocks were decoded",
            }
        ))
    }

    #[inline]
    fn load_entropy_byte(&mut self) -> Result<u8, Error> {
        let first = *self
            .data
            .get(self.pos)
            .ok_or_else(|| self.family.damaged("truncated entropy-coded scan"))?;
        if first == 0xFF {
            let second = *self.data.get(self.pos + 1).ok_or_else(|| {
                self.family
                    .damaged("truncated 0xFF escape in entropy-coded scan")
            })?;
            if second == 0x00 {
                self.pos += 2;
                Ok(0xFF)
            } else {
                Err(self.marker_too_soon(second))
            }
        } else {
            self.pos += 1;
            Ok(first)
        }
    }

    #[inline]
    fn ensure_bits(&mut self, needed: u32) -> Result<(), Error> {
        while self.bits < needed {
            let byte = self.load_entropy_byte()?;
            self.buffer = (self.buffer << 8) | u64::from(byte);
            self.bits += 8;
        }
        Ok(())
    }

    /// Load entropy bytes while bits < wanted, stopping cleanly at a marker,
    /// EOF, or truncated escape. Callers that actually need the missing bits
    /// will go through `ensure_bits`/`get_bits` and receive a precise error.
    #[inline]
    fn fill_up_to(&mut self, wanted: u32) {
        while self.bits < wanted {
            let Some(&first) = self.data.get(self.pos) else {
                break;
            };
            let byte = if first == 0xFF {
                let Some(&second) = self.data.get(self.pos + 1) else {
                    break;
                };
                if second != 0x00 {
                    break;
                }
                self.pos += 2;
                0xFF
            } else {
                self.pos += 1;
                first
            };
            self.buffer = (self.buffer << 8) | u64::from(byte);
            self.bits += 8;
        }
    }

    #[inline]
    fn consume_bits(&mut self, count: u32) {
        self.bits -= count;
        if self.bits == 0 {
            self.buffer = 0;
        } else {
            self.buffer &= (1u64 << self.bits) - 1;
        }
    }

    #[inline]
    fn get_bits(&mut self, count: u32) -> Result<u32, Error> {
        if count == 0 {
            return Ok(0);
        }
        self.ensure_bits(count)?;
        let value = (self.buffer >> (self.bits - count)) as u32;
        self.consume_bits(count);
        Ok(value)
    }

    /// Leaves the bits that fill the last byte of a scan and returns where the
    /// next marker is.
    pub(super) fn finish(self) -> usize {
        self.pos
    }

    /// Discard remaining padding bits and read the next marker code at a byte
    /// boundary. Returns the marker code without the 0xFF prefix.
    fn read_marker_at_boundary(&mut self) -> Result<u8, Error> {
        self.buffer = 0;
        self.bits = 0;
        let first = *self.data.get(self.pos).ok_or_else(|| {
            self.family
                .damaged("truncated scan: expected marker, found end of frame")
        })?;
        if first != 0xFF {
            return Err(self.family.damaged(format!(
                "expected marker prefix FF after entropy-coded {}, found {first:02X}",
                match self.family {
                    Family::Lossless => "interval",
                    _ => "scan",
                }
            )));
        }
        self.pos += 1;
        loop {
            let code = *self.data.get(self.pos).ok_or_else(|| {
                self.family
                    .damaged("truncated marker after entropy-coded scan")
            })?;
            self.pos += 1;
            match code {
                0xFF => continue,
                0x00 => return Err(self.family.stuffing_out_of_place()),
                other => return Ok(other),
            }
        }
    }

    /// Goes over the restart marker that comes after interval `number`.
    pub(super) fn restart(&mut self, number: usize) -> Result<(), Error> {
        let marker = self.read_marker_at_boundary()?;
        let expected = 0xD0 + (number % 8) as u8;
        if marker != expected {
            return Err(self.family.damaged(format!(
                "expected restart marker RST{} (FF{expected:02X}) after restart interval, found FF{marker:02X}",
                number % 8
            )));
        }
        Ok(())
    }

    /// Reads the next symbol of a table.
    #[inline]
    pub(super) fn symbol(&mut self, table: &HuffmanTable) -> Result<u8, Error> {
        self.fill_up_to(8);
        if self.bits >= 8 {
            let peek = ((self.buffer >> (self.bits - 8)) & 0xFF) as usize;
            let (symbol, length) = table.fast[peek];
            if length != 0 {
                self.consume_bits(u32::from(length));
                return Ok(symbol);
            }
        }
        let mut code = 0i32;
        for len in 1..=16usize {
            code = (code << 1) | (self.get_bits(1)? as i32);
            let max = table.maxcode[len];
            if max >= 0 && code >= table.mincode[len] && code <= max {
                let offset = (code - table.mincode[len]) as usize;
                let index = table.valptr[len] + offset;
                return table.symbols.get(index).copied().ok_or_else(|| {
                    self.family
                        .damaged("bad Huffman table: lookup index out of range")
                });
            }
        }
        Err(self
            .family
            .damaged("invalid Huffman code in entropy-coded scan"))
    }

    /// Reads a difference of the given category, which is its size in bits.
    #[inline]
    pub(super) fn difference(&mut self, category: u8) -> Result<i32, Error> {
        match category {
            0 => Ok(0),
            1..=15 => {
                let count = u32::from(category);
                let raw = self.get_bits(count)? as i32;
                let threshold = 1i32 << (count - 1);
                if raw < threshold {
                    Ok(raw - ((1i32 << count) - 1))
                } else {
                    Ok(raw)
                }
            }
            // Table H.2, only in lossless streams: no extra bits follow. Modulo
            // 2^16 this is the difference 32,768 (equivalent to -32,768).
            16 => Ok(32_768),
            other => Err(self
                .family
                .damaged(format!("invalid difference category {other}"))),
        }
    }
}
