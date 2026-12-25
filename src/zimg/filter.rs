//! Les coefficients d'une passe (filter.cpp de zimg).
//!
//! Chaque échantillon rendu est une moyenne de quelques échantillons lus, et leur poids décroît en
//! ligne droite avec la distance : une tente, plantée là où il se trouve. Pour doubler, elle couvre
//! deux échantillons. Pour réduire de moitié, elle s'élargit et en couvre quatre, faute de quoi
//! certains ne compteraient pas.

use crate::plane::mirrored;
use std::ops::Range;

/// Les coefficients comptent en 16384es.
pub const SHIFT: u32 = 14;
pub const ONE: i32 = 1 << SHIFT;

pub struct Filter {
    /// Combien d'échantillons lit chaque sortie : deux pour doubler, quatre pour réduire de moitié,
    /// jusqu'à six quand la moitié ne tombe pas juste.
    width: usize,
    /// Le premier que lit chacune.
    left: Vec<usize>,
    /// Leurs coefficients, sortie après sortie.
    coefs: Vec<i16>,
    /// Les sorties du milieu, qui se répètent (voir `repeated`).
    pub inside: Range<usize>,
}

impl Filter {
    /// `n` sorties tirées de `src` échantillons ; la sortie i se trouve en (i + 0,5)/scale + shift.
    pub fn new(src: usize, n: usize, scale: f64, shift: f64) -> Filter {
        let rows: Vec<(usize, Vec<i16>)> = (0..n)
            .map(|i| {
                let (first, weights) = weights(src, (i as f64 + 0.5) / scale + shift, scale.min(1.0));
                (first, quantize(&weights))
            })
            .collect();
        // Toutes les sorties lisent le même nombre d'échantillons, des coefficients nuls au besoin ;
        // près du bord droit, la fenêtre recule pour rester dans l'image.
        let width = rows.iter().map(|(_, c)| c.len()).max().unwrap_or(1);
        let mut f = Filter { width, left: Vec::with_capacity(n), coefs: vec![0; width * n], inside: 0..0 };
        for (i, (first, coefs)) in rows.iter().enumerate() {
            let left = (*first).min(src - width);
            f.coefs[i * width + first - left..][..coefs.len()].copy_from_slice(coefs);
            f.left.push(left);
        }
        f.inside = match width {
            2 => f.repeated(2, 1),
            4 => f.repeated(1, 2),
            _ => 0..0,
        };
        f
    }

    pub fn len(&self) -> usize {
        self.left.len()
    }

    /// Le premier échantillon que lit la sortie `i`, et les coefficients de ceux qui suivent.
    pub fn left(&self, i: usize) -> usize {
        self.left[i]
    }

    pub fn coefs(&self, i: usize) -> &[i16] {
        &self.coefs[i * self.width..][..self.width]
    }

    /// La plus longue suite de sorties, autour du milieu, qui se répètent de `period` en `period` :
    /// mêmes coefficients, `advance` échantillons plus loin. Loin des bords, elles se répètent
    /// toutes, une à une pour une réduction, deux à deux pour un doublement ; et l'on peut alors en
    /// calculer plusieurs à la fois.
    fn repeated(&self, period: usize, advance: usize) -> Range<usize> {
        let (n, middle) = (self.len(), self.len() / 2);
        let repeats = |i: usize| {
            let next = i + period;
            next < n && self.left[i] + advance == self.left[next] && self.coefs(i) == self.coefs(next)
        };
        let start = (0..middle).rev().find(|&i| !repeats(i)).map_or(0, |i| i + 1);
        let end = (middle..n).find(|&i| !repeats(i)).unwrap_or(n);
        if start == end { 0..0 } else { start..start + (end + period - start) / period * period }
    }
}

