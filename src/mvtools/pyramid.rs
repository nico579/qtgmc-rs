//! La pyramide : la même image, deux, quatre, huit fois plus petite.
//!
//! Un objet qui a parcouru quarante pixels n'en a parcouru que cinq dans l'image huit fois plus
//! petite, et quelques essais l'y trouvent. Le mouvement trouvé là, doublé, dit où chercher dans
//! l'image du dessous, et ainsi de suite jusqu'à l'image entière.
//!
//! On ne réduit pas une image en ne gardant qu'un pixel sur deux : un trait fin y disparaîtrait, ou
//! clignoterait d'une image à l'autre. Chaque pixel du niveau suivant est donc une moyenne de quatre
//! lignes et de quatre colonnes, aux poids (1, 3, 3, 1)/8 dans chaque sens. C'est le filtre
//! `rfilter=2` de MSuper (RB2BilinearFiltered).

use super::planes::{Level, PelPlane, average, average_rows, grow};
use crate::pixel::{Pixel, Wide};

/// Les `count` niveaux de la pyramide, du plus fin, que voici, au plus grossier. Tous ont des marges
/// de `margin` pixels de luma ; la chroma est `xr` fois plus étroite et `yr` fois moins haute.
pub(super) fn pyramid<P: Pixel>(
    finest: Level<P>,
    count: usize,
    margin: usize,
    (xr, yr): (usize, usize),
) -> Vec<Level<P>> {
    let (w, h) = (finest.luma.w, finest.luma.h);
    let mut levels = vec![finest];
    for n in 1..count {
        let (lw, lh) = (length(w, n, xr, margin), length(h, n, yr, margin));
        // MVTools réduit la première image avant d'en prolonger les bords, dans un cadre mis à zéro.
        // Quand sa moitié, arrondie au-dessus, en déborde, la dernière colonne, ou la dernière ligne,
        // se mélange à du noir : 718 pixels en 4:2:0, par exemple, dont la chroma en a 359.
        let bare = (n == 1 && (2 * lw > w || 2 * lh > h)).then(|| levels[0].without_margins());
        let Level { luma, uv } = bare.as_ref().unwrap_or(&levels[n - 1]);
        let next = Level {
            luma: half(luma, (lw, lh), (margin, margin)),
            uv: uv.as_ref().map(|uv| half(uv, (lw / xr, lh / yr), (margin / xr, margin / yr))),
        };
        levels.push(next);
    }
    levels
}

/// La largeur, ou la hauteur, du niveau `n` d'une pyramide qui part de `length` pixels de luma
/// (PlaneWidthLuma, PlaneHeightLuma). Chaque moitié s'arrondit au-dessus, comptée en pixels d'une
/// chroma `ratio` fois plus petite ; au-dessous si la marge n'a pas de quoi fournir ce qui manque.
fn length(length: usize, n: usize, ratio: usize, margin: usize) -> usize {
    let spare = usize::from(margin >= ratio);
    (0..n).fold(length, |length, _| (length / ratio + spare) / 2 * ratio)
}

impl<P: Pixel> Level<P> {
    /// Le même niveau, les marges de ses plans à zéro.
    fn without_margins(&self) -> Self {
        Level { luma: self.luma.without_margins(), uv: self.uv.as_ref().map(PelPlane::without_margins) }
    }
}

impl<P: Pixel, const C: usize> PelPlane<P, C> {
    fn without_margins(&self) -> Self {
        let mut bare = P::pool().room(self.pitch * self.rows);
        grow(&mut bare, self.pitch * self.rows);
        for y in self.vpad..self.vpad + self.h {
            let used = y * self.pitch + C * self.hpad..y * self.pitch + C * (self.hpad + self.w);
            bare[used.clone()].copy_from_slice(&self.sub[0][used]);
        }
        PelPlane { sub: vec![bare.into()], pel: 1, ..*self }
    }
}

