//! La recherche de MAnalyse, une rangée de blocs à la fois.
//!
//! `LevelSearch::search_block` sait tout faire, un vecteur après l'autre, et c'est elle qui fait foi.
//! Mais avec les réglages de QTGMC, chaque bloc suit le même chemin : sept vecteurs de départ, puis
//! un hexagone et un carré dans l'image entière, un ou deux tours de carré dans les autres. On peut
//! donc écrire ce chemin d'un trait, dans une seule fonction qui garde tout en registres, et juger
//! les vecteurs par lots de huit.
//!
//! Le résultat est le même. MVTools prend tout vecteur strictement moins cher que les précédents : à
//! la fin d'un lot, il tient donc le moins cher et, à coût égal, le premier. Ses arrêts anticipés n'y
//! changent rien, puisque aucun terme d'un coût n'est négatif. Un bloc qui sort de l'ordinaire est
//! rendu à `search_block`, qui le reprend depuis le début.
//!
//! Trois idées viennent de x264 (me.c et sad-a.asm) : comparer un bloc à plusieurs autres en une
//! passe, ranger le rang d'un vecteur dans les bits bas de son coût, et ne calculer qu'une fois les
//! vecteurs de départ répétés, ce que fait aussi MVUtensils.
//!
//! Ce fichier dit quand ce chemin vaut, et parcourt la rangée. `avx2` et `neon` y cherchent chaque
//! bloc, dans les instructions de leur processeur.

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(test)]
mod tests;
#[cfg(target_arch = "x86_64")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

use super::{LevelSearch, RowFn, Rules, along};
use crate::mvtools::planes::PelPlane;
use crate::mvtools::{Mv, Search};

/// Ce qui suit les vecteurs de départ.
#[derive(Clone, Copy, PartialEq)]
enum Refine {
    /// L'hexagone, puis un tour de carré.
    Hexagon,
    /// Le tour de carré seul : un rayon de 1, dans l'une ou l'autre recherche.
    Square,
    /// Deux tours de carré.
    Rings,
}

impl Refine {
    fn of(rules: &Rules) -> Option<Refine> {
        match (rules.search, rules.radius) {
            (Search::Hex2 | Search::Exhaustive, 1) => Some(Refine::Square),
            (Search::Hex2, 2 | 3) => Some(Refine::Hexagon),
            (Search::Exhaustive, 2) => Some(Refine::Rings),
            _ => None,
        }
    }

    /// Jusqu'où, sur chaque axe, on peut s'éloigner du départ.
    fn reach(self) -> i32 {
        match self {
            Refine::Hexagon => 3,
            Refine::Square => 1,
            Refine::Rings => 2,
        }
    }
}

/// Huit points autour du meilleur vecteur, [x, y], dans l'ordre où MVTools les essaie.
type Lot = [[i16; 2]; 8];

/// Les lots, chacun sous son numéro.
const LOTS: [Lot; 4] = [
    // L'hexagone, dont le dernier point est répété.
    [[-2, 0], [-1, 2], [1, 2], [2, 0], [1, -2], [-1, -2], [-1, -2], [-1, -2]],
    // Le premier tour de carré.
    [[0, -1], [0, 1], [-1, 0], [1, 0], [-1, -1], [-1, 1], [1, -1], [1, 1]],
    // Le second, en deux lots.
    [[-1, -2], [-1, 2], [0, -2], [0, 2], [1, -2], [1, 2], [-2, -1], [2, -1]],
    [[-2, 0], [2, 0], [-2, 1], [2, 1], [-2, -2], [-2, 2], [2, -2], [2, 2]],
];
const HEXAGON: usize = 0;
const SQUARE: usize = 1;
const RING: usize = 2;

