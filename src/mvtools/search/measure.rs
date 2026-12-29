//! Ce qui sépare le bloc source de celui où mène un vecteur : la SAD de leur luma, et celle de leur
//! chroma si l'on veut en tenir compte.
//!
//! La recherche en demande des millions pour chaque image. Tout est donc prêt avant le premier
//! essai : le bloc source, recopié d'un seul tenant, l'image où l'on cherche, découpée en
//! sous-plans, et la fonction qui compare des blocs de cette taille. Et l'on garde les dernières
//! mesures (`Known`), car les vecteurs de départ se répètent, et des vecteurs voisins tombent sur le
//! même bloc de chroma.
//!
//! La SAD de la luma peut être remplacée par une mesure que la lumière trompe moins : voir `dct`.

mod dct;

pub(super) use dct::Waves;

use crate::mvtools::planes::{Level, Patch, PelPlane, read_block};
use crate::mvtools::sad::{SadKernel, luma};
use crate::pixel::Pixel;

pub(super) struct Measure<'a, P = u8> {
    luma: Side<'a, P, 1>,
    chroma: Option<Side<'a, P, 2>>,
    /// La mesure que choisit `dct`, si ce n'est pas la SAD.
    waves: Option<Waves<P>>,
    known_luma: Known,
    known_chroma: Known,
}

impl<'a, P: Pixel> Measure<'a, P> {
    /// De quoi comparer des blocs de `blk` pixels de `src` à ceux de `refp` ; avec leur chroma, si
    /// l'on en donne les réductions ; et par la mesure `waves` à la place de la SAD, s'il y en a une.
    pub(super) fn new(
        src: &'a Level<P>,
        refp: &'a Level<P>,
        blk: usize,
        chroma: Option<(usize, usize)>,
        waves: Option<Waves<P>>,
    ) -> Self {
        let chroma = chroma.map(|ratio| {
            let planes = src.uv.as_ref().zip(refp.uv.as_ref());
            let (src, refp) = planes.expect("chroma demandée sans plans de chroma");
            Side::new(src, refp, ratio, blk)
        });
        Measure {
            luma: Side::new(&src.luma, &refp.luma, (1, 1), blk),
            chroma,
            waves,
            known_luma: Known::new(),
            known_chroma: Known::new(),
        }
    }

    /// Prend pour source le bloc (bx, by), les blocs se suivant tous les `step` pixels.
    pub(super) fn enter(&mut self, bx: usize, by: usize, step: usize) {
        self.luma.enter(bx, by, step);
        self.known_luma.forget();
        if let Some(chroma) = &mut self.chroma {
            chroma.enter(bx, by, step);
            self.known_chroma.forget();
        }
        if let Some(waves) = &mut self.waves {
            waves.enter(&self.luma.block);
        }
    }

    /// L'écart de la luma avec le bloc que désigne le vecteur (x, y).
    #[inline(always)]
    pub(super) fn luma(&mut self, x: i32, y: i32) -> i64 {
        let there = self.luma.at((x, y));
        let sad = || self.luma.sad(there);
        match &mut self.waves {
            None => sad(),
            Some(waves) => waves.between(&self.luma.block, there, sad),
        }
    }

    /// La même chose, calculée une seule fois par vecteur.
    ///
    /// Seuls les vecteurs de départ passent par ici. Les suivants ne se répètent guère, et chercher
    /// chacun parmi les mesures connues coûterait plus que les SAD épargnées.
    #[inline(always)]
    pub(super) fn luma_once(&mut self, x: i32, y: i32) -> i64 {
        if let Some(sad) = self.known_luma.get((x, y)) {
            return sad;
        }
        let sad = self.luma(x, y);
        self.known_luma.keep((x, y), sad);
        sad
    }

    /// L'écart de la chroma, calculé une seule fois par bloc désigné ; zéro si l'on n'en tient pas
    /// compte.
    #[inline(always)]
    pub(super) fn chroma(&mut self, x: i32, y: i32) -> i64 {
        let Some(side) = &self.chroma else { return 0 };
        let there = side.reduced((x, y));
        if let Some(sad) = self.known_chroma.get(there) {
            return sad;
        }
        let sad = side.sad(side.at(there));
        self.known_chroma.keep(there, sad);
        sad
    }

    /// L'écart de tout ce que l'on compare.
    #[inline(always)]
    pub(super) fn whole(&mut self, x: i32, y: i32) -> i64 {
        self.luma_once(x, y) + self.chroma(x, y)
    }

    /// Ce que la luminance du bloc source gagne, au même endroit, dans l'autre image.
    pub(super) fn light_gain(&self) -> i64 {
        let blk = self.luma.kernel.w;
        i64::from(luma(self.luma.at((0, 0)), blk) - luma(Patch::packed(&self.luma.block, blk), blk))
    }
}

