use super::*;
use crate::dicom::jpeg2000::geometry::BandGeometry;
use crate::dicom::jpeg2000::packet::CodeblockPacketState;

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

#[derive(Clone, Copy)]
struct EncCtx {
    index: u8,
    mps: u8,
}

fn initial_contexts() -> [EncCtx; 19] {
    let mut contexts = [EncCtx { index: 0, mps: 0 }; 19];
    contexts[0].index = 4;
    contexts[17].index = 3;
    contexts[18].index = 46;
    contexts
}

struct MqEncoder {
    a: u32,
    c: u32,
    ct: u32,
    buf: Vec<u8>,
    bp: usize,
    contexts: [EncCtx; 19],
}

impl MqEncoder {
    fn new(contexts: [EncCtx; 19]) -> Self {
        Self {
            a: 0x8000,
            c: 0,
            ct: 12,
            buf: vec![0],
            bp: 0,
            contexts,
        }
    }

    fn reset_contexts(&mut self) {
        self.contexts = initial_contexts();
    }

    fn byteout(&mut self) {
        if self.buf[self.bp] == 0xFF {
            self.bp += 1;
            self.buf.push((self.c >> 20) as u8);
            self.c &= 0xFFFFF;
            self.ct = 7;
        } else if self.c & 0x800_0000 == 0 {
            self.bp += 1;
            self.buf.push((self.c >> 19) as u8);
            self.c &= 0x7FFFF;
            self.ct = 8;
        } else {
            self.buf[self.bp] = self.buf[self.bp].wrapping_add(1);
            if self.buf[self.bp] == 0xFF {
                self.c &= 0x7FF_FFFF;
                self.bp += 1;
                self.buf.push((self.c >> 20) as u8);
                self.c &= 0xFFFFF;
                self.ct = 7;
            } else {
                self.bp += 1;
                self.buf.push((self.c >> 19) as u8);
                self.c &= 0x7FFFF;
                self.ct = 8;
            }
        }
    }

    fn renorm(&mut self) {
        loop {
            self.a <<= 1;
            self.c <<= 1;
            self.ct -= 1;
            if self.ct == 0 {
                self.byteout();
            }
            if self.a & 0x8000 != 0 {
                break;
            }
        }
    }

    fn encode(&mut self, context: usize, d: u8) {
        let ctx = &mut self.contexts[context];
        let idx = usize::from(ctx.index);
        let qeval = u32::from(QE[idx]);
        let temp = self.a - qeval;
        if d == ctx.mps {
            if temp & 0x8000 == 0 {
                if temp < qeval {
                    self.a = qeval;
                } else {
                    self.c = self.c.wrapping_add(qeval);
                    self.a = temp;
                }
                ctx.index = NMPS[idx];
                self.renorm();
            } else {
                self.c = self.c.wrapping_add(qeval);
                self.a = temp;
            }
        } else {
            if temp < qeval {
                self.c = self.c.wrapping_add(qeval);
                self.a = temp;
            } else {
                self.a = qeval;
            }
            if SWITCH[idx] {
                ctx.mps ^= 1;
            }
            ctx.index = NLPS[idx];
            self.renorm();
        }
    }

    fn setbits(&mut self) {
        let tempc = self.c.wrapping_add(self.a);
        self.c |= 0xFFFF;
        if self.c >= tempc {
            self.c = self.c.wrapping_sub(0x8000);
        }
    }

    fn flush(mut self) -> (Vec<u8>, [EncCtx; 19]) {
        self.setbits();
        self.c <<= self.ct;
        self.byteout();
        self.c <<= self.ct;
        self.byteout();
        let end = if self.buf[self.bp] != 0xFF {
            self.bp + 1
        } else {
            self.bp
        };
        (self.buf[1..end].to_vec(), self.contexts)
    }
}

struct RawWriter {
    bytes: Vec<u8>,
    current: u8,
    bit_pos: i8,
}

impl RawWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            current: 0,
            bit_pos: -1,
        }
    }

    fn write_bit(&mut self, bit: u8) {
        if self.bit_pos < 0 {
            self.current = 0;
            self.bit_pos = if self.bytes.last().copied() == Some(0xFF) {
                6
            } else {
                7
            };
        }
        if bit != 0 {
            self.current |= 1 << self.bit_pos;
        }
        self.bit_pos -= 1;
        if self.bit_pos < 0 {
            self.bytes.push(self.current);
        }
    }

    fn flush(mut self) -> Vec<u8> {
        if self.bit_pos >= 0 {
            self.bytes.push(self.current);
            self.bit_pos = -1;
        }
        self.bytes
    }
}

