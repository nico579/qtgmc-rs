//! Les boucles de NNEDI3 en AVX2, huit nombres à la fois.
//!
//! Chaque voie enchaîne les opérations du code de base, dans le même ordre, avec la même estimation
//! de l'inverse et les mêmes multiplications-additions : les résultats sont les mêmes, bit pour bit.
//! Ce découpage est celui des noyaux AVX de znedi3.

use super::arith::{EXP_ONE, EXP_POLYNOMIAL, EXP_SCALE};
use super::predict::{Network, Window, average};
use super::rows::MARGIN;
use super::screen::New;
use crate::fma::HwFma;
use crate::simd::x86::*;
#[cfg(target_arch = "x86")]
use std::mem::MaybeUninit;

pub(super) fn available() -> bool {
    std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma")
}

/// `elliott`, sur huit voies.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn elliott8(x: __m256) -> __m256 {
    let one = _mm256_set1_ps(1.0);
    let d = _mm256_add_ps(_mm256_andnot_ps(_mm256_set1_ps(-0.0), x), one);
    let r = _mm256_rcp_ps(d);
    _mm256_mul_ps(x, _mm256_fmadd_ps(r, _mm256_fnmadd_ps(d, r, one), r))
}

/// `exponential`, sur huit voies.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn exponential8(x: __m256) -> __m256 {
    let sign = _mm256_set1_ps(-0.0);
    let size = _mm256_min_ps(_mm256_andnot_ps(sign, x), _mm256_set1_ps(80.0));
    let x = _mm256_or_ps(_mm256_and_ps(sign, x), size);
    let bits = _mm256_cvttps_epi32(_mm256_fmadd_ps(_mm256_set1_ps(EXP_SCALE), x, _mm256_set1_ps(EXP_ONE)));
    let bits = _mm256_castsi256_ps(bits);
    let power = _mm256_and_ps(bits, _mm256_castsi256_ps(_mm256_set1_epi32(0x7f80_0000)));
    // La mantisse, sous l'exposant de 1.
    let mantissa = _mm256_and_ps(bits, _mm256_castsi256_ps(_mm256_set1_epi32(0x007f_ffff)));
    let f = _mm256_or_ps(mantissa, _mm256_set1_ps(1.0));
    let [p0, p1, p2, p3, p4] = EXP_POLYNOMIAL;
    let mut p = _mm256_set1_ps(p4);
    for k in [p3, p2, p1, p0] {
        p = _mm256_fmadd_ps(f, p, _mm256_set1_ps(k));
    }
    _mm256_mul_ps(power, p)
}

/// `predict::sums`. Une voie cumule au plus 36 pixels, ou 36 carrés : pour des octets, moins de 2^24, et tout
/// reste exact. Avec DEEP, un carré à lui seul peut aller jusqu'à 2^32 : ils se somment en double.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub(super) fn sums<const DEEP: bool>(rows: &[&[f32]], left: usize, w: usize) -> (f64, f64) {
    assert!(w.is_multiple_of(8));
    let halves = |v| [_mm256_cvtps_pd(_mm256_castps256_ps128(v)), _mm256_cvtps_pd(_mm256_extractf128_ps::<1>(v))];
    let (mut sum, mut squares, mut deep) = (_mm256_setzero_ps(), _mm256_setzero_ps(), [_mm256_setzero_pd(); 2]);
    for row in rows {
        for v in row[left..][..w].chunks_exact(8) {
            // SAFETY : huit flottants.
            let v = unsafe { _mm256_loadu_ps(v.as_ptr()) };
            sum = _mm256_add_ps(sum, v);
            if DEEP {
                for (squares, v) in deep.iter_mut().zip(halves(v)) {
                    *squares = _mm256_fmadd_pd(v, v, *squares);
                }
            } else {
                squares = _mm256_fmadd_ps(v, v, squares);
            }
        }
    }
    let total = |[low, high]: [__m256d; 2]| {
        let v = _mm256_add_pd(low, high);
        let v = _mm_add_pd(_mm256_castpd256_pd128(v), _mm256_extractf128_pd::<1>(v));
        _mm_cvtsd_f64(_mm_add_sd(v, _mm_unpackhi_pd(v, v)))
    };
    (total(halves(sum)), total(if DEEP { deep } else { halves(squares) }))
}

/// Combien de fenêtres `answer` juge à la fois.
pub(super) const GROUP: usize = 6;

