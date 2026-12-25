//! Le tri (« prescreener ») : ce pixel a-t-il besoin du grand réseau ?
//!
//! Un tout petit réseau regarde les quatre lignes voisines, et juge quatre pixels d'un coup. Sa
//! première couche n'a que quatre neurones : chacun fait la somme des 64 pixels d'une fenêtre, pesés
//! par ce qu'il a appris, et la serre entre -1 et 1. La seconde en tire quatre verdicts, un par
//! pixel ; quand le nombre est positif, la courbe suffit.
//!
//! L'ancien trieur (pscrn=1) ne juge qu'un pixel à la fois, avec une couche de plus.

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
use super::kernels;
use super::arith::{elliott, sum8};
use super::rows::MARGIN;
use super::weights::{Weights, mean};
use crate::fma::Fma;
use std::array::from_fn;

/// Ce que les trieurs occupent au début du fichier des poids.
pub const SIZE: usize = OLD_SIZE + 3 * NEW_SIZE;
const OLD_SIZE: usize = 4 * (48 + 1) + 4 * (4 + 1) + 4 * (8 + 1);
const NEW_SIZE: usize = 4 * (64 + 1) + 4 * (4 + 1);

pub enum Screener {
    None,
    Old(Box<Old>),
    New(Box<New>),
}

impl Screener {
    pub fn new(pscrn: usize) -> Screener {
        match pscrn {
            0 => Screener::None,
            1 => Screener::Old(Box::new(Old::read())),
            _ => Screener::New(Box::new(New::read(pscrn - 2))),
        }
    }

    /// Juge les pixels d'une ligne absente, d'après les quatre lignes qui l'entourent : 255 pour un
    /// pixel facile, 0 pour les autres.
    #[inline(always)]
    pub fn row<F: Fma>(&self, rows: &[&[f32]; 4], easy: &mut [u8]) {
        match self {
            Screener::None => easy.fill(0),
            Screener::Old(p) => p.row::<F>(rows, easy),
            #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
            // SAFETY : HwFma ne sert que sous `bob_plane_fast`, qui a ces instructions.
            Screener::New(p) if F::HARDWARE => unsafe { kernels::screen_row(p, rows, easy) },
            Screener::New(p) => p.row::<F>(rows, easy),
        }
    }
}

/// Les poids d'un neurone moins leur moyenne, ce qui revient à ôter aux pixels la leur : un contour
/// reste un contour, clair ou sombre. Les pixels, de 0 à 255, se comptent en 127,5es.
fn centre(weights: &mut [f32]) {
    let mean = mean(weights);
    for w in weights {
        *w = ((f64::from(*w) - mean) / 127.5) as f32;
    }
}

/// Un nouveau trieur. Ses poids se relisent sans cesse : chaque neurone commence une ligne de cache.
#[repr(C, align(64))]
pub struct New {
    /// Quatre neurones, qui voient seize colonnes de chacune des quatre lignes.
    pub first: [[f32; 64]; 4],
    pub first_bias: [f32; 4],
    /// Un verdict par pixel, tiré des quatre précédents.
    pub last: [[f32; 4]; 4],
    pub last_bias: [f32; 4],
}

impl New {
    fn read(level: usize) -> New {
        let mut weights = Weights::at(OLD_SIZE + level * NEW_SIZE);
        // Le fichier les donne par huit, un neurone après l'autre.
        let (first, first_bias) = (weights.array::<256>(), weights.array());
        let (last, last_bias) = (weights.array::<16>(), weights.array());
        let mut first = from_fn(|n| from_fn(|k| first[k / 8 * 32 + n * 8 + k % 8]));
        first.iter_mut().for_each(|w: &mut [f32; 64]| centre(w));
        New { first, first_bias, last: from_fn(|n| from_fn(|k| last[k * 4 + n])), last_bias }
    }

    /// Les pixels g à g + 3 partagent la fenêtre des colonnes g - 6 à g + 9.
    #[inline(always)]
    fn row<F: Fma>(&self, rows: &[&[f32]; 4], easy: &mut [u8]) {
        for (g, easy) in easy.chunks_mut(4).enumerate() {
            let window = rows.map(|r| &r[MARGIN + 4 * g - 6..][..16]);
            let first: [f32; 4] = from_fn(|n| {
                // Huit sommes : la moitié gauche des quatre lignes, puis la droite.
                let mut sums = [0f32; 8];
                for half in [0, 8] {
                    for (row, weights) in window.iter().zip(self.first[n].chunks_exact(16)) {
                        for l in 0..8 {
                            sums[l] = F::fma(weights[half + l], row[half + l], sums[l]);
                        }
                    }
                }
                elliott::<F>(sum8(sums) + self.first_bias[n])
            });
            for ((easy, w), bias) in easy.iter_mut().zip(&self.last).zip(&self.last_bias) {
                let v = (w[0] * first[0] + w[1] * first[1]) + (w[2] * first[2] + w[3] * first[3]) + bias;
                *easy = if v > 0.0 { 255 } else { 0 };
            }
        }
    }
}

