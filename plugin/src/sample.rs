//! Un petit film pour essayer les portes, et ce que le programme en fait.

use qtgmc::clip::{Clip, Format};
use qtgmc::pixel::{Depth, Pixel};
use qtgmc::plane::{Frame, Plane};
use qtgmc::qtgmc::{Graph, Inject, Params, chain, resolve};
use std::sync::Arc;

/// Des motifs qui glissent, un peu plus clairs si l'on veut, assez doux pour qu'on puisse les suivre, et peu colorés :
/// des couleurs vives ne tiendraient pas dans le rouge, le vert et le bleu d'un hôte sur huit bits.
pub fn film(format: Format, len: usize, light: usize) -> Vec<Arc<Frame>> {
    let pixel = |n: usize, plane: usize, x: usize, y: usize| {
        let (x, y) = ((x + 2 * n + plane) as i32, (y + n) as i32);
        let bumps = (x % 32 - 16).pow(2) / 3 + (y % 24 - 12).pow(2) / 3;
        if plane == 0 { (50 + light as i32 + bumps) as u8 } else { (120 + bumps / 8) as u8 }
    };
    let plane = |n, i| {
        let (w, h) = format.plane_dims(i);
        Plane::from_rows(w, h, |y, row| (0..w).for_each(|x| row[x] = pixel(n, i, x, y)))
    };
    (0..len).map(|n| Arc::new(Frame { planes: (0..format.planes).map(|i| plane(n, i)).collect() })).collect()
}

/// La même image sur plus de bits, dont les derniers ne sont pas vides.
pub fn deepened(frame: &Frame, depth: Depth) -> Arc<Frame<u16>> {
    let deepen = |plane: &Plane| {
        let sixteen = plane.data.iter().enumerate().map(|(i, &v)| 256 * u16::from(v) + (89 * i % 251) as u16);
        Plane::from_vec(plane.w, plane.h, sixteen.map(|v| v >> (16 - depth.bits())).collect())
    };
    Arc::new(Frame { planes: frame.planes.iter().map(deepen).collect() })
}

/// Ce que le programme fait d'un film.
pub fn whole<P: Pixel>(format: Format, film: &[Arc<Frame<P>>], given: &[(&str, &str)]) -> Vec<Arc<Frame<P>>> {
    let mut p = Params { tff: Some(true), interlaced: true, ..Params::default() };
    given.iter().for_each(|(key, value)| p.set(key, value).unwrap());
    let input = Clip::from_shared(format, (25, 1), film.to_vec());
    let out = chain(&input, &Inject::default(), 1, &mut Graph::new(resolve(&p).unwrap())).unwrap();
    (0..out.len()).map(|n| out.get(n)).collect()
}
