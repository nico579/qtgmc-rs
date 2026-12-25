//! Les outils des noyaux écrits à la main en AVX2, trente-deux pixels par tour.

use std::arch::x86_64::*;

/// Appelle `f` au début de chaque lot de 32 pixels d'une ligne de `n`, qui en a au moins 32. Le dernier
/// lot chevauche le précédent.
#[inline(always)]
pub fn by_32(n: usize, mut f: impl FnMut(usize)) {
    for x in (0..n).step_by(32) {
        f(x.min(n - 32));
    }
}

/// # Safety
/// AVX2 présent, et x + 32 <= r.len().
#[inline]
#[target_feature(enable = "avx2")]
pub unsafe fn load(r: &[u8], x: usize) -> __m256i {
    debug_assert!(x + 32 <= r.len());
    // SAFETY : garanti par l'appelant.
    unsafe { _mm256_loadu_si256(r.as_ptr().add(x) as *const __m256i) }
}

/// # Safety
/// AVX2 présent, et x + 32 <= r.len().
#[inline]
#[target_feature(enable = "avx2")]
pub unsafe fn store(r: &mut [u8], x: usize, v: __m256i) {
    debug_assert!(x + 32 <= r.len());
    // SAFETY : garanti par l'appelant.
    unsafe { _mm256_storeu_si256(r.as_mut_ptr().add(x) as *mut __m256i, v) }
}

/// Trente-deux pixels sur 16 bits, en deux registres. Ils n'y sont pas dans l'ordre, car l'instruction
/// travaille dans chaque moitié de registre ; `narrow`, qui en fait autant, les y remet.
#[inline]
#[target_feature(enable = "avx2")]
pub fn wide(v: __m256i) -> [__m256i; 2] {
    let zero = _mm256_setzero_si256();
    [_mm256_unpacklo_epi8(v, zero), _mm256_unpackhi_epi8(v, zero)]
}

/// L'inverse de `wide` ; ce qui sort de 0 à 255 y est ramené.
#[inline]
#[target_feature(enable = "avx2")]
pub fn narrow([a, b]: [__m256i; 2]) -> __m256i {
    _mm256_packus_epi16(a, b)
}
