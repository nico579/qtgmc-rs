//! Les lignes de `fused` en NEON, seize pixels par tour.

use crate::simd::neon::{Wide, by_16, load, narrow, store, wide};
use crate::vs::around::neon::{column_sums, conv121_8};
use crate::vs::blend::neon::merge;
use std::arch::aarch64::*;

/// Vrai si ces lignes peuvent traiter `n` pixels ; deux de plus pour `sharpen_inner`.
pub(super) fn handles(n: usize) -> bool {
    n >= 16
}

pub(super) fn handles_sharpen(n: usize) -> bool {
    n >= 18
}

#[inline]
#[target_feature(enable = "neon")]
fn add(a: Wide, b: Wide) -> Wide {
    [vaddq_s16(a[0], b[0]), vaddq_s16(a[1], b[1])]
}

/// Un tiers et un cinquième sur 15 bits. La moyenne de trois ou de cinq octets ne tombe jamais au
/// milieu de deux entiers, et l'erreur de ces poids reste bien au-dessous de ce qui l'en sépare :
/// `sqrdmulh` rend l'entier juste.
const THIRD: i16 = 10923;
const FIFTH: i16 = 6554;

#[inline]
#[target_feature(enable = "neon")]
fn scale(s: Wide, k: i16) -> Wide {
    [vqrdmulhq_n_s16(s[0], k), vqrdmulhq_n_s16(s[1], k)]
}

#[target_feature(enable = "neon")]
pub(super) fn average3_row(r: [&[u8]; 3], out: &mut [u8], w1: i16) {
    let n = out.len();
    assert!(n >= 16 && r.iter().all(|r| r.len() == n));
    // SAFETY : `by_16` rend x + 16 <= n.
    by_16(n, |x| unsafe {
        let (a, b, c) = (wide(load(r[0], x)), wide(load(r[1], x)), wide(load(r[2], x)));
        let mean = scale(add(add(a, b), c), THIRD);
        store(out, x, narrow(merge(mean, b, vdupq_n_s16(w1))));
    });
}

#[target_feature(enable = "neon")]
pub(super) fn average5_row(r: [&[u8]; 5], out: &mut [u8], w1: i16, w2: i16) {
    let n = out.len();
    assert!(n >= 16 && r.iter().all(|r| r.len() == n));
    // SAFETY : `by_16` rend x + 16 <= n.
    by_16(n, |x| unsafe {
        let (b, c, d) = (wide(load(r[1], x)), wide(load(r[2], x)), wide(load(r[3], x)));
        let three = add(add(b, c), d);
        let five = add(add(three, wide(load(r[0], x))), wide(load(r[4], x)));
        let means = merge(scale(three, THIRD), scale(five, FIFTH), vdupq_n_s16(w1));
        store(out, x, narrow(merge(means, c, vdupq_n_s16(w2))));
    });
}

/// `search_expr` avance de x vers y : de deux niveaux si l'écart en dépasse sept, sinon de 0,49 fois
/// l'écart. Jusqu'à sept, ce produit s'arrondit à la moitié entière de l'écart.
#[target_feature(enable = "neon")]
pub(super) fn search_row(blurred: &[u8], sharp: &[u8], bobbed: &[u8], out: &mut [u8], w: i32) {
    let n = out.len();
    assert!(n >= 16 && [blurred, sharp, bobbed].iter().all(|r| r.len() == n));
    // SAFETY : `by_16` rend x + 16 <= n.
    by_16(n, |x| unsafe {
        let (b, r) = (load(blurred, x), load(sharp, x));
        let s = match w {
            0 => b,
            32768 => r,
            _ => narrow(merge(wide(b), wide(r), vdupq_n_s16(w as i16))),
        };
        // `tweak`.
        let near = within(load(bobbed, x), r, vdupq_n_u8(3));
        let gap = vabdq_u8(near, s);
        let step = vbslq_u8(vcgtq_u8(gap, vdupq_n_u8(7)), vdupq_n_u8(2), vshrq_n_u8::<1>(gap));
        store(out, x, within(near, s, step));
    });
}

/// `v` ramené à `d` niveaux au plus de `centre`.
#[inline]
#[target_feature(enable = "neon")]
fn within(v: uint8x16_t, centre: uint8x16_t, d: uint8x16_t) -> uint8x16_t {
    vminq_u8(vmaxq_u8(v, vqsubq_u8(centre, d)), vqaddq_u8(centre, d))
}

