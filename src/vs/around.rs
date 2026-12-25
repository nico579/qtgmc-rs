//! Un pixel et ses huit voisins : std.Convolution, Maximum, Minimum, Median, Inflate, Deflate.
//!
//! Au bord de l'image, où des voisins manquent, VapourSynth R76 répète la dernière ligne et la
//! dernière colonne (generic.cpp).

use super::div_pow2_even;
use crate::plane::{Plane, nearest};
use crate::simd::multiversion;

#[cfg(target_arch = "x86_64")]
pub(crate) mod avx2;
#[cfg(target_arch = "aarch64")]
pub(crate) mod neon;
#[cfg(target_arch = "x86_64")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

/// L'image dont chaque pixel est `f` du carré de neuf pixels qui l'entoure, ligne par ligne, de
/// gauche à droite : `n[4]` est le pixel lui-même.
fn neighbourhood(p: &Plane, f: impl Fn([u8; 9]) -> u8 + Sync) -> Plane {
    let row = |y: isize| p.row(nearest(y, p.h));
    Plane::from_rows(p.w, p.h, |y, out| {
        let y = y as isize;
        neighbourhood_row(row(y - 1), row(y), row(y + 1), out, &f)
    })
}

multiversion! {
    /// Une ligne de `neighbourhood`, entre ses voisines `r0`, au-dessus, et `r2`, au-dessous. Le
    /// cœur de la ligne se lit dans neuf tranches décalées de même longueur, sans indice recalculé
    /// ni contrôle de bornes, et le compilateur le vectorise.
    fn neighbourhood_row(r0: &[u8], r1: &[u8], r2: &[u8], out: &mut [u8], f: &impl Fn([u8; 9]) -> u8) {
        let w = out.len();
        let edge = |x: usize| {
            let (l, r) = (nearest(x as isize - 1, w), nearest(x as isize + 1, w));
            f([r0[l], r0[x], r0[r], r1[l], r1[x], r1[r], r2[l], r2[x], r2[r]])
        };
        out[0] = edge(0);
        out[w - 1] = edge(w - 1);
        if w > 2 {
            let n = w - 2;
            let (a, b, c) = (&r0[..n], &r0[1..n + 1], &r0[2..n + 2]);
            let (d, e, g) = (&r1[..n], &r1[1..n + 1], &r1[2..n + 2]);
            let (i, j, k) = (&r2[..n], &r2[1..n + 1], &r2[2..n + 2]);
            for (x, o) in out[1..n + 1].iter_mut().enumerate() {
                *o = f([a[x], b[x], c[x], d[x], e[x], g[x], i[x], j[x], k[x]]);
            }
        }
    }
}

/// std.Convolution(matrix=[1, 2, 1, 2, 4, 2, 1, 2, 1]), un flou léger.
pub fn conv121(p: &Plane) -> Plane {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if p.w > 2 && kernels::handles(p.w - 2) {
        let (w, last) = (p.w, p.h.max(1) - 1);
        let mut col = vec![0; w];
        return Plane::from_rows(w, p.h, |y, out| {
            // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
            unsafe { kernels::conv121_row([y.max(1) - 1, y, (y + 1).min(last)].map(|r| p.row(r)), &mut col, out) };
            // Aux deux bords, la colonne répétée.
            out[0] = div_pow2_even(3 * col[0] + col[1], 4) as u8;
            out[w - 1] = div_pow2_even(col[w - 2] + 3 * col[w - 1], 4) as u8;
        });
    }
    conv121_base(p)
}

fn conv121_base(p: &Plane) -> Plane {
    neighbourhood(p, |n| {
        let [a, b, c, d, e, f, g, h, i] = n.map(u16::from);
        div_pow2_even(a + 2 * b + c + 2 * d + 4 * e + 2 * f + g + 2 * h + i, 4) as u8
    })
}

/// std.Convolution(matrix=[1, 2, 1], mode='v') : le même flou, dans la hauteur seulement.
pub fn conv121_v(p: &Plane) -> Plane {
    neighbourhood(p, |n| div_pow2_even(n[1] as u16 + 2 * n[4] as u16 + n[7] as u16, 2) as u8)
}

