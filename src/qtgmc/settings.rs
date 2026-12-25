//! Les réglages, une fois tout décidé.
//!
//! On part de ce qui est donné (`Params`). Ce qui manque vient du préréglage, une ligne des
//! tableaux ci-dessous. Puis les réglages agissent les uns sur les autres : plus on lisse,
//! plus il faut réaffûter ; sans réaffûtage, rien à limiter. `resolve` suit havsfunc r33
//! (lignes 885 à 1148), dans le même ordre, pour que l'on puisse comparer.

use super::params::Params;
use super::settings_text::settings_text;
use crate::nnedi3::Graphics;
use crate::zimg::ChromaLoc;

/// Les préréglages, du plus soigné au plus rapide. Leur rang choisit la ligne des tableaux.
const PRESETS: [&str; 11] = [
    "placebo", "very slow", "slower", "slow", "medium", "fast", "faster", "very fast", "super fast", "ultra fast",
    "draft",
];
const ULTRA_FAST: usize = 9;
const DRAFT: usize = 10;

/// Les lissages dans le temps et leurs réparations, puis le réaffûtage et ses limites.
#[rustfmt::skip]
const SMOOTHING: [[i64; 9]; 11] = [
    // TR0 TR1 TR2   Rep0 Rep2   SMode SLMode SLRad Sbb
    [  2,  2,  3,    4,   4,     2,    2,     3,    3], // Placebo
    [  2,  2,  2,    4,   4,     2,    2,     1,    1], // Very Slow
    [  2,  2,  1,    4,   4,     2,    2,     1,    1], // Slower
    [  2,  1,  1,    4,   4,     2,    2,     1,    0], // Slow
    [  2,  1,  1,    3,   4,     2,    2,     1,    0], // Medium
    [  2,  1,  0,    3,   4,     2,    2,     1,    0], // Fast
    [  1,  1,  0,    0,   4,     2,    2,     1,    0], // Faster
    [  1,  1,  0,    0,   4,     2,    2,     1,    0], // Very Fast
    [  1,  1,  0,    0,   3,     2,    0,     1,    0], // Super Fast
    [  1,  1,  0,    0,   3,     2,    0,     1,    0], // Ultra Fast
    [  0,  1,  0,    0,   0,     0,    0,     1,    0], // Draft
];

/// L'interpolation. EdiMode vaut `nnedi3` partout, sauf pour Draft, qui s'en passe.
#[rustfmt::skip]
const INTERPOLATION: [[i64; 3]; 11] = [
    // NNSize NNeurons EdiMaxD
    [  1,     2,       12], // Placebo
    [  1,     2,       10], // Very Slow
    [  1,     1,        8], // Slower
    [  1,     1,        7], // Slow
    [  5,     1,        7], // Medium
    [  5,     0,        6], // Fast
    [  4,     0,        6], // Faster
    [  4,     0,        5], // Very Fast
    [  4,     0,        4], // Super Fast
    [  4,     0,        4], // Ultra Fast
    [  4,     0,        4], // Draft
];

/// La recherche du mouvement. Le recouvrement est une fraction du bloc : 2 pour la moitié,
/// 4 pour le quart.
#[rustfmt::skip]
const SEARCH: [[i64; 7]; 11] = [
    // SrchClipPP SubPel   BlockSize Fraction   Search SearchParam PelSearch
    [  3,         2,       16,       2,         5,     2,          2], // Placebo
    [  3,         2,       16,       2,         4,     2,          2], // Very Slow
    [  3,         2,       16,       2,         4,     2,          2], // Slower
    [  3,         2,       16,       2,         4,     2,          2], // Slow
    [  3,         1,       16,       2,         4,     2,          1], // Medium
    [  2,         1,       16,       2,         4,     2,          1], // Fast
    [  2,         1,       32,       2,         4,     2,          1], // Faster
    [  2,         1,       32,       4,         4,     1,          1], // Very Fast
    [  1,         1,       32,       4,         0,     1,          1], // Super Fast
    [  1,         1,       32,       4,         0,     1,          1], // Ultra Fast
    [  0,         1,       32,       4,         0,     1,          1], // Draft
];

