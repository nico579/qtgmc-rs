//! Les plans et les images.
//!
//! Une image en couleur se compose de trois plans : la luma (Y), qui dit la lumière, et deux plans de
//! chroma (U et V), qui disent la couleur et sont souvent plus petits. Ses pixels sont le plus souvent
//! des octets, parfois davantage (`pixel`), et quelques calculs intermédiaires en demandent d'autres
//! encore, d'où le type `T`.
//!
//! Un plan se calcule d'un trait, sur un seul fil. Ce sont les images qu'on calcule à plusieurs (voir
//! `clip`), comme dans VapourSynth.

use crate::pixel::Pixel;
use crate::pool::{Pixels, Pooled};
use crate::simd::multiversion;
use std::sync::Arc;

/// Un plan, ses pixels rangés ligne après ligne.
///
/// Toutes les images qui reprennent un plan tel quel se partagent ses pixels : le cloner ne copie
/// rien, et une étape qui ne traite que la luma rend la chroma sans y toucher.
#[derive(Clone, Debug, PartialEq)]
pub struct Plane<T = u8> {
    pub w: usize,
    pub h: usize,
    pub data: Arc<Pixels<T>>,
}

impl<T: Copy> Plane<T> {
    #[inline]
    pub fn row(&self, y: usize) -> &[T] {
        &self.data[y * self.w..(y + 1) * self.w]
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> T {
        self.data[y * self.w + x]
    }
}

impl<T: Pooled> Plane<T> {
    pub fn from_vec(w: usize, h: usize, data: Vec<T>) -> Self {
        assert_eq!(data.len(), w * h);
        Self { w, h, data: Arc::new(data.into()) }
    }

    pub fn filled(w: usize, h: usize, value: T) -> Self {
        let mut data = T::pool().room(w * h);
        data.resize(w * h, value);
        Self::from_vec(w, h, data)
    }

    /// Construit un plan ligne par ligne : `f` reçoit la hauteur d'une ligne, et la ligne à remplir.
    ///
    /// Chaque ligne n'est mise à zéro qu'au moment de la calculer, si bien qu'elle est encore dans le
    /// cache du processeur : le faire d'avance pour tout le plan coûtait presque autant qu'un filtre
    /// simple.
    pub fn from_rows(w: usize, h: usize, mut f: impl FnMut(usize, &mut [T])) -> Self {
        let mut data = T::pool().room(w * h);
        // Un plan sans largeur n'a rien à calculer, et `f` ne reçoit jamais de ligne vide.
        if w > 0 {
            for y in 0..h {
                let start = data.len();
                data.resize(start + w, T::default());
                f(y, &mut data[start..]);
            }
        }
        Self::from_vec(w, h, data)
    }

    /// Les pixels, pour y écrire. Si une autre image les partage, ce plan en prend d'abord une copie
    /// à lui, comme getWritePtr dans VapourSynth.
    pub fn data_mut(&mut self) -> &mut [T] {
        &mut *Arc::make_mut(&mut self.data)
    }

    /// Le plan dans un plus grand, de w x h, où il se replie sur ses bords (`folded`). Son premier pixel
    /// y est en (left, top).
    pub(crate) fn framed(&self, (left, top): (usize, usize), (w, h): (usize, usize)) -> Self {
        let from = |i: usize, first: usize, n: usize| folded(i as isize - first as isize, n);
        let columns: Vec<usize> = (0..w).map(|x| from(x, left, self.w)).collect();
        let rows: Vec<usize> = (0..h).map(|y| from(y, top, self.h)).collect();
        self.rearranged(&columns, &rows)
    }

    /// Un plan fait des colonnes et des lignes de celui-ci dont on donne les rangs, dans l'ordre où on les
    /// donne.
    pub(crate) fn rearranged(&self, columns: &[usize], rows: &[usize]) -> Self {
        Self::from_rows(columns.len(), rows.len(), |y, out| {
            let row = self.row(rows[y]);
            for (o, &x) in out.iter_mut().zip(columns) {
                *o = row[x];
            }
        })
    }

    /// Applique `f` à chaque pixel. Cette boucle n'est pas confiée à AVX2 : `f` lit le plus souvent
    /// une table, et les lectures groupées d'AVX2 sont plus lentes que des lectures d'octets.
    pub fn map(&self, f: impl Fn(T) -> T) -> Self {
        Self::from_rows(self.w, self.h, |y, out| {
            for (out, &a) in out.iter_mut().zip(self.row(y)) {
                *out = f(a);
            }
        })
    }

    /// Combine deux plans de même taille, pixel par pixel.
    pub fn zip(&self, b: &Self, f: impl Fn(T, T) -> T) -> Self {
        assert_eq!((self.w, self.h), (b.w, b.h));
        Self::from_rows(self.w, self.h, |y, out| zip_row(self.row(y), b.row(y), out, &f))
    }

