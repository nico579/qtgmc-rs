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
//! deux fois : à la main pour les octets, dans les instructions d'Intel et d'ARM, chez `avx2` et chez
//! `neon`, et simplement, dans une fonction `..._base`, pour les autres pixels, les autres processeurs,
//! et pour vérifier.

#[cfg(target_feature = "sse2")]
mod avx2;
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(test)]
mod tests;
#[cfg(target_feature = "sse2")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

use crate::clip::Clip;
use crate::fma::fma_pixel;
use crate::havs::plane_weights;
use crate::pixel::{Depth, Pixel, Wide};
use crate::plane::{Frame, Plane, nearest};
use crate::simd::multiversion;
use crate::vs::around::{column_sums, edge_sums};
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
pub fn binomial0<P: Pixel>(bobbed: &Clip<P>, tr0: i64, planes: &[usize], cut: Option<f64>) -> Clip<P> {
    assert!(tr0 == 1 || tr0 == 2, "TR0 vaut 1 ou 2");
    let (src, planes) = (bobbed.clone(), planes.to_vec());
    let (radius, depth) = (tr0 as isize, bobbed.fmt.depth);
    let weight = |w: f64| merge_weight(w) as i16;
    let (quarter, share, eighth) = (weight(0.25), weight(0.357), weight(0.125));
    Clip::new(bobbed.fmt, bobbed.fps, bobbed.len(), move |n| {
        let around = |k: isize| src.get(nearest(n as isize + k, src.len()));
        let mut frames: Vec<Arc<Frame<P>>> = (-radius..=radius).map(around).collect();
        if let Some(threshold) = cut {
            keep_one_scene(&mut frames, threshold, depth);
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
fn keep_one_scene<P: Pixel>(frames: &mut [Arc<Frame<P>>], threshold: f64, depth: Depth) {
    let middle = frames.len() / 2;
    let cut = |i: usize| luma_difference(&frames[i], &frames[i + 1], depth) > threshold;
    let first = (0..middle).rev().find(|&i| cut(i)).map_or(0, |i| i + 1);
    let last = (middle..frames.len() - 1).find(|&i| cut(i)).unwrap_or(frames.len() - 1);
    for i in (0..first).chain(last + 1..frames.len()) {
        frames[i] = frames[middle].clone();
    }
}

/// L'écart moyen des lumas de deux images, de 0 à 1 (PlaneStatsDiff).
fn luma_difference<P: Pixel>(a: &Frame<P>, b: &Frame<P>, depth: Depth) -> f64 {
    let (a, b) = (&a.planes[0].data, &b.planes[0].data);
    let sum: u64 = a.iter().zip(b.iter()).map(|(&x, &y)| u64::from(x.int().abs_diff(y.int()))).sum();
    sum as f64 / (a.len() as f64 * f64::from(P::depth(depth).peak()))
}

/// La moyenne de trois lignes, puis un Merge de poids `w` vers celle du milieu.
fn average3_row<P: Pixel>(r: [&[P]; 3], out: &mut [P], w: i16) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some(r), Some(out)) = (P::bytes(r), P::bytes_mut(out))
        && kernels::handles(out.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::average3_row(r, out, w) };
    }
    average3_row_base(r, out, w);
}

multiversion! {
    /// AverageFrames calcule en flottant, et la chroma par ses écarts au milieu. Comme un tiers ou un
    /// cinquième d'entier ne tombe jamais au milieu de deux autres, une division entière qui arrondit
    /// au plus proche dit la même chose.
    fn average3_row_base<P: Pixel>(r: [&[P]; 3], out: &mut [P], w: i16) {
        let [a, b, c] = r.map(|r| &r[..out.len()]);
        for (x, o) in out.iter_mut().enumerate() {
            let sum = a[x].wide() + b[x].wide() + c[x].wide();
            *o = merge_px(P::narrow((sum + P::Wide::new(1)) / P::Wide::new(3)), b[x], w);
        }
    }
}

/// La moyenne des trois lignes du milieu, un Merge de poids `w1` vers celle des cinq, un autre de
/// poids `w2` vers la ligne du milieu.
fn average5_row<P: Pixel>(r: [&[P]; 5], out: &mut [P], w1: i16, w2: i16) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some(r), Some(out)) = (P::bytes(r), P::bytes_mut(out))
        && kernels::handles(out.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::average5_row(r, out, w1, w2) };
    }
    average5_row_base(r, out, w1, w2);
}

