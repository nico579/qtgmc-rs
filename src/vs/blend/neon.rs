//! Une ligne de std.Merge en NEON, et son calcul, que `fused` reprend.
//!
//! `sqrdmulh` rend (2·d·w + 2^15) >> 16, soit (d·w + 0x4000) >> 15 : l'arrondi exact de std.Merge,
//! comme pmulhrsw.

use crate::simd::neon::{Wide, by_16, load, narrow, store, wide};
use std::arch::aarch64::*;

/// Vrai si `merge_row` peut traiter `n` pixels.
pub(super) fn handles(n: usize) -> bool {
    n >= 16
}

/// x + (y - x)·w sur seize pixels, le poids `w` sur 15 bits.
#[inline]
#[target_feature(enable = "neon")]
pub(crate) fn merge(x: Wide, y: Wide, w: int16x8_t) -> Wide {
    let part = |x, y| vaddq_s16(x, vqrdmulhq_s16(vsubq_s16(y, x), w));
    [part(x[0], y[0]), part(x[1], y[1])]
}

/// Une ligne de std.Merge, d'au moins seize pixels.
#[target_feature(enable = "neon")]
pub(super) fn merge_row(a: &[u8], b: &[u8], out: &mut [u8], w: i16) {
    let n = out.len();
    assert!(n >= 16 && a.len() == n && b.len() == n);
    let w = vdupq_n_s16(w);
    // SAFETY : `by_16` rend x + 16 <= n.
    by_16(n, |x| unsafe { store(out, x, narrow(merge(wide(load(a, x)), wide(load(b, x)), w))) });
}
