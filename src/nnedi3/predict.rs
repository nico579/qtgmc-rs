//! Le prédicteur : le grand réseau, pour les pixels qui ne sont pas faciles.
//!
//! Il regarde une fenêtre autour du pixel absent, seize colonnes de six lignes dans les réglages de
//! Slower, et commence par en ôter la clarté et le contraste : un contour reste un contour, clair ou
//! sombre, franc ou pâle.
//!
//! Ses neurones vont par paires. L'un propose une valeur pour le pixel ; l'autre dit quel crédit lui
//! accorder, d'autant plus grand que la fenêtre ressemble à ce que la paire a appris à reconnaître.
//! La réponse est la moyenne des propositions, pesées par leur crédit, à laquelle on rend la clarté
//! et le contraste de la fenêtre.

use super::Params;
use super::aligned::Aligned;
use super::arith::{elliott, exponential, inverse_root, sum8};
#[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
use super::kernels;
use super::rows::MARGIN;
use super::screen;
use super::weights::{Weights, mean};
use crate::fma::{Fma, fma_soft_lanes};
use crate::pixel::Depth;

/// Combien de pixels se devinent de front, pour que chaque poids lu serve autant de fois.
#[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
const GROUP: usize = kernels::GROUP;
#[cfg(not(any(target_feature = "sse2", target_arch = "aarch64")))]
const GROUP: usize = 4;

/// Les colonnes et les lignes de la fenêtre, selon `nsize`.
const WINDOWS: [(usize, usize); 7] = [(8, 6), (16, 6), (32, 6), (48, 6), (8, 4), (16, 4), (32, 4)];
/// Les paires de neurones, selon `nns`.
const PAIRS: [usize; 5] = [16, 32, 64, 128, 256];

pub struct Predictor {
    /// La fenêtre : ses colonnes et ses lignes.
    pub(super) w: usize,
    pub(super) h: usize,
    /// Un réseau, ou deux dont on prend la moyenne.
    pub(super) networks: Vec<Network>,
    /// Les pixels ont plus de 8 bits : la somme de leurs carrés demande des nombres doubles.
    deep: bool,
}

/// Un réseau. Ses neurones sont rangés d'un trait : ceux qui disent le crédit, puis ceux qui
/// proposent.
pub struct Network {
    /// Pour chaque pixel de la fenêtre, son poids dans chaque neurone.
    pub weights: Aligned,
    pub bias: Vec<f32>,
}

/// Une fenêtre, à lire dans les lignes sans la recopier.
#[derive(Clone, Copy, Default)]
pub struct Window {
    /// Sa première colonne.
    pub left: usize,
    /// Sa clarté, la moyenne de ses pixels.
    pub mean: f32,
    /// Son contraste, leur écart type, et l'inverse de celui-ci.
    pub contrast: f32,
    pub inverse: f32,
}

/// Une ligne absente, et les tampons de son calcul, gardés d'une ligne à l'autre.
pub struct Line {
    /// Ses pixels, tels qu'on les devine : des nombres à virgule, qu'il reste à arrondir.
    pub values: Vec<f32>,
    /// Le verdict du trieur : ce qui n'est pas nul se passe du réseau.
    pub easy: Vec<u8>,
    /// Les pixels difficiles.
    hard: Vec<usize>,
    /// Ce que chaque neurone répond à GROUP fenêtres.
    answers: Aligned,
}

impl Predictor {
    pub fn new(p: &Params, depth: Depth) -> Predictor {
        let (w, h) = WINDOWS[p.nsize];
        let mut weights = Weights::at(position(p.nns, p.nsize));
        let networks = (0..p.qual).map(|_| Network::read(&mut weights, PAIRS[p.nns], w * h)).collect();
        Predictor { w, h, networks, deep: depth != Depth::EIGHT }
    }

    /// De quoi deviner des lignes de `w` pixels.
    pub fn line(&self, w: usize) -> Line {
        let answers = Aligned::zeros(GROUP * self.networks[0].bias.len());
        Line { values: vec![0.0; w], easy: vec![0; w], hard: Vec::new(), answers }
    }

