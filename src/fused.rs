//! Des étages de QTGMC faits d'un trait.
//!
//! Le script enchaîne des filtres, et chacun lit des images entières pour en écrire une nouvelle : un
//! filtre de VapourSynth ne peut rien transmettre d'autre au suivant. Ici, cinq suites de ces filtres
//! se calculent en un seul passage. Les arrondis restent ceux de chaque filtre, et le résultat est le
//! même à l'octet ; seuls disparaissent les images intermédiaires et leurs allers et retours en
//! mémoire.
//!
//! - `binomial0`, la moyenne qui prépare l'image pour chercher (TR0) ;
//! - `search_clip`, le flou de cette image et ses bornes (SrchClipPP=3) ;
//! - `binomial1`, les mélanges de la première moyenne le long du mouvement (TR1=2) ;
//! - `resharp`, le réaffûtage (SMode) ;
//! - `temporal_clamp`, ses limites dans le temps (SLMode 2 et 4).
//!
//! Chacun cite les filtres qu'il remplace, et un essai l'y confronte. Le calcul d'une ligne est écrit
//! deux fois : à la main pour les processeurs d'Intel et d'ARM, chez `avx2` et chez `neon`, et
//! simplement, dans une fonction `..._base`, pour les autres processeurs et pour vérifier.

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(test)]
mod tests;
#[cfg(target_arch = "x86_64")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

use crate::clip::Clip;
use crate::fma::fma_pixel;
use crate::havs::plane_weights;
use crate::plane::{Frame, Plane, nearest};
use crate::vs::{div_pow2_even, expr_store, merge, merge_px, merge_weight};
use std::sync::Arc;

/// Une moyenne de poids 1-2-1 (`tr0` 1) ou 1-4-6-4-1 (2), sans s'occuper du mouvement :
///
/// ```text
/// ts1 = AverageFrames(bobbed, [1] * 3, planes=CMplanes)
/// ts2 = AverageFrames(bobbed, [1] * 5, planes=CMplanes)
/// TR0 = 1 : Merge(ts1, bobbed, 0.25)
/// TR0 = 2 : Merge(Merge(ts1, ts2, 0.357), bobbed, 0.125)
/// ```
///
/// Les plans hors de `planes`, la chroma sans ChromaMotion, passent tels quels.
///
/// `cut` arrête la moyenne aux changements de plan : c'est l'écart moyen de luma, de 0 à 1, au-delà
/// duquel deux images voisines ne montrent plus la même scène. havsfunc le demande, par
/// `scenechange=28/255`, mais AverageFrames attend là un entier et lit 0 : pour faire comme lui,
/// None.
#[track_caller]
pub fn binomial0(bobbed: &Clip, tr0: i64, planes: &[usize], cut: Option<f64>) -> Clip {
    assert!(tr0 == 1 || tr0 == 2, "TR0 vaut 1 ou 2");
    let (src, planes) = (bobbed.clone(), planes.to_vec());
    let radius = tr0 as isize;
    let weight = |w: f64| merge_weight(w) as i16;
    let (quarter, share, eighth) = (weight(0.25), weight(0.357), weight(0.125));
    Clip::new(bobbed.fmt, bobbed.fps, bobbed.len(), move |n| {
        let around = |k: isize| src.get(nearest(n as isize + k, src.len()));
        let mut frames: Vec<Arc<Frame>> = (-radius..=radius).map(around).collect();
        if let Some(threshold) = cut {
            keep_one_scene(&mut frames, threshold);
        }
        frames[radius as usize].map_planes(|p, middle| {
            if !planes.contains(&p) {
                return middle.clone();
            }
            Plane::from_rows(middle.w, middle.h, |y, out| {
                let row = |i: usize| frames[i].planes[p].row(y);
                if radius == 1 {
                    average3_row(std::array::from_fn(row), out, quarter);
                } else {
                    average5_row(std::array::from_fn(row), out, share, eighth);
                }
            })
        })
    })
}

