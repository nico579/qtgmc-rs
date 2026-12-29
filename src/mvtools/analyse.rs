//! MAnalyse : d'où vient chaque bloc de l'image.
//!
//! On cherche, pour chaque bloc, le plus ressemblant d'une image voisine. La recherche commence dans
//! la plus petite image de la pyramide, où le plus grand mouvement n'a que quelques pixels ; ce
//! qu'on y trouve, doublé, sert de point de départ à la suivante, et ainsi jusqu'à l'image entière.
//! Ce fichier descend la pyramide (GroupOfPlanes.c) ; `search` mène la recherche d'un niveau.

use super::planes::{SearchClip, Super};
use super::search::{LevelSearch, Rules, from_coarser, global_motion};
use super::vectors::{Blocks, Mv, VectorClip, VectorField, deepened, neighbour, scaled};
use crate::pixel::{Depth, Pixel};

/// Les huit recherches de MAnalyse, dans l'ordre de leurs numéros, de `search=0` à `search=7`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    /// Un pas de chaque côté, poursuivi tant qu'il améliore.
    Onetime,
    /// Les huit voisins à la distance `searchparam`, puis de moins en moins loin.
    Nstep,
    /// Un losange, dont le pas se divise par deux à chaque tour.
    Logarithmic,
    /// Tous les vecteurs d'un carré, du plus proche au plus loin.
    Exhaustive,
    /// Un hexagone de rayon 2, qui se déplace tant qu'il améliore ; comme x264.
    Hex2,
    /// Une croix, puis des hexagones de plus en plus larges : l'UMH de x264.
    Umh,
    /// Tous les vecteurs voisins, sur la seule horizontale.
    Horizontal,
    /// Et sur la seule verticale.
    Vertical,
}

impl Search {
    /// La recherche de numéro `n`, comme le paramètre `search` de MAnalyse.
    pub fn from_index(n: i64) -> Option<Search> {
        use Search::*;
        const ALL: [Search; 8] = [Onetime, Nstep, Logarithmic, Exhaustive, Hex2, Umh, Horizontal, Vertical];
        usize::try_from(n).ok().and_then(|n| ALL.get(n).copied())
    }

    /// `searchparam`, porté au moins qu'accepte la recherche : un pixel, ou rien pour Nstep.
    pub(super) fn radius(self, search_param: i32) -> i32 {
        search_param.max(if self == Search::Nstep { 0 } else { 1 })
    }
}

/// Les réglages de MAnalyse, sous leurs noms. Les SAD y valent pour un bloc de 8 pixels de côté, sur
/// 8 bits.
#[derive(Clone, Debug)]
pub struct AnalyseParams {
    /// Le côté des blocs, et de combien ils se recouvrent.
    pub blk: usize,
    pub overlap: usize,
    /// Comment chercher dans l'image entière, et jusqu'où, en unités de vecteur.
    pub search: Search,
    pub pel_search: i32,
    /// Comment chercher dans les images réduites, et jusqu'où, en pixels. QTGMC garde le défaut,
    /// `Exhaustive`. Les recherches horizontale et verticale, elles, valent à tous les niveaux.
    pub search_coarse: Search,
    pub search_param: i32,
    /// L'amende de l'éloignement : lambda / 256, multiplié par le carré de la distance au vecteur
    /// attendu. À chaque réduction de l'image, `plevel` la double (1) ou la quadruple (2). Et elle
    /// diminue quand le vecteur attendu ne vaut déjà pas grand-chose, d'une SAD voisine de `lsad`.
    pub lambda: i32,
    pub plevel: i32,
    pub lsad: i64,
    /// Ce que paient de plus, en 256es de leur SAD, un vecteur nouveau, le vecteur nul, et le
    /// mouvement d'ensemble.
    pub pnew: i64,
    pub pzero: i64,
    pub pglobal: i64,
    /// Essayer sur chaque bloc le mouvement d'ensemble de l'image.
    pub global: bool,
    /// La SAD au-delà de laquelle un bloc se cherche plus largement, et jusqu'où.
    pub badsad: i64,
    pub badrange: i32,
    /// Parcourir les rangées en serpentin.
    pub meander: bool,
    /// Compter la chroma.
    pub chroma: bool,
    /// Comment comparer deux blocs : la SAD (0), ou l'une des mesures de `search::measure::dct`.
    pub dct: i32,
}

impl AnalyseParams {
    /// Ce que QTGMC demande toujours (truemotion=False), et l'hexagone, la recherche par défaut.
    pub fn qtgmc(blk: usize, overlap: usize, search_param: i32, pel_search: i32, chroma: bool) -> Self {
        AnalyseParams {
            blk,
            overlap,
            search: Search::Hex2,
            pel_search,
            search_coarse: Search::Exhaustive,
            search_param,
            lambda: (100 * blk * blk / 64) as i32,
            plevel: 0,
            lsad: 400,
            pnew: 25,
            pzero: 25,
            pglobal: 0,
            global: true,
            badsad: 10000,
            badrange: 24,
            meander: true,
            chroma,
            dct: 0,
        }
    }

