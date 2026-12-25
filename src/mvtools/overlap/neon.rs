//! Un bloc ajouté aux sommes, en NEON, pour les processeurs ARM. Le calcul est celui de `x86`, huit
//! pixels à la fois, mais de haut en bas puis de colonne en colonne : la boucle est alors assez longue
//! pour se passer d'une version par largeur de bloc.

use super::{Target, Weighted};
use crate::mvtools::planes::fits;
use std::arch::aarch64::*;

/// Les largeurs de bloc que traite ce module.
pub(in crate::mvtools) fn handles(w: usize) -> bool {
    w > 0 && w.is_multiple_of(8)
}

/// Ajoute aux sommes un bloc de `size`, multiplié par sa fenêtre : le bloc `own` seul, de poids 256, ou
/// sa moyenne avec les `refs`. Les poids font alors 256 au total, et chacun moins de 256.
pub(in crate::mvtools) fn add_block(to: Target, own: Weighted, refs: &[Weighted], size: (usize, usize)) {
    let mut blocks = [own; 7];
    blocks[1..=refs.len()].copy_from_slice(refs);
    let add = match refs.len() {
        0 => add_columns::<1>,
        1 => add_columns::<2>,
        2 => add_columns::<3>,
        3 => add_columns::<4>,
        4 => add_columns::<5>,
        5 => add_columns::<6>,
        _ => add_columns::<7>,
    };
    // SAFETY : NEON fait partie du socle aarch64.
    unsafe { add(to, &blocks, size) }
}

/// `add_block` pour les P premiers `blocks`.
#[target_feature(enable = "neon")]
fn add_columns<const P: usize>(to: Target, blocks: &[Weighted; 7], size: (usize, usize)) {
    let (w, h) = size;
    assert!(handles(w) && fits(to.sums.len(), 0, to.pitch, size) && to.window.len() >= w * h);
    let blocks: [Weighted; P] = std::array::from_fn(|k| blocks[k]);
    assert!(P == 1 || blocks.iter().all(|&(_, weight)| weight < 256));
    let places = blocks.map(|(block, weight)| (block.address(size), block.pitch, vdup_n_u8(weight as u8)));
    let (sums, window) = (to.sums.as_mut_ptr(), to.window.as_ptr());
    for x in (0..w).step_by(8) {
        for y in 0..h {
            // SAFETY : huit pixels à partir de (x, y) sont dans les blocs, dans les sommes et dans la
            // fenêtre, dont on vient de vérifier la taille.
            let pixels = |(first, pitch, _): (*const u8, usize, _)| unsafe { vld1_u8(first.add(y * pitch + x)) };
            // 128 fois le pixel, comme l'attend `over`. La moyenne est l'octet haut de la somme.
            let scaled = if P == 1 {
                vshll_n_u8::<7>(pixels(places[0]))
            } else {
                let mut sum = vdupq_n_u16(128);
                for place in places {
                    sum = vmlal_u8(sum, pixels(place), place.2);
                }
                vshll_n_u8::<7>(vshrn_n_u16::<8>(sum))
            };
            // SAFETY : de même.
            unsafe {
                let window = vshlq_n_s16::<2>(vld1q_s16(window.add(y * w + x)));
                let at = sums.add(y * to.pitch + x);
                vst1q_u16(at, vqaddq_u16(vld1q_u16(at), over(scaled, window)));
            }
        }
    }
}

/// Le produit par la fenêtre, (pixel · fenêtre) >> 6 (OVERS) : c'est la moitié haute de deux fois le
/// produit de 128 pixels par 4 fenêtres, que `sqdmulh` donne d'un coup. Les deux facteurs tiennent sur
/// 15 bits.
#[inline]
#[target_feature(enable = "neon")]
pub(in crate::mvtools) fn over(scaled: uint16x8_t, window: int16x8_t) -> uint16x8_t {
    vreinterpretq_u16_s16(vqdmulhq_s16(vreinterpretq_s16_u16(scaled), window))
}