/// std.Convolution(matrix=[1, 2, 1], mode='h') : dans la largeur seulement.
pub fn conv121_h(p: &Plane) -> Plane {
    neighbourhood(p, |n| div_pow2_even(n[3] as u16 + 2 * n[4] as u16 + n[5] as u16, 2) as u8)
}

/// std.Maximum : le plus clair des neuf pixels.
pub(super) fn max3x3(p: &Plane) -> Plane {
    neighbourhood(p, |n| n[0].max(n[1]).max(n[2]).max(n[3]).max(n[4]).max(n[5]).max(n[6]).max(n[7]).max(n[8]))
}

/// std.Minimum : le plus sombre des neuf pixels.
pub(super) fn min3x3(p: &Plane) -> Plane {
    neighbourhood(p, |n| n[0].min(n[1]).min(n[2]).min(n[3]).min(n[4]).min(n[5]).min(n[6]).min(n[7]).min(n[8]))
}

/// std.Median : celui qui en a quatre plus sombres et quatre plus clairs.
pub(super) fn median3x3(p: &Plane) -> Plane {
    neighbourhood(p, median9)
}

/// La médiane de neuf valeurs, par le réseau de 19 échanges de Paeth (Graphics Gems, 1990), tel que
/// Devillard l'a diffusé. Il ne demande que des minimums et des maximums, sans jamais comparer pour
/// choisir la suite, là où un tri par pixel ne se vectorise pas.
#[inline]
fn median9(mut n: [u8; 9]) -> u8 {
    let mut s = |i: usize, j: usize| {
        let (a, b) = (n[i], n[j]);
        n[i] = a.min(b);
        n[j] = a.max(b);
    };
    s(1, 2);
    s(4, 5);
    s(7, 8);
    s(0, 1);
    s(3, 4);
    s(6, 7);
    s(1, 2);
    s(4, 5);
    s(7, 8);
    s(0, 3);
    s(5, 8);
    s(4, 7);
    s(3, 6);
    s(1, 4);
    s(2, 5);
    s(4, 7);
    s(4, 2);
    s(6, 4);
    s(4, 2);
    n[4]
}

/// std.Deflate : la moyenne des huit voisins, si elle est plus sombre que le pixel.
pub(super) fn deflate(p: &Plane) -> Plane {
    neighbourhood(p, |n| n[4].min(mean8(&n)))
}

/// std.Inflate : la même moyenne, si elle est plus claire que le pixel.
pub(super) fn inflate(p: &Plane) -> Plane {
    neighbourhood(p, |n| n[4].max(mean8(&n)))
}

