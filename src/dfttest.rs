//! dfttest : ôter le bruit d'une image en la décomposant en ondes, dans le temps comme dans l'espace.
//!
//! L'idée est celle de FFT3DFilter : l'image tient dans quelques ondes fortes, le bruit se répand sur
//! toutes, et l'on retire à chacune ce qu'il a dû lui donner (voir `fft3dfilter`). dfttest, de Kevin
//! Stone, dit tritical, y met plus de soin, et beaucoup plus de temps :
//!
//! - ses blocs, de 16 pixels de côté, se suivent tous les 4 pixels : chaque pixel est dans seize d'entre
//!   eux, et l'on additionne leurs avis ;
//! - un bloc réunit le même carré de une, trois ou cinq images qui se suivent, et le temps s'y décompose
//!   comme l'espace. On n'en garde que l'image du milieu ;
//! - sa fenêtre est une cloche, sans plateau.
//!
//! On suit la révision 6 du dfttest de HolyWu pour VapourSynth, dans sa version AVX2, avec les réglages
//! que QTGMC lui donne : `sigma`, `tbsize` et `planes`, les autres par défaut. La référence installée est
//! pourtant la révision 7 : docs/debruiteurs.md dit pourquoi, et ce qui les sépare.
//!
//! Tant de blocs font tant de calculs qu'on ne les mène pas un par un : huit voisins passent de front, chacun
//! dans une voie des registres du processeur (`simd::Lanes`), et en ressortent comme s'ils étaient passés seuls.
//!
//! Quelle que soit la profondeur du clip, tout se calcule en niveaux de 8 bits, avec leurs fractions :
//! `sigma` a donc partout le même sens.

use crate::clip::Clip;
use crate::fftw::{Complex, Dft16};
use crate::fma::{BaseFma, Fma};
use crate::pixel::{Depth, Pixel};
use crate::plane::{Plane, folded};
use crate::pool::filled;
use crate::simd::{BaseLanes, Lanes, truncate};

/// Le côté d'un bloc, ses pixels dans une image, et le pas d'un bloc au suivant.
const SIDE: usize = 16;
const PIXELS: usize = SIDE * SIDE;
const STEP: usize = 4;
/// Ce que deux blocs voisins ont en commun sur une ligne.
const OVERLAP: usize = SIDE - STEP;
/// Combien de pas font un bloc : autant de blocs se partagent chaque pixel d'une ligne.
const SHARES: usize = SIDE / STEP;
/// Une ligne de blocs en compte un multiple de ceci, le plus qu'un processeur mène de front.
const ABREAST: usize = 8;

/// DFTTest(c, sigma, tbsize = images, planes). Un bloc réunit une, trois ou cinq images. Les plans qu'on
/// ne demande pas passent tels quels.
pub fn dfttest<P: Pixel>(
    c: &Clip<P>,
    sigma: f64,
    images: usize,
    planes: &[usize],
) -> Result<Clip<P>, String> {
    let filter = Filter::new(sigma as f32, images, c.fmt.depth);
    let filter = filter.ok_or(format!("DFTTest: tbsize={images}, expected 1, 3 or 5"))?;
    if images > c.len() {
        return Err("DFTTest: tbsize must be less than or equal to the number of frames in the clip".into());
    }
    let (source, planes) = (c.clone(), planes.to_vec());
    Ok(Clip::new(c.fmt, c.fps, c.len(), move |n| {
        let middle = images / 2;
        let frames: Vec<_> = (0..images).map(|i| source.get_clamped((n + i) as isize - middle as isize)).collect();
        frames[middle].map_planes(|p, plane| {
            if !planes.contains(&p) {
                return plane.clone();
            }
            filter.plane(&frames.iter().map(|frame| &frame.planes[p]).collect::<Vec<_>>())
        })
    }))
}

/// Ce qui ne dépend pas des images.
struct Filter {
    /// Combien d'images réunit un bloc.
    images: usize,
    dft: Dft16,
    /// Ce que pèse chacun de ses pixels, le même dans toutes les images.
    window: [f32; PIXELS],
    /// Les ondes d'un bloc tout blanc.
    flat: Vec<Complex>,
    /// La puissance du bruit dans une onde.
    noise: f32,
    depth: Depth,
}

