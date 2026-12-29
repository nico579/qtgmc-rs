//! Le chemin d'EEDI3 en NEON : le calcul de `path`, qui explique les coûts et leur parcours.
//!
//! Deux choses y gagnent du temps. Les directions se calculent en tout point, même là où elles
//! sortent de la ligne : des marges absorbent ces lectures, et un coût infini écarte ensuite ces
//! directions, si bien que les boucles n'ont pas de bord. Et d'un point au suivant, les meilleurs coûts
//! restent dans les registres, où un décalage donne ceux des directions voisines.
//!
//! Il ne lit que des octets : au-delà de 8 bits, le code de base fait le travail.

use super::Eedi3;
use super::path::{Lines, PAD, TILE};
use crate::simd::neon::load;
use std::arch::aarch64::*;

/// Les tampons du calcul d'une ligne, les mêmes que ceux de `Scratch`, aux marges près.
#[derive(Default)]
pub(super) struct Buffers {
    gaps: Vec<u16>,
    sums: Vec<u16>,
    totals: Vec<u16>,
    costs: Vec<f32>,
    steps: Vec<i32>,
}

/// Les tailles d'une ligne de `w` points.
#[derive(Clone, Copy)]
struct Size {
    w: usize,
    /// Combien de directions, et combien de registres de quatre pour les tenir.
    count: usize,
    regs: usize,
    /// La longueur d'une ligne de `totals`.
    pitch: usize,
}

/// Il faut assez de directions pour remplir un registre.
pub(super) fn handles(e: &Eedi3) -> bool {
    e.mdis >= 2
}

/// `Eedi3::path`.
pub(super) fn path(e: &Eedi3, lines: &Lines, b: &mut Buffers, out: &mut [i8]) {
    assert!(handles(e) && out.len() == lines.w);
    let s = prepare(e, lines, b);
    // SAFETY : NEON fait partie du socle aarch64.
    unsafe { walk(e, lines, b, s) };
    let mut u = 0;
    for x in (0..s.w).rev() {
        out[x] = u as i8;
        u += b.steps[(x * 4 * s.regs + e.mdis).wrapping_add_signed(u as isize)];
    }
}

/// Met les tampons à la taille de la ligne, et y calcule les sommes de chaque direction.
fn prepare(e: &Eedi3, lines: &Lines, b: &mut Buffers) -> Size {
    let (w, count) = (lines.w, 2 * e.mdis + 1);
    let s = Size { w, count, regs: count.div_ceil(4), pitch: w.next_multiple_of(8) + 8 };
    b.gaps.resize(w + 2 * PAD, 0);
    b.sums.resize(w + 2 * PAD, 0);
    b.totals.resize(s.pitch * count, 0);
    b.costs.resize(TILE * 4 * s.regs, f32::INFINITY);
    b.steps.resize(w * 4 * s.regs, 0);
    for r in 0..count {
        // SAFETY : NEON fait partie du socle aarch64.
        unsafe { resemblance(e, lines, b, s, r) };
    }
    s
}

/// `Eedi3::resemblance`, pour la direction de rang `r`, en tout point de la ligne.
#[target_feature(enable = "neon")]
fn resemblance(e: &Eedi3, lines: &Lines, b: &mut Buffers, s: Size, r: usize) {
    let (w, u) = (s.w as isize, r as isize - e.mdis as isize);
    // Un pixel contre un pixel, à partir du point -nrad, de chacune des quatre lignes à la suivante.
    let n = (s.w + 2 * e.nrad).next_multiple_of(16);
    let line = |k: usize, shift: isize| &lines.data[(lines.start(k) - e.nrad).wrapping_add_signed(shift)..][..n];
    let pairs = [0, 1, 2].map(|k| (line(k, u), line(k + 1, -u)));
    let gaps = &mut b.gaps[..n];
    for x in (0..n).step_by(16) {
        let (mut low, mut high) = (vdupq_n_u16(0), vdupq_n_u16(0));
        for (above, below) in pairs {
            // SAFETY : x + 16 <= n, la longueur de ces tranches.
            let (a, b) = unsafe { (load(above, x), load(below, x)) };
            low = vabal_u8(low, vget_low_u8(a), vget_low_u8(b));
            high = vabal_high_u8(high, a, b);
        }
        // SAFETY : x + 16 <= n, la longueur de `gaps`.
        unsafe {
            vst1q_u16(gaps.as_mut_ptr().add(x), low);
            vst1q_u16(gaps.as_mut_ptr().add(x + 8), high);
        }
    }
    // Un voisinage contre un voisinage.
    let n = s.w.next_multiple_of(8);
    let (gaps, sums) = (&b.gaps[..n + 2 * e.nrad], &mut b.sums[PAD..][..n]);
    match e.nrad {
        0 => sliding_sums::<1>(gaps, sums),
        1 => sliding_sums::<3>(gaps, sums),
        2 => sliding_sums::<5>(gaps, sums),
        _ => sliding_sums::<7>(gaps, sums),
    }
    // Le voisinage du point x, et ceux des deux bouts. Chaque plage déborde un peu sur la suivante, qui
    // la recouvre.
    let mut add = |from: isize, to: isize, i: isize, j: isize| {
        for x in (from.max(0)..to.min(w)).step_by(8) {
            // SAFETY : x < w et |décalages| <= 40 : tout tient dans les marges de `sums` et dans la
            // ligne de `totals`, plus longue de huit que w arrondi.
            unsafe {
                let at = |shift: isize| vld1q_u16(b.sums.as_ptr().offset(PAD as isize + x + shift));
                let sum = vaddq_u16(vaddq_u16(at(0), at(i)), at(j));
                vst1q_u16(b.totals.as_mut_ptr().add(r * s.pitch + x as usize), sum);
            }
        }
    };
    let a = u.abs();
    let (left, right) = (2 * a, if u > 0 { w } else { w - 2 * a });
    let both = if left < right { a } else { 0 };
    add(0, left.min(right), a, a);
    add(left.min(right), left.max(right), -both, both);
    add(left.max(right), w, -a, -a);
}