/// La moyenne arrondie des huit voisins, dont la somme (au plus 8 × 255) tient sur 16 bits.
#[inline]
pub(super) fn mean8(n: &[u8; 9]) -> u8 {
    let [a, b, c, d, _, f, g, h, i] = n.map(u16::from);
    ((a + b + c + d + f + g + h + i + 4) >> 3) as u8
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// Le plus sombre et le plus clair de trois pixels l'un sur l'autre : std.Minimum et
    /// std.Maximum(coordinates=[0, 1, 0, 0, 0, 0, 1, 0]). QTGMC s'en sert beaucoup, et toujours au
    /// sein de filtres que le port fait d'un trait (`kobsf`, `fused::resharp`) ; ils ne sont plus
    /// là que pour les vérifier.
    pub(in super::super) fn vmin(p: &Plane) -> Plane {
        neighbourhood(p, |n| n[1].min(n[4]).min(n[7]))
    }

    pub(in super::super) fn vmax(p: &Plane) -> Plane {
        neighbourhood(p, |n| n[1].max(n[4]).max(n[7]))
    }

    /// Le réseau d'échanges donne la médiane de toutes les suites de neuf valeurs prises parmi 0, 1
    /// et 2. Un réseau qui trie juste les suites de 0 et de 1 les trie toutes (principe du 0-1 de
    /// Knuth) : c'est plus qu'il n'en faut.
    #[test]
    fn median_network_matches_sort() {
        for code in 0..3u32.pow(9) {
            let n: [u8; 9] = std::array::from_fn(|i| (code / 3u32.pow(i as u32) % 3) as u8);
            let mut sorted = n;
            sorted.sort_unstable();
            assert_eq!(median9(n), sorted[4], "{n:?}");
        }
    }

    /// La convolution écrite à la main contre celle de base, pour toutes les largeurs de 1 à 70
    /// pixels.
    #[test]
    fn conv121_matches_the_base() {
        let mut draws = Lcg(2);
        for w in 1..=70 {
            for h in 1..=4 {
                let p = Plane::from_rows(w, h, |_, row| {
                    row.fill_with(|| if draws.next() >> 61 == 0 { 255 } else { draws.byte() });
                });
                assert!(conv121(&p) == conv121_base(&p), "{w}x{h}");
            }
        }
    }

    /// `neighbourhood`, pixel par pixel.
    fn naive(p: &Plane, f: impl Fn([u8; 9]) -> u8) -> Plane {
        Plane::from_rows(p.w, p.h, |y, out| {
            for (x, o) in out.iter_mut().enumerate() {
                *o = f(std::array::from_fn(|i| {
                    let (dx, dy) = ((i % 3) as isize - 1, (i / 3) as isize - 1);
                    p.get(nearest(x as isize + dx, p.w), nearest(y as isize + dy, p.h))
                }));
            }
        })
    }

    /// Chaque filtre contre sa définition, celle de VapourSynth, sur de petites images, où tout est
    /// au bord, et sur une plus grande.
    #[test]
    fn filters_match_naive() {
        let store = |v: f32| v.clamp(0.0, 255.0).round_ties_even() as u8;
        let sum = |n: &[u8; 9], k: [i32; 9]| n.iter().zip(k).map(|(&v, k)| v as i32 * k).sum::<i32>();
        let mean8 = |n: &[u8; 9]| ((n.iter().map(|&v| v as u32).sum::<u32>() - n[4] as u32 + 4) >> 3) as u8;
        let median = |mut n: [u8; 9]| {
            n.sort_unstable();
            n[4]
        };
        type Op = (&'static str, fn(&Plane) -> Plane, Box<dyn Fn([u8; 9]) -> u8>);
        let ops: Vec<Op> = vec![
            ("conv121", conv121, Box::new(move |n| store(sum(&n, [1, 2, 1, 2, 4, 2, 1, 2, 1]) as f32 / 16.0))),
            ("conv121_v", conv121_v, Box::new(move |n| store(sum(&n, [0, 1, 0, 0, 2, 0, 0, 1, 0]) as f32 / 4.0))),
            ("conv121_h", conv121_h, Box::new(move |n| store(sum(&n, [0, 0, 0, 1, 2, 1, 0, 0, 0]) as f32 / 4.0))),
            ("vmax", vmax, Box::new(|n| n[1].max(n[4]).max(n[7]))),
            ("vmin", vmin, Box::new(|n| n[1].min(n[4]).min(n[7]))),
            ("max3x3", max3x3, Box::new(|n| n.into_iter().max().unwrap())),
            ("min3x3", min3x3, Box::new(|n| n.into_iter().min().unwrap())),
            ("median3x3", median3x3, Box::new(median)),
            ("deflate", deflate, Box::new(move |n| n[4].min(mean8(&n)))),
            ("inflate", inflate, Box::new(move |n| n[4].max(mean8(&n)))),
        ];
        let small = (1..=4).flat_map(|w| (1..=4).map(move |h| (w, h)));
        let mut draws = Lcg(3);
        for (w, h) in small.chain([(37, 23)]) {
            let p = Plane::from_rows(w, h, |_, row| row.fill_with(|| draws.byte()));
            for (name, op, f) in &ops {
                assert!(op(&p) == naive(&p, f), "{name} en {w}x{h}");
            }
        }
    }
}
