//! Les filtres de VapourSynth et de havsfunc, appliqués à toute une vidéo.
//!
//! Chacun porte le nom de l'appel qu'il remplace dans le script, et rend un `Clip`, dont les images
//! se calculent quand on les demande (voir `clip`). Le calcul d'une image est ailleurs : dans `vs`
//! pour les petits filtres, dans `fmtc` et dans `zimg` pour les changements de taille.
//!
//! Ici, chaque image vient de celles de même rang ; dans `fields`, les filtres touchent aux trames,
//! à la cadence ou à la hauteur.
//!
//! `planes` nomme les plans à traiter : 0 pour la luma, 1 et 2 pour la chroma. Les autres passent
//! tels quels, pris au premier clip.

mod fields;

pub use fields::{
    bob, crop_border, interleave, make_lossless, pad_border, reweave_progressive, select_every_offset,
    separate_double_weave,
};

use crate::clip::Clip;
use crate::fmtc::GaussBlur;
use crate::plane::Plane;
use crate::vs;
use crate::zimg;

/// `op` sur les plans voulus de chaque image.
#[track_caller]
fn on_planes(c: &Clip, planes: &[usize], op: impl Fn(&Plane) -> Plane + Send + Sync + 'static) -> Clip {
    let planes = planes.to_vec();
    c.map(move |f| f.map_planes(|i, p| if planes.contains(&i) { op(p) } else { p.clone() }))
}

/// De même, avec deux clips.
#[track_caller]
fn on_planes2(
    a: &Clip,
    b: &Clip,
    planes: &[usize],
    op: impl Fn(&Plane, &Plane) -> Plane + Send + Sync + 'static,
) -> Clip {
    let planes = planes.to_vec();
    a.zip(b, move |fa, fb| fa.map_planes(|i, p| if planes.contains(&i) { op(p, &fb.planes[i]) } else { p.clone() }))
}

/// std.Merge : a + (b - a)·poids. Les poids vont aux plans dans l'ordre, et le dernier sert aux
/// plans qui restent.
#[track_caller]
pub fn merge(a: &Clip, b: &Clip, weights: &[f64]) -> Clip {
    let w = plane_weights(weights, a.fmt.planes);
    a.zip(b, move |fa, fb| fa.map_planes(|i, p| vs::merge(p, &fb.planes[i], w[i])))
}

pub(crate) fn plane_weights(weights: &[f64], planes: usize) -> Vec<f64> {
    (0..planes).map(|i| weights[i.min(weights.len() - 1)]).collect()
}

/// std.MakeDiff : a - b, où 128 tient lieu de zéro.
#[track_caller]
pub fn make_diff(a: &Clip, b: &Clip, planes: &[usize]) -> Clip {
    on_planes2(a, b, planes, vs::make_diff)
}

/// std.MergeDiff : a + b, où b est une différence.
#[track_caller]
pub fn merge_diff(a: &Clip, b: &Clip, planes: &[usize]) -> Clip {
    on_planes2(a, b, planes, vs::merge_diff)
}

/// std.MaskedMerge : `a` là où le masque est noir, `b` là où il est blanc. Un masque d'un seul plan
/// sert à tous (first_plane).
#[track_caller]
pub fn masked_merge(a: &Clip, b: &Clip, mask: &Clip, planes: &[usize]) -> Clip {
    let planes = planes.to_vec();
    a.zip3(b, mask, move |fa, fb, fm| {
        fa.map_planes(|i, p| {
            if !planes.contains(&i) {
                return p.clone();
            }
            vs::mask_merge(p, &fb.planes[i], fm.planes.get(i).unwrap_or(&fm.planes[0]))
        })
    })
}

/// std.Expr sur un clip : `f` de chaque pixel.
#[track_caller]
pub fn expr1(a: &Clip, planes: &[usize], f: impl Fn(f32) -> f32 + Send + Sync + 'static) -> Clip {
    on_planes(a, planes, move |p| p.map(|x| vs::expr_store(f(f32::from(x)))))
}

/// std.Expr sur deux clips : `f` des deux pixels qui sont à la même place.
#[track_caller]
pub fn expr2(a: &Clip, b: &Clip, planes: &[usize], f: impl Fn(f32, f32) -> f32 + Send + Sync + 'static) -> Clip {
    on_planes2(a, b, planes, move |p, q| p.zip(q, |x, y| vs::expr_store(f(x as f32, y as f32))))
}

/// std.Convolution(matrix=[1, 2, 1, 2, 4, 2, 1, 2, 1]) : un flou léger.
#[track_caller]
pub fn conv121(c: &Clip, planes: &[usize]) -> Clip {
    on_planes(c, planes, vs::conv121)
}

/// std.Convolution(matrix=[1, 2, 1], mode='v') : le même, dans la hauteur seulement.
#[track_caller]
pub fn conv121_v(c: &Clip, planes: &[usize]) -> Clip {
    on_planes(c, planes, vs::conv121_v)
}