enum EncCoder {
    Mq(MqEncoder),
    Raw(RawWriter),
}

#[derive(Clone)]
struct TargetState {
    state: CodeblockState,
    mag: Vec<u32>,
    neg: Vec<bool>,
}

impl TargetState {
    fn new(width: usize, height: usize, values: &[i32], vertical_causal: bool) -> Self {
        let mag: Vec<u32> = values.iter().map(|value| value.unsigned_abs()).collect();
        let neg: Vec<bool> = values.iter().map(|value| *value < 0).collect();
        let mut state = CodeblockState::new(width, height);
        state.vertical_causal = vertical_causal;
        Self { state, mag, neg }
    }
}

fn target_sig_at(target: &TargetState, idx: usize, bp: u32) -> bool {
    (target.mag[idx] >> bp) & 1 != 0
}

fn enc_sign(
    target: &mut TargetState,
    coder: &mut EncCoder,
    raw: bool,
    x: usize,
    y: usize,
    bp: u32,
) {
    let idx = target.state.index(x, y);
    target.state.sig[idx] = true;
    if raw {
        let bit = u8::from(target.neg[idx]);
        if let EncCoder::Raw(writer) = coder {
            writer.write_bit(bit);
        }
    } else {
        let (context, xor) = target.state.sign_context(x, y);
        let bit = u8::from(target.neg[idx]) ^ xor;
        if let EncCoder::Mq(encoder) = coder {
            encoder.encode(context, bit);
        }
    }
    target.state.negative[idx] = target.neg[idx];
    target.state.magnitude[idx] |= 1 << bp;
}

fn enc_sigprop(target: &mut TargetState, coder: &mut EncCoder, raw: bool, bp: u32) {
    let width = target.state.width;
    let height = target.state.height;
    let orient = Orientation::Ll;
    target.state.visited.fill(false);
    for y0 in (0..height).step_by(4) {
        for x in 0..width {
            for y in y0..(y0 + 4).min(height) {
                let idx = target.state.index(x, y);
                if target.state.sig[idx] {
                    continue;
                }
                let (_, _, _, any) = target.state.neighbor_counts(x, y);
                if !any {
                    continue;
                }
                target.state.visited[idx] = true;
                let bit = u8::from(target_sig_at(target, idx, bp));
                let context = target.state.zc_context(orient, x, y);
                if raw {
                    if let EncCoder::Raw(writer) = coder {
                        writer.write_bit(bit);
                    }
                } else if let EncCoder::Mq(encoder) = coder {
                    encoder.encode(context, bit);
                }
                if bit != 0 {
                    enc_sign(target, coder, raw, x, y, bp);
                }
            }
        }
    }
}

fn enc_magref(target: &mut TargetState, coder: &mut EncCoder, raw: bool, bp: u32) {
    let width = target.state.width;
    let height = target.state.height;
    for y0 in (0..height).step_by(4) {
        for x in 0..width {
            for y in y0..(y0 + 4).min(height) {
                let idx = target.state.index(x, y);
                if !target.state.was_sig[idx] {
                    continue;
                }
                let bit = ((target.mag[idx] >> bp) & 1) as u8;
                if raw {
                    if let EncCoder::Raw(writer) = coder {
                        writer.write_bit(bit);
                    }
                } else {
                    let context = target.state.mag_context(x, y);
                    if let EncCoder::Mq(encoder) = coder {
                        encoder.encode(context, bit);
                    }
                }
                target.state.refined[idx] = true;
            }
        }
    }
}

fn enc_cleanup_sample(target: &mut TargetState, coder: &mut EncCoder, bp: u32, x: usize, y: usize) {
    let idx = target.state.index(x, y);
    if target.state.sig[idx] || target.state.visited[idx] {
        return;
    }
    let bit = u8::from(target_sig_at(target, idx, bp));
    let context = target.state.zc_context(Orientation::Ll, x, y);
    if let EncCoder::Mq(encoder) = coder {
        encoder.encode(context, bit);
    }
    if bit != 0 {
        enc_sign(target, coder, false, x, y, bp);
    }
}