/// La fonction qui sait mener cette recherche une rangée à la fois, s'il y en a une.
pub(super) fn row_search(search: &LevelSearch) -> Option<RowFn> {
    let refine = Refine::of(&search.rules)?;
    if !kernels::available() || !ordinary(search) {
        return None;
    }
    let blk = search.blocks.blk;
    // Les octets d'une ligne de chroma, U et V ensemble, et le nombre de ces lignes.
    let (cw, ch) = search.rules.chroma.map_or((0, 0), |(xr, yr)| (2 * (blk / xr), blk / yr));
    match search.refp.luma.pel {
        1 => kernels::for_blocks::<1>(blk, cw, ch),
        2 if refine != Refine::Rings => kernels::for_blocks::<2>(blk, cw, ch),
        _ => None,
    }
}

/// La recherche tient-elle dans ce que les noyaux supposent ? Des vecteurs prédits et comparés par
/// leur SAD ; des coûts sur 32 bits, des coordonnées sur 15 ; et tout ce que désigne un vecteur de la
/// fenêtre dans les plans, où ils lisent sans plus rien vérifier.
fn ordinary(search: &LevelSearch) -> bool {
    let (rules, blocks, level) = (&search.rules, search.blocks, search.level);
    let tolls = [rules.pnew, rules.pzero, rules.pglobal];
    let small = tolls.iter().all(|toll| (0..256).contains(toll)) && (0..1 << 20).contains(&rules.lambda);
    let predicted = !search.coarsest && rules.dct == 0 && rules.lsad >= 0;

    let (luma, pel) = (&search.src.luma, search.refp.luma.pel);
    let last = |count: usize| blocks.step * (count - 1) + blocks.blk;
    let inside = last(blocks.nbx) <= luma.w && last(blocks.nby) <= luma.h;
    let near = luma.pitch * pel < 1 << 15 && luma.rows * pel < 1 << 15;
    if !(small && predicted && inside && near && same_shape(luma, &search.refp.luma)) {
        return false;
    }
    let Some((xr, yr)) = rules.chroma else { return true };
    let (Some(uv), Some(there)) = (&search.src.uv, &search.refp.uv) else { return false };
    let divisible = blocks.step.is_multiple_of(xr) && blocks.step.is_multiple_of(yr);
    // Chaque plan de chroma, marges comprises, couvre au moins la même image que la luma.
    let covers = luma.w <= uv.w * xr
        && luma.h <= uv.h * yr
        && (luma.hpad >> level) <= uv.hpad * xr
        && (luma.vpad >> level) <= uv.vpad * yr;
    divisible && covers && uv.pitch < 1 << 15 && there.pel == pel && same_shape(uv, there)
}

/// Les deux plans ont la même disposition, et le second tous ses sous-plans.
fn same_shape<const C: usize>(a: &PelPlane<C>, b: &PelPlane<C>) -> bool {
    let shape = |p: &PelPlane<C>| (p.w, p.h, p.hpad, p.vpad, p.pitch, p.rows);
    let whole = |p: &PelPlane<C>, n: usize| p.sub.len() >= n && p.sub[..n].iter().all(|s| s.len() >= p.pitch * p.rows);
    shape(a) == shape(b) && whole(a, 1) && whole(b, b.pel * b.pel)
}

/// La recherche d'un bloc, telle que l'écrit chaque processeur. Elle avance le long de la rangée, et
/// garde en registres ce qui avance avec elle : la place du bloc dans les plans, sa fenêtre, et le
/// mouvement d'ensemble de l'image, que chaque fenêtre rogne à son tour.
///
/// Toutes ces fonctions supposent que `row_search` a accepté la recherche, et que le processeur a
/// les instructions voulues.
trait Kernel {
    /// Prête pour le premier bloc d'une rangée, (bx, by), que l'on parcourt vers la droite si
    /// `forward`.
    unsafe fn new(search: &LevelSearch, first: (usize, usize), forward: bool) -> Self;