multiversion! {
    fn average5_row_base<P: Pixel>(r: [&[P]; 5], out: &mut [P], w1: i16, w2: i16) {
        let [a, b, c, d, e] = r.map(|r| &r[..out.len()]);
        for (x, o) in out.iter_mut().enumerate() {
            let near = b[x].wide() + c[x].wide() + d[x].wide();
            let all = near + a[x].wide() + e[x].wide();
            let three = P::narrow((near + P::Wide::new(1)) / P::Wide::new(3));
            let five = P::narrow((all + P::Wide::new(2)) / P::Wide::new(5));
            *o = merge_px(merge_px(three, five, w1), c[x], w2);
        }
    }
}

/// `bobbed` (y), ramené à trois niveaux au plus de l'image réparée (x). C'est l'expression
/// 'x 3 + y < x 3 + x 3 - y > x 3 - y ? ?'.
#[inline(always)]
pub fn tweak<P: Pixel>(x: P, y: P, depth: Depth) -> P {
    let three = P::Wide::new(P::depth(depth).scale(3));
    P::narrow(y.wide().max(x.wide() - three).min(x.wide() + three))
}

/// L'image floue (x), tirée vers `tweak` (y) de moitié, ou de deux niveaux si elle en est loin :
/// 'x 7 + y < x 2 + x 7 - y > x 2 - x 51 * y 49 * + 100 / ? ?'. std.Expr ne divise pas par cent : il
/// multiplie par son inverse.
#[inline(always)]
fn search_expr<P: Pixel>(x: P, y: P, depth: Depth) -> P {
    let scale = |levels| P::depth(depth).scale(levels) as f32;
    let (seven, two) = (scale(7), scale(2));
    let (x, y) = (x.real(), y.real());
    let mean = (x * 51.0 + y * 49.0) * (1.0 / 100.0);
    let mean = if x - seven > y { x - two } else { mean };
    expr_store(if x + seven < y { x + two } else { mean }, depth)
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
pub fn search_clip<P: Pixel>(
    blurred: &Clip<P>,
    repair0: &Clip<P>,
    bobbed: &Clip<P>,
    planes: &[usize],
    weights: &[f64],
) -> Clip<P> {
    let weights = plane_weights(weights, blurred.fmt.planes);
    let (planes, depth) = (planes.to_vec(), blurred.fmt.depth);
    blurred.zip3(repair0, bobbed, move |blurred, sharp, bobbed| {
        blurred.map_planes(|p, blurred| {
            let (sharp, bobbed) = (&sharp.planes[p], &bobbed.planes[p]);
            if !planes.contains(&p) {
                return merge(blurred, sharp, weights[p]);
            }
            let w = merge_weight(weights[p]);
            Plane::from_rows(blurred.w, blurred.h, |y, out| {
                search_row(blurred.row(y), sharp.row(y), bobbed.row(y), out, w, depth)
            })
        })
    })
}

fn search_row<P: Pixel>(blurred: &[P], sharp: &[P], bobbed: &[P], out: &mut [P], w: i32, depth: Depth) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some([blurred, sharp, bobbed]), Some(out)) = (P::bytes([blurred, sharp, bobbed]), P::bytes_mut(out))
        && kernels::handles(out.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::search_row(blurred, sharp, bobbed, out, w) };
    }
    search_row_base(blurred, sharp, bobbed, out, w, depth);
}

multiversion! {
    fn search_row_base<P: Pixel>(blurred: &[P], sharp: &[P], bobbed: &[P], out: &mut [P], w: i32, depth: Depth) {
        for (((o, &b), &s), &y) in out.iter_mut().zip(blurred).zip(sharp).zip(bobbed) {
            let spatial = match w {
                0 => b,
                32768 => s,
                w => merge_px(b, s, w as i16),
            };
            *o = search_expr(spatial, tweak(s, y, depth), depth);
        }
    }
}

/// Les poids 1-4-6-4-1 retrouvés en mêlant deux moyennes égales et l'image :
/// Merge(Merge(degrain1, degrain2, 0.2), edi, 0.0625).
#[track_caller]
pub fn binomial1<P: Pixel>(degrain1: &Clip<P>, degrain2: &Clip<P>, edi: &Clip<P>) -> Clip<P> {
    let (w1, w2) = (merge_weight(0.2) as i16, merge_weight(0.0625) as i16);
    degrain1.zip3(degrain2, edi, move |a, b, edi| {
        a.map_planes(|p, a| {
            let (b, edi) = (&b.planes[p], &edi.planes[p]);
            Plane::from_rows(a.w, a.h, |y, out| merge_twice_row(a.row(y), b.row(y), edi.row(y), out, w1, w2))
        })
    })
}

