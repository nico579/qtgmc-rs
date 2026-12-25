//! Une ligne de std.Merge en AVX2, et son calcul, que `fused` reprend.
//!
//! Il est de merge_avx2.cpp de VapourSynth : pmulhrsw rend (d·w + 0x4000) >> 15, l'arrondi exact de
//! ce filtre, en une multiplication de 16 bits par pixel. Le compilateur ne sait pas la retrouver
//! dans `merge_px`, et passe par des produits de 32 bits.

use crate::simd::avx2::{by_32, load, narrow, store, wide};
use std::arch::x86_64::*;

/// Vrai si `merge_row` peut traiter `n` pixels.
pub(super) fn handles(n: usize) -> bool {
    n >= 32 && std::is_x86_feature_detected!("avx2")
}

/// x + (y - x)·w sur trente-deux pixels élargis (`wide`), le poids `w` sur 15 bits.
#[inline]
#[target_feature(enable = "avx2")]
pub(crate) fn merge(x: [__m256i; 2], y: [__m256i; 2], w: __m256i) -> [__m256i; 2] {
    let part = |x, y| _mm256_add_epi16(x, _mm256_mulhrs_epi16(_mm256_sub_epi16(y, x), w));
    [part(x[0], y[0]), part(x[1], y[1])]
}

/// Une ligne de std.Merge, d'au moins trente-deux pixels.
#[target_feature(enable = "avx2")]
pub(super) fn merge_row(a: &[u8], b: &[u8], out: &mut [u8], w: i16) {
    let n = out.len();
    assert!(n >= 32 && a.len() == n && b.len() == n);
    let w = _mm256_set1_epi16(w);
    // SAFETY : `by_32` rend x + 32 <= n.
    by_32(n, |x| unsafe { store(out, x, narrow(merge(wide(load(a, x)), wide(load(b, x)), w))) });
}
