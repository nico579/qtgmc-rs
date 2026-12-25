//! Deux images en une, pixel par pixel : std.Merge, std.MakeDiff, std.MergeDiff, std.MaskedMerge.

use crate::plane::Plane;

#[cfg(target_arch = "x86_64")]
pub(crate) mod avx2;
#[cfg(target_arch = "aarch64")]
pub(crate) mod neon;
#[cfg(target_arch = "x86_64")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

/// Le poids de std.Merge en virgule fixe, sur 15 bits : 0 rend la première image, 32768 la
/// seconde.
pub fn merge_weight(weight: f64) -> i32 {
    ((weight * 32768.0 + 0.5).floor() as i32).clamp(0, 32768)
}

/// std.Merge pour un pixel, avec un poids strictement entre 0 et 32768. L'écart et le poids
/// tiennent sur 16 bits signés : leur produit de 32 bits a ses instructions en SSE2, quand un
/// produit de 32 bits par 32 doit être émulé.
#[inline(always)]
pub fn merge_px(x: u8, y: u8, w: i16) -> u8 {
    let d = y as i16 - x as i16;
    (x as i32 + ((d as i32 * w as i32 + 16384) >> 15)) as u8
}

/// std.Merge : a + (b - a)·poids.
pub fn merge(a: &Plane, b: &Plane, weight: f64) -> Plane {
    match merge_weight(weight) {
        0 => a.clone(),
        32768 => b.clone(),
        w => {
            assert_eq!((a.w, a.h), (b.w, b.h));
            Plane::from_rows(a.w, a.h, |y, out| merge_row(a.row(y), b.row(y), out, w as i16))
        }
    }
}

fn merge_row(a: &[u8], b: &[u8], out: &mut [u8], w: i16) {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if kernels::handles(out.len()) {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::merge_row(a, b, out, w) };
    }
    merge_row_base(a, b, out, w);
}

fn merge_row_base(a: &[u8], b: &[u8], out: &mut [u8], w: i16) {
    for ((o, &x), &y) in out.iter_mut().zip(a).zip(b) {
        *o = merge_px(x, y, w);
    }
}

/// std.MakeDiff : a - b, où 128 tient lieu de zéro. Sur 16 bits, une instruction traite deux fois
/// plus de pixels que sur 32.
pub fn make_diff(a: &Plane, b: &Plane) -> Plane {
    a.zip(b, |x, y| (x as i16 - y as i16 + 128).clamp(0, 255) as u8)
}

/// std.MergeDiff : a + b, où b est une différence de `make_diff`.
pub fn merge_diff(a: &Plane, b: &Plane) -> Plane {
    a.zip(b, |x, y| (x as i16 + y as i16 - 128).clamp(0, 255) as u8)
}

/// std.MaskedMerge : `a` là où le masque `m` vaut 0, `b` là où il vaut 255, un mélange des deux
/// entre-temps (vs_mask_merge_byte_c).
pub fn mask_merge(a: &Plane, b: &Plane, m: &Plane) -> Plane {
    a.zip3(b, m, |x, y, m| ((u32::from(255 - m) * u32::from(x) + u32::from(m) * u32::from(y) + 127) / 255) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La version AVX2 de std.MaskedMerge divise par 255 en multipliant par 0x8081, puis en
    /// décalant de 23 bits (vs_mask_merge_byte_avx2). C'est la même chose que la division de la
    /// version en C, quels que soient le masque et les pixels.
    #[test]
    fn mask_merge_avx2_division_is_exact() {
        for m in 0..=255u32 {
            for a in 0..=255u32 {
                for b in 0..=255u32 {
                    let t = (255 - m) * a + m * b + 127;
                    assert_eq!(((t * 0x8081) >> 16) >> 7, t / 255, "m={m} a={a} b={b}");
                }
            }
        }
    }

    /// Les lignes écrites à la main contre celle de base, pour toutes les paires de pixels.
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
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
