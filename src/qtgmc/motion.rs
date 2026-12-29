//! Préparer une image pour chercher, y chercher le mouvement, et s'en servir.
//!
//! On ne cherche pas dans l'image qu'on montrera. Elle clignote, et la recherche suivrait ce
//! clignotement au lieu de suivre les objets. `search_clip` en fait une autre, qu'on peut
//! malmener puisque personne ne la verra. `Motion` garde les vecteurs qu'on y trouve, et lit
//! les images le long de ces vecteurs : ramener une voisine à la place de l'image présente, ou
//! les moyenner.
//!
//! La recherche elle-même est dans `crate::mvtools`.

use super::Stages;
use super::settings::Settings;
use super::smooth::mend;
use crate::clip::{Clip, Format, planes_of};
use crate::mvtools::{
    self, AnalyseParams, MaskKind, RecalculateParams, Search, SearchClip, SubPixel, SuperClip, VectorClip,
};
use crate::pixel::Pixel;
use crate::{fused, havs};

/// Où se trouve chaque bloc de l'image dans celles d'avant et d'après.
pub struct Motion<P = u8> {
    /// L'image faite pour chercher.
    search_clip: Clip<P>,
    /// Sa pyramide, ses clartés étalées du noir au blanc : c'est là qu'on cherche. Il n'y en a pas si
    /// rien ne se sert du mouvement.
    pyramid: Option<SearchClip<P>>,
    /// Vers l'image suivante, vers la précédente, puis à deux images de distance, puis à
    /// trois : bVec1, fVec1, bVec2, fVec2, bVec3, fVec3.
    pub(super) vectors: Vec<VectorClip>,
    /// Comment lire une image entre ses pixels, et de combien la prolonger : d'un bloc.
    sub_pixel: SubPixel,
    pub(super) margin: usize,
    /// Au-delà de ces seuils, l'image voisine est d'une autre scène, et ne sert pas.
    th_scd1: i64,
    th_scd2: i64,
}

impl<P: Pixel> Motion<P> {
    /// Cherche le mouvement de `bobbed`, aussi loin que les réglages le demandent.
    ///
    /// `faithful` : calculer aussi la chroma que personne ne lira (`Inject::faithful_stages`).
    pub fn find(bobbed: &Clip<P>, s: &Settings, faithful: bool, stages: &mut Stages<P>) -> Result<Self, String> {
        let search_clip = search_clip(bobbed, s, faithful, stages);
        stages.keep("srch", &search_clip);
        let stretched = havs::dither_luma_rebuild(&search_clip, s.chroma_motion);
        let mut motion = Motion {
            search_clip,
            pyramid: None,
            vectors: Vec::new(),
            sub_pixel: SubPixel::wiener(1),
            margin: s.block_size as usize,
            th_scd1: s.th_scd1,
            th_scd2: s.th_scd2,
        };
        if s.max_tr <= 0 {
            // havsfunc ne cherche alors pas, et ne refuse aucun réglage de la recherche.
            return Ok(motion);
        }

        motion.sub_pixel = SubPixel::new(s.sub_pel as usize, s.sub_pel_interp as i32)?;
        let search = check(s, &bobbed.fmt)?;
        stages.keep("dlr", &stretched);
        let (blk, overlap) = (s.block_size as usize, s.overlap as usize);
        let levels = mvtools::analyse_levels(bobbed.fmt.w, bobbed.fmt.h, blk, overlap);
        let pyramid = mvtools::msuper_search(&stretched, motion.sub_pixel, levels, motion.margin, s.chroma_motion);
        let prm = AnalyseParams {
            search,
            lambda: s.lambda as i32,
            lsad: s.lsad,
            pnew: s.pnew,
            pzero: s.pnew,
            plevel: s.plevel as i32,
            global: s.global_motion,
            dct: s.dct as i32,
            ..AnalyseParams::qtgmc(blk, overlap, s.search_param as i32, s.pel_search as i32, s.chroma_motion)
        };
        for distance in 1..=s.max_tr.min(3) as usize {
            for later in [true, false] {
                motion.vectors.push(mvtools::manalyse(&pyramid, later, distance, &prm)?);
            }
        }
        motion.pyramid = Some(pyramid);
        Ok(motion)
    }