fn enc_cleanup(target: &mut TargetState, coder: &mut EncCoder, bp: u32) {
    let width = target.state.width;
    let height = target.state.height;
    for y0 in (0..height).step_by(4) {
        let full_group = y0 + 4 <= height;
        for x in 0..width {
            let mut run_mode = full_group;
            if run_mode {
                for y in y0..y0 + 4 {
                    let idx = target.state.index(x, y);
                    if target.state.sig[idx] || target.state.visited[idx] {
                        run_mode = false;
                        break;
                    }
                    let (_, _, _, any) = target.state.neighbor_counts(x, y);
                    if any {
                        run_mode = false;
                        break;
                    }
                }
            }
            if run_mode {
                let first = (y0..y0 + 4).find(|&y| {
                    let idx = target.state.index(x, y);
                    target_sig_at(target, idx, bp)
                });
                match first {
                    None => {
                        if let EncCoder::Mq(encoder) = coder {
                            encoder.encode(CTX_AGG, 0);
                        }
                    }
                    Some(first_y) => {
                        if let EncCoder::Mq(encoder) = coder {
                            encoder.encode(CTX_AGG, 1);
                            encoder.encode(CTX_UNI, ((first_y - y0) >> 1) as u8);
                            encoder.encode(CTX_UNI, ((first_y - y0) & 1) as u8);
                        }
                        let idx = target.state.index(x, first_y);
                        target.state.sig[idx] = true;
                        let (context, xor) = target.state.sign_context(x, first_y);
                        let bit = u8::from(target.neg[idx]) ^ xor;
                        if let EncCoder::Mq(encoder) = coder {
                            encoder.encode(context, bit);
                        }
                        target.state.negative[idx] = target.neg[idx];
                        target.state.magnitude[idx] |= 1 << bp;
                        for y in first_y + 1..y0 + 4 {
                            enc_cleanup_sample(target, coder, bp, x, y);
                        }
                    }
                }
            } else {
                for y in y0..(y0 + 4).min(height) {
                    enc_cleanup_sample(target, coder, bp, x, y);
                }
            }
        }
    }
}

fn encode_pass(
    target: &mut TargetState,
    coder: &mut EncCoder,
    raw: bool,
    pass_kind: u8,
    bp: u32,
    segsym: bool,
) {
    match pass_kind {
        0 => enc_sigprop(target, coder, raw, bp),
        1 => enc_magref(target, coder, raw, bp),
        2 => enc_cleanup(target, coder, bp),
        _ => unreachable!(),
    }
    if segsym
        && pass_kind == 2
        && let EncCoder::Mq(encoder) = coder
    {
        for bit in [1u8, 0, 1, 0] {
            encoder.encode(CTX_UNI, bit);
        }
    }
}

struct EncodedBlock {
    data: Vec<u8>,
    segment_lengths: Vec<usize>,
    segment_passes: Vec<usize>,
    passes: usize,
}

fn encode_codeblock(
    width: usize,
    height: usize,
    values: &[i32],
    bitplanes: u32,
    style: u8,
) -> EncodedBlock {
    let total_passes = (3 * bitplanes).saturating_sub(2) as usize;
    let lazy = style & 0x01 != 0;
    let reset = style & 0x02 != 0;
    let termall = style & 0x04 != 0;
    let segsym = style & 0x20 != 0;
    let vertical_causal = style & 0x08 != 0;
    let mut target = TargetState::new(width, height, values, vertical_causal);
    let mut data = Vec::new();
    let mut segment_lengths = Vec::new();
    let mut segment_passes = Vec::new();
    let mut contexts = initial_contexts();
    let mut pass_index = 0usize;
    let mut bp = bitplanes - 1;
    let mut pass_kind = 2u8;
    while pass_index < total_passes {
        let passes = if termall {
            1
        } else if !lazy {
            total_passes - pass_index
        } else if pass_index < 10 {
            (10 - pass_index).min(total_passes - pass_index)
        } else if pass_index % 3 == 1 {
            2
        } else {
            1
        };
        let raw = lazy && pass_is_raw(style, pass_index);
        let bytes = if raw {
            let mut coder = EncCoder::Raw(RawWriter::new());
            for _ in 0..passes {
                encode_pass(&mut target, &mut coder, true, pass_kind, bp, segsym);
                pass_index += 1;
                if pass_index < total_passes {
                    if pass_kind == 2 {
                        bp -= 1;
                        target.state.was_sig.copy_from_slice(&target.state.sig);
                        target.state.visited.fill(false);
                        pass_kind = 0;
                    } else if pass_kind == 0 {
                        pass_kind = 1;
                    } else {
                        pass_kind = 2;
                    }
                }
            }
            match coder {
                EncCoder::Raw(writer) => writer.flush(),
                EncCoder::Mq(_) => unreachable!(),
            }
        } else {
            let mut coder = EncCoder::Mq(MqEncoder::new(contexts));
            for _ in 0..passes {
                if reset && let EncCoder::Mq(encoder) = &mut coder {
                    encoder.reset_contexts();
                }
                encode_pass(&mut target, &mut coder, false, pass_kind, bp, segsym);
                pass_index += 1;
                if pass_index < total_passes {
                    if pass_kind == 2 {
                        bp -= 1;
                        target.state.was_sig.copy_from_slice(&target.state.sig);
                        target.state.visited.fill(false);
                        pass_kind = 0;
                    } else if pass_kind == 0 {
                        pass_kind = 1;
                    } else {
                        pass_kind = 2;
                    }
                }
            }
            match coder {
                EncCoder::Mq(encoder) => {
                    let (bytes, next) = encoder.flush();
                    contexts = next;
                    bytes
                }
                EncCoder::Raw(_) => unreachable!(),
            }
        };
        segment_lengths.push(bytes.len());
        segment_passes.push(passes);
        data.extend_from_slice(&bytes);
    }
    EncodedBlock {
        data,
        segment_lengths,
        segment_passes,
        passes: total_passes,
    }
}

