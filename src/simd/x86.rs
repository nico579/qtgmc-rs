//! Les instructions des processeurs x86. La bibliothèque standard les range sous deux noms, selon qu'on compile pour
//! 64 bits ou pour 32 ; les noyaux les prennent ici, et s'écrivent une fois pour les deux.

#[cfg(target_arch = "x86")]
pub(crate) use std::arch::x86::*;
#[cfg(target_arch = "x86_64")]
pub(crate) use std::arch::x86_64::*;

/// Huit octets d'un registre ordinaire dans un registre de calcul. En 32 bits, un registre ordinaire n'en a que quatre :
/// l'instruction n'existe pas, et l'on passe par deux d'entre eux.
#[cfg(target_arch = "x86")]
#[inline(always)]
#[allow(unused_unsafe)]
pub(crate) fn _mm_cvtsi64_si128(a: i64) -> __m128i {
    // SAFETY : SSE2 fait partie du socle.
    unsafe { _mm_set_epi64x(0, a) }
}

/// L'inverse, de même.
#[cfg(target_arch = "x86")]
#[inline(always)]
pub(crate) fn _mm_cvtsi128_si64(a: __m128i) -> i64 {
    let mut low = 0i64;
    // SAFETY : SSE2 fait partie du socle, et l'on écrit les huit octets de `low`.
    unsafe { _mm_storel_epi64((&raw mut low).cast(), a) };
    low
}
