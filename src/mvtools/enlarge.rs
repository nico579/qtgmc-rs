//! Agrandir une image qui n'a qu'une valeur par bloc (SimpleResize.cpp).
//!
//! Les vecteurs et leurs SAD valent pour des blocs entiers. Pour en tirer un masque, ou un mouvement
//! pour chaque pixel, on les agrandit à la taille de l'image par une interpolation bilinéaire, en
//! hauteur puis en largeur, en entiers et avec des poids sur 14 bits.

/// Agrandit `src`, une image de `sw` x `sh` valeurs, à `dw` x `dh`, et donne chaque valeur à `put`,
/// avec sa place : `put(x, y, valeur)`.
pub(super) fn enlarge<T: Copy + Into<i32>>(
    src: &[T],
    (sw, sh): (usize, usize),
    (dw, dh): (usize, usize),
    mut put: impl FnMut(usize, usize, i32),
) {
    let (columns, rows) = (places(dw, sw), places(dh, sh));
    let mix = |a: i32, b: i32, weight: i32| (a * (16384 - weight) + b * weight + 8192) >> 14;
    let mut line = vec![0; sw];
    for (y, row) in rows.iter().enumerate() {
        let (above, below) = (&src[row.first * sw..], &src[row.second * sw..]);
        for ((v, &a), &b) in line.iter_mut().zip(above).zip(below) {
            *v = mix(a.into(), b.into(), row.weight);
        }
        for (x, column) in columns.iter().enumerate() {
            put(x, y, mix(line[column.first], line[column.second], column.weight));
        }
    }
}

/// Entre quelles valeurs tombe un pixel agrandi, et le poids de la seconde, sur 2^14.
struct Place {
    first: usize,
    second: usize,
    weight: i32,
}

/// La place de chacun des `out` pixels parmi `inp` valeurs (InitTables). Le calcul est en simple
/// précision, comme l'original, et la troncature du poids en dépend.
fn places(out: usize, inp: usize) -> Vec<Place> {
    let last = inp - 1;
    let place = |i: usize| {
        let position = (i as f32 + 0.5) * inp as f32 / out as f32;
        // Le centre de la première valeur est à 0,5, celui de la dernière à inp - 0,5.
        if position <= 0.5 {
            return Place { first: 0, second: last.min(1), weight: 0 };
        }
        if position >= inp as f32 - 0.5 {
            return Place { first: last.saturating_sub(1), second: last, weight: 1 << 14 };
        }
        let first = (position - 0.5) as usize;
        let weight = position - 0.5 - first as f32;
        Place { first, second: last.min(first + 1), weight: (weight * 16384.0) as i32 }
    };
    (0..out).map(place).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trois valeurs agrandies quatre fois : les bords se prolongent, et le milieu monte par
    /// quarts, en partant des centres. Une seule valeur remplit tout.
    #[test]
    fn values_spread_between_their_centres() {
        let widened = |src: &[u8], out: usize| {
            let mut line = vec![0; out];
            enlarge(src, (src.len(), 1), (out, 1), |x, _, v| line[x] = v);
            line
        };
        assert_eq!(widened(&[0, 80, 160], 12), [0, 0, 10, 30, 50, 70, 90, 110, 130, 150, 160, 160]);
        assert_eq!(widened(&[7], 5), [7; 5]);
    }
}