/// Met l'image du milieu à la place de celles qu'un changement de plan en sépare : en s'éloignant du
/// milieu, tout ce qui suit un écart au-dessus du seuil.
fn keep_one_scene(frames: &mut [Arc<Frame>], threshold: f64) {
    let middle = frames.len() / 2;
    let cut = |i: usize| luma_difference(&frames[i], &frames[i + 1]) > threshold;
    let first = (0..middle).rev().find(|&i| cut(i)).map_or(0, |i| i + 1);
    let last = (middle..frames.len() - 1).find(|&i| cut(i)).unwrap_or(frames.len() - 1);
    for i in (0..first).chain(last + 1..frames.len()) {
        frames[i] = frames[middle].clone();
    }
}

/// L'écart moyen des lumas de deux images, de 0 à 1 (PlaneStatsDiff).
fn luma_difference(a: &Frame, b: &Frame) -> f64 {
    let (a, b) = (&a.planes[0].data, &b.planes[0].data);
    let sum: u64 = a.iter().zip(b.iter()).map(|(&x, &y)| u64::from(x.abs_diff(y))).sum();
    sum as f64 / (a.len() as f64 * 255.0)
}

/// La moyenne de trois lignes, puis un Merge de poids `w` vers celle du milieu.
fn average3_row(r: [&[u8]; 3], out: &mut [u8], w: i16) {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if kernels::handles(out.len()) {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::average3_row(r, out, w) };
    }
    average3_row_base(r, out, w);
}

/// AverageFrames calcule en flottant, et la chroma par ses écarts à 128. Comme un tiers ou un
/// cinquième d'entier ne tombe jamais au milieu de deux autres, une division entière qui arrondit au
/// plus proche dit la même chose.
fn average3_row_base(r: [&[u8]; 3], out: &mut [u8], w: i16) {
    for (x, o) in out.iter_mut().enumerate() {
        let sum: u16 = r.iter().map(|r| u16::from(r[x])).sum();
        *o = merge_px(((sum + 1) / 3) as u8, r[1][x], w);
    }
}

/// La moyenne des trois lignes du milieu, un Merge de poids `w1` vers celle des cinq, un autre de
/// poids `w2` vers la ligne du milieu.
fn average5_row(r: [&[u8]; 5], out: &mut [u8], w1: i16, w2: i16) {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if kernels::handles(out.len()) {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::average5_row(r, out, w1, w2) };
    }
    average5_row_base(r, out, w1, w2);
}

fn average5_row_base(r: [&[u8]; 5], out: &mut [u8], w1: i16, w2: i16) {
    for (x, o) in out.iter_mut().enumerate() {
        let [a, b, c, d, e] = r.map(|r| u16::from(r[x]));
        let (three, five) = ((b + c + d + 1) / 3, (a + b + c + d + e + 2) / 5);
        *o = merge_px(merge_px(three as u8, five as u8, w1), r[2][x], w2);
    }
}

/// `bobbed` (y), ramené à trois niveaux au plus de l'image réparée (x). C'est l'expression
/// 'x 3 + y < x 3 + x 3 - y > x 3 - y ? ?'.
#[inline(always)]
pub fn tweak(x: f32, y: f32) -> f32 {
    y.clamp(x - 3.0, x + 3.0)
}

/// L'image floue (x), tirée vers `tweak` (y) de moitié, ou de deux niveaux si elle en est loin :
/// 'x 7 + y < x 2 + x 7 - y > x 2 - x 51 * y 49 * + 100 / ? ?'.
#[inline(always)]
fn search_expr(x: f32, y: f32) -> f32 {
    if x + 7.0 < y {
        x + 2.0
    } else if x - 7.0 > y {
        x - 2.0
    } else {
        (x * 51.0 + y * 49.0) / 100.0
    }
}

