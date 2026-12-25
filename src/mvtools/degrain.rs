//! MDegrain : la moyenne d'un bloc et de ceux qui lui ressemblent dans les images voisines.
//!
//! Le bruit change d'une image à l'autre, le sujet non : à la moyenne, le premier s'use et le second
//! reste. Chaque voisin pèse d'autant plus qu'il ressemble davantage, et rien du tout au-delà d'un
//! seuil, `thsad` : mieux vaut du bruit qu'un fantôme.

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
use super::overlap;
use super::overlap::{Grid, Weighted, obmc_planes, overs_block};
use super::planes::{Patch, PelPlane, Super, SuperClip, with_width};
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
use super::strips;
use super::{Mv, VectorClip, VectorField};
use crate::clip::Clip;
use crate::plane::{Frame, Plane};
use std::sync::Arc;

/// MDegrain1 mêle au plus deux images voisines, MDegrain2 quatre, MDegrain3 six.
const MAX_REFS: usize = 6;

/// MDegrain1, 2 ou 3, selon le nombre de clips de vecteurs (voir `degrain`).
#[track_caller]
pub fn mdegrain(sup: &SuperClip, vecs: &[VectorClip], thsad: i64, thscd1: i64, thscd2: i64) -> Clip {
    let (c, sup, vecs) = (&sup.clip, sup.clone(), vecs.to_vec());
    Clip::new(c.fmt, c.fps, c.len(), move |n| {
        let (image, here) = (sup.clip.get(n), sup.node.get(n));
        let fields: Vec<Arc<VectorField>> = vecs.iter().map(|v| v.node.get(n)).collect();
        let supers: Vec<Arc<Super>> = vecs.iter().map(|v| sup.node.get(v.reference(n).unwrap_or(n))).collect();
        let refs: Vec<(&Super, &VectorField)> = supers.iter().zip(&fields).map(|(s, f)| (&**s, &**f)).collect();
        degrain(&image, &here, &refs, thsad, thscd1, thscd2)
    })
}

/// La moyenne, bloc par bloc, de l'image `src`, dont `here` est le super clip, et de ses voisines
/// `refs`, chacune donnée par le sien et les vecteurs qui y mènent. Un bloc pèse d'autant moins que sa
/// SAD approche de `thsad`.
pub fn degrain(
    src: &Frame,
    here: &Super,
    refs: &[(&Super, &VectorField)],
    thsad: i64,
    thscd1: i64,
    thscd2: i64,
) -> Frame {
    assert!(refs.len() <= MAX_REFS, "MDegrain : {} références", refs.len());
    let field = refs[0].1;
    let weights = weights(refs, field.thsad(thsad, thscd1), thscd1, thscd2);
    let grid = Grid::new(field, 1, 1, 1);
    let luma: Vec<(&PelPlane, &[Mv])> = refs.iter().map(|(s, f)| (&s.finest().luma, &f.mv[..])).collect();
    let mut planes = Vec::from(degrain_planes([&src.planes[0]], &here.finest().luma, &luma, &weights, &grid));
    if let [u, v] = &src.planes[1..] {
        let grid = Grid::new(field, here.xr, here.yr, 2);
        let chroma: Vec<(&PelPlane<2>, &[Mv])> =
            refs.iter().map(|(s, f)| (s.finest().chroma(), &f.mv[..])).collect();
        planes.extend(degrain_planes([u, v], here.finest().chroma(), &chroma, &weights, &grid));
    }
    Frame { planes }
}

