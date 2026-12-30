//! Un petit film, et ce que QTGMC en fait. Les essais des flux et ceux des hôtes partent du même : rendu par
//! morceaux ou image par image, il doit revenir pareil.

use crate::clip::{Clip, Format};
use crate::pixel::Depth;
use crate::plane::{Frame, Plane};
use crate::qtgmc::{Graph, Inject, Params, chain, resolve};
use std::convert::Infallible;

/// La forme du petit film.
pub(crate) const FILM: Format = Format { w: 96, h: 64, ssx: 1, ssy: 0, planes: 3, depth: Depth::EIGHT };

/// Des motifs qui glissent d'un pixel par image, assez doux pour qu'on puisse les suivre, et un changement de
/// plan au milieu, où l'image s'inverse.
pub(crate) fn film(len: usize) -> Vec<Frame> {
    let pixel = |n: usize, plane: usize, x: usize, y: usize| {
        let (x, y) = ((x + n) as i64, y as i64);
        let v = 40 + (x % 32 - 16).pow(2) / 3 + (y % 24 - 12).pow(2) / 3 + (7 * x + 3 * y + plane as i64) % 3;
        (if n < len / 2 { v } else { 200 - v }) as u8
    };
    let plane = |n, i| {
        let (w, h) = FILM.plane_dims(i);
        Plane::from_rows(w, h, |y, row| (0..).zip(row).for_each(|(x, out)| *out = pixel(n, i, x, y)))
    };
    (0..len).map(|n| Frame { planes: (0..3).map(|i| plane(n, i)).collect() }).collect()
}

pub(crate) fn settings(given: &[(&str, &str)]) -> Params {
    let mut p = Params { tff: Some(true), ..Params::default() };
    given.iter().for_each(|(key, value)| p.set(key, value).unwrap());
    p
}

pub(crate) fn qtgmc(p: &Params) -> impl Fn(&Clip) -> Result<Clip, String> {
    |clip: &Clip| chain(clip, &Inject::default(), 4, &mut Graph::new(resolve(p)?))
}

/// Ce que rend QTGMC d'un film qu'il a tout entier sous la main.
pub(crate) fn whole(frames: &[Frame], p: &Params) -> Vec<Frame> {
    let clip = qtgmc(p)(&Clip::from_frames(FILM, (25, 1), frames.to_vec())).unwrap();
    let mut out = Vec::new();
    let Ok(()) = clip.render(4, |frame| {
        out.push(frame.clone());
        Ok::<_, Infallible>(())
    });
    out
}
