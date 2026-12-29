//! Les filtres qui touchent aux trames, à la cadence ou à la hauteur.
//!
//! Une vidéo entrelacée tisse deux trames dans chaque image : celle du haut tient les lignes paires,
//! celle du bas les autres. `tff` (« top field first ») dit que celle du haut a été prise la
//! première. Une demande au-delà de la fin d'un clip rend sa dernière image, ou sa dernière trame :
//! c'est la règle de VapourSynth, et les cas du bout en viennent tous.

use crate::clip::{Clip, scale_fps};
use crate::fmtc;
use crate::pixel::Pixel;
use crate::plane::{Frame, Plane};
use crate::vs;

/// La parité des lignes de la première trame, puis de la seconde.
fn parities(tff: bool) -> (usize, usize) {
    if tff { (0, 1) } else { (1, 0) }
}

/// Une image faite de la première trame `first` et de la seconde `second`.
fn weave_in_order<P: Pixel>(first: &Plane<P>, second: &Plane<P>, tff: bool) -> Plane<P> {
    if tff { vs::weave(first, second) } else { vs::weave(second, first) }
}

/// havsfunc.Bob(clip, 0, c, tff) : une image par trame, ses autres lignes devinées d'après les
/// siennes.
#[track_caller]
pub fn bob<P: Pixel>(clip: &Clip<P>, c: f64, tff: bool) -> Clip<P> {
    let depth = clip.fmt.depth;
    clip.per_field(tff, move |_, image, parity| image.map_planes(|_, p| fmtc::bob_field(p, parity, c, depth)))
}

/// Weave(clip.std.SeparateFields(tff).std.SelectEvery(4, [0, 3]), tff) : une vidéo à pleine cadence,
/// entrelacée comme l'aurait filmée un caméscope. L'image j tisse la première trame de l'image 2j
/// et la seconde de l'image 2j + 1.
///
/// Un nombre impair d'images laisse une trame seule : elle se tisse avec elle-même, chaque ligne
/// doublée.
#[track_caller]
pub fn reweave_progressive<P: Pixel>(c: &Clip<P>, tff: bool) -> Clip<P> {
    let src = c.clone();
    let (first, second) = parities(tff);
    // SeparateFields double la cadence, SelectEvery la divise par deux, et Weave encore.
    Clip::new(c.fmt, scale_fps(c.fps, 1, 2), c.len().div_ceil(2), move |j| {
        let (a, b) = (src.get(2 * j), src.get(2 * j + 1));
        let other = if 2 * j + 1 < src.len() { second } else { first };
        a.map_planes(|i, p| weave_in_order(&vs::field(p, first), &vs::field(&b.planes[i], other), tff))
    })
}

/// c.SeparateFields(tff).DoubleWeave(tff) : chaque trame tissée avec la suivante, au double de la
/// cadence. L'image 2i est l'image i ; l'image 2i + 1 tisse la seconde trame de i avec la première
/// de i + 1. La toute dernière trame, sans suivante, se tisse avec elle-même.
#[track_caller]
pub fn separate_double_weave<P: Pixel>(c: &Clip<P>, tff: bool) -> Clip<P> {
    let src = c.clone();
    let (first, second) = parities(tff);
    Clip::new(c.fmt, scale_fps(c.fps, 2, 1), 2 * c.len(), move |k| {
        let (i, image) = (k / 2, src.get(k / 2));
        if k % 2 == 0 {
            return (*image).clone();
        }
        let next = (i + 1 < src.len()).then(|| src.get(i + 1));
        image.map_planes(|p, plane| {
            let here = vs::field(plane, second);
            match &next {
                Some(next) => weave_in_order(&vs::field(&next.planes[p], first), &here, tff),
                None => vs::weave(&here, &here),
            }
        })
    })
}

/// std.Interleave : les images des clips tour à tour. Ils ont ici la même longueur.
#[track_caller]
pub fn interleave<P: Pixel>(clips: &[Clip<P>]) -> Clip<P> {
    let clips = clips.to_vec();
    let (k, len) = (clips.len(), clips[0].len());
    Clip::new(clips[0].fmt, scale_fps(clips[0].fps, k as u64, 1), len * k, move |i| {
        (*clips[i % k].get(i / k)).clone()
    })
}