    /// Le meilleur vecteur du bloc en cours, d'après celui que le niveau précédent en attend,
    /// l'amende de qui s'en éloigne, et les voisins (`LevelSearch::neighbours`). Rien si le bloc sort
    /// de l'ordinaire : si l'un des points à essayer est hors de la fenêtre, ou si loin du vecteur
    /// attendu que son amende déborderait.
    unsafe fn search(&mut self, expected: &Mv, lambda: i64, around: [&Mv; 3]) -> Option<Mv>;

    /// Le mouvement d'ensemble, rogné par les fenêtres de tous les blocs cherchés jusqu'ici.
    unsafe fn global(&self) -> (i32, i32);

    /// Passe au bloc suivant.
    unsafe fn next(&mut self);
}

/// La recherche d'une rangée. Un bloc est rendu à `search_block` quand le noyau s'en dessaisit, ou
/// que son meilleur vecteur est si mauvais qu'il faut chercher plus largement.
///
/// # Safety
/// `row_search` a accepté cette recherche, dont `by` est une rangée ; le processeur a les
/// instructions de `K`.
#[inline(always)]
unsafe fn walk<K: Kernel>(search: &mut LevelSearch, by: usize, forward: bool) {
    let nbx = search.blocks.nbx;
    // SAFETY : garanti par l'appelant, comme tous les appels qui suivent.
    let mut kernel = unsafe { K::new(search, (if forward { 0 } else { nbx - 1 }, by), forward) };
    let mut bad_sad = search.bad_sad();
    for bx in along(nbx, forward) {
        let index = by * nbx + bx;
        let expected = &search.vectors[index];
        let (lambda, around) = (search.lambda(by, expected), search.neighbours(bx, by, forward));
        // SAFETY : idem ; le noyau a avancé avec nous.
        match unsafe { kernel.search(expected, lambda, around) } {
            Some(found) if index < 2 || found.sad <= bad_sad => {
                search.vectors[index] = found;
                #[cfg(test)]
                tests::QUICK.set(tests::QUICK.get() + 1);
            }
            // Rien n'est encore écrit de ce bloc : il repart de zéro.
            _ => {
                // SAFETY : idem.
                (search.global.x, search.global.y) = unsafe { kernel.global() };
                search.search_block(bx, by, forward);
                bad_sad = search.bad_sad();
            }
        }
        // SAFETY : idem.
        unsafe { kernel.next() };
    }
    // SAFETY : idem.
    (search.global.x, search.global.y) = unsafe { kernel.global() };
}

/// L'éloignement du vecteur attendu, au carré, au-delà duquel un vecteur ou les points qui
/// l'entourent feraient déborder son produit par `lambda`.
fn farthest(lambda: i32) -> i32 {
    if lambda == 0 {
        return i32::MAX;
    }
    ((f64::from(i32::MAX) / f64::from(lambda)).sqrt() - 5.0).max(0.0).powi(2) as i32
}

/// Les plans de la recherche, placés sur un même bloc : la luma et, si elle compte, la chroma, dont
/// un bloc fait CW octets de large, U et V compris, sur CH lignes (0 et 0 si elle ne compte pas).
struct Planes<const BS: usize, const CW: usize, const CH: usize, const PEL: usize> {
    luma: Side<1, BS, BS, BS, PEL>,
    chroma: Option<Side<2, BS, CW, CH, PEL>>,
}

impl<const BS: usize, const CW: usize, const CH: usize, const PEL: usize> Planes<BS, CW, CH, PEL> {
    /// Placés sur le premier bloc d'une rangée, comme `Kernel::new`.
    #[inline(always)]
    unsafe fn new(search: &LevelSearch, first: (usize, usize), forward: bool) -> Self {
        let (src, refp, step) = (search.src, search.refp, search.blocks.step);
        // SAFETY : ce bloc est dans les plans, dit `ordinary`.
        unsafe {
            let chroma = match (&src.uv, &refp.uv) {
                (Some(src), Some(refp)) if CH > 0 => Some(Side::new(src, refp, step, first, forward)),
                _ => None,
            };
            Planes { luma: Side::new(&src.luma, &refp.luma, step, first, forward), chroma }
        }
    }

