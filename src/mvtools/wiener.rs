//! Le filtre au demi-pixel : que vaut une image entre deux pixels ?
//!
//! La moyenne des deux voisins adoucirait tout ce qui est fin. Ce filtre en regarde six, trois de
//! chaque côté, et leur donne les poids (1, -5, 20, 20, -5, 1)/32 : les deux du milieu comptent
//! presque tout, et ce qu'on retranche des suivants rend leur netteté aux contours. La norme de
//! compression H.264 emploie le même ; MVTools l'appelle le filtre de Wiener.

#[cfg(target_feature = "sse2")]
mod avx2;
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_feature = "sse2")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

use crate::pixel::{Depth, Pixel};

/// Filtre une ligne entière. `rows` donne les six pixels que pèse chacun de ceux de `out` : la même
/// ligne, un pixel plus loin à chaque fois, ou six lignes qui se suivent.
#[inline(always)]
pub(super) fn wiener<P: Pixel>(out: &mut [P], rows: [&[P]; 6], depth: Depth) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some(rows), Some(out)) = (P::bytes(rows), P::bytes_mut(out))
        && kernels::handles(out.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::wiener(out, rows) };
    }
    wiener_base(out, rows, depth);
}

/// Le même filtre pour tout processeur.
///
/// Écrivons A, B et C les sommes des pixels du bord, des suivants et du milieu : on veut (A - 5B + 20C)/32.
/// C'est aussi (((A - B)/4 - B + C)/4 + C)/2, et rien n'y dépasse alors 16 bits, tant que les pixels n'en
/// ont pas plus de 13. Arrondir chaque quart au-dessous ne change pas le résultat : x264 calcule ainsi.
#[inline(always)]
fn wiener_base<P: Pixel>(out: &mut [P], rows: [&[P]; 6], depth: Depth) {
    let (n, depth) = (out.len(), P::depth(depth));
    let [a, b, c, d, e, f] = rows.map(|row| &row[..n]);
    if depth.bits() <= 13 {
        let peak = depth.peak() as i16;
        for (i, o) in out.iter_mut().enumerate() {
            let sum = |one: &[P], other: &[P]| (one[i].int() + other[i].int()) as i16;
            let (far, near, middle) = (sum(a, f), sum(b, e), sum(c, d));
            let quarter = ((far - near) >> 2) - near + middle;
            *o = P::new(i32::from((((quarter >> 2) + middle + 1) >> 1).clamp(0, peak)));
        }
    } else {
        for (i, o) in out.iter_mut().enumerate() {
            let sum = |one: &[P], other: &[P]| one[i].int() + other[i].int();
            let whole = sum(a, f) - 5 * sum(b, e) + 20 * sum(c, d);
            *o = P::new(((whole + 16) >> 5).clamp(0, depth.peak()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvtools::planes::tests::random_pixels;
    use crate::mvtools::subpel::tests::wiener_naive;
    use crate::test_util::Lcg;

    /// Les deux versions rendent la formule de MVTools, à toutes les longueurs autour de celle d'un
    /// lot, saturations comprises.
    #[test]
    fn wiener_versions_match_naive() {
        wiener_versions_match_naive_on::<u8>(8);
        for bits in 9..=16 {
            wiener_versions_match_naive_on::<u16>(bits);
        }
    }

    fn wiener_versions_match_naive_on<P: Pixel>(bits: u32) {
        let (mut rng, depth) = (Lcg(23), Depth::new(bits).unwrap());
        for n in (1..=100).chain([688, 720]) {
            let rows: [Vec<P>; 6] = std::array::from_fn(|_| random_pixels(n, depth, &mut rng));
            let rows = rows.each_ref().map(|row| &row[..]);
            let want: Vec<P> = (0..n).map(|i| P::new(wiener_naive(rows.map(|row| row[i].int()), depth))).collect();
            let (mut base, mut best) = (vec![P::default(); n], vec![P::default(); n]);
            wiener_base(&mut base, rows, depth);
            wiener(&mut best, rows, depth);
            assert_eq!(base, want, "version commune, {n} pixels, {bits} bits");
            assert_eq!(best, want, "version choisie, {n} pixels, {bits} bits");
        }
    }
}
