//! MRecalculate : reprendre un champ de vecteurs sur d'autres blocs.
//!
//! Des blocs plus petits suivent mieux les contours, mais se trompent plus souvent quand on les
//! cherche seuls. On part donc des vecteurs déjà trouvés avec de grands blocs, et l'on ne cherche de
//! nouveau que là où ils conviennent mal. Tout se passe dans l'image entière : la pyramide a déjà
//! servi.

use super::cost::{BlockSearch, Window};
use super::measure::{Measure, Waves};
use crate::mvtools::Search;
use crate::mvtools::analyse::check_dct;
use crate::mvtools::planes::{SearchClip, Super};
use crate::mvtools::vectors::{Blocks, Mv, VectorClip, VectorField, deepened, neighbour, scaled};
use crate::pixel::Pixel;
use crate::pool::new_block;

/// Les réglages de MRecalculate, qui ont le sens de ceux de MAnalyse (`AnalyseParams`).
#[derive(Clone, Debug)]
pub struct RecalculateParams {
    pub blk: usize,
    pub overlap: usize,
    /// La SAD au-delà de laquelle un bloc se cherche de nouveau.
    pub thsad: i64,
    pub search: Search,
    pub search_param: i32,
    pub lambda: i32,
    pub pnew: i64,
    pub chroma: bool,
    pub dct: i32,
}

/// MRecalculate, avec `smooth=1` : les vecteurs du clip `v`, repris sur les blocs de `prm`. Une image
/// que `v` laisse sans vecteurs le reste.
#[track_caller]
pub fn mrecalculate<P: Pixel>(
    sup: &SearchClip<P>,
    v: &VectorClip,
    prm: &RecalculateParams,
) -> Result<VectorClip, String> {
    check(sup, prm)?;
    let (images, v, prm, len) = (sup.clone(), v.clone(), prm.clone(), sup.node.len());
    let (after, delta) = (v.after, v.delta);
    let node = crate::clip::node(len, move |n| {
        let old = v.node.get(n);
        match neighbour(n, after, delta, len) {
            Some(r) if old.valid => recalculate(&images.node.get(n), &images.node.get(r), &old, &prm),
            _ => {
                let blocks = Blocks::new(images.fmt.w, images.fmt.h, prm.blk, prm.overlap);
                let chroma = images.chroma.filter(|_| prm.chroma);
                VectorField::without_neighbour(blocks, 1, images.pel, chroma, images.fmt.depth)
            }
        }
    });
    Ok(VectorClip { node, after, delta })
}

/// Ce que MVTools refuse, dans ses propres termes ; de sa liste de blocs, le port n'a que les carrés.
fn check<P>(sup: &SearchClip<P>, prm: &RecalculateParams) -> Result<(), String> {
    let refused = if ![4, 8, 16, 32, 64, 128].contains(&prm.blk) {
        "the block size must be 4x4, 8x4, 8x8, 16x2, 16x8, 16x16, 32x16, 32x32, 64x32, 64x64, 128x64, or 128x128."
    } else if prm.overlap > prm.blk / 2 {
        "overlap must be at most half of blksize, overlapv must be at most half of blksizev, \
         and they both need to be at least 0."
    } else if [sup.fmt.ssx, sup.fmt.ssy].iter().any(|&reduction| !prm.overlap.is_multiple_of(1 << reduction)) {
        "The requested overlap is incompatible with the super clip's subsampling."
    } else {
        return check_dct("Recalculate", prm.dct, prm.blk);
    };
    Err(format!("Recalculate: {refused}"))
}

/// Les vecteurs de l'image `src` vers `refp`, en partant du champ `old`.
fn recalculate<P: Pixel>(
    src: &Super<P>,
    refp: &Super<P>,
    old: &VectorField,
    prm: &RecalculateParams,
) -> VectorField {
    let (chroma, depth) = ((prm.chroma && src.finest().uv.is_some()).then_some((src.xr, src.yr)), src.depth);
    let (src, refp) = (src.finest(), refp.finest());
    let (luma, pel) = (&src.luma, src.luma.pel);
    let blocks = Blocks::new(luma.w, luma.h, prm.blk, prm.overlap);
    let enough = scaled(deepened(prm.thsad, depth), prm.blk, chroma);
    let lambda = deepened(prm.lambda.into(), depth) / (pel * pel) as i64;
    let radius = prm.search.radius(prm.search_param);
    // Faute de savoir combien la lumière a changé, une mesure qui en dépend pèse autant que la SAD.
    let waves = Waves::new(prm.dct, 8, prm.blk, depth);
    let mut block = BlockSearch::new(Measure::new(src, refp, prm.blk, chroma, waves), prm.pnew);
    let mut mv = new_block(blocks.count());
    for by in 0..blocks.nby {
        for bx in 0..blocks.nbx {
            let window = Window::new(luma, 0, blocks, bx, by);
            let expected = window.clip(old_vector(old, blocks, bx, by, pel));
            block.enter(bx, by, blocks.step, window);
            block.expect(expected, if by == 0 { 0 } else { lambda });
            block.start_from(expected, 0);
            if block.best.sad > enough {
                block.refine(prm.search, radius);
            }
            mv.push(block.best);
        }
    }
    VectorField { blocks, pel, chroma, depth, valid: true, mv, coarser: Vec::new() }
}