/// std.SelectEvery(cycle, [offset]) : dans chaque groupe de `cycle` images, celle de rang `offset` ;
/// dans le dernier aussi, s'il va jusque-là.
#[track_caller]
pub fn select_every_offset<P: Pixel>(c: &Clip<P>, cycle: usize, offset: usize) -> Clip<P> {
    let src = c.clone();
    let len = c.len() / cycle + usize::from(c.len() % cycle > offset);
    Clip::new(c.fmt, scale_fps(c.fps, 1, cycle as u64), len, move |j| (*src.get(j * cycle + offset)).clone())
}

/// Border=True : resize.Point(w, h + 8, src_top=-4, src_height=h + 8), quatre lignes de plus en haut
/// et en bas, reflets de celles du bord. `by_field` : chaque trame reflète les siennes, comme zimg le
/// fait des images que leur en-tête dit entrelacées.
#[track_caller]
pub fn pad_border<P: Pixel>(c: &Clip<P>, by_field: bool) -> Clip<P> {
    let pad = if by_field { vs::pad_rows_by_field } else { vs::pad_rows };
    border(c, c.fmt.h + 8, pad)
}

/// La fin de Border=True : std.Crop(top=4, bottom=4).
#[track_caller]
pub fn crop_border<P: Pixel>(c: &Clip<P>) -> Clip<P> {
    border(c, c.fmt.h - 8, vs::crop_rows)
}

/// `op` de quatre lignes de luma ; une chroma moins haute en a moins à ajouter, ou à ôter.
#[track_caller]
fn border<P: Pixel>(c: &Clip<P>, h: usize, op: fn(&Plane<P>, usize) -> Plane<P>) -> Clip<P> {
    let src = c.clone();
    let ssy = c.fmt.ssy;
    Clip::new(c.fmt.with_size(c.fmt.w, h), c.fps, c.len(), move |n| {
        src.get(n).map_planes(|i, p| op(p, if i == 0 { 4 } else { 4 >> ssy }))
    })
}

/// havsfunc.QTGMC_MakeLossless(input, source, InputType, tff) : chaque image reprend telles quelles
/// les lignes relevées de `source`. Les autres, devinées, ne s'accordent plus tout à fait avec elles,
/// et un peigne peut paraître ; on en ôte ce qui dépasse.
///
/// L'image 2j prend la première trame de l'image j de `source`, l'image 2j + 1 la seconde. Avec
/// InputType 2 ou 3 (`progressive`), la source a déjà la cadence de la sortie, et l'image n prend
/// l'une ou l'autre trame de l'image n. `input` a parfois une image de plus (un nombre impair
/// d'images, sans ProgSADMask) : la dernière trame de la source lui revient, à une place qui n'est
/// pas la sienne.
#[track_caller]
pub fn make_lossless<P: Pixel>(input: &Clip<P>, source: &Clip<P>, tff: bool, progressive: bool) -> Clip<P> {
    let (input, source) = (input.clone(), source.clone());
    let depth = P::depth(input.fmt.depth);
    let middle = depth.neutral();
    Clip::new(input.fmt, input.fps, input.len(), move |n| -> Frame<P> {
        let parity = |rank: usize| (rank % 2) ^ usize::from(!tff);
        let (real, missing) = (parity(n), 1 - parity(n));
        let woven = |seen: &Plane<P>, guessed: &Plane<P>| {
            if real == 0 { vs::weave(seen, guessed) } else { vs::weave(guessed, seen) }
        };
        // Le rang de la trame à reprendre, et l'image de la source où elle est.
        let rank = if progressive { n.min(source.len() - 1) } else { n };
        let from = source.get(if progressive { rank } else { rank / 2 });
        input.get(n).map_planes(|i, p| {
            let (seen, guessed) = (vs::field(&from.planes[i], parity(rank)), vs::field(p, missing));
            let image = woven(&seen, &guessed);
            // Ce par quoi une ligne devinée dépasse ses deux voisines relevées.
            let spikes = vs::field(&vs::make_diff(&image, &vs::vertical_median(&image), depth), missing);
            // On n'en retient que ce qui se répète d'une ligne devinée à l'autre : le plus petit des
            // deux écarts, et rien s'ils se contredisent. C'est l'expression
            // 'x 128 - y 128 - * 0 < 128 x 128 - abs y 128 - abs < x y ? ?'.
            let comb = vs::vertical_median(&spikes).zip(&spikes, |x, y| {
                let (a, b) = (x.int() - middle, y.int() - middle);
                if a * b < 0 {
                    P::new(middle)
                } else if a.abs() < b.abs() {
                    x
                } else {
                    y
                }
            });
            let comb = vs::repair1(&comb, &vs::remove_grain2(&comb));
            woven(&seen, &vs::make_diff(&guessed, &comb, depth))
        })
    })
}