    /// Combine trois plans de même taille, pixel par pixel.
    pub fn zip3(&self, b: &Self, c: &Self, f: impl Fn(T, T, T) -> T) -> Self {
        assert_eq!((self.w, self.h), (b.w, b.h));
        assert_eq!((self.w, self.h), (c.w, c.h));
        Self::from_rows(self.w, self.h, |y, out| zip3_row(self.row(y), b.row(y), c.row(y), out, &f))
    }
}

impl<P: Pixel> Plane<P> {
    /// Chaque pixel remplacé par ce qu'en dit la table (`Pixel::table`).
    pub fn look_up(&self, table: &[P]) -> Self {
        // La longueur que voit le compilateur le dispense de la vérifier à chaque pixel.
        let table = &table[..P::VALUES];
        self.map(|v| table[v.int() as usize])
    }
}

multiversion! {
    fn zip_row<T: Copy>(a: &[T], b: &[T], out: &mut [T], f: &impl Fn(T, T) -> T) {
        for ((out, &a), &b) in out.iter_mut().zip(a).zip(b) {
            *out = f(a, b);
        }
    }
}

multiversion! {
    fn zip3_row<T: Copy>(a: &[T], b: &[T], c: &[T], out: &mut [T], f: &impl Fn(T, T, T) -> T) {
        for (((out, &a), &b), &c) in out.iter_mut().zip(a).zip(b).zip(c) {
            *out = f(a, b, c);
        }
    }
}

/// Une image : un plan si elle est en gris, trois si elle est en couleur.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame<P = u8> {
    pub planes: Vec<Plane<P>>,
}

impl<P: Pixel> Frame<P> {
    /// L'image des plans que rend `f`, qui reçoit chaque plan avec son rang.
    pub fn map_planes(&self, f: impl Fn(usize, &Plane<P>) -> Plane<P>) -> Frame<P> {
        Frame { planes: self.planes.iter().enumerate().map(|(i, p)| f(i, p)).collect() }
    }
}

/// La ligne la plus proche de `i` parmi `n`, ou la colonne : au-delà du bord, la dernière se répète.
#[inline]
pub(crate) fn nearest(i: isize, n: usize) -> usize {
    i.clamp(0, n as isize - 1) as usize
}

/// Au-delà du bord, l'image se reflète : la ligne -1 est la ligne 0, la ligne -2 la ligne 1, et de
/// même après la dernière.
#[inline]
pub(crate) fn mirrored(i: isize, n: usize) -> usize {
    let last = n as isize - 1;
    nearest(if i < 0 { -1 - i } else if i > last { 2 * last + 1 - i } else { i }, n)
}

/// L'autre reflet, où le bord ne se répète pas : la ligne -1 est la ligne 1. L'image se replie sur son
/// bord comme une feuille, et sur le bord opposé s'il y a encore à remplir.
#[inline]
pub(crate) fn folded(i: isize, n: usize) -> usize {
    let last = n as isize - 1;
    let i = i.rem_euclid((2 * last).max(1));
    (if i > last { 2 * last - i } else { i }) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planes_are_shared_until_written() {
        let a = Plane::from_vec(3, 2, vec![1u8, 2, 3, 4, 5, 6]);
        let mut b = a.clone();
        assert!(Arc::ptr_eq(&a.data, &b.data));
        b.data_mut()[4] = 50;
        assert_eq!((a.row(1), b.row(1)), (&[4, 5, 6][..], &[4, 50, 6][..]));
        // Seul à tenir ses pixels, un plan s'écrit sur place.
        let before = b.data.as_ptr();
        b.data_mut()[0] = 10;
        assert_eq!(b.data.as_ptr(), before);
        assert_eq!((a.get(0, 0), b.get(0, 0)), (1, 10));
    }

    #[test]
    fn a_frame_does_not_repeat_the_edge() {
        let plane = Plane::from_vec(3, 2, vec![0, 1, 2, 10, 11, 12]);
        let framed = plane.framed((2, 2), (7, 6));
        let (first, second) = ([2, 1, 0, 1, 2, 1, 0], [12, 11, 10, 11, 12, 11, 10]);
        let lines: Vec<&[u8]> = (0..6).map(|y| framed.row(y)).collect();
        assert_eq!(lines, [first, second, first, second, first, second]);
    }

    #[test]
    fn an_image_folds_on_both_edges() {
        let lines: Vec<usize> = (-8..9).map(|i| folded(i, 4)).collect();
        assert_eq!(lines, [2, 1, 0, 1, 2, 3, 2, 1, 0, 1, 2, 3, 2, 1, 0, 1, 2]);
        assert!((-3..4).all(|i| folded(2 * i + 1, 2) == 1 && folded(i, 1) == 0));
    }
}
