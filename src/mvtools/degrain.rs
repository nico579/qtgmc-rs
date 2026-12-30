//! MDegrain : la moyenne d'un bloc et de ceux qui lui ressemblent dans les images voisines.
//!
//! Le bruit change d'une image à l'autre, le sujet non : à la moyenne, le premier s'use et le second
//! reste. Chaque voisin pèse d'autant plus qu'il ressemble davantage, et rien du tout au-delà d'un
//! seuil, `thsad` : mieux vaut du bruit qu'un fantôme.

use super::overlap::{Adder, Grid, Weighted, obmc_planes};
use super::planes::{Patch, PelPlane, Super, SuperClip};
#[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
use super::strips;
use super::{Mv, VectorClip, VectorField};
use crate::clip::Clip;
use crate::pixel::Pixel;
use crate::plane::{Frame, Plane};
use crate::pool::filled;
use std::sync::Arc;

/// MDegrain1 mêle au plus deux images voisines, MDegrain2 quatre, MDegrain3 six.
const MAX_REFS: usize = 6;

/// MDegrain1, 2 ou 3, selon le nombre de clips de vecteurs (voir `degrain`).
#[track_caller]
pub fn mdegrain<P: Pixel>(
    sup: &SuperClip<P>,
    vecs: &[VectorClip],
    thsad: i64,
    thscd1: i64,
    thscd2: i64,
) -> Clip<P> {
    let (c, sup, vecs) = (&sup.clip, sup.clone(), vecs.to_vec());
    Clip::new(c.fmt, c.fps, c.len(), move |n| {
        let (image, here) = (sup.clip.get(n), sup.node.get(n));
        let fields: Vec<Arc<VectorField>> = vecs.iter().map(|v| v.node.get(n)).collect();
        let supers: Vec<Arc<Super<P>>> = vecs.iter().map(|v| sup.node.get(v.reference(n).unwrap_or(n))).collect();
        let refs: Vec<(&Super<P>, &VectorField)> = supers.iter().zip(&fields).map(|(s, f)| (&**s, &**f)).collect();
        degrain(&image, &here, &refs, thsad, thscd1, thscd2)
    })
}

/// La moyenne, bloc par bloc, de l'image `src`, dont `here` est le super clip, et de ses voisines
/// `refs`, chacune donnée par le sien et les vecteurs qui y mènent. Un bloc pèse d'autant moins que sa
/// SAD approche de `thsad`.
pub fn degrain<P: Pixel>(
    src: &Frame<P>,
    here: &Super<P>,
    refs: &[(&Super<P>, &VectorField)],
    thsad: i64,
    thscd1: i64,
    thscd2: i64,
) -> Frame<P> {
    assert!(refs.len() <= MAX_REFS, "MDegrain : {} références", refs.len());
    let field = refs[0].1;
    let weights = weights(refs, field.thsad(thsad, thscd1), thscd1, thscd2);
    let grid = Grid::new(field, 1, 1, 1);
    let luma: Vec<(&PelPlane<P>, &[Mv])> = refs.iter().map(|(s, f)| (&s.finest().luma, &f.mv[..])).collect();
    let mut planes = Vec::from(degrain_planes([&src.planes[0]], &here.finest().luma, &luma, &weights, &grid));
    if let [u, v] = &src.planes[1..] {
        let grid = Grid::new(field, here.xr, here.yr, 2);
        let chroma: Vec<(&PelPlane<P, 2>, &[Mv])> =
            refs.iter().map(|(s, f)| (s.finest().chroma(), &f.mv[..])).collect();
        planes.extend(degrain_planes([u, v], here.finest().chroma(), &chroma, &weights, &grid));
    }
    Frame { planes }
}

