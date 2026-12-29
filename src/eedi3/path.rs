//! Choisir la direction de chaque pixel, d'un bout à l'autre d'une ligne absente.
//!
//! La direction u relie le pixel x + u de la ligne du dessus au pixel x - u de la ligne du dessous. Elle
//! coûte d'autant plus cher :
//! - que les voisinages de ces deux pixels se ressemblent moins (alpha) ;
//! - qu'elle penche davantage (beta) ;
//! - que le pixel qu'elle donnerait s'écarte de ceux qui sont juste au-dessus et juste au-dessous (ce
//!   qui reste de 1).
//!
//! Si chaque pixel prenait la moins chère sans regarder ses voisins, les liens se croiseraient en tout
//! sens. On cherche donc un chemin : d'un pixel au suivant, la direction change d'un cran au plus, et
//! ce changement coûte gamma. Il y a bien trop de chemins pour les essayer tous, mais le meilleur jusqu'à
//! un point prolonge forcément l'un des meilleurs jusqu'au point d'avant. On avance donc de gauche à
//! droite, en ne gardant pour chaque direction que le meilleur chemin qui y mène, et le dernier pas
//! qu'il a fait ; il ne reste plus qu'à relire ces pas de droite à gauche. C'est la programmation
//! dynamique, de Richard Bellman (années 1950).

use super::Eedi3;
#[cfg(target_arch = "aarch64")]
use super::neon;
use crate::fma::Fma;
#[cfg(target_arch = "aarch64")]
use crate::pixel::recast_ref;
use crate::pixel::{Pixel, Sum, Wide};
use crate::plane::mirrored;
use std::ops::Range;

/// Une ligne se prolonge de douze pixels de chaque côté, où elle se reflète.
pub const MARGIN: usize = 12;
/// Ce qu'on peut lire au-delà des quatre lignes : la plus longue direction (40), le plus grand voisinage
/// (3 pixels d'un côté) et un registre.
pub const PAD: usize = 64;
/// Les coûts se calculent par tranches de 32 points, pour rester dans le cache L1.
pub const TILE: usize = 32;

/// Les lignes relevées autour d'une ligne absente, deux au-dessus et deux au-dessous.
///
/// Elles sont bout à bout, comme dans EEDI3m, et il le faut : près du bord droit, son test se trompe de
/// signe, et il lit après la marge le début de la ligne suivante.
pub struct Lines<P = u8> {
    pub w: usize,
    pub data: Vec<P>,
}

impl<P: Pixel> Lines<P> {
    fn new(w: usize) -> Self {
        Lines { w, data: vec![P::default(); 4 * (w + 2 * MARGIN) + 2 * PAD] }
    }

    /// La place, dans `data`, du premier pixel de la ligne `k`.
    pub fn start(&self, k: usize) -> usize {
        PAD + k * (self.w + 2 * MARGIN) + MARGIN
    }

    pub fn load(&mut self, k: usize, line: &[P]) {
        let (w, start) = (self.w, self.start(k));
        self.data[start..][..w].copy_from_slice(line);
        for i in 0..MARGIN {
            self.data[start - 1 - i] = line[mirrored(-1 - i as isize, w)];
            self.data[start + w + i] = line[mirrored((w + i) as isize, w)];
        }
    }

    /// `n` pixels de la ligne `k`, à partir de la colonne `x`.
    #[inline(always)]
    fn at(&self, k: usize, x: isize, n: usize) -> &[P] {
        &self.data[(self.start(k) as isize + x) as usize..][..n]
    }
}

/// Les tampons du calcul d'une ligne, gardés pour la suivante. Une direction y a pour rang mdis + u.
pub struct Scratch<P: Pixel = u8> {
    pub lines: Lines<P>,
    /// D'une direction : ce qui sépare les pixels qu'elle relie, puis leurs voisinages.
    gaps: Vec<P::Sum>,
    sums: Vec<P::Sum>,
    /// Pour chaque direction, puis chaque point : la somme pour trois voisinages.
    totals: Vec<P::Sum>,
    /// Pour chaque point d'une tranche, puis chaque direction : son coût.
    pub costs: Vec<f32>,
    /// Le coût des meilleurs chemins jusqu'à un point, et jusqu'au suivant, entre deux infinis.
    best: Vec<f32>,
    next: Vec<f32>,
    /// Pour chaque point, puis chaque direction : le pas (-1, 0 ou 1) qui y mène.
    steps: Vec<i8>,
    #[cfg(target_arch = "aarch64")]
    neon: neon::Buffers,
}

