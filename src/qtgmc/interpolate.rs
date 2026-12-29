//! Deviner les lignes que la trame n'a pas.
//!
//! On le fait deux fois. Vite d'abord (`rough`), pour une image où l'on ne cherchera que le
//! mouvement ; avec soin ensuite (`interpolate`), pour celle qu'on montrera. NNEDI3, le
//! réseau de neurones des préréglages, regarde alors autour du pixel, et non seulement
//! au-dessus et au-dessous.

use super::Stages;
use super::motion::Motion;
use super::settings::{EdiSettings, Settings};
use crate::clip::{Clip, planes_of};
use crate::mvtools::MaskKind;
use crate::pixel::Pixel;
use crate::plane::Frame;
use crate::{eedi3, havs, nnedi3};

/// Doubler les lignes, vite. Une vidéo progressive n'en manque pas ; on l'adoucit seulement
/// un peu de haut en bas si elle a été mal désentrelacée (InputType 2 et 3).
pub fn rough<P: Pixel>(source: &Clip<P>, s: &Settings) -> Clip<P> {
    match s.input_type {
        ..=0 => bob(source, s),
        1 => source.clone(),
        _ => havs::conv121_v(source, &planes_of(&source.fmt, true)),
    }
}

/// Une image par trame, d'après les quatre lignes voisines (Bob, une bicubique).
fn bob<P: Pixel>(fields: &Clip<P>, s: &Settings) -> Clip<P> {
    havs::bob(fields, 0.5, s.tff)
}

/// Ce qu'on interpole : un clip dont chaque image tient deux trames.
pub struct Fields<P = u8> {
    pub clip: Clip<P>,
    /// Une bizarrerie des clips impairs : voir `Fields::of`.
    swap_end: bool,
}

impl<P: Pixel> Fields<P> {
    /// Une vidéo entrelacée est déjà faite ainsi. D'une vidéo mal désentrelacée, on retient
    /// une trame sur deux, et on les tisse à demi-cadence.
    pub fn of(source: &Clip<P>, s: &Settings) -> Self {
        if s.input_type < 2 {
            return Fields { clip: source.clone(), swap_end: false };
        }
        // Si elle a un nombre impair d'images, la dernière trame reste seule : elle est tissée
        // avec elle-même, et VapourSynth marque alors l'image TFF quel que soit l'ordre du
        // clip. L'interpolation la prend donc à l'envers quand il est BFF. Comme ses deux
        // trames sont pareilles, cela revient à échanger les deux dernières images rendues.
        let swap_end = !s.tff && source.len() % 2 == 1;
        Fields { clip: havs::reweave_progressive(source, s.tff), swap_end }
    }

    /// Un autre clip, fait des mêmes trames.
    pub fn with(&self, clip: Clip<P>) -> Self {
        Fields { clip, swap_end: self.swap_end }
    }

    /// Les images interpolées, dans l'ordre où VapourSynth les rend.
    fn in_order(&self, doubled: Clip<P>) -> Clip<P> {
        if !self.swap_end {
            return doubled;
        }
        let last = doubled.len() - 1;
        Clip::new(doubled.fmt, doubled.fps, doubled.len(), move |n| {
            let n = if n + 1 >= last { 2 * last - 1 - n } else { n };
            (*doubled.get(n)).clone()
        })
    }
}

/// Refaire l'image avec soin, une par trame (QTGMC_Interpolate).
///
/// Si `edi` ne nomme aucune méthode connue, un simple doublement suffit : `rough`, quand il est
/// déjà fait.
pub fn interpolate<P: Pixel>(
    fields: &Fields<P>,
    edi: &EdiSettings,
    rough: Option<&Clip<P>>,
    s: &Settings,
) -> Result<Clip<P>, String> {
    let clip = &fields.clip;
    if s.input_type == 1 {
        return Ok(clip.clone());
    }
    let chroma = if clip.fmt.is_gray() { "" } else { edi.chroma.as_str() };
    let planes = planes_of(&clip.fmt, chroma.is_empty());
    let nnedi3 = || nnedi3::bob(clip, s.tff, &planes, &nnedi3_params(edi, s), s.gpu);
    let eedi3 = |guide: Option<&Clip<P>>| eedi3::bob(clip, s.tff, &planes, &eedi3_params(edi, s), guide);
    let image = match edi.mode.as_str() {
        "nnedi3" => fields.in_order(nnedi3()?),
        "eedi3" => fields.in_order(eedi3(None)?),
        // EEDI3 compare alors ses contours à l'image de NNEDI3, et non à une cubique.
        "eedi3+nnedi3" => fields.in_order(eedi3(Some(&nnedi3()?))?),
        _ => match rough {
            Some(rough) => rough.clone(),
            None => fields.in_order(bob(clip, s)),
        },
    };

    let uv = match chroma {
        "" => return Ok(image),
        "bob" => bob(clip, s),
        "nnedi3" => {
            let small = nnedi3::Params { nsize: 4, nns: 0, qual: 1, ..nnedi3_params(edi, s) };
            nnedi3::bob(clip, s.tff, &[1, 2], &small, s.gpu)?
        }
        // havsfunc continue, avec une chroma que znedi3 n'a jamais écrite.
        _ => return Err(format!("QTGMC: ChromaEdi='{chroma}' does not exist ('nnedi3', 'bob' or nothing)")),
    };
    Ok(luma_and_chroma(&image, &fields.in_order(uv)))
}