    /// Devine les pixels d'une ligne absente qui ne sont pas faciles, d'après les six lignes qui
    /// l'entourent.
    #[inline(always)]
    pub fn row<F: Fma>(&self, rows: &[&[f32]; 6], line: &mut Line) {
        let rows = &rows[3 - self.h / 2..][..self.h];
        let Line { values: out, easy, hard, answers } = line;
        hard.clear();
        hard.extend((0..out.len()).filter(|&x| easy[x] == 0));
        // Quand il reste moins de GROUP pixels, les fenêtres de trop sont celles du tour d'avant.
        let mut windows = [Window::default(); GROUP];
        for group in hard.chunks(GROUP) {
            for (window, &x) in windows.iter_mut().zip(group) {
                *window = Window::new::<F>(rows, MARGIN + x + 1 - self.w / 2, self.w, self.deep);
            }
            let mut values = [0f32; GROUP];
            for network in &self.networks {
                network.answer::<F>(rows, self.w, &windows, answers);
                let neurons = network.bias.len();
                for (i, value) in values[..group.len()].iter_mut().enumerate() {
                    *value += conclude::<F>(&answers[i * neurons..][..neurons], &windows[i]);
                }
            }
            for (&x, value) in group.iter().zip(values) {
                out[x] = value / self.networks.len() as f32;
            }
        }
    }
}

/// Où commencent, dans le fichier, les deux réseaux de ce nombre de neurones et de cette fenêtre.
fn position(nns: usize, nsize: usize) -> usize {
    let fewer: usize = PAIRS[..nns].iter().map(|&pairs| count(pairs, &WINDOWS)).sum();
    screen::SIZE + fewer + count(PAIRS[nns], &WINDOWS[..nsize])
}

/// Combien de nombres décrivent les réseaux de ces fenêtres : deux pour chacune, de deux sortes de
/// neurones, qui ont un poids par pixel et un biais.
fn count(pairs: usize, windows: &[(usize, usize)]) -> usize {
    windows.iter().map(|(w, h)| 4 * pairs * (w * h + 1)).sum()
}

impl Network {
    fn read(file: &mut Weights, pairs: usize, size: usize) -> Network {
        let (mut credit, mut proposal) = (file.vec(pairs * size), file.vec(pairs * size));
        let (mut bias, proposal_bias) = (file.vec(pairs), file.vec(pairs));
        subtract_means(&mut credit, &mut proposal, &mut bias, size);
        bias.extend(proposal_bias);
        // Le fichier donne les poids neurone par neurone ; on les range pixel par pixel.
        let mut weights = Aligned::zeros(2 * pairs * size);
        for (k, row) in weights.chunks_exact_mut(2 * pairs).enumerate() {
            let neurons = credit.chunks_exact(size).chain(proposal.chunks_exact(size));
            row.iter_mut().zip(neurons).for_each(|(w, neuron)| *w = neuron[k]);
        }
        Network { weights, bias }
    }

    /// Ce que chaque neurone répond à ces fenêtres, larges de `w` colonnes : la somme de leurs pixels,
    /// pesés, comptée en contrastes, plus son biais. Les pixels s'ajoutent ligne par ligne.
    #[inline(always)]
    fn answer<F: Fma>(&self, rows: &[&[f32]], w: usize, windows: &[Window; GROUP], out: &mut [f32]) {
        #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
        if F::HARDWARE {
            // SAFETY : HwFma ne sert que sous `bob_plane_fast`, qui a ces instructions.
            return unsafe { kernels::answer(self, rows, w, windows, out) };
        }
        let neurons = self.bias.len();
        for (window, out) in windows.iter().zip(out.chunks_exact_mut(neurons)) {
            let pixels = rows.iter().flat_map(|row| &row[window.left..][..w]);
            // Trente-deux neurones de front.
            for (block, out) in out.as_chunks_mut::<32>().0.iter_mut().enumerate() {
                let mut sums = [0f32; 32];
                for (&v, weights) in pixels.clone().zip(self.weights.chunks_exact(neurons)) {
                    fma_soft_lanes(&weights.as_chunks().0[block], v, &mut sums);
                }
                *out = self.bias.as_chunks().0[block];
                fma_soft_lanes(&sums, window.inverse, out);
            }
        }
    }
}

