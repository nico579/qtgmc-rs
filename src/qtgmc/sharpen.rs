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
use crate::pixel::Pixel;
use crate::{fused, havs};

/// L'image ravivée, puis bornée si SLMode le demande dès maintenant.
pub fn revive<P: Pixel>(image: &Clip<P>, limit: &Limit<P>, s: &Settings, stages: &mut Stages<P>) -> Clip<P> {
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
fn thin_lines<P: Pixel>(sharp: &Clip<P>, image: &Clip<P>, strength: f64) -> Clip<P> {
    let luma = [0];
    let gain = (strength * 6.0) as f32;
    // Des différences, dont le zéro est au milieu. 'y x - gain * zéro +' : un produit et une somme,
    // que std.Expr fusionne.
    let zero = image.fmt.depth.neutral() as f32;
    let median = havs::vertical_cleaner(image, &luma);
    let to_median = havs::expr2(image, &median, &luma, move |x, y| fma_pixel(y - x, gain, zero));
    let own = havs::conv121_h(&to_median, &luma);
    let around = havs::conv121(&own, &luma);
    let correction = havs::expr2(&own, &around, &luma, move |own, around| {
        if (around - zero).abs() > (own - zero).abs() { around } else { zero }
    });
    havs::merge_diff(sharp, &correction, &luma)
}

/// Sbb : retire de ce que le réaffûtage a ajouté sa part floue. Si toute une région s'est
/// éclaircie, ce n'était pas du détail. Luma seule.
fn back_blend<P: Pixel>(sharp: &Clip<P>, image: &Clip<P>) -> Clip<P> {
    let luma = [0];
    let added = havs::conv121(&havs::make_diff(sharp, image, &luma), &luma);
    havs::make_diff(sharp, &havs::gauss_blur(&added, 5.0, &luma), &luma)
}

/// Ce que le réaffûtage ne doit pas dépasser : le plus petit et le plus grand de ce que
/// montre `edi`, l'image d'avant les moyennes, autour du pixel (SLMode 1 et 3), ou à sa place
/// dans les images voisines (2 et 4).
pub struct Limit<P = u8> {
    edi: Clip<P>,
    /// `edi` et ses voisines, ramenées à sa place.
    seen: Vec<Clip<P>>,
}

impl<P: Pixel> Limit<P> {
    pub fn new(
        edi_super: &SuperClip<P>,
        motion: &Motion<P>,
        s: &Settings,
        stages: &mut Stages<P>,
    ) -> Result<Self, String> {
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
                    return Err(format!(
                        "QTGMC: SLRad={} also looks three frames away, as in havsfunc, and the motion is only \
                         followed over {}: take SLRad=3",
                        s.sl_rad,
                        motion.reach()
                    ));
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
    pub fn hold(&self, c: &Clip<P>, s: &Settings) -> Clip<P> {
        if s.temporal_limit() {
            // SOvs se donne en niveaux de 8 bits ; havsfunc l'arrondit à un niveau du clip.
            let level = f64::from(c.fmt.depth.scale(1));
            fused::temporal_clamp(c, &self.seen, (s.s_ovs * level).round() as i32)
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
