//! Deux images en une, pixel par pixel : std.Merge, std.MakeDiff, std.MergeDiff, std.MaskedMerge.

use crate::pixel::{Depth, Pixel, Wide};
use crate::plane::Plane;
use crate::simd::multiversion;

#[cfg(target_feature = "sse2")]
pub(crate) mod avx2;
#[cfg(target_arch = "aarch64")]
pub(crate) mod neon;
#[cfg(target_feature = "sse2")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

/// Le poids de std.Merge en virgule fixe, sur 15 bits : 0 rend la première image, 32768 la
/// seconde.
pub fn merge_weight(weight: f64) -> i32 {
    ((weight * 32768.0 + 0.5).floor() as i32).clamp(0, 32768)
}

/// std.Merge pour un pixel, avec un poids strictement entre 0 et 32768. L'écart de deux octets et le
/// poids tiennent sur 16 bits signés : leur produit de 32 bits a ses instructions en SSE2, quand un
/// produit de 32 bits par 32 doit être émulé.
#[inline(always)]
pub fn merge_px<P: Pixel>(x: P, y: P, w: i16) -> P {
    let d = y.wide() - x.wide();
    P::new(x.int() + ((d.int() * i32::from(w) + 16384) >> 15))
}

/// std.Merge : a + (b - a)·poids.
pub fn merge<P: Pixel>(a: &Plane<P>, b: &Plane<P>, weight: f64) -> Plane<P> {
    match merge_weight(weight) {
        0 => a.clone(),
        32768 => b.clone(),
        w => {
            assert_eq!((a.w, a.h), (b.w, b.h));
            Plane::from_rows(a.w, a.h, |y, out| merge_row(a.row(y), b.row(y), out, w as i16))
        }
    }
}

/// Une ligne de `merge`.
fn merge_row<P: Pixel>(a: &[P], b: &[P], out: &mut [P], w: i16) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some([a, b]), Some(out)) = (P::bytes([a, b]), P::bytes_mut(out))
        && kernels::handles(out.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::merge_row(a, b, out, w) };
    }
    merge_row_base(a, b, out, w);
}

multiversion! {
    fn merge_row_base<P: Pixel>(a: &[P], b: &[P], out: &mut [P], w: i16) {
        for ((o, &x), &y) in out.iter_mut().zip(a).zip(b) {
            *o = merge_px(x, y, w);
        }
    }
}

/// std.MakeDiff : a - b, où le milieu tient lieu de zéro.
pub fn make_diff<P: Pixel>(a: &Plane<P>, b: &Plane<P>, depth: Depth) -> Plane<P> {
    a.zip(b, |x, y| difference(x, y, depth))
}

/// Un pixel de `make_diff`.
#[inline(always)]
pub(super) fn difference<P: Pixel>(x: P, y: P, depth: Depth) -> P {
    P::bounded(x.wide() - y.wide() + P::Wide::new(P::depth(depth).neutral()), depth)
}

/// std.MergeDiff : a + b, où b est une différence de `make_diff`.
pub fn merge_diff<P: Pixel>(a: &Plane<P>, b: &Plane<P>, depth: Depth) -> Plane<P> {
    a.zip(b, |x, y| add_back(x, y, depth))
}

/// Un pixel de `merge_diff`.
#[inline(always)]
pub(super) fn add_back<P: Pixel>(x: P, y: P, depth: Depth) -> P {
    P::bounded(x.wide() + y.wide() - P::Wide::new(P::depth(depth).neutral()), depth)
}

/// std.MaskedMerge : `a` là où le masque `m` est noir, `b` là où il est blanc, un mélange des deux
/// entre-temps (vs_mask_merge_byte_c, vs_mask_merge_word_c).
pub fn mask_merge<P: Pixel>(a: &Plane<P>, b: &Plane<P>, m: &Plane<P>, depth: Depth) -> Plane<P> {
    a.zip3(b, m, |x, y, m| {
        let depth = P::depth(depth);
        let (white, [x, y, m]) = (depth.peak() as u32, [x, y, m].map(|v| v.int() as u32));
        P::new(div_by_white((white - m) * x + m * y + white / 2, depth.bits()) as i32)
    })
}