/// `Network::answer`, seize neurones à la fois pour les six fenêtres, et chaque poids lu une seule fois.
///
/// Ces processeurs font deux multiplications-additions par cycle, et n'en rendent le résultat que quatre
/// cycles plus tard. Huit sommes menées de front les occupent donc tout juste, et le moindre contretemps leur
/// coûte un tour : avec quatre fenêtres, NNEDI3 prenait 230 ou 340 ms, selon la place où la compilation avait
/// mis la boucle. Douze sommes laissent de la marge, et avec elles deux registres de poids et un de pixels
/// tiennent encore. Le produit de matrices a la même forme dans BLIS et OpenBLAS.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
pub(super) fn answer(network: &Network, rows: &[&[f32]], w: usize, windows: &[Window; GROUP], out: &mut [f32]) {
    let (weights, bias) = (&network.weights[..], &network.bias[..]);
    let neurons = bias.len();
    assert!(neurons.is_multiple_of(16) && out.len() == GROUP * neurons && w.is_multiple_of(4));
    assert!(weights.len() == rows.len() * w * neurons);
    assert!(rows.iter().all(|row| windows.iter().all(|window| window.left + w <= row.len())));
    for n in (0..neurons).step_by(16) {
        let mut sums = [[_mm256_setzero_ps(); 2]; GROUP];
        let mut weights = weights[n..].as_ptr();
        for row in rows {
            let mut pixels = windows.each_ref().map(|window| row.as_ptr().wrapping_add(window.left));
            for _ in 0..w / 4 {
                for c in 0..4 {
                    // SAFETY : on avance de w colonnes, dans des fenêtres qu'on vient de vérifier, et de
                    // `neurons` poids à chacune ; n + 16 <= neurons.
                    unsafe {
                        let (w0, w1) = (_mm256_loadu_ps(weights), _mm256_loadu_ps(weights.add(8)));
                        for (pixels, sums) in pixels.iter().zip(&mut sums) {
                            let v = _mm256_set1_ps(*pixels.add(c));
                            sums[0] = _mm256_fmadd_ps(w0, v, sums[0]);
                            sums[1] = _mm256_fmadd_ps(w1, v, sums[1]);
                        }
                    }
                    weights = weights.wrapping_add(neurons);
                }
                pixels = pixels.map(|pixels| pixels.wrapping_add(4));
            }
        }
        for (p, sums) in sums.iter().enumerate() {
            let inverse = _mm256_set1_ps(windows[p].inverse);
            for (j, &sum) in sums.iter().enumerate() {
                let n = n + 8 * j;
                // SAFETY : n + 8 <= neurons, et `out` tient GROUP fois `neurons`.
                unsafe {
                    let v = _mm256_fmadd_ps(inverse, sum, _mm256_loadu_ps(bias.as_ptr().add(n)));
                    _mm256_storeu_ps(out.as_mut_ptr().add(p * neurons + n), v);
                }
            }
        }
    }
}

/// `Network::answer` en 32 bits, où le même processeur n'offre que huit de ses seize registres : six sommes, un poids
/// et un pixel les prennent tous. Huit neurones à la fois, donc, et non plus seize.
///
/// La boucle ne fait qu'une colonne par tour. Quand elle en faisait quatre, le compilateur mêlait leurs lectures,
/// n'avait plus assez de registres, et reprenait des sommes en mémoire : le noyau durait moitié plus longtemps.
#[cfg(target_arch = "x86")]
#[target_feature(enable = "avx2,fma")]
pub(super) fn answer(network: &Network, rows: &[&[f32]], w: usize, windows: &[Window; GROUP], out: &mut [f32]) {
    let (weights, bias) = (&network.weights[..], &network.bias[..]);
    let neurons = bias.len();
    assert!(neurons.is_multiple_of(8) && out.len() == GROUP * neurons);
    assert!(weights.len() == rows.len() * w * neurons);
    // La plus grande fenêtre a quarante-huit colonnes de six lignes.
    let mut room = [const { MaybeUninit::uninit() }; 48 * 6];
    let pixels = in_line(rows, w, windows, &mut room[..rows.len() * w]);
    for n in (0..neurons).step_by(8) {
        let mut sums = [_mm256_setzero_ps(); GROUP];
        let mut weights = weights[n..].as_ptr();
        for column in pixels {
            // SAFETY : on avance de `neurons` poids à chaque colonne, et il y a autant de colonnes de poids que de
            // pixels ; n + 8 <= neurons.
            let w = unsafe { _mm256_loadu_ps(weights) };
            for (sum, &v) in sums.iter_mut().zip(column) {
                *sum = _mm256_fmadd_ps(w, _mm256_set1_ps(v), *sum);
            }
            weights = weights.wrapping_add(neurons);
        }
        for (p, (&sum, window)) in sums.iter().zip(windows).enumerate() {
            // SAFETY : n + 8 <= neurons, et `out` tient GROUP fois `neurons`.
            unsafe {
                let v = _mm256_fmadd_ps(_mm256_set1_ps(window.inverse), sum, _mm256_loadu_ps(bias.as_ptr().add(n)));
                _mm256_storeu_ps(out.as_mut_ptr().add(p * neurons + n), v);
            }
        }
    }
}

