//! Diviser vite, et à peu près.
//!
//! Une division coûte au processeur bien plus qu'un produit. Mais il sait donner d'un inverse, presque
//! aussitôt, une douzaine de chiffres binaires sur vingt-quatre : c'est l'instruction `rcpps`, et
//! `rsqrtps` pour l'inverse d'une racine. NNEDI3, dfttest et FFT3DFilter partent de là, et doublent le
//! nombre de chiffres justes par un pas de la méthode de Newton.
//!
//! Pour rendre les octets de la référence, il faut se tromper comme elle. Or les chiffres suivants
//! changent d'un fabricant à l'autre. Sur x86-64, on pose donc au processeur la question qu'elle lui
//! pose. Ailleurs, l'instruction n'existe pas, et l'on refait par le calcul la réponse d'un Intel.

/// L'inverse de x, tel que le processeur l'estime (rcpps).
#[inline(always)]
#[allow(unused_unsafe)]
pub(crate) fn rcp_estimate(x: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rcp_ss, _mm_set_ss};
        // SAFETY : SSE fait partie du socle x86-64.
        unsafe { _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(x))) }
    }
    #[cfg(not(target_arch = "x86_64"))]
    rcp_intel(x)
}

/// L'inverse de la racine de x, de même (rsqrtps).
#[inline(always)]
#[allow(unused_unsafe)]
pub(crate) fn rsqrt_estimate(x: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rsqrt_ss, _mm_set_ss};
        // SAFETY : SSE fait partie du socle x86-64.
        unsafe { _mm_cvtss_f32(_mm_rsqrt_ss(_mm_set_ss(x))) }
    }
    #[cfg(not(target_arch = "x86_64"))]
    rsqrt_intel(x)
}

/// L'inverse de a, après un pas de Newton. C'est la division que Visual Studio écrit quand on lui
/// demande d'aller vite (`/fp:fast`), et celle du dfttest de référence. De x, l'estimation, il tire
/// x·(2 - a·x), qu'il calcule ainsi : 2x - x²·a.
#[inline(always)]
pub(crate) fn rcp_newton(a: f32) -> f32 {
    let x = rcp_estimate(a);
    (x + x) - x * x * a
}

/// Ce que répond un processeur Intel à `rcpps`. x et son inverse doivent être normaux.
///
/// Il ne regarde que les onze premiers bits de la mantisse de x, prend le milieu de l'intervalle qu'ils
/// désignent, et en rend l'inverse, arrondi à douze bits de mantisse. Intel ne publie pas cette règle :
/// elle a été cherchée sur toutes les mantisses d'un Core i3-8130U, et n'en manque aucune. La division se
/// fait en `f64` : en `f32`, son propre arrondi mettrait une réponse sur 2 048 du mauvais côté.
#[inline(always)]
pub(super) fn rcp_intel(x: f32) -> f32 {
    let middle = f32::from_bits((x.to_bits() & !0xFFF) | 0x800);
    round_to_12_bits(1.0 / f64::from(middle))
}

/// Ce qu'il répond à `rsqrtps`, sur dix bits au lieu de onze. x doit être positif.
#[inline(always)]
fn rsqrt_intel(x: f32) -> f32 {
    let middle = f32::from_bits((x.to_bits() & !0x1FFF) | 0x1000);
    round_to_12_bits(1.0 / f64::from(middle).sqrt())
}

/// x arrondi à douze bits de mantisse, au plus proche.
#[inline(always)]
fn round_to_12_bits(x: f64) -> f32 {
    let unit = 1u64 << (52 - 12);
    f64::from_bits((x.to_bits() + unit / 2) & !(unit - 1)) as f32
}

/// Ce processeur estime-t-il les inverses comme un Intel ? La puce graphique, elle, suit la règle d'Intel
/// (`nnedi3::gpu`). La règle va par paliers : on compare les deux bouts de chacun.
pub(crate) fn estimates_like_intel() -> bool {
    let one = 1f32.to_bits();
    let same = |x: u32, y: u32| {
        let (x, y) = (f32::from_bits(one + x), f32::from_bits(one + y));
        rcp_estimate(x) == rcp_intel(x) && rsqrt_estimate(y) == rsqrt_intel(y)
    };
    (0..2048u32).all(|i| same(i << 12, i << 13) && same((i << 12) + 0xFFF, (i << 13) + 0x1FFF))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Fnv;

    /// Les formules rendent, bit pour bit, les réponses d'un processeur Intel, sur toutes les mantisses.
    /// Un autre processeur x86 a ses propres tables, et il n'y a alors rien à comparer.
    #[cfg(target_arch = "x86_64")]
    #[test]
    #[allow(unused_unsafe)]
    fn intel_estimates_match_the_instructions() {
        // SAFETY : cpuid existe sur tout x86-64.
        let id = unsafe { std::arch::x86_64::__cpuid(0) };
        if [id.ebx, id.edx, id.ecx].map(u32::to_le_bytes).concat() != b"GenuineIntel" {
            return;
        }
        for exponent in [2u32, 90, 127, 128, 200, 251] {
            for mantissa in 0..1u32 << 23 {
                let x = f32::from_bits((exponent << 23) | mantissa);
                assert_eq!(rcp_intel(x).to_bits(), rcp_estimate(x).to_bits(), "1/{x}");
                assert_eq!(rsqrt_intel(x).to_bits(), rsqrt_estimate(x).to_bits(), "1/√{x}");
            }
        }
    }

    /// Et la même chose sur tout processeur : l'empreinte de leurs 4 096 réponses, relevée sur un PC.
    #[test]
    fn intel_estimates_are_the_same_everywhere() {
        let mut print = Fnv::new();
        for i in 0..2048u32 {
            let one = 127 << 23;
            for v in [rcp_intel(f32::from_bits(one + (i << 12))), rsqrt_intel(f32::from_bits(one + (i << 13)))] {
                print.add(&v.to_bits().to_le_bytes());
            }
        }
        assert_eq!(print.get(), 0xe68a_9547_2aae_ecc9);
    }
}