/// La fin de l'image faite pour chercher : au flou, on rend un peu de l'image nette, puis on
/// l'empêche de s'écarter de `bobbed` :
///
/// ```text
/// spatialBlur = Merge(blurred, repair0, weight)
/// tweaked = Expr([repair0, bobbed], tweak, planes=CMplanes)
/// srchClip = Expr([spatialBlur, tweaked], search_expr, planes=CMplanes)
/// ```
///
/// Hors de `planes`, le flou et son Merge suffisent. `weights` suit std.Merge (voir `havs::merge`).
#[track_caller]
pub fn search_clip(blurred: &Clip, repair0: &Clip, bobbed: &Clip, planes: &[usize], weights: &[f64]) -> Clip {
    let weights = plane_weights(weights, blurred.fmt.planes);
    let planes = planes.to_vec();
    blurred.zip3(repair0, bobbed, move |blurred, sharp, bobbed| {
        blurred.map_planes(|p, blurred| {
            let (sharp, bobbed) = (&sharp.planes[p], &bobbed.planes[p]);
            if !planes.contains(&p) {
                return merge(blurred, sharp, weights[p]);
            }
            let w = merge_weight(weights[p]);
            Plane::from_rows(blurred.w, blurred.h, |y, out| {
                search_row(blurred.row(y), sharp.row(y), bobbed.row(y), out, w)
            })
        })
    })
}

fn search_row(blurred: &[u8], sharp: &[u8], bobbed: &[u8], out: &mut [u8], w: i32) {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if kernels::handles(out.len()) {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::search_row(blurred, sharp, bobbed, out, w) };
    }
    search_row_base(blurred, sharp, bobbed, out, w);
}

fn search_row_base(blurred: &[u8], sharp: &[u8], bobbed: &[u8], out: &mut [u8], w: i32) {
    for (((o, &b), &s), &y) in out.iter_mut().zip(blurred).zip(sharp).zip(bobbed) {
        let spatial = match w {
            0 => b,
            32768 => s,
            w => merge_px(b, s, w as i16),
        };
        let tweaked = expr_store(tweak(f32::from(s), f32::from(y)));
        *o = expr_store(search_expr(f32::from(spatial), f32::from(tweaked)));
    }
}

/// Les poids 1-4-6-4-1 retrouvés en mêlant deux moyennes égales et l'image :
/// Merge(Merge(degrain1, degrain2, 0.2), edi, 0.0625).
#[track_caller]
pub fn binomial1(degrain1: &Clip, degrain2: &Clip, edi: &Clip) -> Clip {
    let (w1, w2) = (merge_weight(0.2) as i16, merge_weight(0.0625) as i16);
    degrain1.zip3(degrain2, edi, move |a, b, edi| {
        a.map_planes(|p, a| {
            let (b, edi) = (&b.planes[p], &edi.planes[p]);
            Plane::from_rows(a.w, a.h, |y, out| merge_twice_row(a.row(y), b.row(y), edi.row(y), out, w1, w2))
        })
    })
}

fn merge_twice_row(a: &[u8], b: &[u8], c: &[u8], out: &mut [u8], w1: i16, w2: i16) {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if kernels::handles(out.len()) {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::merge_twice_row(a, b, c, out, w1, w2) };
    }
    merge_twice_row_base(a, b, c, out, w1, w2);
}

fn merge_twice_row_base(a: &[u8], b: &[u8], c: &[u8], out: &mut [u8], w1: i16, w2: i16) {
    for (((o, &a), &b), &c) in out.iter_mut().zip(a).zip(b).zip(c) {
        *o = merge_px(merge_px(a, b, w1), c, w2);
    }
}

