//! Une ligne de chaque passe (resize_line_h_u16_c et resize_line_v_u16_c de zimg).
//!
//! zimg ne filtre pas des octets. Il les élargit à 16 bits, fait ses deux passes, et ne revient à 8
//! bits qu'à la fin. Ici, l'élargissement se fait en lisant la première passe, et le retour en
//! écrivant la seconde. Entre les deux, les échantillons sont centrés sur zéro : 32 768 de moins que
//! les siens.

use super::filter::{Filter, ONE, SHIFT};
use crate::plane::Plane;
use crate::simd::multiversion;

/// Ce que lit une passe : un octet, ou un échantillon de 16 bits.
pub trait Sample: Copy + Default + Send + Sync {
    fn centred(self) -> i32;
}

impl Sample for u8 {
    #[inline(always)]
    fn centred(self) -> i32 {
        (i32::from(self) - 128) << 8
    }
}

impl Sample for i16 {
    #[inline(always)]
    fn centred(self) -> i32 {
        i32::from(self)
    }
}

/// Ce qu'elle écrit, d'après une somme de produits.
pub trait Store: Copy + Default + Send + Sync {
    fn store(sum: i32) -> Self;
}

impl Store for i16 {
    #[inline(always)]
    fn store(sum: i32) -> i16 {
        ((sum + ONE / 2) >> SHIFT).clamp(-32768, 32767) as i16
    }
}

impl Store for u8 {
    /// L'octet le plus proche, au pair s'il y a égalité : le bit de poids faible de la partie
    /// entière départage.
    #[inline(always)]
    fn store(sum: i32) -> u8 {
        let v = i32::from(i16::store(sum));
        (((v + 127 + ((v >> 8) & 1)) >> 8) + 128).min(255) as u8
    }
}

/// Une ligne de la passe de largeur : le milieu, où les coefficients se répètent, puis les bords, une
/// sortie après l'autre.
pub fn width_row<S: Sample, D: Store>(f: &Filter, s: &[S], out: &mut [D]) {
    let inside = f.inside.clone();
    if !inside.is_empty() {
        let (i, out) = (inside.start, &mut out[inside.clone()]);
        match *f.coefs(i) {
            [a, b, c, d] => halve(&s[f.left(i)..], [a, b, c, d], out),
            [a, b] => {
                let next = f.coefs(i + 1);
                double(&s[f.left(i)..], [a, b], &s[f.left(i + 1)..], [next[0], next[1]], out);
            }
            _ => unreachable!("rien ne se répète"),
        }
    }
    for i in (0..inside.start).chain(inside.end..out.len()) {
        let sum = f.coefs(i).iter().zip(&s[f.left(i)..]).map(|(&c, x)| i32::from(c) * x.centred()).sum();
        out[i] = D::store(sum);
    }
}

multiversion! {
    /// La sortie m lit quatre échantillons à partir de s[2m].
    fn halve<S: Sample, D: Store>(s: &[S], c: [i16; 4], out: &mut [D]) {
        let c = c.map(i32::from);
        let pairs = s[..2 * out.len() + 2].chunks_exact(2);
        for ((o, p), q) in out.iter_mut().zip(pairs.clone()).zip(pairs.skip(1)) {
            let near = c[0] * p[0].centred() + c[1] * p[1].centred();
            *o = D::store(near + c[2] * q[0].centred() + c[3] * q[1].centred());
        }
    }
}

multiversion! {
    /// La sortie 2m lit deux échantillons à partir de a[m], la sortie 2m + 1 deux à partir de b[m].
    fn double<S: Sample, D: Store>(a: &[S], ca: [i16; 2], b: &[S], cb: [i16; 2], out: &mut [D]) {
        let (ca, cb) = (ca.map(i32::from), cb.map(i32::from));
        let n = out.len() / 2;
        let (a0, a1, b0, b1) = (&a[..n], &a[1..n + 1], &b[..n], &b[1..n + 1]);
        for ((((o, &a0), &a1), &b0), &b1) in out.chunks_exact_mut(2).zip(a0).zip(a1).zip(b0).zip(b1) {
            o[0] = D::store(ca[0] * a0.centred() + ca[1] * a1.centred());
            o[1] = D::store(cb[0] * b0.centred() + cb[1] * b1.centred());
        }
    }
}

/// La ligne `y` de la passe de hauteur : une somme de deux ou de quatre lignes, un peu plus quand la
/// moitié ne tombe pas juste.
pub fn height_row<S: Sample, D: Store>(f: &Filter, y: usize, p: &Plane<S>, out: &mut [D]) {
    let row = |k: usize| p.row(f.left(y) + k);
    match *f.coefs(y) {
        [a, b] => two_rows(row(0), row(1), [a, b], out),
        [a, b, c, d] => four_rows(row(0), row(1), row(2), row(3), [a, b, c, d], out),
        ref coefs => {
            for (x, o) in out.iter_mut().enumerate() {
                *o = D::store(coefs.iter().enumerate().map(|(k, &c)| i32::from(c) * row(k)[x].centred()).sum());
            }
        }
    }
}

multiversion! {
    fn two_rows<S: Sample, D: Store>(r0: &[S], r1: &[S], c: [i16; 2], out: &mut [D]) {
        let c = c.map(i32::from);
        for ((o, &a), &b) in out.iter_mut().zip(r0).zip(r1) {
            *o = D::store(c[0] * a.centred() + c[1] * b.centred());
        }
    }
}

multiversion! {
    fn four_rows<S: Sample, D: Store>(r0: &[S], r1: &[S], r2: &[S], r3: &[S], c: [i16; 4], out: &mut [D]) {
        let c = c.map(i32::from);
        for ((((o, &p), &q), &r), &s) in out.iter_mut().zip(r0).zip(r1).zip(r2).zip(r3) {
            let near = c[0] * p.centred() + c[1] * q.centred();
            *o = D::store(near + c[2] * r.centred() + c[3] * s.centred());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// zimg revient à 8 bits en flottant : x/256, borné à 255, arrondi au pair. En entiers, la même
    /// chose pour toutes les valeurs.
    #[test]
    fn bytes_round_like_floating_point() {
        for v in i16::MIN..=i16::MAX {
            let want = ((f32::from(v) + 32768.0) * (1.0 / 256.0)).min(255.0).round_ties_even() as u8;
            assert_eq!(u8::store(i32::from(v) << SHIFT), want, "{v}");
        }
    }
}
