//! MDegrain et MCompensate par bandes, quand les blocs se recouvrent de moitié : c'est ce que demandent
//! les sept premiers préréglages.
//!
//! Chaque pixel est alors la somme de quatre blocs, ni plus ni moins. Les ajouter un par un, comme
//! MVTools et comme `overlap`, c'est relire et récrire quatre fois la même somme. Découpons plutôt
//! l'image en bandes hautes d'un demi-bloc. Il n'y passe que deux rangées de blocs, l'une par sa moitié
//! basse, l'autre par sa moitié haute, et chaque bloc de l'une y est posé sur un bloc de l'autre.
//!
//! ```text
//! la bande    | tuile 0 | tuile 1 | tuile 2 | tuile 3 |
//! les blocs   |======== 0 ========|======== 2 ========|
//!                       |======== 1 ========|
//! ```
//!
//! Le noyau avance de gauche à droite, par tuiles larges d'un demi-bloc. À chacune commencent deux
//! blocs, un de chaque rangée : leur moitié gauche s'ajoute à ce que les deux précédents ont laissé,
//! et la tuile, qui est finie, s'écrit ; leur moitié droite attend la suivante. Chaque pixel ne s'écrit
//! qu'une fois. L'idée vient de neo-mv, qui compose ainsi son MCompensate (ComposeDirectTiledHalf) ;
//! l'étendre à MDegrain est propre au port.
//!
//! Les pixels sont, à l'octet près, ceux que donne `overlap` : les mêmes termes, tronqués un par un,
//! s'ajoutent dans un autre ordre, et leur somme tient toujours sur 16 bits.
//!
//! Ce fichier découpe les plans en bandes et y trouve les blocs. `avx2` et `neon` composent une bande,
//! chacun dans les instructions de son processeur ; U et V entrelacés n'y font qu'un bloc, de même
//! largeur en octets que ceux de la luma.

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "x86_64")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

use super::overlap::{Grid, OverlapWindows, put_line};
use super::planes::Layout;
use super::{Mv, PelPlane};
use crate::plane::Plane;
use kernels::{Block, Windows};

/// Les grilles que traite ce module, sur ce processeur.
pub(super) fn handles(g: &Grid) -> bool {
    let halved = (2 * g.ovx, 2 * g.ovy) == (g.bsx, g.bsy);
    halved && matches!(g.bsx, 16 | 32) && g.nbx >= 2 && kernels::handles(g.bsy)
}

/// Ce que rend `degrain_blocks`, pour 2, 4 ou 6 références.
pub(super) fn degrain<const C: usize>(
    src: [&Plane; C],
    own: &PelPlane<C>,
    refs: &[(&PelPlane<C>, &[Mv])],
    weights: &[u16],
    g: &Grid,
) -> [Plane; C] {
    let degrain = match (g.bsx, refs.len()) {
        (16, 2) => degrain_n::<C, 16, 2>,
        (16, 4) => degrain_n::<C, 16, 4>,
        (16, 6) => degrain_n::<C, 16, 6>,
        (32, 2) => degrain_n::<C, 32, 2>,
        (32, 4) => degrain_n::<C, 32, 4>,
        (32, 6) => degrain_n::<C, 32, 6>,
        (w, r) => unreachable!("blocs de {w} octets, {r} références"),
    };
    degrain(src, own, refs, weights, g)
}

fn degrain_n<const C: usize, const W: usize, const R: usize>(
    src: [&Plane; C],
    own: &PelPlane<C>,
    refs: &[(&PelPlane<C>, &[Mv])],
    weights: &[u16],
    g: &Grid,
) -> [Plane; C] {
    let refs: [_; R] = refs.try_into().expect("R références");
    let (places, vectors, nbx) = (Places::new(own, refs.map(|r| r.0), g), refs.map(|r| r.1), g.nbx);
    strips::<C, W, R, true>(src, own, g, move |bx, by, here| {
        let i = by * nbx + bx;
        let weights = &weights[i * (R + 1)..][..R + 1];
        Block::mix(here, weights, |k| places.address(k, (bx, by), vectors[k][i]))
    })
}

