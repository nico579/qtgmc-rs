//! Une ligne de chaque passe (resize_line_h_u16_c et resize_line_v_u16_c de zimg).
//!
//! zimg ne filtre pas des octets. Il les élargit à 16 bits, fait ses deux passes, et ne revient à 8
//! bits qu'à la fin. Ici, l'élargissement se fait en lisant la première passe, et le retour en
//! écrivant la seconde. Les autres pixels gardent leur profondeur d'un bout à l'autre. Entre les deux
//! passes, tous les échantillons ont 32 768 de moins que les siens, pour tenir sur 16 bits signés.

use super::filter::{Filter, ONE, SHIFT};
use crate::pixel::{Depth, Pixel};
use crate::plane::Plane;
use crate::pool::Pooled;
use crate::simd::multiversion;

/// Ce que lit une passe : un pixel, ou un échantillon d'entre les deux passes.
pub trait Sample: Copy + Default + Send + Sync {
    fn centred(self) -> i32;
}

impl<P: Pixel> Sample for P {
    #[inline(always)]
    fn centred(self) -> i32 {
        if size_of::<P>() == 1 { (self.int() - 128) << 8 } else { self.int() - 32768 }
    }
}

impl Sample for i16 {
    #[inline(always)]
    fn centred(self) -> i32 {
        i32::from(self)
    }
}

/// Ce qu'elle écrit, d'après une somme de produits, sans dépasser `white`, le blanc.
pub trait Store: Pooled + Send + Sync {
    fn store(sum: i32, white: i32) -> Self;
}

impl Store for i16 {
    #[inline(always)]
    fn store(sum: i32, white: i32) -> i16 {
        ((sum + ONE / 2) >> SHIFT).max(-32768).min(white) as i16
    }
}

impl<P: Pixel> Store for P {
    #[inline(always)]
    fn store(sum: i32, white: i32) -> P {
        let v = i32::from(i16::store(sum, white));
        if size_of::<P>() > 1 {
            return P::new(v + 32768);
        }
        // L'octet le plus proche, au pair s'il y a égalité : le bit de poids faible de la partie
        // entière départage.
        P::new((((v + 127 + ((v >> 8) & 1)) >> 8) + 128).min(255))
    }
}

/// Le blanc d'une passe, qui lit des `S` et écrit des `D` : celui de la vidéo, sauf pour des octets,
/// élargis à 16 bits, et leur blanc avec eux.
#[inline(always)]
fn white<S, D>(depth: Depth) -> i32 {
    if size_of::<S>() == 1 || size_of::<D>() == 1 { 32767 } else { depth.peak() - 32768 }
}

/// Une ligne de la passe de largeur : le milieu, où les coefficients se répètent, puis les bords, une
/// sortie après l'autre.
pub fn width_row<S: Sample, D: Store>(f: &Filter, s: &[S], out: &mut [D], depth: Depth) {
    let inside = f.inside.clone();
    if !inside.is_empty() {
        let (i, out) = (inside.start, &mut out[inside.clone()]);
        match *f.coefs(i) {
            [a, b, c, d] => halve(&s[f.left(i)..], [a, b, c, d], out, depth),
            [a, b] => {
                let next = f.coefs(i + 1);
                double(&s[f.left(i)..], [a, b], &s[f.left(i + 1)..], [next[0], next[1]], out, depth);
            }
            _ => unreachable!("rien ne se répète"),
        }
    }
    for i in (0..inside.start).chain(inside.end..out.len()) {
        let sum = f.coefs(i).iter().zip(&s[f.left(i)..]).map(|(&c, x)| i32::from(c) * x.centred()).sum();
        out[i] = D::store(sum, white::<S, D>(depth));
    }
}

multiversion! {
    /// La sortie m lit quatre échantillons à partir de s[2m].
    fn halve<S: Sample, D: Store>(s: &[S], c: [i16; 4], out: &mut [D], depth: Depth) {
        let (c, white) = (c.map(i32::from), white::<S, D>(depth));
        let pairs = s[..2 * out.len() + 2].chunks_exact(2);
        for ((o, p), q) in out.iter_mut().zip(pairs.clone()).zip(pairs.skip(1)) {
            let near = c[0] * p[0].centred() + c[1] * p[1].centred();
            *o = D::store(near + c[2] * q[0].centred() + c[3] * q[1].centred(), white);
        }
    }
}

multiversion! {
    /// La sortie 2m lit deux échantillons à partir de a[m], la sortie 2m + 1 deux à partir de b[m].
    fn double<S: Sample, D: Store>(a: &[S], ca: [i16; 2], b: &[S], cb: [i16; 2], out: &mut [D], depth: Depth) {
        let (ca, cb, white) = (ca.map(i32::from), cb.map(i32::from), white::<S, D>(depth));
        let n = out.len() / 2;
        let (a0, a1, b0, b1) = (&a[..n], &a[1..n + 1], &b[..n], &b[1..n + 1]);
        for ((((o, &a0), &a1), &b0), &b1) in out.chunks_exact_mut(2).zip(a0).zip(a1).zip(b0).zip(b1) {
            o[0] = D::store(ca[0] * a0.centred() + ca[1] * a1.centred(), white);
            o[1] = D::store(cb[0] * b0.centred() + cb[1] * b1.centred(), white);
        }
    }
}

/// La ligne `y` de la passe de hauteur : une somme de deux ou de quatre lignes, un peu plus quand la
/// moitié ne tombe pas juste.
pub fn height_row<S: Sample, D: Store>(f: &Filter, y: usize, p: &Plane<S>, out: &mut [D], depth: Depth) {
    let row = |k: usize| p.row(f.left(y) + k);
    match *f.coefs(y) {
        [a, b] => two_rows(row(0), row(1), [a, b], out, depth),
        [a, b, c, d] => four_rows([0, 1, 2, 3].map(row), [a, b, c, d], out, depth),
        ref coefs => {
            for (x, o) in out.iter_mut().enumerate() {
                let sum = coefs.iter().enumerate().map(|(k, &c)| i32::from(c) * row(k)[x].centred()).sum();
                *o = D::store(sum, white::<S, D>(depth));
            }
        }
    }
}

multiversion! {
    fn two_rows<S: Sample, D: Store>(r0: &[S], r1: &[S], c: [i16; 2], out: &mut [D], depth: Depth) {
        let (c, white) = (c.map(i32::from), white::<S, D>(depth));
        for ((o, &a), &b) in out.iter_mut().zip(r0).zip(r1) {
            *o = D::store(c[0] * a.centred() + c[1] * b.centred(), white);
        }
    }
}

multiversion! {
    fn four_rows<S: Sample, D: Store>(rows: [&[S]; 4], c: [i16; 4], out: &mut [D], depth: Depth) {
        let [r0, r1, r2, r3] = rows.map(|r| &r[..out.len()]);
        let (c, white) = (c.map(i32::from), white::<S, D>(depth));
        for ((((o, &p), &q), &r), &s) in out.iter_mut().zip(r0).zip(r1).zip(r2).zip(r3) {
            let near = c[0] * p.centred() + c[1] * q.centred();
            *o = D::store(near + c[2] * r.centred() + c[3] * s.centred(), white);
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
            assert_eq!(<u8 as Store>::store(i32::from(v) << SHIFT, 32767), want, "{v}");
        }
    }
}
