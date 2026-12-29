//! Les boucles de NNEDI3 en NEON, pour les processeurs ARM : le pendant d'`avx2`, quatre nombres à la
//! fois.
//!
//! Chaque voie enchaîne les opérations du code de base, dans le même ordre, avec la même estimation
//! de l'inverse et les mêmes multiplications-additions : les résultats sont les mêmes, bit pour bit.
//!
//! Un registre est deux fois plus étroit qu'en AVX2, mais il y en a deux fois plus, et quatre unités
//! de calcul au lieu de deux : à fréquence égale, un cœur va aussi vite, et le découpage reste donc le
//! même.

use super::arith::{EXP_ONE, EXP_POLYNOMIAL, EXP_SCALE};
use super::predict::{Network, Window, average};
use super::rows::MARGIN;
use super::screen::New;
use crate::fma::HwFma;
use crate::simd::neon::rcp_estimate4;
use std::arch::aarch64::*;

/// NEON fait partie du socle aarch64 : ces noyaux y servent toujours.
pub(super) fn available() -> bool {
    true
}

/// `elliott`, sur quatre voies.
#[inline]
#[target_feature(enable = "neon")]
fn elliott4(x: float32x4_t) -> float32x4_t {
    let one = vdupq_n_f32(1.0);
    let d = vaddq_f32(vabsq_f32(x), one);
    let r = rcp_estimate4(d);
    vmulq_f32(x, vfmaq_f32(r, r, vfmsq_f32(one, d, r)))
}

/// `exponential`, sur quatre voies.
#[inline]
#[target_feature(enable = "neon")]
fn exponential4(x: float32x4_t) -> float32x4_t {
    let size = vminnmq_f32(vabsq_f32(x), vdupq_n_f32(80.0));
    let x = vbslq_f32(vdupq_n_u32(0x8000_0000), x, size);
    let bits = vcvtq_u32_f32(vfmaq_f32(vdupq_n_f32(EXP_ONE), vdupq_n_f32(EXP_SCALE), x));
    let exponent = vdupq_n_u32(0x7f80_0000);
    let power = vreinterpretq_f32_u32(vandq_u32(bits, exponent));
    // La mantisse, sous l'exposant de 1.
    let f = vbslq_f32(exponent, vdupq_n_f32(1.0), vreinterpretq_f32_u32(bits));
    let [p0, p1, p2, p3, p4] = EXP_POLYNOMIAL;
    let mut p = vdupq_n_f32(p4);
    for k in [p3, p2, p1, p0] {
        p = vfmaq_f32(vdupq_n_f32(k), f, p);
    }
    vmulq_f32(power, p)
}

/// La voie n rend la somme des quatre voies de `v[n]`, prises deux par deux.
#[inline]
#[target_feature(enable = "neon")]
fn sums_of_4(v: [float32x4_t; 4]) -> float32x4_t {
    vpaddq_f32(vpaddq_f32(v[0], v[1]), vpaddq_f32(v[2], v[3]))
}

/// `predict::sums`. Deux voies réunies cumulent au plus 72 pixels, ou 72 carrés : pour des octets, moins de
/// 2^24, et tout reste exact. Avec DEEP, un carré à lui seul peut aller jusqu'à 2^32 : ils se somment en
/// double.
#[inline]
#[target_feature(enable = "neon")]
pub(super) fn sums<const DEEP: bool>(rows: &[&[f32]], left: usize, w: usize) -> (f64, f64) {
    assert!(w.is_multiple_of(8));
    let halves = |v| [vcvt_f64_f32(vget_low_f32(v)), vcvt_high_f64_f32(v)];
    let (mut sum, mut squares) = ([vdupq_n_f32(0.0); 2], [vdupq_n_f32(0.0); 2]);
    let mut deep = [[vdupq_n_f64(0.0); 2]; 2];
    for row in rows {
        for v in row[left..][..w].chunks_exact(8) {
            for i in 0..2 {
                // SAFETY : huit flottants, lus en deux fois.
                let v = unsafe { vld1q_f32(v.as_ptr().add(4 * i)) };
                sum[i] = vaddq_f32(sum[i], v);
                if DEEP {
                    for (squares, v) in deep[i].iter_mut().zip(halves(v)) {
                        *squares = vfmaq_f64(*squares, v, v);
                    }
                } else {
                    squares[i] = vfmaq_f32(squares[i], v, v);
                }
            }
        }
    }
    let total = |[low, high]: [float64x2_t; 2]| vaddvq_f64(vaddq_f64(low, high));
    let both = |[a, b]: [float32x4_t; 2]| halves(vaddq_f32(a, b));
    let [[a, b], [c, d]] = deep;
    (total(both(sum)), total(if DEEP { [vaddq_f64(a, b), vaddq_f64(c, d)] } else { both(squares) }))
}