impl<P: Pixel> Scratch<P> {
    pub fn new(e: &Eedi3, w: usize) -> Self {
        let (count, zero) = (2 * e.mdis + 1, P::Sum::default());
        Scratch {
            lines: Lines::new(w),
            gaps: vec![zero; w + 2 * e.nrad],
            sums: vec![zero; w],
            totals: vec![zero; count * w],
            costs: vec![0.0; TILE * count],
            best: vec![f32::INFINITY; count + 2],
            next: vec![f32::INFINITY; count + 2],
            steps: vec![0; w * count],
            #[cfg(target_arch = "aarch64")]
            neon: neon::Buffers::default(),
        }
    }
}

impl Eedi3 {
    /// Les directions d'une ligne absente, d'après les quatre lignes de `s.lines`.
    #[inline(always)]
    pub(super) fn path<F: Fma, P: Pixel>(&self, s: &mut Scratch<P>, out: &mut [i8]) {
        #[cfg(target_arch = "aarch64")]
        if F::HARDWARE
            && neon::handles(self)
            && let Some(lines) = recast_ref(&s.lines)
        {
            return neon::path(self, lines, &mut s.neon, out);
        }
        let (w, count) = (out.len(), 2 * self.mdis + 1);
        for r in 0..count {
            self.resemblance(s, r);
        }
        // Une direction ne doit pas sortir de l'image : au premier point comme au dernier, il n'y a que
        // la verticale.
        s.best.fill(f32::INFINITY);
        s.best[1 + self.mdis] = 0.0;
        for first in (0..w).step_by(TILE) {
            self.costs::<F, P>(s, first);
            for (x, costs) in (first..w).zip(s.costs.chunks_exact(count)) {
                advance(&s.best, costs, self.gamma, &mut s.next[1..], &mut s.steps[x * count..]);
                std::mem::swap(&mut s.best, &mut s.next);
            }
        }
        let mut u = 0;
        for x in (0..w).rev() {
            out[x] = u as i8;
            u += isize::from(s.steps[(x * count + self.mdis).wrapping_add_signed(u)]);
        }
    }

    /// Ce qui sépare les voisinages que relie la direction de rang `r`, en chaque point où elle tient
    /// dans la ligne.
    #[inline(always)]
    pub(super) fn resemblance<P: Pixel>(&self, s: &mut Scratch<P>, r: usize) {
        let (w, nrad, u) = (s.lines.w, self.nrad, r as isize - self.mdis as isize);
        let a = u.unsigned_abs();
        if 2 * a >= w {
            return;
        }
        // Un pixel contre un pixel, de chacune des quatre lignes à la suivante.
        let line = |k: usize, shift: isize| s.lines.at(k, shift - nrad as isize, w + 2 * nrad);
        compare(&mut s.gaps, [0, 1, 2].map(|k| line(k, u)), [1, 2, 3].map(|k| line(k, -u)));
        // Un voisinage contre un voisinage.
        s.sums.copy_from_slice(&s.gaps[..w]);
        for k in 1..=2 * nrad {
            s.sums.iter_mut().zip(&s.gaps[k..]).for_each(|(sum, &gap)| *sum = *sum + gap);
        }
        // Au voisinage du point x s'ajoutent ceux des deux bouts, x - a et x + a, pourvu que la même
        // direction y tienne encore ; sinon l'autre compte double, ou celui de x s'il ne reste que lui.
        // Le test d'EEDI3m oublie le bord droit quand u est positif.
        let (left, right) = (2 * a, if u > 0 { w } else { w - 2 * a });
        let [from, to] = [left.min(right), left.max(right)].map(|cut| cut.clamp(a, w - a));
        let (both, shift) = (if left < right { a as isize } else { 0 }, a as isize);
        let totals = &mut s.totals[r * w..][..w];
        add(totals, &s.sums, a..from, [shift, shift]);
        add(totals, &s.sums, from..to, [-both, both]);
        add(totals, &s.sums, to..w - a, [-shift, -shift]);
    }

