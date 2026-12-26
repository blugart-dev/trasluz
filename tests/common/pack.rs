//! A small DEFLATE compressor, for files that expand a thousand times.

/// Raw DEFLATE data in one block with the fixed codes.
pub struct Packer {
    out: Vec<u8>,
    bits: u64,
    count: u32,
    /// Bytes it stands for.
    pub len: usize,
    /// Checksum so far and its table, for a ZIP.
    sum: Option<(u32, [u32; 256])>,
}

impl Default for Packer {
    fn default() -> Self {
        Self::new()
    }
}

impl Packer {
    pub fn new() -> Self {
        let mut packer = Self {
            out: Vec::new(),
            bits: 0,
            count: 0,
            len: 0,
            sum: None,
        };
        // Final block, fixed codes.
        packer.low_first(0b011, 3);
        packer
    }

    pub fn for_zip() -> Self {
        let mut table = [0u32; 256];
        for (index, entry) in table.iter_mut().enumerate() {
            *entry = (0..8).fold(index as u32, |value, _| {
                (value >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(value & 1))
            });
        }
        Self {
            sum: Some((u32::MAX, table)),
            ..Self::new()
        }
    }

    fn low_first(&mut self, value: u64, count: u32) {
        self.bits |= value << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.bits as u8);
            self.bits >>= 8;
            self.count -= 8;
        }
    }

    /// Codes go with their highest bit first.
    fn code(&mut self, value: u32, count: u32) {
        self.low_first(u64::from(value.reverse_bits() >> (32 - count)), count);
    }

    fn sum(&mut self, byte: u8) {
        if let Some((crc, table)) = &mut self.sum {
            let index = (*crc ^ u32::from(byte)) & 0xFF;
            *crc = (*crc >> 8) ^ table[index as usize];
        }
    }

    pub fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        for &byte in bytes {
            match byte {
                0..=143 => self.code(0x30 + u32::from(byte), 8),
                _ => self.code(0x190 + u32::from(byte) - 144, 9),
            }
            self.sum(byte);
        }
        self.len += bytes.len();
        self
    }

    /// `pattern` over and over, about `size` bytes in total: a whole number
    /// of copies of it, which must be shorter than the window.
    pub fn fill(&mut self, pattern: &[u8], size: usize) -> &mut Self {
        // How far back a match goes: a code and some bits.
        let back = pattern.len() as u32 - 1;
        assert!(back < 1 << 15);
        let (code, extra) = match back {
            0..=3 => (back, 0),
            _ => {
                let extra = back.ilog2() - 1;
                (2 * extra + (back >> extra), extra)
            }
        };
        let mut left = size / pattern.len() * pattern.len();
        if left == 0 {
            return self;
        }
        self.bytes(pattern);
        left -= pattern.len();
        let repeated = left / 258 * 258;
        for _ in 0..left / 258 {
            // Length 258, then the distance.
            self.code(0xC5, 8);
            self.code(code, 5);
            self.low_first(u64::from(back & ((1 << extra) - 1)), extra);
        }
        if self.sum.is_some() {
            for at in 0..repeated {
                self.sum(pattern[at % pattern.len()]);
            }
        }
        self.len += repeated;
        let rest: Vec<u8> = (repeated..left)
            .map(|at| pattern[at % pattern.len()])
            .collect();
        self.bytes(&rest)
    }

    pub fn crc32(&self) -> u32 {
        !self.sum.expect("made for a ZIP").0
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.code(0, 7);
        if self.count > 0 {
            self.out.push(self.bits as u8);
        }
        self.out
    }
}
