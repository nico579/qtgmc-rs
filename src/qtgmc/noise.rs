//! Le bruit : le mesurer, l'ôter, en rendre.
//!
//! Les moyennes de QTGMC débruitent déjà. Si on le demande, un vrai débruiteur, dfttest ou
//! FFT3DFilter, passe d'abord, et sépare la source de son bruit. NoiseProcess=1 travaille
//! ensuite sur la source propre ; NoiseProcess=2 sur la source telle quelle, et n'a mesuré le
//! bruit que pour en rendre une part à la fin : une image sans aucun grain paraît morte, et
//! ce qu'un débruiteur emporte n'est jamais tout à fait du bruit.

use super::motion::Motion;
use super::settings::Settings;
use super::{Stages, unsupported};
use crate::clip::{Clip, planes_of};
use crate::dfttest::dfttest;
use crate::fft3dfilter::fft3dfilter;
use crate::fma::fma_pixel;
use crate::havs;
use crate::mvtools::{SubPixel, msuper};
use crate::pixel::Pixel;
use crate::plane::{Frame, Plane};

/// La source sur laquelle travailler, et, si l'on doit en rendre, le bruit retiré, une image
/// par trame.
pub fn split<P: Pixel>(
    source: &Clip<P>,
    motion: &Motion<P>,
    s: &Settings,
    stages: &mut Stages<P>,
) -> Result<(Clip<P>, Option<Clip<P>>), String> {
    if s.noise_process <= 0 {
        return Ok((source.clone(), None));
    }
    if s.denoiser == "knlmeanscl" {
        return Err(unsupported(&format!("NoiseProcess={} (denoiser {})", s.noise_process, s.denoiser)));
    }
    if s.restores_noise() && s.input_type <= 0 && s.noise_deint == "generate" {
        // havsfunc complète alors les lignes par un bruit tiré au hasard.
        return Err(unsupported("NoiseDeint='generate' (AddGrain)"));
    }

    let clean = denoise(source, motion, s)?;
    stages.keep("denoised", &clean);
    let noise = s.restores_noise().then(|| removed(source, &clean, motion, s));
    if let Some(noise) = &noise {
        stages.keep("finalnoise", noise);
    }
    Ok((if s.noise_process == 1 { clean } else { source.clone() }, noise))
}

/// La source débruitée, trame par trame si elle est entrelacée.
fn denoise<P: Pixel>(source: &Clip<P>, motion: &Motion<P>, s: &Settings) -> Result<Clip<P>, String> {
    // Les trames, agrandies à la hauteur de l'image, pour laquelle on a cherché le mouvement.
    let whole = if s.input_type > 0 { source.clone() } else { havs::bob(source, 1.0, s.tff) };

    // Le débruiteur compare chaque image à ses voisines dans le temps. DenoiseMC les remet
    // d'abord en place : chaque image devient une petite suite, dont on garde le milieu.
    let radius = s.noise_tr as usize;
    let length = 2 * radius + 1;
    let in_place = s.denoise_mc && radius > 0;
    let window = if in_place { havs::interleave(&neighbours_in_place(&whole, radius, motion, s)) } else { whole };
    let planes = planes_of(&source.fmt, s.chroma_noise);
    let clean = if s.denoiser == "dfttest" {
        dfttest(&window, s.sigma * 4.0, length, &planes)?
    } else {
        // Pour havsfunc, tout autre mot désigne FFT3DFilter.
        fft3dfilter(&window, s.sigma, length, &planes)?
    };
    let clean = if in_place { havs::select_every_offset(&clean, length, radius) } else { clean };

    Ok(if s.input_type > 0 { clean } else { havs::reweave_progressive(&clean, s.tff) })
}

