//! `kobsf` sans image intermédiaire.
//!
//! Le script enchaîne sept ou huit filtres, qui rendent chacun une image entière : la différence,
//! ses extrêmes, leur adoucissement, les extrêmes inverses, et deux expressions. Chaque ligne d'un
//! étage ne lit pourtant que quelques lignes du précédent. On les calcule donc en cascade, une
//! ligne à la fois, et chaque étage ne garde que les huit dernières, qui tiennent dans le cache L1.
//!
//! La cascade est la même pour tous. Seul le calcul d'une ligne d'octets s'écrit dans les instructions
//! de chaque processeur, chez `avx2` et chez `neon`.

#[cfg(target_feature = "sse2")]
mod avx2;
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_feature = "sse2")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

use super::super::around::{deflated, inflated, neighbourhood_row};
use super::super::blend;
use super::give_back_row;
use crate::pixel::{Depth, Pixel};
use crate::plane::{Plane, nearest};
use crate::simd::multiversion;

/// `kobsf`, quand on rogne et fait regrossir de `k` lignes, 1, 2 ou 3, en adoucissant ou non entre
/// les deux (voir `Strength`).
pub(super) fn kobsf<P: Pixel>(
    smooth: &Plane<P>,
    before: &Plane<P>,
    k: usize,
    soften: bool,
    depth: Depth,
) -> Plane<P> {
    match k {
        1 => rolling::<P, 3>(smooth, before, soften, depth),
        2 => rolling::<P, 5>(smooth, before, soften, depth),
        3 => rolling::<P, 7>(smooth, before, soften, depth),
        _ => unreachable!("{k} lignes de part et d'autre"),
    }
}

/// Les dernières lignes calculées d'une image intermédiaire.
struct Ring<P> {
    w: usize,
    rows: Vec<P>,
}

impl<P: Pixel> Ring<P> {
    /// Assez pour le retard d'un étage sur l'autre : la différence sert encore à la ligne y quand
    /// les extrêmes de la ligne y + 4 demandent sa ligne y + 7.
    const ROWS: usize = 8;

    fn new(w: usize) -> Ring<P> {
        Ring { w, rows: vec![P::default(); w * Self::ROWS] }
    }

    fn row(&self, y: usize) -> &[P] {
        &self.rows[y % Self::ROWS * self.w..][..self.w]
    }

    fn row_mut(&mut self, y: usize) -> &mut [P] {
        &mut self.rows[y % Self::ROWS * self.w..][..self.w]
    }

    /// Les N lignes centrées sur y ; au-delà du bord, la dernière se répète.
    fn around<const N: usize>(&self, y: usize, h: usize) -> [&[P]; N] {
        std::array::from_fn(|i| self.row(nearest((y + i) as isize - (N / 2) as isize, h)))
    }
}

/// La cascade, pour des extrêmes sur N lignes. Chaque ligne de sortie demande aux étages les lignes
/// qui leur manquent encore, et chaque étage au précédent.
fn rolling<P: Pixel, const N: usize>(
    smooth: &Plane<P>,
    before: &Plane<P>,
    soften: bool,
    depth: Depth,
) -> Plane<P> {
    let (w, h) = (smooth.w, smooth.h);
    assert_eq!((w, h), (before.w, before.h));
    let [mut diff, mut low, mut high, mut crests, mut hollows] = [(); 5].map(|()| Ring::new(w));
    // La prochaine ligne de chaque étage : différence, extrêmes, adoucissement.
    let (mut next_diff, mut next_extremes, mut next_soft) = (0, 0, 0);
    let last = |y: usize| y.min(h - 1);
    Plane::from_rows(w, h, |y, out| {
        while next_soft <= last(y + N / 2) {
            while next_extremes <= last(next_soft + 1) {
                while next_diff <= last(next_extremes + N / 2) {
                    difference(before.row(next_diff), smooth.row(next_diff), diff.row_mut(next_diff), depth);
                    next_diff += 1;
                }
                let e = next_extremes;
                extremes(diff.around::<N>(e, h), low.row_mut(e), high.row_mut(e));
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
        finish(smooth.row(y), diff.row(y), crests.around::<N>(y, h), hollows.around::<N>(y, h), out, depth);
    })
}

/// Une ligne de MakeDiff : `a` - `b`.
fn difference<P: Pixel>(a: &[P], b: &[P], out: &mut [P], depth: Depth) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some([a, b]), Some(out)) = (P::bytes([a, b]), P::bytes_mut(out))
        && kernels::handles(out.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::difference(a, b, out) };
    }
    difference_base(a, b, out, depth);
}

multiversion! {
    fn difference_base<P: Pixel>(a: &[P], b: &[P], out: &mut [P], depth: Depth) {
        for ((o, &a), &b) in out.iter_mut().zip(a).zip(b) {
            *o = blend::difference(a, b, depth);
        }
    }
}

