use super::j2k_error;
use crate::error::Error;

const QE: [u16; 47] = [
    0x5601, 0x3401, 0x1801, 0x0AC1, 0x0521, 0x0221, 0x5601, 0x5401, 0x4801, 0x3801, 0x3001, 0x2401,
    0x1C01, 0x1601, 0x5601, 0x5401, 0x5101, 0x4801, 0x3801, 0x3401, 0x3001, 0x2801, 0x2401, 0x2201,
    0x1C01, 0x1801, 0x1601, 0x1401, 0x1201, 0x1101, 0x0AC1, 0x09C1, 0x08A1, 0x0521, 0x0441, 0x02A1,
    0x0221, 0x0141, 0x0111, 0x0085, 0x0049, 0x0025, 0x0015, 0x0009, 0x0005, 0x0001, 0x5601,
];

const NMPS: [u8; 47] = [
    1, 2, 3, 4, 5, 38, 7, 8, 9, 10, 11, 12, 13, 29, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 45, 46,
];

const NLPS: [u8; 47] = [
    1, 6, 9, 12, 29, 33, 6, 14, 14, 14, 17, 18, 20, 21, 14, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22,
    23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 46,
];

const SWITCH: [bool; 47] = [
    true, false, false, false, false, false, true, false, false, false, false, false, false, false,
    true, false, false, false, false, false, false, false, false, false, false, false, false,
    false, false, false, false, false, false, false, false, false, false, false, false, false,
    false, false, false, false, false, false, false,
];

pub(crate) const CTX_ZC0: usize = 0;
pub(crate) const CTX_SC0: usize = 9;
pub(crate) const CTX_MAG0: usize = 14;
pub(crate) const CTX_AGG: usize = 17;
pub(crate) const CTX_UNI: usize = 18;
pub(crate) const NUM_CONTEXTS: usize = 19;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MqContext {
    pub index: u8,
    pub mps: u8,
}

pub(crate) struct MqDecoder<'a> {
    data: &'a [u8],
    bp: usize,
    c: u32,
    a: u32,
    ct: u32,
    pub contexts: [MqContext; NUM_CONTEXTS],
}

impl<'a> MqDecoder<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        let mut decoder = Self::new_with_contexts(data, Self::initial_contexts());
        let _ = &mut decoder;
        decoder
    }

    pub(crate) fn initial_contexts() -> [MqContext; NUM_CONTEXTS] {
        let mut contexts = [MqContext::default(); NUM_CONTEXTS];
        contexts[CTX_ZC0].index = 4;
        contexts[CTX_AGG].index = 3;
        contexts[CTX_UNI].index = 46;
        contexts
    }

    pub(crate) fn new_with_contexts(data: &'a [u8], contexts: [MqContext; NUM_CONTEXTS]) -> Self {
        let first = data.first().copied().unwrap_or(0xFF);
        let mut decoder = Self {
            data,
            bp: 0,
            c: u32::from(first) << 16,
            a: 0x8000,
            ct: 0,
            contexts,
        };
        decoder.bytein();
        decoder.c <<= 7;
        decoder.ct = decoder.ct.saturating_sub(7);
        decoder
    }

    pub(crate) fn reset_contexts(&mut self) {
        self.contexts = Self::initial_contexts();
    }

    fn bytein(&mut self) {
        let byte = self.data.get(self.bp).copied().unwrap_or(0xFF);
        if byte == 0xFF {
            let next = self.data.get(self.bp + 1).copied().unwrap_or(0xFF);
            if next > 0x8F {
                self.c = self.c.wrapping_add(0xFF00);
                self.ct = 8;
            } else {
                self.bp += 1;
                self.c = self.c.wrapping_add(u32::from(next) << 9);
                self.ct = 7;
            }
        } else {
            self.bp += 1;
            let next = self.data.get(self.bp).copied().unwrap_or(0xFF);
            self.c = self.c.wrapping_add(u32::from(next) << 8);
            self.ct = 8;
        }
    }

    fn renorm(&mut self) {
        loop {
            if self.ct == 0 {
                self.bytein();
            }
            self.a <<= 1;
            self.c <<= 1;
            self.ct -= 1;
            if self.a & 0x8000 != 0 {
                break;
            }
        }
    }

    pub(crate) fn decode(&mut self, context: usize) -> Result<u8, Error> {
        let ctx = self
            .contexts
            .get_mut(context)
            .ok_or_else(|| j2k_error("MQ context index out of range"))?;
        let index = usize::from(ctx.index);
        if index >= QE.len() {
            return Err(j2k_error("MQ context state index out of range"));
        }
        let qe = u32::from(QE[index]);
        let mps = ctx.mps;
        let a = self.a - qe;
        let lower = (self.c >> 16) < qe;
        let decoded;
        if lower {
            if a < qe {
                // Conditional exchange: the lower interval decodes MPS.
                decoded = mps;
                self.a = qe;
                ctx.index = NMPS[index];
            } else {
                decoded = mps ^ 1;
                if SWITCH[index] {
                    ctx.mps ^= 1;
                }
                ctx.index = NLPS[index];
                self.a = qe;
            }
            self.renorm();
        } else {
            self.c = self.c.wrapping_sub(qe << 16);
            if a < qe {
                // Conditional exchange: the upper interval decodes LPS.
                decoded = mps ^ 1;
                if SWITCH[index] {
                    ctx.mps ^= 1;
                }
                ctx.index = NLPS[index];
            } else {
                decoded = mps;
            }
            self.a = a;
            if self.a & 0x8000 == 0 {
                if a >= qe {
                    ctx.index = NMPS[index];
                }
                self.renorm();
            }
        }
        Ok(decoded)
    }
}