/// Les options qu'un préréglage soigné ajoute.
#[rustfmt::skip]
const EXTRAS: [(bool, bool, i64, f64); 11] = [
    // ChromaMotion Precise NoiseProcess ProgSADMask
    (  true,        true,   2,           10.0), // Placebo
    (  true,        true,   2,           10.0), // Very Slow
    (  true,        false,  0,           10.0), // Slower
    (  false,       false,  0,           10.0), // Slow
    (  false,       false,  0,           10.0), // Medium
    (  false,       false,  0,            0.0), // Fast
    (  false,       false,  0,            0.0), // Faster
    (  false,       false,  0,            0.0), // Very Fast
    (  false,       false,  0,            0.0), // Super Fast
    (  false,       false,  0,            0.0), // Ultra Fast
    (  false,       false,  0,            0.0), // Draft
];

/// Le débruitage a ses cinq préréglages, qui portent les noms de ceux du milieu.
const NOISE_PRESETS: [&str; 5] = ["slower", "slow", "medium", "fast", "faster"];

#[rustfmt::skip]
const NOISE: [(&str, bool, i64, &str, bool); 5] = [
    // Denoiser   DenoiseMC NoiseTR NoiseDeint  StabilizeNoise
    (  "dfttest", true,     2,      "generate", true),  // Slower
    (  "dfttest", true,     1,      "bob",      true),  // Slow
    (  "dfttest", false,    1,      "",         true),  // Medium
    (  "fft3df",  false,    1,      "",         false), // Fast
    (  "fft3df",  false,    0,      "",         false), // Faster
];

/// Une interpolation (QTGMC_Interpolate).
#[derive(Clone, Debug, Default)]
pub struct EdiSettings {
    pub mode: String,
    pub nn_size: i64,
    pub neurons: i64,
    pub qual: i64,
    pub max_d: i64,
    /// La méthode de la chroma, si elle a la sienne.
    pub chroma: String,
}

/// Les réglages de QTGMC. `Params` explique chacun ; ne le sont ici que ceux qui en découlent.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub preset: String,

    pub tr0: i64,
    pub tr1: i64,
    pub tr2: i64,
    pub rep0: i64,
    pub rep1: i64,
    pub rep2: i64,
    pub rep_chroma: bool,

    pub edi: EdiSettings,

    pub sharpness: f64,
    /// La force du réaffûtage, `sharpness` compensée de ce que les lissages pâlissent.
    pub sharp_adj: f64,
    pub s_mode: i64,
    pub sl_mode: i64,
    pub sl_rad: i64,
    pub s_ovs: f64,
    pub sv_thin: f64,
    pub sbb: i64,
    pub precise: bool,

    pub srch_clip_pp: i64,
    pub sub_pel: i64,
    pub sub_pel_interp: i64,
    pub block_size: i64,
    pub overlap: i64,
    pub search: i64,
    pub search_param: i64,
    pub pel_search: i64,
    pub chroma_motion: bool,
    pub lambda: i64,
    pub lsad: i64,
    pub pnew: i64,
    pub plevel: i64,
    pub global_motion: bool,
    pub dct: i64,
    pub th_sad1: i64,
    pub th_sad2: i64,
    pub th_scd1: i64,
    pub th_scd2: i64,
    /// La plus grande distance, en images, à laquelle quelque chose se sert du mouvement.
    pub max_tr: i64,

    pub source_match: i64,
    pub match_preset: String,
    pub match_preset2: String,
    pub match_edi: EdiSettings,
    pub match_edi2: EdiSettings,
    pub match_tr2: i64,
    pub match_enhance: f64,
    pub lossless: i64,

    pub noise_process: i64,
    pub denoiser: String,
    pub denoise_mc: bool,
    pub noise_tr: i64,
    pub noise_deint: String,
    pub stabilize_noise: bool,
    pub sigma: f64,
    pub chroma_noise: bool,
    pub show_noise: f64,
    pub grain_restore: f64,
    pub noise_restore: f64,

    pub tff: bool,
    pub input_type: i64,
    pub prog_sad_mask: f64,
    pub fps_divisor: i64,
    pub shutter_blur: i64,
    pub shutter_angle_src: f64,
    pub shutter_angle_out: f64,
    pub sblur_limit: i64,
    pub border: bool,
    /// `border` ajoute ses lignes trame par trame : l'entrée est marquée entrelacée.
    pub border_by_field: bool,
    pub chroma_loc: ChromaLoc,

    pub pscrn: Option<i64>,
    pub alpha: Option<f64>,
    pub beta: Option<f64>,
    pub gamma: Option<f64>,
    pub nrad: Option<i64>,
    pub vcheck: Option<i64>,
    pub gpu: Graphics,

    pub scene_cuts: bool,

    /// Ce que ShowSettings écrit sur l'image, s'il est demandé.
    pub settings_text: Option<String>,
}

