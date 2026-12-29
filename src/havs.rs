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
use crate::fma::fma_pixel;
use crate::fmtc::GaussBlur;
use crate::pixel::Pixel;
use crate::plane::Plane;
use crate::vs;
use crate::zimg;

/// `op` sur les plans voulus de chaque image.
#[track_caller]
fn on_planes<P: Pixel>(
    c: &Clip<P>,
    planes: &[usize],
    op: impl Fn(&Plane<P>) -> Plane<P> + Send + Sync + 'static,
) -> Clip<P> {
    let planes = planes.to_vec();
    c.map(move |f| f.map_planes(|i, p| if planes.contains(&i) { op(p) } else { p.clone() }))
}

/// De même, avec deux clips.
#[track_caller]
fn on_planes2<P: Pixel>(
    a: &Clip<P>,
    b: &Clip<P>,
    planes: &[usize],
    op: impl Fn(&Plane<P>, &Plane<P>) -> Plane<P> + Send + Sync + 'static,
) -> Clip<P> {
    let planes = planes.to_vec();
    a.zip(b, move |fa, fb| fa.map_planes(|i, p| if planes.contains(&i) { op(p, &fb.planes[i]) } else { p.clone() }))
}

/// std.Merge : a + (b - a)·poids. Les poids vont aux plans dans l'ordre, et le dernier sert aux
/// plans qui restent.
#[track_caller]
pub fn merge<P: Pixel>(a: &Clip<P>, b: &Clip<P>, weights: &[f64]) -> Clip<P> {
    let w = plane_weights(weights, a.fmt.planes);
    a.zip(b, move |fa, fb| fa.map_planes(|i, p| vs::merge(p, &fb.planes[i], w[i])))
}

pub(crate) fn plane_weights(weights: &[f64], planes: usize) -> Vec<f64> {
    (0..planes).map(|i| weights[i.min(weights.len() - 1)]).collect()
}

/// std.MakeDiff : a - b, où le milieu tient lieu de zéro.
#[track_caller]
pub fn make_diff<P: Pixel>(a: &Clip<P>, b: &Clip<P>, planes: &[usize]) -> Clip<P> {
    let depth = a.fmt.depth;
    on_planes2(a, b, planes, move |a, b| vs::make_diff(a, b, depth))
}

/// std.MergeDiff : a + b, où b est une différence.
#[track_caller]
pub fn merge_diff<P: Pixel>(a: &Clip<P>, b: &Clip<P>, planes: &[usize]) -> Clip<P> {
    let depth = a.fmt.depth;
    on_planes2(a, b, planes, move |a, b| vs::merge_diff(a, b, depth))
}

/// std.MaskedMerge : `a` là où le masque est noir, `b` là où il est blanc. Un masque d'un seul plan
/// sert à tous (first_plane).
#[track_caller]
pub fn masked_merge<P: Pixel>(a: &Clip<P>, b: &Clip<P>, mask: &Clip<P>, planes: &[usize]) -> Clip<P> {
    let (planes, depth) = (planes.to_vec(), a.fmt.depth);
    a.zip3(b, mask, move |fa, fb, fm| {
        fa.map_planes(|i, p| {
            if !planes.contains(&i) {
                return p.clone();
            }
            vs::mask_merge(p, &fb.planes[i], fm.planes.get(i).unwrap_or(&fm.planes[0]), depth)
        })
    })
}

/// std.Expr sur un clip : `f` de chaque pixel.
#[track_caller]
pub fn expr1<P: Pixel>(a: &Clip<P>, planes: &[usize], f: impl Fn(f32) -> f32 + Send + Sync + 'static) -> Clip<P> {
    let depth = a.fmt.depth;
    on_planes(a, planes, move |p| p.map(|x| vs::expr_store(f(x.real()), depth)))
}

