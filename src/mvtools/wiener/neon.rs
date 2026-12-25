//! Le filtre au demi-pixel en NEON, pour les processeurs ARM.

use crate::simd::neon::{by_16, load, store};
use std::arch::aarch64::*;

/// Vrai si la ligne a au moins un lot de 16 pixels.
pub(super) fn handles(n: usize) -> bool {
    n >= 16
}

/// Le filtre, par lots de 16 pixels dont le dernier chevauche le précédent. Il est symétrique : on
/// ajoute d'abord les octets qui ont le même poids, et il ne reste que deux produits. `sqrshrun`
/// arrondit, divise par 32 et borne à un octet.
#[target_feature(enable = "neon")]
pub(super) fn wiener(out: &mut [u8], rows: [&[u8]; 6]) {
    let n = out.len();
    assert!(n >= 16 && rows.iter().all(|row| row.len() >= n));
    // Les sommes partielles peuvent faire le tour des 16 bits ; le total y tient.
    let sum = |af, be, cd| vreinterpretq_s16_u16(vmlsq_n_u16(vmlaq_n_u16(af, cd, 20), be, 5));
    let low = |a, b| vaddl_u8(vget_low_u8(a), vget_low_u8(b));
    // SAFETY : NEON fait partie du socle aarch64 ; `by_16` rend i + 16 <= n, et chaque rangée a n
    // pixels.
    by_16(n, |i| unsafe {
        let (a, b, c) = (load(rows[0], i), load(rows[1], i), load(rows[2], i));
        let (d, e, f) = (load(rows[3], i), load(rows[4], i), load(rows[5], i));
        let first = vqrshrun_n_s16::<5>(sum(low(a, f), low(b, e), low(c, d)));
        let second = sum(vaddl_high_u8(a, f), vaddl_high_u8(b, e), vaddl_high_u8(c, d));
        store(out, i, vqrshrun_high_n_s16::<5>(first, second));
    });
}