crate::simd::multiversion! {
    /// Le plan réduit de moitié, à la taille `size`, et ses marges. S'il manque à `src` une ligne ou une
    /// colonne pour faire le compte, sa marge la fournit.
    pub(super) fn half<P: Pixel, const C: usize>(
        src: &PelPlane<P, C>,
        size: (usize, usize),
        margins: (usize, usize),
    ) -> PelPlane<P, C> {
        let (w, h) = size;
        let row = |y: usize| &src.sub[0][(src.vpad + y) * src.pitch + C * src.hpad..][..2 * C * w];
        // Les lignes d'abord, dans une ligne de travail, dont on réduit ensuite les colonnes. Au bord, il
        // ne reste que les deux du milieu.
        let mut wide = vec![P::default(); 2 * C * w];
        PelPlane::build((w, h), margins, |y, out| {
            if y == 0 || y == h - 1 {
                average_rows(&mut wide, row(2 * y), row(2 * y + 1));
            } else {
                weigh_rows(&mut wide, [row(2 * y - 1), row(2 * y), row(2 * y + 1), row(2 * y + 2)]);
            }
            halve_columns::<_, C>(out, &wide);
        })
    }
}

#[inline(always)]
fn weigh_rows<P: Pixel>(out: &mut [P], [a, b, c, d]: [&[P]; 4]) {
    for ((o, (&a, &b)), (&c, &d)) in out.iter_mut().zip(a.iter().zip(b)).zip(c.iter().zip(d)) {
        *o = weighted(a, b, c, d);
    }
}

/// Une ligne réduite de moitié, de C valeurs par pixel. Aux deux bouts, il ne reste de même que les
/// deux pixels du milieu.
#[inline(always)]
fn halve_columns<P: Pixel, const C: usize>(out: &mut [P], wide: &[P]) {
    let last = out.len() - C;
    for c in 0..C {
        out[c] = average(wide[c], wide[C + c]);
    }
    // Un pixel lit la paire dont il est la moyenne, la seconde moitié de celle d'avant, et la
    // première de celle d'après.
    let pairs = |first: usize| wide[2 * C * first..].chunks_exact(2 * C);
    if last > C {
        let around = pairs(0).zip(pairs(1).zip(pairs(2)));
        for (o, (before, (pair, after))) in out[C..last].chunks_exact_mut(C).zip(around) {
            for c in 0..C {
                o[c] = weighted(before[C + c], pair[c], pair[C + c], after[c]);
            }
        }
    }
    for c in 0..C {
        out[last + c] = average(wide[2 * last + c], wide[2 * last + C + c]);
    }
}

