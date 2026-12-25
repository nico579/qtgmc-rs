//! Les sommes d'une ligne en NEON, seize sorties à la fois. `store` y tient en une instruction :
//! `sqrshrn` arrondit, décale, et borne sur 16 bits signés.
//!
//! Chaque passe rend le nombre de sorties écrites ; les autres reviennent au code commun.

use super::TAPS;
use crate::simd::neon::by_16;
use std::arch::aarch64::*;

/// La première passe : des colonnes voisines aux mêmes coefficients.
pub(super) fn horizontal(line: &[i16], coefs: &[i32], out: &mut [i16]) -> usize {
    let n = out.len();
    convolve(n, coefs, |k| &line[k..k + n], |x, s| {
        let out = &mut out[x..x + 16];
        // SAFETY : NEON fait partie du socle aarch64 ; seize mots à écrire.
        unsafe {
            // Les sommes sont 256 fois trop petites : décaler de 4 bits au lieu de 12.
            let low = vqrshrn_high_n_s32::<4>(vqrshrn_n_s32::<4>(s[0]), s[1]);
            let high = vqrshrn_high_n_s32::<4>(vqrshrn_n_s32::<4>(s[2]), s[3]);
            vst1q_s16(out.as_mut_ptr(), low);
            vst1q_s16(out.as_mut_ptr().add(8), high);
        }
    })
}

/// La seconde passe.
pub(super) fn vertical(rows: &[&[i16]; TAPS], coefs: &[i32], out: &mut [u8]) -> usize {
    convolve(out.len(), coefs, |k| rows[k], |x, s| {
        let out = &mut out[x..x + 16];
        // SAFETY : NEON fait partie du socle aarch64 ; seize octets à écrire.
        unsafe {
            let low = vqrshrn_high_n_s32::<12>(vqrshrn_n_s32::<12>(s[0]), s[1]);
            let high = vqrshrn_high_n_s32::<12>(vqrshrn_n_s32::<12>(s[2]), s[3]);
            // `to8` : l'octet de poids fort, arrondi, puis le bit de signe retourné.
            let v = vqrshrn_high_n_s16::<8>(vqrshrn_n_s16::<8>(low), high);
            vst1q_u8(out.as_mut_ptr(), veorq_u8(vreinterpretq_u8_s8(v), vdupq_n_u8(0x80)));
        }
    })
}

/// Les `n` sommes d'une passe, seize à la fois : le coefficient k multiplie `tap(k)`, et
/// `put(x, sommes)` reçoit celles des sorties x à x + 15. Le dernier lot chevauche le précédent.
///
/// Rend le nombre de sorties calculées : aucune s'il y en a moins de seize, ou un autre nombre de
/// coefficients que les huit de l'intérieur de l'image.
fn convolve<'a>(
    n: usize,
    coefs: &[i32],
    tap: impl Fn(usize) -> &'a [i16],
    put: impl FnMut(usize, [int32x4_t; 4]),
) -> usize {
    match <&[i32; 8]>::try_from(coefs) {
        Ok(coefs) if n >= 16 => {
            // SAFETY : NEON fait partie du socle aarch64.
            unsafe { sums(n, coefs, std::array::from_fn(tap), put) };
            n
        }
        _ => 0,
    }
}

#[inline]
#[target_feature(enable = "neon")]
fn sums(n: usize, coefs: &[i32; 8], taps: [&[i16]; 8], mut put: impl FnMut(usize, [int32x4_t; 4])) {
    assert!(n >= 16 && taps.iter().all(|t| t.len() >= n));
    let coefs = coefs.map(|c| vdupq_n_s16(c as i16));
    by_16(n, |x| {
        let mut sum = [vdupq_n_s32(0); 4];
        for (tap, &c) in taps.iter().zip(&coefs) {
            // SAFETY : `by_16` rend x + 16 <= n, que chaque tranche contient.
            let (a, b) = unsafe { (vld1q_s16(tap.as_ptr().add(x)), vld1q_s16(tap.as_ptr().add(x + 8))) };
            sum[0] = vmlal_s16(sum[0], vget_low_s16(a), vget_low_s16(c));
            sum[1] = vmlal_high_s16(sum[1], a, c);
            sum[2] = vmlal_s16(sum[2], vget_low_s16(b), vget_low_s16(c));
            sum[3] = vmlal_high_s16(sum[3], b, c);
        }
        put(x, sum);
    });
}
