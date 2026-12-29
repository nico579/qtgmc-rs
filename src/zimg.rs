//! Réduire une image de moitié, puis la doubler : resize.Bilinear, de zimg 3.0.6.
//!
//! C'est une façon de flouter à peu de frais (SrchClipPP=1). QTGMC réduit l'image, la floute quand
//! elle est petite, et la rend à sa taille. zimg, de sekrit-twc, est la bibliothèque qui redimensionne
//! pour VapourSynth. Elle sait faire bien davantage ; on n'a repris que ces deux opérations.
//!
//! - `chroma` : où se placent les échantillons de chroma, qu'il ne faut pas laisser glisser ;
//! - `filter` : les coefficients, sur 14 bits ;
//! - `passes` : la largeur et la hauteur, une ligne à la fois.

mod chroma;
mod filter;
mod passes;

pub use chroma::ChromaLoc;

use crate::clip::Format;
use crate::pixel::{Depth, Pixel};
use crate::plane::Plane;
use filter::Filter;
use passes::{Sample, Store, height_row, width_row};

/// Le changement de taille d'un plan. Ses coefficients ne dépendent que des tailles : ils servent à
/// toutes les images d'une vidéo.
pub struct Resize {
    width: Filter,
    height: Filter,
    enlarges: bool,
    depth: Depth,
}

impl Resize {
    /// Le plan `plane` d'une vidéo de format `src`, à la taille de `dst`.
    pub fn new(src: &Format, dst: &Format, plane: usize, loc: ChromaLoc) -> Resize {
        let ((sw, sh), (dw, dh)) = (src.plane_dims(plane), dst.plane_dims(plane));
        let ratio = |a: usize, b: usize| a as f64 / b as f64;
        // L'échelle est celle de la luma, pour tous les plans : les couleurs suivent l'image, même
        // quand la moitié d'une largeur ne tombe pas juste.
        let (scale_w, scale_h) = (ratio(dst.w, src.w), ratio(dst.h, src.h));
        let (left, top) = loc.offset(ratio(sw, src.w), ratio(sh, src.h));
        let (new_left, new_top) = loc.offset(ratio(dw, dst.w), ratio(dh, dst.h));
        Resize {
            width: Filter::new(sw, dw, scale_w, new_left / scale_w - left),
            height: Filter::new(sh, dh, scale_h, new_top / scale_h - top),
            enlarges: dst.w > src.w,
            depth: src.depth,
        }
    }

    pub fn apply<P: Pixel>(&self, p: &Plane<P>) -> Plane<P> {
        // zimg prend l'ordre qui coûte le moins : passer d'abord par la plus petite image.
        if self.enlarges {
            self.resize_height(&self.resize_width::<P, i16>(p))
        } else {
            self.resize_width(&self.resize_height::<P, i16>(p))
        }
    }

    fn resize_width<S: Sample, D: Store>(&self, p: &Plane<S>) -> Plane<D> {
        Plane::from_rows(self.width.len(), p.h, |y, out| width_row(&self.width, p.row(y), out, self.depth))
    }

