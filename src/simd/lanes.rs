//! Plusieurs nombres de front, un par voie.
//!
//! D'une boucle simple, le compilateur fait de lui-même un calcul de front. Il n'y parvient pas pour une
//! transformée de Fourier, dont chaque opération est différente de la précédente. Mais deux blocs voisins
//! passent par les mêmes : on en mène donc huit à la fois, un par voie d'un registre. Le calcul s'écrit une
//! fois, comme pour un seul nombre, sur un type `V: Lanes`.
//!
//! Aucune opération ne mêle deux voies. Chaque bloc reçoit donc les arrondis qu'il aurait eus seul, et sort
//! au bit près comme s'il était passé seul.

#[cfg(target_feature = "sse2")]
use super::x86::*;
use crate::fma::Fma;
use crate::pixel::Pixel;
#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::*;
use std::ops::{Add, Div, Mul, Neg, Sub};

/// Un nombre, ou plusieurs de front.
pub(crate) trait Lanes:
    Copy
    + Default
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Neg<Output = Self>
{
    /// Combien de voies.
    const LANES: usize;
    /// Le même nombre dans toutes les voies.
    fn all(v: f32) -> Self;
    /// Les premiers nombres de `from`, un par voie.
    fn load(from: &[f32]) -> Self;
    /// Les premiers pixels de `from`, de même.
    fn pixels<P: Pixel>(from: &[P]) -> Self;
    /// L'inverse de `load`.
    fn store(self, to: &mut [f32]);
    /// a·b + c, arrondi une seule fois.
    fn fma<F: Fma>(a: Self, b: Self, c: Self) -> Self;
    /// L'inverse de chacun, à peu près (`inverses`).
    fn rcp_newton(self) -> Self;
    /// Chacun s'il est positif, zéro sinon ; zéro aussi pour ce qui n'est pas un nombre.
    fn positive(self) -> Self;
}

impl Lanes for f32 {
    const LANES: usize = 1;

    #[inline(always)]
    fn all(v: f32) -> f32 {
        v
    }

    #[inline(always)]
    fn load(from: &[f32]) -> f32 {
        from[0]
    }

    #[inline(always)]
    fn pixels<P: Pixel>(from: &[P]) -> f32 {
        from[0].real()
    }

    #[inline(always)]
    fn store(self, to: &mut [f32]) {
        to[0] = self;
    }

    #[inline(always)]
    fn fma<F: Fma>(a: f32, b: f32, c: f32) -> f32 {
        F::fma(a, b, c)
    }

    #[inline(always)]
    fn rcp_newton(self) -> f32 {
        super::rcp_newton(self)
    }

    #[inline(always)]
    fn positive(self) -> f32 {
        if self > 0.0 { self } else { 0.0 }
    }
}