impl Settings {
    /// Le réaffûtage est retenu par le voisinage dans l'image.
    pub fn spatial_limit(&self) -> bool {
        self.sl_mode == 1 || self.sl_mode == 3
    }

    /// Il l'est par les images voisines.
    pub fn temporal_limit(&self) -> bool {
        self.sl_mode == 2 || self.sl_mode == 4
    }

    /// On rendra une part du bruit retiré.
    pub fn restores_noise(&self) -> bool {
        self.grain_restore + self.noise_restore > 0.0
    }
}

/// Décide de tous les réglages.
pub fn resolve(p: &Params) -> Result<Settings, String> {
    let preset = rank(&PRESETS, &p.preset).ok_or("QTGMC: 'Preset' choice is invalid")?;
    // Les interpolations de SourceMatch ont leurs préréglages : trois crans plus rapides que
    // le premier, puis encore deux, sans aller jusqu'à Draft.
    let match1 = match &p.match_preset {
        None => (preset + 3).min(ULTRA_FAST),
        Some(name) => {
            rank(&PRESETS[..DRAFT], name).ok_or("QTGMC: 'MatchPreset' choice is invalid/unsupported")?
        }
    };
    let match2 = match &p.match_preset2 {
        None => (match1 + 2).min(ULTRA_FAST),
        Some(name) => {
            rank(&PRESETS[..DRAFT], name).ok_or("QTGMC: 'MatchPreset2' choice is invalid/unsupported")?
        }
    };
    let noise_preset = rank(&NOISE_PRESETS, &p.noise_preset).ok_or("QTGMC: 'NoisePreset' choice is invalid")?;
    let large_blocks = match p.tuning.to_lowercase().as_str() {
        "none" | "dv-sd" => false,
        "dv-hd" => true,
        _ => return Err("QTGMC: 'Tuning' choice is invalid".into()),
    };

    let mut s = as_given(p);
    s.preset = PRESETS[preset].into();
    s.match_preset = PRESETS[match1].into();
    s.match_preset2 = PRESETS[match2].into();
    smoothing(&mut s, p, preset);
    search(&mut s, p, preset, large_blocks);
    interpolation(&mut s, p, [preset, match1, match2])?;
    if p.input_type != 1 && p.tff.is_none() {
        return Err("QTGMC: 'TFF' must be set when InputType!=1. Setting TFF to true means top field first \
                    and false means bottom field first. Here the input does not say which: try one, and \
                    if whatever moves jitters back and forth, it is the other"
            .into());
    }
    sharpening(&mut s, p, preset)?;
    noise(&mut s, p, preset, noise_preset)?;

    // Rien à flouter si l'obturateur imité est celui de la caméra.
    if s.shutter_angle_out * s.fps_divisor as f64 == s.shutter_angle_src {
        s.shutter_blur = 0;
    }
    let (.., prog_sad_mask) = EXTRAS[preset];
    s.prog_sad_mask = if s.input_type < 2 { 0.0 } else { p.prog_sad_mask.unwrap_or(prog_sad_mask) };
    s.max_tr = longest_radius(&s, p);
    if p.show_settings {
        s.settings_text = Some(settings_text(p, &s));
    }
    Ok(s)
}

/// La place d'un nom dans une liste, majuscules ou non.
fn rank(names: &[&str], name: &str) -> Option<usize> {
    names.iter().position(|&n| n == name.to_lowercase())
}

