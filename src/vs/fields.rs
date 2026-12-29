//! Les trames et les lignes : séparer, tisser, ajouter des lignes au bord, en retirer.

use crate::pixel::Pixel;
use crate::plane::{Plane, mirrored};

/// Une trame d'une image (std.SeparateFields) : ses lignes paires si `parity` vaut 0, c'est la
/// trame du haut ; ses lignes impaires s'il vaut 1.
pub fn field<P: Pixel>(p: &Plane<P>, parity: usize) -> Plane<P> {
    Plane::from_rows(p.w, p.h / 2, |y, out| out.copy_from_slice(p.row(2 * y + parity)))
}

/// Deux trames tissées en une image (std.DoubleWeave, puis SelectEvery(2, 0)) : `even` donne les
/// lignes paires, `odd` les impaires.
pub fn weave<P: Pixel>(even: &Plane<P>, odd: &Plane<P>) -> Plane<P> {
    Plane::from_rows(even.w, even.h + odd.h, |y, out| {
        out.copy_from_slice(if y % 2 == 0 { even.row(y / 2) } else { odd.row(y / 2) })
    })
}

/// `n` lignes de plus en haut et en bas, reflets de celles du bord : resize.Point(src_top=-n,
/// src_height=h + 2n), dont le filtre recopie sans arrondir.
pub fn pad_rows<P: Pixel>(p: &Plane<P>, n: usize) -> Plane<P> {
    Plane::from_rows(p.w, p.h + 2 * n, |y, out| {
        out.copy_from_slice(p.row(mirrored(y as isize - n as isize, p.h)));
    })
}

/// La même chose sur une image que son en-tête dit entrelacée (_FieldBased) : zimg agrandit alors
/// chaque trame à part, qui reflète ses propres lignes.
pub fn pad_rows_by_field<P: Pixel>(p: &Plane<P>, n: usize) -> Plane<P> {
    weave(&pad_rows(&field(p, 0), n / 2), &pad_rows(&field(p, 1), n / 2))
}

/// `n` lignes de moins en haut et en bas : std.Crop(top=n, bottom=n).
pub fn crop_rows<P: Pixel>(p: &Plane<P>, n: usize) -> Plane<P> {
    Plane::from_rows(p.w, p.h - 2 * n, |r, out| out.copy_from_slice(p.row(r + n)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une image de 6 lignes, toutes différentes.
    fn six_rows() -> Plane {
        Plane::from_rows(7, 6, |y, r| {
            for (x, v) in r.iter_mut().enumerate() {
                *v = ((x * 37 + y * 91) % 251) as u8;
            }
        })
    }

    #[test]
    fn fields_weave_back() {
        let p = six_rows();
        assert_eq!(weave(&field(&p, 0), &field(&p, 1)), p);
    }

    /// Les lignes ajoutées sont des reflets, et `crop_rows` les ôte.
    #[test]
    fn padding_mirrors_the_edges() {
        let p = six_rows();
        let padded = pad_rows(&p, 4);
        assert_eq!(padded.h, 14);
        for (r, src) in [(0, 3), (3, 0), (4, 0), (9, 5), (10, 5), (13, 2)] {
            assert_eq!(padded.row(r), p.row(src), "ligne {r}");
        }
        assert_eq!(crop_rows(&padded, 4), p);
        // Par trames : au-dessus de la ligne 0 vient la ligne 1, de l'autre trame, puis la ligne 2
        // et la ligne 3.
        let padded = pad_rows_by_field(&p, 4);
        for (r, src) in [(0, 2), (1, 3), (2, 0), (3, 1), (4, 0), (9, 5), (10, 4), (11, 5), (12, 2), (13, 3)] {
            assert_eq!(padded.row(r), p.row(src), "ligne {r}, par trames");
        }
        assert_eq!(crop_rows(&padded, 4), p);
    }
}
