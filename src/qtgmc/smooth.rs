//! Moyenner le long du mouvement, et réparer ce que la moyenne a gâté.
//!
//! D'une trame à l'autre, une ligne est vue, puis devinée : l'image clignote. Des poids 1-2-1,
//! ou 1-4-6-4-1, donnent autant de voix aux trames du haut qu'à celles du bas, et l'alternance
//! disparaît (docs/comprendre.md, « Une moyenne qui fait taire le clignotement »).

use super::Stages;
use super::motion::Motion;
use super::settings::Settings;
use crate::clip::Clip;
use crate::mvtools::SuperClip;
use crate::pixel::Pixel;
use crate::{fused, havs};

/// La première moyenne, celle qui éteint le clignotement (TR1), et sa réparation (Rep1).
pub fn first<P: Pixel>(
    edi: &SuperClip<P>,
    motion: &Motion<P>,
    s: &Settings,
    stages: &mut Stages<P>,
) -> Clip<P> {
    let smooth = if s.tr1 <= 0 { edi.clip.clone() } else { binomial(edi, s.tr1, motion, s, stages) };
    stages.keep("binomial1", &smooth);
    mend(&smooth, &edi.clip, s.rep1, s.rep_chroma)
}

/// La dernière (TR2), à parts égales et plus méfiante (ThSAD2 après ThSAD1) : l'alternance est
/// déjà éteinte, elle emporte le grain qui reste et ce que le réaffûtage a réveillé. Et sa
/// réparation (Rep2).
pub fn last<P: Pixel>(
    image: &Clip<P>,
    edi: &Clip<P>,
    motion: &Motion<P>,
    s: &Settings,
    stages: &mut Stages<P>,
) -> Clip<P> {
    let calm = if s.tr2 <= 0 {
        image.clone()
    } else {
        motion.degrain(&motion.super_clip(image, true), motion.within(s.tr2.min(3)), s.th_sad2)
    };
    stages.keep("stable", &calm);
    let calm = mend(&calm, edi, s.rep2, s.rep_chroma);
    stages.keep("repair2", &calm);
    calm
}

/// La moyenne de poids 1-2-1 (`radius` 1) ou 1-4-6-4-1 (2), le long du mouvement.
///
/// MDegrain donne le même poids à toutes les images qu'il moyenne. On retrouve les poids
/// voulus en mêlant deux de ses moyennes, à une et à deux images de distance, et l'image.
pub fn binomial<P: Pixel>(
    c: &SuperClip<P>,
    radius: i64,
    motion: &Motion<P>,
    s: &Settings,
    stages: &mut Stages<P>,
) -> Clip<P> {
    let near = motion.degrain(c, motion.at(1), s.th_sad1);
    stages.keep("degrain1", &near);
    if radius == 1 {
        return havs::merge(&near, &c.clip, &[0.25]);
    }
    let far = motion.degrain(c, motion.at(2), s.th_sad1);
    stages.keep("degrain2", &far);
    fused::binomial1(&near, &far, &c.clip)
}

/// Réparer : un changement haut de quelques lignes est un clignotement guéri, on le garde ;
/// un changement plus haut est un dégât, et l'on rend l'image d'avant la moyenne
/// (QTGMC_KeepOnlyBobShimmerFixes). `strength`, un des réglages Rep, dit où passe la limite.
pub fn mend<P: Pixel>(smooth: &Clip<P>, before: &Clip<P>, strength: i64, chroma: bool) -> Clip<P> {
    if strength <= 0 { smooth.clone() } else { havs::kobsf(smooth, before, strength as i32, chroma) }
}
