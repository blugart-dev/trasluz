#![allow(dead_code)]

//! Independent synthetic ITU-T T.87 JPEG-LS encoder for tests.
//! Implements LOCO-I regular and run modes, near-lossless quantization,
//! Golomb-Rice coding with T.87 parameters, and JPEG-LS 0xFF bit escaping.

use super::jpeg::jpeg_segment;

pub struct JlsJpegSpec<'a> {
    pub width: usize,
    pub height: usize,
    pub precision: u8,
    pub near: u8,
    pub samples: &'a [u16],
}

const LOG2_RUN: [u8; 32] = [
    0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 9, 10, 11, 12, 13,
    14, 15,
];

struct BitWriter {
    out: Vec<u8>,
    current: u32,
    count: u32,
    chunk_bits: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            current: 0,
            count: 0,
            chunk_bits: 8,
        }
    }

    fn write_bit(&mut self, bit: u8) {
        self.current = (self.current << 1) | u32::from(bit & 1);
        self.count += 1;
        if self.count == self.chunk_bits {
            let byte = self.current as u8;
            self.out.push(byte);
            self.current = 0;
            self.count = 0;
            self.chunk_bits = if byte == 0xFF { 7 } else { 8 };
        }
    }

    fn write_bits(&mut self, value: u32, count: u8) {
        for shift in (0..count).rev() {
            self.write_bit(((value >> shift) & 1) as u8);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        loop {
            if self.count == 0 {
                if self.chunk_bits == 7 {
                    self.out.push(0x00);
                    self.chunk_bits = 8;
                    continue;
                }
                break;
            }
            let pad = self.chunk_bits - self.count;
            self.current <<= pad;
            self.count = self.chunk_bits;
            let byte = self.current as u8;
            self.out.push(byte);
            self.current = 0;
            self.count = 0;
            self.chunk_bits = if byte == 0xFF { 7 } else { 8 };
        }
        self.out
    }
}

fn iso_clip(value: i32, min: i32, max: i32) -> i32 {
    if value > max || value < min {
        min
    } else {
        value
    }
}