/// Les poids de chaque bloc : la source, puis chaque référence, dans leur ordre ; ils font 256 au
/// total. Ils ne dépendent que des SAD, et servent aux trois plans.
fn weights<P>(refs: &[(&Super<P>, &VectorField)], thsad: i64, thscd1: i64, thscd2: i64) -> Vec<u16> {
    let usable: Vec<bool> = refs.iter().map(|(_, field)| field.usable(thscd1, thscd2)).collect();
    let mut weights = filled(refs[0].1.mv.len() * (refs.len() + 1), 0);
    let mut raw = vec![0; refs.len()];
    for (i, block) in weights.chunks_exact_mut(refs.len() + 1).enumerate() {
        for ((w, &(_, field)), &usable) in raw.iter_mut().zip(refs).zip(&usable) {
            *w = if usable { degrain_weight(thsad, field.mv[i].sad) } else { 0 };
        }
        normalise_weights(&raw, block);
    }
    weights
}

/// Ce que pèse un bloc de cette SAD, de 256 pour un bloc identique à 0 au seuil (DegrainWeight).
///
/// MVTools multiplie par 256 avant de passer en `f64`. Le port le fait après : le quotient est le même,
/// et le produit ne déborde plus de 64 bits quand de grands blocs de 16 bits ont un grand seuil.
fn degrain_weight(thsad: i64, sad: i64) -> i32 {
    if sad >= thsad {
        return 0;
    }
    (((thsad - sad) * (thsad + sad)) as f64 * 256.0 / (thsad * thsad + sad * sad) as f64) as i32
}

/// Ramène à une somme de 256 les poids des références et celui de la source, qui est de 256
/// (normaliseWeights). Chaque référence se tronque à part, et la source prend le reste. `out` reçoit
/// la source, puis les références.
pub(super) fn normalise_weights(refs: &[i32], out: &mut [u16]) {
    let scale = 256.0 / (256 + 1 + refs.iter().sum::<i32>()) as f64;
    let mut left = 256;
    for (o, &w) in out[1..].iter_mut().zip(refs) {
        let w = (w as f64 * scale) as i32;
        *o = w as u16;
        left -= w;
    }
    out[0] = left as u16;
}

/// MDegrain sur un plan de luma (C = 1) ou sur les deux de la chroma (C = 2). `own` est ce plan dans le
/// super clip, `refs` donne celui de chaque référence et ses vecteurs, `weights` les poids de chaque
/// bloc.
fn degrain_planes<P: Pixel, const C: usize>(
    src: [&Plane<P>; C],
    own: &PelPlane<P, C>,
    refs: &[(&PelPlane<P, C>, &[Mv])],
    weights: &[u16],
    g: &Grid,
) -> [Plane<P>; C] {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let Some(degrain) = strips::degrain(refs.len(), g) {
        return degrain(src, own, refs, weights, g);
    }
    degrain_blocks(src, own, refs, weights, g)
}

/// `degrain_planes`, vu comme une valeur.
#[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
pub(super) type Degrain<P, const C: usize> =
    fn([&Plane<P>; C], &PelPlane<P, C>, &[(&PelPlane<P, C>, &[Mv])], &[u16], &Grid) -> [Plane<P>; C];

