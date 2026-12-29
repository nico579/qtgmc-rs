//! Un bloc ajouté aux sommes, en SSE2 et en AVX2.
//!
//! Le calcul se fait sur des mots de 16 bits, un par pixel. D'abord la moyenne du bloc et de ses
//! références, (128 + Σ pixel · poids) >> 8 : les poids font 256 au total et les pixels 255 au plus, si
//! bien que la somme, 65 408 au plus, tient. Puis le produit par la fenêtre, (pixel · fenêtre) >> 6 :
//! il déborderait, mais il est la moitié haute de celui de 64 fois l'un par 16 fois l'autre, qu'une
//! instruction donne d'un coup, pmulhuw.
//!
//! Le nombre R de références est connu à la compilation, comme dans les modèles de MVTools : la boucle
//! qui les parcourt disparaît. Elles se lisent une par une dans leur tranche. Recopier la tranche d'un
//! bloc paraît plus simple, mais les relirait par morceaux plus larges que ceux qu'on vient d'écrire,
//! et le processeur, à chaque bloc de l'image, attendrait que tout soit passé en mémoire.

use super::{Target, Weighted};
use crate::mvtools::planes::fits;
use std::arch::x86_64::*;

/// Les largeurs de bloc que traite ce module. Les blocs de quatre sont, dans la chroma, ceux de huit de
/// la luma.
pub(in crate::mvtools) fn handles(w: usize) -> bool {
    w == 4 || (w > 0 && w.is_multiple_of(8))
}

/// Ajoute aux sommes un bloc de `size`, multiplié par sa fenêtre : le bloc `own` seul, de poids 256, ou
/// sa moyenne avec les `refs`, les poids faisant alors 256 au total.
pub(in crate::mvtools) fn add_block(to: Target, own: Weighted, refs: &[Weighted], size: (usize, usize)) {
    add_block_with(std::is_x86_feature_detected!("avx2"), to, own, refs, size);
}

/// En AVX2 quand `avx2` est vrai et que la taille s'y prête, en SSE2 sinon.
#[inline(always)]
fn add_block_with(avx2: bool, to: Target, own: Weighted, refs: &[Weighted], size: (usize, usize)) {
    let add = match refs.len() {
        0 => add_n::<0>,
        1 => add_n::<1>,
        2 => add_n::<2>,
        3 => add_n::<3>,
        4 => add_n::<4>,
        5 => add_n::<5>,
        _ => add_n::<6>,
    };
    add(avx2, to, own, refs, size)
}

/// Le noyau qui convient à cette taille, pour R références.
fn add_n<const R: usize>(avx2: bool, to: Target, own: Weighted, refs: &[Weighted], size: (usize, usize)) {
    // SAFETY : SSE2 fait partie du socle x86-64, et `avx2` n'est vrai que si le processeur a AVX2.
    unsafe {
        match size {
            (w, _) if avx2 && w.is_multiple_of(16) => add_avx2::<R, false>(to, own, refs, size),
            (8, h) if avx2 && h.is_multiple_of(2) => add_avx2::<R, true>(to, own, refs, size),
            (4, _) => add_sse2::<R, true>(to, own, refs, size),
            _ => add_sse2::<R, false>(to, own, refs, size),
        }
    }
}