/// Le vecteur que l'ancien champ donne au centre du bloc (bx, by) : ceux des quatre anciens blocs qui
/// l'entourent, mêlés selon leur distance, puis comptés en `pel` parts de pixel.
fn old_vector(old: &VectorField, blocks: Blocks, bx: usize, by: usize, pel: usize) -> Mv {
    let from = old.blocks;
    let step = from.step as i64;
    // Sur un axe : les deux anciens blocs, et de combien on a dépassé le centre du premier.
    let around = |rank: usize, count: usize| {
        let past = (blocks.blk / 2 + blocks.step * rank).saturating_sub(from.blk / 2);
        let first = past / from.step;
        ([first, first + 1].map(|b| b.min(count - 1)), (past % from.step) as i64)
    };
    let (columns, dx) = around(bx, from.nbx);
    let (rows, dy) = around(by, from.nby);
    let mix = |coordinate: fn(&Mv) -> i32| {
        // Les deux rangées comptent en `step`-ièmes, pour ne diviser qu'à la fin ; les divisions vont
        // vers zéro, comme celles de MVTools.
        let [above, below] = rows.map(|row| {
            let [a, b] = columns.map(|column| i64::from(coordinate(&old.mv[row * from.nbx + column])));
            a * step + dx * (b - a)
        });
        let mixed = (above + dy * (below - above) / step) / step;
        ((mixed * pel as i64) >> old.pel.trailing_zeros()) as i32
    };
    Mv { x: mix(|v| v.x), y: mix(|v| v.y), sad: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::{Clip, Format};
    use crate::mvtools::planes::tests::random_bytes;
    use crate::mvtools::{AnalyseParams, SubPixel, analyse_levels, manalyse, msuper_search};
    use crate::pixel::Depth;
    use crate::plane::{Frame, Plane};
    use crate::test_util::Lcg;

    /// Sur la même grille et sans recherche (un seuil plus grand que toute SAD), MRecalculate garde
    /// chaque vecteur, et sur le même clip il retrouve sa SAD.
    #[test]
    fn recalculate_on_the_same_grid_keeps_vectors() {
        let (w, h, wide) = (96, 64, 128);
        let texture = random_bytes(wide * h, &mut Lcg(7));
        // Une texture qui glisse de 3 pixels vers la gauche à chaque image.
        let image = |n: usize| {
            let row = |y: usize, row: &mut [u8]| row.copy_from_slice(&texture[y * wide + 3 * n..][..w]);
            Frame { planes: vec![Plane::from_rows(w, h, row)] }
        };
        let format = Format { w, h, ssx: 0, ssy: 0, planes: 1, depth: Depth::EIGHT };
        let clip = Clip::from_frames(format, (25, 1), (0..4).map(image).collect());
        let pyramid = |levels: usize| msuper_search(&clip, SubPixel::wiener(2), levels, 16, false);
        let params = AnalyseParams::qtgmc(16, 8, 2, 1, false);
        let found = manalyse(&pyramid(analyse_levels(w, h, 16, 8)), true, 1, &params).unwrap();
        let prm = RecalculateParams {
            blk: 16,
            overlap: 8,
            thsad: 1 << 40,
            search: Search::Hex2,
            search_param: 2,
            lambda: 400,
            pnew: 25,
            chroma: false,
            dct: 0,
        };
        let kept = mrecalculate(&pyramid(1), &found, &prm).unwrap();
        for n in 0..3 {
            let (found, kept) = (found.node.get(n), kept.node.get(n));
            assert!(found.valid && kept.valid);
            assert_eq!(found.mv, kept.mv, "image {n}");
            // Le test porte sur de vrais vecteurs : -3 pixels, en demi-pixels.
            let right = found.mv.iter().filter(|v| (v.x, v.y) == (-6, 0)).count();
            assert!(right * 2 > found.mv.len(), "image {n}");
        }
    }
}
