//! D'un nombre à virgule à un pixel, avec les arrondis de la référence.
//!
//! Beaucoup de filtres calculent en flottant et rendent des entiers. Tout tient alors au dernier
//! arrondi, qui doit être le leur. C'est partout « au plus proche », et quand un nombre tombe juste
//! au milieu de deux entiers, celui des deux qui est pair : 0,5 donne 0, et 1,5 donne 2.

use crate::pixel::{Depth, Pixel, Wide};

/// 1,5·2^23. Ajouté à un réel de valeur absolue inférieure à 2^22, il place la somme entre 2^23 et
/// 2^24, où deux `f32` consécutifs sont distants de 1 : l'addition arrondit alors à l'entier le
/// plus proche, au pair s'il y a égalité, et cet entier se lit dans les derniers bits de la somme.
const MAGIC: f32 = 12_582_912.0;

/// L'entier le plus proche, au pair s'il y a égalité (celui de cvtps2dq), pour |v| < 2^22.
///
/// `round_ties_even` donne le même résultat, mais sur un x86-64 sans SSE4.1 il devient un appel à
/// `rintf` pour chaque pixel, et la boucle ne se vectorise plus ; ici tout reste en SSE2.
#[inline]
pub fn round_even(v: f32) -> i32 {
    (v + MAGIC).to_bits() as i32 - MAGIC.to_bits() as i32
}

/// Ce qu'écrit std.Expr : le nombre borné entre le noir et le blanc, puis arrondi.
#[inline]
pub fn expr_store<P: Pixel>(v: f32, depth: Depth) -> P {
    P::new(round_even(v.clamp(0.0, P::depth(depth).peak() as f32)))
}

/// s / 2^k arrondi de même, en entiers. std.Convolution divise la somme en flottant avant de
/// l'arrondir ; quand la somme est entière et le diviseur une puissance de deux, cela revient au
/// même.
#[inline]
pub(crate) fn div_pow2_even<W: Wide>(s: W, k: u32) -> W {
    (s + W::new((1 << (k - 1)) - 1) + ((s >> k) & W::new(1))) >> k
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// Les arrondis par la constante magique contre ceux de la bibliothèque, sur tous les
    /// multiples de 1/256 de ]-70 000, 70 000[, milieux compris, et sur des réels quelconques de
    /// ]-2^22, 2^22[.
    #[test]
    fn magic_rounding_matches_std() {
        for i in -70_000 * 256..70_000 * 256 {
            let v = i as f32 / 256.0;
            assert_eq!(round_even(v), v.round_ties_even() as i32, "round_even({v})");
        }
        let mut draws = Lcg(1);
        for _ in 0..1_000_000 {
            let v = ((draws.next() >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) as f32 * 4_194_303.0;
            assert_eq!(round_even(v), v.round_ties_even() as i32, "round_even({v})");
        }
        for v in [f32::NAN, -1.0, 0.0, 255.0, 255.5, 300.0, 127.5, 128.5] {
            let want = v.clamp(0.0, 255.0).round_ties_even() as u8;
            assert_eq!(expr_store::<u8>(v, Depth::EIGHT), want, "expr_store({v})");
        }
        let ten = Depth::new(10).unwrap();
        let stored = [-1.0, 512.5, 1022.5, 1023.4, 5000.0].map(|v| expr_store::<u16>(v, ten));
        assert_eq!(stored, [0, 512, 1022, 1023, 1023]);
    }

    #[test]
    fn integer_division_rounds_to_even() {
        for k in [2, 4] {
            for s in 0..=16 * 65535 {
                let want = (s as f32 / (1 << k) as f32).round_ties_even() as i32;
                assert_eq!(div_pow2_even(s, k), want, "{s} / 2^{k}");
                if s <= 16 * 255 {
                    assert_eq!(div_pow2_even(s as i16, k), want as i16, "{s} / 2^{k}");
                }
            }
        }
    }
}
