//! `weighted` en NEON, seize sorties à la fois : le pendant de `x86`. Le dernier lot chevauche le
//! précédent.

use super::TAPS;
use crate::simd::neon::by_16;
use std::arch::aarch64::*;

/// On rend le nombre de sorties calculées : aucune s'il y en a moins de seize, ou un autre nombre de
/// coefficients que les huit de l'intérieur de l'image.
pub(super) fn weighted(taps: &[&[i16]; TAPS], coefs: &[i32], add: i32, out: &mut [i16]) -> usize {
    match <&[i32; 8]>::try_from(coefs) {
        Ok(coefs) if out.len() >= 16 => {
            // SAFETY : NEON fait partie du socle aarch64.
            unsafe { eight(taps, coefs, add, out) };
            out.len()
        }
        _ => 0,
    }
}

#[target_feature(enable = "neon")]
fn eight(taps: &[&[i16]; TAPS], coefs: &[i32; 8], add: i32, out: &mut [i16]) {
    let n = out.len();
    assert!(n >= 16 && taps.iter().all(|t| t.len() == n));
    let coefs = coefs.map(|c| vdupq_n_s16(c as i16));
    by_16(n, |x| {
        let mut sum = [vdupq_n_s32(add); 4];
        for (tap, &c) in taps.iter().zip(&coefs) {
            // SAFETY : `by_16` rend x + 16 <= n, que chaque tranche contient.
            let (a, b) = unsafe { (vld1q_s16(tap.as_ptr().add(x)), vld1q_s16(tap.as_ptr().add(x + 8))) };
            sum[0] = vmlal_s16(sum[0], vget_low_s16(a), vget_low_s16(c));
            sum[1] = vmlal_high_s16(sum[1], a, c);
            sum[2] = vmlal_s16(sum[2], vget_low_s16(b), vget_low_s16(c));
            sum[3] = vmlal_high_s16(sum[3], b, c);
        }
        // `sqrshrn` arrondit, décale, et borne sur 16 bits signés.
        let low = vqrshrn_high_n_s32::<12>(vqrshrn_n_s32::<12>(sum[0]), sum[1]);
        let high = vqrshrn_high_n_s32::<12>(vqrshrn_n_s32::<12>(sum[2]), sum[3]);
        // SAFETY : de même, pour `out`.
        unsafe {
            vst1q_s16(out.as_mut_ptr().add(x), low);
            vst1q_s16(out.as_mut_ptr().add(x + 8), high);
        }
    });
}
