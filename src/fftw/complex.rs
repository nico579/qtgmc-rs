//! Le nombre complexe, et les opérations des codelets vectoriels de FFTW.

use crate::fma::Fma;
use crate::simd::Lanes;
use std::ops::{Add, Mul, Sub};

/// Un nombre complexe : ce que contient d'une fréquence un bloc de pixels. Sa grandeur dit
/// combien, son angle dit où l'onde commence. `V` peut en contenir plusieurs de front, un par bloc.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex<V = f32> {
    pub re: V,
    pub im: V,
}

// Pour les débruiteurs, qui additionnent des ondes, les retranchent et les atténuent.

impl<V: Lanes> Add for Complex<V> {
    type Output = Complex<V>;

    #[inline(always)]
    fn add(self, other: Complex<V>) -> Complex<V> {
        vadd(self, other)
    }
}

impl<V: Lanes> Sub for Complex<V> {
    type Output = Complex<V>;

    #[inline(always)]
    fn sub(self, other: Complex<V>) -> Complex<V> {
        vsub(self, other)
    }
}

impl<V: Lanes> Mul<V> for Complex<V> {
    type Output = Complex<V>;

    #[inline(always)]
    fn mul(self, factor: V) -> Complex<V> {
        vmul(self, splat(factor))
    }
}

// Les opérations de FFTW sur ses registres (simd-avx2-128.h, simd-avx.h), pour un nombre complexe.
// Toutes travaillent partie à partie : `vmul` n'est pas le produit de deux nombres complexes, et ne
// sert qu'avec une constante, la même des deux côtés (`splat`).

#[inline(always)]
pub(super) fn splat<V: Lanes>(v: V) -> Complex<V> {
    Complex { re: v, im: v }
}

#[inline(always)]
pub(super) fn vadd<V: Lanes>(a: Complex<V>, b: Complex<V>) -> Complex<V> {
    Complex { re: a.re + b.re, im: a.im + b.im }
}

#[inline(always)]
pub(super) fn vsub<V: Lanes>(a: Complex<V>, b: Complex<V>) -> Complex<V> {
    Complex { re: a.re - b.re, im: a.im - b.im }
}

#[inline(always)]
pub(super) fn vmul<V: Lanes>(a: Complex<V>, b: Complex<V>) -> Complex<V> {
    Complex { re: a.re * b.re, im: a.im * b.im }
}

/// i·a, un quart de tour.
#[inline(always)]
pub(super) fn vbyi<V: Lanes>(a: Complex<V>) -> Complex<V> {
    Complex { re: -a.im, im: a.re }
}

// En AVX2, chacune de ces trois est une instruction, qui n'arrondit qu'une fois.

/// a·b + c
#[inline(always)]
pub(super) fn vfma<F: Fma, V: Lanes>(a: Complex<V>, b: Complex<V>, c: Complex<V>) -> Complex<V> {
    Complex { re: V::fma::<F>(a.re, b.re, c.re), im: V::fma::<F>(a.im, b.im, c.im) }
}

/// c - a·b
#[inline(always)]
pub(super) fn vfnms<F: Fma, V: Lanes>(a: Complex<V>, b: Complex<V>, c: Complex<V>) -> Complex<V> {
    Complex { re: V::fma::<F>(-a.re, b.re, c.re), im: V::fma::<F>(-a.im, b.im, c.im) }
}

/// a·b - c
#[inline(always)]
pub(super) fn vfms<F: Fma, V: Lanes>(a: Complex<V>, b: Complex<V>, c: Complex<V>) -> Complex<V> {
    Complex { re: V::fma::<F>(a.re, b.re, -c.re), im: V::fma::<F>(a.im, b.im, -c.im) }
}

// En AVX, qui n'a pas ces instructions, un produit arrondi, puis une somme arrondie.

/// a·b + c
#[inline(always)]
pub(super) fn vfma_unfused<V: Lanes>(a: Complex<V>, b: Complex<V>, c: Complex<V>) -> Complex<V> {
    vadd(c, vmul(a, b))
}

/// c - a·b
#[inline(always)]
pub(super) fn vfnms_unfused<V: Lanes>(a: Complex<V>, b: Complex<V>, c: Complex<V>) -> Complex<V> {
    vsub(c, vmul(a, b))
}
