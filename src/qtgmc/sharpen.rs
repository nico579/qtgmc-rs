//! Raviver, et tenir la bride.
//!
//! La moyenne a pâli les détails fins. On compare l'image à une version floue d'elle-même :
//! ce qui les sépare, c'est le détail, et l'on en rajoute. Laissé à lui-même, ce réaffûtage
//! poserait des liserés autour des objets. On retire donc ce qu'il a de trop étendu, et l'on
//! borne chaque pixel par ce que la caméra a vu à cet endroit.

use super::Stages;
use super::motion::Motion;
use super::settings::Settings;
use crate::clip::{Clip, planes_of};
use crate::fma::fma_pixel;
use crate::mvtools::{SuperClip, VectorClip};
use crate::{fused, havs};

/// L'image ravivée, puis bornée si SLMode le demande dès maintenant.
pub fn revive(image: &Clip, limit: &Limit, s: &Settings, stages: &mut Stages) -> Clip {
    let sharp = if s.s_mode <= 0 {
        image.clone()
    } else {
        fused::resharp(image, s.s_mode.min(2), s.sharp_adj as f32, s.precise)
    };
    stages.keep("resharp", &sharp);

    let sharp = if s.sv_thin > 0.0 { thin_lines(&sharp, image, s.sv_thin) } else { sharp };
    let sharp = if s.sbb == 1 || s.sbb == 3 { back_blend(&sharp, image) } else { sharp };
    stages.keep("backblend1", &sharp);
    let sharp = if s.sl_mode <= 2 { limit.hold(&sharp, s) } else { sharp };
    stages.keep("limit1", &sharp);
    let sharp = if s.sbb >= 2 { back_blend(&sharp, image) } else { sharp };
    stages.keep("backblend2", &sharp);
    sharp
}

/// SVThin : l'interpolation étale un trait d'une ligne sur ses voisines. Un trait s'écarte de
/// sa médiane verticale ; la correction qui l'y ramènerait, on la donne à ses voisines, et à
/// elles seules. Il reste donc, et ses bavures s'effacent. Luma seule.
fn thin_lines(sharp: &Clip, image: &Clip, strength: f64) -> Clip {
    let luma = [0];
    let gain = (strength * 6.0) as f32;
    // Des différences, dont le zéro est à 128. 'y x - gain * 128 +' : un produit et une somme,
    // que std.Expr fusionne.
    let median = havs::vertical_cleaner(image, &luma);
    let to_median = havs::expr2(image, &median, &luma, move |x, y| fma_pixel(y - x, gain, 128.0));
    let own = havs::conv121_h(&to_median, &luma);
    let around = havs::conv121(&own, &luma);
    let correction = havs::expr2(&own, &around, &luma, |own, around| {
        if (around - 128.0).abs() > (own - 128.0).abs() { around } else { 128.0 }
    });
    havs::merge_diff(sharp, &correction, &luma)
}

/// Sbb : retire de ce que le réaffûtage a ajouté sa part floue. Si toute une région s'est
/// éclaircie, ce n'était pas du détail. Luma seule.
fn back_blend(sharp: &Clip, image: &Clip) -> Clip {
    let luma = [0];
    let added = havs::conv121(&havs::make_diff(sharp, image, &luma), &luma);
    havs::make_diff(sharp, &havs::gauss_blur(&added, 5.0, &luma), &luma)
}

/// Ce que le réaffûtage ne doit pas dépasser : le plus petit et le plus grand de ce que
/// montre `edi`, l'image d'avant les moyennes, autour du pixel (SLMode 1 et 3), ou à sa place
/// dans les images voisines (2 et 4).
pub struct Limit {
    edi: Clip,
    /// `edi` et ses voisines, ramenées à sa place.
    seen: Vec<Clip>,
}

impl Limit {
    pub fn new(edi_super: &SuperClip, motion: &Motion, s: &Settings, stages: &mut Stages) -> Result<Limit, String> {
        let edi = &edi_super.clip;
        let mut seen = vec![edi.clone()];
        if s.temporal_limit() {
            let in_place = |vectors: &VectorClip| motion.compensate(edi_super, vectors);
            let (before, after) = (in_place(motion.before(1)), in_place(motion.after(1)));
            stages.keep("bcomp1", &after);
            stages.keep("fcomp1", &before);
            seen.extend([before, after]);
            if s.sl_rad > 1 {
                // havsfunc prend les images à trois de distance, jamais celles à deux.
                if motion.reach() < 3 {
                    return Err("QTGMC: bVec3 n'existe pas (SLRad > 1 exige un rayon temporel de 3, \
                                comme dans havsfunc)"
                        .into());
                }
                seen.extend([in_place(motion.before(3)), in_place(motion.after(3))]);
            }
            // `hold` prend ces extrêmes pixel par pixel ; en images, ils ne servent qu'à --stage.
            let all = planes_of(&edi.fmt, true);
            let extreme = |of: fn(f32, f32) -> f32| {
                seen[1..].iter().fold(edi.clone(), |extreme, c| havs::expr2(&extreme, c, &all, of))
            };
            stages.keep("tmax", &extreme(f32::max));
            stages.keep("tmin", &extreme(f32::min));
        }
        Ok(Limit { edi: edi.clone(), seen })
    }

    /// `c`, chaque pixel ramené entre ses bornes.
    pub fn hold(&self, c: &Clip, s: &Settings) -> Clip {
        if s.temporal_limit() {
            fused::temporal_clamp(c, &self.seen, s.s_ovs as f32)
        } else if s.spatial_limit() {
            // Entre les extrêmes des neuf pixels d'`edi` (mode 1 de Repair). Pour voir un pixel
            // plus loin, entre ceux de `c` déjà bornée par les seconds extrêmes (mode 12).
            let bounds = if s.sl_rad <= 1 { self.edi.clone() } else { havs::repair(c, &self.edi, 12) };
            havs::repair(c, &bounds, 1)
        } else {
            c.clone()
        }
    }
}
