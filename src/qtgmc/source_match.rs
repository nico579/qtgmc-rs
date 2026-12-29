//! Se rapprocher des lignes relevées (SourceMatch).
//!
//! La moyenne a changé jusqu'aux lignes que la caméra avait vues. On relit donc dans l'image
//! les trames d'origine, on mesure l'écart, et l'on recommence en partant d'une source
//! corrigée d'avance de cet écart ; comme on vise un peu à gauche quand on tire à droite.
//! C'est lent, puisqu'il faut chaque fois interpoler et moyenner de nouveau.

use super::Stages;
use super::interpolate::{Fields, interpolate};
use super::motion::Motion;
use super::settings::Settings;
use super::smooth::binomial;
use crate::clip::{Clip, planes_of};
use crate::fma::fma_pixel;
use crate::havs;
use crate::pixel::Pixel;

/// `image`, rapprochée des trames de `fields` (QTGMC_ApplySourceMatch). SourceMatch compte les
/// corrections, de une à trois.
pub fn apply<P: Pixel>(
    image: &Clip<P>,
    fields: &Fields<P>,
    motion: &Motion<P>,
    s: &Settings,
    stages: &mut Stages<P>,
) -> Result<Clip<P>, String> {
    if s.tr1 > 2 || (s.source_match > 1 && s.match_tr2 > 2) {
        // havsfunc n'a de gain que pour ces rayons (`overcorrect`), et s'arrête sur les autres.
        return Err("QTGMC: SourceMatch needs TR1 and MatchTR2 between 0 and 2".into());
    }
    let all = planes_of(&image.fmt, true);
    // Les trames d'une image désentrelacée, retissées comme celles de la source.
    let as_fields = |c: &Clip<P>| if s.input_type == 1 { c.clone() } else { havs::reweave_progressive(c, s.tff) };
    let smooth = |c: &Clip<P>, radius: i64| match radius {
        ..=0 => c.clone(),
        // Ces étapes-là portent les noms de celles de la chaîne : on ne les garde pas.
        _ => binomial(&motion.super_clip(c, true), radius, motion, s, &mut Stages::default()),
    };

    // 1. La source, corrigée d'avance, refait tout le chemin.
    let source = &fields.clip;
    let update = if s.tr1 <= 0 { source.clone() } else { overcorrect(source, &as_fields(image), s.tr1) };
    stages.keep("match1Update", &update);
    let edi = interpolate(&fields.with(update), &s.match_edi, None, s)?;
    stages.keep("match1Edi", &edi);
    let image = smooth(&edi, s.tr1);
    stages.keep("match1", &image);
    if s.source_match < 2 {
        return Ok(image);
    }

    // 2. L'écart qui reste, interpolé et moyenné à son tour, s'ajoute à l'image, d'abord un
    // peu accentuée. 'x x y - MatchEnhance * +', fusionné comme le réaffûtage.
    let image = if s.match_enhance > 0.0 {
        let strength = s.match_enhance as f32;
        havs::expr2(&image, &havs::conv121(&image, &all), &all, move |x, y| fma_pixel(x - y, strength, x))
    } else {
        image
    };
    stages.keep("match1Shp", &image);
    let gap = havs::make_diff(source, &as_fields(&image), &all);
    stages.keep("match2Diff", &gap);
    let gap = interpolate(&fields.with(gap), &s.match_edi2, None, s)?;
    stages.keep("match2Edi", &gap);
    let smoothed = smooth(&gap, s.match_tr2);
    stages.keep("match2", &smoothed);

    // 3. Cette moyenne a changé l'écart lui aussi : on le corrige d'avance, de la même façon.
    let gap = if s.source_match < 3 {
        smoothed
    } else {
        let update = if s.match_tr2 <= 0 { gap } else { overcorrect(&gap, &smoothed, s.match_tr2) };
        stages.keep("match3Update", &update);
        smooth(&update, s.match_tr2)
    };
    stages.keep("match3", &gap);
    Ok(havs::merge_diff(&image, &gap, &all))
}

/// `wanted`, augmenté de ce que la moyenne de rayon `radius` lui a fait perdre :
/// 'x {g + 1} * y {g} * -', soit x + g·(x - y).
///
/// Le gain `g` vaut 1 / (k + S·(1 - k)), où `k` est le poids de l'image présente dans la
/// moyenne, 1/2 ou 3/8, et S = 0,5 la part de l'écart que les images voisines partagent.
fn overcorrect<P: Pixel>(wanted: &Clip<P>, got: &Clip<P>, radius: i64) -> Clip<P> {
    const SIMILARITY: f64 = 0.5;
    let gain = if radius == 1 { 2.0 / (1.0 + SIMILARITY) } else { 8.0 / (3.0 + 5.0 * SIMILARITY) };
    let (more, less) = ((gain + 1.0) as f32, gain as f32);
    // std.Expr fusionne le second produit et la différence.
    havs::expr2(wanted, got, &planes_of(&wanted.fmt, true), move |x, y| fma_pixel(-y, less, x * more))
}