fn quantize(thresholds: [i32; 3], near: i32, value: i32) -> i32 {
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

fn mid_pred(a: i32, b: i32, c: i32) -> i32 {
    let mut values = [a, b, c];
    values.sort_unstable();
    values[1]
}

struct JlsState {
    maxval: i32,
    near: i32,
    twonear: i32,
    range: i32,
    qbpp: i32,
    limit: i32,
    reset: i32,
    thresholds: [i32; 3],
    a: Vec<i32>,
    b: Vec<i32>,
    c: Vec<i32>,
    n: Vec<i32>,
    run_index: usize,
}

impl JlsState {
    fn new(precision: u8, near: u8) -> Self {
        let maxval = ((1u32 << precision) - 1) as i32;
        Self::new_with_maxval(precision, near, maxval)
    }

    fn new_with_maxval(precision: u8, near: u8, maxval: i32) -> Self {
        let bpp = i32::from(precision);
        let near = i32::from(near);
        let twonear = 2 * near + 1;
        let range = (maxval + twonear - 1) / twonear + 1;
        let mut qbpp = 0i32;
        while (1i32 << qbpp) < range {
            qbpp += 1;
        }
        let limit = 2 * (bpp + bpp.max(8)) - qbpp;
        let (t1, t2, t3) = if maxval >= 128 {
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
        let initial_a = ((range + 32) >> 6).max(2);
        Self {
            maxval,
            near,
            twonear,
            range,
            qbpp,
            limit,
            reset: 64,
            thresholds: [t1, t2, t3],
            a: vec![initial_a; 367],
            b: vec![0; 367],
            c: vec![0; 367],
            n: vec![1; 367],
            run_index: 0,
        }
    }

    fn downscale(&mut self, q: usize) {
        if self.n[q] == self.reset {
            self.a[q] >>= 1;
            self.b[q] >>= 1;
            self.n[q] >>= 1;
        }
        self.n[q] += 1;
    }

    fn update_regular(&mut self, q: usize, err: i32) {
        self.a[q] += err.abs();
        self.b[q] += err * self.twonear;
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
    }

    fn golomb(&self, val: i32, k: i32, limit: i32, esc_len: i32, writer: &mut BitWriter) {
        assert!(val >= 0, "negative Golomb value {val}");
        assert!((0..=31).contains(&k));
        assert!(limit >= 1);
        let e = (val >> k) + 1;
        if e < limit {
            for _ in 0..(e - 1) {
                writer.write_bit(0);
            }
            writer.write_bit(1);
            if k > 0 {
                writer.write_bits(val as u32 & ((1u32 << k) - 1), k as u8);
            }
        } else {
            for _ in 0..(limit - 1) {
                writer.write_bit(0);
            }
            writer.write_bit(1);
            writer.write_bits((val - 1) as u32, esc_len as u8);
        }
    }

    fn encode_regular(&mut self, q: usize, err: i32, writer: &mut BitWriter) {
        let mut k = 0i32;
        while (self.n[q] << k) < self.a[q] {
            k += 1;
        }
        let map = usize::from(self.near == 0 && k == 0 && 2 * self.b[q] <= -self.n[q]);
        let mut centered = err;
        if centered < 0 {
            centered += self.range;
        }
        let val = if centered >= (self.range + 1) / 2 {
            centered -= self.range;
            2 * centered.abs() - 1 - map as i32
        } else {
            2 * centered + map as i32
        };
        self.golomb(val, k, self.limit, self.qbpp, writer);
        self.update_regular(q, centered);
    }

    fn encode_runterm(&mut self, ri_type: usize, err: i32, limit_add: i32, writer: &mut BitWriter) {
        let q = 365 + ri_type;
        let mut temp = self.a[q];
        if ri_type == 1 {
            temp += self.n[q] >> 1;
        }
        let mut k = 0i32;
        while (self.n[q] << k) < temp {
            k += 1;
        }
        let map = usize::from(k == 0 && err != 0 && 2 * self.b[q] < self.n[q]);
        let val = if err < 0 {
            -2 * err - 1 - ri_type as i32 + map as i32
        } else {
            2 * err - ri_type as i32 - map as i32
        };
        assert!(val >= 0, "negative run-term Golomb value {val}");
        self.golomb(val, k, self.limit - limit_add - 1, self.qbpp, writer);
        if err < 0 {
            self.b[q] += 1;
        }
        self.a[q] += (val + 1 - ri_type as i32) >> 1;
        self.downscale(q);
    }

    fn encode_run(&mut self, mut run: i32, trail: bool, writer: &mut BitWriter) {
        while run >= (1 << LOG2_RUN[self.run_index]) {
            writer.write_bit(1);
            run -= 1 << LOG2_RUN[self.run_index];
            if self.run_index < 31 {
                self.run_index += 1;
            }
        }
        if !trail && run != 0 {
            writer.write_bit(1);
        } else if trail {
            writer.write_bit(0);
            let bit_count = LOG2_RUN[self.run_index];
            if bit_count > 0 {
                writer.write_bits(run as u32, bit_count);
            }
        }
    }
}

fn encode_line(
    state: &mut JlsState,
    writer: &mut BitWriter,
    prev_row: &mut [i32],
    last2: &mut i32,
    input: &[u16],
) {
    let width = input.len();
    let old_first = prev_row[0];
    let mut x = 0usize;
    let mut ra = prev_row[0];
    let mut rc = *last2;
    while x < width {
        let rb = prev_row[x];
        let rd = if x + 1 >= width {
            prev_row[x]
        } else {
            prev_row[x + 1]
        };
        let d0 = rd - rb;
        let d1 = rb - rc;
        let d2 = rc - ra;
        if d0.abs() <= state.near && d1.abs() <= state.near && d2.abs() <= state.near {
            let run_value = ra;
            let mut run = 0i32;
            while x < width && (i32::from(input[x]) - run_value).abs() <= state.near {
                run += 1;
                prev_row[x] = ra;
                x += 1;
            }
            state.encode_run(run, x < width, writer);
            if x >= width {
                break;
            }
            let rb = prev_row[x];
            let ri_type = usize::from((ra - rb).abs() <= state.near);
            let pred = if ri_type == 1 { ra } else { rb };
            let mut err = i32::from(input[x]) - pred;
            if ri_type == 0 && ra > rb {
                err = -err;
            }
            if state.near > 0 {
                if err > 0 {
                    err = (state.near + err) / state.twonear;
                } else {
                    err = -(state.near - err) / state.twonear;
                }
                if ri_type == 1 || rb >= ra {
                    ra = (pred + err * state.twonear).clamp(0, state.maxval);
                } else {
                    ra = (pred - err * state.twonear).clamp(0, state.maxval);
                }
            } else {
                ra = i32::from(input[x]);
            }
            prev_row[x] = ra;
            if err < 0 {
                err += state.range;
            }
            if err >= (state.range + 1) / 2 {
                err -= state.range;
            }
            let limit_add = i32::from(LOG2_RUN[state.run_index]);
            state.encode_runterm(ri_type, err, limit_add, writer);
            if state.run_index > 0 {
                state.run_index -= 1;
            }
            rc = rb;
            x += 1;
        } else {
            let context = quantize(state.thresholds, state.near, d0) * 81
                + quantize(state.thresholds, state.near, d1) * 9
                + quantize(state.thresholds, state.near, d2);
            let pred = mid_pred(ra, ra + rb - rc, rb);
            let (q, sign, mut err) = if context < 0 {
                let q = (-context) as usize;
                let adjusted = (pred - state.c[q]).clamp(0, state.maxval);
                (q, true, adjusted - i32::from(input[x]))
            } else {
                let q = context as usize;
                let adjusted = (pred + state.c[q]).clamp(0, state.maxval);
                (q, false, i32::from(input[x]) - adjusted)
            };
            let adjusted_pred = if sign {
                (pred - state.c[q]).clamp(0, state.maxval)
            } else {
                (pred + state.c[q]).clamp(0, state.maxval)
            };
            if state.near > 0 {
                if err > 0 {
                    err = (state.near + err) / state.twonear;
                } else {
                    err = -(state.near - err) / state.twonear;
                }
                if !sign {
                    ra = (adjusted_pred + err * state.twonear).clamp(0, state.maxval);
                } else {
                    ra = (adjusted_pred - err * state.twonear).clamp(0, state.maxval);
                }
            } else {
                ra = i32::from(input[x]);
            }
            prev_row[x] = ra;
            state.encode_regular(q, err, writer);
            rc = rb;
            x += 1;
        }
    }
    *last2 = old_first;
}

pub fn encode_jpegls_jpeg(spec: &JlsJpegSpec<'_>) -> Vec<u8> {
    let maxval = (1u32 << spec.precision) - 1;
    encode_jpegls_jpeg_with_maxval_inner(spec, maxval as u16, false)
}

pub fn encode_jpegls_jpeg_with_maxval(spec: &JlsJpegSpec<'_>, maxval: u16) -> Vec<u8> {
    encode_jpegls_jpeg_with_maxval_inner(spec, maxval, true)
}

fn encode_jpegls_jpeg_with_maxval_inner(
    spec: &JlsJpegSpec<'_>,
    maxval: u16,
    emit_lse_maxval: bool,
) -> Vec<u8> {
    let maxval_i = i32::from(maxval);
    assert!(maxval_i > 0 && maxval_i < (1 << spec.precision));
    assert!(spec.width > 0 && spec.height > 0);
    assert!(spec.width <= u16::MAX as usize && spec.height <= u16::MAX as usize);
    assert!((2..=16).contains(&spec.precision));
    assert_eq!(spec.samples.len(), spec.width * spec.height);
    for &sample in spec.samples {
        assert!(u32::from(sample) <= u32::from(maxval));
    }
    let mut state = JlsState::new_with_maxval(spec.precision, spec.near, maxval_i);
    let mut writer = BitWriter::new();
    let mut prev_row = vec![0i32; spec.width];
    let mut last2 = 0i32;
    for y in 0..spec.height {
        let row = &spec.samples[y * spec.width..(y + 1) * spec.width];
        encode_line(&mut state, &mut writer, &mut prev_row, &mut last2, row);
    }

    let mut sof = Vec::with_capacity(9);
    sof.push(spec.precision);
    sof.extend_from_slice(&(spec.height as u16).to_be_bytes());
    sof.extend_from_slice(&(spec.width as u16).to_be_bytes());
    sof.push(1);
    sof.extend_from_slice(&[1, 0x11, 0]);

    let mut out = vec![0xFF, 0xD8];
    out.extend_from_slice(&jpeg_segment(0xF7, &sof));
    if emit_lse_maxval {
        let mut lse = vec![1u8];
        lse.extend_from_slice(&maxval.to_be_bytes());
        lse.extend_from_slice(&[0u8; 8]);
        out.extend_from_slice(&jpeg_segment(0xF8, &lse));
    }
    let sos = [1u8, 1, 0, spec.near, 0, 0];
    out.extend_from_slice(&jpeg_segment(0xDA, &sos));
    out.extend_from_slice(&writer.finish());
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}