impl Filter {
    /// Rien si `images` n'est pas 1, 3 ou 5.
    fn new(sigma: f32, images: usize, depth: Depth) -> Option<Filter> {
        let dft = Dft16::new(images)?;
        let bell = bell();
        // La transformée aller et retour multiplie les pixels par leur nombre : la fenêtre, qui sert à
        // l'aller et au retour, en porte la racine.
        let scale = 1.0 / ((PIXELS * images) as f64).sqrt();
        let window = std::array::from_fn(|i| (bell[i / SIDE] * bell[i % SIDE] * scale) as f32);

        let weights = || (0..images).flat_map(|_| window);
        let power = weights().fold(0f32, |power, w| power + w * w);
        let mut flat = vec![Complex::default(); dft.complex_len()];
        for image in flat.chunks_exact_mut(Dft16::IMAGE) {
            Dft16::r2c::<BaseFma, f32>(&window.map(|w| 255.0 * w), image);
        }
        dft.forward_in_time::<BaseFma, f32>(&mut flat);
        Some(Filter { images, dft, window, flat, noise: sigma / (1.0 / power), depth })
    }

    /// Un plan débruité. `stack` le donne dans chacune des images qu'un bloc réunit.
    fn plane<P: Pixel>(&self, stack: &[&Plane<P>]) -> Plane<P> {
        let (w, h, depth) = (stack[0].w, stack[0].h, P::depth(self.depth));
        // Un nombre entier de blocs, et de quoi couvrir les bords autant de fois que le reste.
        let padded = |n: usize| n.next_multiple_of(SIDE) + 2 * OVERLAP;
        let (left, top) = ((padded(w) - w) / 2, (padded(h) - h) / 2);
        // Des blocs de plus, à droite, complètent le dernier groupe. Ils ne touchent pas à l'image, qui
        // finit avant eux.
        let wide = (padded(w) - OVERLAP).next_multiple_of(STEP * ABREAST) + OVERLAP;
        let from = |i: usize, first: usize, n: usize| folded(i as isize - first as isize, n);
        let columns: Vec<usize> = in_files(wide).map(|x| from(x, left, w)).collect();
        let rows: Vec<usize> = (0..padded(h)).map(|y| from(y, top, h)).collect();
        let stack: Vec<Plane<P>> = stack.iter().map(|plane| plane.rearranged(&columns, &rows)).collect();

        let sums = self.denoise(&stack);
        let level = depth.scale(1) as f32;
        let mut line = vec![0f32; wide];
        Plane::from_rows(w, h, |y, out| {
            let files = sums[(y + top) * wide..][..wide].chunks_exact(wide / STEP);
            for (file, sums) in files.enumerate() {
                line.chunks_exact_mut(STEP).zip(sums).for_each(|(step, &sum)| step[file] = sum);
            }
            for (out, &sum) in out.iter_mut().zip(&line[left..]) {
                *out = P::bounded(truncate(sum * level + 0.5), depth);
            }
        })
    }