/// Le plus sombre et le plus clair de N lignes, colonne par colonne.
fn extremes<P: Pixel, const N: usize>(rows: [&[P]; N], low: &mut [P], high: &mut [P]) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some(rows), Some(low), Some(high)) = (P::bytes(rows), P::bytes_mut(low), P::bytes_mut(high))
        && kernels::handles(low.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::extremes(rows, low, high) };
    }
    extremes_base(rows, low, high);
}

multiversion! {
    fn extremes_base<P: Pixel, const N: usize>(rows: [&[P]; N], low: &mut [P], high: &mut [P]) {
        let n = low.len();
        let (rows, high) = (rows.map(|r| &r[..n]), &mut high[..n]);
        for x in 0..n {
            let (mut darkest, mut lightest) = (rows[0][x], rows[0][x]);
            for r in &rows[1..] {
                (darkest, lightest) = (darkest.min(r[x]), lightest.max(r[x]));
            }
            (low[x], high[x]) = (darkest, lightest);
        }
    }
}

/// Deflate de `low` et Inflate de `high` : chaque pixel, ou la moyenne de ses huit voisins si elle
/// est plus sombre, ou plus claire.
fn deflate_inflate<P: Pixel>(low: [&[P]; 3], high: [&[P]; 3], crests: &mut [P], hollows: &mut [P]) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some(low), Some(high)) = (P::bytes(low), P::bytes(high))
        && let (Some(crests), Some(hollows)) = (P::bytes_mut(crests), P::bytes_mut(hollows))
        && kernels::handles(crests.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        unsafe { kernels::deflate_inflate_inner(low, high, crests, hollows) };
        // Aux deux bords, la colonne répétée.
        let n = crests.len();
        for x in [0, n - 1] {
            let around = |rows: [&[u8]; 3]| {
                std::array::from_fn(|i| rows[i / 3][nearest((x + i % 3) as isize - 1, n)])
            };
            (crests[x], hollows[x]) = (deflated(around(low)), inflated(around(high)));
        }
        return;
    }
    neighbourhood_row(low[0], low[1], low[2], crests, &deflated);
    neighbourhood_row(high[0], high[1], high[2], hollows, &inflated);
}

/// La fin de la cascade : `give_back_row`.
fn finish<P: Pixel, const N: usize>(
    smooth: &[P],
    diff: &[P],
    crests: [&[P]; N],
    hollows: [&[P]; N],
    out: &mut [P],
    depth: Depth,
) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some([smooth, diff]), Some(crests), Some(hollows)) =
        (P::bytes([smooth, diff]), P::bytes(crests), P::bytes(hollows))
        && let Some(out) = P::bytes_mut(out)
        && kernels::handles(out.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::give_back(smooth, diff, crests, hollows, out) };
    }
    give_back_row(smooth, diff, crests, hollows, out, depth);
}

#[cfg(test)]
mod tests {
    use super::super::{Strength, one_by_one};
    use super::kobsf;
    use crate::pixel::{Depth, Pixel};
    use crate::plane::Plane;
    use crate::test_util::Lcg;

    /// La cascade rend la suite de filtres, image par image, pour tous les réglages qu'elle prend,
    /// à toutes les largeurs jusqu'à 70 pixels, et à des hauteurs où les lignes voisines débordent
    /// des deux bords à la fois.
    #[test]
    fn cascade_matches_whole_images() {
        cascade_matches_whole_images_on::<u8>(8);
        cascade_matches_whole_images_on::<u16>(16);
    }

    fn cascade_matches_whole_images_on<P: Pixel>(bits: u32) {
        let depth = Depth::new(bits).unwrap();
        let mut draws = Lcg(778);
        let mut noise = |w: usize, h: usize| {
            // Des différences proches du neutre, où se jouent les expressions, et des écarts qui
            // dépassent le blanc.
            let any = 1 << bits;
            Plane::from_rows(w, h, |_, row| {
                row.fill_with(|| {
                    P::new(match draws.below(16) {
                        0 => 0,
                        1 => depth.peak(),
                        2..=5 => draws.below(any) as i32,
                        _ => depth.scale(120) + draws.below(any / 16) as i32,
                    })
                });
            })
        };
        for w in 1..=70 {
            for h in [1, 2, 3, 5, 8, 19] {
                let (smooth, before) = (noise(w, h), noise(w, h));
                for rep in [1, 3, 4, 6, 7, 8, 9] {
                    let how = Strength::new(rep);
                    let want = one_by_one(&smooth, &before, rep, depth);
                    let got = kobsf(&smooth, &before, how.thin, how.soften, depth);
                    assert!(got == want, "rep {rep}, {w}x{h}, {bits} bits");
                }
            }
        }
    }
}
