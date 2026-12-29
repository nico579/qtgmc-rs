//! Les positions entre deux pixels.
//!
//! Un objet ne se déplace pas d'un nombre entier de pixels. Pour comparer un bloc à une image décalée
//! d'un demi-pixel, ou d'un quart, on calcule d'avance les images ainsi décalées : trois de plus au
//! demi-pixel, quinze au quart. Chercher à mi-chemin ne coûte alors pas plus cher que chercher sur un
//! pixel : on lit un autre plan.
//!
//! Que vaut l'image entre deux pixels ? Le filtre est au choix, `SubPelInterp` dans QTGMC : la
//! moyenne des deux, qui adoucit, ou une courbe qui passe par quatre pixels, ou par six.

use super::planes::{PelPlane, average, average_rows, grow};
use super::wiener::wiener;
use crate::pixel::{Depth, Pixel, Wide};
use crate::pool::Pixels;

/// Les filtres au demi-pixel, dans l'ordre de leurs numéros (`sharp` dans MSuper).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sharp {
    /// La moyenne des deux voisins, ou des quatre en diagonale.
    Bilinear,
    /// La cubique de Catmull et Rom, (-1, 9, 9, -1)/16.
    Bicubic,
    /// Le filtre de Wiener, (1, -5, 20, 20, -5, 1)/32, celui des préréglages.
    Wiener,
}

impl Sharp {
    /// Combien de pixels le filtre pèse de chaque côté.
    fn reach(self) -> usize {
        match self {
            Sharp::Bilinear => 1,
            Sharp::Bicubic => 2,
            Sharp::Wiener => 3,
        }
    }

    /// Filtre toute une ligne : `row(i)` en donne les i-ièmes pixels à peser, de gauche à droite ou de
    /// haut en bas.
    #[inline(always)]
    fn apply<'a, P: Pixel>(self, out: &mut [P], row: impl Fn(usize) -> &'a [P], depth: Depth) {
        match self {
            Sharp::Bilinear => average_rows(out, row(0), row(1)),
            Sharp::Bicubic => bicubic(out, [row(0), row(1), row(2), row(3)], depth),
            Sharp::Wiener => wiener(out, [row(0), row(1), row(2), row(3), row(4), row(5)], depth),
        }
    }
}

/// La précision du mouvement : en combien de parts, `pel`, se divise un pixel dans chaque sens, et le
/// filtre qui calcule l'image entre deux pixels.
#[derive(Clone, Copy, Debug)]
pub struct SubPixel {
    pub pel: usize,
    pub sharp: Sharp,
}

impl SubPixel {
    /// Les réglages `pel` et `sharp` de MSuper, refusés comme il les refuse.
    pub fn new(pel: usize, sharp: i32) -> Result<SubPixel, String> {
        if !matches!(pel, 1 | 2 | 4) {
            return Err("Super: pel must be 1, 2, or 4.".into());
        }
        let sharp = match sharp {
            0 => Sharp::Bilinear,
            1 => Sharp::Bicubic,
            2 => Sharp::Wiener,
            _ => return Err("Super: sharp must be between 0 and 2 (inclusive).".into()),
        };
        Ok(SubPixel { pel, sharp })
    }

    pub const fn wiener(pel: usize) -> SubPixel {
        SubPixel { pel, sharp: Sharp::Wiener }
    }
}

impl<P: Pixel, const C: usize> PelPlane<P, C> {
    /// Ajoute les sous-plans que demande la précision du mouvement.
    pub(super) fn refine(&mut self, sub: SubPixel, depth: Depth) {
        if sub.pel > 1 {
            half_pel(self, sub.sharp, depth);
        }
        if sub.pel > 2 {
            quarter_pel(self);
        }
    }
}

