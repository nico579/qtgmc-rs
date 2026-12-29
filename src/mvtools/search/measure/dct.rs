//! Les mesures que la lumière trompe moins, celles du réglage `dct` (pobLumaSAD).
//!
//! Qu'un nuage passe, et tous les pixels d'un bloc s'assombrissent ensemble. Leur SAD explose, et le
//! bon vecteur est refusé, alors que le dessin du bloc n'a pas bougé. On peut alors comparer les
//! blocs par les ondes qui les composent : la clarté moyenne n'y est plus qu'un nombre parmi
//! d'autres. Deux transformées le permettent, le DCT, et celle de Hadamard, plus rapide ; la somme
//! des écarts de la seconde se nomme SATD.
//!
//! | `dct` | transformée | ce qu'elle pèse à côté de la SAD |
//! |---|---|---|
//! | 1, 5 | DCT, Hadamard | tout |
//! | 2, 6 | DCT, Hadamard | d'autant plus que la lumière de l'image a changé |
//! | 9 | Hadamard | de même, mais moitié moins |
//! | 3, 7 | DCT, Hadamard | la moitié, pour les blocs dont la lumière change |
//! | 4, 8 | DCT, Hadamard | de même, les trois quarts |
//! | 10 | Hadamard | de même, un quart, s'il faut qu'elle change deux fois plus |

use crate::fftw::Dct;
use crate::mvtools::planes::Patch;
use crate::mvtools::sad::{SadKernel, luma, satd};
use crate::pixel::{Depth, Pixel};

pub(in crate::mvtools::search) struct Waves<P = u8> {
    blk: usize,
    transform: Transform<P>,
    weight: Weight,
    /// La somme des pixels du bloc source.
    light: i32,
}

enum Transform<P> {
    Dct {
        plan: Dct,
        /// Les spectres du bloc source et de l'autre, un pixel par onde.
        here: Vec<P>,
        there: Vec<P>,
        /// Combien de fois de plus compter la clarté moyenne.
        mean: i32,
    },
    Hadamard,
}

/// Ce que pèse l'écart des spectres à côté de la SAD.
enum Weight {
    Whole,
    /// Tant de seizièmes, les mêmes pour toute l'image.
    Sixteenths(i64),
    /// Tant de quarts, dans les seuls blocs dont la lumière change de plus d'une part sur 2^`shift`
    /// (de la somme des deux blocs).
    Quarters(i64, u32),
}

impl<P: Pixel> Waves<P> {
    /// La mesure du mode `dct`, ou rien pour 0, la SAD. `weight` : ce que pèsent les spectres dans
    /// les modes où cela dépend de la lumière de l'image, sur 16.
    pub(in crate::mvtools::search) fn new(dct: i32, weight: i64, blk: usize, depth: Depth) -> Option<Self> {
        let weight = match dct {
            0 => return None,
            1 | 5 => Weight::Whole,
            2 | 6 => Weight::Sixteenths(weight),
            9 => Weight::Sixteenths(weight / 2),
            3 | 7 => Weight::Quarters(2, 5),
            4 | 8 => Weight::Quarters(3, 5),
            _ => Weight::Quarters(1, 4),
        };
        let transform = if dct <= 4 {
            let plan = Dct::new(blk, depth).expect("vérifié par check_dct");
            let blank = vec![P::default(); blk * blk];
            Transform::Dct { plan, here: blank.clone(), there: blank, mean: if dct <= 2 { 3 } else { 0 } }
        } else {
            Transform::Hadamard
        };
        Some(Waves { blk, transform, weight, light: 0 })
    }

    /// Prend `block` pour bloc source.
    pub(super) fn enter(&mut self, block: &[P]) {
        self.light = luma(Patch::packed(block, self.blk), self.blk);
        if let Transform::Dct { plan, here, .. } = &mut self.transform {
            plan.pixels2d(block, 0, self.blk, here);
        }
    }

    /// L'écart du bloc source et du bloc `there`, `sad` donnant leur SAD.
    #[inline(never)]
    pub(super) fn between(&mut self, block: &[P], there: Patch<P>, sad: impl Fn() -> i64) -> i64 {
        match self.weight {
            Weight::Whole => self.spectral(block, there),
            Weight::Sixteenths(0) => sad(),
            Weight::Sixteenths(n) => (sad() * (16 - n) + self.spectral(block, there) * n) / 16,
            Weight::Quarters(n, shift) => {
                let light = luma(there, self.blk);
                if (self.light - light).abs() <= (self.light + light) >> shift {
                    return sad();
                }
                // Chaque division se tronque à part, comme dans MVTools.
                let quarters = |v: i64, n: i64| match n {
                    1 => v / 4,
                    2 => v / 2,
                    _ => v / 2 + v / 4,
                };
                quarters(sad(), 4 - n) + quarters(self.spectral(block, there), n)
            }
        }
    }

    /// L'écart des deux spectres.
    fn spectral(&mut self, block: &[P], other: Patch<P>) -> i64 {
        let blk = self.blk;
        match &mut self.transform {
            Transform::Hadamard => satd(block, other, blk),
            Transform::Dct { plan, here, there, mean } => {
                plan.pixels2d(other.plane, other.start, other.pitch, there);
                let sad = SadKernel::new(blk, blk).sad(here, Patch::packed(there, blk));
                let extra = *mean * (here[0].int() - there[0].int()).abs();
                (sad + i64::from(extra)) * blk as i64 / 2
            }
        }
    }
}
