//! FFT3DFilter : ôter le bruit d'une image en la décomposant en ondes.
//!
//! Un morceau d'image est une somme d'ondes, les unes lentes, les autres rapides. L'image tient presque
//! entière dans quelques-unes, qui sont fortes ; le bruit, qui n'a aucun ordre, se répand sur toutes, et
//! n'en rend aucune bien forte. Confondus dans les pixels, ils se séparent donc dans les ondes.
//! FFT3DFilter, d'A. G. Balakhnin, dit Fizick, traite ainsi chaque plan :
//!
//! 1. il le coupe en blocs de 32 pixels de côté, qui se recouvrent, et décompose chacun en ses ondes
//!    (`blocks`) ;
//! 2. il retire à chaque onde ce que le bruit a dû lui donner, en s'aidant s'il le peut des images
//!    voisines (`wiener`) ;
//! 3. il refait des pixels avec ce qui reste, et fond les blocs les uns dans les autres (`blocks`).
//!
//! On suit FFT3DFilter R2, porté sous VapourSynth par Yusuke Nakamura et Fredrik Mellbin, avec les
//! réglages que QTGMC lui donne : `sigma`, `bt` et `planes`, les autres par défaut. On le suit jusque
//! dans les libertés que son compilateur a prises avec la source, mais non dans son seul défaut
//! (docs/debruiteurs.md).

mod blocks;
mod wiener;
mod window;

use crate::clip::{Clip, Node, node};
use crate::fftw::Complex;
use crate::pixel::Pixel;
use crate::plane::Plane;
use blocks::{Blocks, STEP};

/// FFT3DFilter(c, sigma, bt = images, planes). `sigma` est la force du bruit, et l'on juge une image sur
/// une, trois ou cinq. Les plans qu'on ne demande pas passent tels quels.
///
/// FFT3DFilter compte `sigma` en niveaux du clip, et sur 16 bits le bruit lui paraîtrait 256 fois plus
/// fort que ce qu'on annonce : il ne retirerait rien. Ici `sigma` est en niveaux de 8 bits, comme partout
/// dans QTGMC.
pub fn fft3dfilter<P: Pixel>(
    c: &Clip<P>,
    sigma: f64,
    images: usize,
    planes: &[usize],
) -> Result<Clip<P>, String> {
    if !matches!(images, 1 | 3 | 5) {
        return Err(format!("FFT3DFilter: bt={images}, expected 1, 3 or 5"));
    }
    let filter = |p: usize| planes.contains(&p).then(|| PlaneFilter::new(c, p)).transpose();
    let filters = (0..c.fmt.planes).map(filter).collect::<Result<Vec<_>, _>>()?;
    let (source, sigma, len) = (c.clone(), sigma as f32 * c.fmt.depth.scale(1) as f32, c.len());
    Ok(Clip::new(c.fmt, c.fps, len, move |n| {
        // Aux deux bouts du clip, où il lui manquerait des voisines, une image se juge seule.
        let radius = images / 2;
        let radius = if n < radius || n + radius >= len { 0 } else { radius };
        source.get(n).map_planes(|p, plane| match &filters[p] {
            Some(filter) => filter.plane(n, radius, sigma),
            None => plane.clone(),
        })
    }))
}

/// Ce qu'il faut pour débruiter un des plans du clip.
struct PlaneFilter {
    blocks: Blocks,
    /// Les ondes de chaque image, qu'on garde : elles servent aussi à juger ses voisines.
    spectra: Node<Vec<Complex>>,
    /// Celles d'un bloc tout blanc.
    flat: Vec<Complex>,
    /// Le zéro du plan : la chroma se compte à partir du gris.
    base: i32,
}

impl PlaneFilter {
    fn new<P: Pixel>(c: &Clip<P>, p: usize) -> Result<PlaneFilter, String> {
        let (w, h) = c.fmt.plane_dims(p);
        if w <= STEP || h <= STEP {
            return Err(format!("FFT3DFilter: plane {p} is too small ({w} x {h})"));
        }
        let depth = c.fmt.depth;
        let blocks = Blocks::new(w, h, depth);
        let base = if p > 0 { depth.neutral() } else { 0 };
        let (source, cut) = (c.clone(), blocks.clone());
        let spectra = node(c.len(), move |n| cut.spectra(&source.get(n).planes[p], base));
        Ok(PlaneFilter { blocks, spectra, flat: Blocks::flat::<P>(depth), base })
    }

    /// Le plan de l'image n, débruité avec l'aide des `radius` images d'avant et d'après.
    fn plane<P: Pixel>(&self, n: usize, radius: usize, sigma: f32) -> Plane<P> {
        let spectra: Vec<_> = (n - radius..=n + radius).map(|n| self.spectra.get(n)).collect();
        self.blocks.join(wiener::clean(&spectra, &self.flat, sigma), self.base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::Format;
    use crate::pixel::Depth;
    use crate::plane::Frame;
    use crate::test_util::{Fnv, Lcg};

    /// Les octets de la référence, sur le clip de tools/fft3dfilter_pins.py --filter : une image à la
    /// fois, puis trois, puis cinq, celles des bouts du clip se jugeant seules. La bande blanche à
    /// gauche y cache le défaut de FFT3DFilter R2 (docs/debruiteurs.md).
    #[test]
    fn fft3dfilter_matches_vapoursynth() {
        let fmt = Format { w: 112, h: 96, ssx: 1, ssy: 1, planes: 3, depth: Depth::EIGHT };
        let mut draws = Lcg(77);
        let mut plane = |n: usize, p: usize| {
            let (w, h) = fmt.plane_dims(p);
            let white = if p == 0 { 48 } else { 24 };
            Plane::from_rows(w, h, |y, row| {
                for (x, v) in row.iter_mut().enumerate() {
                    let noise = draws.next() >> 58;
                    *v = if x < white { 255 } else { ((7 * x + 5 * y + 13 * n + 64 * p) as u64 + noise) as u8 };
                }
            })
        };
        let frames = (0..7).map(|n| Frame { planes: (0..3).map(|p| plane(n, p)).collect() }).collect();
        let clip = Clip::from_frames(fmt, (25, 1), frames);
        let pins: [(f64, usize, &[usize], u64); 3] = [
            (2.0, 1, &[0, 1, 2], 0xc249_0322_2ddd_6c6e),
            (3.0, 3, &[0], 0xa437_9596_5441_75d2),
            (1.5, 5, &[0, 1, 2], 0x2ad1_47b4_0825_b3e7),
        ];
        for (sigma, images, planes, want) in pins {
            let out = fft3dfilter(&clip, sigma, images, planes).unwrap();
            let mut print = Fnv::new();
            for n in 0..out.len() {
                out.get(n).planes.iter().for_each(|p| print.add(&p.data));
            }
            assert_eq!(print.get(), want, "sigma={sigma} images={images} planes={planes:?}");
        }
    }
}
