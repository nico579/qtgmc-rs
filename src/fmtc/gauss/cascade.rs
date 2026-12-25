//! Le flou d'une image plus large que haute, une ligne à la fois : la largeur, puis la hauteur.
//!
//! La seconde passe ne lit que huit ou neuf lignes de la première. On calcule celles-ci au fur et à
//! mesure, et un anneau les garde dans le cache L1. Une image entière sur 16 bits en sortirait avant
//! d'être relue, et on la relit huit fois.
//!
//! La cascade est la même pour tous les processeurs. Seules les sommes s'écrivent dans leurs
//! instructions, chez `x86` et chez `neon`.

#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "x86_64")]
mod x86;
#[cfg(target_arch = "aarch64")]
use neon as kernels;
#[cfg(target_arch = "x86_64")]
use x86 as kernels;

use super::fir::{Fir, TAPS};
use super::{store, to8};
use crate::plane::Plane;
use crate::simd::multiversion;
use std::ops::Range;

/// Ce que les noyaux de la première passe peuvent lire après le dernier pixel de la ligne.
const PADDING: usize = 32;

/// Les deux passes. `runs` donne les colonnes voisines qui partagent leurs coefficients.
pub(super) fn apply(src: &Plane, across: &[Fir], runs: &[Range<usize>], down: &[Fir]) -> Plane {
    assert!(across.iter().chain(down).all(|f| (1..=TAPS).contains(&f.coefs.len())));
    assert!(across.iter().all(|f| f.start + f.coefs.len() <= src.w));
    assert!(down.iter().all(|f| f.start + f.coefs.len() <= src.h));
    // La seconde passe avance : les lignes d'avant le début d'un filtre ne serviront plus.
    assert!(down.is_sorted_by_key(|f| f.start));
    let w = across.len();
    let (mut line, mut ring) = (vec![0i16; src.w + PADDING], vec![0i16; TAPS * w]);
    let mut next = 0;
    Plane::from_rows(w, down.len(), |y, out| {
        let f = &down[y];
        while next < f.start + f.coefs.len() {
            centred(src.row(next), &mut line);
            let row = &mut ring[next % TAPS * w..][..w];
            for run in runs {
                let f = &across[run.start];
                horizontal(&line[f.start..], &f.coefs, &mut row[run.clone()]);
            }
            next += 1;
        }
        let rows: [&[i16]; TAPS] = std::array::from_fn(|k| &ring[(f.start + k) % TAPS * w..][..w]);
        vertical(&rows, &f.coefs, out);
    })
}

multiversion! {
    /// Les pixels d'une ligne, moins 128.
    fn centred(src: &[u8], out: &mut [i16]) {
        for (d, &x) in out.iter_mut().zip(src) {
            *d = x as i16 - 128;
        }
    }
}

/// La première passe, pour des colonnes voisines aux mêmes coefficients ; l'une commence où l'autre
/// a commencé, un pixel plus loin.
fn horizontal(line: &[i16], coefs: &[i32], out: &mut [i16]) {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    let done = kernels::horizontal(line, coefs, out);
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let done = 0;
    horizontal_from(done, line, coefs, out);
}

/// `horizontal` une colonne après l'autre, à partir de la `from`-ième. L'échantillon sur 16 bits,
/// centré sur zéro, vaut (x - 128)·256 : on multiplie la somme, plutôt que chacun.
fn horizontal_from(from: usize, line: &[i16], coefs: &[i32], out: &mut [i16]) {
    for (i, o) in out.iter_mut().enumerate().skip(from) {
        let sum: i32 = coefs.iter().zip(&line[i..]).map(|(&c, &v)| c * i32::from(v)).sum();
        *o = store(sum << 8);
    }
}

/// Une ligne de la seconde passe, en octets.
fn vertical(rows: &[&[i16]; TAPS], coefs: &[i32], out: &mut [u8]) {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    let done = kernels::vertical(rows, coefs, out);
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let done = 0;
    vertical_from(done, rows, coefs, out);
}

/// `vertical` une colonne après l'autre, à partir de la `from`-ième.
fn vertical_from(from: usize, rows: &[&[i16]; TAPS], coefs: &[i32], out: &mut [u8]) {
    for (x, o) in out.iter_mut().enumerate().skip(from) {
        let sum: i32 = coefs.iter().zip(rows).map(|(&c, r)| c * i32::from(r[x])).sum();
        *o = to8(store(sum));
    }
}

#[cfg(test)]
mod tests {
    use super::super::fir::runs;
    use super::super::tests::{definition, image};
    use super::*;
    use crate::test_util::Lcg;

    /// Des filtres quelconques, de un à neuf coefficients, parfois négatifs : leurs sommes dépassent
    /// les bornes que celles du flou, une moyenne, n'atteignent jamais.
    #[test]
    fn any_filter_matches_the_definition() {
        let mut draws = Lcg(12);
        for taps in 1..=TAPS {
            for (w, h) in [(7, 5), (15, 4), (16, 9), (33, 12), (50, 40)] {
                let mut coefs = || -> Vec<i32> { (0..taps).map(|_| draws.below(8000) as i32 - 3000).collect() };
                let same = coefs();
                let across: Vec<Fir> = (0..w).map(|start| Fir { start, coefs: same.clone() }).collect();
                let down: Vec<Fir> = (0..h).map(|start| Fir { start, coefs: coefs() }).collect();
                for flat in [false, true] {
                    let src = image(w + taps - 1, h + taps - 1, flat, &mut draws);
                    let want = definition(&src, &across, &down, true);
                    let got = apply(&src, &across, &runs(&across), &down);
                    assert!(got == want, "{taps} coefficients, {w}x{h}, aplats {flat}");
                }
            }
        }
    }
}
