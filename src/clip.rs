//! Les clips : ne calculer que ce qu'on demande.
//!
//! Un clip n'est pas une suite d'images, mais une façon de les calculer, une par une, dans l'ordre
//! qu'on voudra. Poser un filtre sur un clip ne calcule donc rien. C'est quand on demande une image au
//! dernier clip qu'il demande les siennes au précédent, et ainsi de suite jusqu'au fichier. Les étapes
//! s'écrivent alors dans l'ordre où on les pense, et rien ne se calcule qui ne serve : c'est le modèle
//! de VapourSynth, réduit à l'essentiel.
//!
//! - `node` : une étape, qui calcule à la demande et garde ce qu'on lui redemandera ;
//! - `uses` : combien de fois on le lui redemandera ;
//! - `render` : plusieurs images à la fois, remises dans l'ordre ;
//! - `profile` : où passe le temps.

mod node;
pub mod profile;
mod render;
mod uses;

pub use node::{Node, Source, Stored, keeping, node};
pub use render::{affordable_requests, render_jobs, usual_requests};
pub use uses::Uses;

use crate::pixel::{Depth, Pixel};
use crate::plane::{Frame, Plane};
use std::sync::Arc;

/// La forme des images d'un clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub w: usize,
    pub h: usize,
    /// La chroma est 2^ssx fois plus étroite que la luma, et 2^ssy fois plus basse.
    pub ssx: u32,
    pub ssy: u32,
    /// Un plan (gris), ou trois (Y, U, V).
    pub planes: usize,
    pub depth: Depth,
}

impl Format {
    /// La largeur et la hauteur du plan `i`.
    pub fn plane_dims(&self, i: usize) -> (usize, usize) {
        if i == 0 { (self.w, self.h) } else { (self.w >> self.ssx, self.h >> self.ssy) }
    }

    /// Combien d'octets pèse une image.
    pub fn bytes(&self) -> u64 {
        let pixels = |(w, h)| w as u64 * h as u64;
        (0..self.planes).map(|i| pixels(self.plane_dims(i))).sum::<u64>() * self.depth.bytes() as u64
    }

    pub fn is_gray(&self) -> bool {
        self.planes == 1
    }

    pub fn with_size(&self, w: usize, h: usize) -> Format {
        Format { w, h, ..*self }
    }

    /// Une image dont tous les pixels valent `value`.
    pub fn blank<P: Pixel>(&self, value: P) -> Frame<P> {
        let plane = |(w, h)| Plane::filled(w, h, value);
        Frame { planes: (0..self.planes).map(|i| plane(self.plane_dims(i))).collect() }
    }
}

/// Tous les plans d'un format, ou la seule luma.
pub fn planes_of(fmt: &Format, all: bool) -> Vec<usize> {
    (0..if all { fmt.planes } else { 1 }).collect()
}

/// Une cadence multipliée par `mul` et divisée par `div`, puis réduite, comme dans VapourSynth : la
/// moitié de 25/1 est 25/2, et le double de celle-ci 25/1, non 50/2.
pub fn scale_fps(fps: (u64, u64), mul: u64, div: u64) -> (u64, u64) {
    let (num, den) = (fps.0 * mul, fps.1 * div);
    let (mut common, mut rest) = (num, den);
    while rest != 0 {
        (common, rest) = (rest, common % rest);
    }
    // Leur plus grand diviseur commun n'est nul que s'ils le sont tous deux : autant les laisser.
    let common = common.max(1);
    (num / common, den / common)
}

/// Des images, calculées à la demande : leur forme, leur cadence, et l'étape qui les produit.
#[derive(Clone)]
pub struct Clip<P = u8> {
    pub fmt: Format,
    pub fps: (u64, u64),
    pub node: Node<Frame<P>>,
}

impl<P: Pixel> Clip<P> {
    /// Un clip de `len` images, que `f` calcule d'après leur rang.
    #[track_caller]
    pub fn new(
        fmt: Format,
        fps: (u64, u64),
        len: usize,
        f: impl Fn(usize) -> Frame<P> + Send + Sync + 'static,
    ) -> Self {
        Clip { fmt, fps, node: node(len, f) }
    }

    /// Des images déjà en mémoire.
    pub fn from_shared(fmt: Format, fps: (u64, u64), frames: Vec<Arc<Frame<P>>>) -> Self {
        Clip { fmt, fps, node: Arc::new(Stored(frames)) }
    }

