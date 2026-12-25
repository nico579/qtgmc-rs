//! Les sommes d'une ligne en SSE2 et en AVX2 : huit sorties à la fois, ou seize. Les coefficients
//! vont par paires dans pmaddwd, qui fait deux produits et leur somme, comme dans fmtconv.
//!
//! Chaque passe rend le nombre de sorties écrites ; les dernières reviennent au code commun.

use super::super::fir::{ONE, SHIFT};
use super::TAPS;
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

/// Les deux lignes de la paire `m`. La dernière d'un nombre impair s'apparie à une ligne
/// quelconque : son coefficient est nul.
#[inline(always)]
fn pair_of<'a>(rows: &[&'a [i16]; TAPS], m: usize) -> [&'a [i16]; 2] {
    [rows[2 * m], rows[(2 * m + 1).min(TAPS - 1)]]
}

/// La première passe : des colonnes voisines aux mêmes coefficients.
pub(super) fn horizontal(line: &[i16], coefs: &[i32], out: &mut [i16]) -> usize {
    horizontal_with(std::is_x86_feature_detected!("avx2"), line, coefs, out)
}

fn horizontal_with(avx2: bool, line: &[i16], coefs: &[i32], out: &mut [i16]) -> usize {
    let whole = out.len() / 8 * 8;
    // Les colonnes seules de leur sorte, près des bords, n'ont rien à faire ici.
    if whole == 0 {
        return 0;
    }
    let pairs = &coef_pairs(coefs)[..coefs.len().div_ceil(2)];
    // SAFETY : `avx2` n'est vrai que si le processeur l'a.
    let done = if avx2 { unsafe { horizontal_avx2(line, pairs, out) } } else { 0 };
    for i in (done..whole).step_by(8) {
        let s = &line[i..i + 2 * pairs.len() + 8];
        // SAFETY : SSE2 fait partie du socle x86-64 ; la paire m lit huit échantillons à partir de
        // s[2m], puis de s[2m + 1], dans la tranche `s`.
        let v = unsafe {
            let (mut lo, mut hi) = (_mm_setzero_si128(), _mm_setzero_si128());
            for (m, &c) in pairs.iter().enumerate() {
                let a = _mm_loadu_si128(s.as_ptr().add(2 * m) as *const __m128i);
                let b = _mm_loadu_si128(s.as_ptr().add(2 * m + 1) as *const __m128i);
                lo = _mm_add_epi32(lo, _mm_madd_epi16(_mm_unpacklo_epi16(a, b), c));
                hi = _mm_add_epi32(hi, _mm_madd_epi16(_mm_unpackhi_epi16(a, b), c));
            }
            store8(_mm_slli_epi32(lo, 8), _mm_slli_epi32(hi, 8))
        };
        // SAFETY : écriture de 16 octets dans `out[i..i + 8]`.
        unsafe { _mm_storeu_si128(out[i..i + 8].as_mut_ptr() as *mut __m128i, v) };
    }
    whole
}

/// La seconde passe.
pub(super) fn vertical(rows: &[&[i16]; TAPS], coefs: &[i32], out: &mut [u8]) -> usize {
    vertical_with(std::is_x86_feature_detected!("avx2"), rows, coefs, out)
}

fn vertical_with(avx2: bool, rows: &[&[i16]; TAPS], coefs: &[i32], out: &mut [u8]) -> usize {
    let pairs = &coef_pairs(coefs)[..coefs.len().div_ceil(2)];
    // SAFETY : `avx2` n'est vrai que si le processeur l'a.
    let done = if avx2 { unsafe { vertical_avx2(rows, pairs, out) } } else { 0 };
    let whole = out.len() / 8 * 8;
    for x in (done..whole).step_by(8) {
        // SAFETY : SSE2 fait partie du socle x86-64 ; chaque lecture prend les 16 octets d'une
        // tranche de huit éléments, l'écriture 8 octets de `out[x..x + 8]`.
        unsafe {
            let (mut lo, mut hi) = (_mm_setzero_si128(), _mm_setzero_si128());
            for (m, &c) in pairs.iter().enumerate() {
                let [a, b] = pair_of(rows, m);
                let a = _mm_loadu_si128(a[x..x + 8].as_ptr() as *const __m128i);
                let b = _mm_loadu_si128(b[x..x + 8].as_ptr() as *const __m128i);
                lo = _mm_add_epi32(lo, _mm_madd_epi16(_mm_unpacklo_epi16(a, b), c));
                hi = _mm_add_epi32(hi, _mm_madd_epi16(_mm_unpackhi_epi16(a, b), c));
            }
            // `to8` : l'octet de poids fort, arrondi, puis le bit de signe retourné.
            let v = _mm_srai_epi16(_mm_adds_epi16(store8(lo, hi), _mm_set1_epi16(128)), 8);
            let v = _mm_xor_si128(_mm_packs_epi16(v, v), _mm_set1_epi8(-128));
            _mm_storel_epi64(out[x..x + 8].as_mut_ptr() as *mut __m128i, v);
        }
    }
    whole
}