/// (a + 3b + 3c + d) / 8, arrondi.
#[inline(always)]
fn weighted<P: Pixel>(a: P, b: P, c: P, d: P) -> P {
    let (three, half) = (P::Wide::new(3), P::Wide::new(4));
    P::narrow((a.wide() + (b.wide() + c.wide()) * three + d.wide() + half) >> 3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvtools::planes::tests::{
        assert_same_plane, framed, interleaved, padded_naive, random_pixels, random_plane,
    };
    use crate::mvtools::{SubPixel, Super};
    use crate::pixel::Depth;
    use crate::plane::Plane;
    use crate::test_util::Lcg;

    /// Une cassette de 720 x 576 pixels, en 4:2:2 : sa largeur reste paire à chaque niveau.
    #[test]
    fn sizes_of_a_tape() {
        assert_eq!([0, 1, 2, 3, 4, 5].map(|n| length(720, n, 2, 16)), [720, 360, 180, 90, 46, 24]);
        assert_eq!([0, 1, 2, 3, 4, 5].map(|n| length(576, n, 1, 16)), [576, 288, 144, 72, 36, 18]);
    }

    /// La moitié d'un plan, un pixel après l'autre.
    fn half_naive<P: Pixel>(src: &PelPlane<P>, (w, h): (usize, usize)) -> Vec<P> {
        // Le pixel i des n que l'on tire d'une ligne ou d'une colonne, dont `at` donne les pixels.
        let shrink = |i: usize, n: usize, at: &dyn Fn(usize) -> i32| {
            if i == 0 || i == n - 1 {
                (at(2 * i) + at(2 * i + 1) + 1) / 2
            } else {
                (at(2 * i - 1) + 3 * at(2 * i) + 3 * at(2 * i + 1) + at(2 * i + 2) + 4) / 8
            }
        };
        let pixel = |x: usize, y: usize| src.sub[0][(src.vpad + y) * src.pitch + src.hpad + x].int();
        let shorter = |x: usize, y: usize| shrink(y, h, &|y| pixel(x, y));
        let both = |x: usize, y: usize| P::new(shrink(x, w, &|x| shorter(x, y)));
        (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| both(x, y)).collect()
    }

    /// Même d'une ligne ou d'une colonne, et quand un pixel de la marge doit faire le compte. U et V
    /// entrelacés donnent l'entrelacement de ce que donnent U et V.
    #[test]
    fn half_matches_naive() {
        half_matches_naive_on::<u8>(8);
        half_matches_naive_on::<u16>(16);
    }

    fn half_matches_naive_on<P: Pixel>(bits: u32) {
        let (mut rng, depth) = (Lcg(9), Depth::new(bits).unwrap());
        for (w, h) in [(13usize, 9usize), (16, 16), (688, 23), (3, 3), (2, 2), (5, 1), (1, 4), (4, 2)] {
            let (size, margins, what) = ((w.div_ceil(2), h.div_ceil(2)), (3, 2), format!("{w}x{h}, {bits} bits"));
            let [u, v] = [(); 2].map(|()| random_plane::<P>((w, h), (4, 4), depth, &mut rng));
            let [half_u, half_v] = [&u, &v].map(|plane| half(plane, size, margins));
            assert_same_plane(&half_u, &padded_naive(&half_naive(&u, size), size, margins), &what);
            assert_same_plane(&half(&interleaved(&u, &v), size, margins), &interleaved(&half_u, &half_v), &what);
        }
    }

    /// Le premier niveau se réduit dans un cadre noir : là où sa moitié, arrondie au-dessus, déborde de
    /// l'image, elle s'y mélange, en luma comme en chroma. Les suivants se réduisent avec leurs marges.
    #[test]
    fn first_level_is_reduced_before_padding() {
        let mut rng = Lcg(19);
        let cases = [(146, 164, 2, 2), (146, 164, 2, 1), (145, 99, 1, 1), (144, 98, 2, 2), (96, 64, 2, 2)];
        for (w, h, xr, yr) in cases {
            let chroma = |(w, h): (usize, usize)| (w / xr, h / yr);
            let halved = |(w, h): (usize, usize)| ((w / xr).div_ceil(2) * xr, (h / yr).div_ceil(2) * yr);
            let sizes = [(w, h), halved((w, h)), halved(halved((w, h)))];

            // Chaque plan tout seul, au deuxième niveau et au troisième.
            let mut alone = |[full, first, second]: [(usize, usize); 3], margins| {
                let pixels: Vec<u8> = random_pixels(full.0 * full.1, Depth::EIGHT, &mut rng);
                let one = half(&framed(&pixels, full, margins), first, margins);
                let two = half(&one, second, margins);
                (Plane::from_vec(full.0, full.1, pixels), [one, two])
            };
            let (y, luma) = alone(sizes, (16, 16));
            let (u, half_u) = alone(sizes.map(chroma), chroma((16, 16)));
            let (v, half_v) = alone(sizes.map(chroma), chroma((16, 16)));

            let sup = Super::new(&[y, u, v], SubPixel::wiener(1), 3, 16, (xr, yr), Depth::EIGHT);
            for n in 0..2 {
                let level = &sup.levels[n + 1];
                let what = format!("{w}x{h}, chroma réduite de {xr}x{yr}, niveau {}", n + 1);
                assert_same_plane(&level.luma, &luma[n], &what);
                assert_same_plane(level.uv.as_ref().unwrap(), &interleaved(&half_u[n], &half_v[n]), &what);
            }
        }
    }
}
