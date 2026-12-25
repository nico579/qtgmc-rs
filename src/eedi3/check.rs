//! Se méfier des directions que leurs voisines démentent (« vcheck »).
//!
//! Un contour oblique traverse plusieurs lignes : au-dessus et au-dessous, on doit retrouver une
//! direction qui penche du même côté. Sinon, ce n'était sans doute qu'une ressemblance de hasard, et le
//! pixel revient à une valeur sûre, celle d'une courbe verticale ou d'une autre interpolation.
//!
//! Quand ses voisines la confirment, une contre-épreuve reste à faire. Les lignes relevées, on les
//! connaît : en suivant la même direction d'une ligne devinée à l'autre, on doit les retrouver. Plus on
//! s'en écarte, plus le pixel glisse vers la valeur sûre.

use super::curve;
use crate::plane::{Plane, folded};

/// Corrige les lignes devinées, de haut en bas : chacune lit la précédente déjà corrigée. La première et
/// la dernière, à qui manque une voisine, restent telles quelles.
///
/// `directions` a une ligne par ligne devinée ; `guide` est l'autre interpolation, s'il y en a une.
pub fn check(image: &mut Plane, directions: &[i8], parity: usize, vcheck: i64, guide: Option<&Plane>) {
    let (w, h) = (image.w, image.h);
    let mut checked = vec![0u8; w];
    for k in 1..(h / 2).saturating_sub(1) {
        let y = 2 * k + 1 - parity;
        // La ligne y au milieu, et les trois qui l'entourent de chaque côté.
        let rows: [&[u8]; 7] = std::array::from_fn(|i| image.row(folded((y + i) as isize - 3, h)));
        let [above, here, below] = [k - 1, k, k + 1].map(|k| &directions[k * w..][..w]);
        let guide = guide.map(|guide| guide.row(y));
        for (x, checked) in checked.iter_mut().enumerate() {
            let sum = |i: usize, j: usize| i32::from(rows[i][x]) + i32::from(rows[j][x]);
            let safe = guide.map_or_else(|| curve(sum(2, 4), sum(0, 6)), |guide| guide[x]);
            *checked = if denied(above[x], here[x], below[x]) {
                safe
            } else {
                let doubt = doubt(&rows, x, here[x], vcheck);
                let (guess, safe) = (i32::from(rows[3][x]), i32::from(safe));
                (((64 - doubt) * guess + doubt * safe) / 64) as u8
            };
        }
        image.data_mut()[y * w..][..w].copy_from_slice(&checked);
    }
}

/// Vrai si les deux voisines d'une direction sont verticales, ou penchent toutes deux de l'autre côté.
/// Une direction verticale n'a rien à confirmer, et revient toujours à la valeur sûre.
fn denied(above: i8, here: i8, below: i8) -> bool {
    let sides = [above, below].map(|u| u.signum() * here.signum());
    sides == [0, 0] || sides == [-1, -1]
}

/// Ce qu'il faut rabattre d'un pixel deviné dans la direction `u`, en soixante-quatrièmes.
#[inline]
fn doubt(rows: &[&[u8]; 7], x: usize, u: i8, vcheck: i64) -> i32 {
    let at = |row: usize, x: usize| i32::from(rows[row][x]);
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
    let short = 16 * (4 - i32::from(u.abs()));
    (2 * severity(missed)).max(severity(changed)).max(short).min(64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// Un pixel, comme EEDI3m le calcule : `d` sont les sept lignes, `dir` les trois directions.
    fn reference(d: &[&[u8]; 7], x: usize, dir: [i8; 3], vcheck: i64, safe: i32) -> u8 {
        let [above, dir, below] = dir.map(i32::from);
        if dir == 0 || (dir * above).max(dir * below) < 0 || (above == below && above == 0) {
            return safe as u8;
        }
        let g = |row: usize, x: i32| i32::from(d[row][x as usize]);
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
        let (a0, a1) = (m0 as f32 * (1.0 / 32.0), m1 as f32 * (1.0 / 64.0));
        let a2 = ((4.0 - dir.abs() as f32) * (1.0 / 4.0)).max(0.0);
        let a = a0.max(a1).max(a2).min(1.0);
        ((1.0 - a) * g(3, x) as f32 + a * safe as f32) as u8
    }

    /// Les soixante-quatrièmes rendent les octets des nombres à virgule d'EEDI3m, qu'il faille corriger
    /// peu ou beaucoup, et quelles que soient les directions.
    #[test]
    fn integers_match_eedi3m() {
        let (w, h) = (40, 16);
        let mut draws = Lcg(6);
        let mut slid = 0;
        for relief in [4, 30, 256] {
            for vcheck in 1..=3 {
                for parity in 0..2 {
                    let mut plane = || Plane::from_rows(w, h, |_, row| row.fill_with(|| draws.below(relief) as u8));
                    let (image, guide) = (plane(), plane());
                    let directions: Vec<i8> = (0..h / 2 * w)
                        .map(|i| {
                            let longest = (i % w).min(w - 1 - i % w).min(6) as i64;
                            (draws.below(2 * longest as u64 + 1) as i64 - longest) as i8
                        })
                        .collect();
                    for guide in [None, Some(&guide)] {
                        let mut got = image.clone();
                        check(&mut got, &directions, parity, vcheck, guide);
                        let mut want = image.clone();
                        for k in 1..h / 2 - 1 {
                            let y = 2 * k + 1 - parity;
                            let rows = std::array::from_fn(|i| want.row(folded((y + i) as isize - 3, h)));
                            let line: Vec<u8> = (0..w)
                                .map(|x| {
                                    let sum = |i: usize, j: usize| i32::from(rows[i][x]) + i32::from(rows[j][x]);
                                    let safe = guide.map_or(curve(sum(2, 4), sum(0, 6)), |guide| guide.get(x, y));
                                    let around = [k - 1, k, k + 1].map(|k| directions[k * w + x]);
                                    reference(&rows, x, around, vcheck, i32::from(safe))
                                })
                                .collect();
                            slid += line.iter().zip(rows[3]).filter(|(a, b)| a != b).count();
                            want.data_mut()[y * w..][..w].copy_from_slice(&line);
                        }
                        assert!(got == want, "relief {relief}, vcheck {vcheck}, parité {parity}");
                    }
                }
            }
        }
        assert!(slid > 1000, "la vérification doit avoir à corriger : {slid} pixels");
    }
}