    /// Les coûts d'une tranche, à partir du point `first`. Une direction qui sortirait de la ligne a un
    /// coût infini.
    #[inline(always)]
    pub(super) fn costs<F: Fma, P: Pixel>(&self, s: &mut Scratch<P>, first: usize) {
        let (w, count) = (s.lines.w, 2 * self.mdis + 1);
        s.costs.fill(f32::INFINITY);
        for r in 0..count {
            let u = r as isize - self.mdis as isize;
            let a = u.unsigned_abs();
            let (from, to) = (first.max(a), (first + TILE).min(w.saturating_sub(a)));
            if from >= to {
                continue;
            }
            let line = |k: usize, shift: isize| s.lines.at(k, from as isize + shift, to - from);
            let (above, below, one, other) = (line(1, 0), line(2, 0), line(1, u), line(2, -u));
            let (totals, length) = (&s.totals[r * w + from..][..to - from], self.beta * a as f32);
            let mut costs = [0f32; TILE];
            for i in 0..to - from {
                let middle = P::narrow((one[i].wide() + other[i].wide() + P::Wide::new(1)) >> 1);
                let apart = P::Sum::from(above[i].abs_diff(middle)) + P::Sum::from(below[i].abs_diff(middle));
                let rest = F::fma(self.rest, apart.real(), length);
                costs[i] = F::fma(self.alpha, totals[i].real(), rest);
            }
            for (x, cost) in (from..to).zip(costs) {
                s.costs[(x - first) * count + r] = cost;
            }
        }
    }
}

/// Les écarts entre trois lignes de pixels et trois autres, ajoutés.
#[inline(always)]
fn compare<P: Pixel>(gaps: &mut [P::Sum], one: [&[P]; 3], other: [&[P]; 3]) {
    let n = gaps.len();
    let ([a0, a1, a2], [b0, b1, b2]) = (one.map(|line| &line[..n]), other.map(|line| &line[..n]));
    for i in 0..n {
        let gap = |a: P, b: P| P::Sum::from(a.abs_diff(b));
        gaps[i] = gap(a0[i], b0[i]) + gap(a1[i], b1[i]) + gap(a2[i], b2[i]);
    }
}

/// Le total de chacun des `points` : sa somme, et celles de deux autres points, à ces distances.
#[inline(always)]
fn add<S: Sum>(totals: &mut [S], sums: &[S], points: Range<usize>, [i, j]: [isize; 2]) {
    let at = |shift: isize| &sums[points.start.wrapping_add_signed(shift)..][..points.len()];
    for (((total, &here), &one), &other) in totals[points.clone()].iter_mut().zip(at(0)).zip(at(i)).zip(at(j)) {
        *total = here + one + other;
    }
}

/// Un point de plus. Le meilleur chemin jusqu'à une direction vient de la même, ou de l'une de ses deux
/// voisines ; à égalité, la plus petite l'emporte.
#[inline(always)]
fn advance(best: &[f32], costs: &[f32], gamma: f32, next: &mut [f32], steps: &mut [i8]) {
    let n = costs.len();
    let (down, same, up) = (&best[..n], &best[1..][..n], &best[2..][..n]);
    let (next, steps) = (&mut next[..n], &mut steps[..n]);
    for r in 0..n {
        let (down, up) = (down[r] + gamma, up[r] + gamma);
        let (total, step) = if same[r] < down { (same[r], 0) } else { (down, -1) };
        let (total, step) = if up < total { (up, 1) } else { (total, step) };
        next[r] = total + costs[r];
        steps[r] = step;
    }
}

#[cfg(test)]
mod tests {
    use super::super::Params;
    use super::*;
    use crate::fma::{BaseFma, SoftFma};
    use crate::pixel::Depth;
    use crate::test_util::Lcg;

