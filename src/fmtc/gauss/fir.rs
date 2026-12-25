//! Les coefficients du flou, avec les arrondis de fmtconv (Scaler::build_scale_data).
//!
//! La cloche donne des poids en virgule flottante. fmtconv les veut entiers, en 4096es, et retouche
//! les plus petits pour que leur somme tombe juste. C'est là que tout se joue : un seul coefficient
//! faux d'une unité, et des pixels changent.

use std::ops::Range;

/// Les coefficients comptent en 4096es.
pub const SHIFT: u32 = 12;
pub const ONE: i32 = 1 << SHIFT;

/// Le plus de coefficients qu'ait une sortie : quatre voisins de chaque côté, et elle-même.
pub const TAPS: usize = 9;

/// Une sortie : la première entrée qu'elle lit, et leurs coefficients.
#[derive(Clone, Debug, PartialEq)]
pub struct Fir {
    pub start: usize,
    pub coefs: Vec<i32>,
}

/// Une passe qui rend `n` pixels d'une fenêtre de `window`, un cheveu de plus que `n`. `centre`
/// est la place de l'échantillon dans son pixel, 0,5 pour le milieu.
pub fn pass(n: usize, window: f64, centre: f64, p: f64) -> Vec<Fir> {
    let step = window / n as f64;
    let mut position = step * centre - centre;
    (0..n)
        .map(|i| {
            let bell = std::array::from_fn(|k| {
                let distance = position - (i as f64 + k as f64 - 4.0);
                gauss(distance * (1.0 / step), p)
            });
            position += step;
            Fir::new(i, n, bell)
        })
        .collect()
}

/// La cloche : 2^(-p/10·x²), et zéro au-delà de quatre pixels.
///
/// `libm` plutôt que la bibliothèque C du système : la même valeur sur toutes les machines.
fn gauss(x: f64, p: f64) -> f64 {
    if x.abs() <= 4.0 { libm::pow(2.0, -(p / 10.0) * x * x) } else { 0.0 }
}

impl Fir {
    /// La sortie `i` d'une ligne de `n` pixels, d'après les poids des pixels i - 4 à i + 4.
    fn new(i: usize, n: usize, bell: [f64; TAPS]) -> Fir {
        let (mut start, last) = (i.saturating_sub(4), (i + 4).min(n - 1));
        let scale = 1.0 / bell.iter().sum::<f64>();
        // Hors de l'image, le pixel du bord se répète, et son poids s'accroît d'autant.
        let mut weights = vec![0f64; last - start + 1];
        for (k, v) in bell.into_iter().enumerate() {
            weights[(i + k).saturating_sub(4).min(last) - start] += v * scale;
        }
        let mut coefs: Vec<i32> =
            weights.iter().map(|&w| (w as f32 * ONE as f32).round_ties_even() as i32).collect();
        // Ce que les arrondis ont fait perdre ou gagner, les plus petits le rendent, d'une unité
        // chacun.
        let missing = ONE - coefs.iter().sum::<i32>();
        let mut smallest: Vec<usize> = (0..coefs.len()).collect();
        smallest.sort_by_key(|&k| coefs[k]);
        for &k in &smallest[..missing.unsigned_abs() as usize] {
            coefs[k] += missing.signum();
        }
        // Le cheveu repousse le pixel i - 4 juste au-delà de la cloche, sauf pour les toutes
        // premières sorties. Son poids est nul ; il reçoit pourtant la première retouche, puis
        // fmtconv l'écarte avec elle, et la somme des autres reste à 4095.
        if weights[0] == 0.0 {
            coefs.remove(0);
            start += 1;
        }
        Fir { start, coefs }
    }
}

/// Les sorties voisines qui partagent leurs coefficients, leur première entrée avançant d'un pixel
/// avec elles. Sur chacune de ces plages, la passe est une convolution ordinaire.
pub fn runs(firs: &[Fir]) -> Vec<Range<usize>> {
    let mut end = 0;
    firs.chunk_by(|a, b| b.coefs == a.coefs && b.start == a.start + 1)
        .map(|run| {
            let start = end;
            end += run.len();
            start..end
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Des poids relevés sur fmtconv r30, en floutant une image noire percée d'un point blanc.
    #[test]
    fn coefficients_match_fmtconv() {
        let measured = [0.062798, 0.125597, 0.190369, 0.218676, 0.190369, 0.125597, 0.062798, 0.023796];
        let want = measured.map(|w: f64| (w * 4096.0).round() as i32);
        let soft = pass(720, 720.0 + 1e-6, 0.5, 2.0);
        assert_eq!(soft[100], Fir { start: 97, coefs: want.to_vec() });
        // La retouche est partie avec le poids nul : il manque une unité.
        assert_eq!(want.iter().sum::<i32>(), 4095);
        assert!(soft.iter().all(|f| matches!(f.coefs.iter().sum::<i32>(), 4095 | 4096)));
        // Au bord, les cinq pixels de 0 à 4 ; le premier compte pour les quatre qui manquent.
        assert_eq!((soft[0].start, soft[0].coefs.len()), (0, 5));
        // La quatrième sortie lit encore neuf pixels, dont un hors de l'image.
        let sharp = pass(720, 720.0 + 1e-6, 0.5, 5.0);
        assert_eq!((sharp[3].start, sharp[3].coefs.len()), (0, 8));
        assert_eq!(sharp[3].coefs[3], (0.332180f64 * 4096.0).round() as i32);
    }

    /// Dans une ligne de 688 pixels, quatre sorties de chaque bord ont leurs propres coefficients,
    /// et toutes les autres partagent les mêmes.
    #[test]
    fn the_inside_shares_its_coefficients() {
        let runs = runs(&pass(688, 688.0 + 1e-6, 0.5, 2.0));
        assert_eq!((runs.len(), &runs[4]), (9, &(4..684)));
    }
}
