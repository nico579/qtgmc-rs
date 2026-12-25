//! Une ligne du flou 1-2-1 en AVX2, et ses deux moitiés, que `fused` reprend.
//!
//! La convolution [1 2 1, 2 4 2, 1 2 1] se fait en deux fois, la hauteur puis la largeur, et reste
//! entière jusqu'à la dernière division.

use crate::simd::avx2::{by_32, narrow, store};
use std::arch::x86_64::*;

/// Vrai si `conv121_row` peut traiter une ligne de `n` pixels et ses deux bords.
pub(super) fn handles(n: usize) -> bool {
    n >= 32 && std::is_x86_feature_detected!("avx2")
}

/// Seize octets de `r` à partir de la colonne `x`, dans l'ordre, sur 16 bits.
///
/// # Safety
/// AVX2 présent, et x + 16 <= r.len().
#[inline]
#[target_feature(enable = "avx2")]
pub(crate) unsafe fn sixteen(r: &[u8], x: usize) -> __m256i {
    debug_assert!(x + 16 <= r.len());
    // SAFETY : garanti par l'appelant.
    unsafe { _mm256_cvtepu8_epi16(_mm_loadu_si128(r.as_ptr().add(x) as *const __m128i)) }
}

/// La première moitié : les sommes verticales 1-2-1 de trois lignes.
#[inline]
#[target_feature(enable = "avx2")]
pub(crate) fn column_sums([a, b, c]: [&[u8]; 3], col: &mut [u16]) {
    let n = col.len();
    assert!(n >= 32 && [a, b, c].iter().all(|r| r.len() == n));
    by_32(n, |x| {
        for x in [x, x + 16] {
            // SAFETY : `by_32` rend x + 32 <= n.
            unsafe {
                let m = sixteen(b, x);
                let sum = _mm256_add_epi16(_mm256_add_epi16(sixteen(a, x), sixteen(c, x)), _mm256_add_epi16(m, m));
                _mm256_storeu_si256(col.as_mut_ptr().add(x) as *mut __m256i, sum);
            }
        }
    });
}

/// La seconde moitié : la somme horizontale 1-2-1, divisée par 16 et arrondie au pair
/// (`div_pow2_even`), pour les colonnes x + 1 à x + 16.
///
/// # Safety
/// AVX2 présent, et x + 18 <= col.len().
#[inline]
#[target_feature(enable = "avx2")]
pub(crate) unsafe fn conv121_16(col: &[u16], x: usize) -> __m256i {
    debug_assert!(x + 18 <= col.len());
    // SAFETY : garanti par l'appelant.
    let sums = |x: usize| unsafe { _mm256_loadu_si256(col.as_ptr().add(x) as *const __m256i) };
    let m = sums(x + 1);
    let sum = _mm256_add_epi16(_mm256_add_epi16(sums(x), sums(x + 2)), _mm256_add_epi16(m, m));
    let odd = _mm256_and_si256(_mm256_srli_epi16::<4>(sum), _mm256_set1_epi16(1));
    _mm256_srli_epi16::<4>(_mm256_add_epi16(_mm256_add_epi16(sum, _mm256_set1_epi16(7)), odd))
}

/// Une ligne de la convolution, d'au moins trente-quatre pixels, sans ses deux colonnes de bord ;
/// `col` reçoit les sommes verticales de toute la ligne.
#[target_feature(enable = "avx2")]
pub(super) fn conv121_row(rows: [&[u8]; 3], col: &mut [u16], out: &mut [u8]) {
    let n = out.len();
    assert!(n >= 34 && col.len() == n);
    column_sums(rows, col);
    // SAFETY : `by_32` rend x + 32 <= n - 2.
    by_32(n - 2, |x| unsafe {
        let v = narrow([conv121_16(col, x), conv121_16(col, x + 16)]);
        store(out, x + 1, _mm256_permute4x64_epi64::<0b11_01_10_00>(v));
    });
}