    /// Ces réglages à l'échelle d'un niveau, le niveau 0 étant l'image entière, et de la profondeur des
    /// images. `pel` dit en combien de parts ses vecteurs divisent un pixel. Ce qui dépend encore des
    /// images, la chroma et la lumière, reste à y mettre.
    pub(super) fn rules(&self, level: usize, pel: usize, depth: Depth) -> Rules {
        let everywhere = matches!(self.search, Search::Horizontal | Search::Vertical);
        let search = if level == 0 || everywhere { self.search } else { self.search_coarse };
        let radius = match (level, self.pel_search) {
            (0, ..=0) => pel as i32,
            (0, radius) => radius,
            _ => self.search.radius(self.search_param),
        };
        let lambda = deepened(self.lambda.into(), depth) as i32 / (pel * pel) as i32;
        let of_block = |sad: i64| scaled(deepened(sad, depth), self.blk, None);
        Rules {
            search,
            radius,
            lambda: lambda << (self.plevel as usize * level),
            lsad: of_block(self.lsad),
            pnew: self.pnew,
            pzero: self.pzero,
            pglobal: if self.global { self.pglobal } else { self.pzero },
            badsad: of_block(self.badsad),
            badrange: self.badrange,
            meander: self.meander,
            chroma: None,
            dct: self.dct,
            dct_weight: 0,
        }
    }
}

/// Le `dct` demandé au filtre `name` est-il l'un de ceux qui existent, et que le port sait faire
/// sur des blocs de `blk` pixels ?
pub(super) fn check_dct(name: &str, dct: i32, blk: usize) -> Result<(), String> {
    match dct {
        1..=4 if crate::fftw::Dct::new(blk, Depth::EIGHT).is_none() => {
            Err(format!("{name}: dct={dct} with blocks of {blk} is not ported"))
        }
        0..=10 => Ok(()),
        _ => Err(format!("{name}: dct must be between 0 and 10 (inclusive).")),
    }
}

/// MAnalyse : les vecteurs de chaque image vers celle qui la suit de `delta` images, ou vers celle
/// qui la précède.
#[track_caller]
pub fn manalyse<P: Pixel>(
    sup: &SearchClip<P>,
    after: bool,
    delta: usize,
    prm: &AnalyseParams,
) -> Result<VectorClip, String> {
    check_dct("Analyse", prm.dct, prm.blk)?;
    let (images, prm, len) = (sup.clone(), prm.clone(), sup.node.len());
    let node = crate::clip::node(len, move |n| match neighbour(n, after, delta, len) {
        Some(r) => analyse(&images.node.get(n), &images.node.get(r), &prm),
        None => {
            let fmt = images.fmt;
            let blocks = Blocks::new(fmt.w, fmt.h, prm.blk, prm.overlap);
            let chroma = images.chroma.filter(|_| prm.chroma);
            VectorField::without_neighbour(blocks, blocks.levels(), images.pel, chroma, fmt.depth)
        }
    });
    Ok(VectorClip { node, after, delta })
}

/// Les vecteurs de l'image `src` vers l'image `refp`.
pub fn analyse<P: Pixel>(src: &Super<P>, refp: &Super<P>, prm: &AnalyseParams) -> VectorField {
    descend(src, refp, prm, true)
}

/// La descente de la pyramide (gopSearchMVs). `by_rows` permet de chercher par rangées entières, là
/// où `search::rows` sait le faire ; le résultat est le même.
pub(super) fn descend<P: Pixel>(
    src: &Super<P>,
    refp: &Super<P>,
    prm: &AnalyseParams,
    by_rows: bool,
) -> VectorField {
    let entire = &src.finest().luma;
    let blocks = Blocks::new(entire.w, entire.h, prm.blk, prm.overlap);
    let levels = blocks.levels();
    assert!(src.levels.len() >= levels && refp.levels.len() >= levels, "super clip trop court");
    let chroma = (prm.chroma && src.finest().uv.is_some()).then_some((src.xr, src.yr));

    // Les vecteurs des niveaux déjà cherchés, du plus grossier au plus fin.
    let mut found: Vec<Vec<Mv>> = Vec::with_capacity(levels);
    let mut global = Mv::default();
    let mut dct_weight = 0;
    for level in (0..levels).rev() {
        let pel = if level == 0 { entire.pel } else { 1 };
        let here = blocks.at_level(level);
        let predicted = found.last().map(|coarser| {
            if prm.global {
                global = global_motion(coarser, pel);
            }
            from_coarser(coarser, blocks.at_level(level + 1), here, pel)
        });
        let coarsest = predicted.is_none();
        let rules = Rules { chroma, dct_weight, ..prm.rules(level, pel, src.depth) };
        let mut search = LevelSearch::new(src, refp, level, here, rules, global, predicted);
        search.run(by_rows);
        if coarsest {
            dct_weight = search.light_change();
        }
        found.push(search.vectors);
    }
    let mv = found.pop().expect("au moins un niveau : les blocs tiennent dans l'image");
    found.reverse();
    VectorField { blocks, pel: entire.pel, chroma, depth: src.depth, valid: true, mv, coarser: found }
}

/// Le nombre d'images qu'il faut à MAnalyse dans la pyramide, pour une image et des blocs donnés.
pub fn analyse_levels(w: usize, h: usize, blk: usize, overlap: usize) -> usize {
    Blocks::new(w, h, blk, overlap).levels()
}
