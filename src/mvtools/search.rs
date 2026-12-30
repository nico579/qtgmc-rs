//! La recherche du mouvement sur un niveau de la pyramide (PlaneOfBlocks.cpp).
//!
//! Les blocs se suivent en serpentin, une rangée vers la droite, la suivante vers la gauche :
//! chacun a ainsi un voisin tout juste traité, et deux voisins se déplacent d'ordinaire ensemble.
//! La recherche d'un bloc a trois temps :
//!
//! 1. partir du meilleur des vecteurs plausibles : l'immobilité, le mouvement de toute l'image,
//!    celui du niveau précédent, ceux des voisins et leur médiane ;
//! 2. chercher autour de lui en suivant un motif (`patterns`) ;
//! 3. si le résultat reste mauvais, recommencer plus largement.
//!
//! Le meilleur est celui qui coûte le moins : `cost` dit ce que cela veut dire, et `measure` comment
//! on compare deux blocs. `predict` est ce qu'un niveau apprend au suivant. `rows` fait la même
//! recherche une rangée entière à la fois, là où les réglages s'y prêtent, et `recalculate` reprend
//! un champ de vecteurs sur d'autres blocs.

mod cost;
mod measure;
mod patterns;
mod predict;
mod recalculate;
#[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
mod rows;

pub(super) use predict::{from_coarser, global_motion};
pub use recalculate::{RecalculateParams, mrecalculate};

use super::Search;
use super::planes::{Level, Super};
use super::vectors::{Blocks, Mv};
use crate::pixel::{Depth, Pixel};
use crate::pool::filled;
use cost::{BlockSearch, Window};
use measure::{Measure, Waves};

/// Les règles de la recherche à un niveau : les réglages de MAnalyse, à son échelle
/// (`AnalyseParams`, où chacun est expliqué).
#[derive(Clone, Debug)]
pub(super) struct Rules {
    pub(super) search: Search,
    pub(super) radius: i32,
    pub(super) lambda: i32,
    pub(super) lsad: i64,
    pub(super) pnew: i64,
    pub(super) pzero: i64,
    pub(super) pglobal: i64,
    pub(super) badsad: i64,
    pub(super) badrange: i32,
    pub(super) meander: bool,
    /// Les réductions de la chroma, en largeur et en hauteur, si on la compte.
    pub(super) chroma: Option<(usize, usize)>,
    pub(super) dct: i32,
    /// Ce que pèse, sur 16, la mesure que choisit `dct`, là où elle suit la lumière de l'image.
    pub(super) dct_weight: i64,
}

/// La recherche de tous les blocs d'un niveau.
pub(super) struct LevelSearch<'a, P = u8> {
    src: &'a Level<P>,
    refp: &'a Level<P>,
    depth: Depth,
    level: usize,
    blocks: Blocks,
    rules: Rules,
    /// Est-ce le niveau le plus grossier, dont aucun autre n'a prédit les vecteurs ?
    coarsest: bool,
    /// Un vecteur par bloc. Celui d'un bloc qu'on n'a pas encore cherché est sa prédiction.
    pub(super) vectors: Vec<Mv>,
    /// Le mouvement d'ensemble de l'image. Chaque bloc le ramène dans sa fenêtre, et le laisse
    /// ainsi au suivant, comme MVTools.
    global: Mv,
    /// Combien de blocs il a fallu chercher plus largement. Plus il y en a, moins on le refait.
    bad_blocks: i64,
    /// Ce que la luminance des blocs gagne d'une image à l'autre, sans mouvement, en tout.
    light: i64,
    /// La recherche du bloc en cours.
    block: BlockSearch<'a, P>,
}

/// La recherche d'une rangée entière : son rang, et si on la parcourt vers la droite.
type RowFn<P = u8> = unsafe fn(&mut LevelSearch<P>, usize, bool);

impl<'a, P: Pixel> LevelSearch<'a, P> {
    /// La recherche du niveau `level`, de l'image `src` vers `refp`, en partant des vecteurs
    /// `predicted` ; il n'y en a pas au niveau le plus grossier.
    pub(super) fn new(
        src: &'a Super<P>,
        refp: &'a Super<P>,
        level: usize,
        blocks: Blocks,
        rules: Rules,
        global: Mv,
        predicted: Option<Vec<Mv>>,
    ) -> Self {
        let depth = src.depth;
        let waves = Waves::new(rules.dct, rules.dct_weight, blocks.blk, depth);
        let (src, refp) = (&src.levels[level], &refp.levels[level]);
        let measure = Measure::new(src, refp, blocks.blk, rules.chroma, waves);
        LevelSearch {
            src,
            refp,
            depth,
            level,
            blocks,
            block: BlockSearch::new(measure, rules.pnew),
            rules,
            coarsest: predicted.is_none(),
            vectors: predicted.unwrap_or_else(|| filled(blocks.count(), Mv::default())),
            global,
            bad_blocks: 0,
            light: 0,
        }
    }

    /// Cherche tous les blocs, par rangées entières si `by_rows` le permet et que le niveau s'y
    /// prête.
    pub(super) fn run(&mut self, by_rows: bool) {
        let quick = if by_rows { self.row_search() } else { None };
        for by in 0..self.blocks.nby {
            let forward = by % 2 == 0 || !self.rules.meander;
            if let Some(search_row) = quick {
                // SAFETY : `row_search` l'a choisie pour ce niveau, dont `by` est une rangée.
                unsafe { search_row(self, by, forward) };
                continue;
            }
            for bx in along(self.blocks.nbx, forward) {
                self.search_block(bx, by, forward);
            }
        }
    }