    /// Les vecteurs vers l'image suivante et vers la précédente, repris sur des blocs
    /// `divide` fois plus petits, qui suivent mieux les contours (MRecalculate). On ne cherche de
    /// nouveau que là où la SAD passe `ThSAD1`.
    pub fn on_smaller_blocks(&self, divide: i64, s: &Settings) -> Result<[VectorClip; 2], String> {
        let blk = (s.block_size / divide).max(4);
        let overlap = (s.overlap / divide).max(2);
        // Le prix d'un vecteur suit l'aire du bloc.
        let shrink = s.block_size / blk;
        let prm = RecalculateParams {
            blk: blk as usize,
            overlap: overlap as usize,
            thsad: s.th_sad1,
            search: Search::from_index(s.search).expect("vérifié avant la première recherche"),
            search_param: s.search_param as i32,
            lambda: (s.lambda / (shrink * shrink)) as i32,
            pnew: s.pnew,
            chroma: s.chroma_motion,
            dct: s.dct as i32,
        };
        let pyramid = self.pyramid.as_ref().expect("on a cherché le mouvement");
        let again = |vectors: &VectorClip| mvtools::mrecalculate(pyramid, vectors, &prm);
        Ok([again(self.after(1))?, again(self.before(1))?])
    }

    /// Les vecteurs vers l'image qui suit de `distance`.
    pub fn after(&self, distance: usize) -> &VectorClip {
        &self.vectors[2 * distance - 2]
    }

    /// Ceux vers l'image qui précède de `distance`.
    pub fn before(&self, distance: usize) -> &VectorClip {
        &self.vectors[2 * distance - 1]
    }

    /// Les deux à la fois, à cette distance.
    pub fn at(&self, distance: usize) -> &[VectorClip] {
        &self.vectors[2 * distance - 2..2 * distance]
    }

    /// Tous, jusqu'à cette distance.
    pub fn within(&self, distance: i64) -> &[VectorClip] {
        &self.vectors[..2 * distance as usize]
    }

    /// La plus grande distance à laquelle on a cherché.
    pub fn reach(&self) -> usize {
        self.vectors.len() / 2
    }

    /// `c`, qu'on pourra lire entre ses pixels et un peu au-delà de ses bords (MSuper).
    #[track_caller]
    pub fn super_clip(&self, c: &Clip<P>, chroma: bool) -> SuperClip<P> {
        mvtools::msuper(c, self.sub_pixel, self.margin, chroma)
    }

    /// L'image que désignent les vecteurs, chaque bloc ramené à sa place dans celle-ci
    /// (MCompensate).
    #[track_caller]
    pub fn compensate(&self, sup: &SuperClip<P>, vectors: &VectorClip) -> Clip<P> {
        // 10000, le seuil par défaut : à peu près aucun bloc n'est refusé.
        mvtools::mcompensate(sup, vectors, 10000, self.th_scd1, self.th_scd2)
    }

    /// La moyenne de l'image et de celles que désignent les vecteurs, où chaque bloc pèse
    /// selon sa ressemblance, et plus du tout au-delà de `thsad` (MDegrain).
    #[track_caller]
    pub fn degrain(&self, sup: &SuperClip<P>, vectors: &[VectorClip], thsad: i64) -> Clip<P> {
        mvtools::mdegrain(sup, vectors, thsad, self.th_scd1, self.th_scd2)
    }

    /// Un masque, d'autant plus blanc que l'image s'accorde mal avec la suivante, ou qu'elle
    /// bouge (MMask) ; `scale` est la mesure qui donne du blanc.
    #[track_caller]
    pub fn mask(&self, kind: MaskKind, scale: f64) -> Result<Clip<P>, String> {
        let Format { w, h, depth, .. } = self.search_clip.fmt;
        if self.search_clip.fmt.is_gray() {
            // D'un clip gris, MMask fait un masque YUV 4:4:4, que MaskedMerge refuse ensuite :
            // havsfunc s'arrête là, avec ce message.
            let bits = depth.bits();
            return Err(format!(
                "MaskedMerge: mask clip must have same dimensions as main clip and be the same format or grayscale, \
                 passed Gray{bits}[{w}x{h}] and YUV444P{bits}[{w}x{h}]"
            ));
        }
        Ok(mvtools::mmask(&self.search_clip, self.after(1), kind, scale))
    }
}