/// Ce que rend `compensate_blocks`.
pub(super) fn compensate<const C: usize>(
    src: [&Plane; C],
    refp: &PelPlane<C>,
    own: Option<&PelPlane<C>>,
    mv: &[Mv],
    thsad: i64,
    g: &Grid,
) -> [Plane; C] {
    let compensate = if g.bsx == 16 { compensate_n::<C, 16> } else { compensate_n::<C, 32> };
    compensate(src, refp, own, mv, thsad, g)
}

fn compensate_n<const C: usize, const W: usize>(
    src: [&Plane; C],
    refp: &PelPlane<C>,
    own: Option<&PelPlane<C>>,
    mv: &[Mv],
    thsad: i64,
    g: &Grid,
) -> [Plane; C] {
    // Si l'image courante manque, c'est qu'aucun bloc ne la demande.
    let (places, nbx) = (Places::new(refp, [refp, own.unwrap_or(refp)], g), g.nbx);
    strips::<C, W, 1, false>(src, refp, g, move |bx, by, _| {
        let v = mv[by * nbx + bx];
        let (from, v) = if v.sad < thsad { (0, v) } else { (1, Mv::default()) };
        Block::copy(places.address(from, (bx, by), v))
    })
}

/// N plans où prendre les blocs d'une grille. Ils ont la même taille : ce qui sert à trouver un bloc
/// dans l'un sert pour tous, et ne se calcule qu'une fois.
#[derive(Clone, Copy)]
struct Places<'a, const C: usize, const N: usize> {
    planes: [&'a [Vec<u8>]; N],
    layout: Layout<C>,
    grid: Grid,
}

impl<'a, const C: usize, const N: usize> Places<'a, C, N> {
    /// Des plans de la taille d'`own`, celui de l'image courante.
    fn new(own: &PelPlane<C>, planes: [&'a PelPlane<C>; N], g: &Grid) -> Self {
        let layout = own.layout();
        assert!(planes.iter().all(|plane| plane.layout() == layout), "des plans de tailles différentes");
        Places { planes: planes.map(|plane| &plane.sub[..]), layout, grid: *g }
    }

    /// L'adresse du bloc (bx, by) du plan de rang k, au bout du vecteur `v`.
    #[inline(always)]
    fn address(&self, k: usize, (bx, by): (usize, usize), v: Mv) -> *const u8 {
        let (x, y) = self.grid.at(bx, by, v);
        self.layout.patch(self.planes[k], x, y).address((self.grid.bsx, self.grid.bsy))
    }
}

/// Une rangée de blocs, pris chacun dans R images.
#[derive(Clone)]
struct Row<const R: usize> {
    blocks: Vec<Block<R>>,
    /// Le rang de sa première fenêtre, comme le donne `OverlapWindows::row`, ou `NO_WINDOWS`.
    windows: usize,
}

/// Le rang de la première des trois fenêtres nulles, qui suivent les neuf autres. Une rangée de blocs
/// manque au-dessus de l'image, et une au-dessous : le noyau y lit des blocs quelconques, dont ces
/// fenêtres ne gardent rien.
const NO_WINDOWS: usize = 9;

impl<const R: usize> Row<R> {
    /// Prend ses blocs, un tous les `step` octets : `block(bx, ici)` donne celui de rang bx, `ici` étant
    /// l'adresse de la source sous lui, dont `own` donne les lignes depuis le premier.
    ///
    /// La boucle a une fonction pour elle seule, et `block` emporte ce qu'il lui faut par copie (`move`) :
    /// elle garde ainsi dans ses registres ce qui ne change pas d'un bloc à l'autre, au lieu de le relire.
    #[inline(never)]
    fn fill(&mut self, own: &[u8], step: usize, block: impl Fn(usize, *const u8) -> Block<R>) {
        for (bx, b) in self.blocks.iter_mut().enumerate() {
            *b = block(bx, own[bx * step..].as_ptr());
        }
    }
}

/// Une bande à composer, de `rows` lignes : la moitié basse des blocs de `above`, la moitié haute de
/// ceux de `below`, qui portent la source sous elle. Les lignes de tous les blocs, et celles de la
/// source, se suivent tous les `pitch`.
struct Strip<'a, const R: usize> {
    rows: usize,
    above: &'a Row<R>,
    below: &'a Row<R>,
    pitch: usize,
}

