//! MMask : un masque tiré des vecteurs (MVMask.c, MaskFun.cpp).
//!
//! Chaque bloc donne un pixel, d'autant plus clair que le bloc s'est déplacé loin, ou qu'on l'a mal
//! retrouvé, au choix. Cette petite image est ensuite agrandie à la taille de la vidéo. Elle sert à
//! n'appliquer un traitement que là où le mouvement le demande.
//!
//! MVTools ne sait le faire que sur 8 bits. Le masque du port prend la profondeur de la vidéo, et le
//! blanc y reste le blanc, comme dans le MMask d'AviSynth+.

use super::enlarge::enlarge;
use super::{Mv, VectorClip, VectorField};
use crate::clip::{Clip, Format};
use crate::pixel::Pixel;
use crate::plane::{Frame, Plane};
use crate::pool::filled;

/// Les deux masques de MMask dont QTGMC se sert.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MaskKind {
    /// `kind=0` : la longueur des vecteurs (ShutterBlur, SBlurLimit).
    Length,
    /// `kind=1` : la SAD des blocs (ProgSADMask).
    Sad,
}

/// Les seuils de changement de scène que MVTools prend faute d'autres (voir `VectorField::usable`).
const THSCD1: i64 = 400;
const THSCD2: i64 = 130;

/// MMask, ses autres réglages laissés à leur défaut. Un bloc devient tout à fait blanc quand son
/// vecteur atteint `ml` pixels, ou que ses pixels s'écartent en moyenne de `ml / 4` niveaux de 8 bits.
///
/// Une image sans vecteurs utilisables donne un masque noir ; un clip gris, un masque 4:4:4, comme
/// dans MVTools.
#[track_caller]
pub fn mmask<P: Pixel>(c: &Clip<P>, vectors: &VectorClip, kind: MaskKind, ml: f64) -> Clip<P> {
    let fmt = if c.fmt.is_gray() { Format { ssx: 0, ssy: 0, planes: 3, ..c.fmt } } else { c.fmt };
    let vectors = vectors.clone();
    Clip::new(fmt, c.fps, c.len(), move |n| {
        let field = vectors.node.get(n);
        if !field.usable(THSCD1, THSCD2) {
            return fmt.blank(P::default());
        }
        let small = per_block(&field, kind, ml);
        let luma = mask_plane(&small, &field, (1, 1), fmt);
        let chroma = mask_plane(&small, &field, (1 << fmt.ssx, 1 << fmt.ssy), fmt);
        Frame { planes: vec![luma, chroma.clone(), chroma] }
    })
}

/// Un pixel par bloc.
fn per_block(field: &VectorField, kind: MaskKind, ml: f64) -> Vec<i32> {
    let white = field.depth.peak();
    let pixel = |value: f64| ((f64::from(white) * value) as i32).min(white);
    let pixels = |value: &dyn Fn(&Mv) -> f64| field.mv.iter().map(|v| pixel(value(v))).collect();
    // Ce facteur est en simple précision, comme son carré ; le reste du calcul, en double.
    let factor = 1.0f32 / ml as f32;
    match kind {
        MaskKind::Length => {
            let (parts, factor) = ((field.pel * field.pel) as f64, f64::from(factor * factor));
            // MVTools élève à la puissance 1/2, par le pow de mingw-w64. Il ne peut différer de cette
            // racine, qui est exacte, que par son dernier bit.
            pixels(&|v| (f64::from(v.x * v.x + v.y * v.y) / parts * factor).sqrt())
        }
        MaskKind::Sad => {
            let area = field.depth.scale((field.blocks.blk * field.blocks.blk) as i32);
            let factor = 4.0 * f64::from(factor) / f64::from(area);
            pixels(&|v| v.sad as f64 * factor)
        }
    }
}

/// Le masque d'un plan : la petite image, agrandie à ce que couvrent les blocs, puis prolongée par sa
/// dernière colonne et sa dernière ligne.
fn mask_plane<P: Pixel>(small: &[i32], field: &VectorField, (xr, yr): (usize, usize), fmt: Format) -> Plane<P> {
    let (w, h) = field.blocks.covered();
    let (w, h) = (w / xr, h / yr);
    let mut covered = filled(w * h, P::default());
    enlarge(small, (field.blocks.nbx, field.blocks.nby), (w, h), |x, y, v| covered[y * w + x] = P::new(v));
    Plane::from_rows(fmt.w / xr, fmt.h / yr, |y, out| {
        let row = &covered[y.min(h - 1) * w..][..w];
        out[..w].copy_from_slice(row);
        out[w..].fill(row[w - 1]);
    })
}