/// std.Convolution(matrix=[1, 2, 1], mode='h') : dans la largeur seulement.
#[track_caller]
pub fn conv121_h(c: &Clip, planes: &[usize]) -> Clip {
    on_planes(c, planes, vs::conv121_h)
}

/// rgvs.VerticalCleaner(mode=1) : le pixel du milieu entre un pixel et ses voisins du dessus et du
/// dessous.
#[track_caller]
pub fn vertical_cleaner(c: &Clip, planes: &[usize]) -> Clip {
    on_planes(c, planes, vs::vertical_median)
}

/// rgvs.Repair : `c` borné par les voisins de chaque pixel dans `rep`, de très près (mode 1) ou sans
/// se fier aux deux extrêmes (mode 12).
#[track_caller]
pub fn repair(c: &Clip, rep: &Clip, mode: u8) -> Clip {
    let op = match mode {
        1 => vs::repair1,
        12 => vs::repair12,
        _ => panic!("Repair: mode {mode} is not ported"),
    };
    c.zip(rep, move |a, b| a.map_planes(|i, p| op(p, &b.planes[i])))
}

/// resize.Bilinear(c, w, h). `loc` dit où se place la chroma (_ChromaLocation).
#[track_caller]
pub fn resize(c: &Clip, w: usize, h: usize, loc: zimg::ChromaLoc) -> Clip {
    let fmt = c.fmt.with_size(w, h);
    // Les coefficients de chaque plan, calculés une fois pour toutes les images.
    let plans: Vec<zimg::Resize> = (0..fmt.planes).map(|i| zimg::Resize::new(&c.fmt, &fmt, i, loc)).collect();
    let src = c.clone();
    Clip::new(fmt, c.fps, c.len(), move |n| src.get(n).map_planes(|i, p| plans[i].apply(p)))
}

/// havsfunc.Resize(c, w, h, sw=w + 1e-6, sh=h + 1e-6, kernel='gauss', a1=p, dmode=1) : un flou.
#[track_caller]
pub fn gauss_blur(c: &Clip, p: f64, planes: &[usize]) -> Clip {
    let blurs: Vec<Option<GaussBlur>> =
        (0..c.fmt.planes).map(|i| planes.contains(&i).then(|| GaussBlur::new(&c.fmt, i, p))).collect();
    c.map(move |f| f.map_planes(|i, p| blurs[i].as_ref().map_or_else(|| p.clone(), |blur| blur.apply(p))))
}

/// havsfunc.DitherLumaRebuild(s0=1, chroma) : la luma d'une vidéo va de 16 à 235, on l'étire de 0 à
/// 255 ; et la chroma de même, si on le demande. Les écarts en ressortent mieux.
#[track_caller]
pub fn dither_luma_rebuild(c: &Clip, chroma: bool) -> Clip {
    let table = |f: fn(f32) -> f32| -> [u8; 256] { std::array::from_fn(|x| vs::expr_store(f(x as f32))) };
    let luma = table(|x| ((x - 16.0) / 219.0).clamp(0.0, 1.0) * 256.0);
    let colour = table(|x| (x - 128.0) * 128.0 / 112.0 + 128.0);
    c.map(move |f| {
        f.map_planes(|i, p| match i {
            0 => p.map(|v| luma[usize::from(v)]),
            _ if chroma => p.map(|v| colour[usize::from(v)]),
            _ => p.clone(),
        })
    })
}

/// havsfunc.QTGMC_KeepOnlyBobShimmerFixes : réparer `smooth`, une moyenne, d'après `before`, ce
/// qu'elle a reçu (voir `vs::kobsf`).
///
/// Les deux clips ont presque toujours la même longueur. Sinon (SourceMatch, sur un nombre impair
/// d'images progressives, avec ProgSADMask), `before` a une image de moins, et la correction aussi :
/// l'image en trop reprend la dernière.
#[track_caller]
pub fn kobsf(smooth: &Clip, before: &Clip, rep: i32, chroma: bool) -> Clip {
    let planes: Vec<usize> = if chroma { (0..smooth.fmt.planes).collect() } else { vec![0] };
    let rep = rep as u32;
    if smooth.len() == before.len() {
        return on_planes2(smooth, before, &planes, move |s, b| vs::kobsf(s, b, rep));
    }
    let correction = on_planes2(before, smooth, &planes, move |b, s| vs::kobsf_restore(s, b, rep));
    merge_diff(smooth, &correction, &planes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_weights_per_plane() {
        assert_eq!(plane_weights(&[0.25], 3), [0.25, 0.25, 0.25]);
        assert_eq!(plane_weights(&[0.25, 0.0], 3), [0.25, 0.0, 0.0]);
        assert_eq!(plane_weights(&[0.1, 0.2, 0.3], 3), [0.1, 0.2, 0.3]);
    }
}