/// Les plans recomposés, bande par bande. Les blocs font W octets de large ; `block(bx, by, ici)` dit
/// où prendre chacun, `ici` étant l'adresse, dans `own`, de la source sous lui. MIX distingue MDegrain,
/// qui les moyenne avec elle, de MCompensate.
fn strips<const C: usize, const W: usize, const R: usize, const MIX: bool>(
    src: [&Plane; C],
    own: &PelPlane<C>,
    g: &Grid,
    block: impl Fn(usize, usize, *const u8) -> Block<R> + Copy,
) -> [Plane; C] {
    let ((width, height), rows, own) = (g.covered(), g.bsy / 2, own.at(0, 0));
    assert!(handles(g) && g.bsx == W && width <= own.pitch && height <= src[0].h);
    let mut places = OverlapWindows::of(g);
    places.win.resize(NO_WINDOWS + 3, vec![0; W * g.bsy]);
    let windows = Windows::new(&places.win, W);
    let mut band = vec![0u8; rows * width];
    let mut out = src.map(|p| Vec::with_capacity(p.data.len()));
    let absent = Row { blocks: vec![Block::copy(own.address((width, height))); g.nbx], windows: NO_WINDOWS };
    let (mut above, mut below) = (absent.clone(), absent);
    for by in 0..=g.nby {
        let y = by * rows;
        let here = &own.plane[own.start + y * own.pitch..];
        if by < g.nby {
            below.windows = places.row(by, g.nby);
            below.fill(here, W / 2, move |bx, here| block(bx, by, here));
        } else {
            below.windows = NO_WINDOWS;
            below.fill(here, W / 2, |_, here| Block::copy(here));
        }
        let strip = Strip { rows, above: &above, below: &below, pitch: own.pitch };
        // SAFETY : le processeur a les instructions voulues, `handles` l'a dit, et la bande compte
        // `rows` lignes. `Patch::address` a vérifié que chaque bloc est dans son plan, et la source
        // entière dans le sien.
        unsafe { kernels::strip::<W, R, MIX>(band.as_mut_ptr(), &strip, &windows) };
        for (line, y) in band.chunks_exact(width).zip(y..) {
            put_line(line, src, y, &mut out);
        }
        std::mem::swap(&mut above, &mut below);
    }
    for (o, p) in out.iter_mut().zip(src) {
        o.extend_from_slice(&p.data[height * p.w..]);
    }
    out.map(|data| Plane::from_vec(src[0].w, src[0].h, data))
}

#[cfg(test)]
mod tests {
    use super::super::compensate::compensate_blocks;
    use super::super::degrain::{degrain_blocks, normalise_weights};
    use super::super::planes::tests::random_bytes;
    use super::super::{Blocks, SubPixel, VectorField};
    use super::*;
    use crate::test_util::Lcg;

    /// Ce qui distingue un essai d'un autre, outre le nombre d'octets par pixel.
    #[derive(Clone, Copy, Debug)]
    struct Case {
        blk: usize,
        /// La réduction de la chroma, en largeur et en hauteur.
        reduced: (usize, usize),
        blocks: (usize, usize),
        /// Ce que les blocs ne couvrent pas, à droite et en bas.
        margins: (usize, usize),
        /// Tous les pixels à 255 : les sommes sont alors les plus grandes.
        white: bool,
    }

