//! Diviser vite, et à peu près.
//!
//! Une division coûte au processeur bien plus qu'un produit. Mais il sait donner d'un inverse, presque
//! aussitôt, une douzaine de chiffres binaires sur vingt-quatre : c'est l'instruction `rcpps`, et
//! `rsqrtps` pour l'inverse d'une racine. NNEDI3, dfttest et FFT3DFilter partent de là, et doublent le
//! nombre de chiffres justes par un pas de la méthode de Newton.
//!
//! Pour rendre les octets de la référence, il faut se tromper comme elle. Or les chiffres suivants
//! changent d'un fabricant à l'autre. Sur x86, on pose donc au processeur la question qu'elle lui
//! pose. Ailleurs, l'instruction n'existe pas, et l'on refait par le calcul la réponse d'un Intel.

/// L'inverse de x, tel que le processeur l'estime (rcpps).
#[inline(always)]
#[allow(unused_unsafe)]
pub(crate) fn rcp_estimate(x: f32) -> f32 {
    #[cfg(target_feature = "sse2")]
    {
        use crate::simd::x86::{_mm_cvtss_f32, _mm_rcp_ss, _mm_set_ss};
        // SAFETY : SSE fait partie du socle.
        unsafe { _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(x))) }
    }
    #[cfg(not(target_feature = "sse2"))]
    rcp_intel(x)
}

/// L'inverse de la racine de x, de même (rsqrtps).
#[inline(always)]
#[allow(unused_unsafe)]
pub(crate) fn rsqrt_estimate(x: f32) -> f32 {
    #[cfg(target_feature = "sse2")]
    {
        use crate::simd::x86::{_mm_cvtss_f32, _mm_rsqrt_ss, _mm_set_ss};
        // SAFETY : SSE fait partie du socle.
        unsafe { _mm_cvtss_f32(_mm_rsqrt_ss(_mm_set_ss(x))) }
    }
    #[cfg(not(target_feature = "sse2"))]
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
#[cfg(any(test, not(target_feature = "sse2")))]
#[inline(always)]
pub(super) fn rcp_intel(x: f32) -> f32 {
    let middle = f32::from_bits((x.to_bits() & !0xFFF) | 0x800);
    round_to_12_bits(1.0 / f64::from(middle))
}

/// Ce qu'il répond à `rsqrtps`, sur dix bits au lieu de onze. x doit être positif.
#[cfg(any(test, not(target_feature = "sse2")))]
#[inline(always)]
fn rsqrt_intel(x: f32) -> f32 {
    let middle = f32::from_bits((x.to_bits() & !0x1FFF) | 0x1000);
    round_to_12_bits(1.0 / f64::from(middle).sqrt())
}

/// x arrondi à douze bits de mantisse, au plus proche.
#[cfg(any(test, not(target_feature = "sse2")))]
#[inline(always)]
fn round_to_12_bits(x: f64) -> f32 {
    let unit = 1u64 << (52 - 12);
    f64::from_bits((x.to_bits() + unit / 2) & !(unit - 1)) as f32
}

/// Tout ce que ce processeur peut répondre, pour qui doit l'imiter (`nnedi3::gpu`).
///
/// Chez Intel comme chez AMD, la réponse ne dépend que des douze premiers bits de la mantisse, puis suit
/// l'exposant. Il suffit donc de l'interroger une fois par tranche : 4 096 fois entre 1 et 2 pour l'inverse,
/// puis 8 192 fois entre 1 et 4 pour celui de la racine, qui ne se retrouve que d'une puissance de quatre à
/// l'autre. D'un processeur qui ferait autrement, on ne rend rien.
pub(crate) fn estimate_tables() -> Option<Vec<u32>> {
    const SLICE: u32 = 1 << 11;
    let table = |slices: u32, estimate: fn(f32) -> f32| {
        let answer = move |i: u32| estimate(f32::from_bits(1f32.to_bits() + i)).to_bits();
        (0..slices).map(move |s| Some(answer(s * SLICE)).filter(|&a| a == answer((s + 1) * SLICE - 1)))
    };
    table(1 << 12, rcp_estimate).chain(table(1 << 13, rsqrt_estimate)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Fnv;

    /// Les tables disent tout : on y retrouve la réponse du processeur, quel que soit le nombre. La lecture est
    /// celle de `nnedi3/kernels.cl`.
    #[test]
    fn tables_hold_every_estimate() {
        let tables = estimate_tables().unwrap();
        let mut draws = crate::test_util::Lcg(2027);
        for _ in 0..1_000_000 {
            let x = f32::from_bits((draws.below(200) as u32 + 20) << 23 | draws.below(1 << 23) as u32);
            let bits = x.to_bits().wrapping_sub(1f32.to_bits());
            let inverse = tables[(bits >> 11 & 0xFFF) as usize].wrapping_sub(bits & 0xFF80_0000);
            let halved = (bits as i32 >> 24 << 23) as u32;
            let inverse_root = tables[4096 + (bits >> 11 & 0x1FFF) as usize].wrapping_sub(halved);
            assert_eq!(inverse, rcp_estimate(x).to_bits(), "1/{x}");
            assert_eq!(inverse_root, rsqrt_estimate(x).to_bits(), "1/√{x}");
        }
    }

    /// Les formules rendent, bit pour bit, les réponses d'un processeur Intel, sur toutes les mantisses.
    /// Un autre processeur x86 a ses propres tables, et il n'y a alors rien à comparer.
    #[cfg(target_feature = "sse2")]
    #[test]
    #[allow(unused_unsafe)]
    fn intel_estimates_match_the_instructions() {
        // SAFETY : cpuid existe sur tout processeur qui a SSE2.
        let id = unsafe { crate::simd::x86::__cpuid(0) };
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