/// Les poids des échantillons autour de `position`, et le rang du premier. `slope` est la pente de la
/// tente : 1, ou l'échelle quand on réduit.
fn weights(src: usize, position: f64, slope: f64) -> (usize, Vec<f64>) {
    let size = 2 * (1.0 / slope).ceil() as usize;
    let first = round_half_up(position - size as f64 / 2.0);
    let tent = |k: usize| (1.0 - ((first + 0.5 + k as f64 - position) * slope).abs()).max(0.0);
    let total: f64 = (0..size).map(tent).sum();
    // Hors de l'image, un échantillon est le reflet d'un autre, et lui donne son poids.
    let read = |k: usize| mirrored(first as isize + k as isize, src);
    let left = (0..size).map(read).min().unwrap_or(0);
    let right = (0..size).map(read).max().unwrap_or(0);
    let mut weights = vec![0.0; right - left + 1];
    for k in 0..size {
        weights[read(k) - left] += tent(k) / total;
    }
    (left, weights)
}

/// L'arrondi au plus proche, et vers le haut à mi-chemin ; round(x - 1) y vaut toujours round(x) - 1
/// (round_halfup).
fn round_half_up(x: f64) -> f64 {
    if x < 0.0 { (x + 0.5).floor() } else { (x + 0.499_999_999_999_999_94).floor() }
}

/// Les poids en 16384es. L'erreur de chaque arrondi passe au suivant, et le plus grand coefficient
/// prend ce qui manque à la fin : leur somme vaut exactement ONE.
fn quantize(weights: &[f64]) -> Vec<i16> {
    let mut error = 0.0;
    let mut coefs: Vec<i32> = weights
        .iter()
        .map(|w| {
            let wanted = w * f64::from(ONE) - error;
            let coef = wanted.round_ties_even();
            error = coef - wanted;
            coef as i32
        })
        .collect();
    let missing = ONE - coefs.iter().sum::<i32>();
    if let Some(greatest) = (0..coefs.len()).rev().max_by_key(|&k| coefs[k].abs()) {
        coefs[greatest] += missing;
    }
    coefs.into_iter().map(|c| c as i16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Réduire de moitié : 1, 3, 3 et 1 huitièmes, et au bord les poids reflétés. Doubler : 3 et 1
    /// quarts.
    #[test]
    fn halving_and_doubling_weights() {
        let half = Filter::new(8, 4, 0.5, 0.0);
        assert_eq!((half.left(0), half.coefs(0)), (0, &[8192, 6144, 2048, 0][..]));
        assert_eq!((half.left(1), half.coefs(1)), (1, &[2048, 6144, 6144, 2048][..]));
        assert_eq!((half.left(3), half.coefs(3)), (4, &[0, 2048, 6144, 8192][..]));
        let double = Filter::new(4, 8, 2.0, 0.0);
        assert_eq!((double.left(0), double.coefs(0)), (0, &[16384, 0][..]));
        assert_eq!((double.left(1), double.coefs(1)), (0, &[12288, 4096][..]));
        assert_eq!((double.left(2), double.coefs(2)), (0, &[4096, 12288][..]));
    }

    /// Même quand ils ne tombent pas juste, les coefficients de chaque sortie somment à ONE.
    #[test]
    fn coefficients_sum_to_one() {
        for (src, dst) in [(721, 360), (360, 721), (9, 4), (4, 9), (3, 1), (1, 3)] {
            for shift in [0.0, -0.25, 0.125] {
                let f = Filter::new(src, dst, dst as f64 / src as f64, shift);
                for i in 0..dst {
                    let sum: i32 = f.coefs(i).iter().map(|&c| i32::from(c)).sum();
                    assert_eq!(sum, ONE, "{src} vers {dst}, sortie {i}");
                }
            }
        }
    }

    /// Dans une ligne de taille ordinaire, presque toutes les sorties se répètent.
    #[test]
    fn most_of_a_row_repeats() {
        for (src, dst, shift) in [(688, 344, 0.0), (344, 172, -0.25), (344, 688, 0.0), (172, 344, 0.125)] {
            let inside = Filter::new(src, dst, dst as f64 / src as f64, shift).inside;
            assert!(inside.len() >= dst - 6, "{src} vers {dst} : {inside:?}");
        }
        // Et aucune quand la moitié ne tombe pas juste.
        assert!(Filter::new(721, 360, 360.0 / 721.0, 0.0).inside.is_empty());
    }
}