/// Les images d'avant, la présente, celles d'après, toutes ramenées à la place de celle-ci.
fn neighbours_in_place<P: Pixel>(c: &Clip<P>, radius: usize, motion: &Motion<P>, s: &Settings) -> Vec<Clip<P>> {
    // Le filtre de Wiener, que MSuper prend par défaut : SubPelInterp ne compte pas ici.
    let sup = msuper(c, SubPixel::wiener(s.sub_pel as usize), motion.margin, s.chroma_noise);
    let before = (1..=radius).rev().map(|d| motion.compensate(&sup, motion.before(d)));
    let after = (1..=radius).map(|d| motion.compensate(&sup, motion.after(d)));
    before.chain([c.clone()]).chain(after).collect()
}

/// Le bruit que `clean` n'a plus, une image par trame.
fn removed<P: Pixel>(source: &Clip<P>, clean: &Clip<P>, motion: &Motion<P>, s: &Settings) -> Clip<P> {
    let planes = planes_of(&source.fmt, s.chroma_noise);
    let noise = havs::make_diff(source, clean, &planes);
    let noise = if s.input_type > 0 {
        noise
    } else if s.noise_deint == "bob" {
        havs::bob(&noise, 0.5, s.tff)
    } else {
        // Les lignes qui manquent à une trame de bruit viennent de la trame suivante.
        havs::separate_double_weave(&noise, s.tff)
    };
    if !s.stabilize_noise {
        return noise;
    }
    // L'apaiser : de ce bruit et de celui de l'image suivante, remis en place, le plus fort
    // compte pour quatre cinquièmes. 'x zéro - abs y zéro - abs > x y ? 0.6 * x y + 0.2 * +',
    // dont std.Expr fusionne le second produit et la somme en un seul arrondi.
    let next = motion.compensate(&motion.super_clip(&noise, s.chroma_noise), motion.after(1));
    let zero = noise.fmt.depth.neutral() as f32;
    havs::expr2(&noise, &next, &planes, move |x, y| {
        let strongest = if (x - zero).abs() > (y - zero).abs() { x } else { y };
        fma_pixel(x + y, 0.2, strongest * 0.6)
    })
}

/// Rend à l'image une part du bruit retiré : avant la dernière moyenne, le détail que le
/// débruiteur avait pris pour du bruit ; après elle, le grain.
pub fn restore<P: Pixel>(image: &Clip<P>, noise: Option<&Clip<P>>, share: f64, s: &Settings) -> Clip<P> {
    let Some(noise) = noise.filter(|_| share > 0.0) else {
        return image.clone();
    };
    // FFT3DFilter tronque au lieu d'arrondir, et rend les images un demi-niveau trop sombres : QTGMC place
    // le zéro du bruit d'autant plus haut.
    let half = if matches!(s.denoiser.as_str(), "fft3df" | "fft3dfilter") { 0.5 } else { 0.0 };
    let zero = noise.fmt.depth.neutral() as f32 + half;
    let planes = planes_of(&noise.fmt, s.chroma_noise);
    havs::merge_diff(image, &amplify(noise, share, zero, &planes), &planes)
}

/// ShowNoise : le bruit à la place de l'image, amplifié, pour juger de ce qu'on retire.
pub fn show<P: Pixel>(noise: &Clip<P>, s: &Settings) -> Clip<P> {
    let planes = planes_of(&noise.fmt, s.chroma_noise);
    let zero = noise.fmt.depth.neutral();
    // Sans ChromaNoise, la chroma de ce clip est celle de la source : on la rend neutre.
    amplify(noise, s.show_noise, zero as f32, &planes).map(move |f| Frame {
        planes: f
            .planes
            .iter()
            .enumerate()
            .map(|(i, p)| if planes.contains(&i) { p.clone() } else { Plane::filled(p.w, p.h, P::new(zero)) })
            .collect(),
    })
}

/// 'x zero - gain * milieu +', calculé comme le fait std.Expr : le produit d'abord distribué,
/// x·gain - zero·gain, puis fusionné avec la soustraction.
fn amplify<P: Pixel>(noise: &Clip<P>, gain: f64, zero: f32, planes: &[usize]) -> Clip<P> {
    let gain = gain as f32;
    let (offset, middle) = (zero * gain, noise.fmt.depth.neutral() as f32);
    havs::expr1(noise, planes, move |x| fma_pixel(x, gain, -offset) + middle)
}