    /// L'image du milieu, débruitée mais pas encore arrondie, rangée par files comme celles de `stack`.
    fn denoise<P: Pixel>(&self, stack: &[Plane<P>]) -> Vec<f32> {
        #[cfg(target_feature = "sse2")]
        if std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma") {
            // SAFETY : AVX2 et FMA sont présents, on vient de le vérifier.
            return unsafe { self.denoise_fast(stack) };
        }
        self.denoise_with::<BaseFma, BaseLanes, P>(stack)
    }

    /// Huit blocs de front, pour les processeurs qui ont AVX2 et FMA : seule la vitesse change.
    #[cfg(target_feature = "sse2")]
    #[target_feature(enable = "avx2,fma")]
    fn denoise_fast<P: Pixel>(&self, stack: &[Plane<P>]) -> Vec<f32> {
        self.denoise_with::<crate::fma::HwFma, crate::simd::Eight, P>(stack)
    }

    #[inline(always)]
    fn denoise_with<F: Fma, V: Lanes, P: Pixel>(&self, stack: &[Plane<P>]) -> Vec<f32> {
        let (w, h) = (stack[0].w, stack[0].h);
        let blocks = (w - OVERLAP) / STEP;
        assert!(blocks.is_multiple_of(ABREAST));
        let mut sums = filled(w * h, 0f32);
        let mut pixels = [V::default(); PIXELS];
        let mut waves = vec![Complex::default(); self.dft.complex_len()];
        for y in (0..=h - SIDE).step_by(STEP) {
            for block in (0..blocks).step_by(V::LANES) {
                for (image, waves) in stack.iter().zip(waves.chunks_exact_mut(Dft16::IMAGE)) {
                    self.take(image, (block, y), &mut pixels);
                    Dft16::r2c::<F, V>(&pixels, waves);
                }
                self.dft.forward_in_time::<F, V>(&mut waves);
                self.clean(&mut waves);
                self.dft.backward_in_time::<F, V>(&mut waves);
                // On ne garde que l'image du milieu : inutile de refaire les pixels des autres.
                let middle = &mut waves[self.images / 2 * Dft16::IMAGE..];
                Dft16::c2r::<F, V>(middle, &mut pixels);
                self.add::<F, V>(&pixels, &mut sums[y * w + block..], w);
            }
        }
        sums
    }

    /// Les pixels de plusieurs blocs qui se suivent, dans une image, pesés par la fenêtre. Le premier de ces
    /// blocs commence à la ligne y, et `block` est son rang sur cette ligne.
    #[inline(always)]
    fn take<V: Lanes, P: Pixel>(
        &self,
        image: &Plane<P>,
        (block, y): (usize, usize),
        out: &mut [V; PIXELS],
    ) {
        // Une puissance de deux : la division tombe juste.
        let level = 1.0 / P::depth(self.depth).scale(1) as f32;
        for line in 0..SIDE {
            for file in 0..STEP {
                let at = (y + line) * image.w + file * (image.w / STEP) + block;
                let pixels = &image.data[at..][..SHARES - 1 + V::LANES];
                for step in 0..SHARES {
                    let i = line * SIDE + step * STEP + file;
                    out[i] = V::pixels(&pixels[step..]) * V::all(self.window[i] * level);
                }
            }
        }
    }

    /// Retire à chaque onde ce que le bruit a dû lui donner. On met d'abord de côté l'aplat qui a la
    /// lumière du bloc, pour que ses ondes les plus faibles ne passent pas pour du bruit.
    #[inline(always)]
    fn clean<V: Lanes>(&self, waves: &mut [Complex<V>]) {
        let level = waves[0].re / V::all(self.flat[0].re);
        for (wave, flat) in waves.iter_mut().zip(&self.flat) {
            let flat = Complex { re: V::all(flat.re), im: V::all(flat.im) } * level;
            let detail = *wave - flat;
            let power = detail.re * detail.re + detail.im * detail.im;
            let kept = (power - V::all(self.noise)) * (power + V::all(1e-15)).rcp_newton();
            *wave = detail * kept.positive() + flat;
        }
    }

    /// Ajoute les mêmes blocs, pesés encore une fois, à l'image, dont les lignes font `w` pixels.
    #[inline(always)]
    fn add<F: Fma, V: Lanes>(&self, blocks: &[V; PIXELS], sums: &mut [f32], w: usize) {
        // Chaque pixel reçoit la part de quatre de ces blocs, et un autre ordre changerait le dernier chiffre
        // de leur somme. Il faut le leur, de gauche à droite : d'abord celui que le pixel termine.
        for step in (0..SHARES).rev() {
            for line in 0..SIDE {
                for file in 0..STEP {
                    let i = line * SIDE + step * STEP + file;
                    let sums = &mut sums[line * w + file * (w / STEP) + step..][..V::LANES];
                    V::fma::<F>(blocks[i], V::all(self.window[i]), V::load(sums)).store(sums);
                }
            }
        }
    }
}

/// Les pixels d'une ligne, rangés en quatre files : 0, 4, 8..., puis 1, 5, 9..., et ainsi de suite.
///
/// Un bloc commence quatre pixels après le précédent. Le premier pixel de huit blocs qui se suivent est donc en
/// 0, 4, 8... 28, et le deuxième en 1, 5, 9... 29 : dans une file, ces huit-là se touchent, et le processeur les
/// lit d'un coup.
fn in_files(w: usize) -> impl Iterator<Item = usize> {
    (0..STEP).flat_map(move |file| (file..w).step_by(STEP))
}