/// Ce que les préréglages ne touchent pas.
fn as_given(p: &Params) -> Settings {
    Settings {
        rep1: p.rep1,
        rep_chroma: p.rep_chroma,

        // scale() de havsfunc, qui rend un entier.
        s_ovs: p.s_ovs.round(),
        sv_thin: p.sv_thin,

        sub_pel_interp: p.sub_pel_interp,
        global_motion: p.global_motion,
        dct: p.dct,
        th_sad1: p.th_sad1,
        th_sad2: p.th_sad2,
        th_scd1: p.th_scd1,
        th_scd2: p.th_scd2,

        source_match: p.source_match,
        match_tr2: p.match_tr2,
        match_enhance: p.match_enhance,
        lossless: p.lossless,

        chroma_noise: p.chroma_noise,
        show_noise: p.show_noise,

        // InputType=3 est InputType=2 avec l'autre trame.
        tff: p.tff.unwrap_or(true) != (p.input_type >= 3),
        input_type: p.input_type,
        fps_divisor: p.fps_divisor,
        shutter_blur: p.shutter_blur,
        shutter_angle_src: p.shutter_angle_src,
        shutter_angle_out: p.shutter_angle_out,
        sblur_limit: p.sblur_limit,
        border: p.border,
        border_by_field: p.interlaced && p.input_type <= 0,
        chroma_loc: p.chroma_loc.unwrap_or_default(),

        pscrn: p.pscrn,
        alpha: p.alpha,
        beta: p.beta,
        gamma: p.gamma,
        nrad: p.nrad,
        vcheck: p.vcheck,
        gpu: Graphics::default(),

        scene_cuts: p.scene_cuts,
        ..Settings::default()
    }
}

/// Les trois lissages, et leurs réparations.
fn smoothing(s: &mut Settings, p: &Params, preset: usize) {
    let [tr0, tr1, tr2, rep0, rep2, ..] = SMOOTHING[preset];
    // SourceMatch s'appuie sur la dernière moyenne : le préréglage ne peut alors l'ôter.
    let tr2 = if p.source_match > 0 { tr2.max(1) } else { tr2 };
    s.tr0 = p.tr0.unwrap_or(tr0);
    s.tr1 = p.tr1.unwrap_or(tr1);
    s.tr2 = p.tr2.unwrap_or(tr2);
    s.rep0 = p.rep0.unwrap_or(rep0);
    s.rep2 = p.rep2.unwrap_or(rep2);
}

/// La recherche du mouvement. `large_blocks` : des blocs de 32, quel que soit le préréglage.
fn search(s: &mut Settings, p: &Params, preset: usize, large_blocks: bool) {
    let [srch_clip_pp, sub_pel, block_size, fraction, search, search_param, pel_search] = SEARCH[preset];
    s.srch_clip_pp = p.srch_clip_pp.unwrap_or(srch_clip_pp);
    s.sub_pel = p.sub_pel.unwrap_or(sub_pel);
    s.block_size = p.block_size.unwrap_or(if large_blocks { 32 } else { block_size });
    s.overlap = p.overlap.unwrap_or(s.block_size / fraction);
    s.search = p.search.unwrap_or(search);
    s.search_param = p.search_param.unwrap_or(search_param);
    s.pel_search = p.pel_search.unwrap_or(pel_search);
    let (chroma_motion, ..) = EXTRAS[preset];
    s.chroma_motion = p.chroma_motion.unwrap_or(chroma_motion);

    // Lambda suit l'aire du bloc, comme la SAD.
    let (lambda, lsad, pnew, plevel) = if p.true_motion { (1000, 1200, 50, 1) } else { (100, 400, 25, 0) };
    s.lambda = p.lambda.unwrap_or(lambda * s.block_size * s.block_size / 64);
    s.lsad = p.lsad.unwrap_or(lsad);
    s.pnew = p.pnew.unwrap_or(pnew);
    s.plevel = p.plevel.unwrap_or(plevel);
}

