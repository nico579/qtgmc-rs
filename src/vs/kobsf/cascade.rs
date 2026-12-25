//! `kobsf` sans image intermédiaire.
//!
//! Le script enchaîne sept ou huit filtres, qui rendent chacun une image entière : la différence,
//! ses extrêmes, leur adoucissement, les extrêmes inverses, et deux expressions. Chaque ligne d'un
//! étage ne lit pourtant que quelques lignes du précédent. On les calcule donc en cascade, une
//! ligne à la fois, et chaque étage ne garde que les huit dernières, qui tiennent dans le cache L1.
//!
//! La cascade est la même pour tous les processeurs. Seul le calcul d'une ligne s'écrit dans leurs
//! instructions, chez `avx2` et chez `neon`.

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "x86_64")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

use super::super::around::mean8;
use crate::plane::{Plane, nearest};

/// Vrai si la cascade peut traiter des plans de `w` pixels de large.
pub(super) fn handles(w: usize) -> bool {
    kernels::handles(w)
}

/// `kobsf`, quand on rogne et fait regrossir de `k` lignes, 1, 2 ou 3, en adoucissant ou non entre
/// les deux (voir `Strength`).
pub(super) fn kobsf(smooth: &Plane, before: &Plane, k: usize, soften: bool) -> Plane {
    match k {
        1 => rolling::<3>(smooth, before, soften),
        2 => rolling::<5>(smooth, before, soften),
        3 => rolling::<7>(smooth, before, soften),
        _ => unreachable!("{k} lignes de part et d'autre"),
    }
}

/// Les dernières lignes calculées d'une image intermédiaire.
struct Ring {
    w: usize,
    rows: Vec<u8>,
}

impl Ring {
    /// Assez pour le retard d'un étage sur l'autre : la différence sert encore à la ligne y quand
    /// les extrêmes de la ligne y + 4 demandent sa ligne y + 7.
    const ROWS: usize = 8;

    fn new(w: usize) -> Ring {
        Ring { w, rows: vec![0; w * Self::ROWS] }
    }

    fn row(&self, y: usize) -> &[u8] {
        &self.rows[y % Self::ROWS * self.w..][..self.w]
    }

    fn row_mut(&mut self, y: usize) -> &mut [u8] {
        &mut self.rows[y % Self::ROWS * self.w..][..self.w]
    }

    /// Les N lignes centrées sur y ; au-delà du bord, la dernière se répète.
    fn around<const N: usize>(&self, y: usize, h: usize) -> [&[u8]; N] {
        std::array::from_fn(|i| self.row(nearest((y + i) as isize - (N / 2) as isize, h)))
    }
}

/// La cascade, pour des extrêmes sur N lignes. Chaque ligne de sortie demande aux étages les lignes
/// qui leur manquent encore, et chaque étage au précédent.
fn rolling<const N: usize>(smooth: &Plane, before: &Plane, soften: bool) -> Plane {
    let (w, h) = (smooth.w, smooth.h);
    assert!(handles(w) && (w, h) == (before.w, before.h));
    let [mut diff, mut low, mut high, mut crests, mut hollows] = [(); 5].map(|()| Ring::new(w));
    // La prochaine ligne de chaque étage : différence, extrêmes, adoucissement.
    let (mut next_diff, mut next_extremes, mut next_soft) = (0, 0, 0);
    let last = |y: usize| y.min(h - 1);
    // SAFETY : `handles` vient de vérifier que les instructions des noyaux sont présentes.
    Plane::from_rows(w, h, |y, out| unsafe {
        while next_soft <= last(y + N / 2) {
            while next_extremes <= last(next_soft + 1) {
                while next_diff <= last(next_extremes + N / 2) {
                    kernels::difference(before.row(next_diff), smooth.row(next_diff), diff.row_mut(next_diff));
                    next_diff += 1;
                }
                let e = next_extremes;
                kernels::extremes(diff.around::<N>(e, h), low.row_mut(e), high.row_mut(e));
                next_extremes += 1;
            }
            if soften {
                let s = next_soft;
                deflate_inflate(low.around(s, h), high.around(s, h), crests.row_mut(s), hollows.row_mut(s));
            }
            next_soft += 1;
        }
        // Sans adoucissement, les extrêmes servent tels quels.
        let (crests, hollows) = if soften { (&crests, &hollows) } else { (&low, &high) };
        kernels::give_back(smooth.row(y), diff.row(y), crests.around::<N>(y, h), hollows.around::<N>(y, h), out);
    })
}

/// Deflate de `low` et Inflate de `high` : chaque pixel, ou la moyenne de ses huit voisins si elle
/// est plus sombre, ou plus claire.
///
/// # Safety
/// Celle des noyaux : leurs instructions sont présentes.
unsafe fn deflate_inflate(low: [&[u8]; 3], high: [&[u8]; 3], crests: &mut [u8], hollows: &mut [u8]) {
    let n = crests.len();
    // SAFETY : garanti par l'appelant.
    unsafe { kernels::deflate_inflate_inner(low, high, crests, hollows) };
    // Aux deux bords, la colonne répétée.
    for x in [0, n - 1] {
        let at = |rows: [&[u8]; 3]| -> [u8; 9] {
            std::array::from_fn(|i| rows[i / 3][nearest((x + i % 3) as isize - 1, n)])
        };
        let (l, g) = (at(low), at(high));
        crests[x] = l[4].min(mean8(&l));
        hollows[x] = g[4].max(mean8(&g));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Strength, image_by_image};
    use super::{handles, kobsf};
    use crate::plane::Plane;
    use crate::test_util::Lcg;

    /// La cascade rend la suite de filtres, image par image, pour tous les réglages qu'elle prend,
    /// à toutes les largeurs jusqu'à 70 pixels, et à des hauteurs où les lignes voisines débordent
    /// des deux bords à la fois.
    #[test]
    fn cascade_matches_whole_images() {
        let mut draws = Lcg(778);
        let mut noise = |w: usize, h: usize| {
            // Des différences proches du neutre, où se jouent les expressions, et des écarts qui
            // dépassent un octet.
            Plane::from_rows(w, h, |_, row| {
                row.fill_with(|| match draws.below(16) {
                    0 => 0,
                    1 => 255,
                    2..=5 => draws.byte(),
                    _ => 120 + draws.below(16) as u8,
                });
            })
        };
        for w in (1..=70).filter(|&w| handles(w)) {
            for h in [1, 2, 3, 5, 8, 19] {
                let (smooth, before) = (noise(w, h), noise(w, h));
                for rep in [1, 3, 4, 6, 7, 8, 9] {
                    let how = Strength::new(rep);
                    let want = image_by_image(&smooth, &before, &how);
                    assert!(kobsf(&smooth, &before, how.thin, how.soften) == want, "rep {rep}, {w}x{h}");
                }
            }
        }
    }
}
