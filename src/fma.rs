//! Multiplier et additionner en n'arrondissant qu'une fois.
//!
//! Un `f32` garde d'un nombre 24 chiffres binaires, et arrondit le reste. Pour a·b + c, on
//! arrondit d'ordinaire deux fois, le produit, puis la somme. Les processeurs d'aujourd'hui font
//! aussi le tout d'une seule instruction, qui n'arrondit qu'à la fin (FMA, « fused
//! multiply-add »), et le dernier chiffre peut en différer. Là où la référence s'est servie de
//! l'instruction, il faut donc n'arrondir qu'une fois, même sur un processeur qui ne l'a pas.
//!
//! std.Expr, NNEDI3, EEDI3 et FFTW en sont là tous les quatre. Leurs boucles s'écrivent une fois,
//! pour une façon de calculer `F: Fma`, et se compilent deux fois : avec `HwFma` pour les
//! processeurs qui ont l'instruction, avec `BaseFma` pour tous.

/// Une façon de calculer a·b + c en n'arrondissant qu'une fois.
pub(crate) trait Fma {
    /// Vrai si c'est l'instruction du processeur.
    const HARDWARE: bool;
    fn fma(a: f32, b: f32, c: f32) -> f32;
    fn fma64(a: f64, b: f64, c: f64) -> f64;
}

/// Par l'instruction du processeur.
///
/// À n'employer que dans une fonction compilée avec elle, `#[target_feature(enable = "fma")]`.
/// Ailleurs, `f32::mul_add` appelle la `fmaf` de la bibliothèque C, et celle de MinGW, une des cibles du
/// port sous Windows, arrondit deux fois dans un cas sur trois. Une fermeture que le compilateur ne fond pas
/// dans cette fonction est déjà « ailleurs ».
pub(crate) struct HwFma;

impl Fma for HwFma {
    const HARDWARE: bool = true;

    #[inline(always)]
    fn fma(a: f32, b: f32, c: f32) -> f32 {
        a.mul_add(b, c)
    }

    #[inline(always)]
    fn fma64(a: f64, b: f64, c: f64) -> f64 {
        a.mul_add(b, c)
    }
}

/// Par le calcul, juste sur toute machine.
pub(crate) struct SoftFma;

impl Fma for SoftFma {
    const HARDWARE: bool = false;

    #[inline(always)]
    fn fma(a: f32, b: f32, c: f32) -> f32 {
        fma_soft(a, b, c)
    }

    #[inline(always)]
    fn fma64(a: f64, b: f64, c: f64) -> f64 {
        libm::fma(a, b, c)
    }
}

/// La façon qui convient au code compilé pour tout processeur : l'instruction si tous l'ont,
/// comme sur ARM, le calcul sinon.
#[cfg(any(target_arch = "aarch64", target_feature = "fma"))]
pub(crate) type BaseFma = HwFma;
#[cfg(not(any(target_arch = "aarch64", target_feature = "fma")))]
pub(crate) type BaseFma = SoftFma;

/// a·b + c arrondi une seule fois, sans l'instruction.
///
/// Le produit de deux `f32` est exact en `f64`. La somme ne l'est pas toujours, et l'arrondir en
/// `f64` puis en `f32` ferait encore deux arrondis. Le remède est de Sylvie Boldo et Guillaume
/// Melquiond (2008) : couper la somme au lieu de l'arrondir et, si la coupe a ôté quelque chose,
/// mettre son dernier bit à un. Ce bit garde la trace de ce qui dépassait, et l'arrondi final est
/// juste.
///
/// Aucune branche, pour que le compilateur mène plusieurs calculs de front.
#[inline(always)]
pub(crate) fn fma_soft(a: f32, b: f32, c: f32) -> f32 {
    let (product, c) = (f64::from(a) * f64::from(b), f64::from(c));
    let sum = product + c;
    // Ce qu'il manque à la somme, exactement (l'algorithme TwoSum de Knuth).
    let z = sum - product;
    let error = (product - (sum - z)) + (c - z);
    // Une somme infinie est exacte aussi, et son erreur n'est pas un nombre : ces deux tests sont faux.
    let inexact = error.abs() > 0.0;
    let too_far = error * sum < 0.0;
    f64::from_bits((sum.to_bits() - u64::from(too_far)) | u64::from(inexact)) as f32
}

/// Ajoute a·b à `c` sur N voies, comme autant de `fma_soft`.
///
/// En `f64`, la somme est presque toujours exacte, et l'arrondi en `f32` est alors le seul. On la
/// calcule donc sur toutes les voies de front, sans soin, et on ne reprend le calcul que si l'une
/// d'elles a perdu quelque chose.
#[inline(always)]
pub(crate) fn fma_soft_lanes<const N: usize>(a: &[f32; N], b: f32, c: &mut [f32; N]) {
    let (mut out, mut exact) = ([0f32; N], true);
    for l in 0..N {
        let (product, c) = (f64::from(a[l]) * f64::from(b), f64::from(c[l]));
        let sum = product + c;
        // Ôter le plus grand des deux termes ne perd rien (Dekker) : si on retrouve l'autre, c'est que
        // la somme n'avait rien perdu non plus.
        exact &= (sum - product == c) & (sum - c == product);
        out[l] = sum as f32;
    }
    *c = if exact { out } else { std::array::from_fn(|l| fma_soft(a[l], b, c[l])) };
}

