//! Ce que coûte un vecteur.
//!
//! Un vecteur est bon s'il mène à un bloc qui ressemble : son coût est d'abord la SAD des deux
//! blocs, ou ce que `measure` met à sa place. Mais sur un mur uni, tous les blocs se valent, et le
//! grain ferait gagner n'importe lequel. De deux vecteurs qui se valent, le plus vraisemblable est
//! celui qui ressemble à ses voisins. Au coût s'ajoutent donc une amende, `lambda` fois le carré de
//! la distance au vecteur attendu, et un droit d'entrée, `pnew`, pour tout vecteur nouveau.

use super::measure::Measure;
use crate::mvtools::planes::PelPlane;
use crate::mvtools::vectors::{Blocks, Mv};
use crate::pixel::Pixel;

/// Où doivent rester les vecteurs d'un bloc, sur chaque axe, les deux bornes comprises.
#[derive(Clone, Copy, Debug)]
pub(super) struct Window {
    pub(super) x: [i32; 2],
    pub(super) y: [i32; 2],
}

impl Window {
    /// La fenêtre du bloc (bx, by) : il peut sortir de l'image, mais non de ses marges, dont chaque
    /// niveau de la pyramide ne permet plus que la moitié.
    #[inline(always)]
    pub(super) fn new<P>(plane: &PelPlane<P>, level: usize, blocks: Blocks, bx: usize, by: usize) -> Window {
        let pel = plane.pel as i32;
        let axis = |length: usize, margin: usize, rank: usize| {
            let (margin, before) = ((margin >> level) as i32, (blocks.step * rank) as i32);
            let after = length as i32 - blocks.blk as i32 - before;
            [-pel * (before + margin), pel * (after + margin) - 1]
        };
        Window { x: axis(plane.w, plane.hpad, bx), y: axis(plane.h, plane.vpad, by) }
    }

    #[inline(always)]
    fn contains(&self, x: i32, y: i32) -> bool {
        self.x[0] <= x && x <= self.x[1] && self.y[0] <= y && y <= self.y[1]
    }

    /// Le vecteur, ramené dans la fenêtre. Dans une très petite image elle peut être vide : c'est
    /// alors la borne haute, celle qui passe en dernier.
    #[inline(always)]
    pub(super) fn clip(&self, v: Mv) -> Mv {
        let into = |v: i32, [least, most]: [i32; 2]| v.max(least).min(most);
        Mv { x: into(v.x, self.x), y: into(v.y, self.y), sad: v.sad }
    }
}

/// La recherche d'un bloc : ce qu'on y compare, ce que tout y coûte, et le meilleur vecteur trouvé.
pub(super) struct BlockSearch<'a, P = u8> {
    pub(super) measure: Measure<'a, P>,
    /// Ce que paie un vecteur nouveau, en 256es de sa SAD.
    pnew: i64,
    window: Window,
    /// Le vecteur attendu, et l'amende de l'éloignement, en 256es.
    expected: Mv,
    lambda: i64,
    /// Le meilleur vecteur, avec sa SAD, et ce qu'il coûte.
    pub(super) best: Mv,
    cost: i64,
}

impl<'a, P: Pixel> BlockSearch<'a, P> {
    pub(super) fn new(measure: Measure<'a, P>, pnew: i64) -> Self {
        let window = Window { x: [0; 2], y: [0; 2] };
        let (expected, best) = (Mv::default(), Mv::default());
        BlockSearch { measure, pnew, window, expected, lambda: 0, best, cost: 0 }
    }

    /// Passe au bloc (bx, by), les blocs se suivant tous les `step` pixels.
    pub(super) fn enter(&mut self, bx: usize, by: usize, step: usize, window: Window) {
        self.measure.enter(bx, by, step);
        self.window = window;
        self.cost = i64::MAX;
    }

    /// Fixe le vecteur attendu, et ce que coûte de s'en éloigner.
    pub(super) fn expect(&mut self, expected: Mv, lambda: i64) {
        (self.expected, self.lambda) = (expected, lambda);
    }

    /// Essaie un vecteur dont on ne regarde pas l'éloignement ; il paie `toll` 256es de sa SAD.
    #[inline(always)]
    pub(super) fn start_from(&mut self, v: Mv, toll: i64) {
        let sad = self.measure.whole(v.x, v.y);
        let cost = sad + ((toll * sad) >> 8);
        if cost < self.cost {
            (self.best, self.cost) = (Mv { sad, ..v }, cost);
        }
    }

    /// Essaie un vecteur que l'on tient d'un voisin (pobCheckMV0) : il ne paie que son éloignement.
    #[inline(always)]
    pub(super) fn try_known(&mut self, x: i32, y: i32) {
        self.try_vector::<false>(x, y);
    }

    /// Essaie un vecteur nouveau (pobCheckMV), et dit s'il devient le meilleur.
    #[inline(always)]
    pub(super) fn try_new(&mut self, x: i32, y: i32) -> bool {
        self.try_vector::<true>(x, y)
    }

    /// Le coût s'additionne terme à terme, et l'on s'arrête dès qu'il atteint celui du meilleur : un
    /// vecteur trop éloigné ne coûte pas même une SAD.
    #[inline(always)]
    fn try_vector<const NEW: bool>(&mut self, x: i32, y: i32) -> bool {
        if !self.window.contains(x, y) {
            return false;
        }
        let toll = if NEW { self.pnew } else { 0 };
        let priced = |sad: i64| sad + ((toll * sad) >> 8);
        let (dx, dy) = (i64::from(self.expected.x - x), i64::from(self.expected.y - y));
        let mut cost = (self.lambda * (dx * dx + dy * dy)) >> 8;
        if cost >= self.cost {
            return false;
        }
        let luma = if NEW { self.measure.luma(x, y) } else { self.measure.luma_once(x, y) };
        cost += priced(luma);
        if cost >= self.cost {
            return false;
        }
        let chroma = self.measure.chroma(x, y);
        cost += priced(chroma);
        if cost >= self.cost {
            return false;
        }
        (self.best, self.cost) = (Mv { x, y, sad: luma + chroma }, cost);
        true
    }
}