/// Le Merge de poids 0,5 est la moyenne arrondie de `urhadd`. Avec Precise, `b` est ramené à un
/// niveau au plus de cette moyenne.
#[target_feature(enable = "neon")]
pub(super) fn vresharp_row(a: &[u8], b: &[u8], c: &[u8], out: &mut [u8], precise: bool) {
    let n = out.len();
    assert!(n >= 16 && [a, b, c].iter().all(|r| r.len() == n));
    // SAFETY : `by_16` rend x + 16 <= n.
    by_16(n, |x| unsafe {
        let (a, b, c) = (load(a, x), load(b, x), load(c, x));
        let high = vmaxq_u8(vmaxq_u8(a, b), c);
        let low = vminq_u8(vminq_u8(a, b), c);
        let m = vrhaddq_u8(high, low);
        store(out, x, if precise { within(b, m, vdupq_n_u8(1)) } else { m });
    });
}

/// Les colonnes 1 à n - 2 ; `fused.rs` fait les deux autres. Seule cette expression garde ses
/// flottants, à cause de sharpAdj, que l'on choisit.
#[target_feature(enable = "neon")]
pub(super) fn sharpen_inner(row: &[u8], blur: [&[u8]; 3], sums: &mut [u16], out: &mut [u8], sharp_adj: f32) {
    let n = out.len();
    assert!(n >= 18 && sums.len() == n && row.len() == n);
    column_sums(blur, sums);
    // SAFETY : `by_16` rend x + 16 <= n - 2.
    by_16(n - 2, |x| unsafe {
        let x0 = load(row, x + 1);
        let low = sharpen_8(vmovl_u8(vget_low_u8(x0)), conv121_8(sums, x), sharp_adj);
        let high = sharpen_8(vmovl_high_u8(x0), conv121_8(sums, x + 8), sharp_adj);
        store(out, x + 1, vqmovn_high_u16(vqmovn_u16(low), high));
    });
}

/// x + (x - blur)·sharpAdj pour huit pixels. Les conversions bornent : `fcvtnu` rend zéro pour un
/// négatif, et le plus grand entier au-delà de 2^32 ; le retour à 8 bits ramène à 255 ce qui le
/// dépasse.
#[inline]
#[target_feature(enable = "neon")]
fn sharpen_8(x: uint16x8_t, blur: uint16x8_t, sharp_adj: f32) -> uint16x8_t {
    let d = vreinterpretq_s16_u16(vsubq_u16(x, blur));
    let four = |d: int32x4_t, x: uint32x4_t| vcvtnq_u32_f32(vfmaq_n_f32(vcvtq_f32_u32(x), vcvtq_f32_s32(d), sharp_adj));
    let low = four(vmovl_s16(vget_low_s16(d)), vmovl_u16(vget_low_u16(x)));
    vqmovn_high_u32(vqmovn_u32(low), four(vmovl_high_s16(d), vmovl_high_u16(x)))
}

#[target_feature(enable = "neon")]
pub(super) fn merge_twice_row(a: &[u8], b: &[u8], c: &[u8], out: &mut [u8], w1: i16, w2: i16) {
    let n = out.len();
    assert!(n >= 16 && [a, b, c].iter().all(|r| r.len() == n));
    // SAFETY : `by_16` rend x + 16 <= n.
    by_16(n, |x| unsafe {
        let (a, b, e) = (wide(load(a, x)), wide(load(b, x)), wide(load(c, x)));
        store(out, x, narrow(merge(merge(a, b, vdupq_n_s16(w1)), e, vdupq_n_s16(w2))));
    });
}

/// `c` borné entre le minimum et le maximum des N lignes de `refs`, à `ovs` près, un entier.
#[target_feature(enable = "neon")]
pub(super) fn temporal_clamp_row<const N: usize>(c: &[u8], refs: [&[u8]; N], out: &mut [u8], ovs: u8) {
    let n = out.len();
    assert!(n >= 16 && c.len() == n && refs.iter().all(|r| r.len() == n));
    // SAFETY : `by_16` rend x + 16 <= n.
    by_16(n, |x| unsafe {
        let mut low = load(refs[0], x);
        let mut high = low;
        for r in &refs[1..] {
            let v = load(r, x);
            low = vminq_u8(low, v);
            high = vmaxq_u8(high, v);
        }
        let v = vminq_u8(load(c, x), vqaddq_u8(high, vdupq_n_u8(ovs)));
        store(out, x, vmaxq_u8(v, vqsubq_u8(low, vdupq_n_u8(ovs))));
    });
}
