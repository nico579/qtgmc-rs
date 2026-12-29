//! `weighted` en SSE2 et en AVX2 : huit sorties à la fois, ou seize. Les coefficients vont par paires
//! dans pmaddwd, qui fait deux produits et leur somme, comme dans fmtconv.
//!
//! On rend le nombre de sorties écrites ; les dernières reviennent au code commun.

use super::{ONE, SHIFT, TAPS};
use std::arch::x86_64::*;

/// Le plus de paires de coefficients.
const PAIRS: usize = TAPS.div_ceil(2);

/// Les coefficients par paires, chacune répétée quatre fois pour pmaddwd ; un zéro complète un
/// nombre impair.
#[inline]
fn coef_pairs(coefs: &[i32]) -> [__m128i; PAIRS] {
    let mut c = [0i16; 2 * PAIRS];
    for (c, &v) in c.iter_mut().zip(coefs) {
        *c = v as i16;
    }
    // SAFETY : SSE2 fait partie du socle x86-64.
    std::array::from_fn(|m| unsafe { _mm_set1_epi32(i32::from(c[2 * m] as u16) | i32::from(c[2 * m + 1]) << 16) })
}

/// Les deux tranches de la paire `m`. La dernière d'un nombre impair s'apparie à une tranche
/// quelconque : son coefficient est nul.
#[inline(always)]
fn pair_of<'a>(taps: &[&'a [i16]; TAPS], m: usize) -> [&'a [i16]; 2] {
    [taps[2 * m], taps[(2 * m + 1).min(TAPS - 1)]]
}

pub(super) fn weighted(taps: &[&[i16]; TAPS], coefs: &[i32], add: i32, out: &mut [i16]) -> usize {
    weighted_with(std::is_x86_feature_detected!("avx2"), taps, coefs, add, out)
}

fn weighted_with(avx2: bool, taps: &[&[i16]; TAPS], coefs: &[i32], add: i32, out: &mut [i16]) -> usize {
    let whole = out.len() / 8 * 8;
    // Les colonnes seules de leur sorte, près des bords, n'ont rien à faire ici.
    if whole == 0 {
        return 0;
    }
    let pairs = &coef_pairs(coefs)[..coefs.len().div_ceil(2)];
    // SAFETY : `avx2` n'est vrai que si le processeur l'a.
    let done = if avx2 { unsafe { weighted_avx2(taps, pairs, add, out) } } else { 0 };
    for x in (done..whole).step_by(8) {
        // SAFETY : SSE2 fait partie du socle x86-64 ; chaque lecture, comme l'écriture, porte sur les
        // 16 octets d'une tranche de huit éléments.
        unsafe {
            let (mut lo, mut hi) = (_mm_setzero_si128(), _mm_setzero_si128());
            for (m, &c) in pairs.iter().enumerate() {
                let [a, b] = pair_of(taps, m);
                let a = _mm_loadu_si128(a[x..x + 8].as_ptr() as *const __m128i);
                let b = _mm_loadu_si128(b[x..x + 8].as_ptr() as *const __m128i);
                lo = _mm_add_epi32(lo, _mm_madd_epi16(_mm_unpacklo_epi16(a, b), c));
                hi = _mm_add_epi32(hi, _mm_madd_epi16(_mm_unpackhi_epi16(a, b), c));
            }
            let round = _mm_set1_epi32(add + ONE / 2);
            let [lo, hi] = [lo, hi].map(|s| _mm_srai_epi32::<{ SHIFT as i32 }>(_mm_add_epi32(s, round)));
            // packssdw borne sur 16 bits signés.
            _mm_storeu_si128(out[x..x + 8].as_mut_ptr() as *mut __m128i, _mm_packs_epi32(lo, hi));
        }
    }
    whole
}

/// En AVX2, pour les huit ou neuf coefficients du flou.
#[target_feature(enable = "avx2")]
fn weighted_avx2(taps: &[&[i16]; TAPS], pairs: &[__m128i], add: i32, out: &mut [i16]) -> usize {
    match pairs.len() {
        4 => weighted_pairs::<4>(taps, pairs, add, out),
        5 => weighted_pairs::<5>(taps, pairs, add, out),
        _ => 0,
    }
}

/// La même, la boucle sur les P paires déroulée. Chaque moitié de registre fait le calcul d'un registre
/// SSE2 : packssdw défait ce que les unpack ont fait, et les seize sorties sont dans l'ordre.
#[target_feature(enable = "avx2")]
fn weighted_pairs<const P: usize>(taps: &[&[i16]; TAPS], pairs: &[__m128i], add: i32, out: &mut [i16]) -> usize {
    let done = out.len() / 16 * 16;
    assert!(pairs.len() == P && P <= PAIRS && taps.iter().all(|t| t.len() >= done));
    let mut c = [_mm256_setzero_si256(); P];
    for (c, &p) in c.iter_mut().zip(pairs) {
        *c = _mm256_broadcastsi128_si256(p);
    }
    let round = _mm256_set1_epi32(add + ONE / 2);
    for x in (0..done).step_by(16) {
        // SAFETY : seize éléments lus dans chaque tranche, et seize écrits, bornés ci-dessus.
        unsafe {
            let (mut lo, mut hi) = (round, round);
            for (m, &c) in c.iter().enumerate() {
                let [a, b] = pair_of(taps, m);
                let a = _mm256_loadu_si256(a.as_ptr().add(x) as *const __m256i);
                let b = _mm256_loadu_si256(b.as_ptr().add(x) as *const __m256i);
                lo = _mm256_add_epi32(lo, _mm256_madd_epi16(_mm256_unpacklo_epi16(a, b), c));
                hi = _mm256_add_epi32(hi, _mm256_madd_epi16(_mm256_unpackhi_epi16(a, b), c));
            }
            let [lo, hi] = [lo, hi].map(|s| _mm256_srai_epi32::<{ SHIFT as i32 }>(s));
            _mm256_storeu_si256(out.as_mut_ptr().add(x) as *mut __m256i, _mm256_packs_epi32(lo, hi));
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::super::weighted_from;
    use super::*;
    use crate::test_util::Lcg;

    /// SSE2 seul, puis avec AVX2, rend les sorties calculées une par une, à toutes les largeurs et
    /// de un à neuf coefficients. Les autres essais ne voient que ce que le processeur sait faire
    /// de mieux.
    #[test]
    fn each_level_matches_one_by_one() {
        let mut draws = Lcg(29);
        for count in 1..=TAPS {
            for n in (1..=40).chain([344]) {
                let coefs: Vec<i32> = (0..count).map(|_| draws.below(8000) as i32 - 3000).collect();
                let mut word = |_| (draws.next() >> 48) as i16;
                let taps: [Vec<i16>; TAPS] = std::array::from_fn(|_| (0..n).map(&mut word).collect());
                let taps: [&[i16]; TAPS] = std::array::from_fn(|k| &taps[k][..]);
                for add in [0, -32768] {
                    let mut want = vec![0i16; n];
                    weighted_from(0, &taps, &coefs, add, &mut want);
                    for avx2 in [false, std::is_x86_feature_detected!("avx2")] {
                        let mut got = vec![1i16; n];
                        let done = n / 8 * 8;
                        assert_eq!(weighted_with(avx2, &taps, &coefs, add, &mut got), done);
                        assert!(got[..done] == want[..done], "{count} coefficients, {n} sorties, avx2 {avx2}");
                    }
                }
            }
        }
    }
}