/// Une ligne de la fenêtre : une cloche de Hann. Un pixel y tombe sous quatre blocs ; ses quatre poids
/// sont mis à l'échelle pour que leurs carrés fassent un.
fn bell() -> [f64; SIDE] {
    use std::f64::consts::TAU;
    let hann: [f64; SIDE] = std::array::from_fn(|i| 0.5 - 0.5 * libm::cos(TAU * (i as f64 + 0.5) / SIDE as f64));
    std::array::from_fn(|i| {
        let squares: f64 = (i % STEP..SIDE).step_by(STEP).map(|k| hann[k] * hann[k]).sum();
        hann[i] / squares.sqrt()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::Format;
    use crate::fma::SoftFma;
    use crate::pixel::Depth;
    use crate::plane::Frame;
    use crate::test_util::{Fnv, Lcg};

    /// Un dégradé, avec du bruit : `draw` en donne un tirage.
    fn noisy(w: usize, h: usize, first: usize, draw: &mut impl FnMut() -> u64) -> Plane {
        Plane::from_rows(w, h, |y, row| {
            row.iter_mut().enumerate().for_each(|(x, v)| *v = ((7 * x + 5 * y + first) as u64 + draw()) as u8)
        })
    }

    #[test]
    fn overlapping_windows_complete_each_other() {
        let bell = bell();
        for i in 0..STEP {
            let sum: f64 = (i..SIDE).step_by(STEP).map(|k| bell[k] * bell[k]).sum();
            assert!((sum - 1.0).abs() < 1e-12, "i = {i} : {sum}");
        }
    }

    /// Les octets de la référence, sur le clip de tools/dfttest_pins.py --dfttest.
    #[test]
    fn dfttest_matches_vapoursynth() {
        let fmt = Format { w: 72, h: 40, ssx: 1, ssy: 0, planes: 3, depth: Depth::EIGHT };
        let mut draws = Lcg(42);
        let mut plane = |n: usize, p: usize| {
            let (w, h) = fmt.plane_dims(p);
            noisy(w, h, 13 * n + 64 * p, &mut || draws.next() >> 59)
        };
        let frames = (0..5).map(|n| Frame { planes: (0..3).map(|p| plane(n, p)).collect() }).collect();
        let clip = Clip::from_frames(fmt, (25, 1), frames);
        let pins: [(f64, usize, &[usize], u64); 3] = [
            (8.0, 1, &[0], 0x23f2_90e9_fda8_e0bb),
            (8.0, 3, &[0], 0x33f5_e6c1_214f_d239),
            (16.0, 5, &[0, 1, 2], 0xe1e6_dc5f_b4f3_c1f1),
        ];
        for (sigma, images, planes, want) in pins {
            let out = dfttest(&clip, sigma, images, planes).unwrap();
            let mut print = Fnv::new();
            for n in 0..out.len() {
                out.get(n).planes.iter().for_each(|p| print.add(&p.data));
            }
            assert_eq!(print.get(), want, "sigma={sigma} images={images} planes={planes:?}");
        }
    }

    /// Un clip de 16 bits dont les octets bas sont vides rend, à l'arrondi près, ce que rend celui de
    /// 8 bits : `sigma` garde son sens.
    #[test]
    fn sigma_keeps_its_meaning_at_any_depth() {
        let mut draws = Lcg(5);
        let stack: Vec<Plane> = (0..3).map(|n| noisy(64, 48, 17 * n, &mut || draws.next() >> 59)).collect();
        let bytes = Filter::new(8.0, 3, Depth::EIGHT).unwrap().plane(&stack.iter().collect::<Vec<_>>());
        for bits in [10, 16] {
            let depth = Depth::new(bits).unwrap();
            let deepen = |p: &Plane| {
                Plane::from_rows(p.w, p.h, |y, row| {
                    row.iter_mut().zip(p.row(y)).for_each(|(v, &byte)| *v = depth.scale(byte.into()) as u16)
                })
            };
            let deep: Vec<Plane<u16>> = stack.iter().map(deepen).collect();
            let words = Filter::new(8.0, 3, depth).unwrap().plane(&deep.iter().collect::<Vec<_>>());
            for (&byte, &word) in bytes.data.iter().zip(words.data.iter()) {
                // De part et d'autre, un demi-niveau au plus.
                let apart = (depth.scale(byte.into()) - i32::from(word)).abs();
                assert!(2 * apart <= depth.scale(1) + 2, "{bits} bits : {byte} et {word}");
            }
        }
    }

    /// Plusieurs blocs de front, par l'instruction FMA, ou un par un, par le calcul : les mêmes sommes, dernier
    /// chiffre compris.
    #[test]
    fn blocks_abreast_agree_with_blocks_alone() {
        let mut draws = Lcg(7);
        let stack: Vec<Plane> = (0..5).map(|n| noisy(108, 64, 17 * n, &mut || draws.next() >> 58)).collect();
        for images in [1, 3, 5] {
            let filter = Filter::new(8.0, images, Depth::EIGHT).unwrap();
            let one_by_one = filter.denoise_with::<SoftFma, f32, _>(&stack[..images]);
            assert_eq!(one_by_one, filter.denoise(&stack[..images]), "{images} images");
        }
    }

    /// Une image unie est tout aplat : il n'y a rien à lui retirer.
    #[test]
    fn flat_frames_stay_flat() {
        let fmt = Format { w: 40, h: 24, ssx: 1, ssy: 0, planes: 3, depth: Depth::EIGHT };
        let clip = Clip::from_frames(fmt, (25, 1), vec![fmt.blank(117u8); 3]);
        for images in [1, 3] {
            let out = dfttest(&clip, 8.0, images, &[0]).unwrap();
            assert!(out.get(1).planes[0].data.iter().all(|&v| v == 117), "{images} images");
        }
    }
}
