//! ShowSettings : les réglages, écrits sur l'image.
//!
//! havsfunc les écrit dans une f-string. Chaque valeur y a la forme que Python lui donne, `1`
//! ou `1.0` selon ce qu'on lui a passé : pour refaire la même image, il faut écrire comme lui.

use std::fmt;

use super::params::Params;
use super::settings::Settings;

/// Le texte de havsfunc r33 (lignes 1558 à 1567), avec les réglages tels qu'ils ont servi.
pub fn settings_text(p: &Params, s: &Settings) -> String {
    use Py::{Bool, Float, Int, Quoted};
    let given = |name: &str, otherwise: Py| given_value(p, name, otherwise);
    let quoted = |v: &str| Quoted(v.to_string());

    // Ce que havsfunc remplace garde le type de ce qui le remplace.
    let sigma = match p.ez_denoise {
        Some(strength) if strength > 0.0 && p.sigma.is_none() => given("ezdenoise", Float(s.sigma)),
        _ => given("sigma", Float(s.sigma)),
    };
    let show_noise = match given("shownoise", Float(0.0)) {
        Bool(_) => Float(p.show_noise),
        v => v,
    };
    let stabilize_noise = match s.restores_noise() {
        true => given("stabilizenoise", Bool(s.stabilize_noise)),
        false => Bool(false),
    };
    let prog_sad_mask = match s.input_type {
        ..=1 => Float(0.0),
        _ => given("progsadmask", Float(s.prog_sad_mask)),
    };
    let (grain_restore, noise_restore) = match s.noise_process {
        ..=0 => (Float(0.0), Float(0.0)),
        _ => (
            given("grainrestore", Float(s.grain_restore)),
            if s.show_noise > 0.0 { Float(1.0) } else { given("noiserestore", Float(s.noise_restore)) },
        ),
    };

    let items = [
        ("TR0", Int(s.tr0)),
        ("TR1", Int(s.tr1)),
        ("TR2", Int(s.tr2)),
        ("Rep0", Int(s.rep0)),
        ("Rep1", Int(s.rep1)),
        ("Rep2", Int(s.rep2)),
        ("RepChroma", given("repchroma", Bool(s.rep_chroma))),
        ("EdiMode", quoted(&s.edi.mode)),
        ("NNSize", Int(s.edi.nn_size)),
        ("NNeurons", Int(s.edi.neurons)),
        ("EdiQual", Int(s.edi.qual)),
        ("EdiMaxD", Int(s.edi.max_d)),
        ("ChromaEdi", quoted(&s.edi.chroma)),
        ("Sharpness", given("sharpness", Float(s.sharpness))),
        ("SMode", Int(s.s_mode)),
        ("SLMode", Int(s.sl_mode)),
        ("SLRad", Int(s.sl_rad)),
        // En niveaux de 8 bits, comme on l'a donné : havsfunc l'écrit en niveaux du clip.
        ("SOvs", Int(s.s_ovs.round() as i64)),
        ("SVThin", given("svthin", Float(s.sv_thin))),
        ("Sbb", Int(s.sbb)),
        ("SrchClipPP", Int(s.srch_clip_pp)),
        ("SubPel", Int(s.sub_pel)),
        ("SubPelInterp", Int(s.sub_pel_interp)),
        ("BlockSize", Int(s.block_size)),
        ("Overlap", Int(s.overlap)),
        ("Search", Int(s.search)),
        ("SearchParam", Int(s.search_param)),
        ("PelSearch", Int(s.pel_search)),
        ("ChromaMotion", given("chromamotion", Bool(s.chroma_motion))),
        ("TrueMotion", given("truemotion", Bool(p.true_motion))),
        ("Lambda", Int(s.lambda)),
        ("LSAD", Int(s.lsad)),
        ("PNew", Int(s.pnew)),
        ("PLevel", Int(s.plevel)),
        ("GlobalMotion", given("globalmotion", Bool(s.global_motion))),
        ("DCT", Int(s.dct)),
        ("ThSAD1", Int(s.th_sad1)),
        ("ThSAD2", Int(s.th_sad2)),
        ("ThSCD1", Int(s.th_scd1)),
        ("ThSCD2", Int(s.th_scd2)),
        ("SourceMatch", Int(s.source_match)),
        ("MatchPreset", quoted(p.match_preset.as_ref().unwrap_or(&s.match_preset))),
        ("MatchEdi", quoted(&s.match_edi.mode)),
        ("MatchPreset2", quoted(p.match_preset2.as_ref().unwrap_or(&s.match_preset2))),
        ("MatchEdi2", quoted(&s.match_edi2.mode)),
        ("MatchTR2", Int(s.match_tr2)),
        ("MatchEnhance", given("matchenhance", Float(s.match_enhance))),
        ("Lossless", Int(s.lossless)),
        ("NoiseProcess", Int(s.noise_process)),
        ("Denoiser", quoted(&s.denoiser)),
        ("FftThreads", Int(p.fft_threads)),
        ("DenoiseMC", given("denoisemc", Bool(s.denoise_mc))),
        ("NoiseTR", Int(s.noise_tr)),
        ("Sigma", sigma),
        ("ChromaNoise", given("chromanoise", Bool(s.chroma_noise))),
        ("ShowNoise", show_noise),
        ("GrainRestore", grain_restore),
        ("NoiseRestore", noise_restore),
        ("NoiseDeint", quoted(&s.noise_deint)),
        ("StabilizeNoise", stabilize_noise),
        ("InputType", Int(s.input_type)),
        ("ProgSADMask", prog_sad_mask),
        ("FPSDivisor", Int(s.fps_divisor)),
        ("ShutterBlur", Int(s.shutter_blur)),
        ("ShutterAngleSrc", given("shutteranglesrc", Int(180))),
        ("ShutterAngleOut", given("shutterangleout", Int(180))),
        ("SBlurLimit", Int(s.sblur_limit)),
        ("Border", given("border", Bool(s.border))),
        ("Precise", given("precise", Bool(s.precise))),
        ("Preset", quoted(&s.preset)),
        ("Tuning", quoted(&p.tuning)),
        ("ForceTR", Int(p.force_tr)),
    ];
    items.map(|(name, value)| format!("{name}={value}")).join(" | ")
}

