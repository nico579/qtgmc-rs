//! Un flou en cloche : havsfunc.Resize(kernel='gauss', a1=p, dmode=1), soit fmtc.resample puis
//! fmtc.bitdepth.
//!
//! Chaque pixel devient une moyenne de ceux qui l'entourent, jusqu'à quatre de chaque côté, et le
//! poids d'un voisin décroît avec la distance suivant une cloche de Gauss. On la prend en deux
//! passes, une dans la largeur, l'autre dans la hauteur : dix-huit multiplications par pixel au
//! lieu de quatre-vingt-une.
//!
//! QTGMC, à vrai dire, demande une image de même taille prise dans une fenêtre plus grande d'un
//! millionième de pixel. Sans ce cheveu, fmtconv verrait qu'il n'y a rien à changer, et recopierait
//! l'image. Il termine par la passe qui réduit le plus, et le cheveu pèse davantage sur le plus
//! petit des deux côtés : une image plus large que haute passe par la largeur, puis par la hauteur ;
//! les autres (480x576, 352x576...), dans l'ordre inverse.

mod cascade;
mod fir;

use crate::clip::Format;
use crate::plane::Plane;
use fir::{Fir, ONE, SHIFT};
use std::ops::Range;

/// Les coefficients des deux passes, calculés une fois pour toutes les images d'une vidéo.
pub struct GaussBlur {
    /// Ceux de chaque colonne à rendre.
    across: Vec<Fir>,
    /// Les colonnes voisines qui partagent les mêmes : tout l'intérieur de l'image, et quelques-unes
    /// près des bords.
    runs: Vec<Range<usize>>,
    /// Ceux de chaque ligne à rendre.
    down: Vec<Fir>,
    /// L'image est plus large que haute.
    wide: bool,
}

impl GaussBlur {
    /// Le flou du plan `plane` d'une vidéo. Plus `p` est grand, plus la cloche est étroite ; QTGMC
    /// prend 2 et 5.
    pub fn new(fmt: &Format, plane: usize, p: f64) -> GaussBlur {
        let (w, h) = fmt.plane_dims(plane);
        // La fenêtre et son cheveu se comptent en pixels de luma.
        let window = |luma: usize, n: usize| (luma as f64 + 1e-6) / (luma / n) as f64;
        // Une chroma moins large que la luma a ses pixels à gauche de ceux qu'elle couvre (MPEG-2).
        let left = if plane > 0 && fmt.ssx > 0 { 0.5 / f64::from(1u32 << fmt.ssx) } else { 0.5 };
        let across = fir::pass(w, window(fmt.w, w), left, p);
        let down = fir::pass(h, window(fmt.h, h), 0.5, p);
        GaussBlur { runs: fir::runs(&across), across, down, wide: fmt.w > fmt.h }
    }

    pub fn apply(&self, src: &Plane) -> Plane {
        assert_eq!((src.w, src.h), (self.across.len(), self.down.len()));
        if self.wide {
            cascade::apply(src, &self.across, &self.runs, &self.down)
        } else {
            height_first(src, &self.across, &self.runs, &self.down)
        }
    }
}

/// Le flou d'une image plus haute que large : la hauteur, puis la largeur.
fn height_first(src: &Plane, across: &[Fir], runs: &[Range<usize>], down: &[Fir]) -> Plane {
    let (mut sums, mut line) = (vec![0i32; src.w], vec![0i16; src.w]);
    Plane::from_rows(src.w, src.h, |y, out| {
        let f = &down[y];
        // Cette passe lit des octets, et fmtconv ne centre que leur somme, en la supposant de poids
        // ONE. L'autre centre chaque échantillon ; quand les coefficients ne font que 4095, elles
        // diffèrent.
        sums.fill(-32768 * ONE);
        for (row, &c) in (f.start..).zip(&f.coefs) {
            for (s, &v) in sums.iter_mut().zip(src.row(row)) {
                *s += (i32::from(v) << 8) * c;
            }
        }
        for (v, &s) in line.iter_mut().zip(&sums) {
            *v = store(s);
        }
        for run in runs {
            let (f, sums) = (&across[run.start], &mut sums[run.clone()]);
            sums.fill(0);
            for (x, &c) in (f.start..).zip(&f.coefs) {
                for (s, &v) in sums.iter_mut().zip(&line[x..]) {
                    *s += i32::from(v) * c;
                }
            }
            for (o, &s) in out[run.clone()].iter_mut().zip(&*sums) {
                *o = to8(store(s));
            }
        }
    })
}