/// Les sommes de N écarts consécutifs, la première commençant en `gaps[0]`.
#[target_feature(enable = "neon")]
fn sliding_sums<const N: usize>(gaps: &[u16], sums: &mut [u16]) {
    let n = sums.len();
    assert!(n.is_multiple_of(8) && gaps.len() + 1 == n + N);
    for x in (0..n).step_by(8) {
        // SAFETY : x + 8 <= n, et `gaps` a N - 1 éléments de plus.
        unsafe {
            let mut sum = vld1q_u16(gaps.as_ptr().add(x));
            for k in 1..N {
                sum = vaddq_u16(sum, vld1q_u16(gaps.as_ptr().add(x + k)));
            }
            vst1q_u16(sums.as_mut_ptr().add(x), sum);
        }
    }
}

/// La programmation dynamique, tranche après tranche. `prev` tient les coûts des meilleurs chemins au
/// point précédent, entre deux registres infinis.
#[target_feature(enable = "neon")]
fn walk(e: &Eedi3, lines: &Lines, b: &mut Buffers, s: Size) {
    const MOST: usize = (2 * 40 + 1usize).div_ceil(4);
    let (regs, row_len) = (s.regs, 4 * s.regs);
    assert!(regs <= MOST);
    let (none, gamma, one) = (vdupq_n_f32(f32::INFINITY), vdupq_n_f32(e.gamma), vdupq_n_s32(1));
    let mut prev = [none; MOST + 2];
    for x0 in (0..s.w).step_by(TILE) {
        costs(e, lines, b, s, x0);
        for x in x0..(x0 + TILE).min(s.w) {
            let costs = &b.costs[(x - x0) * row_len..][..row_len];
            let steps = &mut b.steps[x * row_len..][..row_len];
            let mut left = none;
            for k in 0..regs {
                let (same, right) = (prev[k + 1], prev[k + 2]);
                let below = vaddq_f32(vextq_f32::<3>(left, same), gamma);
                let above = vaddq_f32(vextq_f32::<1>(same, right), gamma);
                // SAFETY : 4k + 4 <= row_len.
                let cost = unsafe { vld1q_f32(costs.as_ptr().add(4 * k)) };
                // Le pas : -1, sauf si rester coûte moins ; 1 si monter coûte moins encore. À
                // égalité, la plus petite direction l'emporte.
                let down = vreinterpretq_s32_u32(vcgeq_f32(same, below));
                let best = vminq_f32(same, below);
                let step = vbslq_s32(vcltq_f32(above, best), one, down);
                let total = vaddq_f32(vminq_f32(best, above), cost);
                // Au premier point, aucun chemin ne précède : la direction nulle, seule de coût fini,
                // commence.
                prev[k + 1] = if x == 0 { cost } else { total };
                // SAFETY : 4k + 4 <= row_len.
                unsafe { vst1q_s32(steps.as_mut_ptr().add(4 * k), step) };
                left = same;
            }
        }
    }
}

