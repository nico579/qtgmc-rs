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
//!
//! Dans les deux cas, la passe dans la hauteur ne lit que huit ou neuf lignes à la fois. On ne calcule
//! donc jamais une image entière d'avance : un anneau garde ces lignes dans le cache L1, d'où elles
//! sortiraient avant qu'on ait fini de les relire.
//!
//! Entre les deux, un échantillon compte 16 bits, quelle que soit la vidéo, centrés sur zéro : 32 768
//! de moins que dans fmtconv.

mod fir;
mod weighted;

use crate::clip::Format;
use crate::pixel::{Depth, Pixel};
use crate::plane::Plane;
use crate::simd::multiversion;
use fir::{Fir, ONE, TAPS};
use std::ops::Range;
use weighted::weighted;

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
    depth: Depth,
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
        GaussBlur::with(across, down, fmt.w > fmt.h, fmt.depth)
    }

    fn with(across: Vec<Fir>, down: Vec<Fir>, wide: bool, depth: Depth) -> GaussBlur {
        // Les lignes d'avant le début d'un filtre ne servent plus aux suivants.
        assert!(down.is_sorted_by_key(|f| f.start));
        GaussBlur { runs: fir::runs(&across), across, down, wide, depth }
    }

    pub fn apply<P: Pixel>(&self, src: &Plane<P>) -> Plane<P> {
        let (w, short) = (self.across.len(), self.falls_short(P::depth(self.depth)));
        // Les lignes que lit la passe dans la hauteur : celles de la source, si elle vient d'abord, ou
        // ce qu'en a fait la passe dans la largeur.
        let stored = if self.wide { w } else { src.w };
        let mut ring = vec![0i16; TAPS * stored];
        let (mut line, mut sums) = (vec![0i16; src.w], vec![0i16; stored]);
        let mut next = 0;
        Plane::from_rows(w, self.down.len(), |y, out| {
            let f = &self.down[y];
            while next < f.start + f.coefs.len() {
                let kept = &mut ring[next % TAPS * stored..][..stored];
                if self.wide {
                    centred(src.row(next), &mut line, self.depth);
                    self.pass_across(&line, short, kept);
                } else {
                    centred(src.row(next), kept, self.depth);
                }
                next += 1;
            }
            let rows = std::array::from_fn(|k| &ring[(f.start + k) % TAPS * stored..][..stored]);
            weighted(&rows, &f.coefs, f.shortfall(short && !self.wide), &mut sums);
            if self.wide {
                rounded(&sums, out, self.depth);
            } else {
                line.resize(w, 0);
                self.pass_across(&sums, false, &mut line);
                rounded(&line, out, self.depth);
            }
        })
    }

    /// La passe dans la largeur.
    fn pass_across(&self, line: &[i16], short: bool, out: &mut [i16]) {
        for run in &self.runs {
            let f = &self.across[run.start];
            let last = f.coefs.len() - 1;
            let taps = std::array::from_fn(|k| &line[f.start + k.min(last)..][..run.len()]);
            weighted(&taps, &f.coefs, f.shortfall(short), &mut out[run.clone()]);
        }
    }

    /// Vrai si la première passe tombe court (`Fir::shortfall`).
    ///
    /// Pour calculer sur 16 bits signés, fmtconv ôte 32 768 à chaque échantillon, si la source en
    /// compte 16. Sinon, il ne l'ôte qu'à leur somme, en supposant que les coefficients font ONE, et
    /// ce n'est pas toujours vrai. Une source de 8 bits échappe pourtant à la règle quand la première
    /// passe est celle de la largeur : pour faire tourner l'image, il l'a déjà portée à 16.
    fn falls_short(&self, depth: Depth) -> bool {
        match depth.bits() {
            8 => !self.wide,
            bits => bits < 16,
        }
    }
}

impl Fir {
    /// Ce qui manque à la somme quand on y suppose que les coefficients font ONE.
    fn shortfall(&self, short: bool) -> i32 {
        if short { 32768 * (self.coefs.iter().sum::<i32>() - ONE) } else { 0 }
    }
}

multiversion! {
    /// Une ligne de pixels, sur 16 bits centrés sur zéro.
    fn centred<P: Pixel>(src: &[P], out: &mut [i16], depth: Depth) {
        let up = 16 - P::depth(depth).bits();
        for (o, &v) in out.iter_mut().zip(src) {
            *o = ((v.int() << up) - 32768) as i16;
        }
    }
}