/// Raviver : ce qui distingue un pixel d'un flou, compté plus fort :
///
/// ```text
/// SMode=1 : resharp = Expr([lossed1, Convolution(lossed1, [1, 2, 1, 2, 4, 2, 1, 2, 1])], 'x x y - sharpAdj * +')
/// SMode=2 : vresharp1 = Merge(Maximum(lossed1, vertical), Minimum(lossed1, vertical))
///           vresharp = Precise ? Expr([vresharp1, lossed1], 'x y < x 1 + x y > x 1 - x ? ?') : vresharp1
///           resharp = Expr([lossed1, Convolution(vresharp, [1, 2, 1, 2, 4, 2, 1, 2, 1])], 'x x y - sharpAdj * +')
/// ```
#[track_caller]
pub fn resharp(lossed1: &Clip, s_mode: i64, sharp_adj: f32, precise: bool) -> Clip {
    assert!(s_mode == 1 || s_mode == 2, "SMode vaut 1 ou 2");
    lossed1.map(move |f| f.map_planes(|_, p| resharp_plane(p, s_mode == 2, sharp_adj, precise)))
}

/// Un plan de `resharp`. Le flou ne lit que trois lignes ; avec `vertical` (SMode=2), celles de
/// vresharp se calculent au fur et à mesure, et tiennent dans un anneau.
fn resharp_plane(plane: &Plane, vertical: bool, sharp_adj: f32, precise: bool) -> Plane {
    let (w, h) = (plane.w, plane.h);
    // Une ligne entre ses voisines ; celles du bord se répètent.
    let around = |y: usize| [y.saturating_sub(1), y, (y + 1).min(h - 1)];
    let mut sums = vec![0u16; w];
    let mut ring = vec![0u8; if vertical { 3 * w } else { 0 }];
    let mut next = 0;
    Plane::from_rows(w, h, |y, out| {
        let near = around(y);
        while vertical && next <= near[2] {
            let [above, row, below] = around(next).map(|r| plane.row(r));
            vresharp_row(above, row, below, &mut ring[next % 3 * w..][..w], precise);
            next += 1;
        }
        let blur = near.map(|r| if vertical { &ring[r % 3 * w..][..w] } else { plane.row(r) });
        sharpen_row(plane.row(y), blur, &mut sums, out, sharp_adj);
    })
}

/// Une ligne de vresharp : le milieu entre le plus clair et le plus sombre d'un pixel et de ses
/// voisins du dessus et du dessous. Avec Precise, elle revient d'un niveau vers la ligne.
fn vresharp_row(above: &[u8], row: &[u8], below: &[u8], out: &mut [u8], precise: bool) {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if kernels::handles(out.len()) {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::vresharp_row(above, row, below, out, precise) };
    }
    vresharp_row_base(above, row, below, out, precise);
}

fn vresharp_row_base(above: &[u8], row: &[u8], below: &[u8], out: &mut [u8], precise: bool) {
    let half = merge_weight(0.5) as i16;
    for (((o, &a), &b), &c) in out.iter_mut().zip(above).zip(row).zip(below) {
        let middle = merge_px(a.max(b).max(c), a.min(b).min(c), half);
        *o = if !precise || middle == b {
            middle
        } else if middle < b {
            middle + 1
        } else {
            middle - 1
        };
    }
}

/// 'x x y - sharpAdj * +', où x est un pixel de `row` et y le flou des trois lignes de `blur`. Ce flou
/// est entier jusqu'à sa dernière division, et se fait en deux fois : `sums` reçoit les sommes
/// 1-2-1 des colonnes, que l'on somme ensuite dans la largeur.
fn sharpen_row(row: &[u8], blur: [&[u8]; 3], sums: &mut [u16], out: &mut [u8], sharp_adj: f32) {
    let w = out.len();
    sharpen_inner(row, blur, sums, out, sharp_adj);
    // Aux deux bords, la colonne répétée.
    out[0] = sharpen_px(row[0], 3 * sums[0] + sums[1.min(w - 1)], sharp_adj);
    out[w - 1] = sharpen_px(row[w - 1], sums[w.saturating_sub(2)] + 3 * sums[w - 1], sharp_adj);
}