crate::simd::multiversion! {
    /// Ajoute les trois sous-plans au demi-pixel : à droite, en bas, et les deux à la fois.
    ///
    /// Le filtre se choisit ici, une fois pour toutes : le compilateur écrit un balayage pour chacun,
    /// au lieu d'un seul qui se poserait la question à chaque ligne.
    fn half_pel<P: Pixel, const C: usize>(plane: &mut PelPlane<P, C>, sharp: Sharp, depth: Depth) {
        match sharp {
            Sharp::Bilinear => sweep(plane, Sharp::Bilinear, depth),
            Sharp::Bicubic => sweep(plane, Sharp::Bicubic, depth),
            Sharp::Wiener => sweep(plane, Sharp::Wiener, depth),
        }
    }
}

/// MVTools passe trois fois sur l'image entière, une par sous-plan. Un seul balayage suffit : la ligne
/// y de chacun ne lit que quelques lignes du plan, ou celle qu'on vient d'écrire, toutes encore dans le
/// cache.
#[inline(always)]
fn sweep<P: Pixel, const C: usize>(plane: &mut PelPlane<P, C>, sharp: Sharp, depth: Depth) {
    let (pitch, rows) = (plane.pitch, plane.rows);
    let row = |y: usize| &plane.sub[0][y * pitch..][..pitch];
    let [mut right, mut below, mut both] = [(); 3].map(|()| P::pool().room(pitch * rows));
    for y in 0..rows {
        let below = grow(&mut below, pitch);
        between_columns::<_, C>(sharp, grow(&mut right, pitch), row(y), depth);
        between_rows(sharp, below, y, rows, row, depth);
        if sharp == Sharp::Bilinear {
            between_four::<_, C>(grow(&mut both, pitch), row(y), row((y + 1).min(rows - 1)));
        } else {
            between_columns::<_, C>(sharp, grow(&mut both, pitch), below, depth);
        }
    }
    plane.sub.extend([right, below, both].map(Pixels::from));
    plane.pel = 2;
}

/// Une ligne vue un demi-pixel plus à droite. Près des bords, où il manque des pixels au filtre, c'est
/// la moyenne des deux voisins ; et le dernier pixel, qui n'en a qu'un, est recopié.
#[inline(always)]
fn between_columns<P: Pixel, const C: usize>(sharp: Sharp, out: &mut [P], row: &[P], depth: Depth) {
    let (first, last) = (C * (sharp.reach() - 1), out.len() - C);
    let end = last - C * sharp.reach();
    let row = &row[..out.len()];
    for i in (0..first).chain(end..last) {
        out[i] = average(row[i], row[i + C]);
    }
    sharp.apply(&mut out[first..end], |i| &row[C * i..], depth);
    out[last..].copy_from_slice(&row[last..]);
}

/// La même chose entre la ligne y et la suivante, d'un plan qui en compte `rows`.
#[inline(always)]
fn between_rows<'a, P: Pixel>(
    sharp: Sharp,
    out: &mut [P],
    y: usize,
    rows: usize,
    row: impl Fn(usize) -> &'a [P],
    depth: Depth,
) {
    let first = sharp.reach() - 1;
    if y + 1 == rows {
        out.copy_from_slice(row(y));
    } else if y < first || y + 1 + sharp.reach() >= rows {
        average_rows(out, row(y), row(y + 1));
    } else {
        sharp.apply(out, |i| row(y - first + i), depth);
    }
}

#[inline(always)]
fn bicubic<P: Pixel>(out: &mut [P], rows: [&[P]; 4], depth: Depth) {
    let (n, wide) = (out.len(), P::Wide::new);
    let [a, b, c, d] = rows.map(|row| &row[..n]);
    for (i, o) in out.iter_mut().enumerate() {
        let sum = wide(9) * (b[i].wide() + c[i].wide()) - a[i].wide() - d[i].wide();
        *o = P::bounded((sum + wide(8)) >> 4, depth);
    }
}

