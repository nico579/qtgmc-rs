//! Couper un plan en blocs, décomposer chacun en ses ondes, et refaire le plan.
//!
//! La transformée de Fourier voit au bord d'un bloc une marche, et il faut toutes les ondes ensemble
//! pour dire une marche. On l'adoucit donc par une fenêtre (`window`), qui efface le bloc vers ses
//! bords. Ce qu'un bloc perd là, son voisin l'a : ils se recouvrent d'autant.
//!
//! ```text
//!                  |<------------- le plan ------------->|
//!   bloc 0  /‾‾‾‾‾‾‾‾\
//!   bloc 1          /‾‾‾‾‾‾‾‾\
//!   bloc 2                  /‾‾‾‾‾‾‾‾\
//!   ...                                          ...
//! ```
//!
//! Le premier bloc commence dans le reflet du plan, et le dernier y finit : tout pixel est ainsi dans le
//! plein d'un bloc, ou partagé entre deux voisins.
//!
//! La fenêtre sert deux fois, avant de passer aux ondes, puis après en être revenu, quand les blocs se
//! fondent les uns dans les autres. C'est pourquoi ce sont les carrés de ses poids qui font un.

use super::window::Window;
use crate::fftw::{Complex, Dft32};
use crate::pixel::{Depth, Pixel};
use crate::plane::Plane;
use crate::pool::filled;
use crate::simd::truncate;

/// Le côté d'un bloc, ce que deux voisins ont en commun, et le pas de l'un à l'autre.
pub(super) const SIDE: usize = 32;
pub(super) const OVERLAP: usize = 10;
pub(super) const STEP: usize = SIDE - OVERLAP;
/// Combien de pixels a un bloc, et combien d'ondes.
pub(super) const PIXELS: usize = SIDE * SIDE;
pub(super) const WAVES: usize = Dft32::COMPLEX_LEN;

/// Le découpage d'un plan de `w` x `h` pixels.
#[derive(Clone)]
pub(super) struct Blocks {
    w: usize,
    h: usize,
    /// Combien de blocs en largeur, et en hauteur.
    across: usize,
    down: usize,
    window: Window,
    depth: Depth,
}

impl Blocks {
    pub(super) fn new(w: usize, h: usize, depth: Depth) -> Blocks {
        let count = |n: usize| (n - OVERLAP).div_ceil(STEP) + 2;
        Blocks { w, h, across: count(w), down: count(h), window: Window::new(), depth }
    }

    /// Les ondes du premier bloc d'un plan tout blanc.
    pub(super) fn flat<P: Pixel>(depth: Depth) -> Vec<Complex> {
        let white = Plane::filled(SIDE, SIDE, P::new(depth.peak()));
        let mut spectra = Blocks::new(SIDE, SIDE, depth).spectra(&white, 0);
        spectra.truncate(WAVES);
        spectra
    }

    /// Les ondes de tous les blocs d'un plan, dont les pixels se comptent à partir de `base`.
    pub(super) fn spectra<P: Pixel>(&self, plane: &Plane<P>, base: i32) -> Vec<Complex> {
        let size = |count: usize| count * STEP + OVERLAP;
        let framed = plane.framed((STEP, STEP), (size(self.across), size(self.down)));
        let mut pixels = [0f32; PIXELS];
        let mut spectra = filled(self.across * self.down * WAVES, Complex::default());
        for (i, waves) in spectra.chunks_exact_mut(WAVES).enumerate() {
            self.take(&framed, (i % self.across, i / self.across), base as f32, &mut pixels);
            Dft32::r2c(&pixels, waves);
        }
        spectra
    }

    /// Les pixels du bloc (bx, by), pesés par la fenêtre.
    fn take<P: Pixel>(&self, framed: &Plane<P>, (bx, by): (usize, usize), base: f32, out: &mut [f32]) {
        let columns = self.weights(bx, self.across);
        for ((y, line), out) in self.weights(by, self.down).into_iter().enumerate().zip(out.chunks_exact_mut(SIDE)) {
            let pixels = &framed.row(by * STEP + y)[bx * STEP..][..SIDE];
            for ((out, &pixel), &column) in out.iter_mut().zip(pixels).zip(&columns) {
                *out = weigh(pixel.real() - base, line, column);
            }
        }
    }

