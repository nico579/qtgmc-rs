//! Une ligne du flou 1-2-1 en NEON, et ses deux moitiés, que `fused` reprend : le pendant de
//! `avx2`.

use crate::simd::neon::{by_16, load, store};
use std::arch::aarch64::*;

/// Vrai si `conv121_row` peut traiter une ligne de `n` pixels et ses deux bords.
pub(super) fn handles(n: usize) -> bool {
    n >= 16
}

/// La première moitié : les sommes verticales 1-2-1 de trois lignes.
#[inline]
#[target_feature(enable = "neon")]
pub(crate) fn column_sums([a, b, c]: [&[u8]; 3], col: &mut [i16]) {
    let n = col.len();
    assert!(n >= 16 && [a, b, c].iter().all(|r| r.len() == n));
    let two = vdupq_n_u8(2);
    // SAFETY : `by_16` rend x + 16 <= n.
    by_16(n, |x| unsafe {
        let (a, b, c) = (load(a, x), load(b, x), load(c, x));
        let low = vmlal_u8(vaddl_u8(vget_low_u8(a), vget_low_u8(c)), vget_low_u8(b), vget_low_u8(two));
        vst1q_u16(col.as_mut_ptr().add(x).cast(), low);
        vst1q_u16(col.as_mut_ptr().add(x + 8).cast(), vmlal_high_u8(vaddl_high_u8(a, c), b, two));
    });
}

/// La seconde moitié : la somme horizontale 1-2-1, divisée par 16 et arrondie au pair
/// (`div_pow2_even`), pour les colonnes x + 1 à x + 8.
///
/// # Safety
/// x + 10 <= col.len().
#[inline]
#[target_feature(enable = "neon")]
pub(crate) unsafe fn conv121_8(col: &[i16], x: usize) -> uint16x8_t {
    debug_assert!(x + 10 <= col.len());
    // SAFETY : garanti par l'appelant.
    let sums = |x: usize| unsafe { vld1q_u16(col.as_ptr().add(x).cast()) };
    let m = sums(x + 1);
    let sum = vaddq_u16(vaddq_u16(sums(x), sums(x + 2)), vaddq_u16(m, m));
    let odd = vandq_u16(vshrq_n_u16::<4>(sum), vdupq_n_u16(1));
    vshrq_n_u16::<4>(vaddq_u16(vaddq_u16(sum, vdupq_n_u16(7)), odd))
}

/// Une ligne de la convolution, d'au moins dix-huit pixels, sans ses deux colonnes de bord ; `col`
/// reçoit les sommes verticales de toute la ligne.
#[target_feature(enable = "neon")]
pub(super) fn conv121_row(rows: [&[u8]; 3], col: &mut [i16], out: &mut [u8]) {
    let n = out.len();
    assert!(n >= 18 && col.len() == n);
    column_sums(rows, col);
    // SAFETY : `by_16` rend x + 16 <= n - 2.
    by_16(n - 2, |x| unsafe {
        store(out, x + 1, vmovn_high_u16(vmovn_u16(conv121_8(col, x)), conv121_8(col, x + 8)));
    });
}