    #[inline(always)]
    fn next(&mut self) {
        self.luma.next();
        if let Some(chroma) = &mut self.chroma {
            chroma.next();
        }
    }
}

/// Un de ces plans, de C octets par pixel : le bloc source, et les sous-plans où mènent les vecteurs.
/// Les blocs font BS x BS pixels de luma, et dans ce plan W octets sur H lignes. Tous les vecteurs
/// sont ceux de la luma : le plan les réduit lui-même.
struct Side<const C: usize, const BS: usize, const W: usize, const H: usize, const PEL: usize> {
    /// Le bloc source, et ce qui le sépare du suivant.
    src: *const u8,
    advance: isize,
    planes: [*const u8; 4],
    pitch: usize,
    /// La place du bloc, dans l'unité des vecteurs, et ce qui la sépare de la suivante.
    x: i32,
    y: i32,
    step: i32,
}

impl<const C: usize, const BS: usize, const W: usize, const H: usize, const PEL: usize> Side<C, BS, W, H, PEL> {
    /// Combien de pixels de luma pour un du plan, en largeur et en hauteur.
    const XR: i32 = ratio(C * BS, W);
    const YR: i32 = ratio(BS, H);

    /// Placé sur le bloc (bx, by), les blocs se suivant tous les `step` pixels de luma.
    #[inline(always)]
    unsafe fn new(
        src: &PelPlane<C>,
        refp: &PelPlane<C>,
        step: usize,
        (bx, by): (usize, usize),
        forward: bool,
    ) -> Self {
        let (across, down) = (step / Self::XR as usize, step / Self::YR as usize);
        let (x, y) = (src.hpad + across * bx, src.vpad + down * by);
        let toward = if forward { across as i32 } else { -(across as i32) };
        Side {
            // SAFETY : garanti par l'appelant.
            src: unsafe { src.sub[0].as_ptr().add(y * src.pitch + C * x) },
            advance: C as isize * toward as isize,
            planes: std::array::from_fn(|i| refp.sub[if i < PEL * PEL { i } else { 0 }].as_ptr()),
            pitch: refp.pitch,
            x: (x * PEL) as i32,
            y: (y * PEL) as i32,
            step: toward * PEL as i32,
        }
    }

    #[inline(always)]
    fn next(&mut self) {
        self.src = self.src.wrapping_offset(self.advance);
        self.x += self.step;
    }

    /// L'adresse du bloc que désigne le vecteur (vx, vy), réduit à la taille du plan en arrondissant
    /// vers zéro. Les bits bas de sa position donnent le sous-plan, les autres le pixel, comme dans
    /// `PelPlane::at`.
    #[inline(always)]
    unsafe fn at(&self, vx: i32, vy: i32) -> *const u8 {
        let (x, y) = ((self.x + vx / Self::XR) as usize, (self.y + vy / Self::YR) as usize);
        let (mask, bits) = (PEL - 1, PEL.trailing_zeros());
        let plane = self.planes[((x & mask) | ((y & mask) << bits)) & 3];
        // SAFETY : garanti par l'appelant.
        unsafe { plane.add((y >> bits) * self.pitch + C * (x >> bits)) }
    }

    /// `at(x + 2 * d, y)`, quand `p` est l'adresse que donne (x, y).
    #[inline(always)]
    unsafe fn beside(&self, p: *const u8, x: i32, y: i32, d: usize) -> *const u8 {
        // SAFETY : garanti par l'appelant.
        unsafe { if Self::XR == 1 { p.add(2 / PEL * d * C) } else { self.at(x + 2 * d as i32, y) } }
    }
}

/// a / b, ou 1 pour un plan vide : la chroma d'une recherche qui s'en passe.
const fn ratio(a: usize, b: usize) -> i32 {
    match a.checked_div(b) {
        Some(n) => n as i32,
        None => 1,
    }
}