/// D'une vidéo progressive mal désentrelacée, on ne refait que la luma ; et même, avec
/// ProgSADMask, là seulement où l'image s'accorde mal avec la suivante.
pub fn keep_progressive<P: Pixel>(
    edi: Clip<P>,
    source: &Clip<P>,
    motion: &Motion<P>,
    s: &Settings,
    stages: &mut Stages<P>,
) -> Result<Clip<P>, String> {
    if s.input_type < 2 {
        return Ok(edi);
    }
    if s.prog_sad_mask <= 0.0 {
        return Ok(luma_and_chroma(&edi, source));
    }
    let mismatch = motion.mask(MaskKind::Sad, s.prog_sad_mask)?;
    stages.keep("inputTypeBlend", &mismatch);
    Ok(havs::masked_merge(source, &edi, &mismatch, &[0]))
}

/// EdiExt : une interpolation faite ailleurs, de `len` images. Avec Border, on lui ajoute les
/// mêmes lignes qu'à la source.
pub fn external<P: Pixel>(edi: &Clip<P>, input: &Clip<P>, len: usize, border: bool) -> Result<Clip<P>, String> {
    if edi.fmt != input.fmt {
        return Err("QTGMC: 'EdiExt' must be the same format as input (same size, same chroma, same bit depth)".into());
    }
    if edi.len() < len {
        return Err(format!("QTGMC: EdiExt has only {} frames, {len} are needed", edi.len()));
    }
    let edi = if edi.len() > len { edi.first(len) } else { edi.clone() };
    Ok(if border { havs::pad_border(&edi, false) } else { edi })
}

/// La luma de l'un, la chroma de l'autre (ShufflePlanes), sur la longueur du premier.
fn luma_and_chroma<P: Pixel>(luma: &Clip<P>, chroma: &Clip<P>) -> Clip<P> {
    luma.zip(chroma, |y, uv| Frame { planes: y.planes[..1].iter().chain(&uv.planes[1..]).cloned().collect() })
}

/// Ce que havsfunc transmet à znedi3, qui accepte `int16_prescreener`, `int16_predictor` et
/// `exp`, mais n'en fait rien.
fn nnedi3_params(edi: &EdiSettings, s: &Settings) -> nnedi3::Params {
    let default = nnedi3::Params::default();
    let given = |v: i64, default: usize| usize::try_from(v).unwrap_or(default);
    nnedi3::Params {
        nsize: given(edi.nn_size, default.nsize),
        nns: given(edi.neurons, default.nns),
        qual: given(edi.qual, default.qual),
        pscrn: given(s.pscrn.unwrap_or(-1), default.pscrn),
    }
}

/// Ce qu'il transmet à EEDI3 : EdiMaxD, et ceux des autres réglages qu'on a donnés.
fn eedi3_params(edi: &EdiSettings, s: &Settings) -> eedi3::Params {
    let default = eedi3::Params::default();
    eedi3::Params {
        mdis: edi.max_d,
        alpha: s.alpha.map_or(default.alpha, |v| v as f32),
        beta: s.beta.map_or(default.beta, |v| v as f32),
        gamma: s.gamma.map_or(default.gamma, |v| v as f32),
        nrad: s.nrad.unwrap_or(default.nrad),
        vcheck: s.vcheck.unwrap_or(default.vcheck),
    }
}
