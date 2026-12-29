//! Se méfier des directions que leurs voisines démentent (« vcheck »).
//!
//! Un contour oblique traverse plusieurs lignes : au-dessus et au-dessous, on doit retrouver une
//! direction qui penche du même côté. Sinon, ce n'était sans doute qu'une ressemblance de hasard, et le
//! pixel revient à une valeur sûre, celle d'une courbe verticale ou d'une autre interpolation.
//!
//! Quand ses voisines la confirment, une contre-épreuve reste à faire. Les lignes relevées, on les
//! connaît : en suivant la même direction d'une ligne devinée à l'autre, on doit les retrouver. Plus on
//! s'en écarte, plus le pixel glisse vers la valeur sûre.

use super::{Eedi3, curve};
use crate::fma::Fma;
use crate::pixel::{Depth, Pixel};
use crate::plane::{Plane, folded};

/// Un pixel que rien ne confirme se rabat tout entier sur la valeur sûre. On compte ce qu'il en faut
/// rabattre en soixante-quatrièmes sur 8 bits, et en parts plus fines au-delà : autant qu'en font 64
/// niveaux.
const WHOLE: i32 = 64;

impl Eedi3 {
    /// Corrige les lignes devinées, de haut en bas : chacune lit la précédente déjà corrigée. La première
    /// et la dernière, à qui manque une voisine, restent telles quelles.
    ///
    /// `directions` a une ligne par ligne devinée ; `guide` est l'autre interpolation, s'il y en a une.
    #[inline(always)]
    pub(super) fn check<F: Fma, P: Pixel>(
        &self,
        image: &mut Plane<P>,
        directions: &[i8],
        parity: usize,
        guide: Option<&Plane<P>>,
    ) {
        let (w, h, depth) = (image.w, image.h, P::depth(self.depth));
        let mut checked = vec![P::default(); w];
        for k in 1..(h / 2).saturating_sub(1) {
            let y = 2 * k + 1 - parity;
            // La ligne y au milieu, et les trois qui l'entourent de chaque côté.
            let rows: [&[P]; 7] = std::array::from_fn(|i| image.row(folded((y + i) as isize - 3, h)));
            let [above, here, below] = [k - 1, k, k + 1].map(|k| &directions[k * w..][..w]);
            let guide = guide.map(|guide| guide.row(y));
            for (x, checked) in checked.iter_mut().enumerate() {
                let sum = |i: usize, j: usize| rows[i][x].int() + rows[j][x].int();
                let safe = guide.map_or_else(|| curve(sum(2, 4), sum(0, 6), depth), |guide| guide[x]);
                *checked = if denied(above[x], here[x], below[x]) {
                    safe
                } else {
                    let doubt = doubt(&rows, x, here[x], self.vcheck, depth);
                    fall_back::<F, P>(rows[3][x], safe, doubt, depth.scale(WHOLE))
                };
            }
            image.data_mut()[y * w..][..w].copy_from_slice(&checked);
        }
    }
}

/// Le pixel deviné, ramené vers la valeur sûre de `doubt` parts sur `whole`. Sur 8 bits, tout tombe
/// juste. Au-delà, il faut les arrondis d'EEDI3m, dont le compilateur a réuni un produit et la somme.
#[inline(always)]
fn fall_back<F: Fma, P: Pixel>(guess: P, safe: P, doubt: i32, whole: i32) -> P {
    let mixed = F::fma((whole - doubt) as f32, guess.real(), doubt as f32 * safe.real());
    P::new((mixed / whole as f32) as i32)
}

/// Vrai si les deux voisines d'une direction sont verticales, ou penchent toutes deux de l'autre côté.
/// Une direction verticale n'a rien à confirmer, et revient toujours à la valeur sûre.
fn denied(above: i8, here: i8, below: i8) -> bool {
    let sides = [above, below].map(|u| u.signum() * here.signum());
    sides == [0, 0] || sides == [-1, -1]
}

/// Ce qu'il faut rabattre d'un pixel deviné dans la direction `u`, dans l'unité de `WHOLE`.
#[inline(always)]
fn doubt<P: Pixel>(rows: &[&[P]; 7], x: usize, u: i8, vcheck: i64, depth: Depth) -> i32 {
    let at = |row: usize, x: usize| rows[row][x].int();
    // Les deux bouts de la direction, sur la ligne du dessus et sur celle du dessous.
    let (p, q) = (x.wrapping_add_signed(isize::from(u)), x.wrapping_add_signed(-isize::from(u)));
    // De combien on manque les lignes relevées, en allant d'une ligne devinée à l'autre.
    let missed = [
        ((at(1, p) + at(3, q) + 1) / 2 - at(2, x)).abs(),
        ((at(3, p) + at(5, q) + 1) / 2 - at(4, x)).abs(),
    ];
    // Un pixel doit trancher sur ceux du dessus et du dessous autant que le font les deux bouts.
    let relief = |row: usize, x: usize| {
        (at(row, x) - at(row - 1, x)).abs() + (at(row, x) - at(row + 1, x)).abs()
    };
    let changed = [relief(2, p), relief(4, q)].map(|end| (end - relief(3, x)).abs());
    let severity = |[a, b]: [i32; 2]| match vcheck {
        1 => a.min(b),
        2 => (a + b + 1) / 2,
        _ => a.max(b),
    };
    // Les seuils d'EEDI3m, que QTGMC ne change pas : 32 niveaux, 64 niveaux et 4 pixels suffisent chacun
    // à tout rabattre.
    let short = depth.scale(WHOLE / 4 * (4 - i32::from(u.abs())));
    (2 * severity(missed)).max(severity(changed)).max(short).min(depth.scale(WHOLE))
}