/// Chaque neurone perd la moyenne de ses poids, ce qui revient à ôter aux pixels la leur. Ceux du
/// crédit perdent aussi ce qu'ils ont en commun, le neurone moyen et le biais moyen : ajouté à tous,
/// un nombre multiplie tous les crédits du même facteur, et la moyenne pesée n'en dépend pas.
fn subtract_means(credit: &mut [f32], proposal: &mut [f32], credit_bias: &mut [f32], size: usize) {
    let means: Vec<f64> = credit.chunks_exact(size).map(mean).collect();
    let mut common = vec![0f64; size];
    for (neuron, mean) in credit.chunks_exact(size).zip(&means) {
        common.iter_mut().zip(neuron).for_each(|(c, &w)| *c += f64::from(w) - mean);
    }
    common.iter_mut().for_each(|c| *c /= means.len() as f64);
    for (neuron, mean) in credit.chunks_exact_mut(size).zip(&means) {
        neuron.iter_mut().zip(&common).for_each(|(w, c)| *w -= (mean + c) as f32);
    }
    for neuron in proposal.chunks_exact_mut(size) {
        let mean = mean(neuron) as f32;
        neuron.iter_mut().for_each(|w| *w -= mean);
    }
    let mean = mean(credit_bias) as f32;
    credit_bias.iter_mut().for_each(|b| *b -= mean);
}

impl Window {
    /// La fenêtre de `w` colonnes qui commence à la colonne `left` de ces lignes.
    #[inline(always)]
    fn new<F: Fma>(rows: &[&[f32]], left: usize, w: usize, deep: bool) -> Window {
        let (sum, squares) = sums::<F>(rows, left, w, deep);
        let part = 1.0 / (rows.len() * w) as f64;
        let mean = sum * part;
        let variance = F::fma64(-mean, mean, squares * part);
        // Une fenêtre unie n'a pas de contraste à rendre.
        if variance < f64::from(f32::EPSILON) {
            return Window { left, mean: mean as f32, contrast: 0.0, inverse: 0.0 };
        }
        let inverse = inverse_root::<F>(variance as f32);
        Window { left, mean: mean as f32, contrast: inverse * variance as f32, inverse }
    }
}

/// La somme des pixels d'une fenêtre, et celle de leurs carrés. Ce sont des entiers : les sommes sont
/// exactes. `deep` est vrai si les pixels ont plus de 8 bits.
#[inline(always)]
fn sums<F: Fma>(rows: &[&[f32]], left: usize, w: usize, deep: bool) -> (f64, f64) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if F::HARDWARE {
        // SAFETY : HwFma ne sert que sous `bob_plane_fast`, qui a ces instructions.
        return unsafe {
            if deep { kernels::sums::<true>(rows, left, w) } else { kernels::sums::<false>(rows, left, w) }
        };
    }
    let (mut sum, mut squares) = (0.0, 0.0);
    for &v in rows.iter().flat_map(|row| &row[left..][..w]) {
        let v = f64::from(v);
        sum += v;
        squares += v * v;
    }
    (sum, squares)
}

/// La réponse d'un réseau : la moyenne des propositions, pesées par leur crédit.
#[inline(always)]
fn conclude<F: Fma>(answers: &[f32], window: &Window) -> f32 {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if F::HARDWARE {
        // SAFETY : HwFma ne sert que sous `bob_plane_fast`, qui a ces instructions.
        return unsafe { kernels::conclude(answers, window) };
    }
    let (credits, proposals) = answers.split_at(answers.len() / 2);
    let (mut sums, mut totals) = ([0f32; 8], [0f32; 8]);
    for (credits, proposals) in credits.chunks_exact(8).zip(proposals.chunks_exact(8)) {
        for l in 0..8 {
            let credit = exponential::<F>(credits[l]);
            sums[l] = F::fma(credit, elliott::<F>(proposals[l]), sums[l]);
            totals[l] += credit;
        }
    }
    average::<F>(sums, totals, window)
}

