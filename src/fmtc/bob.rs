//! Compléter une trame en une image entière : havsfunc.Bob, soit fmtc.resample(scalev=2,
//! kernel='bicubic', a1=0, a2=c, interlaced=1).
//!
//! Les lignes relevées passent telles quelles. Celles qui manquent se devinent d'après les quatre
//! lignes de la trame les plus proches, deux au-dessus et deux au-dessous, par une courbe de la
//! famille de Mitchell et Netravali (1988).

use crate::plane::{Plane, nearest};
use crate::simd::multiversion;

/// La trame de `frame` dont les lignes ont la parité `parity`, complétée.
///
/// `c` règle la courbe. Avec 0,5, une ligne qui manque vaut (-1, 9, 9, -1) seizièmes de ses quatre
/// voisines ; avec 1, plus nerveuse, (-2, 10, 10, -2).
pub fn bob_field(frame: &Plane, parity: usize, c: f64) -> Plane {
    let rows = (frame.h - parity).div_ceil(2);
    // Au bord, la dernière ligne de la trame se répète.
    let row = |k: isize| frame.row(2 * nearest(k, rows) + parity);
    let overshoot = (2.0 * c) as i16;
    Plane::from_rows(frame.w, frame.h, |y, out| {
        if y % 2 == parity {
            return out.copy_from_slice(frame.row(y));
        }
        // La ligne manque entre les lignes k et k + 1 de la trame.
        let k = (y as isize - 1 - parity as isize).div_euclid(2);
        missing_row(row(k - 1), row(k), row(k + 1), row(k + 2), overshoot, out);
    })
}

multiversion! {
    fn missing_row(above2: &[u8], above: &[u8], below: &[u8], below2: &[u8], overshoot: i16, out: &mut [u8]) {
        for ((((o, &a), &b), &c), &d) in out.iter_mut().zip(above2).zip(above).zip(below).zip(below2) {
            *o = missing_pixel(i16::from(b) + i16::from(c), i16::from(a) + i16::from(d), overshoot);
        }
    }
}

/// Un pixel qui manque, d'après la somme des deux plus proches et celle des deux plus lointains :
/// la moyenne des proches, et un peu de ce qui les sépare des lointains, compté en seizièmes.
///
/// fmtconv calcule en flottant et arrondit deux fois, sur 16 bits puis sur 8. Comme il n'a affaire
/// qu'à des seizièmes, un seul arrondi en entiers dit la même chose.
#[inline(always)]
fn missing_pixel(near: i16, far: i16, overshoot: i16) -> u8 {
    ((8 * near + overshoot * (near - far) + 8) >> 4).clamp(0, 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// Le calcul de fmtconv, pour toutes les sommes que peuvent faire les deux paires de pixels.
    #[test]
    fn integers_match_fmtconv() {
        for (c, overshoot) in [(0.5f32, 1), (1.0, 2)] {
            for near in 0..=510i16 {
                for far in 0..=510i16 {
                    let exact = (0.5 + c / 8.0) * f32::from(near) - c / 8.0 * f32::from(far);
                    let on_16_bits = (exact * 256.0 + 0.5).floor().clamp(0.0, 65535.0) as u32;
                    let want = ((on_16_bits + 128) >> 8).min(255) as u8;
                    assert_eq!(missing_pixel(near, far, overshoot), want, "c {c}, {near} et {far}");
                }
            }
        }
    }

    /// Les lignes relevées restent, et chaque ligne devinée lit les quatre lignes de la trame qui
    /// l'entourent, la première et la dernière répétées au bord.
    #[test]
    fn missing_rows_read_their_own_field() {
        let mut draws = Lcg(4);
        for h in [2, 4, 6, 10] {
            let frame = Plane::from_rows(37, h, |_, row| row.fill_with(|| draws.byte()));
            for (parity, c, overshoot) in [(0, 0.5, 1), (1, 0.5, 1), (0, 1.0, 2), (1, 1.0, 2)] {
                let bob = bob_field(&frame, parity, c);
                let field: Vec<&[u8]> = (0..h / 2).map(|k| frame.row(2 * k + parity)).collect();
                for y in 0..h {
                    if y % 2 == parity {
                        assert_eq!(bob.row(y), frame.row(y));
                        continue;
                    }
                    // La ligne y est après `k` lignes de la trame.
                    let k = (y + 1 - parity) / 2;
                    let at = |d: isize, x: usize| i16::from(field[nearest(k as isize + d, h / 2)][x]);
                    for x in 0..37 {
                        let want = missing_pixel(at(-1, x) + at(0, x), at(-2, x) + at(1, x), overshoot);
                        assert_eq!(bob.get(x, y), want, "({x}, {y}) sur {h} lignes, parité {parity}");
                    }
                }
            }
        }
    }
}