    /// La recherche par rangées, si elle sait mener ce niveau.
    fn row_search(&self) -> Option<RowFn<P>> {
        #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
        return rows::row_search(self);
        #[cfg(not(any(target_feature = "sse2", target_arch = "aarch64")))]
        None
    }

    /// Le bloc `bx` de la rangée `by` (pobPseudoEPZSearch).
    fn search_block(&mut self, bx: usize, by: usize, forward: bool) {
        let index = by * self.blocks.nbx + bx;
        let window = self.window(bx, by);
        let around = self.neighbours(bx, by, forward).map(|v| window.clip(*v));
        // Sur la première rangée, seul le voisin d'avant a déjà un vecteur.
        let middle = if by == 0 { around[0] } else { median(around) };
        let expected = if self.coarsest { middle } else { window.clip(self.vectors[index]) };
        self.global = window.clip(self.global);

        self.block.enter(bx, by, self.blocks.step, window);
        self.block.expect(expected, self.lambda(by, &expected));
        self.block.start_from(Mv::default(), self.rules.pzero);
        self.block.start_from(self.global, self.rules.pglobal);
        self.block.start_from(expected, 0);
        for v in [middle, around[0], around[1], around[2]] {
            self.block.try_known(v.x, v.y);
        }
        self.block.refine(self.rules.search, self.rules.radius);
        if index > 1 && self.block.best.sad > self.bad_sad() {
            self.search_wider();
        }
        self.vectors[index] = self.block.best;
        if self.coarsest && self.rules.dct != 0 {
            self.light += self.block.measure.light_gain();
        }
    }

    /// Rien de ressemblant là où l'on a cherché : on regarde plus loin, autour de l'immobilité, puis
    /// de tout près autour du mieux qu'on ait trouvé.
    fn search_wider(&mut self) {
        self.bad_blocks += 1;
        let pel = self.src.luma.pel as i32;
        let range = self.rules.badrange * pel;
        let block = &mut self.block;
        let found = block.best.sad;
        if range > 0 {
            block.uneven_hexagons(range, 0, 0);
        }
        for radius in (1..-range).step_by(pel as usize) {
            block.square(radius, pel, 0, 0);
            if block.best.sad < found / 4 {
                break;
            }
        }
        let Mv { x, y, .. } = block.best;
        for radius in 1..pel {
            block.square(radius, 1, x, y);
        }
    }

    /// La SAD au-delà de laquelle un bloc se cherche plus largement.
    fn bad_sad(&self) -> i64 {
        self.rules.badsad + self.rules.badsad * self.bad_blocks / 16
    }

    /// L'amende de l'éloignement, d'autant moindre que le vecteur attendu vaut peu. MVTools n'en met
    /// pas à la première rangée.
    #[inline(always)]
    fn lambda(&self, by: usize, expected: &Mv) -> i64 {
        if by == 0 {
            return 0;
        }
        let lsad = self.rules.lsad;
        let trust = lsad as f64 / (lsad + (expected.sad >> 1)) as f64;
        (f64::from(self.rules.lambda) * trust * trust) as i64
    }

    /// Les voisins d'un bloc : celui qu'on vient de traiter, celui du dessus, puis le suivant dans la
    /// rangée du dessous, dont on n'a que la prédiction, ou dans celle du dessus s'il n'y a rien
    /// dessous. Au bord, un vecteur nul.
    #[inline(always)]
    fn neighbours(&self, bx: usize, by: usize, forward: bool) -> [&Mv; 3] {
        const NONE: &Mv = &Mv { x: 0, y: 0, sad: 0 };
        let Blocks { nbx, nby, .. } = self.blocks;
        // Un rang qui passe sous zéro devient immense : il est hors du champ lui aussi.
        let at = |bx: usize, by: usize| if bx < nbx && by < nby { &self.vectors[by * nbx + bx] } else { NONE };
        let (left, right, above) = (bx.wrapping_sub(1), bx + 1, by.wrapping_sub(1));
        let (last, next) = if forward { (left, right) } else { (right, left) };
        [at(last, by), at(bx, above), at(next, if by + 1 < nby { by + 1 } else { above })]
    }

    /// Où doivent rester les vecteurs d'un bloc.
    #[inline(always)]
    fn window(&self, bx: usize, by: usize) -> Window {
        Window::new(&self.src.luma, self.level, self.blocks, bx, by)
    }

    /// Ce que la lumière change d'une image à l'autre, en moyenne par pixel, et 16 au plus : ce que
    /// pèse, aux niveaux suivants, la mesure que choisit `dct`.
    pub(super) fn light_change(&self) -> i64 {
        let pixels = self.blocks.count() * self.blocks.blk * self.blocks.blk;
        (self.light.abs() / pixels as i64).min(16)
    }
}

/// Les blocs d'une rangée, dans l'ordre où on la parcourt.
#[inline(always)]
fn along(nbx: usize, forward: bool) -> impl Iterator<Item = usize> {
    (0..nbx).map(move |i| if forward { i } else { nbx - 1 - i })
}

/// La médiane de trois vecteurs, axe par axe, et la plus grande de leurs SAD.
fn median([a, b, c]: [Mv; 3]) -> Mv {
    let middle = |a: i32, b: i32, c: i32| a.min(b).max(a.max(b).min(c));
    Mv { x: middle(a.x, b.x, c.x), y: middle(a.y, b.y, c.y), sad: a.sad.max(b.sad).max(c.sad) }
}