fn merge_twice_row<P: Pixel>(a: &[P], b: &[P], c: &[P], out: &mut [P], w1: i16, w2: i16) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some([a, b, c]), Some(out)) = (P::bytes([a, b, c]), P::bytes_mut(out))
        && kernels::handles(out.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::merge_twice_row(a, b, c, out, w1, w2) };
    }
    merge_twice_row_base(a, b, c, out, w1, w2);
}

multiversion! {
    fn merge_twice_row_base<P: Pixel>(a: &[P], b: &[P], c: &[P], out: &mut [P], w1: i16, w2: i16) {
        for (((o, &a), &b), &c) in out.iter_mut().zip(a).zip(b).zip(c) {
            *o = merge_px(merge_px(a, b, w1), c, w2);
        }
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
pub fn resharp<P: Pixel>(lossed1: &Clip<P>, s_mode: i64, sharp_adj: f32, precise: bool) -> Clip<P> {
    assert!(s_mode == 1 || s_mode == 2, "SMode vaut 1 ou 2");
    let depth = lossed1.fmt.depth;
    lossed1.map(move |f| f.map_planes(|_, p| resharp_plane(p, s_mode == 2, sharp_adj, precise, depth)))
}

/// Un plan de `resharp`. Le flou ne lit que trois lignes ; avec `vertical` (SMode=2), celles de
/// vresharp se calculent au fur et à mesure, et tiennent dans un anneau.
fn resharp_plane<P: Pixel>(
    plane: &Plane<P>,
    vertical: bool,
    sharp_adj: f32,
    precise: bool,
    depth: Depth,
) -> Plane<P> {
    let (w, h) = (plane.w, plane.h);
    // Une ligne entre ses voisines ; celles du bord se répètent.
    let around = |y: usize| [y.saturating_sub(1), y, (y + 1).min(h - 1)];
    let mut sums = vec![P::Wide::default(); w];
    let mut ring = vec![P::default(); if vertical { 3 * w } else { 0 }];
    let mut next = 0;
    Plane::from_rows(w, h, |y, out| {
        let near = around(y);
        while vertical && next <= near[2] {
            let [above, row, below] = around(next).map(|r| plane.row(r));
            vresharp_row([above, row, below], &mut ring[next % 3 * w..][..w], precise, depth);
            next += 1;
        }
        let blur = near.map(|r| if vertical { &ring[r % 3 * w..][..w] } else { plane.row(r) });
        sharpen_row(plane.row(y), blur, &mut sums, out, sharp_adj, depth);
    })
}

/// Une ligne de vresharp : le milieu entre le plus clair et le plus sombre d'un pixel et de ses
/// voisins du dessus et du dessous. Avec Precise, elle revient d'un niveau vers la ligne.
///
/// Un niveau tout rond, même s'il en restait moins à faire : au-delà de 8 bits, elle peut donc la
/// dépasser. C'est ce que dit le script.
fn vresharp_row<P: Pixel>(rows: [&[P]; 3], out: &mut [P], precise: bool, depth: Depth) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some([above, row, below]), Some(out)) = (P::bytes(rows), P::bytes_mut(out))
        && kernels::handles(out.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::vresharp_row(above, row, below, out, precise) };
    }
    vresharp_row_base(rows, out, precise, depth);
}

multiversion! {
    fn vresharp_row_base<P: Pixel>(rows: [&[P]; 3], out: &mut [P], precise: bool, depth: Depth) {
        let half = merge_weight(0.5) as i16;
        let level = P::Wide::new(if precise { P::depth(depth).scale(1) } else { 0 });
        let [above, row, below] = rows;
        for (((o, &a), &b), &c) in out.iter_mut().zip(above).zip(row).zip(below) {
            let middle = merge_px(a.max(b).max(c), a.min(b).min(c), half);
            let nearer = if middle > b { middle.wide() - level } else { middle.wide() };
            *o = P::bounded(if middle < b { middle.wide() + level } else { nearer }, depth);
        }
    }
}

/// 'x x y - sharpAdj * +', où x est un pixel de `row` et y le flou des trois lignes de `blur`. Ce flou
/// est entier jusqu'à sa dernière division, et se fait en deux fois, comme `vs::conv121` : `sums`
/// reçoit les sommes des colonnes.
fn sharpen_row<P: Pixel>(
    row: &[P],
    blur: [&[P]; 3],
    sums: &mut [P::Wide],
    out: &mut [P],
    sharp_adj: f32,
    depth: Depth,
) {
    sharpen_inner(row, blur, sums, out, sharp_adj, depth);
    let ([left, right], last) = (edge_sums(sums), row.len() - 1);
    out[0] = sharpen_px(row[0], left, sharp_adj, depth);
    out[last] = sharpen_px(row[last], right, sharp_adj, depth);
}