/// Les poids de chaque bloc : la source, puis chaque référence, dans leur ordre ; ils font 256 au
/// total. Ils ne dépendent que des SAD, et servent aux trois plans.
fn weights(refs: &[(&Super, &VectorField)], thsad: i64, thscd1: i64, thscd2: i64) -> Vec<u16> {
    let usable: Vec<bool> = refs.iter().map(|(_, field)| field.usable(thscd1, thscd2)).collect();
    let mut weights = vec![0; refs[0].1.mv.len() * (refs.len() + 1)];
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
fn degrain_weight(thsad: i64, sad: i64) -> i32 {
    if sad >= thsad {
        return 0;
    }
    (((thsad - sad) * (thsad + sad) * 256) as f64 / (thsad * thsad + sad * sad) as f64) as i32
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
fn degrain_planes<const C: usize>(
    src: [&Plane; C],
    own: &PelPlane<C>,
    refs: &[(&PelPlane<C>, &[Mv])],
    weights: &[u16],
    g: &Grid,
) -> [Plane; C] {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if matches!(refs.len(), 2 | 4 | 6) && strips::handles(g) {
        return strips::degrain(src, own, refs, weights, g);
    }
    degrain_blocks(src, own, refs, weights, g)
}

/// `degrain_planes` un bloc après l'autre, comme MVTools : toutes les grilles, sur tout processeur.
pub(super) fn degrain_blocks<const C: usize>(
    src: [&Plane; C],
    own: &PelPlane<C>,
    refs: &[(&PelPlane<C>, &[Mv])],
    weights: &[u16],
    g: &Grid,
) -> [Plane; C] {
    let &Grid { nbx, bsx, bsy, .. } = g;
    // Le bloc moyenné et ses sommes, pour les largeurs que les noyaux ne traitent pas.
    let (mut block, mut sums) = (vec![0u8; bsx * bsy], vec![0u16; bsx * bsy]);
    obmc_planes(src, g, |bx, by, to| {
        let i = by * nbx + bx;
        let weights = &weights[i * (refs.len() + 1)..][..refs.len() + 1];
        let (x, y) = g.at(bx, by, Mv::default());
        let own: Weighted = (own.at(x, y), weights[0]);
        // Un bloc de poids nul n'ajoute rien : on ne le lit pas.
        let mut used: [Weighted; MAX_REFS] = [(Patch::packed(&[], 0), 0); MAX_REFS];
        let mut n = 0;
        for (&(there, mv), &weight) in refs.iter().zip(&weights[1..]) {
            if weight > 0 {
                let (x, y) = g.at(bx, by, mv[i]);
                used[n] = (there.at(x, y), weight);
                n += 1;
            }
        }
        #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
        if overlap::handles(bsx) {
            return overlap::add_block(to, own, &used[..n], (bsx, bsy));
        }
        with_width!(bsx, degrain_block(&mut block, &mut sums, own, &used[..n], bsx));
        overs_block(to, &block, bsx);
    })
}

/// La moyenne d'un bloc et de ses références : (128 + Σ pixel · poids) >> 8. Les poids font 256 au
/// total et les pixels 255 au plus : la somme, 65 408 au plus, tient sur 16 bits. N est la largeur du
/// bloc quand elle est connue à la compilation, 0 sinon.
#[inline(always)]
pub(super) fn degrain_block<const N: usize>(
    out: &mut [u8],
    sums: &mut [u16],
    own: Weighted,
    refs: &[Weighted],
    width: usize,
) {
    let n = if N > 0 { N } else { width };
    let size = (n, out.len() / n);
    sums.fill(128);
    for &(block, weight) in std::iter::once(&own).chain(refs) {
        for (sums, line) in sums.chunks_exact_mut(n).zip(block.lines(size)) {
            for (sum, &v) in sums.iter_mut().zip(line) {
                *sum += u16::from(v) * weight;
            }
        }
    }
    for (o, &sum) in out.iter_mut().zip(sums.iter()) {
        *o = (sum >> 8) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvtools::compensate::compensate_blocks;
    use crate::mvtools::planes::tests::{interleaved, random_bytes, random_plane};
    use crate::mvtools::vectors::tests::random_vectors;
    use crate::mvtools::{Blocks, SubPixel};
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
                let mut p = random_plane((w, h), (pad, pad), rng);
                p.refine(SubPixel::wiener(pel));
                p
            })
        });
        let mixed = images.each_ref().map(|[u, v]| interleaved(u, v));
        let mv = [(); 2].map(|()| random_vectors(blocks.count(), (pad * pel) as i32 / 2, rng));
        let field =
            VectorField { blocks, pel, chroma: None, valid: true, mv: Vec::new(), coarser: Vec::new() };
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
