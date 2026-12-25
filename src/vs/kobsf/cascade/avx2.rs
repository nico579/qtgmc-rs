//! Les lignes de la cascade en AVX2. Tout y reste sur des octets, trente-deux par instruction, sauf
//! la moyenne des huit voisins, qui en demande seize. Les bords passent par le même code : le
//! dernier lot de trente-deux chevauche le précédent.

use crate::simd::avx2::{by_32, load, store};
use std::arch::x86_64::*;

pub(super) fn handles(w: usize) -> bool {
    w >= 34 && std::is_x86_feature_detected!("avx2")
}

/// MakeDiff : a - b + 128, borné à un octet. C'est la soustraction signée saturée
/// de a - 128 et b - 128.
#[target_feature(enable = "avx2")]
pub(super) fn difference(a: &[u8], b: &[u8], out: &mut [u8]) {
    let n = out.len();
    assert!(n >= 32 && a.len() == n && b.len() == n);
    let sign = _mm256_set1_epi8(-128);
    // SAFETY : `by_32` rend x + 32 <= n.
    by_32(n, |x| unsafe {
        let (a, b) = (_mm256_xor_si256(load(a, x), sign), _mm256_xor_si256(load(b, x), sign));
        store(out, x, _mm256_xor_si256(_mm256_subs_epi8(a, b), sign));
    });
}

/// Le minimum et le maximum de N lignes, colonne par colonne.
#[target_feature(enable = "avx2")]
pub(super) fn extremes<const N: usize>(rows: [&[u8]; N], low: &mut [u8], high: &mut [u8]) {
    let n = low.len();
    assert!(n >= 32 && high.len() == n && rows.iter().all(|r| r.len() == n));
    // SAFETY : `by_32` rend x + 32 <= n.
    by_32(n, |x| unsafe {
        let mut min = load(rows[0], x);
        let mut max = min;
        for r in &rows[1..] {
            let v = load(r, x);
            min = _mm256_min_epu8(min, v);
            max = _mm256_max_epu8(max, v);
        }
        store(low, x, min);
        store(high, x, max);
    });
}

/// Deflate de `low` et Inflate de `high`, sans leurs deux colonnes de bord.
#[target_feature(enable = "avx2")]
pub(super) fn deflate_inflate_inner(low: [&[u8]; 3], high: [&[u8]; 3], crests: &mut [u8], hollows: &mut [u8]) {
    let n = crests.len();
    assert!(n >= 34 && hollows.len() == n && low.iter().chain(&high).all(|r| r.len() == n));
    // SAFETY : `by_32` rend x + 32 <= n - 2 ; on lit donc jusqu'à la colonne n - 1, et l'on écrit
    // de la deuxième à l'avant-dernière.
    by_32(n - 2, |x| unsafe {
        store(crests, x + 1, _mm256_min_epu8(load(low[1], x + 1), neighbours_mean(low, x)));
        store(hollows, x + 1, _mm256_max_epu8(load(high[1], x + 1), neighbours_mean(high, x)));
    });
}

/// La moyenne arrondie des huit voisins des colonnes x + 1 à x + 32.
///
/// # Safety
/// AVX2 présent, et x + 34 <= la longueur des lignes.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn neighbours_mean([a, b, c]: [&[u8]; 3], x: usize) -> __m256i {
    // SAFETY : garanti par l'appelant.
    let pairs = unsafe {
        [
            [load(a, x), load(a, x + 1)],
            [load(a, x + 2), load(b, x)],
            [load(b, x + 2), load(c, x)],
            [load(c, x + 1), load(c, x + 2)],
        ]
    };
    let one = _mm256_set1_epi8(1);
    let mut sum = [_mm256_set1_epi16(4); 2];
    for [p, q] in pairs {
        sum[0] = _mm256_add_epi16(sum[0], _mm256_maddubs_epi16(_mm256_unpacklo_epi8(p, q), one));
        sum[1] = _mm256_add_epi16(sum[1], _mm256_maddubs_epi16(_mm256_unpackhi_epi8(p, q), one));
    }
    _mm256_packus_epi16(_mm256_srli_epi16::<3>(sum[0]), _mm256_srli_epi16::<3>(sum[1]))
}

/// La fin de la cascade : le maximum des N lignes de `crests`, qui achève l'ouverture, le minimum
/// de celles de `hollows`, qui achève la fermeture, puis la correction de `super::super::give_back`
/// et son ajout à l'image.
#[target_feature(enable = "avx2")]
pub(super) fn give_back<const N: usize>(
    smooth: &[u8],
    diff: &[u8],
    crests: [&[u8]; N],
    hollows: [&[u8]; N],
    out: &mut [u8],
) {
    let n = out.len();
    assert!(n >= 32 && smooth.len() == n && diff.len() == n && crests.iter().chain(&hollows).all(|r| r.len() == n));
    // 128 en octets non signés, et le bit de signe.
    let mid = _mm256_set1_epi8(-128);
    // SAFETY : `by_32` rend x + 32 <= n.
    by_32(n, |x| unsafe {
        let (mut c1, mut c2) = (load(crests[0], x), load(hollows[0], x));
        for (o, c) in crests[1..].iter().zip(&hollows[1..]) {
            c1 = _mm256_max_epu8(c1, load(o, x));
            c2 = _mm256_min_epu8(c2, load(c, x));
        }
        let d = load(diff, x);
        // d < 129 ? d : max(c1, 128), puis r > 127 ? r : min(c2, 128), dont le bit de signe de r
        // décide.
        let low = _mm256_cmpeq_epi8(_mm256_min_epu8(d, mid), d);
        let r = _mm256_blendv_epi8(_mm256_max_epu8(c1, mid), d, low);
        let r = _mm256_blendv_epi8(_mm256_min_epu8(c2, mid), r, r);
        // MergeDiff : i + r - 128, borné à un octet.
        let sum = _mm256_adds_epi8(_mm256_xor_si256(load(smooth, x), mid), _mm256_xor_si256(r, mid));
        store(out, x, _mm256_xor_si256(sum, mid));
    });
}
