//! La fin de la chaîne : un flou de bougé, si on le demande, puis les images qu'on garde, les
//! lignes qu'on ôte, ce qu'on écrit dessus.

use super::motion::Motion;
use super::settings::Settings;
use super::{Stages, noise};
use crate::clip::{Clip, planes_of};
use crate::mvtools::{MaskKind, mflowblur};
use crate::pixel::Pixel;
use crate::{havs, text};

/// Ce qui suit la dernière moyenne.
pub fn finish<P: Pixel>(
    image: &Clip<P>,
    motion: &Motion<P>,
    noise: Option<&Clip<P>>,
    s: &Settings,
    stages: &mut Stages<P>,
) -> Result<Clip<P>, String> {
    let image = motion_blur(image, motion, s, stages)?;
    stages.keep("sblurred", &image);
    let image = if s.fps_divisor > 1 { havs::select_every_offset(&image, s.fps_divisor as usize, 0) } else { image };
    let image = if s.border { havs::crop_border(&image) } else { image };
    // ShowNoise ignore tout ce qui précède, comme dans havsfunc.
    let image = match noise {
        Some(noise) if s.show_noise > 0.0 => noise::show(noise, s),
        _ => image,
    };
    let image = match &s.settings_text {
        Some(settings) => text::text(&image, settings)?,
        None => image,
    };
    stages.keep("out", &image);
    Ok(image)
}

/// ShutterBlur : le flou qu'aurait laissé un obturateur ouvert plus longtemps. Il suit les
/// vecteurs, et ne touche que ce qui bouge de plus de SBlurLimit pixels.
fn motion_blur<P: Pixel>(
    image: &Clip<P>,
    motion: &Motion<P>,
    s: &Settings,
    stages: &mut Stages<P>,
) -> Result<Clip<P>, String> {
    let added = (s.shutter_angle_out * s.fps_divisor as f64 - s.shutter_angle_src) * 100.0 / 360.0;
    if added < 0.0 {
        return Err("QTGMC: Cannot reduce motion blur already in source: increase ShutterAngleOut or FPSDivisor".into());
    }
    if added > 200.0 {
        return Err("QTGMC: Exceeded maximum motion blur level: decrease ShutterAngleOut or FPSDivisor".into());
    }

    // Des blocs plus petits retiennent mieux le flou dans les contours de ce qui bouge.
    let [after, before] = match s.shutter_blur {
        ..=0 => return Ok(image.clone()),
        1 => [motion.after(1).clone(), motion.before(1).clone()],
        2 => motion.on_smaller_blocks(2, s)?,
        3 => motion.on_smaller_blocks(4, s)?,
        _ => return Err("QTGMC: ShutterBlur must be between 0 and 3 (list index out of range in havsfunc)".into()),
    };
    let blurred = mflowblur(&motion.super_clip(image, true), &after, &before, added, s.th_scd1, s.th_scd2);
    stages.keep("sblur", &blurred);
    if s.sblur_limit <= 0 {
        return Ok(blurred);
    }
    let moving = motion.mask(MaskKind::Length, s.sblur_limit as f64)?;
    stages.keep("sbMotionMask", &moving);
    Ok(havs::masked_merge(image, &blurred, &moving, &planes_of(&image.fmt, true)))
}
