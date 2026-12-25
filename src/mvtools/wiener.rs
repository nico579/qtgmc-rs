//! Le filtre au demi-pixel : que vaut une image entre deux pixels ?
//!
//! La moyenne des deux voisins adoucirait tout ce qui est fin. Ce filtre en regarde six, trois de
//! chaque côté, et leur donne les poids (1, -5, 20, 20, -5, 1)/32 : les deux du milieu comptent
//! presque tout, et ce qu'on retranche des suivants rend leur netteté aux contours. La norme de
//! compression H.264 emploie le même ; MVTools l'appelle le filtre de Wiener.

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "x86_64")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

/// Filtre une ligne entière. `rows` donne les six pixels que pèse chacun de ceux de `out` : la même
/// ligne, un pixel plus loin à chaque fois, ou six lignes qui se suivent.
#[inline(always)]
pub(super) fn wiener(out: &mut [u8], rows: [&[u8]; 6]) {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if kernels::handles(out.len()) {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::wiener(out, rows) };
    }
    wiener_base(out, rows);
}

/// Le même filtre pour tout processeur. Seize bits suffisent : la somme va de -2 534 à 10 726.
#[inline(always)]
fn wiener_base(out: &mut [u8], rows: [&[u8]; 6]) {
    let n = out.len();
    let [a, b, c, d, e, f] = rows.map(|row| &row[..n]);
    for (i, o) in out.iter_mut().enumerate() {
        let at = |row: &[u8]| i16::from(row[i]);
        let sum = at(a) - 5 * at(b) + 20 * at(c) + 20 * at(d) - 5 * at(e) + at(f);
        *o = ((sum + 16) >> 5).clamp(0, 255) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvtools::planes::tests::random_bytes;
    use crate::mvtools::subpel::tests::wiener_naive;
    use crate::test_util::Lcg;

    /// Les deux versions rendent la formule de MVTools, à toutes les longueurs autour de celle d'un
    /// lot, saturations comprises.
    #[test]
    fn wiener_versions_match_naive() {
        let mut rng = Lcg(23);
        for n in (1..=100).chain([688, 720]) {
            let rows: [Vec<u8>; 6] = std::array::from_fn(|_| random_bytes(n, &mut rng));
            let rows = rows.each_ref().map(|row| &row[..]);
            let want: Vec<u8> = (0..n).map(|i| wiener_naive(rows.map(|row| i32::from(row[i])))).collect();
            let (mut base, mut best) = (vec![0; n], vec![0; n]);
            wiener_base(&mut base, rows);
            wiener(&mut best, rows);
            assert_eq!(base, want, "version commune, {n} pixels");
            assert_eq!(best, want, "version choisie, {n} pixels");
        }
    }
}