/// Les pixels des six fenêtres à la file : la première colonne de chacune, puis la deuxième, et ainsi de suite. Une
/// seule adresse les suit alors tous, quand il en faudrait six, et que les registres d'adresses manquent aussi.
#[cfg(target_arch = "x86")]
#[inline]
#[target_feature(enable = "avx2,fma")]
fn in_line<'a>(
    rows: &[&[f32]],
    w: usize,
    windows: &[Window; GROUP],
    room: &'a mut [MaybeUninit<[f32; GROUP]>],
) -> &'a [[f32; GROUP]] {
    assert!(w.is_multiple_of(4) && room.len() == rows.len() * w);
    let mut out = room.as_mut_ptr().cast::<f32>();
    for row in rows {
        let from = windows.each_ref().map(|window| row[window.left..][..w].as_ptr());
        for c in (0..w).step_by(4) {
            // SAFETY : quatre colonnes de fenêtres qu'on vient de découper, dans les quatre places suivantes de `room`,
            // qui en a une par colonne.
            unsafe {
                let [a, b, c, d, e, f] = from.map(|from| _mm_loadu_ps(from.add(c)));
                let first = [_mm_unpacklo_ps(a, b), _mm_unpacklo_ps(c, d), _mm_unpacklo_ps(e, f)];
                let last = [_mm_unpackhi_ps(a, b), _mm_unpackhi_ps(c, d), _mm_unpackhi_ps(e, f)];
                // Deux colonnes, l'une dans les moitiés basses et l'autre dans les hautes.
                for [ab, cd, ef] in [first, last] {
                    _mm_storeu_ps(out, _mm_movelh_ps(ab, cd));
                    _mm_storel_pd(out.add(4).cast(), _mm_castps_pd(ef));
                    _mm_storeu_ps(out.add(6), _mm_movehl_ps(cd, ab));
                    _mm_storeh_pd(out.add(10).cast(), _mm_castps_pd(ef));
                    out = out.add(12);
                }
            }
        }
    }
    // SAFETY : chaque place vient d'être remplie.
    unsafe { room.assume_init_ref() }
}

/// `predict::conclude`, huit paires à la fois.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub(super) fn conclude(answers: &[f32], window: &Window) -> f32 {
    let (credits, proposals) = answers.split_at(answers.len() / 2);
    let (mut sums, mut totals) = (_mm256_setzero_ps(), _mm256_setzero_ps());
    for (credit, proposal) in credits.chunks_exact(8).zip(proposals.chunks_exact(8)) {
        // SAFETY : chaque morceau compte huit flottants.
        let (credit, proposal) =
            unsafe { (_mm256_loadu_ps(credit.as_ptr()), _mm256_loadu_ps(proposal.as_ptr())) };
        let credit = exponential8(credit);
        sums = _mm256_fmadd_ps(credit, elliott8(proposal), sums);
        totals = _mm256_add_ps(totals, credit);
    }
    let lanes = |v: __m256| {
        let mut lanes = [0f32; 8];
        // SAFETY : un tableau de huit flottants.
        unsafe { _mm256_storeu_ps(lanes.as_mut_ptr(), v) };
        lanes
    };
    average::<HwFma>(lanes(sums), lanes(totals), window)
}

/// Le nouveau trieur (`New::row`), huit pixels par tour.
#[target_feature(enable = "avx2,fma")]
pub(super) fn screen_row(p: &New, rows: &[&[f32]; 4], easy: &mut [u8]) {
    // Le dernier tour lit jusqu'à la colonne x + 13.
    assert!(rows.iter().all(|r| r.len() >= MARGIN + easy.len().next_multiple_of(8) + 6));
    let twice = |v: &[f32; 4]| {
        // SAFETY : quatre flottants.
        let v = unsafe { _mm_loadu_ps(v.as_ptr()) };
        _mm256_set_m128(v, v)
    };
    let (first_bias, last_bias) = (twice(&p.first_bias), twice(&p.last_bias));
    let last = p.last.each_ref().map(twice);
    for (x, easy) in (0..).step_by(8).zip(easy.chunks_mut(8)) {
        // SAFETY : les colonnes x - 6 à x + 13, vérifiées plus haut.
        let [a, b] = unsafe { first_layer(p, rows, MARGIN + x - 6) };
        // Les pixels x à x + 3 dans la moitié basse, les quatre suivants dans la haute : chacune
        // réunit les deux moitiés de son groupe.
        let sums = _mm256_add_ps(_mm256_permute2f128_ps::<0x20>(a, b), _mm256_permute2f128_ps::<0x31>(a, b));
        let first = elliott8(_mm256_add_ps(sums, first_bias));
        let last = _mm256_add_ps(sums_of_4(last.map(|w| _mm256_mul_ps(w, first))), last_bias);
        let above = _mm256_castps_si256(_mm256_cmp_ps::<_CMP_GT_OQ>(last, _mm256_setzero_ps()));
        let words = _mm_packs_epi32(_mm256_castsi256_si128(above), _mm256_extracti128_si256::<1>(above));
        let bytes = _mm_cvtsi128_si64(_mm_packs_epi16(words, words)).to_le_bytes();
        if let Ok(easy) = <&mut [u8; 8]>::try_from(&mut *easy) {
            *easy = bytes;
        } else {
            easy.copy_from_slice(&bytes[..easy.len()]);
        }
    }
}