/// L'ancien trieur : trois couches de quatre neurones.
pub struct Old {
    /// Douze colonnes de chacune des quatre lignes.
    first: [[f32; 48]; 4],
    first_bias: [f32; 4],
    second: [[f32; 4]; 4],
    second_bias: [f32; 4],
    /// La dernière voit les deux précédentes.
    last: [[f32; 8]; 4],
    last_bias: [f32; 4],
}

impl Old {
    fn read() -> Old {
        let mut weights = Weights::at(0);
        let mut p = Old {
            first: from_fn(|_| weights.array()),
            first_bias: weights.array(),
            second: from_fn(|_| weights.array()),
            second_bias: weights.array(),
            last: from_fn(|_| weights.array()),
            last_bias: weights.array(),
        };
        p.first.iter_mut().for_each(|w| centre(w));
        p
    }

    /// Le pixel x voit les colonnes x - 5 à x + 6.
    #[inline(always)]
    fn row<F: Fma>(&self, rows: &[&[f32]; 4], easy: &mut [u8]) {
        for (x, easy) in easy.iter_mut().enumerate() {
            let window = rows.map(|r| &r[MARGIN + x - 5..][..12]);
            let pixels = || window.iter().copied().flatten();
            let first: [f32; 4] = from_fn(|n| {
                let sum = self.first[n].iter().zip(pixels()).fold(0.0, |sum, (&w, &v)| F::fma(w, v, sum));
                let v = sum + self.first_bias[n];
                // Le premier neurone garde sa valeur ; les autres la serrent.
                if n == 0 { v } else { elliott::<F>(v) }
            });
            let second: [f32; 4] = from_fn(|n| {
                let products = self.second[n].iter().zip(&first);
                elliott::<F>(products.fold(self.second_bias[n], |sum, (&w, &v)| F::fma(w, v, sum)))
            });
            let both = [first, second];
            let last: [f32; 4] = from_fn(|n| {
                // Les rangs pairs et les rangs impairs se somment à part.
                let sum = |from: usize, bias: f32| {
                    let ranks = (from..8).step_by(2);
                    ranks.fold(bias, |sum, k| F::fma(self.last[n][k], both[k / 4][k % 4], sum))
                };
                sum(0, self.last_bias[n]) + sum(1, 0.0)
            });
            *easy = if last[2].max(last[3]) <= last[0].max(last[1]) { 255 } else { 0 };
        }
    }
}

/// Le noyau du processeur contre le code de base, à toutes les largeurs, dont celles qui finissent
/// au milieu d'un registre.
#[cfg(all(test, any(target_arch = "x86_64", target_arch = "aarch64")))]
#[test]
fn kernel_matches_base() {
    use crate::fma::SoftFma;
    if !kernels::available() {
        return;
    }
    let mut draws = crate::test_util::Lcg(13);
    for pscrn in [2, 3, 4] {
        let Screener::New(p) = Screener::new(pscrn) else { unreachable!() };
        let mut count = [0, 0];
        for w in (1..=40).chain([257]) {
            // Quatre lignes proches l'une de l'autre, pour que le tri hésite.
            let base: Vec<f32> = (0..w + 2 * MARGIN).map(|_| 90.0 + draws.below(64) as f32).collect();
            let rows: [Vec<f32>; 4] =
                from_fn(|_| base.iter().map(|v| v + draws.below(41) as f32 - 20.0).collect());
            let rows = rows.each_ref().map(|r| &r[..]);
            let (mut got, mut want) = (vec![1u8; w], vec![2u8; w]);
            // SAFETY : on vient de vérifier que ces instructions sont là.
            unsafe { kernels::screen_row(&p, &rows, &mut got) };
            p.row::<SoftFma>(&rows, &mut want);
            assert_eq!(got, want, "pscrn {pscrn}, {w} pixels");
            want.iter().for_each(|&v| count[usize::from(v > 0)] += 1);
        }
        assert!(count[0] > 50 && count[1] > 50, "le tri doit pencher des deux côtés : {count:?}");
    }
}