/// La fin de `conclude`, d'après les huit sommes des propositions pesées et les huit totaux des
/// crédits. Les propositions vont de -1 à 1, et valent jusqu'à cinq fois le contraste.
#[inline(always)]
pub fn average<F: Fma>(sums: [f32; 8], totals: [f32; 8], window: &Window) -> f32 {
    let (sum, total) = (sum8(sums), sum8(totals));
    if total > 1e-10 { F::fma(window.contrast, sum * 5.0 / total, window.mean) } else { window.mean }
}

#[cfg(test)]
mod tests {
    use super::super::weights::COUNT;
    use super::*;

    /// Une série de prédicteurs, puis celle d'etype=1, aussi longue, et le fichier est fini.
    #[test]
    fn networks_fill_the_file() {
        let series: usize = PAIRS.iter().map(|&pairs| count(pairs, &WINDOWS)).sum();
        assert_eq!(position(4, 6) + count(PAIRS[4], &WINDOWS[6..]), screen::SIZE + series);
        assert_eq!(screen::SIZE + 2 * series, COUNT);
    }

    /// Chaque noyau du processeur contre le code de base, bit pour bit.
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    #[test]
    fn kernels_match_base() {
        use crate::fma::SoftFma;
        use crate::test_util::Lcg;
        if !kernels::available() {
            return;
        }
        let bits = |v: &[f32]| v.iter().map(|v| v.to_bits()).collect::<Vec<u32>>();
        let mut draws = Lcg(11);
        for (w, h) in WINDOWS {
            // Dans une image presque blanche, les sommes de carrés sont les plus grandes, et plus encore
            // quand les pixels ont 16 bits.
            let ranges = [(0, 255, 16), (0, 255, 32), (0, 255, 64), (230, 255, 16), (255, 255, 16)];
            let deep_ranges = [(0, 1023, 16), (0, 65535, 16), (65000, 65535, 16), (65535, 65535, 16)];
            for (least, most, pairs) in ranges.into_iter().chain(deep_ranges) {
                let deep = most > 255;
                let mut line = |_| (0..100).map(|_| (least + draws.below(most - least + 1)) as f32).collect();
                let rows: Vec<Vec<f32>> = (0..h).map(&mut line).collect();
                let rows: Vec<&[f32]> = rows.iter().map(|r| &r[..]).collect();
                let windows = std::array::from_fn(|i| {
                    let left = i * (100 - w) / (GROUP - 1);
                    // SAFETY : on vient de vérifier que ces instructions sont là.
                    let got = unsafe {
                        if deep {
                            kernels::sums::<true>(&rows, left, w)
                        } else {
                            kernels::sums::<false>(&rows, left, w)
                        }
                    };
                    assert_eq!(got, sums::<SoftFma>(&rows, left, w, deep), "{w}x{h}");
                    Window::new::<SoftFma>(&rows, left, w, deep)
                });
                let mut random = |n: usize, size: f32| (0..n).map(|_| draws.around(size)).collect::<Vec<f32>>();
                let mut weights = Aligned::zeros(2 * pairs * w * h);
                weights.copy_from_slice(&random(2 * pairs * w * h, 0.1));
                let network = Network { weights, bias: random(2 * pairs, 2.0) };
                let [mut got, mut want] = [(); 2].map(|()| vec![0f32; GROUP * 2 * pairs]);
                // SAFETY : de même.
                unsafe { kernels::answer(&network, &rows, w, &windows, &mut got) };
                network.answer::<SoftFma>(&rows, w, &windows, &mut want);
                assert_eq!(bits(&got), bits(&want), "{w}x{h}, {pairs} paires");
                for (answers, window) in got.chunks_exact(2 * pairs).zip(&windows) {
                    // SAFETY : de même.
                    let value = unsafe { kernels::conclude(answers, window) };
                    assert_eq!(value.to_bits(), conclude::<SoftFma>(answers, window).to_bits());
                }
            }
        }
    }
}