    /// Les bandes rendent ce que rend le calcul bloc par bloc : luma et chroma de chaque format, avec
    /// des marges à droite et en bas, et sur une image toute blanche.
    #[test]
    fn strips_match_blocks() {
        if !kernels::handles(16) {
            return;
        }
        let luma = [(16, (1, 1)), (32, (1, 1))];
        let chroma =
            [(8, (1, 1)), (16, (2, 2)), (16, (2, 1)), (16, (1, 1)), (32, (2, 2)), (32, (2, 1)), (32, (4, 1))];
        let mut rng = Lcg(53);
        // Une et deux rangées comprises, où la même bande touche le haut et le bas.
        for blocks in [(2, 3), (3, 5), (5, 4), (4, 1), (2, 2)] {
            for margins in [(0, 0), (1, 1), (6, 3)] {
                for white in [false, true] {
                    for (blk, reduced) in luma {
                        check::<1>(Case { blk, reduced, blocks, margins, white }, &mut rng);
                    }
                    for (blk, reduced) in chroma {
                        check::<2>(Case { blk, reduced, blocks, margins, white }, &mut rng);
                    }
                }
            }
        }
    }

    /// Compare les bandes au calcul bloc par bloc, pour MDegrain1 à 3 et MCompensate, avec des vecteurs
    /// jusqu'au bord des marges.
    fn check<const C: usize>(case: Case, rng: &mut Lcg) {
        let Case { blk, reduced: (sx, sy), blocks: (nbx, nby), margins, white } = case;
        let (step, pel, pad) = (blk / 2, 2, 8);
        let (w, h) = ((nbx + 1) * step / sx + margins.0, (nby + 1) * step / sy + margins.1);
        let blocks = Blocks { nbx, nby, blk, step };
        let field = VectorField { blocks, pel, chroma: None, valid: true, mv: Vec::new(), coarser: Vec::new() };
        let g = Grid::new(&field, sx, sy, C);
        assert!(handles(&g), "{case:?}");

        let mut bytes = |n: usize| if white { vec![255; n] } else { random_bytes(n, rng) };
        let src = [(); C].map(|()| Plane::from_vec(w, h, bytes(w * h)));
        let src = src.each_ref();
        let planes = [(); 7].map(|()| {
            let (pitch, rows) = (C * (w + 2 * pad), h + 2 * pad);
            let sub = vec![bytes(pitch * rows)];
            let mut plane = PelPlane::<C> { w, h, hpad: pad, vpad: pad, pitch, rows, pel: 1, sub };
            plane.refine(SubPixel::wiener(pel));
            plane
        });
        // Une SAD sur trois atteint le seuil : MCompensate garde alors le bloc de l'image courante.
        let thsad = 100_000;
        let reach = (pad * pel) as i32;
        let mut around = |n: i32| rng.below(2 * n as u64 + 1) as i32 - n;
        let vectors = [(); 6].map(|()| -> Vec<Mv> {
            let mut vector = |_| Mv { x: around(reach), y: around(reach), sad: thsad + i64::from(around(1)) };
            (0..nbx * nby).map(&mut vector).collect()
        });

        let refs: Vec<(&PelPlane<C>, &[Mv])> = planes.iter().zip(&vectors).map(|(p, v)| (p, &v[..])).collect();
        let (refs, own) = (&refs[..6], &planes[6]);
        for refs in [&refs[..2], &refs[..4], refs] {
            let weights = random_weights(nbx * nby, refs.len(), rng);
            let (got, want) =
                (degrain(src, own, refs, &weights, &g), degrain_blocks(src, own, refs, &weights, &g));
            assert!(got == want, "MDegrain à {} références, {C} octets, {case:?}", refs.len());
        }
        let (there, here, mv) = (&planes[0], Some(&planes[1]), &vectors[0]);
        let got = compensate(src, there, here, mv, thsad, &g);
        assert!(got == compensate_blocks(src, there, here, mv, thsad, &g), "MCompensate, {C} octets, {case:?}");
    }

    /// Les poids de `n` blocs. Un poids brut de 1 se tronque à zéro, un poids de 2 à un, et un bloc sur
    /// quatre n'a aucune référence.
    fn random_weights(n: usize, refs: usize, rng: &mut Lcg) -> Vec<u16> {
        let mut weights = vec![0u16; n * (refs + 1)];
        for block in weights.chunks_exact_mut(refs + 1) {
            let used = rng.below(4) > 0;
            let mut raw = |_| if used { [0, 1, 2, 90, 200, 256][rng.below(6) as usize] } else { 0 };
            normalise_weights(&(0..refs).map(&mut raw).collect::<Vec<i32>>(), block);
        }
        weights
    }
}
