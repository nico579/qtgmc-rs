//! Compléter une trame en une image entière : havsfunc.Bob, soit fmtc.resample(scalev=2,
//! kernel='bicubic', a1=0, a2=c, interlaced=1).
//!
//! Les lignes relevées passent telles quelles. Celles qui manquent se devinent d'après les quatre
//! lignes de la trame les plus proches, deux au-dessus et deux au-dessous, par une courbe de la
//! famille de Mitchell et Netravali (1988).

use crate::pixel::{Depth, Pixel, Wide};
use crate::plane::{Plane, nearest};
use crate::simd::multiversion;

/// La trame de `frame` dont les lignes ont la parité `parity`, complétée.
///
/// `c` règle la courbe. Avec 0,5, une ligne qui manque vaut (-1, 9, 9, -1) seizièmes de ses quatre
/// voisines ; avec 1, plus nerveuse, (-2, 10, 10, -2).
pub fn bob_field<P: Pixel>(frame: &Plane<P>, parity: usize, c: f64, depth: Depth) -> Plane<P> {
    let rows = (frame.h - parity).div_ceil(2);
    // Au bord, la dernière ligne de la trame se répète.
    let row = |k: isize| frame.row(2 * nearest(k, rows) + parity);
    let overshoot = (2.0 * c) as i32;
    Plane::from_rows(frame.w, frame.h, |y, out| {
        if y % 2 == parity {
            return out.copy_from_slice(frame.row(y));
        }
        // La ligne manque entre les lignes k et k + 1 de la trame.
        let k = (y as isize - 1 - parity as isize).div_euclid(2);
        missing_row([row(k - 1), row(k), row(k + 1), row(k + 2)], overshoot, out, depth);
    })
}

multiversion! {
    fn missing_row<P: Pixel>(rows: [&[P]; 4], overshoot: i32, out: &mut [P], depth: Depth) {
        let [above2, above, below, below2] = rows.map(|r| &r[..out.len()]);
        for (x, o) in out.iter_mut().enumerate() {
            let near = above[x].wide() + below[x].wide();
            let far = above2[x].wide() + below2[x].wide();
            *o = missing_pixel(near, far, overshoot, depth);
        }
    }
}

/// Un pixel qui manque, d'après la somme des deux plus proches et celle des deux plus lointains :
/// la moyenne des proches, et un peu de ce qui les sépare des lointains, compté en seizièmes.
///
/// fmtconv arrondit deux fois, sur 16 bits, puis à la profondeur de la vidéo. Comme il n'a affaire
/// qu'à des seizièmes, un seul arrondi dit la même chose jusqu'à 12 bits. De 13 à 15, le premier
/// arrondi pousse le second vers le haut, et `push` fait de même ; sur 16, il n'y en a qu'un.
#[inline(always)]
fn missing_pixel<P: Pixel>(near: P::Wide, far: P::Wide, overshoot: i32, depth: Depth) -> P {
    let bits = P::depth(depth).bits();
    let push = if bits < 16 { 8 >> (16 - bits) } else { 0 };
    let sixteenths = (near << 3) + (near - far) * P::Wide::new(overshoot);
    P::bounded((sixteenths + P::Wide::new(8 + push)) >> 4, depth)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// Ce que rend fmtconv (Scaler::process_plane_int, puis Dither::process_seg_common), pour les
    /// mêmes sommes : les coefficients en 4096es, le retour à 16 bits, borné, puis à `bits`.
    fn fmtconv(near: i64, far: i64, c: f64, bits: u32) -> i64 {
        let (one, two) = (((0.5 + c / 8.0) * 4096.0) as i64, (-c / 8.0 * 4096.0) as i64);
        let drop = 16 - bits;
        let on_16_bits = (((near * one + far * two) << drop) + 2048) >> 12;
        let half = (1 << drop) >> 1;
        ((on_16_bits.clamp(0, 65535) + half) >> drop).min((1 << bits) - 1)
    }

    /// Le calcul de fmtconv, pour toutes les sommes que peuvent faire les deux paires de pixels.
    #[test]
    fn integers_match_fmtconv() {
        for (c, overshoot) in [(0.5, 1), (1.0, 2)] {
            for near in 0..=510i16 {
                for far in 0..=510i16 {
                    let want = fmtconv(near.into(), far.into(), c, 8);
                    let got: u8 = missing_pixel(near, far, overshoot, Depth::EIGHT);
                    assert_eq!(i64::from(got), want, "c {c}, {near} et {far}");
                }
            }
        }
        // Au-delà, des sommes quelconques, et tous les seizièmes d'un même pixel.
        let mut draws = Lcg(4);
        for bits in 9..=16 {
            let depth = Depth::new(bits).unwrap();
            let most = 2 * u64::from(depth.peak() as u32);
            let any = (0..20_000).map(|_| (draws.below(most + 1), draws.below(most + 1)));
            let few = (0..64u64).flat_map(|near| (0..64).map(move |far| (most / 2 + near, most / 2 + far)));
            for (near, far) in any.collect::<Vec<_>>().into_iter().chain(few) {
                for (c, overshoot) in [(0.5, 1), (1.0, 2)] {
                    let want = fmtconv(near as i64, far as i64, c, bits);
                    let got: u16 = missing_pixel(near as i32, far as i32, overshoot, depth);
                    assert_eq!(i64::from(got), want, "c {c}, {near} et {far} sur {bits} bits");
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
                let bob = bob_field(&frame, parity, c, Depth::EIGHT);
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
                        let (near, far) = (at(-1, x) + at(0, x), at(-2, x) + at(1, x));
                        let want: u8 = missing_pixel(near, far, overshoot, Depth::EIGHT);
                        assert_eq!(bob.get(x, y), want, "({x}, {y}) sur {h} lignes, parité {parity}");
                    }
                }
            }
        }
    }
}