/// `degrain_planes` un bloc après l'autre, comme MVTools : toutes les grilles, sur tout processeur.
pub(super) fn degrain_blocks<P: Pixel, const C: usize>(
    src: [&Plane<P>; C],
    own: &PelPlane<P, C>,
    refs: &[(&PelPlane<P, C>, &[Mv])],
    weights: &[u16],
    g: &Grid,
) -> [Plane<P>; C] {
    let mut blocks = Adder::new(g);
    obmc_planes(src, g, |bx, by, to| {
        let i = by * g.nbx + bx;
        let weights = &weights[i * (refs.len() + 1)..][..refs.len() + 1];
        let (x, y) = g.at(bx, by, Mv::default());
        let own = (own.at(x, y), weights[0]);
        // Un bloc de poids nul n'ajoute rien : on ne le lit pas.
        let mut used: [Weighted<P>; MAX_REFS] = [(Patch::packed(&[], 0), 0); MAX_REFS];
        let mut n = 0;
        for (&(there, mv), &weight) in refs.iter().zip(&weights[1..]) {
            if weight > 0 {
                let (x, y) = g.at(bx, by, mv[i]);
                used[n] = (there.at(x, y), weight);
                n += 1;
            }
        }
        blocks.add(to, own, &used[..n]);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvtools::compensate::compensate_blocks;
    use crate::mvtools::planes::tests::{interleaved, random_bytes, random_plane};
    use crate::mvtools::vectors::tests::random_vectors;
    use crate::mvtools::{Blocks, SubPixel};
    use crate::pixel::Depth;
    use crate::test_util::Lcg;

    /// MDegrain et MCompensate bloc par bloc, sur U et V entrelacés, rendent ce qu'ils rendent sur
    /// chacun des deux, pour toutes les réductions de la chroma et tous les recouvrements.
    #[test]
    fn interleaved_chroma_is_two_planes() {
        let mut rng = Lcg(41);
        for (blk, step) in [(4usize, 2), (8, 4), (8, 8), (16, 8), (16, 12), (32, 16), (32, 24)] {
            for (sx, sy) in [(1, 1), (2, 1), (2, 2), (4, 1)] {
                // La réduction doit diviser le recouvrement, comme MVTools l'exige.
                if (blk - step).is_multiple_of(sx) {
                    check_interleaved(Blocks { nbx: 4, nby: 3, blk, step }, (sx, sy), &mut rng);
                }
            }
        }
    }

    fn check_interleaved(blocks: Blocks, (sx, sy): (usize, usize), rng: &mut Lcg) {
        let (pel, pad, (w, h)) = (2, 8, blocks.covered());
        let (w, h) = (w / sx + 1, h / sy + 2);
        let src = [(); 2].map(|()| Plane::from_vec(w, h, random_bytes(w * h, rng)));
        // Trois images, U et V chacun dans son plan, puis entrelacés.
        let images: [[PelPlane; 2]; 3] = [(); 3].map(|()| {
            [(); 2].map(|()| {
                let mut p = random_plane((w, h), (pad, pad), Depth::EIGHT, rng);
                p.refine(SubPixel::wiener(pel), Depth::EIGHT);
                p
            })
        });
        let mixed = images.each_ref().map(|[u, v]| interleaved(u, v));
        let mv = [(); 2].map(|()| random_vectors(blocks.count(), (pad * pel) as i32 / 2, rng));
        let field = VectorField::without_neighbour(blocks, 1, pel, None, Depth::EIGHT);
        let (one, two) = (Grid::new(&field, sx, sy, 1), Grid::new(&field, sx, sy, 2));
        let what = format!("{blocks:?}, chroma réduite de {sx}x{sy}");

        let weights = [[256, 0, 0], [100, 127, 29], [129, 0, 127], [186, 35, 35]];
        let weights: Vec<u16> = (0..blocks.count()).flat_map(|i| weights[i % 4]).collect();
        let refs = [(&mixed[0], &mv[0][..]), (&mixed[1], &mv[1][..])];
        let both = degrain_blocks([&src[0], &src[1]], &mixed[2], &refs, &weights, &two);
        for (c, got) in both.iter().enumerate() {
            let refs = [(&images[0][c], &mv[0][..]), (&images[1][c], &mv[1][..])];
            let [want] = degrain_blocks([&src[c]], &images[2][c], &refs, &weights, &one);
            assert!(*got == want, "MDegrain, {what}, plan {c}");
        }

        let thsad = 500;
        let both = compensate_blocks([&src[0], &src[1]], &mixed[0], Some(&mixed[2]), &mv[0], thsad, &two);
        for (c, got) in both.iter().enumerate() {
            let [want] = compensate_blocks([&src[c]], &images[0][c], Some(&images[2][c]), &mv[0], thsad, &one);
            assert!(*got == want, "MCompensate, {what}, plan {c}");
        }
    }
}