/// L'interpolation, et les deux de SourceMatch.
fn interpolation(s: &mut Settings, p: &Params, [preset, match1, match2]: [usize; 3]) -> Result<(), String> {
    let of_preset = |preset: usize, mode: String| {
        let [nn_size, neurons, max_d] = INTERPOLATION[preset];
        EdiSettings { mode, nn_size, neurons, qual: 1, max_d, chroma: String::new() }
    };
    let mode = p.edi_mode.as_deref().unwrap_or(if preset == DRAFT { "bob" } else { "nnedi3" }).to_lowercase();
    let mut edi = of_preset(preset, mode);
    edi.nn_size = p.nn_size.unwrap_or(edi.nn_size);
    edi.neurons = p.neurons.unwrap_or(edi.neurons);
    edi.qual = p.edi_qual;
    edi.max_d = p.edi_max_d.unwrap_or(edi.max_d);
    // Comme dans havsfunc, `device` ne compte qu'avec `opencl`.
    if p.opencl {
        let rank = p.device.map(|n| usize::try_from(n).map_err(|_| format!("QTGMC: device={n} must be 0 or more")));
        s.gpu = Graphics::Device(rank.transpose()?);
    }

    // Avec SourceMatch, la première interpolation n'est qu'une ébauche, plus rapide ; c'est
    // en la corrigeant qu'on emploie les réglages demandés.
    s.match_edi = edi.clone();
    if p.source_match > 0 {
        if match1 < preset {
            return Err("QTGMC: 'MatchPreset' cannot use a slower setting than 'Preset'".into());
        }
        edi = of_preset(match1, p.match_edi.as_ref().map_or(edi.mode, |mode| mode.to_lowercase()));
    }
    edi.chroma = p.chroma_edi.to_lowercase();
    s.edi = edi;
    let mode2 = p.match_edi2.as_deref().unwrap_or(if match2 == ULTRA_FAST { "" } else { "nnedi3" });
    s.match_edi2 = of_preset(match2, mode2.to_lowercase());
    Ok(())
}

/// Le réaffûtage, et ce qui le retient. Il compense les lissages : sa force croît avec leurs
/// rayons, et avec la sévérité de la limite, qui en retirera une part.
fn sharpening(s: &mut Settings, p: &Params, preset: usize) -> Result<(), String> {
    let [.., s_mode, sl_mode, sl_rad, sbb] = SMOOTHING[preset];
    let (_, precise, ..) = EXTRAS[preset];
    s.precise = p.precise.unwrap_or(precise);
    s.s_mode = if p.sharpness.is_some_and(|v| v <= 0.0) { 0 } else { p.s_mode.unwrap_or(s_mode) };
    s.sharpness = p.sharpness.unwrap_or(if s.s_mode <= 0 {
        0.0
    } else if p.source_match > 0 {
        0.2
    } else {
        1.0
    });
    s.sbb = if s.s_mode <= 0 { 0 } else { p.sbb.unwrap_or(sbb) };

    s.sl_rad = p.sl_rad.unwrap_or(sl_rad);
    s.sl_mode = p.sl_mode.unwrap_or(if p.source_match > 0 { 0 } else { sl_mode });
    if s.sl_rad <= 0 {
        s.sl_mode = 0;
    }
    if s.sl_mode > 4 {
        // havsfunc s'arrête alors sur une variable qu'il n'a pas définie.
        return Err(format!("QTGMC: SLMode={} does not exist (0 to 4)", s.sl_mode));
    }

    let limit = if s.temporal_limit() {
        2.0
    } else if s.spatial_limit() {
        1.5
    } else {
        1.0
    };
    let blur = 0.2 + s.tr1 as f64 * 0.15 + s.tr2 as f64 * 0.25;
    s.sharp_adj = s.sharpness * (limit * blur + if s.s_mode == 1 { 0.1 } else { 0.0 });
    Ok(())
}

