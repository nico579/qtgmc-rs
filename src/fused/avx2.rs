//! Les lignes de `fused` en AVX2, trente-deux pixels par tour.

use crate::simd::avx2::{by_32, load, narrow, store, wide};
use crate::vs::around::avx2::{column_sums, conv121_16, sixteen};
use crate::vs::blend::avx2::merge;
use std::arch::x86_64::*;

/// Vrai si ces lignes peuvent traiter `n` pixels ; il en faut deux de plus à `sharpen_inner`, et
/// FMA.
pub(super) fn handles(n: usize) -> bool {
    n >= 32 && std::is_x86_feature_detected!("avx2")
}

pub(super) fn handles_sharpen(n: usize) -> bool {
    n >= 34 && std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma")
}

type Wide = [__m256i; 2];

#[inline]
#[target_feature(enable = "avx2")]
fn add(a: Wide, b: Wide) -> Wide {
    [_mm256_add_epi16(a[0], b[0]), _mm256_add_epi16(a[1], b[1])]
}

/// Un tiers et un cinquième sur 15 bits. La moyenne de trois ou de cinq octets ne tombe jamais au
/// milieu de deux entiers, et l'erreur de ces poids reste bien au-dessous de ce qui l'en sépare :
/// pmulhrsw rend l'entier juste.
const THIRD: i16 = 10923;
const FIFTH: i16 = 6554;

#[inline]
#[target_feature(enable = "avx2")]
fn scale(s: Wide, k: __m256i) -> Wide {
    [_mm256_mulhrs_epi16(s[0], k), _mm256_mulhrs_epi16(s[1], k)]
}

#[target_feature(enable = "avx2")]
pub(super) fn average3_row(r: [&[u8]; 3], out: &mut [u8], w1: i16) {
    let n = out.len();
    assert!(n >= 32 && r.iter().all(|r| r.len() == n));
    let (third, w1) = (_mm256_set1_epi16(THIRD), _mm256_set1_epi16(w1));
    // SAFETY : `by_32` rend x + 32 <= n.
    by_32(n, |x| unsafe {
        let (a, b, c) = (wide(load(r[0], x)), wide(load(r[1], x)), wide(load(r[2], x)));
        store(out, x, narrow(merge(scale(add(add(a, b), c), third), b, w1)));
    });
}

#[target_feature(enable = "avx2")]
pub(super) fn average5_row(r: [&[u8]; 5], out: &mut [u8], w1: i16, w2: i16) {
    let n = out.len();
    assert!(n >= 32 && r.iter().all(|r| r.len() == n));
    let (third, fifth) = (_mm256_set1_epi16(THIRD), _mm256_set1_epi16(FIFTH));
    let (w1, w2) = (_mm256_set1_epi16(w1), _mm256_set1_epi16(w2));
    // SAFETY : `by_32` rend x + 32 <= n.
    by_32(n, |x| unsafe {
        let (b, c, d) = (wide(load(r[1], x)), wide(load(r[2], x)), wide(load(r[3], x)));
        let s3 = add(add(b, c), d);
        let s5 = add(add(s3, wide(load(r[0], x))), wide(load(r[4], x)));
        store(out, x, narrow(merge(merge(scale(s3, third), scale(s5, fifth), w1), c, w2)));
    });
}

/// `search_expr` prend x + 0,49·(y - x) quand l'écart ne dépasse pas sept niveaux, x ± 2 au-delà.
/// 0,49 fois un écart de sept au plus n'est jamais à mi-chemin de deux entiers, et pmulhrsw
/// l'arrondit donc comme la division.
#[target_feature(enable = "avx2")]
pub(super) fn search_row(blurred: &[u8], sharp: &[u8], bobbed: &[u8], out: &mut [u8], w: i32) {
    let n = out.len();
    assert!(n >= 32 && [blurred, sharp, bobbed].iter().all(|r| r.len() == n));
    let (three, seven, two) = (_mm256_set1_epi8(3), _mm256_set1_epi16(7), _mm256_set1_epi16(2));
    let (w49, wm) = (_mm256_set1_epi16(16056), _mm256_set1_epi16(w as i16));
    // SAFETY : `by_32` rend x + 32 <= n.
    by_32(n, |x| unsafe {
        let (b, r) = (load(blurred, x), load(sharp, x));
        let s = match w {
            0 => wide(b),
            32768 => wide(r),
            _ => merge(wide(b), wide(r), wm),
        };
        // `tweak`.
        let low = _mm256_max_epu8(load(bobbed, x), _mm256_subs_epu8(r, three));
        let t = wide(_mm256_min_epu8(low, _mm256_adds_epu8(r, three)));
        let part = |s, t| {
            let d = _mm256_sub_epi16(t, s);
            let far = _mm256_cmpgt_epi16(_mm256_abs_epi16(d), seven);
            _mm256_add_epi16(s, _mm256_blendv_epi8(_mm256_mulhrs_epi16(d, w49), _mm256_sign_epi16(two, d), far))
        };
        store(out, x, narrow([part(s[0], t[0]), part(s[1], t[1])]));
    });
}