    /// Ce que pèsent les 32 lignes du bloc de rang `b` parmi `count`, ou ses 32 colonnes.
    fn weights(&self, b: usize, count: usize) -> [Weight; SIDE] {
        std::array::from_fn(|i| match i {
            0..OVERLAP => Weight { value: self.window.rise[i], rim: b == 0 },
            STEP.. => Weight { value: self.window.fall[i - STEP], rim: b == count - 1 },
            _ => Weight { value: 1.0, rim: false },
        })
    }

    /// Refait le plan à partir des ondes de ses blocs, qui ne servent plus ensuite.
    pub(super) fn join<P: Pixel>(&self, mut spectra: Vec<Complex>, base: i32) -> Plane<P> {
        // La transformée aller et retour multiplie les pixels par leur nombre.
        const SCALE: f32 = 1.0 / PIXELS as f32;
        let mut pixels = filled(self.across * self.down * PIXELS, 0f32);
        for (waves, out) in spectra.chunks_exact_mut(WAVES).zip(pixels.chunks_exact_mut(PIXELS)) {
            Dft32::c2r(waves, out);
        }

        let depth = P::depth(self.depth);
        let pixel = |v: f32| P::bounded(truncate(v).saturating_add(base), depth);
        let (mut here, mut above) = (vec![0f32; self.w], vec![0f32; self.w]);
        Plane::from_rows(self.w, self.h, |y, out| {
            // Le plan commence avec la deuxième rangée de blocs.
            let (by, line) = (y / STEP + 1, y % STEP);
            self.join_line(&pixels, by, line, &mut here);
            if line < OVERLAP {
                self.join_line(&pixels, by - 1, STEP + line, &mut above);
                let (fall, rise) = (self.window.fall[line] * SCALE, self.window.rise[line] * SCALE);
                for ((out, above), here) in out.iter_mut().zip(&above).zip(&here) {
                    *out = pixel(above * fall + here * rise);
                }
            } else {
                for (out, here) in out.iter_mut().zip(&here) {
                    *out = pixel(here * SCALE);
                }
            }
        })
    }

    /// Une ligne de la rangée `by` de blocs, où chacun se fond dans le suivant.
    fn join_line(&self, pixels: &[f32], by: usize, line: usize, out: &mut [f32]) {
        let row = |bx: usize| &pixels[((by * self.across + bx) * SIDE + line) * SIDE..][..SIDE];
        for (bx, out) in out.chunks_mut(STEP).enumerate() {
            let (left, here) = (row(bx), row(bx + 1));
            out.copy_from_slice(&here[..out.len()]);
            for (x, out) in out.iter_mut().take(OVERLAP).enumerate() {
                *out = left[STEP + x] * self.window.fall[x] + here[x] * self.window.rise[x];
            }
        }
    }
}

/// Ce que pèse une ligne d'un bloc, ou une colonne. `rim` est vrai au pourtour, là où nul autre bloc ne
/// la recouvre.
#[derive(Clone, Copy)]
struct Weight {
    value: f32,
    rim: bool,
}

/// Un pixel pesé par sa ligne et par sa colonne. FFT3DFilter ne multiplie pas les trois facteurs dans
/// le même ordre au pourtour qu'ailleurs, et d'un ordre à l'autre le dernier chiffre change.
#[inline(always)]
fn weigh(pixel: f32, line: Weight, column: Weight) -> f32 {
    match (line.rim, column.rim) {
        (true, true) => column.value * line.value * pixel,
        (true, false) => pixel * line.value * column.value,
        (false, _) => pixel * column.value * line.value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// Un plan décomposé, puis refait, revient à lui-même. FFT3DFilter n'arrondit pas, il tronque : un
    /// pixel qui revient un cheveu trop bas perd un niveau.
    #[test]
    fn a_plane_survives_the_journey() {
        a_plane_survives_the_journey_on::<u8>(8);
        a_plane_survives_the_journey_on::<u16>(16);
    }

    fn a_plane_survives_the_journey_on<P: Pixel>(bits: u32) {
        let (mut rng, depth) = (Lcg(11), Depth::new(bits).unwrap());
        for (w, h, base) in [(23, 40, 0), (54, 32, depth.neutral()), (97, 61, 0)] {
            let plane = Plane::from_rows(w, h, |_, row| row.fill_with(|| P::new(rng.bits(bits))));
            let blocks = Blocks::new(w, h, depth);
            let back: Plane<P> = blocks.join(blocks.spectra(&plane, base), base);
            let near = |(a, b): (&P, &P)| a.abs_diff(*b) <= P::new(1);
            assert!(plane.data.iter().zip(back.data.iter()).all(near), "{w} x {h}, {bits} bits");
        }
    }
}