/// Une valeur, écrite comme Python l'écrit.
enum Py {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    /// Entre les guillemets que havsfunc ajoute.
    Quoted(String),
}

impl fmt::Display for Py {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Py::Int(v) => write!(f, "{v}"),
            Py::Float(v) => f.write_str(&python_float(*v)),
            Py::Bool(v) => f.write_str(if *v { "True" } else { "False" }),
            Py::Str(v) => f.write_str(v),
            Py::Quoted(v) => write!(f, "'{v}'"),
        }
    }
}

/// La valeur telle qu'on l'a donnée, ou `otherwise`. `tools/qtgmc_bench.vpy`, qui sert de
/// modèle, passe à havsfunc un booléen, puis un entier, puis un flottant, s'il peut les lire,
/// et du texte sinon.
fn given_value(p: &Params, name: &str, otherwise: Py) -> Py {
    match p.given.get(name) {
        None => otherwise,
        Some(v) if v == "True" || v == "False" => Py::Bool(v == "True"),
        Some(v) => match (v.parse(), v.parse()) {
            (Ok(int), _) => Py::Int(int),
            (_, Ok(float)) => Py::Float(float),
            _ => Py::Str(v.clone()),
        },
    }
}

/// Un nombre comme Python l'écrit : la plus courte écriture qui le redonne, ce que fait aussi
/// Rust, mais toujours avec un point (`1.0`), et avec un exposant hors de [1e-4, 1e16[, signé,
/// d'au moins deux chiffres (`1e-05`, `1.5e+16`).
fn python_float(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf" } else { "-inf" }.into();
    }
    if x == 0.0 || (1e-4..1e16).contains(&x.abs()) {
        let plain = x.to_string();
        return if plain.contains('.') { plain } else { plain + ".0" };
    }
    let scientific = format!("{x:e}");
    let (digits, exponent) = scientific.split_once('e').expect("Rust écrit toujours l'exposant");
    let exponent: i32 = exponent.parse().expect("et c'est un entier");
    format!("{digits}e{exponent:+03}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qtgmc::resolve;

    /// repr() de Python 3, là où son écriture s'écarte de celle de Rust.
    #[test]
    fn floats_are_written_like_python() {
        let cases = [
            (1.0, "1.0"),
            (0.2, "0.2"),
            (0.1 + 0.2, "0.30000000000000004"),
            (-0.0, "-0.0"),
            (180.0, "180.0"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (1.5e16, "1.5e+16"),
            (123456789012345680.0, "1.2345678901234568e+17"),
            (2.5e-300, "2.5e-300"),
        ];
        for (x, want) in cases {
            assert_eq!(python_float(x), want);
        }
    }

    /// Une valeur donnée garde le type qu'elle a reçu en Python.
    #[test]
    fn given_values_keep_their_python_type() {
        let mut p = Params { tff: Some(true), ..Default::default() };
        p.set("ShowSettings", "True").unwrap();
        for (name, value) in [("Sharpness", "1"), ("SVThin", "0.50"), ("MatchPreset", "Fast"), ("ShowNoise", "False")] {
            p.set(name, value).unwrap();
        }
        let text = resolve(&p).unwrap().settings_text.unwrap();
        let start = "TR0=2 | TR1=2 | TR2=1 | Rep0=4 | Rep1=0 | Rep2=4 | RepChroma=True | EdiMode='nnedi3' | NNSize=1 |";
        assert!(text.starts_with(start), "{text}");
        let given = ["Sharpness=1 |", "SVThin=0.5 |", "MatchPreset='Fast' |", "ShowNoise=0.0 |"];
        let default = ["ShutterAngleSrc=180 |", "Tuning='None' | ForceTR=0"];
        for part in given.iter().chain(&default) {
            assert!(text.contains(part), "{part} absent de {text}");
        }
    }
}