/// std.Expr sur deux clips : `f` des deux pixels qui sont à la même place.
#[track_caller]
pub fn expr2<P: Pixel>(
    a: &Clip<P>,
    b: &Clip<P>,
    planes: &[usize],
    f: impl Fn(f32, f32) -> f32 + Send + Sync + 'static,
) -> Clip<P> {
    let depth = a.fmt.depth;
    on_planes2(a, b, planes, move |p, q| p.zip(q, |x, y| vs::expr_store(f(x.real(), y.real()), depth)))
}

/// std.Convolution(matrix=[1, 2, 1, 2, 4, 2, 1, 2, 1]) : un flou léger.
#[track_caller]
pub fn conv121<P: Pixel>(c: &Clip<P>, planes: &[usize]) -> Clip<P> {
    on_planes(c, planes, vs::conv121)
}

/// std.Convolution(matrix=[1, 2, 1], mode='v') : le même, dans la hauteur seulement.
#[track_caller]
pub fn conv121_v<P: Pixel>(c: &Clip<P>, planes: &[usize]) -> Clip<P> {
    on_planes(c, planes, vs::conv121_v)
}

/// std.Convolution(matrix=[1, 2, 1], mode='h') : dans la largeur seulement.
#[track_caller]
pub fn conv121_h<P: Pixel>(c: &Clip<P>, planes: &[usize]) -> Clip<P> {
    on_planes(c, planes, vs::conv121_h)
}

/// rgvs.VerticalCleaner(mode=1) : le pixel du milieu entre un pixel et ses voisins du dessus et du
/// dessous.
#[track_caller]
pub fn vertical_cleaner<P: Pixel>(c: &Clip<P>, planes: &[usize]) -> Clip<P> {
    on_planes(c, planes, vs::vertical_median)
}

/// rgvs.Repair : `c` borné par les voisins de chaque pixel dans `rep`, de très près (mode 1) ou sans
/// se fier aux deux extrêmes (mode 12).
#[track_caller]
pub fn repair<P: Pixel>(c: &Clip<P>, rep: &Clip<P>, mode: u8) -> Clip<P> {
    let op = match mode {
        1 => vs::repair1,
        12 => vs::repair12,
        _ => panic!("Repair: mode {mode} is not ported"),
    };
    c.zip(rep, move |a, b| a.map_planes(|i, p| op(p, &b.planes[i])))
}

/// resize.Bilinear(c, w, h). `loc` dit où se place la chroma (_ChromaLocation).
#[track_caller]
pub fn resize<P: Pixel>(c: &Clip<P>, w: usize, h: usize, loc: zimg::ChromaLoc) -> Clip<P> {
    let fmt = c.fmt.with_size(w, h);
    // Les coefficients de chaque plan, calculés une fois pour toutes les images.
    let plans: Vec<zimg::Resize> = (0..fmt.planes).map(|i| zimg::Resize::new(&c.fmt, &fmt, i, loc)).collect();
    let src = c.clone();
    Clip::new(fmt, c.fps, c.len(), move |n| src.get(n).map_planes(|i, p| plans[i].apply(p)))
}

/// havsfunc.Resize(c, w, h, sw=w + 1e-6, sh=h + 1e-6, kernel='gauss', a1=p, dmode=1) : un flou.
#[track_caller]
pub fn gauss_blur<P: Pixel>(c: &Clip<P>, p: f64, planes: &[usize]) -> Clip<P> {
    let blurs: Vec<Option<GaussBlur>> =
        (0..c.fmt.planes).map(|i| planes.contains(&i).then(|| GaussBlur::new(&c.fmt, i, p))).collect();
    c.map(move |f| f.map_planes(|i, p| blurs[i].as_ref().map_or_else(|| p.clone(), |blur| blur.apply(p))))
}