/// La première couche pour deux groupes de quatre pixels, dont les fenêtres commencent aux colonnes
/// `left` et `left + 4` : la voie n de la moitié basse rend les produits 0 à 3 du neurone n, réunis,
/// et celle de la moitié haute les produits 4 à 7.
///
/// Les deux groupes vont de front, pour que chaque poids lu serve deux fois. Les poids n'entrent pas
/// tous dans les registres, et leurs lectures limitaient la boucle.
///
/// # Safety
/// Chaque ligne a au moins `left + 20` colonnes.
#[inline]
#[target_feature(enable = "avx2,fma")]
unsafe fn first_layer(p: &New, rows: &[&[f32]; 4], left: usize) -> [__m256; 2] {
    let mut sums = [[_mm256_setzero_ps(); 4]; 2];
    for half in [0, 8] {
        for (r, row) in rows.iter().enumerate() {
            for (n, weights) in p.first.iter().enumerate() {
                // SAFETY : la moitié d'une ligne, sur les 64 poids du neurone.
                let w = unsafe { _mm256_loadu_ps(weights.as_ptr().add(16 * r + half)) };
                for (group, sums) in sums.iter_mut().enumerate() {
                    // SAFETY : garanti par l'appelant.
                    let v = unsafe { _mm256_loadu_ps(row.as_ptr().add(left + half + 4 * group)) };
                    sums[n] = _mm256_fmadd_ps(w, v, sums[n]);
                }
            }
        }
    }
    sums.map(|sums| sums_of_4(sums))
}

/// Dans chaque moitié de 128 bits, la voie n rend la somme des quatre voies de `v[n]`, prises deux par
/// deux.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn sums_of_4(v: [__m256; 4]) -> __m256 {
    let (a, b) = (_mm256_unpacklo_ps(v[0], v[1]), _mm256_unpackhi_ps(v[0], v[1]));
    let (c, d) = (_mm256_unpacklo_ps(v[2], v[3]), _mm256_unpackhi_ps(v[2], v[3]));
    // Les voies 0, 1, 2 et 3 des quatre registres.
    let (l0, l1) = (_mm256_shuffle_ps::<0x44>(a, c), _mm256_shuffle_ps::<0xee>(a, c));
    let (l2, l3) = (_mm256_shuffle_ps::<0x44>(b, d), _mm256_shuffle_ps::<0xee>(b, d));
    _mm256_add_ps(_mm256_add_ps(l0, l1), _mm256_add_ps(l2, l3))
}

#[cfg(test)]
mod tests {
    use super::super::arith::{elliott, exponential};
    use super::*;
    use crate::fma::SoftFma;
    use crate::test_util::Lcg;

    #[test]
    fn functions_match_base() {
        if !available() {
            return;
        }
        let mut draws = Lcg(7);
        let mut x: Vec<f32> = (0..80_000).map(|i| draws.around([0.01, 3.0, 30.0, 200.0][i % 4])).collect();
        x.extend([0.0, -0.0, 80.0, -80.0, 79.99999, 80.00001, 1e6, -1e6]);
        for x in x.chunks_exact(8) {
            let same = |eight: unsafe fn(__m256) -> __m256, one: fn(f32) -> f32| {
                let mut got = [0f32; 8];
                // SAFETY : on vient de vérifier qu'AVX2 et FMA sont là ; huit flottants lus, huit écrits.
                unsafe { _mm256_storeu_ps(got.as_mut_ptr(), eight(_mm256_loadu_ps(x.as_ptr()))) };
                got.iter().zip(x).all(|(got, &x)| got.to_bits() == one(x).to_bits())
            };
            assert!(same(elliott8, elliott::<SoftFma>) && same(exponential8, exponential::<SoftFma>), "{x:?}");
        }
    }
}