/// La moyenne de quatre pixels en carré : pour le filtre bilinéaire, MVTools ne passe pas par la ligne
/// du dessous. Dans la dernière colonne il n'en reste que deux.
#[inline(always)]
fn between_four<P: Pixel, const C: usize>(out: &mut [P], row: &[P], next: &[P]) {
    let last = out.len() - C;
    let four = row.iter().zip(&row[C..]).zip(next.iter().zip(&next[C..]));
    for (o, ((&a, &b), (&c, &d))) in out[..last].iter_mut().zip(four) {
        *o = P::narrow((a.wide() + b.wide() + c.wide() + d.wide() + P::Wide::new(2)) >> 2);
    }
    average_rows(&mut out[last..], &row[last..], &next[last..]);
}

crate::simd::multiversion! {
    /// Du demi-pixel au quart (mvpRefine).
    ///
    /// On a déjà quatre des seize sous-plans, ceux que séparent des demi-pixels. Chacun des autres est la
    /// moyenne de ses deux voisins, d'abord entre deux lignes, puis entre deux colonnes. Au troisième
    /// quart, le second voisin est le plan d'où l'on est parti, un pixel plus loin.
    fn quarter_pel<P: Pixel, const C: usize>(plane: &mut PelPlane<P, C>) {
        let pitch = plane.pitch;
        let Ok([full, right, below, both]) = <[_; 4]>::try_from(std::mem::take(&mut plane.sub)) else {
            unreachable!("le quart de pixel part du demi-pixel");
        };
        let one = [middle(&full, &below), middle(&right, &both)];
        let three = [middle_below(&full, &below, pitch), middle_below(&right, &both, pitch)];
        for [left, right] in [[full, right], one, [below, both], three] {
            let (one, three) = (middle(&left, &right), middle_right::<_, C>(&left, &right, pitch));
            plane.sub.extend([left, one, right, three]);
        }
        plane.pel = 4;
    }
}

/// À mi-chemin de deux plans.
#[inline(always)]
fn middle<P: Pixel>(a: &[P], b: &[P]) -> Pixels<P> {
    let mut out = P::pool().room(a.len());
    put_averages(&mut out, a, b);
    out.into()
}

/// `a` se lit une ligne plus bas. La dernière n'en a pas : MVTools ne l'écrit pas, et elle reste à
/// zéro.
#[inline(always)]
fn middle_below<P: Pixel>(a: &[P], b: &[P], pitch: usize) -> Pixels<P> {
    let mut out = P::pool().room(a.len());
    put_averages(&mut out, &a[pitch..], b);
    grow(&mut out, pitch);
    out.into()
}

/// `a` se lit une colonne plus à droite, et c'est la dernière qui reste à zéro.
#[inline(always)]
fn middle_right<P: Pixel, const C: usize>(a: &[P], b: &[P], pitch: usize) -> Pixels<P> {
    let mut out = P::pool().room(a.len());
    for (a, b) in a.chunks_exact(pitch).zip(b.chunks_exact(pitch)) {
        put_averages(&mut out, &a[C..], b);
        grow(&mut out, C);
    }
    out.into()
}