/// Combien de fenêtres `answer` juge à la fois.
pub(super) const GROUP: usize = 4;

/// `Network::answer`, seize neurones à la fois pour les quatre fenêtres : seize sommes en registres,
/// ce qu'il faut pour occuper quatre unités pendant les quatre cycles que dure une
/// multiplication-addition. Chaque poids n'est lu qu'une fois.
#[target_feature(enable = "neon")]
pub(super) fn answer(network: &Network, rows: &[&[f32]], w: usize, windows: &[Window; GROUP], out: &mut [f32]) {
    let (weights, bias) = (&network.weights[..], &network.bias[..]);
    let neurons = bias.len();
    assert!(neurons.is_multiple_of(16) && w.is_multiple_of(4) && out.len() == GROUP * neurons);
    assert!(weights.len() == rows.len() * w * neurons);
    assert!(rows.iter().all(|row| windows.iter().all(|window| window.left + w <= row.len())));
    for n in (0..neurons).step_by(16) {
        let mut sums = [[vdupq_n_f32(0.0); 4]; 4];
        for (r, row) in rows.iter().enumerate() {
            for c in (0..w).step_by(4) {
                // SAFETY : c + 4 <= w, dans des fenêtres qu'on vient de vérifier, et n + 16 <= neurons.
                unsafe {
                    let pixels = windows.each_ref().map(|window| vld1q_f32(row.as_ptr().add(window.left + c)));
                    let weights = |i: usize| weights.as_ptr().add((r * w + c + i) * neurons + n);
                    add_products::<0>(&mut sums, weights(0), &pixels);
                    add_products::<1>(&mut sums, weights(1), &pixels);
                    add_products::<2>(&mut sums, weights(2), &pixels);
                    add_products::<3>(&mut sums, weights(3), &pixels);
                }
            }
        }
        for (p, sums) in sums.iter().enumerate() {
            for (j, &sum) in sums.iter().enumerate() {
                let n = n + 4 * j;
                // SAFETY : n + 4 <= neurons, et `out` tient GROUP fois `neurons`.
                unsafe {
                    let v = vfmaq_n_f32(vld1q_f32(bias.as_ptr().add(n)), sum, windows[p].inverse);
                    vst1q_f32(out.as_mut_ptr().add(p * neurons + n), v);
                }
            }
        }
    }
}

/// Les poids d'un pixel dans seize neurones, à partir de `w`, multipliés par ce pixel, le `K`-ième de
/// chacune des quatre fenêtres, et ajoutés à leurs sommes.
///
/// # Safety
/// Seize flottants lisibles en `w`.
#[inline]
#[target_feature(enable = "neon")]
unsafe fn add_products<const K: i32>(sums: &mut [[float32x4_t; 4]; 4], w: *const f32, pixels: &[float32x4_t; 4]) {
    // SAFETY : garanti par l'appelant.
    let w: [float32x4_t; 4] = std::array::from_fn(|j| unsafe { vld1q_f32(w.add(4 * j)) });
    for (sums, &pixels) in sums.iter_mut().zip(pixels) {
        for (sum, &w) in sums.iter_mut().zip(&w) {
            *sum = vfmaq_laneq_f32::<K>(*sum, w, pixels);
        }
    }
}

/// `predict::conclude`, quatre paires à la fois, sur huit voies.
#[inline]
#[target_feature(enable = "neon")]
pub(super) fn conclude(answers: &[f32], window: &Window) -> f32 {
    let (credits, proposals) = answers.split_at(answers.len() / 2);
    let (mut sums, mut totals) = ([vdupq_n_f32(0.0); 2], [vdupq_n_f32(0.0); 2]);
    for (credit, proposal) in credits.chunks_exact(8).zip(proposals.chunks_exact(8)) {
        for i in 0..2 {
            // SAFETY : chaque morceau compte huit flottants, lus en deux fois.
            let (credit, proposal) = unsafe {
                (vld1q_f32(credit.as_ptr().add(4 * i)), vld1q_f32(proposal.as_ptr().add(4 * i)))
            };
            let credit = exponential4(credit);
            sums[i] = vfmaq_f32(sums[i], credit, elliott4(proposal));
            totals[i] = vaddq_f32(totals[i], credit);
        }
    }
    let lanes = |v: [float32x4_t; 2]| {
        let mut lanes = [0f32; 8];
        // SAFETY : un tableau de huit flottants, écrit en deux fois.
        unsafe {
            vst1q_f32(lanes.as_mut_ptr(), v[0]);
            vst1q_f32(lanes.as_mut_ptr().add(4), v[1]);
        }
        lanes
    };
    average::<HwFma>(lanes(sums), lanes(totals), window)
}

