//! What the decoder learns as it goes: the contexts of JPEG-LS, and how the next
//! sample is guessed.

use super::jls_error;
use crate::error::Error;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct LseParameters {
    pub(super) maxval: Option<u16>,
    pub(super) t1: Option<u16>,
    pub(super) t2: Option<u16>,
    pub(super) t3: Option<u16>,
    pub(super) reset: Option<u16>,
}

pub(super) struct JlsState {
    pub(super) maxval: i32,
    pub(super) near: i32,
    pub(super) twonear: i32,
    pub(super) range: i32,
    pub(super) qbpp: i32,
    pub(super) limit: i32,
    pub(super) reset: i32,
    pub(super) thresholds: [i32; 3],
    pub(super) a: Vec<i64>,
    pub(super) b: Vec<i64>,
    pub(super) c: Vec<i32>,
    pub(super) n: Vec<i64>,
    pub(super) run_index: usize,
}

fn bit_length(value: i32) -> i32 {
    32 - value.unsigned_abs().leading_zeros() as i32
}

fn iso_clip(value: i32, minimum: i32, maximum: i32) -> i32 {
    if value > maximum || value < minimum {
        minimum
    } else {
        value
    }
}

impl JlsState {
    pub(super) fn new(precision: u8, near: u8, parameters: LseParameters) -> Result<Self, Error> {
        let near = i32::from(near);
        let default_maxval = ((1u32 << precision) - 1) as i32;
        let maxval = match parameters.maxval {
            Some(0) | None => default_maxval,
            Some(value) => i32::from(value),
        };
        if maxval <= 0 || maxval >= (1 << precision) {
            return Err(jls_error(format!(
                "invalid maximum sample value {maxval} for precision {precision}"
            )));
        }
        let twonear = 2 * near + 1;
        let range = (maxval + twonear - 1) / twonear + 1;
        if range < 2 {
            return Err(jls_error(format!(
                "invalid JPEG-LS coding range {range} for MAXVAL={maxval} and NEAR={near}"
            )));
        }
        let mut qbpp = 0i32;
        loop {
            if qbpp >= 31 {
                return Err(jls_error("JPEG-LS coding range is too large"));
            }
            if (1i64 << qbpp) >= i64::from(range) {
                break;
            }
            qbpp += 1;
        }
        let (default_t1, default_t2, default_t3) = if maxval >= 128 {
            let factor = (maxval.min(4095) + 128) >> 8;
            let t1 = iso_clip(factor + 2 + 3 * near, near + 1, maxval);
            let t2 = iso_clip(4 * factor + 3 + 5 * near, t1, maxval);
            let t3 = iso_clip(17 * factor + 4 + 7 * near, t2, maxval);
            (t1, t2, t3)
        } else {
            let factor = 256 / (maxval + 1);
            let t1 = iso_clip(2i32.max(3 / factor + 3 * near), near + 1, maxval);
            let t2 = iso_clip(3i32.max(7 / factor + 5 * near), t1, maxval);
            let t3 = iso_clip(4i32.max(21 / factor + 7 * near), t2, maxval);
            (t1, t2, t3)
        };
        let parameter_or = |value: Option<u16>, default: i32| -> i32 {
            match value {
                Some(0) | None => default,
                Some(value) => i32::from(value),
            }
        };
        let t1 = parameter_or(parameters.t1, default_t1);
        let t2 = parameter_or(parameters.t2, default_t2);
        let t3 = parameter_or(parameters.t3, default_t3);
        let reset = parameter_or(parameters.reset, 64);
        if t1 > t2 || t2 > t3 || t3 > maxval {
            return Err(jls_error(format!(
                "invalid JPEG-LS thresholds T1={t1}, T2={t2}, T3={t3} for MAXVAL={maxval}"
            )));
        }
        if reset > 255.max(maxval) || reset <= 0 {
            return Err(jls_error(format!(
                "invalid JPEG-LS RESET value {reset} for MAXVAL={maxval}"
            )));
        }
        let bpp = bit_length(maxval).max(2);
        let limit = 2 * (bpp + bpp.max(8)) - qbpp;
        if limit <= 0 {
            return Err(jls_error(format!("invalid JPEG-LS Golomb limit {limit}")));
        }
        let initial_a = i64::from(((range + 32) >> 6).max(2));
        Ok(Self {
            maxval,
            near,
            twonear,
            range,
            qbpp,
            limit,
            reset,
            thresholds: [t1, t2, t3],
            a: vec![initial_a; 367],
            b: vec![0; 367],
            c: vec![0; 367],
            n: vec![1; 367],
            run_index: 0,
        })
    }

    pub(super) fn downscale(&mut self, q: usize) {
        if self.n[q] == i64::from(self.reset) {
            self.a[q] >>= 1;
            self.b[q] >>= 1;
            self.n[q] >>= 1;
        }
        self.n[q] += 1;
    }

    pub(super) fn update_regular(&mut self, q: usize, err: i64) -> Result<i64, Error> {
        if err.abs() > 0xFFFF {
            return Err(jls_error("decoded prediction error is out of range"));
        }
        self.a[q] = self.a[q]
            .checked_add(err.abs())
            .ok_or_else(|| jls_error("JPEG-LS state accumulator overflow"))?;
        let scaled = err
            .checked_mul(i64::from(self.twonear))
            .ok_or_else(|| jls_error("JPEG-LS bias accumulator overflow"))?;
        self.b[q] = self.b[q]
            .checked_add(scaled)
            .ok_or_else(|| jls_error("JPEG-LS bias accumulator overflow"))?;
        self.downscale(q);
        if self.b[q] <= -self.n[q] {
            self.b[q] = (self.b[q] + self.n[q]).max(1 - self.n[q]);
            if self.c[q] > -128 {
                self.c[q] -= 1;
            }
        } else if self.b[q] > 0 {
            self.b[q] = (self.b[q] - self.n[q]).min(0);
            if self.c[q] < 127 {
                self.c[q] += 1;
            }
        }
        Ok(scaled)
    }
}

pub(super) fn quantize(thresholds: [i32; 3], near: i32, value: i32) -> i32 {
    let [t1, t2, t3] = thresholds;
    if value == 0 {
        0
    } else if value < 0 {
        if value <= -t3 {
            -4
        } else if value <= -t2 {
            -3
        } else if value <= -t1 {
            -2
        } else if value < -near {
            -1
        } else {
            0
        }
    } else if value <= near {
        0
    } else if value < t1 {
        1
    } else if value < t2 {
        2
    } else if value < t3 {
        3
    } else {
        4
    }
}

pub(super) fn mid_pred(a: i32, b: i32, c: i32) -> i32 {
    if a > b {
        let t = a;
        let a = b;
        let b = t;
        if b > c { if a > c { a } else { c } } else { b }
    } else if b > c {
        if a > c { a } else { c }
    } else {
        b
    }
}