/// `sharpen_row` sans ses deux colonnes de bord.
fn sharpen_inner(row: &[u8], blur: [&[u8]; 3], sums: &mut [u16], out: &mut [u8], sharp_adj: f32) {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if kernels::handles_sharpen(out.len()) {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::sharpen_inner(row, blur, sums, out, sharp_adj) };
    }
    sharpen_inner_base(row, blur, sums, out, sharp_adj);
}

fn sharpen_inner_base(row: &[u8], blur: [&[u8]; 3], sums: &mut [u16], out: &mut [u8], sharp_adj: f32) {
    for (x, s) in sums.iter_mut().enumerate() {
        let [a, b, c] = blur.map(|r| u16::from(r[x]));
        *s = a + 2 * b + c;
    }
    for x in 1..out.len().saturating_sub(1) {
        out[x] = sharpen_px(row[x], sums[x - 1] + 2 * sums[x] + sums[x + 1], sharp_adj);
    }
}

/// Un pixel, d'après la somme de poids 16 qui donne son flou. Le produit et la somme s'arrondissent
/// d'un seul coup, comme le fait std.Expr.
#[inline(always)]
fn sharpen_px(x: u8, sum: u16, sharp_adj: f32) -> u8 {
    let (x, blur) = (f32::from(x), f32::from(div_pow2_even(sum, 4)));
    expr_store(fma_pixel(x - blur, sharp_adj, x))
}

/// Borner `c` par ce que montrent l'image et ses voisines remises en place, à `ovs` niveaux près :
///
/// ```text
/// tMax = Expr([edi, fComp1], 'x y max'), puis Expr([tMax, bComp1], 'x y max')
/// tMin = Expr([edi, fComp1], 'x y min'), puis Expr([tMin, bComp1], 'x y min')
/// (SLRad > 1 : de même avec fComp3 et bComp3)
/// Clamp(c, tMax, tMin, SOvs, SOvs)
/// ```
///
/// `refs` est la liste de ces images, trois ou cinq.
#[track_caller]
pub fn temporal_clamp(c: &Clip, refs: &[Clip], ovs: f32) -> Clip {
    let (src, refs) = (c.clone(), refs.to_vec());
    Clip::new(c.fmt, c.fps, c.len(), move |n| {
        let refs: Vec<Arc<Frame>> = refs.iter().map(|r| r.get(n)).collect();
        src.get(n).map_planes(|p, plane| {
            let refs: Vec<&Plane> = refs.iter().map(|r| &r.planes[p]).collect();
            match refs[..] {
                [a, b, c] => temporal_clamp_plane(plane, [a, b, c], ovs),
                [a, b, c, d, e] => temporal_clamp_plane(plane, [a, b, c, d, e], ovs),
                _ => unreachable!("trois ou cinq images de référence"),
            }
        })
    })
}

fn temporal_clamp_plane<const N: usize>(c: &Plane, refs: [&Plane; N], ovs: f32) -> Plane {
    // SOvs vient de havsfunc en entier : les octets suffisent alors.
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if kernels::handles(c.w) && (0.0..=255.0).contains(&ovs) && ovs.fract() == 0.0 {
        return Plane::from_rows(c.w, c.h, |y, out| {
            // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
            unsafe { kernels::temporal_clamp_row(c.row(y), refs.map(|r| r.row(y)), out, ovs as u8) }
        });
    }
    temporal_clamp_base(c, refs, ovs)
}

/// Les extrêmes de chaque pixel, puis 'x y SOvs + min z SOvs - max'.
fn temporal_clamp_base<const N: usize>(c: &Plane, refs: [&Plane; N], ovs: f32) -> Plane {
    Plane::from_rows(c.w, c.h, |y, out| {
        let refs = refs.map(|r| r.row(y));
        for (x, (o, &v)) in out.iter_mut().zip(c.row(y)).enumerate() {
            let (low, high) = refs.iter().fold((255, 0), |(low, high), r| (r[x].min(low), r[x].max(high)));
            *o = expr_store(f32::from(v).min(f32::from(high) + ovs).max(f32::from(low) - ovs));
        }
    })
}