/// `store` sur huit sommes ; packssdw borne sur 16 bits signés.
#[inline(always)]
fn store8(lo: __m128i, hi: __m128i) -> __m128i {
    // SAFETY : SSE2 fait partie du socle x86-64.
    unsafe {
        let half = _mm_set1_epi32(ONE / 2);
        let [lo, hi] = [lo, hi].map(|s| _mm_srai_epi32::<{ SHIFT as i32 }>(_mm_add_epi32(s, half)));
        _mm_packs_epi32(lo, hi)
    }
}

/// `store` sur seize sommes. packssdw travaille dans chaque moitié de 128 bits ; les unpack l'ont
/// fait aussi, et les seize résultats ressortent dans l'ordre.
#[inline]
#[target_feature(enable = "avx2")]
fn store16(lo: __m256i, hi: __m256i) -> __m256i {
    let half = _mm256_set1_epi32(ONE / 2);
    let lo = _mm256_srai_epi32::<{ SHIFT as i32 }>(_mm256_add_epi32(lo, half));
    let hi = _mm256_srai_epi32::<{ SHIFT as i32 }>(_mm256_add_epi32(hi, half));
    _mm256_packs_epi32(lo, hi)
}

/// `horizontal` en AVX2, pour les huit ou neuf coefficients du flou : chaque moitié de registre
/// fait le calcul d'un registre SSE2.
#[target_feature(enable = "avx2")]
fn horizontal_avx2(line: &[i16], pairs: &[__m128i], out: &mut [i16]) -> usize {
    match pairs.len() {
        4 => horizontal_pairs::<4>(line, pairs, out),
        5 => horizontal_pairs::<5>(line, pairs, out),
        _ => 0,
    }
}

/// La même, la boucle sur les P paires déroulée.
#[target_feature(enable = "avx2")]
fn horizontal_pairs<const P: usize>(line: &[i16], pairs: &[__m128i], out: &mut [i16]) -> usize {
    let done = out.len() / 16 * 16;
    // Le groupe i lit line[i + 2m..i + 2m + 17] pour chaque paire m.
    assert!(pairs.len() == P && (done == 0 || line.len() >= done + 2 * P + 15));
    let mut c = [_mm256_setzero_si256(); P];
    for (c, &p) in c.iter_mut().zip(pairs) {
        *c = _mm256_broadcastsi128_si256(p);
    }
    for i in (0..done).step_by(16) {
        // SAFETY : lectures dans `line` et écriture dans `out`, bornées ci-dessus.
        unsafe {
            let p = line.as_ptr().add(i);
            let (mut lo, mut hi) = (_mm256_setzero_si256(), _mm256_setzero_si256());
            for (m, &c) in c.iter().enumerate() {
                let a = _mm256_loadu_si256(p.add(2 * m) as *const __m256i);
                let b = _mm256_loadu_si256(p.add(2 * m + 1) as *const __m256i);
                lo = _mm256_add_epi32(lo, _mm256_madd_epi16(_mm256_unpacklo_epi16(a, b), c));
                hi = _mm256_add_epi32(hi, _mm256_madd_epi16(_mm256_unpackhi_epi16(a, b), c));
            }
            let v = store16(_mm256_slli_epi32(lo, 8), _mm256_slli_epi32(hi, 8));
            _mm256_storeu_si256(out.as_mut_ptr().add(i) as *mut __m256i, v);
        }
    }
    done
}