/// `Eedi3::costs`, pour la tranche qui commence au point x0. Les places en trop du dernier registre
/// gardent un coût infini.
#[target_feature(enable = "neon")]
fn costs(e: &Eedi3, lines: &Lines, b: &mut Buffers, s: Size, x0: usize) {
    let row_len = 4 * s.regs;
    for r in (0..s.count).step_by(4) {
        let r = r.min(s.count - 4);
        for x in (x0..s.w.min(x0 + TILE)).step_by(8) {
            let costs = |r: usize| {
                let u = r as isize - e.mdis as isize;
                // SAFETY : les pixels x + u et x - u et leurs sept suivants tiennent dans les marges
                // de `lines` ; x + 8 <= pitch.
                unsafe {
                    let at = |k: usize, shift: isize| {
                        vld1_u8(lines.data.as_ptr().add(lines.start(k) + x).offset(shift))
                    };
                    let middle = vrhadd_u8(at(1, u), at(2, -u));
                    let apart = vabal_u8(vabdl_u8(at(1, 0), middle), at(2, 0), middle);
                    let total = vld1q_u16(b.totals.as_ptr().add(r * s.pitch + x));
                    let length = vdupq_n_f32(e.beta * u.unsigned_abs() as f32);
                    let cost = |total, apart| {
                        let rest = vfmaq_n_f32(length, vcvtq_f32_u32(apart), e.rest);
                        vfmaq_n_f32(rest, vcvtq_f32_u32(total), e.alpha)
                    };
                    [
                        cost(vmovl_u16(vget_low_u16(total)), vmovl_u16(vget_low_u16(apart))),
                        cost(vmovl_high_u16(total), vmovl_high_u16(apart)),
                    ]
                }
            };
            let (a, b1, c, d) = (costs(r), costs(r + 1), costs(r + 2), costs(r + 3));
            for half in 0..2 {
                let points = transpose([a[half], b1[half], c[half], d[half]]);
                let out = &mut b.costs[(x - x0 + 4 * half) * row_len + r..][..3 * row_len + 4];
                for (i, p) in points.into_iter().enumerate() {
                    // SAFETY : i <= 3, et quatre éléments suivent i·row_len.
                    unsafe { vst1q_f32(out.as_mut_ptr().add(i * row_len), p) };
                }
            }
        }
    }
    for (x, row) in (x0..s.w).zip(b.costs.chunks_exact_mut(row_len)) {
        let longest = x.min(s.w - 1 - x);
        if longest < e.mdis {
            row[..e.mdis - longest].fill(f32::INFINITY);
            row[e.mdis + longest + 1..].fill(f32::INFINITY);
        }
    }
}

/// Quatre registres vus comme les lignes d'un carré, rendus en colonnes.
#[inline]
#[target_feature(enable = "neon")]
fn transpose([a, b, c, d]: [float32x4_t; 4]) -> [float32x4_t; 4] {
    let (ac0, ac1) = (vzip1q_f32(a, c), vzip2q_f32(a, c));
    let (bd0, bd1) = (vzip1q_f32(b, d), vzip2q_f32(b, d));
    [vzip1q_f32(ac0, bd0), vzip2q_f32(ac0, bd0), vzip1q_f32(ac1, bd1), vzip2q_f32(ac1, bd1)]
}

#[cfg(test)]
mod tests {
    use super::super::Params;
    use super::super::path::Scratch;
    use super::*;
    use crate::fma::HwFma;
    use crate::pixel::Depth;
    use crate::test_util::Lcg;

    /// Les coûts d'une tranche sont ceux du code de base, bit pour bit. Le chemin seul, que compare
    /// l'essai de `path`, cacherait un arrondi de travers ou une direction de trop.
    #[test]
    fn costs_match_base() {
        let mut draws = Lcg(12);
        for w in [1, 2, 7, 9, 31, 40, 97] {
            for (mdis, nrad) in [(2, 0), (5, 1), (8, 2), (20, 2), (40, 3)] {
                let params = Params { mdis, nrad, alpha: 0.37, beta: 0.21, ..Params::default() };
                let e = Eedi3::new(&params, Depth::EIGHT).unwrap();
                let mut s = Scratch::<u8>::new(&e, w);
                s.lines.data.fill_with(|| if draws.below(4) == 0 { 255 } else { draws.below(200) as u8 });
                let mut b = Buffers::default();
                let size = prepare(&e, &s.lines, &mut b);
                (0..size.count).for_each(|r| e.resemblance(&mut s, r));
                for first in (0..w).step_by(TILE) {
                    e.costs::<HwFma, _>(&mut s, first);
                    // SAFETY : NEON fait partie du socle aarch64.
                    unsafe { costs(&e, &s.lines, &mut b, size, first) };
                    for x in 0..TILE.min(w - first) {
                        let want = &s.costs[x * size.count..][..size.count];
                        for (r, got) in b.costs[x * 4 * size.regs..][..4 * size.regs].iter().enumerate() {
                            let want = want.get(r).copied().unwrap_or(f32::INFINITY);
                            let what = format!("{w} pixels, mdis {mdis}, point {}, direction {r}", first + x);
                            assert_eq!(got.to_bits(), want.to_bits(), "{what}");
                        }
                    }
                }
            }
        }
    }
}