/// Le bruit : le retirer ou le mesurer, et la part qu'on en rend.
fn noise(s: &mut Settings, p: &Params, preset: usize, noise_preset: usize) -> Result<(), String> {
    let (denoiser, denoise_mc, noise_tr, noise_deint, stabilize) = NOISE[noise_preset];
    s.denoiser = p.denoiser.as_deref().unwrap_or(denoiser).to_lowercase();
    s.denoise_mc = p.denoise_mc.unwrap_or(denoise_mc);
    s.noise_tr = p.noise_tr.unwrap_or(noise_tr);
    s.noise_deint = p.noise_deint.as_deref().unwrap_or(noise_deint).to_lowercase();
    s.stabilize_noise = p.stabilize_noise.unwrap_or(stabilize);

    // EZDenoise et EZKeepGrain décident à eux seuls du mode, de ce qu'on rend et de Sigma.
    let ez_denoise = p.ez_denoise.filter(|&v| v > 0.0);
    let ez_keep_grain = p.ez_keep_grain.filter(|&v| v > 0.0);
    if ez_denoise.is_some() && ez_keep_grain.is_some() {
        return Err("QTGMC: EZDenoise and EZKeepGrain cannot be used together".into());
    }
    let (_, _, noise_process, _) = EXTRAS[preset];
    let noise_process = match (ez_denoise, ez_keep_grain) {
        (Some(_), _) => 1,
        (_, Some(_)) => 2,
        _ => noise_process,
    };
    s.noise_process = p.noise_process.unwrap_or(noise_process);
    let (grain, noise, sigma) = match (ez_denoise, ez_keep_grain) {
        (Some(strength), _) => (0.0, 0.0, strength),
        (_, Some(keep)) => (0.3 * keep.sqrt(), 0.1 * keep.sqrt(), 4.0 * keep),
        _ if s.noise_process <= 0 => (0.0, 0.0, 2.0),
        _ if s.noise_process == 1 => (0.7, 0.3, 2.0),
        _ => (0.3, 0.1, 2.0),
    };
    s.grain_restore = p.grain_restore.unwrap_or(grain);
    s.noise_restore = p.noise_restore.unwrap_or(noise);
    s.sigma = p.sigma.unwrap_or(sigma);

    if s.show_noise > 0.0 {
        s.noise_process = 2;
        s.noise_restore = 1.0;
    }
    if s.noise_process <= 0 {
        s.noise_tr = 0;
        s.grain_restore = 0.0;
        s.noise_restore = 0.0;
    }
    if !s.restores_noise() {
        s.stabilize_noise = false;
    }
    if !(0..=2).contains(&s.noise_tr) {
        // havsfunc s'arrête alors sur la liste des durées qu'il donne au débruiteur.
        return Err(format!("QTGMC: NoiseTR={} does not exist (0 to 2)", s.noise_tr));
    }
    Ok(())
}

/// Jusqu'à combien d'images de distance il faudra connaître le mouvement.
fn longest_radius(s: &Settings, p: &Params) -> i64 {
    let limit = if s.temporal_limit() { s.sl_rad } else { 0 };
    let others = i64::from(s.prog_sad_mask > 0.0 || s.stabilize_noise || s.shutter_blur > 0);
    [limit, s.match_tr2, s.tr1, s.tr2, s.noise_tr, others, p.force_tr].into_iter().max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(change: impl FnOnce(&mut Params)) -> Settings {
        let mut p = Params { tff: Some(true), ..Default::default() };
        change(&mut p);
        resolve(&p).unwrap()
    }

    fn preset(name: &str) -> Settings {
        with(|p| p.preset = name.into())
    }

    #[test]
    fn slower_preset_matches_havsfunc() {
        let s = preset("Slower");
        assert_eq!((s.tr0, s.tr1, s.tr2, s.rep0, s.rep1, s.rep2), (2, 2, 1, 4, 0, 4));
        assert_eq!((s.edi.nn_size, s.edi.neurons, s.edi.qual, s.edi.max_d), (1, 1, 1, 8));
        assert_eq!((s.s_mode, s.sl_mode, s.sl_rad, s.sbb, s.srch_clip_pp), (2, 2, 1, 1, 3));
        assert_eq!((s.sub_pel, s.block_size, s.overlap, s.search, s.search_param, s.pel_search), (2, 16, 8, 4, 2, 2));
        assert_eq!((s.lambda, s.lsad, s.pnew, s.plevel), (400, 400, 25, 0));
        assert!(s.chroma_motion && !s.precise);
        assert!((s.sharp_adj - 1.5).abs() < 1e-12);
        assert_eq!((s.noise_process, s.max_tr), (0, 2));
    }

    #[test]
    fn presets_follow_the_tables() {
        let d = preset("Draft");
        assert_eq!((d.tr0, d.tr2, d.rep2, d.s_mode, d.srch_clip_pp, d.search), (0, 0, 0, 0, 0, 0));
        assert_eq!((d.block_size, d.overlap), (32, 8));
        assert_eq!(d.edi.mode, "bob");
        let pl = preset("Placebo");
        assert_eq!((pl.tr2, pl.sl_rad, pl.sbb, pl.search, pl.noise_process, pl.max_tr), (3, 3, 3, 5, 2, 3));
        assert_eq!(pl.denoiser, "fft3df");
        assert!(pl.precise);
        let f = preset("Faster");
        assert_eq!((f.tr0, f.rep0, f.block_size, f.overlap, f.sub_pel), (1, 0, 32, 16, 1));
    }

    #[test]
    fn tff_is_required() {
        assert!(resolve(&Params::default()).is_err());
    }
}