/// havsfunc.DitherLumaRebuild(s0=1, chroma) : la luma d'une vidéo va de 16 à 235, on l'étire de 0 à
/// 255 ; et la chroma de même, si on le demande. Les écarts en ressortent mieux.
#[track_caller]
pub fn dither_luma_rebuild<P: Pixel>(c: &Clip<P>, chroma: bool) -> Clip<P> {
    let depth = P::depth(c.fmt.depth);
    let level = |v: i32| depth.scale(v) as f32;
    let table = |f: &dyn Fn(f32) -> f32| P::table(|x| vs::expr_store(f(x as f32), depth));
    // 'x 16 - 219 / 0 max 1 min 256 *' et 'x 128 - 128 * 112 / 128 +'. std.Expr multiplie par l'inverse
    // au lieu de diviser, et développe le produit pour ne l'arrondir qu'avec la soustraction.
    let gain = 1.0 / level(219);
    let luma = table(&|x| fma_pixel(x, gain, -(level(16) * gain)).clamp(0.0, 1.0) * level(256));
    let gain = 1.0 / 112.0 * 128.0;
    let colour = table(&|x| fma_pixel(x, gain, -(level(128) * gain)) + level(128));
    c.map(move |f| {
        f.map_planes(|i, p| match i {
            0 => p.look_up(&luma),
            _ if chroma => p.look_up(&colour),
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
pub fn kobsf<P: Pixel>(smooth: &Clip<P>, before: &Clip<P>, rep: i32, chroma: bool) -> Clip<P> {
    let planes: Vec<usize> = if chroma { (0..smooth.fmt.planes).collect() } else { vec![0] };
    let (rep, depth) = (rep as u32, smooth.fmt.depth);
    if smooth.len() == before.len() {
        return on_planes2(smooth, before, &planes, move |s, b| vs::kobsf(s, b, rep, depth));
    }
    let correction = on_planes2(before, smooth, &planes, move |b, s| vs::kobsf_restore(s, b, rep, depth));
    merge_diff(smooth, &correction, &planes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::Format;
    use crate::pixel::Depth;
    use crate::plane::Frame;

    /// La luma étirée à toutes les profondeurs. Le noir et le blanc des vidéos vont aux bouts de
    /// l'échelle, et un pixel porté de 8 à 16 bits arrive où il serait arrivé.
    #[test]
    fn luma_is_stretched_at_every_depth() {
        fn stretched<P: Pixel>(bits: u32, levels: [i32; 6]) -> [Vec<i32>; 2] {
            let depth = Depth::new(bits).unwrap();
            let fmt = Format { w: 6, h: 1, ssx: 0, ssy: 0, planes: 3, depth };
            let row = || Plane::from_vec(6, 1, levels.map(|v| P::new(depth.scale(v))).to_vec());
            let frame = Frame { planes: (0..3).map(|_| row()).collect() };
            let stretched = dither_luma_rebuild(&Clip::from_frames(fmt, (25, 1), vec![frame]), true).get(0);
            [0, 1].map(|i| stretched.planes[i].data.iter().map(|v| v.int()).collect())
        }
        let levels = [0, 16, 100, 128, 235, 255];
        assert_eq!(stretched::<u8>(8, levels), [vec![0, 0, 98, 131, 255, 255], vec![0, 0, 96, 128, 250, 255]]);
        // Sur 10 bits, 84/219 de 1 024, et 128 - 28·128/112 niveaux de 4.
        let [luma, colour] = stretched::<u16>(10, levels);
        assert_eq!((luma, colour), (vec![0, 0, 393, 524, 1023, 1023], vec![0, 0, 384, 512, 1001, 1023]));
        let [luma, colour] = stretched::<u16>(16, levels);
        assert_eq!(luma, [0, 0, 25137, 33516, 65535, 65535]);
        assert_eq!(colour, [0, 0, 24576, 32768, 64073, 65535]);
    }

    #[test]
    fn merge_weights_per_plane() {
        assert_eq!(plane_weights(&[0.25], 3), [0.25, 0.25, 0.25]);
        assert_eq!(plane_weights(&[0.25, 0.0], 3), [0.25, 0.0, 0.0]);
        assert_eq!(plane_weights(&[0.1, 0.2, 0.3], 3), [0.1, 0.2, 0.3]);
    }
}