/// L'image faite pour chercher : `bobbed`, sans son clignotement, et aux contours adoucis.
///
/// Ce flou ne vise pas le grain, que la moyenne a déjà réduit. Un contour bien marqué donne de
/// grands écarts pour un rien, et ferait refuser à tort les images voisines là où l'on en a le
/// plus besoin (Didée, sur doom9, le 3 novembre 2010).
fn search_clip<P: Pixel>(bobbed: &Clip<P>, s: &Settings, faithful: bool, stages: &mut Stages<P>) -> Clip<P> {
    let all = planes_of(&bobbed.fmt, true);
    // Sans ChromaMotion, on ne cherche que dans la luma : inutile de préparer la chroma.
    let planes = planes_of(&bobbed.fmt, s.chroma_motion);

    // Une moyenne de poids 1-4-6-4-1, sans s'occuper du mouvement. havsfunc voulait l'arrêter
    // aux changements de plan (scenechange=28/255), mais VapourSynth attend là un entier et
    // lit 0. `--scene-cuts` fait ce qu'il demandait.
    let cut = s.scene_cuts.then_some(28.0 / 255.0);
    let smooth = if s.tr0 <= 0 { bobbed.clone() } else { fused::binomial0(bobbed, s.tr0.min(2), &planes, cut) };
    stages.keep("binomial0", &smooth);

    let mended = mend(&smooth, bobbed, s.rep0, s.rep_chroma && s.chroma_motion);
    stages.keep("repair0", &mended);

    match s.srch_clip_pp {
        ..=0 => mended,
        // Un flou à peu de frais : réduire de moitié, flouter, agrandir.
        1 => {
            let (w, h) = (bobbed.fmt.w, bobbed.fmt.h);
            let half = havs::resize(&mended, w / 2, h / 2, s.chroma_loc);
            let blurred = havs::resize(&havs::conv121(&half, &planes), w, h, s.chroma_loc);
            stages.keep("spatial", &blurred);
            blurred
        }
        // Un flou de Gauss, auquel on rend un dixième de l'image nette ; et, à partir de 3,
        // des bornes qui l'empêchent de s'écarter de `bobbed`.
        level => {
            // havsfunc floute la chroma même quand personne ne la lira.
            let blurred_planes = if faithful { &all } else { &planes };
            let blurred = havs::gauss_blur(&havs::conv121(&mended, &planes), 2.0, blurred_planes);
            let sharp_share: &[f64] = if s.chroma_motion { &[0.1] } else { &[0.1, 0.0] };
            let spatial = havs::merge(&blurred, &mended, sharp_share);
            stages.keep("spatial", &spatial);
            if level == 2 {
                return spatial;
            }
            let most = bobbed.fmt.depth.scale(3) as f32;
            let tweaked = havs::expr2(&mended, bobbed, &planes, move |x, y| y.clamp(x - most, x + most));
            stages.keep("tweaked", &tweaked);
            fused::search_clip(&blurred, &mended, bobbed, &planes, sharp_share)
        }
    }
}

/// Refuse ce que refusent MVAnalyse.c, puis les filtres qui emploient ses vecteurs, avec leurs
/// messages et dans leur ordre : la recherche suppose ces conditions remplies.
fn check(s: &Settings, fmt: &Format) -> Result<Search, String> {
    let search = Search::from_index(s.search).ok_or("Analyse: search must be between 0 and 7 (inclusive).")?;
    let (blk, overlap) = (s.block_size, s.overlap);
    let conditions = [
        ((0..=10).contains(&s.dct), "Analyse: dct must be between 0 and 10 (inclusive)."),
        (
            [4, 8, 16, 32, 64, 128].contains(&blk),
            "Analyse: the block size must be 4x4, 8x4, 8x8, 16x2, 16x8, 16x16, 32x16, 32x32, 64x32, 64x64, 128x64, \
             or 128x128.",
        ),
        ((0..=2).contains(&s.plevel), "Analyse: plevel must be between 0 and 2 (inclusive)."),
        ((0..=256).contains(&s.pnew), "Analyse: pnew must be between 0 and 256 (inclusive)."),
        (
            0 <= overlap && 2 * overlap <= blk,
            "Analyse: overlap must be at most half of blksize, overlapv must be at most half of blksizev, \
             and they both need to be at least 0.",
        ),
        (
            overlap % (1 << fmt.ssx) == 0 && overlap % (1 << fmt.ssy) == 0,
            "Analyse: The requested overlap is incompatible with the super clip's subsampling.",
        ),
        (blk <= fmt.w.min(fmt.h) as i64, "Analyse: invalid number of levels."),
        (s.th_scd1 != 0, "ThSCD1=0: MVTools divides by this threshold, and crashes VapourSynth; use 1"),
        (s.th_scd1 <= 8 * 8 * 255, "MDegrain1: thscd1 can be at most 16320."),
    ];
    match conditions.iter().find(|(met, _)| !met) {
        Some((_, message)) => Err(message.to_string()),
        None => Ok(search),
    }
}