multiversion! {
    /// fmtc.bitdepth(dmode=1) : le pixel le plus proche de chaque échantillon.
    fn rounded<P: Pixel>(line: &[i16], out: &mut [P], depth: Depth) {
        let depth = P::depth(depth);
        let down = 16 - depth.bits();
        let half = ((1 << down) >> 1) as i16;
        for (o, &v) in out.iter_mut().zip(line) {
            *o = P::new(i32::from(v.saturating_add(half) >> down) + depth.neutral());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fir::SHIFT;
    use super::*;
    use crate::test_util::Lcg;

    /// Le flou un pixel après l'autre, chacun refaisant toutes ses sommes, comme fmtconv les fait :
    /// sur des pixels qui ne sont centrés que s'ils ont 16 bits.
    fn definition<P: Pixel>(src: &Plane<P>, blur: &GaussBlur) -> Plane<P> {
        let (depth, wide) = (P::depth(blur.depth), blur.wide);
        // Scaler::process_plane_int, d'une source de `bits` bits vers 16.
        let pass = |f: &Fir, bits: u32, v: &dyn Fn(usize) -> i64| -> i64 {
            let shift = SHIFT + bits - 16;
            let centre = if bits == 16 { 32768 } else { 0 };
            let sum: i64 = (f.start..).zip(&f.coefs).map(|(k, &c)| (v(k) - centre) * i64::from(c)).sum();
            let moved = if bits == 16 { 0 } else { 32768 << shift };
            ((sum - moved + (1 << (shift - 1))) >> shift).clamp(-32768, 32767) + 32768
        };
        let bits = depth.bits();
        let pixel = |x, y| i64::from(src.get(x, y).int());
        let (first, second) = if wide { (&blur.across, &blur.down) } else { (&blur.down, &blur.across) };
        // Les échantillons de la première passe, celui de la sortie i sur la ligne ou la colonne j.
        let others = if wide { src.h } else { src.w };
        let (from, up) = if wide && bits == 8 { (16, 8) } else { (bits, 0) };
        let middle: Vec<Vec<i64>> = first
            .iter()
            .map(|f| {
                (0..others).map(|j| pass(f, from, &|k| if wide { pixel(k, j) } else { pixel(j, k) } << up)).collect()
            })
            .collect();
        Plane::from_rows(blur.across.len(), blur.down.len(), |y, out| {
            for (x, o) in out.iter_mut().enumerate() {
                let (i, f) = if wide { (x, &second[y]) } else { (y, &second[x]) };
                let sample = pass(f, 16, &|k| middle[i][k]);
                let down = 16 - bits;
                *o = P::new((((sample + ((1 << down) >> 1)) >> down) as i32).min(depth.peak()));
            }
        })
    }

    /// Du bruit parsemé de noir et de blanc, ou de grands aplats noirs et blancs, où les sommes
    /// sont les plus grandes.
    fn image<P: Pixel>(w: usize, h: usize, flat: bool, depth: Depth, draws: &mut Lcg) -> Plane<P> {
        let white = depth.peak();
        Plane::from_rows(w, h, |y, row| {
            for (x, v) in row.iter_mut().enumerate() {
                *v = P::new(match draws.below(18) {
                    _ if flat => if (x / 12 + y / 10).is_multiple_of(2) { white } else { 0 },
                    0 => white,
                    1 => 0,
                    _ => draws.below(white as u64 + 1) as i32,
                });
            }
        })
    }

    /// Dans les deux ordres, en luma comme en chroma, à des largeurs qui finissent au milieu d'un
    /// registre, ou trop petites pour en remplir un, et à toutes les profondeurs de fmtconv.
    #[test]
    fn blur_matches_its_definition() {
        blur_matches_its_definition_on::<u8>(8);
        for bits in [9, 10, 12, 14, 16] {
            blur_matches_its_definition_on::<u16>(bits);
        }
    }

    fn blur_matches_its_definition_on<P: Pixel>(bits: u32) {
        let depth = Depth::new(bits).unwrap();
        let mut draws = Lcg(11);
        let wide = [(2, 1), (6, 3), (9, 8), (18, 13), (24, 23), (32, 7), (40, 33), (344, 20), (688, 24)];
        let tall = [(1, 1), (9, 9), (8, 16), (18, 34), (48, 57), (88, 177)];
        for (w, h) in wide.into_iter().chain(tall) {
            let fmt = Format { w, h, ssx: 1, ssy: 0, planes: 3, depth };
            let planes = if w % 2 == 0 { 2 } else { 1 };
            for plane in 0..planes {
                let (pw, ph) = fmt.plane_dims(plane);
                for flat in [false, true] {
                    let src = image::<P>(pw, ph, flat, depth, &mut draws);
                    for p in [2.0, 5.0] {
                        let blur = GaussBlur::new(&fmt, plane, p);
                        assert_eq!(blur.wide, w > h);
                        let same = blur.apply(&src) == definition(&src, &blur);
                        assert!(same, "{w}x{h}, plan {plane}, p {p}, aplats {flat}, {bits} bits");
                    }
                }
            }
        }
    }

    /// Des filtres quelconques, de un à neuf coefficients, parfois négatifs : leurs sommes dépassent
    /// les bornes que celles du flou, une moyenne, n'atteignent jamais.
    #[test]
    fn any_filter_matches_the_definition() {
        let mut draws = Lcg(12);
        for taps in 1..=TAPS {
            for (w, h) in [(7, 5), (15, 4), (16, 9), (33, 12), (50, 40)] {
                for wide in [false, true] {
                    let mut coefs = || -> Vec<i32> { (0..taps).map(|_| draws.below(8000) as i32 - 3000).collect() };
                    let same = coefs();
                    let across: Vec<Fir> = (0..w).map(|start| Fir { start, coefs: same.clone() }).collect();
                    let down: Vec<Fir> = (0..h).map(|start| Fir { start, coefs: coefs() }).collect();
                    let blur = GaussBlur::with(across, down, wide, Depth::EIGHT);
                    for flat in [false, true] {
                        let src = image::<u8>(w + taps - 1, h + taps - 1, flat, Depth::EIGHT, &mut draws);
                        let same = blur.apply(&src) == definition(&src, &blur);
                        assert!(same, "{taps} coefficients, {w}x{h}, aplats {flat}, largeur d'abord {wide}");
                    }
                }
            }
        }
    }
}