/// a·b + c arrondi une seule fois, pour des pixels.
///
/// Des pixels, leurs différences et les réglages de QTGMC n'ont que peu de chiffres : leur somme
/// tient dans un `f64` sans rien perdre, et le seul arrondi est le dernier. C'est ainsi qu'il faut
/// refaire les expressions de std.Expr, car VapourSynth R76 y remplace `a b * c +` par
/// l'instruction (applyOpFusion) quand le processeur l'a, et celui de la référence l'avait.
#[inline]
pub fn fma_pixel(a: f32, b: f32, c: f32) -> f32 {
    (f64::from(a) * f64::from(b) + f64::from(c)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// `fma_soft` arrondit une seule fois, comme l'instruction : sur un million de triplets tirés
    /// au hasard, et sur des cas où le produit et la somme se compensent presque.
    #[test]
    fn fma_soft_rounds_once() {
        #[cfg(target_feature = "sse2")]
        if std::is_x86_feature_detected!("fma") {
            #[target_feature(enable = "fma")]
            fn hw(a: f32, b: f32, c: f32) -> f32 {
                a.mul_add(b, c)
            }
            let mut draws = Lcg(12345);
            let mut draw = || ((draws.next() >> 40) as i64 - (1 << 23)) as f32 / 4096.0;
            for _ in 0..1_000_000 {
                let (a, b) = (draw(), draw());
                let c = if draw() > 0.0 { draw() } else { -(a * b) + draw() / 65536.0 };
                // SAFETY : FMA est présent, on vient de le vérifier.
                let want = unsafe { hw(a, b, c) };
                assert_eq!(fma_soft(a, b, c).to_bits(), want.to_bits(), "{a:e} × {b:e} + {c:e}");
            }
        }
        // (1 + 2^-12)² - 1 = 2^-11 + 2^-24 : arrondir le produit d'abord perdrait le 2^-24.
        let x = 1.0 + f32::EPSILON * 2048.0;
        assert_eq!(fma_soft(x, x, -1.0), 2f32.powi(-11) + 2f32.powi(-24));
    }

    /// La même contre `libm`, sur des sommes de tous les ordres de grandeur, et sur celles qui
    /// tombent pile au milieu de deux `f32`, avec ou sans un reste minuscule qui doit l'emporter.
    #[test]
    fn fma_soft_agrees_with_libm() {
        let agree = |a: f32, b: f32, c: f32| {
            assert_eq!(fma_soft(a, b, c).to_bits(), libm::fmaf(a, b, c).to_bits(), "{a:e} × {b:e} + {c:e}");
        };
        let mut draws = Lcg(2026);
        for _ in 0..200_000 {
            let r = draws.next();
            let a = f32::from_bits(0x3c00_0000 | (r as u32 & 0x00ff_ffff));
            let b = ((r >> 32) as u32 % 20_000) as f32;
            let c = f32::from_bits(0x3e00_0000 | ((r >> 8) as u32 & 0x03ff_ffff));
            agree(a, b, c);
            agree(a, -b, c);
        }
        // De front, sur huit voies où une seule somme déborde un `f64`, ou aucune.
        for _ in 0..20_000 {
            let a: [f32; 8] = std::array::from_fn(|_| draws.around(0.1));
            let b = draws.below(256) as f32;
            let mut c = std::array::from_fn(|_| draws.around(300.0));
            c[draws.below(8) as usize] *= [1.0, 1e-9, 1e-20][draws.below(3) as usize];
            let want: [f32; 8] = std::array::from_fn(|l| libm::fmaf(a[l], b, c[l]));
            fma_soft_lanes(&a, b, &mut c);
            assert_eq!(c.map(f32::to_bits), want.map(f32::to_bits), "{a:?} × {b}");
        }
        // 1 + 2^-24, à égale distance de 1 et de son successeur.
        let half = f32::from_bits(0x3380_0000);
        agree(1.0, 1.0, half);
        agree(1.0 + f32::EPSILON, 1.0, half);
        agree(half, 1.0 + f32::EPSILON, 1.0);
        // Un résultat sous les nombres normaux, et un autre au-delà du plus grand.
        agree(f32::MIN_POSITIVE, 0.3, f32::MIN_POSITIVE / 7.0);
        agree(f32::MAX, 2.0, -1.0);
    }

    /// Trois cas où la fonction `fma` de la bibliothèque C de MinGW se trompait : la réponse
    /// attendue est celle de l'instruction.
    #[test]
    fn mingw_got_these_wrong() {
        assert_eq!(fma_soft(-1.9569058, 1.4840721, 2.9041893), 7.1816544e-9);
        assert_eq!(fma_soft(-1.195067, 1.051616, 1.2567515), -3.5867316e-8);
        assert_eq!(SoftFma::fma64(-1.909696098616346, 1.678788324504987, 3.2059755137098516), 5.48024940656875e-15);
    }

    /// `fma_pixel` rend la même chose que `fma_soft` sur tout son domaine : des pixels, leurs
    /// différences, et des réglages d'un `f32`.
    #[test]
    fn fma_pixel_is_exact_on_pixels() {
        for k in [0.2f32, 0.0625, 0.9, 1.3, 1.5, 2.7, 65.536, 1.0 / 3.0] {
            for d in -255..=255 {
                for x in [0.0f32, 1.0, 127.0, 128.0, 254.0, 255.0] {
                    let (got, want) = (fma_pixel(d as f32, k, x), fma_soft(d as f32, k, x));
                    assert_eq!(got.to_bits(), want.to_bits(), "{d} × {k} + {x}");
                }
            }
        }
    }
}
