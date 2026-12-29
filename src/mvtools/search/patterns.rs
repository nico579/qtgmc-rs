//! Où essayer, autour du meilleur vecteur connu.
//!
//! Tout essayer serait trop long. Chaque recherche suit un motif, un carré, un losange, un hexagone
//! ou une croix, et se recentre sur le meilleur point trouvé. L'ordre des essais est celui de
//! MVTools, jusque dans les diagonales : à coût égal, c'est le premier essayé qui reste.

use super::cost::BlockSearch;
use crate::mvtools::{Mv, Search};
use crate::pixel::Pixel;

/// Un pas, en x et en y ; y va vers le bas.
type Step = (i32, i32);

impl<P: Pixel> BlockSearch<'_, P> {
    /// Améliore le vecteur de départ (pobRefine).
    pub(super) fn refine(&mut self, search: Search, radius: i32) {
        let Mv { x, y, .. } = self.best;
        // radius, radius / 2, radius / 4..., jusqu'à 1.
        let halves = std::iter::successors(Some(radius), |r| Some(r / 2)).take_while(|&r| r > 0);
        match search {
            Search::Onetime => halves.for_each(|length| {
                self.slide((length, 0));
                self.slide((0, length));
            }),
            Search::Nstep => (1..=radius).rev().for_each(|length| self.nstep(length)),
            Search::Logarithmic => halves.for_each(|length| self.diamond(length)),
            Search::Exhaustive => (1..=radius).for_each(|r| self.square(r, 1, x, y)),
            Search::Hex2 => self.hexagon(radius),
            Search::Umh => self.uneven_hexagons(radius, x, y),
            Search::Horizontal => (1..=radius).for_each(|r| self.both_sides((x, y), (r, 0))),
            Search::Vertical => (1..=radius).for_each(|r| self.both_sides((x, y), (0, r))),
        }
    }

    /// Essaie les points `steps` autour de (x, y), dans l'ordre, et rend le rang du dernier qui l'a
    /// emporté : c'est le meilleur.
    #[inline(always)]
    fn try_around(&mut self, (x, y): Step, steps: impl IntoIterator<Item = Step>) -> Option<usize> {
        let mut won = None;
        for (i, (dx, dy)) in steps.into_iter().enumerate() {
            if self.try_new(x + dx, y + dy) {
                won = Some(i);
            }
        }
        won
    }

    /// Le point (x, y) moins le pas, puis plus le pas.
    fn both_sides(&mut self, (x, y): Step, (dx, dy): Step) {
        self.try_new(x - dx, y - dy);
        self.try_new(x + dx, y + dy);
    }

    /// Le tour d'un carré de rayon `r` autour de (x, y), un point tous les `step`, les coins en
    /// dernier (pobExpandingSearch).
    pub(super) fn square(&mut self, r: i32, step: i32, x: i32, y: i32) {
        let mut i = step - r;
        while i < r {
            self.try_new(x + i, y - r);
            self.try_new(x + i, y + r);
            i += step;
        }
        let mut i = step - r;
        while i < r {
            self.try_new(x - r, y + i);
            self.try_new(x + r, y + i);
            i += step;
        }
        self.try_around((x, y), [(-r, -r), (-r, r), (r, -r), (r, r)]);
    }

    /// L'hexagone (pobHex2Search) : tant qu'un sommet améliore, on s'y place, et l'on essaie les
    /// trois sommets nouveaux, celui d'en face et ses deux voisins. Un petit carré termine.
    fn hexagon(&mut self, range: i32) {
        const VERTICES: [Step; 6] = [(-2, 0), (-1, 2), (1, 2), (2, 0), (1, -2), (-1, -2)];
        if range > 1 {
            let mut won = self.try_around((self.best.x, self.best.y), VERTICES);
            for _ in 1..range / 2 {
                let Some(ahead) = won else { break };
                let next = [ahead + 5, ahead, ahead + 1].map(|k| k % 6);
                won = self.try_around((self.best.x, self.best.y), next.map(|k| VERTICES[k])).map(|i| next[i]);
            }
        }
        self.square(1, 1, self.best.x, self.best.y);
    }

    /// Une croix, puis des hexagones de seize points, de plus en plus larges, autour de (x, y) ;
    /// enfin l'hexagone ordinaire autour du meilleur (pobUMHSearch, d'après l'UMH de x264).
    pub(super) fn uneven_hexagons(&mut self, range: i32, x: i32, y: i32) {
        const SIXTEEN: [Step; 16] = [
            (-4, 2),
            (-4, 1),
            (-4, 0),
            (-4, -1),
            (-4, -2),
            (4, -2),
            (4, -1),
            (4, 0),
            (4, 1),
            (4, 2),
            (2, 3),
            (0, 4),
            (-2, 3),
            (-2, -3),
            (0, -4),
            (2, -3),
        ];
        (1..range).step_by(2).for_each(|i| self.both_sides((x, y), (i, 0)));
        (1..range).step_by(2).for_each(|i| self.both_sides((x, y), (0, i)));
        for i in 1..=(range / 4).max(1) {
            self.try_around((x, y), SIXTEEN.map(|(dx, dy)| (dx * i, dy * i)));
        }
        self.hexagon(range);
    }

    /// Les huit points à la distance `length` du meilleur (pobNStepSearch).
    fn nstep(&mut self, length: i32) {
        const EIGHT: [Step; 8] = [(1, 1), (1, 0), (1, -1), (0, -1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];
        self.try_around((self.best.x, self.best.y), EIGHT.map(|(dx, dy)| (dx * length, dy * length)));
    }

    /// Un pas de chaque côté du meilleur, sur un axe ; puis d'autres du côté qui améliore, tant qu'il
    /// améliore (pobOneTimeSearch).
    fn slide(&mut self, (dx, dy): Step) {
        let from = (self.best.x, self.best.y);
        let toward = match self.try_around(from, [(-dx, -dy), (dx, dy)]) {
            Some(0) => (-dx, -dy),
            Some(_) => (dx, dy),
            None => return,
        };
        while self.try_new(self.best.x + toward.0, self.best.y + toward.1) {}
    }

    /// Le losange, un pas de `length` à chaque fois, tant qu'il améliore (pobDiamondSearch).
    fn diamond(&mut self, length: i32) {
        let mut toward = Some(ANYWHERE);
        while let Some(last) = toward {
            toward = self.diamond_step(length, last);
        }
    }

    /// Un tour de losange, après un pas dans la direction `last` : on essaie d'abord de continuer
    /// tout droit et, si cela réussit, de part et d'autre du point atteint ; sinon, les diagonales de
    /// ce côté-là. Rend la direction du dernier pas qui ait réussi.
    fn diamond_step(&mut self, length: i32, last: Step) -> Option<Step> {
        const RIGHT: Step = (1, 0);
        const LEFT: Step = (-1, 0);
        const DOWN: Step = (0, 1);
        const UP: Step = (0, -1);
        let mut toward = None;
        let from = self.best;
        for (dx, dy) in [RIGHT, LEFT, DOWN, UP] {
            let onward = last == ANYWHERE || dx * last.0 + dy * last.1 > 0;
            if onward && self.try_new(from.x + dx * length, from.y + dy * length) {
                toward = Some((dx, dy));
            }
        }
        let then = match toward {
            Some((0, _)) => &[RIGHT, LEFT][..],
            Some(_) => &[DOWN, UP],
            None => diagonals(last),
        };
        let from = self.best;
        for &(dx, dy) in then {
            if self.try_new(from.x + dx * length, from.y + dy * length) {
                toward = Some((dx, dy));
            }
        }
        toward
    }
}

/// Au premier tour de losange, toutes les directions se valent.
const ANYWHERE: Step = (0, 0);

/// Les diagonales à essayer après un pas dans la direction `last` ; leur ordre est celui du `switch`
/// de MVTools.
fn diagonals(last: Step) -> &'static [Step] {
    match last {
        (1, 0) => &[(1, 1), (1, -1)],
        (-1, 0) => &[(-1, 1), (-1, -1)],
        (0, 1) => &[(1, 1), (-1, 1)],
        (0, -1) => &[(1, -1), (-1, -1)],
        (1, 1) => &[(1, 1), (-1, 1), (1, -1)],
        (-1, 1) => &[(1, 1), (-1, 1), (-1, -1)],
        (1, -1) => &[(1, 1), (-1, -1), (1, -1)],
        (-1, -1) => &[(-1, -1), (-1, 1), (1, -1)],
        _ => &[(1, 1), (-1, 1), (1, -1), (-1, -1)],
    }
}