fn decode_encoding(
    encoded: &EncodedBlock,
    width: usize,
    height: usize,
    style: u8,
    bitplanes: u32,
) -> Vec<i32> {
    let band = BandGeometry {
        orientation: Orientation::Ll,
        x0: 0,
        y0: 0,
        x1: width as i32,
        y1: height as i32,
        cbw: width as i32,
        cbh: height as i32,
        quant_exp: 0,
        quant_mant: 0,
        numbps: bitplanes,
    };
    let codeblock = CodeblockPacketState {
        x0: 0,
        y0: 0,
        x1: width as i32,
        y1: height as i32,
        band_index: 0,
        included: true,
        zero_bitplanes: 0,
        lblock: 0,
        passes_received: encoded.passes,
        total_passes: encoded.passes,
        data: encoded.data.clone(),
        segment_lengths: encoded.segment_lengths.clone(),
        segment_passes: encoded.segment_passes.clone(),
    };
    decode_codeblock(&band, &codeblock, style)
        .expect("decode encoded block")
        .into_iter()
        .map(|half_units| half_units / 2)
        .collect()
}

fn sample_values(width: usize, height: usize, seed: u32, bitplanes: u32) -> Vec<i32> {
    let mask = (1i32 << bitplanes) - 1;
    let mut values = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let raw = ((x * 13 + y * 7 + seed as usize * 11) as i32) & mask;
            let signed = if (x + y + seed as usize).is_multiple_of(3) {
                -raw
            } else {
                raw
            };
            values.push(signed);
        }
    }
    values
}

#[test]
fn codeblock_styles_roundtrip_with_reference_encoder() {
    for style in [
        0u8, 1, 2, 3, 4, 5, 8, 9, 11, 13, 15, 16, 17, 25, 32, 33, 47, 63,
    ] {
        for seed in 0..20u32 {
            let (width, height) = match seed % 3 {
                0 => (4, 4),
                1 => (5, 7),
                _ => (8, 8),
            };
            for bitplanes in 5..=8u32 {
                let values = sample_values(width, height, seed, bitplanes);
                let encoded = encode_codeblock(width, height, &values, bitplanes, style);
                let decoded = decode_encoding(&encoded, width, height, style, bitplanes);
                assert_eq!(
                    decoded, values,
                    "style={style} seed={seed} size={width}x{height} bp={bitplanes}"
                );
            }
        }
    }
}

#[test]
fn mq_encoder_roundtrips_with_decoder() {
    let bits = [1u8, 0, 1, 1, 0, 0, 1, 0, 1, 0, 1, 1, 1, 0, 0, 1, 0, 1];
    for split in 0..bits.len() {
        let mut encoder = MqEncoder::new(initial_contexts());
        for &bit in &bits[..split.max(1).min(bits.len())] {
            encoder.encode(0, bit);
        }
        let (bytes, _) = encoder.flush();
        let mut decoder = crate::dicom::jpeg2000::mq::MqDecoder::new(&bytes);
        for (index, &bit) in bits[..split.max(1).min(bits.len())].iter().enumerate() {
            let got = decoder.decode(0).expect("decode");
            assert_eq!(got, bit, "split {split} bit {index} bytes {bytes:?}");
        }
    }
}