/// `vertical` en AVX2, de même.
#[target_feature(enable = "avx2")]
fn vertical_avx2(rows: &[&[i16]; TAPS], pairs: &[__m128i], out: &mut [u8]) -> usize {
    match pairs.len() {
        4 => vertical_pairs::<4>(rows, pairs, out),
        5 => vertical_pairs::<5>(rows, pairs, out),
        _ => 0,
    }
}

#[target_feature(enable = "avx2")]
fn vertical_pairs<const P: usize>(rows: &[&[i16]; TAPS], pairs: &[__m128i], out: &mut [u8]) -> usize {
    let done = out.len() / 16 * 16;
    assert!(pairs.len() == P && P <= PAIRS && rows.iter().all(|r| r.len() >= done));
    let mut c = [_mm256_setzero_si256(); P];
    for (c, &p) in c.iter_mut().zip(pairs) {
        *c = _mm256_broadcastsi128_si256(p);
    }
    let round = _mm256_set1_epi16(128);
    for x in (0..done).step_by(16) {
        // SAFETY : seize éléments lus dans chaque ligne, seize octets écrits, bornés ci-dessus.
        unsafe {
            let (mut lo, mut hi) = (_mm256_setzero_si256(), _mm256_setzero_si256());
            for (m, &c) in c.iter().enumerate() {
                let [a, b] = pair_of(rows, m);
                let a = _mm256_loadu_si256(a.as_ptr().add(x) as *const __m256i);
                let b = _mm256_loadu_si256(b.as_ptr().add(x) as *const __m256i);
                lo = _mm256_add_epi32(lo, _mm256_madd_epi16(_mm256_unpacklo_epi16(a, b), c));
                hi = _mm256_add_epi32(hi, _mm256_madd_epi16(_mm256_unpackhi_epi16(a, b), c));
            }
            let v = _mm256_srai_epi16::<8>(_mm256_adds_epi16(store16(lo, hi), round));
            let v = _mm_packs_epi16(_mm256_castsi256_si128(v), _mm256_extracti128_si256::<1>(v));
            let v = _mm_xor_si128(v, _mm_set1_epi8(-128));
            _mm_storeu_si128(out.as_mut_ptr().add(x) as *mut __m128i, v);
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::super::{PADDING, horizontal_from, vertical_from};
    use super::*;
    use crate::test_util::Lcg;

    /// SSE2 seul, puis avec AVX2, rend les sorties calculées une par une, à toutes les largeurs et
    /// de un à neuf coefficients. Les autres essais ne voient que ce que le processeur sait faire
    /// de mieux.
    #[test]
    fn each_level_matches_one_by_one() {
        let mut draws = Lcg(29);
        for taps in 1..=TAPS {
            for n in (1..=40).chain([344]) {
                let coefs: Vec<i32> = (0..taps).map(|_| draws.below(8000) as i32 - 3000).collect();
                let mut line: Vec<i16> = (0..n + taps - 1).map(|_| i16::from(draws.byte()) - 128).collect();
                line.resize(line.len() + PADDING, 0);
                let mut word = |_| (draws.next() >> 48) as i16;
                let rows: [Vec<i16>; TAPS] = std::array::from_fn(|_| (0..n).map(&mut word).collect());
                let rows: [&[i16]; TAPS] = std::array::from_fn(|k| &rows[k][..]);
                let (mut across, mut down) = (vec![0i16; n], vec![0u8; n]);
                horizontal_from(0, &line, &coefs, &mut across);
                vertical_from(0, &rows, &coefs, &mut down);
                for avx2 in [false, std::is_x86_feature_detected!("avx2")] {
                    let (mut h, mut v) = (vec![1i16; n], vec![1u8; n]);
                    let done = n / 8 * 8;
                    assert_eq!(horizontal_with(avx2, &line, &coefs, &mut h), done);
                    assert_eq!(vertical_with(avx2, &rows, &coefs, &mut v), done);
                    let same = h[..done] == across[..done] && v[..done] == down[..done];
                    assert!(same, "{taps} coefficients, {n} sorties, avx2 {avx2}");
                }
            }
        }
    }
}