#[cfg(test)]
mod tests {
    use super::super::Params;
    use super::*;
    use crate::fma::{BaseFma, SoftFma};
    use crate::test_util::Lcg;

    /// Un pixel, comme EEDI3m le calcule : `d` sont les sept lignes, `dir` les trois directions.
    fn reference<P: Pixel>(d: &[&[P]; 7], x: usize, dir: [i8; 3], vcheck: i64, safe: P, depth: Depth) -> P {
        let [above, dir, below] = dir.map(i32::from);
        if dir == 0 || (dir * above).max(dir * below) < 0 || (above == below && above == 0) {
            return safe;
        }
        let g = |row: usize, x: i32| d[row][x as usize].int();
        let x = x as i32;
        let it = (g(1, x + dir) + g(3, x - dir) + 1) / 2;
        let ib = (g(3, x + dir) + g(5, x - dir) + 1) / 2;
        let vt = (g(1, x + dir) - g(2, x + dir)).abs() + (g(3, x + dir) - g(2, x + dir)).abs();
        let vb = (g(5, x - dir) - g(4, x - dir)).abs() + (g(3, x - dir) - g(4, x - dir)).abs();
        let vc = (g(3, x) - g(2, x)).abs() + (g(3, x) - g(4, x)).abs();
        let (d0, d1, d2, d3) = ((it - g(2, x)).abs(), (ib - g(4, x)).abs(), (vt - vc).abs(), (vb - vc).abs());
        let (m0, m1) = match vcheck {
            1 => (d0.min(d1), d2.min(d3)),
            2 => ((d0 + d1 + 1) / 2, (d2 + d3 + 1) / 2),
            _ => (d0.max(d1), d2.max(d3)),
        };
        let (a0, a1) = (m0 as f32 / depth.scale(32) as f32, m1 as f32 / depth.scale(64) as f32);
        let a2 = ((4.0 - dir.abs() as f32) * (1.0 / 4.0)).max(0.0);
        let a = a0.max(a1).max(a2).min(1.0);
        P::new(SoftFma::fma(1.0 - a, g(3, x) as f32, a * safe.real()) as i32)
    }

    /// Les parts entières rendent les pixels des nombres à virgule d'EEDI3m, qu'il faille corriger peu ou
    /// beaucoup, et quelles que soient les directions.
    #[test]
    fn parts_match_eedi3m() {
        parts_match_eedi3m_on::<u8>(8);
        parts_match_eedi3m_on::<u16>(10);
        parts_match_eedi3m_on::<u16>(16);
    }

    fn parts_match_eedi3m_on<P: Pixel>(bits: u32) {
        let (w, h, depth) = (40, 16, Depth::new(bits).unwrap());
        let mut draws = Lcg(6);
        let mut slid = 0;
        for relief in [4, 30, 256] {
            for vcheck in 1..=3 {
                let e = Eedi3::new(&Params { vcheck, ..Params::default() }, depth).unwrap();
                for parity in 0..2 {
                    let mut pixel = || P::new(draws.below(depth.scale(relief) as u64) as i32);
                    let mut plane = || Plane::from_rows(w, h, |_, row| row.fill_with(&mut pixel));
                    let (image, guide) = (plane(), plane());
                    let directions: Vec<i8> = (0..h / 2 * w)
                        .map(|i| {
                            let longest = (i % w).min(w - 1 - i % w).min(6) as i64;
                            (draws.below(2 * longest as u64 + 1) as i64 - longest) as i8
                        })
                        .collect();
                    for guide in [None, Some(&guide)] {
                        let mut got = image.clone();
                        e.check::<BaseFma, _>(&mut got, &directions, parity, guide);
                        let mut want = image.clone();
                        for k in 1..h / 2 - 1 {
                            let y = 2 * k + 1 - parity;
                            let rows = std::array::from_fn(|i| want.row(folded((y + i) as isize - 3, h)));
                            let line: Vec<P> = (0..w)
                                .map(|x| {
                                    let sum = |i: usize, j: usize| rows[i][x].int() + rows[j][x].int();
                                    let curve = || curve(sum(2, 4), sum(0, 6), depth);
                                    let safe = guide.map_or_else(curve, |guide| guide.row(y)[x]);
                                    let around = [k - 1, k, k + 1].map(|k| directions[k * w + x]);
                                    reference(&rows, x, around, vcheck, safe, depth)
                                })
                                .collect();
                            slid += line.iter().zip(rows[3]).filter(|(a, b)| a != b).count();
                            want.data_mut()[y * w..][..w].copy_from_slice(&line);
                        }
                        assert!(got == want, "{bits} bits, relief {relief}, vcheck {vcheck}, parité {parity}");
                    }
                }
            }
        }
        assert!(slid > 1000, "la vérification doit avoir à corriger : {slid} pixels");
    }
}
