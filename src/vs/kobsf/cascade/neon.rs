//! Les lignes de la cascade en NEON : le pendant de `avx2`. Tout y reste sur des octets, seize par
//! instruction, sauf la moyenne des huit voisins. Les bords passent par le même code : le dernier
//! lot de seize chevauche le précédent.

use crate::simd::neon::{by_16, load, store};
use std::arch::aarch64::*;

pub(super) fn handles(w: usize) -> bool {
    w >= 18
}

/// MakeDiff : a - b + 128, borné à un octet. L'une des deux soustractions saturées vaut
/// toujours zéro.
#[target_feature(enable = "neon")]
pub(super) fn difference(a: &[u8], b: &[u8], out: &mut [u8]) {
    let n = out.len();
    assert!(n >= 16 && a.len() == n && b.len() == n);
    // SAFETY : `by_16` rend x + 16 <= n.
    by_16(n, |x| unsafe {
        let (a, b) = (load(a, x), load(b, x));
        let above = vqaddq_u8(vqsubq_u8(a, b), vdupq_n_u8(128));
        store(out, x, vqsubq_u8(above, vqsubq_u8(b, a)));
    });
}

/// Le minimum et le maximum de N lignes, colonne par colonne.
#[target_feature(enable = "neon")]
pub(super) fn extremes<const N: usize>(rows: [&[u8]; N], low: &mut [u8], high: &mut [u8]) {
    let n = low.len();
    assert!(n >= 16 && high.len() == n && rows.iter().all(|r| r.len() == n));
    // SAFETY : `by_16` rend x + 16 <= n.
    by_16(n, |x| unsafe {
        let mut min = load(rows[0], x);
        let mut max = min;
        for r in &rows[1..] {
            let v = load(r, x);
            min = vminq_u8(min, v);
            max = vmaxq_u8(max, v);
        }
        store(low, x, min);
        store(high, x, max);
    });
}

/// Deflate de `low` et Inflate de `high`, sans leurs deux colonnes de bord.
#[target_feature(enable = "neon")]
pub(super) fn deflate_inflate_inner(low: [&[u8]; 3], high: [&[u8]; 3], crests: &mut [u8], hollows: &mut [u8]) {
    let n = crests.len();
    assert!(n >= 18 && hollows.len() == n && low.iter().chain(&high).all(|r| r.len() == n));
    // SAFETY : `by_16` rend x + 16 <= n - 2 ; on lit donc jusqu'à la colonne n - 1, et l'on écrit
    // de la deuxième à l'avant-dernière.
    by_16(n - 2, |x| unsafe {
        store(crests, x + 1, vminq_u8(load(low[1], x + 1), neighbours_mean(low, x)));
        store(hollows, x + 1, vmaxq_u8(load(high[1], x + 1), neighbours_mean(high, x)));
    });
}

/// La moyenne arrondie des huit voisins des colonnes x + 1 à x + 16.
///
/// # Safety
/// x + 18 <= la longueur des lignes.
#[inline]
#[target_feature(enable = "neon")]
unsafe fn neighbours_mean([a, b, c]: [&[u8]; 3], x: usize) -> uint8x16_t {
    // SAFETY : garanti par l'appelant.
    let pairs = unsafe {
        [
            [load(a, x), load(a, x + 1)],
            [load(a, x + 2), load(b, x)],
            [load(b, x + 2), load(c, x)],
            [load(c, x + 1), load(c, x + 2)],
        ]
    };
    let mut sum = [vdupq_n_u16(0); 2];
    for [p, q] in pairs {
        sum[0] = vaddq_u16(sum[0], vaddl_u8(vget_low_u8(p), vget_low_u8(q)));
        sum[1] = vaddq_u16(sum[1], vaddl_high_u8(p, q));
    }
    vrshrn_high_n_u16::<3>(vrshrn_n_u16::<3>(sum[0]), sum[1])
}

/// La fin de la cascade : le maximum des N lignes de `crests`, qui achève l'ouverture, le minimum
/// de celles de `hollows`, qui achève la fermeture, puis la correction de `super::super::give_back`
/// et son ajout à l'image.
#[target_feature(enable = "neon")]
pub(super) fn give_back<const N: usize>(
    smooth: &[u8],
    diff: &[u8],
    crests: [&[u8]; N],
    hollows: [&[u8]; N],
    out: &mut [u8],
) {
    let n = out.len();
    assert!(n >= 16 && smooth.len() == n && diff.len() == n && crests.iter().chain(&hollows).all(|r| r.len() == n));
    // SAFETY : `by_16` rend x + 16 <= n.
    by_16(n, |x| unsafe {
        let (mut c1, mut c2) = (load(crests[0], x), load(hollows[0], x));
        for (o, c) in crests[1..].iter().zip(&hollows[1..]) {
            c1 = vmaxq_u8(c1, load(o, x));
            c2 = vminq_u8(c2, load(c, x));
        }
        let (d, mid) = (load(diff, x), vdupq_n_u8(128));
        // d < 129 ? d : max(c1, 128), puis r > 127 ? r : min(c2, 128).
        let r = vbslq_u8(vcgtq_u8(d, mid), vmaxq_u8(c1, mid), d);
        let r = vbslq_u8(vcgeq_u8(r, mid), r, vminq_u8(c2, mid));
        // MergeDiff : usqadd ajoute r - 128, signé, à un octet qui ne l'est pas, et borne.
        store(out, x, vsqaddq_u8(load(smooth, x), vreinterpretq_s8_u8(veorq_u8(r, mid))));
    });
}
