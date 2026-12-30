//! MCompensate : une image voisine, recomposée à la place de l'image courante.
//!
//! Chaque bloc vient de l'endroit où la recherche l'a trouvé. On obtient l'image voisine telle qu'elle
//! serait si rien n'avait bougé entre les deux, et l'on peut alors les comparer pixel à pixel.

use super::overlap::{Adder, Grid, obmc_planes};
use super::planes::{Level, PelPlane, Super, SuperClip};
#[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
use super::strips;
use super::{Mv, VectorClip, VectorField};
use crate::clip::Clip;
use crate::pixel::Pixel;
use crate::plane::{Frame, Plane};
use std::sync::Arc;

/// MCompensate : l'image où mène chaque champ de vecteurs, recomposée (voir `compensate`).
#[track_caller]
pub fn mcompensate<P: Pixel>(
    sup: &SuperClip<P>,
    vectors: &VectorClip,
    thsad: i64,
    thscd1: i64,
    thscd2: i64,
) -> Clip<P> {
    let (c, sup, vectors) = (&sup.clip, sup.clone(), vectors.clone());
    Clip::new(c.fmt, c.fps, c.len(), move |n| {
        let (here, field) = (sup.clip.get(n), vectors.node.get(n));
        let there = sup.node.get(vectors.reference(n).unwrap_or(n));
        compensate(&here, &there, || sup.node.get(n), &field, thsad, thscd1, thscd2)
    })
}

/// L'image `there`, recomposée à la place de `src` en suivant les vecteurs du champ. Un bloc dont la
/// SAD atteint `thsad` garde les pixels de l'image courante, pris dans son super clip : `here`, que
/// l'on n'appelle que s'il sert. Quand la scène a changé, `src` passe telle quelle.
///
/// Sans recouvrement, MVTools v24 se trompe (CopyCode.cpp prend la largeur du bloc pour l'écart de deux
/// lignes) : il n'écrit que la première ligne de chaque rangée de blocs, et laisse sous elle ce que
/// contenait la mémoire. Le port fait la copie voulue.
pub fn compensate<P: Pixel>(
    src: &Frame<P>,
    there: &Super<P>,
    here: impl FnOnce() -> Arc<Super<P>>,
    field: &VectorField,
    thsad: i64,
    thscd1: i64,
    thscd2: i64,
) -> Frame<P> {
    if !field.usable(thscd1, thscd2) {
        return src.clone();
    }
    let thsad = field.thsad(thsad, thscd1);
    let here = field.mv.iter().any(|v| v.sad >= thsad).then(here);
    let (refp, own) = (there.finest(), here.as_deref().map(Super::finest));
    let grid = Grid::new(field, 1, 1, 1);
    let luma = compensate_planes([&src.planes[0]], &refp.luma, own.map(|l| &l.luma), &field.mv, thsad, &grid);
    let mut planes = Vec::from(luma);
    match (&src.planes[1..], &refp.uv) {
        ([u, v], Some(uv)) => {
            let own = own.map(Level::chroma);
            let grid = Grid::new(field, there.xr, there.yr, 2);
            planes.extend(compensate_planes([u, v], uv, own, &field.mv, thsad, &grid));
        }
        // D'un super clip sans chroma, MVTools ne compense que la luma, et rend la chroma telle que
        // la mémoire la contenait. QTGMC ne la lit pas ; le port recopie celle de la source.
        (chroma, _) => planes.extend_from_slice(chroma),
    }
    Frame { planes }
}

/// Un plan de luma (C = 1) ou les deux de la chroma (C = 2) : les blocs de `refp`, ou ceux de l'image
/// courante, `own`, quand la SAD atteint `thsad`.
fn compensate_planes<P: Pixel, const C: usize>(
    src: [&Plane<P>; C],
    refp: &PelPlane<P, C>,
    own: Option<&PelPlane<P, C>>,
    mv: &[Mv],
    thsad: i64,
    g: &Grid,
) -> [Plane<P>; C] {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let Some(compensate) = strips::compensate(g) {
        return compensate(src, refp, own, mv, thsad, g);
    }
    compensate_blocks(src, refp, own, mv, thsad, g)
}

/// `compensate_planes`, vu comme une valeur.
#[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
pub(super) type Compensate<P, const C: usize> =
    fn([&Plane<P>; C], &PelPlane<P, C>, Option<&PelPlane<P, C>>, &[Mv], i64, &Grid) -> [Plane<P>; C];

/// `compensate_planes` un bloc après l'autre, comme MVTools : toutes les grilles, sur tout processeur.
pub(super) fn compensate_blocks<P: Pixel, const C: usize>(
    src: [&Plane<P>; C],
    refp: &PelPlane<P, C>,
    own: Option<&PelPlane<P, C>>,
    mv: &[Mv],
    thsad: i64,
    g: &Grid,
) -> [Plane<P>; C] {
    let mut blocks = Adder::new(g);
    obmc_planes(src, g, |bx, by, to| {
        let v = mv[by * g.nbx + bx];
        let (from, v) = if v.sad < thsad { (refp, v) } else { (own.expect("les blocs d'ici"), Mv::default()) };
        let (x, y) = g.at(bx, by, v);
        blocks.add(to, (from.at(x, y), 256), &[]);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvtools::{Blocks, SubPixel};
    use crate::pixel::Depth;

    /// MCompensate prend chaque bloc dans l'autre image, au bout de son vecteur, sauf quand sa SAD
    /// atteint le seuil : il garde alors celui de l'image courante.
    #[test]
    fn compensate_keeps_current_block_above_thsad() {
        let (w, h, bs) = (32, 32, 8);
        let frame = |seed: usize| Frame {
            planes: vec![Plane::from_rows(w, h, |y, row: &mut [u8]| {
                for (x, p) in row.iter_mut().enumerate() {
                    *p = ((x * 7 + y * 13 + seed) % 251) as u8;
                }
            })],
        };
        let (cur, refr) = (frame(1), frame(100));
        let sup = |f: &Frame| Arc::new(Super::new(&f.planes, SubPixel::wiener(1), 1, bs, (1, 1), Depth::EIGHT));
        let blocks = Blocks::new(w, h, bs, 0);
        let mut mv = vec![Mv::default(); blocks.count()];
        mv[5].sad = 10_000;
        mv[6] = Mv { x: 2, y: -1, sad: 9_999 };
        let unset = VectorField::without_neighbour(blocks, 1, 1, None, Depth::EIGHT);
        let field = VectorField { valid: true, mv, ..unset };
        let out = compensate(&cur, &sup(&refr), || sup(&cur), &field, 10_000, 400, 130);
        for y in 0..h {
            for x in 0..w {
                let want = match (y / bs) * blocks.nbx + x / bs {
                    5 => cur.planes[0].data[y * w + x],
                    6 => refr.planes[0].data[(y - 1) * w + x + 2],
                    _ => refr.planes[0].data[y * w + x],
                };
                assert_eq!(out.planes[0].data[y * w + x], want, "({x}, {y})");
            }
        }
    }
}