/// Le Merge de poids 0,5 est la moyenne arrondie de pavgb. Avec Precise, `b` est ramené à un niveau
/// au plus de cette moyenne.
#[target_feature(enable = "avx2")]
pub(super) fn vresharp_row(a: &[u8], b: &[u8], c: &[u8], out: &mut [u8], precise: bool) {
    let n = out.len();
    assert!(n >= 32 && [a, b, c].iter().all(|r| r.len() == n));
    let one = _mm256_set1_epi8(1);
    // SAFETY : `by_32` rend x + 32 <= n.
    by_32(n, |x| unsafe {
        let (a, b, c) = (load(a, x), load(b, x), load(c, x));
        let high = _mm256_max_epu8(_mm256_max_epu8(a, b), c);
        let low = _mm256_min_epu8(_mm256_min_epu8(a, b), c);
        let m = _mm256_avg_epu8(high, low);
        let near = _mm256_max_epu8(_mm256_min_epu8(b, _mm256_adds_epu8(m, one)), _mm256_subs_epu8(m, one));
        store(out, x, if precise { near } else { m });
    });
}

/// Les colonnes 1 à n - 2 ; `fused.rs` fait les deux autres. Seule cette expression garde ses
/// flottants, à cause de sharpAdj, que l'on choisit.
#[target_feature(enable = "avx2,fma")]
pub(super) fn sharpen_inner(row: &[u8], blur: [&[u8]; 3], sums: &mut [u16], out: &mut [u8], sharp_adj: f32) {
    let n = out.len();
    assert!(n >= 34 && sums.len() == n && row.len() == n);
    column_sums(blur, sums);
    let (adj, top, zero) = (_mm256_set1_ps(sharp_adj), _mm256_set1_ps(255.0), _mm256_setzero_si256());
    // Huit pixels : x + d·sharpAdj, borné à 255, puis arrondi ; `d` vient dans la moitié haute de
    // chaque entier. Sans la borne, une netteté démesurée donnerait zéro : au-delà de 2^31, cvtps
    // rend un négatif.
    let eight = |d: __m256i, x: __m256i| {
        let d = _mm256_cvtepi32_ps(_mm256_srai_epi32::<16>(d));
        _mm256_cvtps_epi32(_mm256_min_ps(_mm256_fmadd_ps(d, adj, _mm256_cvtepi32_ps(x)), top))
    };
    // Seize pixels, à partir de la colonne x + 1.
    let half = |x: usize| {
        // SAFETY : x + 18 <= n.
        let (x0, conv) = unsafe { (sixteen(row, x + 1), conv121_16(sums, x)) };
        let d = _mm256_sub_epi16(x0, conv);
        // L'autre borne, zéro, vient des deux packs, qui saturent.
        _mm256_packs_epi32(
            eight(_mm256_unpacklo_epi16(zero, d), _mm256_unpacklo_epi16(x0, zero)),
            eight(_mm256_unpackhi_epi16(zero, d), _mm256_unpackhi_epi16(x0, zero)),
        )
    };
    by_32(n - 2, |x| {
        let blur = _mm256_permute4x64_epi64::<0b11_01_10_00>(narrow([half(x), half(x + 16)]));
        // SAFETY : `by_32` rend x + 32 <= n - 2.
        unsafe { store(out, x + 1, blur) };
    });
}

#[target_feature(enable = "avx2")]
pub(super) fn merge_twice_row(a: &[u8], b: &[u8], c: &[u8], out: &mut [u8], w1: i16, w2: i16) {
    let n = out.len();
    assert!(n >= 32 && [a, b, c].iter().all(|r| r.len() == n));
    let (w1, w2) = (_mm256_set1_epi16(w1), _mm256_set1_epi16(w2));
    // SAFETY : `by_32` rend x + 32 <= n.
    by_32(n, |x| unsafe {
        let (a, b, e) = (wide(load(a, x)), wide(load(b, x)), wide(load(c, x)));
        store(out, x, narrow(merge(merge(a, b, w1), e, w2)));
    });
}

/// `c` borné entre le minimum et le maximum des N lignes de `refs`, à `ovs` près, un entier.
#[target_feature(enable = "avx2")]
pub(super) fn temporal_clamp_row<const N: usize>(c: &[u8], refs: [&[u8]; N], out: &mut [u8], ovs: u8) {
    let n = out.len();
    assert!(n >= 32 && c.len() == n && refs.iter().all(|r| r.len() == n));
    let ovs = _mm256_set1_epi8(ovs as i8);
    // SAFETY : `by_32` rend x + 32 <= n.
    by_32(n, |x| unsafe {
        let mut low = load(refs[0], x);
        let mut high = low;
        for r in &refs[1..] {
            let v = load(r, x);
            low = _mm256_min_epu8(low, v);
            high = _mm256_max_epu8(high, v);
        }
        let v = _mm256_min_epu8(load(c, x), _mm256_adds_epu8(high, ovs));
        store(out, x, _mm256_max_epu8(v, _mm256_subs_epu8(low, ovs)));
    });
}