    /// Le calcul d'EEDI3m, tel quel : chaque somme refaite pour chaque point et chaque direction, puis
    /// chaque direction essayée contre les trois qui la précèdent.
    fn reference<P: Pixel>(e: &Eedi3, lines: &Lines<P>) -> Vec<i8> {
        let (w, mdis, nrad) = (lines.w as isize, e.mdis as isize, e.nrad as isize);
        let at = |k: usize, x: isize| lines.at(k, x, 1)[0].int();
        let sum = |x: isize, u: isize| -> i32 {
            let gap = |x: isize, k: usize| (at(k, x + u) - at(k + 1, x - u)).abs();
            (x - nrad..=x + nrad).map(|x| gap(x, 0) + gap(x, 1) + gap(x, 2)).sum()
        };
        let cost = |x: isize, u: isize| -> f32 {
            let here = sum(x, u);
            let one = (u >= 0 && x >= 2 * u) || (u <= 0 && x < w + 2 * u);
            let two = (u <= 0 && x >= -2 * u) || (u >= 0 && x < w + 2 * u);
            let s1 = if one { sum(x - u, u) } else if two { sum(x + u, u) } else { here };
            let s2 = if two { sum(x + u, u) } else if one { sum(x - u, u) } else { here };
            let middle = (at(1, x + u) + at(2, x - u) + 1) >> 1;
            let apart = (at(1, x) - middle).abs() + (at(2, x) - middle).abs();
            let rest = SoftFma::fma(e.rest, apart as f32, e.beta * u.abs() as f32);
            SoftFma::fma(e.alpha, (here + s1 + s2) as f32, rest)
        };
        // EEDI3m borne chaque total, ce qui ne sert qu'à un gamma démesuré.
        let bounded = |total: f32| total.min(f32::MAX * 0.9);
        let count = 2 * mdis + 1;
        let mut best = vec![cost(0, 0); count as usize];
        let mut came_from = vec![0isize; (w * count) as usize];
        for x in 1..w {
            let (most, before) = (x.min(w - 1 - x).min(mdis), (x - 1).min(w - x).min(mdis));
            let mut next = best.clone();
            for u in -most..=most {
                let (mut least, mut from) = (f32::MAX, 0);
                for v in (-before).max(u - 1)..=before.min(u + 1) {
                    let total = bounded(best[(mdis + v) as usize] + e.gamma * (u - v).abs() as f32);
                    if total < least {
                        (least, from) = (total, v);
                    }
                }
                next[(mdis + u) as usize] = bounded(least + cost(x, u));
                came_from[(x * count + mdis + u) as usize] = from;
            }
            best = next;
        }
        let mut path = vec![0i8; w as usize];
        for x in (1..w).rev() {
            let u = isize::from(path[x as usize]);
            path[x as usize - 1] = came_from[(x * count + mdis + u) as usize] as i8;
        }
        path
    }

    /// Les sommes glissantes, les tranches et les coûts infinis rendent le chemin du calcul direct, sur
    /// des lignes au hasard, de part et d'autre d'une tranche, jusqu'aux directions qui débordent sur la
    /// ligne suivante. Des pixels de 0 à 3 et des coûts nuls multiplient les égalités.
    #[test]
    fn paths_match_eedi3m() {
        paths_match_eedi3m_on::<u8>(8);
        paths_match_eedi3m_on::<u16>(16);
    }

    fn paths_match_eedi3m_on<P: Pixel>(bits: u32) {
        let (mut draws, depth) = (Lcg(9), Depth::new(bits).unwrap());
        // Un gamma démesuré, que la profondeur ne pousse pas jusqu'à l'infini.
        let (all, huge) = (1 << bits, 3e38 / depth.scale(1) as f32);
        let settings = [(0.2, 0.25, 20.0, all), (0.0, 0.0, 0.0, 4), (0.7, 0.3, 1.5, all), (0.2, 0.25, huge, all)];
        for w in [1, 2, 3, 5, 8, 31, 32, 33, 64, 97, 150] {
            for mdis in [1, 2, 4, 9, 20, 40] {
                for nrad in 0..=3 {
                    for (alpha, beta, gamma, range) in settings {
                        let params = Params { mdis, alpha, beta, gamma, nrad, vcheck: 0 };
                        let e = Eedi3::new(&params, depth).unwrap();
                        let mut s = Scratch::<P>::new(&e, w);
                        s.lines.data.fill_with(|| P::new(draws.below(range) as i32));
                        let want = reference(&e, &s.lines);
                        let what = format!("{w} pixels de {bits} bits, mdis {mdis}, nrad {nrad}, gamma {gamma}");
                        let mut got = vec![1i8; w];
                        e.path::<SoftFma, _>(&mut s, &mut got);
                        assert_eq!(got, want, "{what}");
                        e.path::<BaseFma, _>(&mut s, &mut got);
                        assert_eq!(got, want, "{what}, avec le noyau du processeur");
                    }
                }
            }
        }
    }
}
