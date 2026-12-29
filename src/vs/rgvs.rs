//! RemoveGrain : borner un pixel par ses voisins (RemoveGrainVS, révision 89ca38a).
//!
//! Un point de bruit est plus clair, ou plus sombre, que tout ce qui l'entoure. Le ramener dans
//! l'intervalle de ses voisins l'efface, et ne change rien à un pixel qui leur ressemble. C'est
//! l'idée de Rainer Wittmann, dit Kassandro, dont le greffon d'AviSynth a donné ses noms à ceux-ci.
//! La première et la dernière ligne, la première et la dernière colonne passent telles quelles.

use crate::pixel::Pixel;
use crate::plane::Plane;

/// Le parcours commun : chaque pixel de `src` devient `f(ce pixel, le carré de neuf pixels de `nb`
/// à la même place)`. RemoveGrain est le cas où `nb` est `src`.
fn rgvs<P: Pixel>(src: &Plane<P>, nb: &Plane<P>, f: impl Fn(P, [P; 9]) -> P + Sync) -> Plane<P> {
    let (w, h) = (src.w, src.h);
    Plane::from_rows(w, h, |y, out| {
        let s = src.row(y);
        out.copy_from_slice(s);
        if y == 0 || y + 1 >= h || w < 3 {
            return;
        }
        let (r0, r1, r2) = (nb.row(y - 1), nb.row(y), nb.row(y + 1));
        let n = w - 2;
        let (a, b, c) = (&r0[..n], &r0[1..n + 1], &r0[2..n + 2]);
        let (d, e, g) = (&r1[..n], &r1[1..n + 1], &r1[2..n + 2]);
        let (i, j, k) = (&r2[..n], &r2[1..n + 1], &r2[2..n + 2]);
        let centre = &s[1..n + 1];
        for (x, o) in out[1..n + 1].iter_mut().enumerate() {
            *o = f(centre[x], [a[x], b[x], c[x], d[x], e[x], g[x], i[x], j[x], k[x]]);
        }
    })
}

/// rgvs.RemoveGrain(mode=2) : le pixel, borné par le deuxième plus petit et le deuxième plus grand
/// de ses huit voisins. Un voisin aberrant ne compte donc pas.
pub fn remove_grain2<P: Pixel>(p: &Plane<P>) -> Plane<P> {
    rgvs(p, p, |c, n| {
        let (lo, hi) = second_extremes(&n);
        c.max(lo).min(hi)
    })
}

/// rgvs.Repair(src, rep, mode=1) : `src` borné par le plus petit et le plus grand des neuf pixels
/// de `rep`.
pub fn repair1<P: Pixel>(src: &Plane<P>, rep: &Plane<P>) -> Plane<P> {
    rgvs(src, rep, |c, n| {
        let lo = n[0].min(n[1]).min(n[2]).min(n[3]).min(n[5]).min(n[6]).min(n[7]).min(n[8]).min(n[4]);
        let hi = n[0].max(n[1]).max(n[2]).max(n[3]).max(n[5]).max(n[6]).max(n[7]).max(n[8]).max(n[4]);
        c.max(lo).min(hi)
    })
}

/// rgvs.Repair(src, rep, mode=12) : `src` borné par le deuxième plus petit et le deuxième plus
/// grand des huit voisins dans `rep`, l'intervalle élargi au pixel de `rep`.
pub fn repair12<P: Pixel>(src: &Plane<P>, rep: &Plane<P>) -> Plane<P> {
    rgvs(src, rep, |c, n| {
        let (lo, hi) = second_extremes(&n);
        c.max(lo.min(n[4])).min(hi.max(n[4]))
    })
}

/// Le deuxième plus petit et le deuxième plus grand des huit voisins, le centre exclu. C'est le
/// réseau d'échanges de la version SSE2 du greffon, débarrassé des échanges inutiles : il rend la
/// même chose que le tri complet de sa version en C, sans branchement.
#[inline]
fn second_extremes<P: Pixel>(n: &[P; 9]) -> (P, P) {
    let [mut a1, mut a2, mut a3, mut a4, _, mut a5, mut a6, mut a7, mut a8] = *n;
    let sort = |x: &mut P, y: &mut P| {
        let (lo, hi) = ((*x).min(*y), (*x).max(*y));
        (*x, *y) = (lo, hi);
    };
    sort(&mut a1, &mut a2);
    sort(&mut a3, &mut a4);
    sort(&mut a5, &mut a6);
    sort(&mut a7, &mut a8);
    sort(&mut a1, &mut a3);
    sort(&mut a2, &mut a4);
    sort(&mut a5, &mut a7);
    sort(&mut a6, &mut a8);
    sort(&mut a2, &mut a3);
    sort(&mut a6, &mut a7);
    a5 = a1.max(a5);
    sort(&mut a2, &mut a6);
    sort(&mut a3, &mut a7);
    a4 = a4.min(a8);
    a3 = a3.min(a5);
    a6 = a4.max(a6);
    (a2.min(a3), a6.max(a7))
}

/// rgvs.VerticalCleaner(mode=1) : le pixel du milieu, par la valeur, entre un pixel et ses voisins
/// du dessus et du dessous.
pub fn vertical_median<P: Pixel>(p: &Plane<P>) -> Plane<P> {
    let (w, h) = (p.w, p.h);
    Plane::from_rows(w, h, |y, out| {
        if y == 0 || y + 1 >= h {
            out.copy_from_slice(p.row(y));
            return;
        }
        let (u, c, d) = (p.row(y - 1), p.row(y), p.row(y + 1));
        for x in 0..w {
            out[x] = u[x].min(d[x]).max(c[x]).min(u[x].max(d[x]));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le réseau d'échanges donne les deuxièmes extrêmes d'un tri complet, centre exclu.
    #[test]
    fn second_extremes_match_sort() {
        for code in 0..3u32.pow(9) {
            let n: [u8; 9] = std::array::from_fn(|i| (code / 3u32.pow(i as u32) % 3) as u8);
            let mut a: Vec<u8> = n.iter().enumerate().filter(|&(i, _)| i != 4).map(|(_, &v)| v).collect();
            a.sort_unstable();
            assert_eq!(second_extremes(&n), (a[1], a[6]), "{n:?}");
        }
    }

    /// Les bords viennent de l'image réparée, et l'intérieur, réparé par une image unie, en prend
    /// la valeur.
    #[test]
    fn borders_are_copied() {
        let p = Plane::from_rows(7, 6, |y, r| {
            for (x, v) in r.iter_mut().enumerate() {
                *v = ((x * 37 + y * 91) % 251) as u8;
            }
        });
        let r = repair1(&p, &Plane::filled(7, 6, 128u8));
        for y in 0..6 {
            for x in 0..7 {
                let edge = y == 0 || y == 5 || x == 0 || x == 6;
                assert_eq!(r.get(x, y), if edge { p.get(x, y) } else { 128 }, "({x}, {y})");
            }
        }
    }
}
