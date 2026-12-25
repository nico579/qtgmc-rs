//! Les outils des noyaux écrits à la main en NEON, seize pixels par tour. Tout processeur ARM de 64 bits
//! a NEON : on s'en sert sans rien demander.

use std::arch::aarch64::*;

/// Appelle `f` au début de chaque lot de 16 pixels d'une ligne de `n`, qui en a au moins 16. Le dernier
/// lot chevauche le précédent.
#[inline(always)]
pub fn by_16(n: usize, mut f: impl FnMut(usize)) {
    for x in (0..n).step_by(16) {
        f(x.min(n - 16));
    }
}

/// # Safety
/// x + 16 <= r.len().
#[inline]
#[target_feature(enable = "neon")]
pub unsafe fn load(r: &[u8], x: usize) -> uint8x16_t {
    debug_assert!(x + 16 <= r.len());
    // SAFETY : garanti par l'appelant.
    unsafe { vld1q_u8(r.as_ptr().add(x)) }
}

/// # Safety
/// x + 16 <= r.len().
#[inline]
#[target_feature(enable = "neon")]
pub unsafe fn store(r: &mut [u8], x: usize, v: uint8x16_t) {
    debug_assert!(x + 16 <= r.len());
    // SAFETY : garanti par l'appelant.
    unsafe { vst1q_u8(r.as_mut_ptr().add(x), v) }
}

/// Seize pixels sur 16 bits, dans l'ordre.
pub type Wide = [int16x8_t; 2];

#[inline]
#[target_feature(enable = "neon")]
pub fn wide(v: uint8x16_t) -> Wide {
    [vreinterpretq_s16_u16(vmovl_u8(vget_low_u8(v))), vreinterpretq_s16_u16(vmovl_high_u8(v))]
}

/// L'inverse de `wide`, pour des valeurs de 0 à 255 : il ne garde que l'octet du bas.
#[inline]
#[target_feature(enable = "neon")]
pub fn narrow([a, b]: Wide) -> uint8x16_t {
    vuzp1q_u8(vreinterpretq_u8_s16(a), vreinterpretq_u8_s16(b))
}

/// `rcp_intel` sur quatre voies. ARM a bien une instruction semblable, mais avec sa propre table : il
/// faut diviser. En `f32`, une seule des 2 048 réponses en souffre. Le quotient, déjà arrondi, y tombe au
/// milieu de deux réponses possibles, alors que l'inverse exact est juste au-dessous. Un numérateur un
/// rien plus petit que 1 l'en écarte, et laisse toutes les autres du bon côté.
#[inline]
#[target_feature(enable = "neon")]
pub fn rcp_estimate4(x: float32x4_t) -> float32x4_t {
    let middle = vorrq_u32(vandq_u32(vreinterpretq_u32_f32(x), vdupq_n_u32(!0xFFF)), vdupq_n_u32(0x800));
    let quotient = vdivq_f32(vdupq_n_f32(1.0 - f32::EPSILON / 2.0), vreinterpretq_f32_u32(middle));
    // Douze bits de mantisse, au plus proche.
    let rounded = vaddq_u32(vreinterpretq_u32_f32(quotient), vdupq_n_u32(0x400));
    vreinterpretq_f32_u32(vandq_u32(rounded, vdupq_n_u32(!0x7FF)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simd::inverses::rcp_intel;

    /// Toutes les entrées de la table, à des exposants petits, moyens et grands ; les bits que
    /// l'estimation ignore y sont à zéro, à un, et entre les deux.
    #[test]
    fn rcp_estimate4_matches_rcp_intel() {
        for exponent in [2u32, 90, 126, 127, 128, 131, 200, 250] {
            for entry in 0..2048u32 {
                let x = [0, 0x345, 0x800, 0xFFF].map(|low| f32::from_bits((exponent << 23) | (entry << 12) | low));
                let mut got = [0f32; 4];
                // SAFETY : NEON fait partie du socle ; quatre flottants lus, quatre écrits.
                unsafe { vst1q_f32(got.as_mut_ptr(), rcp_estimate4(vld1q_f32(x.as_ptr()))) };
                assert_eq!(got.map(f32::to_bits), x.map(|x| rcp_intel(x).to_bits()), "1/{x:?}");
            }
        }
    }
}
