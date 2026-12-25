//! L'arithmétique de znedi3 : huit sommes de front, et trois fonctions approchées.
//!
//! znedi3 mène huit sommes à la fois, une par voie d'un registre, et ne les réunit qu'à la fin. Le
//! code de base fait de même, une voie après l'autre, pour arrondir aux mêmes endroits. Et là où la
//! formule veut une division, une racine ou une exponentielle, qui sont lentes, znedi3 se contente
//! d'une valeur approchée : il faut la refaire telle quelle, avec son erreur.

use crate::fma::Fma;
use crate::simd::{rcp_estimate, rsqrt_estimate};

/// Les huit voies réunies, deux par deux, puis quatre par quatre.
#[inline(always)]
pub fn sum8(v: [f32; 8]) -> f32 {
    ((v[0] + v[1]) + (v[2] + v[3])) + ((v[4] + v[5]) + (v[6] + v[7]))
}

/// x / (1 + |x|), la fonction d'Elliott : elle serre tout nombre entre -1 et 1.
///
/// Le processeur donne de l'inverse une douzaine de bits, et un pas de Newton double ce nombre.
#[inline(always)]
pub fn elliott<F: Fma>(x: f32) -> f32 {
    let d = x.abs() + 1.0;
    let r = rcp_estimate(d);
    x * F::fma(r, F::fma(-d, r, 1.0), r)
}

/// 1/√x, de la même façon.
#[inline(always)]
pub fn inverse_root<F: Fma>(x: f32) -> f32 {
    let r = rsqrt_estimate(x);
    0.5 * r * F::fma(-(x * r), r, 3.0)
}

/// 2^23 / ln 2, puis 127·2^23 (voir `exponential`).
pub const EXP_SCALE: f32 = 12_102_203.0;
pub const EXP_ONE: f32 = 1_065_353_216.0;

/// 2^(f - 1) pour f entre 1 et 2, du terme constant au plus haut degré.
pub const EXP_POLYNOMIAL: [f32; 5] = [0.509_871, 0.312_146_72, 0.166_617_14, -0.002_190_62, 0.013_555_747];

/// e^x, x ramené entre -80 et 80.
///
/// Un flottant range à part sa puissance de deux et, au-dessous, sa mantisse, un nombre de 1 à 2.
/// Écrire x/ln 2, plus 127, à la place de la puissance donne d'un coup 2 à la partie entière ; la
/// partie fractionnaire déborde dans la mantisse, et un polynôme en tire le reste.
#[inline(always)]
pub fn exponential<F: Fma>(x: f32) -> f32 {
    let x = if x.abs() < 80.0 { x } else { 80f32.copysign(x) };
    let bits = F::fma(EXP_SCALE, x, EXP_ONE) as u32;
    let power = f32::from_bits(bits & 0x7f80_0000);
    let f = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    let [p0, p1, p2, p3, p4] = EXP_POLYNOMIAL;
    power * F::fma(f, F::fma(f, F::fma(f, F::fma(f, p4, p3), p2), p1), p0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fma::SoftFma;

    /// Approchées, mais de près.
    #[test]
    fn approximations_stay_close() {
        for x in (-216..=216).map(|i| i as f32 * 0.37) {
            let e = elliott::<SoftFma>(x);
            assert!((e - x / (1.0 + x.abs())).abs() < 1e-6, "elliott({x}) = {e}");
            let ratio = f64::from(exponential::<SoftFma>(x)) / f64::from(x).exp();
            assert!((ratio - 1.0).abs() < 1e-3, "exp({x}) : rapport {ratio}");
        }
        assert!((inverse_root::<SoftFma>(4.0) - 0.5).abs() < 1e-6);
    }

    /// Les constantes de znedi3, telles qu'il les écrit : chacune n'en garde que ce qui tient dans un
    /// `f32`.
    #[test]
    #[allow(clippy::excessive_precision)]
    fn constants_are_those_of_znedi3() {
        let remez = [
            0.509871020343597804469416,
            0.312146713032169896138863,
            0.166617139319965966118107,
            -2.19061993049215080032874e-3,
            1.3555747234758484073940937e-2,
        ];
        assert_eq!(EXP_POLYNOMIAL, remez);
        assert_eq!((EXP_SCALE, EXP_ONE), (12102203.1615614, 1065353216.0));
    }
}