/// Un registre de nombres, d'après les instructions qui font de tous ce que l'on ferait d'un seul.
#[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
macro_rules! register {
    (
        $(#[$m:meta])* $name:ident($register:ty): $lanes:literal,
        $add:ident, $sub:ident, $mul:ident, $div:ident, $all:ident, $load:ident, $store:ident,
        $($rest:item)*
    ) => {
        $(#[$m])*
        #[derive(Clone, Copy)]
        pub(crate) struct $name($register);

        register!(@ $name, Add, add, $add);
        register!(@ $name, Sub, sub, $sub);
        register!(@ $name, Mul, mul, $mul);
        register!(@ $name, Div, div, $div);

        impl Neg for $name {
            type Output = $name;

            /// Le compilateur y reconnaît un changement de signe, celui de zéro compris.
            #[inline(always)]
            fn neg(self) -> $name {
                $name::all(-0.0) - self
            }
        }

        impl Default for $name {
            #[inline(always)]
            fn default() -> $name {
                $name::all(0.0)
            }
        }

        // SAFETY, partout : le processeur a ces instructions, c'est la condition d'emploi du type.
        #[allow(unused_unsafe)]
        impl Lanes for $name {
            const LANES: usize = $lanes;

            #[inline(always)]
            fn all(v: f32) -> $name {
                $name(unsafe { $all(v) })
            }

            #[inline(always)]
            fn load(from: &[f32]) -> $name {
                $name(unsafe { $load(from[..$lanes].as_ptr()) })
            }

            #[inline(always)]
            fn store(self, to: &mut [f32]) {
                unsafe { $store(to[..$lanes].as_mut_ptr(), self.0) }
            }

            $($rest)*
        }
    };
    (@ $name:ident, $trait:ident, $method:ident, $instruction:ident) => {
        impl $trait for $name {
            type Output = $name;

            #[inline(always)]
            #[allow(unused_unsafe)]
            fn $method(self, other: $name) -> $name {
                // SAFETY : la condition d'emploi du type.
                $name(unsafe { $instruction(self.0, other.0) })
            }
        }
    };
}

#[cfg(target_feature = "sse2")]
register! {
    /// Huit voies. À n'employer que dans une fonction compilée avec AVX2 et FMA, sur un processeur qui les a.
    Eight(__m256): 8,
    _mm256_add_ps, _mm256_sub_ps, _mm256_mul_ps, _mm256_div_ps, _mm256_set1_ps, _mm256_loadu_ps, _mm256_storeu_ps,

    /// Écrit instruction par instruction : laissé à lui-même, le compilateur compose ces registres avec des
    /// morceaux de ceux qu'il vient de lire, et de façon différente d'une fois à l'autre.
    #[inline(always)]
    fn pixels<P: Pixel>(from: &[P]) -> Eight {
        let from = from[..8].as_ptr();
        Eight(unsafe {
            _mm256_cvtepi32_ps(match size_of::<P>() {
                1 => _mm256_cvtepu8_epi32(_mm_loadl_epi64(from.cast())),
                _ => _mm256_cvtepu16_epi32(_mm_loadu_si128(from.cast())),
            })
        })
    }

    #[inline(always)]
    fn fma<F: Fma>(a: Eight, b: Eight, c: Eight) -> Eight {
        Eight(unsafe { _mm256_fmadd_ps(a.0, b.0, c.0) })
    }

    #[inline(always)]
    fn rcp_newton(self) -> Eight {
        let x = Eight(unsafe { _mm256_rcp_ps(self.0) });
        (x + x) - x * x * self
    }

    /// maxps rend sa seconde opérande quand la première n'est pas un nombre.
    #[inline(always)]
    fn positive(self) -> Eight {
        Eight(unsafe { _mm256_max_ps(self.0, _mm256_setzero_ps()) })
    }
}

#[cfg(target_arch = "aarch64")]
register! {
    /// Quatre voies, que tout processeur ARM de 64 bits possède.
    Four(float32x4_t): 4,
    vaddq_f32, vsubq_f32, vmulq_f32, vdivq_f32, vdupq_n_f32, vld1q_f32, vst1q_f32,

    #[inline(always)]
    fn pixels<P: Pixel>(from: &[P]) -> Four {
        let from = &from[..4];
        Four::load(&[from[0].real(), from[1].real(), from[2].real(), from[3].real()])
    }

    #[inline(always)]
    fn fma<F: Fma>(a: Four, b: Four, c: Four) -> Four {
        Four(unsafe { vfmaq_f32(c.0, a.0, b.0) })
    }

    #[inline(always)]
    fn rcp_newton(self) -> Four {
        let mut v = [0f32; 4];
        self.store(&mut v);
        Four::load(&v.map(super::rcp_newton))
    }

    #[inline(always)]
    fn positive(self) -> Four {
        Four(unsafe { vmaxnmq_f32(self.0, vdupq_n_f32(0.0)) })
    }
}

/// Les voies qui conviennent au code compilé pour tout processeur, comme `BaseFma` : sans l'instruction FMA,
/// l'arrondi unique se refait par un calcul en `f64`, et l'on ne gagnerait guère à en mener plusieurs.
#[cfg(target_arch = "aarch64")]
pub(crate) type BaseLanes = Four;
#[cfg(not(target_arch = "aarch64"))]
pub(crate) type BaseLanes = f32;

#[cfg(all(test, any(target_feature = "sse2", target_arch = "aarch64")))]
mod tests {
    use super::*;
    use crate::fma::SoftFma;

    /// Chaque voie fait ce que ferait un nombre seul, même de ce qui n'en est pas un.
    #[inline(always)]
    fn each_lane_is_a_number<V: Lanes>() {
        const ODD: [f32; 8] = [0.0, -0.0, 1.5, -2.75, f32::INFINITY, f32::NAN, 1e-38, 3e38];
        const BYTES: [u8; 8] = [7, 255, 0, 200, 3, 9, 128, 64];
        const WORDS: [u16; 8] = [7, 65535, 0, 200, 3, 9, 40000, 64];
        let mut lanes = [0f32; 8];
        for (i, &x) in ODD.iter().enumerate() {
            for (j, &y) in ODD.iter().enumerate() {
                // x et y dans la première voie, puis dans la dernière, au milieu d'autres nombres.
                for lane in [0, V::LANES - 1] {
                    let among = |v: f32, k: usize| -> [f32; 8] {
                        std::array::from_fn(|l| if l == lane { v } else { ODD[(k + l) % 8] })
                    };
                    let z = ODD[(i + j) % 8];
                    let [a, b, c] = [among(x, i), among(y, j), among(z, 5)].map(|v| V::load(&v));
                    for (v, want) in [
                        (a + b, x + y),
                        (a - b, x - y),
                        (a * b, x * y),
                        (a / b, x / y),
                        (-a, -x),
                        (a.positive(), x.positive()),
                        (V::fma::<SoftFma>(a, b, c), f32::fma::<SoftFma>(x, y, z)),
                        (V::fma::<SoftFma>(-a, b, c), f32::fma::<SoftFma>(-x, y, z)),
                        (V::pixels(&BYTES), BYTES[lane].into()),
                        (V::pixels(&WORDS), WORDS[lane].into()),
                    ] {
                        v.store(&mut lanes);
                        let got = lanes[lane];
                        let same = got.to_bits() == want.to_bits() || got.is_nan() && want.is_nan();
                        assert!(same, "{x} et {y} : {got} au lieu de {want}");
                    }
                }
            }
        }
        // L'inverse approché n'est refait que pour des nombres ordinaires.
        for x in (0..4000).map(|i| (i as f32 * 0.37 + 1e-3) * if i % 2 == 0 { 1e-9 } else { 1e6 }) {
            V::all(x).rcp_newton().store(&mut lanes);
            assert_eq!(lanes[..V::LANES], [x.rcp_newton(); 8][..V::LANES], "1 / {x}");
        }
    }

    #[cfg(target_feature = "sse2")]
    #[target_feature(enable = "avx2,fma")]
    fn on_eight_lanes() {
        each_lane_is_a_number::<Eight>();
    }

    #[test]
    fn a_lane_is_a_number() {
        #[cfg(target_feature = "sse2")]
        if std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma") {
            // SAFETY : AVX2 et FMA sont présents, on vient de le vérifier.
            unsafe { on_eight_lanes() };
        }
        #[cfg(target_arch = "aarch64")]
        each_lane_is_a_number::<Four>();
    }
}