/// Une somme de produits, rendue sur 16 bits : arrondie, divisée par ONE, bornée. Entre les deux
/// passes, les échantillons sont centrés sur zéro : 32 768 de moins que dans fmtconv.
#[inline]
fn store(sum: i32) -> i16 {
    ((sum + ONE / 2) >> SHIFT).clamp(-32768, 32767) as i16
}

/// fmtc.bitdepth(bits=8, dmode=1) : l'octet le plus proche.
#[inline]
fn to8(v: i16) -> u8 {
    (((i32::from(v) + 128) >> 8) + 128).min(255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// Le flou un pixel après l'autre, chacun refaisant toutes ses sommes.
    pub(super) fn definition(src: &Plane, across: &[Fir], down: &[Fir], wide: bool) -> Plane {
        fn sum(f: &Fir, v: impl Fn(usize) -> i32) -> i32 {
            (f.start..).zip(&f.coefs).map(|(k, &c)| v(k) * c).sum()
        }
        let on_16_bits = |x, y| i32::from(src.get(x, y)) << 8;
        let width = |y| -> Vec<i16> {
            across.iter().map(|f| store(sum(f, |x| on_16_bits(x, y) - 32768))).collect()
        };
        let height = |f: &Fir| -> Vec<i16> {
            (0..src.w).map(|x| store(sum(f, |y| on_16_bits(x, y)) - 32768 * ONE)).collect()
        };
        if wide {
            let first: Vec<Vec<i16>> = (0..src.h).map(width).collect();
            Plane::from_rows(across.len(), down.len(), |y, out| {
                for (x, o) in out.iter_mut().enumerate() {
                    *o = to8(store(sum(&down[y], |k| i32::from(first[k][x]))));
                }
            })
        } else {
            let first: Vec<Vec<i16>> = down.iter().map(height).collect();
            Plane::from_rows(across.len(), down.len(), |y, out| {
                for (o, f) in out.iter_mut().zip(across) {
                    *o = to8(store(sum(f, |k| i32::from(first[y][k]))));
                }
            })
        }
    }

    /// Du bruit parsemé de noir et de blanc, ou de grands aplats noirs et blancs, où les sommes
    /// sont les plus grandes.
    pub(super) fn image(w: usize, h: usize, flat: bool, draws: &mut Lcg) -> Plane {
        Plane::from_rows(w, h, |y, row| {
            for (x, v) in row.iter_mut().enumerate() {
                *v = match draws.below(18) {
                    _ if flat => if (x / 12 + y / 10).is_multiple_of(2) { 255 } else { 0 },
                    0 => 255,
                    1 => 0,
                    _ => draws.byte(),
                };
            }
        })
    }

    /// Dans les deux ordres, en luma comme en chroma, à des largeurs qui finissent au milieu d'un
    /// registre, ou trop petites pour en remplir un.
    #[test]
    fn blur_matches_its_definition() {
        let mut draws = Lcg(11);
        let wide = [(2, 1), (6, 3), (9, 8), (18, 13), (24, 23), (32, 7), (40, 33), (344, 20), (688, 24)];
        let tall = [(1, 1), (9, 9), (8, 16), (18, 34), (48, 57), (88, 177)];
        for (w, h) in wide.into_iter().chain(tall) {
            let fmt = Format { w, h, ssx: 1, ssy: 0, planes: 3 };
            let planes = if w % 2 == 0 { 2 } else { 1 };
            for plane in 0..planes {
                let (pw, ph) = fmt.plane_dims(plane);
                for flat in [false, true] {
                    let src = image(pw, ph, flat, &mut draws);
                    for p in [2.0, 5.0] {
                        let blur = GaussBlur::new(&fmt, plane, p);
                        assert_eq!(blur.wide, w > h);
                        let want = definition(&src, &blur.across, &blur.down, blur.wide);
                        assert!(blur.apply(&src) == want, "{w}x{h}, plan {plane}, p {p}, aplats {flat}");
                    }
                }
            }
        }
    }
}
