//! Le nombre complexe, et les opérations des codelets vectoriels de FFTW.

use crate::fma::Fma;
use std::ops::{Add, Mul, Sub};

/// Un nombre complexe : ce que contient d'une fréquence un bloc de pixels. Sa grandeur dit
/// combien, son angle dit où l'onde commence.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex {
    pub re: f32,
    pub im: f32,
}

// Pour les débruiteurs, qui additionnent des ondes, les retranchent et les atténuent.

impl Add for Complex {
    type Output = Complex;

    #[inline(always)]
    fn add(self, other: Complex) -> Complex {
        vadd(self, other)
    }
}

impl Sub for Complex {
    type Output = Complex;

    #[inline(always)]
    fn sub(self, other: Complex) -> Complex {
        vsub(self, other)
    }
}

impl Mul<f32> for Complex {
    type Output = Complex;

    #[inline(always)]
    fn mul(self, factor: f32) -> Complex {
        vmul(self, splat(factor))
    }
}

// Les opérations de FFTW sur ses registres (simd-avx2-128.h, simd-avx.h), pour un nombre complexe.
// Toutes travaillent partie à partie : `vmul` n'est pas le produit de deux nombres complexes, et ne
// sert qu'avec une constante, la même des deux côtés (`splat`).

#[inline(always)]
pub(super) fn splat(v: f32) -> Complex {
    Complex { re: v, im: v }
}

#[inline(always)]
pub(super) fn vadd(a: Complex, b: Complex) -> Complex {
    Complex { re: a.re + b.re, im: a.im + b.im }
}

#[inline(always)]
pub(super) fn vsub(a: Complex, b: Complex) -> Complex {
    Complex { re: a.re - b.re, im: a.im - b.im }
}

#[inline(always)]
pub(super) fn vmul(a: Complex, b: Complex) -> Complex {
    Complex { re: a.re * b.re, im: a.im * b.im }
}

/// i·a, un quart de tour.
#[inline(always)]
pub(super) fn vbyi(a: Complex) -> Complex {
    Complex { re: -a.im, im: a.re }
}

// En AVX2, chacune de ces trois est une instruction, qui n'arrondit qu'une fois.

/// a·b + c
#[inline(always)]
pub(super) fn vfma<F: Fma>(a: Complex, b: Complex, c: Complex) -> Complex {
    Complex { re: F::fma(a.re, b.re, c.re), im: F::fma(a.im, b.im, c.im) }
}

/// c - a·b
#[inline(always)]
pub(super) fn vfnms<F: Fma>(a: Complex, b: Complex, c: Complex) -> Complex {
    Complex { re: F::fma(-a.re, b.re, c.re), im: F::fma(-a.im, b.im, c.im) }
}

/// a·b - c
#[inline(always)]
pub(super) fn vfms<F: Fma>(a: Complex, b: Complex, c: Complex) -> Complex {
    Complex { re: F::fma(a.re, b.re, -c.re), im: F::fma(a.im, b.im, -c.im) }
}

// En AVX, qui n'a pas ces instructions, un produit arrondi, puis une somme arrondie.

/// a·b + c
#[inline(always)]
pub(super) fn vfma_unfused(a: Complex, b: Complex, c: Complex) -> Complex {
    vadd(c, vmul(a, b))
}

/// c - a·b
#[inline(always)]
pub(super) fn vfnms_unfused(a: Complex, b: Complex, c: Complex) -> Complex {
    vsub(c, vmul(a, b))
}