/// Huit pixels à la fois ; quatre avec FOUR, pour les blocs de cette largeur.
#[target_feature(enable = "sse2")]
fn add_sse2<const R: usize, const FOUR: bool>(to: Target, own: Weighted, refs: &[Weighted], size: (usize, usize)) {
    let (w, h) = size;
    assert!(refs.len() == R, "six références au plus");
    assert!(if FOUR { w == 4 } else { w.is_multiple_of(8) });
    assert!(fits(to.sums.len(), 0, to.pitch, size) && to.window.len() >= w * h);
    let place = |(block, weight): Weighted| (block.address(size), block.pitch, _mm_set1_epi16(weight as i16));
    let own = place(own);
    let refs: [_; R] = std::array::from_fn(|k| place(refs[k]));
    let (sums, window) = (to.sums.as_mut_ptr(), to.window.as_ptr());
    for y in 0..h {
        for x in (0..w).step_by(8) {
            // SAFETY : huit pixels, ou quatre, à partir de (x, y) sont dans les blocs, dans les sommes
            // et dans la fenêtre, dont on vient de vérifier la taille.
            unsafe {
                let weighted = |(first, pitch, weight): (*const u8, usize, __m128i)| {
                    let p = first.add(y * pitch + x);
                    let bytes = if FOUR {
                        _mm_cvtsi32_si128(p.cast::<i32>().read_unaligned())
                    } else {
                        _mm_loadl_epi64(p.cast())
                    };
                    _mm_mullo_epi16(_mm_unpacklo_epi8(bytes, _mm_setzero_si128()), weight)
                };
                let mut mean = _mm_add_epi16(_mm_set1_epi16(128), weighted(own));
                for r in refs {
                    mean = _mm_add_epi16(mean, weighted(r));
                }
                let words = |p: *const __m128i| if FOUR { _mm_loadl_epi64(p) } else { _mm_loadu_si128(p) };
                let window = words(window.add(y * w + x).cast());
                let pixels = _mm_srli_epi16::<8>(mean);
                let term = _mm_mulhi_epu16(_mm_slli_epi16::<6>(pixels), _mm_slli_epi16::<4>(window));
                let at = sums.add(y * to.pitch + x).cast::<__m128i>();
                let sum = _mm_adds_epu16(words(at), term);
                if FOUR { _mm_storel_epi64(at, sum) } else { _mm_storeu_si128(at, sum) }
            }
        }
    }
}

/// Seize pixels à la fois : ceux d'une ligne, ou avec PAIRS ceux de deux lignes de huit.
#[target_feature(enable = "avx2")]
fn add_avx2<const R: usize, const PAIRS: bool>(to: Target, own: Weighted, refs: &[Weighted], size: (usize, usize)) {
    let (w, h) = size;
    assert!(refs.len() == R, "six références au plus");
    assert!(if PAIRS { w == 8 && h.is_multiple_of(2) } else { w.is_multiple_of(16) });
    assert!(fits(to.sums.len(), 0, to.pitch, size) && to.window.len() >= w * h);
    let place = |(block, weight): Weighted| (block.address(size), block.pitch, _mm256_set1_epi16(weight as i16));
    let own = place(own);
    let refs: [_; R] = std::array::from_fn(|k| place(refs[k]));
    let (sums, window) = (to.sums.as_mut_ptr(), to.window.as_ptr());
    for y in (0..h).step_by(if PAIRS { 2 } else { 1 }) {
        for x in (0..w).step_by(16) {
            // SAFETY : seize pixels à partir de (x, y), ou huit et huit autres une ligne plus bas, sont
            // dans les blocs, dans les sommes et dans la fenêtre, dont on vient de vérifier la taille.
            unsafe {
                let weighted = |(first, pitch, weight): (*const u8, usize, __m256i)| {
                    let p = first.add(y * pitch + x);
                    let bytes = if PAIRS {
                        _mm_unpacklo_epi64(_mm_loadl_epi64(p.cast()), _mm_loadl_epi64(p.add(pitch).cast()))
                    } else {
                        _mm_loadu_si128(p.cast())
                    };
                    _mm256_mullo_epi16(_mm256_cvtepu8_epi16(bytes), weight)
                };
                let mut mean = _mm256_add_epi16(_mm256_set1_epi16(128), weighted(own));
                for r in refs {
                    mean = _mm256_add_epi16(mean, weighted(r));
                }
                let window = _mm256_loadu_si256(window.add(y * w + x).cast());
                let pixels = _mm256_srli_epi16::<8>(mean);
                let term = _mm256_mulhi_epu16(_mm256_slli_epi16::<6>(pixels), _mm256_slli_epi16::<4>(window));
                let at = sums.add(y * to.pitch + x);
                if PAIRS {
                    let (first, second) = (at.cast::<__m128i>(), at.add(to.pitch).cast::<__m128i>());
                    let sum = _mm256_adds_epu16(_mm256_loadu2_m128i(second, first), term);
                    _mm256_storeu2_m128i(second, first, sum);
                } else {
                    _mm256_storeu_si256(at.cast(), _mm256_adds_epu16(_mm256_loadu_si256(at.cast()), term));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::matches_mvtools;
    use super::*;

    /// SSE2 seul : un processeur muni d'AVX2 ne s'en sert que pour les blocs de quatre.
    #[test]
    fn sse2_blocks_match_the_base() {
        matches_mvtools::<u8>(8, handles, |to, own, refs, size| add_block_with(false, to, own, refs, size));
    }
}
