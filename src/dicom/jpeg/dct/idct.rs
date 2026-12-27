//! From the coefficients of a block to its samples.
//!
//! Based in part on the work of the Independent JPEG Group: see its notice in
//! `THIRD-PARTY-LICENSES.txt`.

const CONST_BITS: u32 = 13;
const FIX_0_298631336: i64 = 2446;
const FIX_0_390180644: i64 = 3196;
const FIX_0_541196100: i64 = 4433;
const FIX_0_765366865: i64 = 6270;
const FIX_0_899976223: i64 = 7373;
const FIX_1_175875602: i64 = 9633;
const FIX_1_501321110: i64 = 12299;
const FIX_1_847759065: i64 = 15137;
const FIX_1_961570560: i64 = 16069;
const FIX_2_053119869: i64 = 16819;
const FIX_2_562915447: i64 = 20995;
const FIX_3_072711026: i64 = 25172;

fn descale(value: i64, shift: u32) -> i64 {
    (value + (1i64 << (shift - 1))) >> shift
}

/// The accurate integer Loeffler/Ligtenberg-Moschytz IDCT used by libjpeg's
/// ISLOW implementation. Keeping the same fixed-point constants and
/// rounding gives results within one level of libjpeg on valid coefficients.
fn idct_1d(input: &[i64; 8]) -> [i64; 8] {
    let z2 = input[2];
    let z3 = input[6];
    let z1 = (z2 + z3) * FIX_0_541196100;
    let tmp2 = z1 + z3 * (-FIX_1_847759065);
    let tmp3 = z1 + z2 * FIX_0_765366865;
    let z2 = input[0];
    let z3 = input[4];
    let tmp0 = (z2 + z3) << CONST_BITS;
    let tmp1 = (z2 - z3) << CONST_BITS;
    let tmp10 = tmp0 + tmp3;
    let tmp13 = tmp0 - tmp3;
    let tmp11 = tmp1 + tmp2;
    let tmp12 = tmp1 - tmp2;

    let mut tmp0 = input[7];
    let mut tmp1 = input[5];
    let mut tmp2 = input[3];
    let mut tmp3 = input[1];
    let mut z1 = tmp0 + tmp3;
    let mut z2 = tmp1 + tmp2;
    let mut z3 = tmp0 + tmp2;
    let mut z4 = tmp1 + tmp3;
    let z5 = (z3 + z4) * FIX_1_175875602;
    tmp0 *= FIX_0_298631336;
    tmp1 *= FIX_2_053119869;
    tmp2 *= FIX_3_072711026;
    tmp3 *= FIX_1_501321110;
    z1 *= -FIX_0_899976223;
    z2 *= -FIX_2_562915447;
    z3 *= -FIX_1_961570560;
    z4 *= -FIX_0_390180644;
    z3 += z5;
    z4 += z5;
    tmp0 += z1 + z3;
    tmp1 += z2 + z4;
    tmp2 += z2 + z3;
    tmp3 += z1 + z4;

    [
        tmp10 + tmp3,
        tmp11 + tmp2,
        tmp12 + tmp1,
        tmp13 + tmp0,
        tmp13 - tmp0,
        tmp12 - tmp1,
        tmp11 - tmp2,
        tmp10 - tmp3,
    ]
}

pub(super) fn idct_islow(coef: &[i64; 64], precision: u8) -> [i32; 64] {
    let pass1_bits = if precision <= 8 { 2u32 } else { 1u32 };
    let mut workspace = [0i64; 64];
    for column in 0..8 {
        let mut input = [0i64; 8];
        for row in 0..8 {
            input[row] = coef[row * 8 + column];
        }
        let output = idct_1d(&input);
        for row in 0..8 {
            workspace[row * 8 + column] = descale(output[row], CONST_BITS - pass1_bits);
        }
    }
    let center = 1i64 << (precision - 1);
    let maxval = (1i64 << precision) - 1;
    let final_shift = CONST_BITS + pass1_bits + 3;
    let mut pixels = [0i32; 64];
    for row in 0..8 {
        let mut input = [0i64; 8];
        for column in 0..8 {
            input[column] = workspace[row * 8 + column];
        }
        let output = idct_1d(&input);
        for column in 0..8 {
            let value = descale(output[column], final_shift) + center;
            pixels[row * 8 + column] = value.clamp(0, maxval) as i32;
        }
    }
    pixels
}