/// Un des plans où l'on compare : la luma, ou la chroma, où U et V alternent (C valeurs par pixel).
struct Side<'a, P, const C: usize> {
    src: &'a PelPlane<P, C>,
    /// Les sous-plans de l'image où l'on cherche, rangés par position dans le pixel, comme
    /// `PelPlane::at` les désigne ; le masque de cette position, et son nombre de bits.
    planes: [&'a [P]; 16],
    mask: i32,
    bits: u32,
    /// De combien de bits réduire un vecteur de la luma, en x et en y.
    reduce: (u32, u32),
    kernel: SadKernel<P>,
    /// Le bloc source, recopié d'un seul tenant, et sa place dans le plan, dans l'unité des vecteurs.
    block: Vec<P>,
    x: i32,
    y: i32,
}

impl<'a, P: Pixel, const C: usize> Side<'a, P, C> {
    fn new(src: &'a PelPlane<P, C>, refp: &'a PelPlane<P, C>, (xr, yr): (usize, usize), blk: usize) -> Self {
        let (positions, kernel) = (refp.pel * refp.pel, SadKernel::new(C * (blk / xr), blk / yr));
        assert!(matches!(refp.pel, 1 | 2 | 4) && refp.sub.len() >= positions, "plan sans ses sous-plans");
        assert_eq!(src.pitch, refp.pitch, "deux plans de même taille attendus");
        Side {
            src,
            // Les cases au-delà des pel² sous-plans ne sont jamais désignées.
            planes: std::array::from_fn(|i| &refp.sub[if i < positions { i } else { 0 }][..]),
            mask: refp.pel as i32 - 1,
            bits: refp.pel.trailing_zeros(),
            reduce: (xr.trailing_zeros(), yr.trailing_zeros()),
            block: vec![P::default(); kernel.w * kernel.h],
            kernel,
            x: 0,
            y: 0,
        }
    }

    fn enter(&mut self, bx: usize, by: usize, step: usize) {
        let src = self.src;
        let (x, y) = (src.hpad + (step >> self.reduce.0) * bx, src.vpad + (step >> self.reduce.1) * by);
        let block = Patch { plane: &src.sub[0], start: y * src.pitch + C * x, pitch: src.pitch };
        read_block(block, self.kernel.w, &mut self.block);
        (self.x, self.y) = ((x << self.bits) as i32, (y << self.bits) as i32);
    }

    /// Un vecteur de la luma, réduit à la taille de ce plan ; l'arrondi va vers zéro.
    #[inline(always)]
    fn reduced(&self, (x, y): (i32, i32)) -> (i32, i32) {
        let toward_zero = |v: i32, bits: u32| (v + if v < 0 { (1 << bits) - 1 } else { 0 }) >> bits;
        (toward_zero(x, self.reduce.0), toward_zero(y, self.reduce.1))
    }

    /// Le bloc que désigne le vecteur (x, y), déjà réduit.
    #[inline(always)]
    fn at(&self, (x, y): (i32, i32)) -> Patch<'a, P> {
        let (x, y) = (self.x + x, self.y + y);
        let (position, pitch) = ((x & self.mask) | ((y & self.mask) << self.bits), self.src.pitch);
        let start = (y >> self.bits) as usize * pitch + C * (x >> self.bits) as usize;
        Patch { plane: self.planes[position as usize & 15], start, pitch }
    }

    #[inline(always)]
    fn sad(&self, there: Patch<P>) -> i64 {
        self.kernel.sad(&self.block, there)
    }
}

/// Les mesures déjà faites pour le bloc en cours, chacune rangée d'après les derniers bits de son
/// vecteur. Deux vecteurs peuvent prétendre à la même case : le second y remplace le premier, dont la
/// mesure se refera au besoin. Une mesure ne dépend que du vecteur, si bien que les décisions ne
/// changent pas.
struct Known {
    /// Le numéro du bloc en cours : une case qui en porte un autre est vide. Aucun bloc n'a le
    /// numéro 0.
    block: u32,
    slots: [Slot; 128],
}

#[derive(Clone, Copy, Default)]
struct Slot {
    block: u32,
    vector: (i32, i32),
    sad: i64,
}

impl Known {
    fn new() -> Known {
        Known { block: 0, slots: [Slot::default(); 128] }
    }

    /// Passe au bloc suivant, dont on ne sait encore rien.
    fn forget(&mut self) {
        self.block = self.block.wrapping_add(1);
        if self.block == 0 {
            *self = Known { block: 1, ..Known::new() };
        }
    }

    #[inline(always)]
    fn slot((x, y): (i32, i32)) -> usize {
        ((x & 15) | ((y & 7) << 4)) as usize
    }

    #[inline(always)]
    fn get(&self, vector: (i32, i32)) -> Option<i64> {
        let slot = &self.slots[Known::slot(vector)];
        (slot.block == self.block && slot.vector == vector).then_some(slot.sad)
    }

    #[inline(always)]
    fn keep(&mut self, vector: (i32, i32), sad: i64) {
        self.slots[Known::slot(vector)] = Slot { block: self.block, vector, sad };
    }
}
