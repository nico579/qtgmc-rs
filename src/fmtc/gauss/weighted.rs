//! Une ligne de sommes pondérées, le seul calcul des deux passes du flou.
//!
//! Dans la largeur, les neuf échantillons d'une sortie se suivent sur une ligne ; dans la hauteur, ils
//! sont l'un sous l'autre. Mais que la ligne se lise à neuf endroits, ou qu'il y ait neuf lignes, ce
//! sont neuf tranches, et le même calcul. Il s'écrit dans les instructions de chaque processeur, chez
//! `x86` et chez `neon`.

#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_feature = "sse2")]
mod x86;
#[cfg(target_arch = "aarch64")]
use neon as kernels;
#[cfg(target_feature = "sse2")]
use x86 as kernels;

use super::fir::{ONE, SHIFT, TAPS};

/// Chaque sortie x est la somme des `taps[k][x]`, multipliés chacun par le coefficient k, plus `add`,
/// en 4096es. S'il y a moins de coefficients que de tranches, les dernières ne comptent pas.
pub(super) fn weighted(taps: &[&[i16]; TAPS], coefs: &[i32], add: i32, out: &mut [i16]) {
    assert!((1..=TAPS).contains(&coefs.len()) && taps.iter().all(|t| t.len() == out.len()));
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    let done = kernels::weighted(taps, coefs, add, out);
    #[cfg(not(any(target_feature = "sse2", target_arch = "aarch64")))]
    let done = 0;
    weighted_from(done, taps, coefs, add, out);
}

/// `weighted` une sortie après l'autre, à partir de la `from`-ième.
fn weighted_from(from: usize, taps: &[&[i16]; TAPS], coefs: &[i32], add: i32, out: &mut [i16]) {
    for (x, o) in out.iter_mut().enumerate().skip(from) {
        let sum: i32 = coefs.iter().zip(taps).map(|(&c, t)| c * i32::from(t[x])).sum();
        // Arrondie, divisée par ONE, bornée.
        *o = ((sum + add + ONE / 2) >> SHIFT).clamp(-32768, 32767) as i16;
    }
}