/// Ajoute à `out` la moyenne de chaque pixel de `a` et de `b`.
#[inline(always)]
fn put_averages<P: Pixel>(out: &mut Vec<P>, a: &[P], b: &[P]) {
    out.extend(a.iter().zip(b).map(|(&a, &b)| average(a, b)));
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::mvtools::planes::tests::{assert_same_plane, interleaved, random_plane};
    use crate::test_util::Lcg;

    const SHARPS: [Sharp; 3] = [Sharp::Bilinear, Sharp::Bicubic, Sharp::Wiener];
    const SIZES: [(usize, usize); 4] = [(7, 6), (8, 9), (37, 23), (720, 40)];

    /// Le filtre de Wiener en entiers de 32 bits, comme MVTools l'écrit.
    pub(in crate::mvtools) fn wiener_naive([a, b, c, d, e, f]: [i32; 6], depth: Depth) -> i32 {
        ((a - 5 * b + 20 * c + 20 * d - 5 * e + f + 16) >> 5).clamp(0, depth.peak())
    }

    /// La position qui suit d'un demi-pixel le i-ième de n pixels, dont `g(k)` est le k-ième après lui.
    fn half_naive(sharp: Sharp, i: usize, n: usize, g: impl Fn(isize) -> i32, depth: Depth) -> i32 {
        match sharp {
            Sharp::Bicubic if (1..n - 3).contains(&i) => {
                ((9 * (g(0) + g(1)) - (g(-1) + g(2)) + 8) >> 4).clamp(0, depth.peak())
            }
            Sharp::Wiener if (2..n - 4).contains(&i) => wiener_naive([g(-2), g(-1), g(0), g(1), g(2), g(3)], depth),
            _ => (g(0) + if i + 1 < n { g(1) } else { g(0) } + 1) >> 1,
        }
    }

    /// Les trois sous-plans au demi-pixel, une passe après l'autre comme mvpRefine.
    fn half_pel_naive<P: Pixel>(sharp: Sharp, full: &[P], pitch: usize, rows: usize, depth: Depth) -> [Vec<P>; 3] {
        let pass = |src: &[P], step: usize| -> Vec<P> {
            let place = |k: usize| if step == 1 { (k % pitch, pitch) } else { (k / pitch, rows) };
            let pixel = |k: usize| {
                let (i, n) = place(k);
                P::new(half_naive(sharp, i, n, |d| src[k.wrapping_add_signed(d * step as isize)].int(), depth))
            };
            (0..src.len()).map(pixel).collect()
        };
        let vertical = pass(full, pitch);
        let diagonal = if sharp == Sharp::Bilinear {
            let four = |k: usize| {
                let right = usize::from(k % pitch + 1 < pitch);
                let below = if k / pitch + 1 < rows { pitch } else { 0 };
                let sum: i32 = [k, k + right, k + below, k + below + right].iter().map(|&k| full[k].int()).sum();
                P::new((sum + 2) >> 2)
            };
            (0..full.len()).map(four).collect()
        } else {
            pass(&vertical, 1)
        };
        [pass(full, 1), vertical, diagonal]
    }

    /// Le balayage unique vaut les trois passes de MVTools, valeurs extrêmes comprises.
    #[test]
    fn half_pel_matches_naive() {
        half_pel_matches_naive_on::<u8>(8);
        half_pel_matches_naive_on::<u16>(10);
        half_pel_matches_naive_on::<u16>(16);
    }

    fn half_pel_matches_naive_on<P: Pixel>(bits: u32) {
        let (mut rng, depth) = (Lcg(5), Depth::new(bits).unwrap());
        for ((pitch, rows), sharp) in SIZES.iter().flat_map(|&size| SHARPS.map(|sharp| (size, sharp))) {
            let mut plane: PelPlane<P> = random_plane((pitch, rows), (0, 0), depth, &mut rng);
            let full = plane.sub[0].to_vec();
            let [right, below, both] = half_pel_naive(sharp, &full, pitch, rows, depth);
            plane.refine(SubPixel { pel: 2, sharp }, depth);
            assert_eq!(plane.pel, 2);
            for (got, want) in plane.sub.iter().zip([full, right, below, both]) {
                assert!(got[..] == want[..], "{sharp:?}, {pitch}x{rows}, {bits} bits");
            }
        }
    }

    /// Les seize sous-plans au quart de pixel, un par un, comme mvpRefine les fait dans un cadre mis à
    /// zéro : le plan à faire, les deux dont il est la moyenne, le premier se lisant `shift` pixels plus
    /// loin, et la largeur et la hauteur que l'on écrit.
    fn quarter_pel_naive<P: Pixel>(
        sharp: Sharp,
        full: &[P],
        pitch: usize,
        rows: usize,
        depth: Depth,
    ) -> Vec<Vec<P>> {
        let mut p = vec![vec![P::default(); full.len()]; 16];
        p[0] = full.to_vec();
        [p[2], p[8], p[10]] = half_pel_naive(sharp, full, pitch, rows, depth);
        let steps = [
            (1, 0, 0, 2, pitch, rows),
            (9, 8, 0, 10, pitch, rows),
            (4, 0, 0, 8, pitch, rows),
            (6, 2, 0, 10, pitch, rows),
            (5, 4, 0, 6, pitch, rows),
            (3, 0, 1, 2, pitch - 1, rows),
            (11, 8, 1, 10, pitch - 1, rows),
            (12, 0, pitch, 8, pitch, rows - 1),
            (14, 2, pitch, 10, pitch, rows - 1),
            (13, 12, 0, 14, pitch, rows),
            (7, 4, 1, 6, pitch - 1, rows),
            (15, 12, 1, 14, pitch - 1, rows),
        ];
        for (to, a, shift, b, w, h) in steps {
            for k in (0..h).flat_map(|y| y * pitch..y * pitch + w) {
                p[to][k] = P::new((p[a][k + shift].int() + p[b][k].int() + 1) >> 1);
            }
        }
        p
    }

    /// Les seize sous-plans valent ceux de mvpRefine, marges nulles comprises, et `at` désigne pour
    /// chaque position le bon plan et le bon pixel.
    #[test]
    fn quarter_pel_matches_naive() {
        quarter_pel_matches_naive_on::<u8>(8);
        quarter_pel_matches_naive_on::<u16>(12);
    }

    fn quarter_pel_matches_naive_on<P: Pixel>(bits: u32) {
        let (mut rng, depth) = (Lcg(11), Depth::new(bits).unwrap());
        for ((pitch, rows), sharp) in SIZES.iter().flat_map(|&size| SHARPS.map(|sharp| (size, sharp))) {
            let mut plane: PelPlane<P> = random_plane((pitch, rows), (0, 0), depth, &mut rng);
            let want = quarter_pel_naive(sharp, &plane.sub[0], pitch, rows, depth);
            plane.refine(SubPixel { pel: 4, sharp }, depth);
            assert_eq!((plane.pel, plane.sub.len()), (4, 16));
            for (i, (got, want)) in plane.sub.iter().zip(&want).enumerate() {
                assert!(got[..] == want[..], "{sharp:?}, plan {i}, {pitch}x{rows}, {bits} bits");
            }
            for (y, x) in (0..4 * rows).flat_map(|y| (0..4 * pitch).map(move |x| (y, x))) {
                let there = plane.at(x as i32, y as i32);
                let pixel = want[x % 4 + 4 * (y % 4)][y / 4 * pitch + x / 4];
                assert_eq!(there.plane[there.start], pixel, "({x}, {y}), {pitch}x{rows}");
            }
        }
    }

    /// U et V entrelacés donnent l'entrelacement de ce que donnent U et V.
    #[test]
    fn interleaved_chroma_is_refined_like_two_planes() {
        let (mut rng, depth) = (Lcg(13), Depth::EIGHT);
        for size in [(13, 9), (16, 16), (344, 23), (3, 3), (2, 2), (5, 1), (4, 2)] {
            let [u, v] = [(); 2].map(|()| random_plane::<u8>(size, (4, 4), depth, &mut rng));
            for (pel, sharp) in [2, 4].into_iter().flat_map(|pel| SHARPS.map(|sharp| (pel, sharp))) {
                let sub = SubPixel { pel, sharp };
                let (mut u, mut v, mut uv) = (u.clone(), v.clone(), interleaved(&u, &v));
                u.refine(sub, depth);
                v.refine(sub, depth);
                uv.refine(sub, depth);
                assert_same_plane(&uv, &interleaved(&u, &v), &format!("{size:?}, pel {pel}, {sharp:?}"));
            }
        }
    }
}