/// Le nouveau trieur (`New::row`), huit pixels par tour.
#[target_feature(enable = "neon")]
pub(super) fn screen_row(p: &New, rows: &[&[f32]; 4], easy: &mut [u8]) {
    // Le dernier tour lit jusqu'à la colonne x + 13.
    assert!(rows.iter().all(|r| r.len() >= MARGIN + easy.len().next_multiple_of(8) + 6));
    // SAFETY : quatre flottants par tableau.
    let load = |v: &[f32; 4]| unsafe { vld1q_f32(v.as_ptr()) };
    let (first_bias, last_bias) = (load(&p.first_bias), load(&p.last_bias));
    let last = p.last.each_ref().map(load);
    for (x, easy) in (0..).step_by(8).zip(easy.chunks_mut(8)) {
        // SAFETY : les colonnes x - 6 à x + 13, vérifiées plus haut.
        let sums = unsafe { first_layer(p, rows, MARGIN + x - 6) };
        let above = |sums: float32x4_t| {
            let first = elliott4(vaddq_f32(sums, first_bias));
            vmovn_u32(vcgtzq_f32(vaddq_f32(sums_of_4(last.map(|w| vmulq_f32(w, first))), last_bias)))
        };
        let verdict = vmovn_u16(vcombine_u16(above(sums[0]), above(sums[1])));
        let mut bytes = [0u8; 8];
        // SAFETY : huit octets.
        unsafe { vst1_u8(bytes.as_mut_ptr(), verdict) };
        if let Ok(easy) = <&mut [u8; 8]>::try_from(&mut *easy) {
            *easy = bytes;
        } else {
            easy.copy_from_slice(&bytes[..easy.len()]);
        }
    }
}

/// La première couche pour deux groupes de quatre pixels, dont les fenêtres commencent aux colonnes
/// `left` et `left + 4` : la voie n de chacune rend la somme du neurone n. Les deux vont de front, pour
/// que chaque poids lu serve deux fois.
///
/// # Safety
/// Chaque ligne a au moins `left + 20` colonnes.
#[inline]
#[target_feature(enable = "neon")]
unsafe fn first_layer(p: &New, rows: &[&[f32]; 4], left: usize) -> [float32x4_t; 2] {
    // Pour chaque groupe, les voies 0 à 3 des quatre neurones, puis les voies 4 à 7.
    let mut sums = [[[vdupq_n_f32(0.0); 4]; 2]; 2];
    for half in [0, 8] {
        for (r, row) in rows.iter().enumerate() {
            let pixels: [float32x4_t; 3] =
                // SAFETY : garanti par l'appelant.
                std::array::from_fn(|i| unsafe { vld1q_f32(row.as_ptr().add(left + half + 4 * i)) });
            for (n, weights) in p.first.iter().enumerate() {
                for m in 0..2 {
                    // SAFETY : la moitié d'une ligne, sur les 64 poids du neurone.
                    let w = unsafe { vld1q_f32(weights.as_ptr().add(16 * r + half + 4 * m)) };
                    sums[0][m][n] = vfmaq_f32(sums[0][m][n], w, pixels[m]);
                    sums[1][m][n] = vfmaq_f32(sums[1][m][n], w, pixels[m + 1]);
                }
            }
        }
    }
    sums.map(|[low, high]| vaddq_f32(sums_of_4(low), sums_of_4(high)))
}

#[cfg(test)]
mod tests {
    use super::super::arith::{elliott, exponential};
    use super::*;
    use crate::fma::SoftFma;
    use crate::test_util::Lcg;

    #[test]
    fn functions_match_base() {
        let mut draws = Lcg(7);
        let mut x: Vec<f32> = (0..80_000).map(|i| draws.around([0.01, 3.0, 30.0, 200.0][i % 4])).collect();
        x.extend([0.0, -0.0, 80.0, -80.0, 79.99999, 80.00001, 1e6, -1e6]);
        for x in x.chunks_exact(4) {
            let same = |four: unsafe fn(float32x4_t) -> float32x4_t, one: fn(f32) -> f32| {
                let mut got = [0f32; 4];
                // SAFETY : NEON fait partie du socle ; quatre flottants lus, quatre écrits.
                unsafe { vst1q_f32(got.as_mut_ptr(), four(vld1q_f32(x.as_ptr()))) };
                got.iter().zip(x).all(|(got, &x)| got.to_bits() == one(x).to_bits())
            };
            assert!(same(elliott4, elliott::<SoftFma>) && same(exponential4, exponential::<SoftFma>), "{x:?}");
        }
    }
}