    #[cfg(test)]
    pub fn from_frames(fmt: Format, fps: (u64, u64), frames: Vec<Frame<P>>) -> Self {
        Clip::from_shared(fmt, fps, frames.into_iter().map(Arc::new).collect())
    }

    pub fn len(&self) -> usize {
        self.node.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// L'image de rang `n`, ou la dernière au-delà de la fin.
    pub fn get(&self, n: usize) -> Arc<Frame<P>> {
        self.node.get(n)
    }

    /// La même, ou la première avant le début : ce que lit au bord un filtre qui regarde les images
    /// voisines.
    pub fn get_clamped(&self, n: isize) -> Arc<Frame<P>> {
        self.get(n.max(0) as usize)
    }

    /// Les `n` premières images.
    pub fn first(&self, n: usize) -> Self {
        let src = self.clone();
        Clip::new(self.fmt, self.fps, n, move |i| (*src.get(i)).clone())
    }

    /// Chaque image, transformée par `f`.
    #[track_caller]
    pub fn map(&self, f: impl Fn(&Frame<P>) -> Frame<P> + Send + Sync + 'static) -> Self {
        let src = self.clone();
        Clip::new(self.fmt, self.fps, self.len(), move |n| f(&src.get(n)))
    }

    /// Une image par trame, au double de la cadence. `f` reçoit le rang de la trame, l'image qui la
    /// tient et la parité de ses lignes, 0 pour celle du haut ; `tff` dit que celle du haut vient la
    /// première.
    #[track_caller]
    pub fn per_field(
        &self,
        tff: bool,
        f: impl Fn(usize, &Frame<P>, usize) -> Frame<P> + Send + Sync + 'static,
    ) -> Self {
        let src = self.clone();
        let first = usize::from(!tff);
        Clip::new(self.fmt, scale_fps(self.fps, 2, 1), 2 * self.len(), move |n| {
            f(n, &src.get(n / 2), (n + first) % 2)
        })
    }

    /// Les images de même rang de deux clips, combinées par `f`. Le résultat a la longueur du premier,
    /// et la dernière image d'un second plus court se répète.
    #[track_caller]
    pub fn zip(&self, b: &Self, f: impl Fn(&Frame<P>, &Frame<P>) -> Frame<P> + Send + Sync + 'static) -> Self {
        let (a, b) = (self.clone(), b.clone());
        Clip::new(self.fmt, self.fps, self.len(), move |n| f(&a.get(n), &b.get(n)))
    }

    /// Les images de même rang de trois clips.
    #[track_caller]
    pub fn zip3(
        &self,
        b: &Self,
        c: &Self,
        f: impl Fn(&Frame<P>, &Frame<P>, &Frame<P>) -> Frame<P> + Send + Sync + 'static,
    ) -> Self {
        let (a, b, c) = (self.clone(), b.clone(), c.clone());
        Clip::new(self.fmt, self.fps, self.len(), move |n| f(&a.get(n), &b.get(n), &c.get(n)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Au-delà de la fin, un clip rend sa dernière image, qu'il la calcule ou qu'il l'ait en mémoire.
    #[test]
    fn beyond_the_end_comes_the_last_frame() {
        let fmt = Format { w: 2, h: 2, ssx: 0, ssy: 0, planes: 1, depth: Depth::EIGHT };
        let computed = Clip::new(fmt, (25, 1), 3, move |n| fmt.blank(n as u8));
        let stored = Clip::from_frames(fmt, (25, 1), (0..3u8).map(|n| fmt.blank(n)).collect());
        for clip in [computed, stored] {
            assert_eq!([0, 2, 3, 7].map(|n| clip.get(n).planes[0].get(0, 0)), [0, 2, 2, 2]);
            assert_eq!([-5, 1, 9].map(|n| clip.get_clamped(n).planes[0].get(0, 0)), [0, 1, 2]);
        }
    }

    #[test]
    fn frame_rates_are_reduced() {
        assert_eq!(scale_fps((25, 1), 1, 2), (25, 2));
        assert_eq!(scale_fps((25, 2), 2, 1), (25, 1));
        assert_eq!(scale_fps((25, 1), 2, 1), (50, 1));
        assert_eq!(scale_fps((50, 1), 1, 2), (25, 1));
        assert_eq!(scale_fps((30000, 1001), 2, 1), (60000, 1001));
        assert_eq!(scale_fps((0, 0), 2, 1), (0, 0));
    }
}