    fn resize_height<S: Sample, D: Store>(&self, p: &Plane<S>) -> Plane<D> {
        Plane::from_rows(p.w, self.height.len(), |y, out| height_row(&self.height, y, p, out, self.depth))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    const LOCS: [ChromaLoc; 6] = [
        ChromaLoc::Left,
        ChromaLoc::Center,
        ChromaLoc::TopLeft,
        ChromaLoc::Top,
        ChromaLoc::BottomLeft,
        ChromaLoc::Bottom,
    ];

    /// Des formats et leur moitié, dont des tailles impaires, qui ne tombent pas juste.
    fn halves(depth: Depth) -> Vec<(Format, Format)> {
        let sizes = [(688, 560), (720, 576), (40, 20), (38, 22), (101, 61), (9, 7), (4, 4)];
        let mut halves = Vec::new();
        for (w, h) in sizes {
            for (ssx, ssy) in [(0, 0), (1, 0), (1, 1)] {
                if w % (2 << ssx) == 0 && h % (2 << ssy) == 0 || (ssx, ssy) == (0, 0) || w == 38 {
                    let full = Format { w, h, ssx, ssy, planes: 3, depth };
                    halves.push((full, full.with_size(w / 2, h / 2)));
                }
            }
        }
        halves
    }

    /// Chaque pixel refait sa somme, en lisant les coefficients tels quels.
    fn definition<P: Pixel>(r: &Resize, p: &Plane<P>) -> Plane<P> {
        fn sum(f: &Filter, i: usize, v: impl Fn(usize) -> i32) -> i32 {
            f.coefs(i).iter().zip(f.left(i)..).map(|(&c, k)| i32::from(c) * v(k)).sum()
        }
        let (w, h) = (r.width.len(), r.height.len());
        let pixel = |x, y| p.get(x, y).centred();
        let white = if size_of::<P>() == 1 { 32767 } else { r.depth.peak() - 32768 };
        if r.enlarges {
            let first = Plane::from_rows(w, p.h, |y, out| {
                let sum = |x| sum(&r.width, x, |k| pixel(k, y));
                out.iter_mut().enumerate().for_each(|(x, o)| *o = i16::store(sum(x), white));
            });
            Plane::from_rows(w, h, |y, out| {
                let sum = |x| sum(&r.height, y, |k| i32::from(first.get(x, k)));
                out.iter_mut().enumerate().for_each(|(x, o)| *o = <P as Store>::store(sum(x), white));
            })
        } else {
            let first = Plane::from_rows(p.w, h, |y, out| {
                let sum = |x| sum(&r.height, y, |k| pixel(x, k));
                out.iter_mut().enumerate().for_each(|(x, o)| *o = i16::store(sum(x), white));
            });
            Plane::from_rows(w, h, |y, out| {
                let sum = |x| sum(&r.width, x, |k| i32::from(first.get(k, y)));
                out.iter_mut().enumerate().for_each(|(x, o)| *o = <P as Store>::store(sum(x), white));
            })
        }
    }

    /// Dans les deux sens, pour la luma et la chroma de chaque format, à chaque emplacement.
    #[test]
    fn resize_matches_its_definition() {
        resize_matches_its_definition_on::<u8>(8);
        resize_matches_its_definition_on::<u16>(10);
        resize_matches_its_definition_on::<u16>(16);
    }

    fn resize_matches_its_definition_on<P: Pixel>(bits: u32) {
        let mut draws = Lcg(6);
        for (full, half) in halves(Depth::new(bits).unwrap()) {
            for (from, to) in [(full, half), (half, full)] {
                for (plane, loc) in [(0, ChromaLoc::Left)].into_iter().chain(LOCS.map(|loc| (1, loc))) {
                    let (w, h) = from.plane_dims(plane);
                    let p = Plane::from_rows(w, h, |_, row| row.fill_with(|| P::new(draws.below(1 << bits) as i32)));
                    let r = Resize::new(&from, &to, plane, loc);
                    assert!(r.apply(&p) == definition(&r, &p), "{from:?} vers {to:?}, plan {plane}, {loc:?}");
                }
            }
        }
    }

    /// Une image unie le reste.
    #[test]
    fn flat_images_stay_flat() {
        flat_images_stay_flat_on(8, 77u8);
        flat_images_stay_flat_on(10, 777u16);
        flat_images_stay_flat_on(16, 65_535u16);
    }

    fn flat_images_stay_flat_on<P: Pixel>(bits: u32, value: P) {
        for (full, half) in halves(Depth::new(bits).unwrap()) {
            for (from, to) in [(full, half), (half, full)] {
                let (w, h) = from.plane_dims(1);
                let r = Resize::new(&from, &to, 1, ChromaLoc::Left).apply(&Plane::filled(w, h, value));
                assert!(r.data.iter().all(|&v| v == value), "{from:?} vers {to:?}");
            }
        }
    }
}