/// t / (2^bits - 1), sans division : à la place du blanc, on divise par la puissance de deux qui le
/// suit, et l'on rend ce que cela ôte. C'est exact pour ce que `mask_merge` peut lui donner.
#[inline(always)]
fn div_by_white(t: u32, bits: u32) -> u32 {
    (t + 1 + ((t + 1) >> bits)) >> bits
}

#[cfg(test)]
mod tests {
    use super::*;

    /// VapourSynth divise par le blanc : en C, tout simplement sur 8 bits (vs_mask_merge_byte_c), et par
    /// une multiplication ailleurs (`div_table`, et 0x8081 dans ses versions AVX2). Les trois façons, et
    /// la nôtre, tombent sur le même entier, à toutes les profondeurs. Un quotient ne change qu'aux
    /// multiples du blanc : il suffit de l'essayer là, et juste avant.
    #[test]
    fn divisions_by_white_are_exact() {
        for bits in 8..=16 {
            let white = (1u32 << bits) - 1;
            for k in 1..=white {
                for t in [k * white - 1, k * white, k * white + white / 2] {
                    assert_eq!(div_by_white(t, bits), t / white, "{t} sur {bits} bits");
                    if bits == 8 {
                        assert_eq!(((t * 0x8081) >> 16) >> 7, t / white, "{t}, à la manière d'AVX2");
                    }
                }
            }
        }
    }

    /// Au-delà d'un octet, chaque mélange contre sa définition, sur des pixels quelconques et sur les
    /// extrêmes.
    #[test]
    fn deep_pixels_blend_by_definition() {
        let mut draws = crate::test_util::Lcg(5);
        for bits in [9, 10, 12, 16] {
            let depth = Depth::new(bits).unwrap();
            let (white, middle) = (i64::from(depth.peak()), i64::from(depth.neutral()));
            let mut plane = || {
                Plane::from_rows(83, 9, |_, row| {
                    row.fill_with(|| match draws.below(8) {
                        0 => 0,
                        1 => white as u16,
                        _ => draws.below(white as u64 + 1) as u16,
                    });
                })
            };
            let (a, b, m) = (plane(), plane(), plane());
            let same = |got: Plane<u16>, want: &dyn Fn(i64, i64, i64) -> i64| {
                let pixels = a.data.iter().zip(b.data.iter()).zip(m.data.iter()).zip(got.data.iter());
                for (((&a, &b), &m), &got) in pixels {
                    assert_eq!(i64::from(got), want(a.into(), b.into(), m.into()), "{a}, {b}, {m} sur {bits} bits");
                }
            };
            same(make_diff(&a, &b, depth), &|a, b, _| (a - b + middle).clamp(0, white));
            same(merge_diff(&a, &b, depth), &|a, b, _| (a + b - middle).clamp(0, white));
            same(mask_merge(&a, &b, &m, depth), &|a, b, m| ((white - m) * a + m * b + white / 2) / white);
            for weight in [0.0, 0.0625, 0.357, 0.5, 0.99, 1.0] {
                let w = i64::from(merge_weight(weight));
                same(merge(&a, &b, weight), &|a, b, _| a + (((b - a) * w + 16384) >> 15));
            }
        }
    }

    /// Les lignes écrites à la main contre celle de base, pour toutes les paires de pixels.
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    #[test]
    fn merge_row_matches_the_base() {
        if !kernels::handles(256) {
            return;
        }
        let ramp: Vec<u8> = (0..=255).collect();
        for y in 0..=255u8 {
            for w in [1, 2048, 3277, 6554, 11698, 16384, 32767] {
                let (mut a, mut b) = ([0; 256], [1; 256]);
                merge_row_base(&ramp, &[y; 256], &mut a, w);
                // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
                unsafe { kernels::merge_row(&ramp, &[y; 256], &mut b, w) };
                assert_eq!(a, b, "{y}, poids {w}");
            }
        }
    }
}
