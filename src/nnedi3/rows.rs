//! Les lignes relevées autour d'une ligne absente, en virgule flottante.
//!
//! Le prédicteur en lit jusqu'à six, trois au-dessus et trois au-dessous ; le trieur et la courbe, les
//! quatre du milieu. D'une ligne absente à la suivante, une seule change : six lignes en anneau
//! suffisent, où celle qui entre prend la place de celle qui sort. Elles tiennent ainsi dans le cache
//! L1, d'où la trame entière déborderait.
//!
//! Les fenêtres débordent aussi de l'image. Chaque ligne se prolonge de MARGIN colonnes de chaque
//! côté, où le pixel du bord se répète ; et au-delà de la première ligne ou de la dernière, on relit
//! celle-là.

use super::aligned::Aligned;
use crate::pixel::Pixel;
use crate::plane::{Plane, nearest};
use crate::simd::multiversion;

/// Le pixel x d'une ligne est à la place MARGIN + x.
pub const MARGIN: usize = 32;

pub struct Rows<'a, P> {
    src: &'a Plane<P>,
    /// La parité des lignes relevées dans l'image.
    parity: usize,
    pitch: usize,
    ring: Aligned,
}

impl<'a, P: Pixel> Rows<'a, P> {
    pub fn new(src: &'a Plane<P>, parity: usize) -> Rows<'a, P> {
        let pitch = (src.w + 2 * MARGIN).next_multiple_of(16);
        let mut rows = Rows { src, parity, pitch, ring: Aligned::zeros(6 * pitch) };
        (0..5).for_each(|i| rows.load(i));
        rows
    }

    /// Les six lignes relevées autour de la ligne absente `k`, de haut en bas. Les lignes absentes se
    /// demandent dans l'ordre, à partir de zéro.
    #[inline(always)]
    pub fn around(&mut self, k: usize) -> [&[f32]; 6] {
        self.load(k + 5);
        std::array::from_fn(|i| &self.ring[(k + i) % 6 * self.pitch..][..self.pitch])
    }

    /// Fait entrer la ligne `i` du défilé, où la ligne absente `k` a les lignes k à k + 5.
    #[inline(always)]
    fn load(&mut self, i: usize) {
        let line = nearest(i as isize - 2 - self.parity as isize, self.src.h / 2);
        let to = &mut self.ring[i % 6 * self.pitch..][..self.pitch];
        extended(self.src.row(2 * line + self.parity), to);
    }
}

multiversion! {
    /// Une ligne de l'image, prolongée des deux côtés.
    fn extended<P: Pixel>(from: &[P], to: &mut [f32]) {
        let (left, right) = to.split_at_mut(MARGIN);
        let (middle, right) = right.split_at_mut(from.len());
        left.fill(from[0].real());
        for (t, &v) in middle.iter_mut().zip(from) {
            *t = v.real();
        }
        right.fill(from[from.len() - 1].real());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une image dont chaque pixel dit sa ligne. La ligne absente 1 est entre les lignes relevées 1 et
    /// 2 de la trame du haut, 0 et 1 de celle du bas.
    #[test]
    fn each_missing_line_has_its_neighbours() {
        let src = Plane::from_rows(3, 12, |y, row| row.fill(y as u8));
        let lines = |rows: &mut Rows<u8>, k: usize| rows.around(k).map(|r| (r[0], r[MARGIN], r[MARGIN + 3]));
        let all = |v: [u8; 6]| v.map(|v| [f32::from(v); 3].into());
        let mut top = Rows::new(&src, 0);
        assert_eq!(lines(&mut top, 0), all([0, 0, 0, 2, 4, 6]));
        assert_eq!(lines(&mut top, 1), all([0, 0, 2, 4, 6, 8]));
        let mut bottom = Rows::new(&src, 1);
        assert_eq!(lines(&mut bottom, 0), all([1, 1, 1, 1, 3, 5]));
        assert_eq!(lines(&mut bottom, 1), all([1, 1, 1, 3, 5, 7]));
        for k in 2..5 {
            top.around(k);
        }
        assert_eq!(lines(&mut top, 5), all([6, 8, 10, 10, 10, 10]));
    }
}