/// `sharpen_row` sans ses deux colonnes de bord.
fn sharpen_inner<P: Pixel>(
    row: &[P],
    blur: [&[P]; 3],
    sums: &mut [P::Wide],
    out: &mut [P],
    sharp_adj: f32,
    depth: Depth,
) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some([row]), Some(blur)) = (P::bytes([row]), P::bytes(blur))
        && let (Some(sums), Some(out)) = (P::Wide::shorts_mut(sums), P::bytes_mut(out))
        && kernels::handles_sharpen(out.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::sharpen_inner(row, blur, sums, out, sharp_adj) };
    }
    sharpen_inner_base(row, blur, sums, out, sharp_adj, depth);
}

multiversion! {
    fn sharpen_inner_base<P: Pixel>(
        row: &[P],
        blur: [&[P]; 3],
        sums: &mut [P::Wide],
        out: &mut [P],
        sharp_adj: f32,
        depth: Depth,
    ) {
        column_sums(blur, sums);
        if out.len() > 2 {
            let n = out.len() - 2;
            let (row, a, b, c) = (&row[1..n + 1], &sums[..n], &sums[1..n + 1], &sums[2..n + 2]);
            for (x, o) in out[1..n + 1].iter_mut().enumerate() {
                *o = sharpen_px(row[x], a[x] + (b[x] << 1) + c[x], sharp_adj, depth);
            }
        }
    }
}

/// Un pixel, d'après la somme de poids 16 qui donne son flou. Le produit et la somme s'arrondissent
/// d'un seul coup, comme le fait std.Expr.
#[inline(always)]
fn sharpen_px<P: Pixel>(x: P, sum: P::Wide, sharp_adj: f32, depth: Depth) -> P {
    let blur = div_pow2_even(sum, 4);
    expr_store(fma_pixel((x.wide() - blur).int() as f32, sharp_adj, x.real()), depth)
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
/// `refs` est la liste de ces images, trois ou cinq, et `ovs` se compte dans les niveaux de la vidéo.
#[track_caller]
pub fn temporal_clamp<P: Pixel>(c: &Clip<P>, refs: &[Clip<P>], ovs: i32) -> Clip<P> {
    let (src, refs, depth) = (c.clone(), refs.to_vec(), c.fmt.depth);
    // Au-delà du blanc, un dépassement plus grand ne change plus rien.
    let white = P::depth(depth).peak();
    let ovs = ovs.clamp(-white - 1, white + 1);
    Clip::new(c.fmt, c.fps, c.len(), move |n| {
        let refs: Vec<Arc<Frame<P>>> = refs.iter().map(|r| r.get(n)).collect();
        src.get(n).map_planes(|p, plane| {
            let refs: Vec<&Plane<P>> = refs.iter().map(|r| &r.planes[p]).collect();
            Plane::from_rows(plane.w, plane.h, |y, out| match refs[..] {
                [a, b, c] => temporal_clamp_row(plane.row(y), [a, b, c].map(|r| r.row(y)), out, ovs, depth),
                [a, b, c, d, e] => {
                    temporal_clamp_row(plane.row(y), [a, b, c, d, e].map(|r| r.row(y)), out, ovs, depth)
                }
                _ => unreachable!("trois ou cinq images de référence"),
            })
        })
    })
}

fn temporal_clamp_row<P: Pixel, const N: usize>(c: &[P], refs: [&[P]; N], out: &mut [P], ovs: i32, depth: Depth) {
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    if let (Some([c]), Some(refs), Some(out)) = (P::bytes([c]), P::bytes(refs), P::bytes_mut(out))
        && let Ok(ovs) = u8::try_from(ovs)
        && kernels::handles(out.len())
    {
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        return unsafe { kernels::temporal_clamp_row(c, refs, out, ovs) };
    }
    temporal_clamp_row_base(c, refs, out, ovs, depth);
}

multiversion! {
    /// Les extrêmes de chaque pixel, puis 'x y SOvs + min z SOvs - max'.
    fn temporal_clamp_row_base<P: Pixel, const N: usize>(
        c: &[P],
        refs: [&[P]; N],
        out: &mut [P],
        ovs: i32,
        depth: Depth,
    ) {
        let (refs, ovs) = (refs.map(|r| &r[..out.len()]), P::Wide::new(ovs));
        for (x, (o, &v)) in out.iter_mut().zip(c).enumerate() {
            let (mut low, mut high) = (refs[0][x], refs[0][x]);
            for r in &refs[1..] {
                (low, high) = (low.min(r[x]), high.max(r[x]));
            }
            *o = P::bounded(v.wide().min(high.wide() + ovs).max(low.wide() - ovs), depth);
        }
    }
}
