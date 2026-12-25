//! Le filtre au demi-pixel en AVX2.

use crate::simd::avx2::{by_32, load, store};
use std::arch::x86_64::*;

/// Vrai si le processeur a AVX2, et la ligne au moins un lot de 32 pixels.
pub(super) fn handles(n: usize) -> bool {
    n >= 32 && std::is_x86_feature_detected!("avx2")
}

/// Le filtre, par lots de 32 pixels dont le dernier chevauche le précédent. On prend les six octets
/// deux à deux, comme x264 (hpel_filter) : une seule instruction, pmaddubsw, donne à chacun son poids
/// et les ajoute, là où le compilateur élargit d'abord chaque octet à 16 bits.
///
/// Les six lectures sont écrites une à une. Par `rows.map(...)`, chacune pouvait rester un appel de
/// fonction, et MSuper mettait le double de son temps.
#[target_feature(enable = "avx2")]
pub(super) fn wiener(out: &mut [u8], rows: [&[u8]; 6]) {
    let n = out.len();
    assert!(n >= 32 && rows.iter().all(|row| row.len() >= n));
    let pair = |a: i8, b: i8| _mm256_set1_epi16(i16::from_le_bytes([a as u8, b as u8]));
    let (first, middle, last) = (pair(1, -5), pair(20, 20), pair(-5, 1));
    let half = _mm256_set1_epi16(16);
    let sum = |ab, cd, ef| {
        let four = _mm256_add_epi16(_mm256_maddubs_epi16(ab, first), _mm256_maddubs_epi16(cd, middle));
        let six = _mm256_add_epi16(four, _mm256_maddubs_epi16(ef, last));
        _mm256_srai_epi16::<5>(_mm256_add_epi16(six, half))
    };
    // SAFETY : `by_32` rend i + 32 <= n, et chaque rangée a n pixels.
    by_32(n, |i| unsafe {
        let (a, b, c) = (load(rows[0], i), load(rows[1], i), load(rows[2], i));
        let (d, e, f) = (load(rows[3], i), load(rows[4], i), load(rows[5], i));
        let low = sum(_mm256_unpacklo_epi8(a, b), _mm256_unpacklo_epi8(c, d), _mm256_unpacklo_epi8(e, f));
        let high = sum(_mm256_unpackhi_epi8(a, b), _mm256_unpackhi_epi8(c, d), _mm256_unpackhi_epi8(e, f));
        store(out, i, _mm256_packus_epi16(low, high));
    });
}
