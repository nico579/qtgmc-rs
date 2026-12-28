//! Les arguments de QTGMC, tels qu'on les donne, sous les noms de havsfunc.
//!
//! Beaucoup n'ont pas de valeur ici (`None`) : c'est le préréglage qui la choisira, dans
//! `settings`. Les autres portent celle de havsfunc r33. Un « rayon » se compte en images :
//! une moyenne de rayon 2 prend deux images avant, deux après, et l'image elle-même.

use std::collections::BTreeMap;

use crate::zimg::ChromaLoc;

#[derive(Clone, Debug)]
pub struct Params {
    /// De « Placebo », le plus soigné, à « Draft », le plus rapide : le préréglage choisit
    /// tout ce qu'on ne donne pas.
    pub preset: String,

    // ---- Les lissages dans le temps, et leurs réparations.
    /// Rayon de la moyenne qui prépare la recherche du mouvement (0 à 2).
    pub tr0: Option<i64>,
    /// Rayon de la moyenne qui éteint le clignotement (0 à 2).
    pub tr1: Option<i64>,
    /// Rayon de la dernière moyenne, qui apaise l'image et la débruite (0 à 3).
    pub tr2: Option<i64>,
    /// Répare, après chacun des trois lissages, ce que la moyenne a étalé (0 : non).
    pub rep0: Option<i64>,
    pub rep1: i64,
    pub rep2: Option<i64>,
    /// La réparation touche aussi la chroma.
    pub rep_chroma: bool,

    // ---- L'interpolation : deviner les lignes que la trame n'a pas.
    /// `nnedi3`, `eedi3`, `eedi3+nnedi3`, ou tout autre mot pour un simple doublement.
    pub edi_mode: Option<String>,
    /// NNEDI3 : le voisinage que regarde le réseau (numéro de sa taille, de 0 à 6).
    pub nn_size: Option<i64>,
    /// NNEDI3 : le nombre de neurones (de 0 pour 16 à 4 pour 256).
    pub neurons: Option<i64>,
    /// NNEDI3 : 2 fait la moyenne de deux réseaux.
    pub edi_qual: i64,
    /// EEDI3 : jusqu'où chercher un contour oblique, en pixels.
    pub edi_max_d: Option<i64>,
    /// La chroma par une autre méthode : `nnedi3`, `bob`, ou rien pour la même.
    pub chroma_edi: String,
    /// Un clip interpolé ailleurs, qui remplace celui-ci.
    pub edi_ext: Option<String>,

    // ---- Le réaffûtage, et ce qui le retient.
    /// Sa force ; 1 rend à peu près ce que les lissages ont pâli.
    pub sharpness: Option<f64>,
    /// 0 : aucun ; 1 : contre un flou 3x3 ; 2 : en tenant compte aussi des lignes voisines.
    pub s_mode: Option<i64>,
    /// Ne pas dépasser le voisinage dans l'image (1, 3) ou dans le temps (2, 4) ; avant la
    /// dernière moyenne (1, 2) ou après elle (3, 4).
    pub sl_mode: Option<i64>,
    /// Le rayon de ce voisinage.
    pub sl_rad: Option<i64>,
    /// De combien de niveaux on peut dépasser tout de même.
    pub s_ovs: f64,
    /// Amincit les traits d'une ligne que l'interpolation a élargis.
    pub sv_thin: f64,
    /// Retire la part floue de ce qu'on a ajouté : avant la limite (1), après (2), les deux (3).
    pub sbb: Option<i64>,

    // ---- La recherche du mouvement (MVTools).
    /// Ce qu'on fait à l'image avant d'y chercher : rien (0), un flou léger (1), gaussien (2),
    /// gaussien et borné (3).
    pub srch_clip_pp: Option<i64>,
    /// Précision des vecteurs : le pixel (1), le demi-pixel (2), le quart (4).
    pub sub_pel: Option<i64>,
    /// Filtre qui calcule entre les pixels : bilinéaire (0), bicubique (1), de Wiener (2).
    pub sub_pel_interp: i64,
    /// Côté des blocs, en pixels, et de combien ils se recouvrent.
    pub block_size: Option<i64>,
    pub overlap: Option<i64>,
    /// La méthode de recherche (0 à 7), sa portée, et sa portée au demi-pixel.
    pub search: Option<i64>,
    pub search_param: Option<i64>,
    pub pel_search: Option<i64>,
    /// Compare aussi les couleurs, et non la seule clarté.
    pub chroma_motion: Option<bool>,
    /// Les défauts de MVTools pour un « vrai » mouvement : des vecteurs plus réguliers.
    pub true_motion: bool,
    /// Ce que coûte un vecteur différent de ses voisins.
    pub lambda: Option<i64>,
    /// Au-delà de cette SAD, le voisin est mauvais, et ce coût s'efface.
    pub lsad: Option<i64>,
    /// Ce que coûte tout vecteur nouveau, en 256es de sa SAD.
    pub pnew: Option<i64>,
    /// Comment ce coût varie d'un niveau de la pyramide à l'autre (0 à 2).
    pub plevel: Option<i64>,
    /// Essaie aussi, pour chaque bloc, le mouvement d'ensemble de l'image.
    pub global_motion: bool,
    /// Mesure la ressemblance autrement que par la SAD (0 à 10).
    pub dct: i64,
    /// Au-delà de cette SAD, un bloc ne compte plus dans la moyenne : dans celle de `tr1`,
    /// puis dans celle de `tr2`.
    pub th_sad1: i64,
    pub th_sad2: i64,
    /// Un bloc a changé si sa SAD passe `th_scd1` ; la scène aussi, si `th_scd2` blocs sur 256
    /// ont changé.
    pub th_scd1: i64,
    pub th_scd2: i64,
    /// Calcule les vecteurs jusqu'à ce rayon, même sans emploi.
    pub force_tr: i64,

    // ---- Se rapprocher des lignes d'origine.
    /// Corrige le résultat d'après son écart à la source : une fois (1), deux (2), trois (3).
    pub source_match: i64,
    /// Le préréglage et la méthode des interpolations que cela demande.
    pub match_preset: Option<String>,
    pub match_edi: Option<String>,
    pub match_preset2: Option<String>,
    pub match_edi2: Option<String>,
    /// Rayon du lissage des corrections 2 et 3.
    pub match_tr2: i64,
    /// Accentue un peu le résultat de la première.
    pub match_enhance: f64,
    /// Remet les lignes d'origine : tout à la fin (1), ou avant le réaffûtage (2).
    pub lossless: i64,

    // ---- Le bruit.
    /// 0 : rien ; 1 : débruite la source ; 2 : mesure le bruit seulement, pour en rendre.
    pub noise_process: Option<i64>,
    /// Règlent tout le reste d'un nombre : enlever le bruit, ou garder le grain.
    pub ez_denoise: Option<f64>,
    pub ez_keep_grain: Option<f64>,
    /// Le préréglage du débruitage, de « Slower » à « Faster ».
    pub noise_preset: String,
    /// `dfttest`, `knlmeanscl` ; tout autre mot désigne FFT3DFilter.
    pub denoiser: Option<String>,
    /// Sans effet ici : le port calcule comme FFT3DFilter avec un seul fil.
    pub fft_threads: i64,
    /// Montre au débruiteur les images voisines, remises en place.
    pub denoise_mc: Option<bool>,
    /// Combien, de chaque côté (0 à 2).
    pub noise_tr: Option<i64>,
    /// La force du bruit supposé.
    pub sigma: Option<f64>,
    /// Débruite aussi la chroma.
    pub chroma_noise: bool,
    /// Montre le bruit retiré au lieu de l'image, avec ce contraste.
    pub show_noise: f64,
    /// La part du bruit qu'on rend : avant la dernière moyenne, puis après elle.
    pub grain_restore: Option<f64>,
    pub noise_restore: Option<f64>,
    /// Comment compléter les lignes de ce bruit : `bob`, `generate`, ou d'après la trame
    /// suivante.
    pub noise_deint: Option<String>,
    /// L'apaise en le comparant à l'image suivante.
    pub stabilize_noise: Option<bool>,

    // ---- L'entrée et la sortie.
    /// La première trame filmée est celle du haut (`top field first`).
    pub tff: Option<bool>,
    /// 0 : entrelacée ; 1 : progressive, qu'on apaise ; 2 et 3 : mal désentrelacée, qu'on
    /// répare en refaisant une ligne sur deux.
    pub input_type: i64,
    /// Pour 2 et 3 : ne refaire ces lignes que là où l'image s'accorde mal avec sa voisine.
    pub prog_sad_mask: Option<f64>,
    /// Ne garde qu'une image sur tant.
    pub fps_divisor: i64,
    /// Ajoute un flou de bougé (1), plus précis (2, 3).
    pub shutter_blur: i64,
    /// L'ouverture de l'obturateur, en degrés : celle de la caméra, celle qu'on imite.
    pub shutter_angle_src: f64,
    pub shutter_angle_out: f64,
    /// Pas de flou là où le mouvement est plus court, en pixels.
    pub sblur_limit: i64,
    /// Travaille avec quatre lignes de plus en haut et en bas.
    pub border: bool,
    /// Les variantes les plus exactes de certains calculs.
    pub precise: Option<bool>,
    /// Des blocs plus grands pour le DV haute définition : `None`, `DV-SD`, `DV-HD`.
    pub tuning: String,
    /// Écrit les réglages sur l'image.
    pub show_settings: bool,

    // ---- Ce que QTGMC transmet à NNEDI3 et à EEDI3, sous les noms des greffons.
    pub pscrn: Option<i64>,
    pub int16_prescreener: Option<bool>,
    pub int16_predictor: Option<bool>,
    pub exp: Option<i64>,
    pub alpha: Option<f64>,
    pub beta: Option<f64>,
    pub gamma: Option<f64>,
    pub nrad: Option<i64>,
    pub vcheck: Option<i64>,
    pub opencl: bool,
    pub device: Option<i64>,

    // ---- Ce qui n'est pas de havsfunc.
    /// L'emplacement de la chroma (`_ChromaLocation`), qui compte quand on redimensionne ; à
    /// défaut, celui de l'en-tête Y4M.
    pub chroma_loc: Option<ChromaLoc>,
    /// L'en-tête Y4M dit l'entrée entrelacée (`It`, `Ib`) : c'est la propriété `_FieldBased`
    /// de VapourSynth, dont dépend ce que `border` ajoute.
    pub interlaced: bool,
    /// `--scene-cuts`, ou `SceneCuts=True` : la moyenne de `tr0` s'arrête aux changements de plan,
    /// comme dans le QTGMC d'AviSynth. havsfunc r33 la laisse passer (docs/ecarts.md, « La coupe »).
    pub scene_cuts: bool,

    /// Les arguments donnés, tels qu'écrits, sous leur nom en minuscules : `ShowSettings`
    /// distingue `1` de `1.0`, comme Python.
    pub given: BTreeMap<String, String>,
}

/// Ce qu'attend un réglage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bool,
    Int,
    Float,
    Text,
}

/// Les réglages que connaît [`Params::set`], dans l'ordre où havsfunc les prend, puis les nôtres. Les greffons les
/// annoncent à leur hôte. `EdiExt` n'y est pas : c'est un fichier pour le programme, et un clip chez havsfunc.
pub const SETTINGS: &[(&str, Kind)] = {
    use Kind::*;
    &[
        ("Preset", Text),
        ("TR0", Int),
        ("TR1", Int),
        ("TR2", Int),
        ("Rep0", Int),
        ("Rep1", Int),
        ("Rep2", Int),
        ("EdiMode", Text),
        ("RepChroma", Bool),
        ("NNSize", Int),
        ("NNeurons", Int),
        ("EdiQual", Int),
        ("EdiMaxD", Int),
        ("ChromaEdi", Text),
        ("Sharpness", Float),
        ("SMode", Int),
        ("SLMode", Int),
        ("SLRad", Int),
        ("SOvs", Float),
        ("SVThin", Float),
        ("Sbb", Int),
        ("SrchClipPP", Int),
        ("SubPel", Int),
        ("SubPelInterp", Int),
        ("BlockSize", Int),
        ("Overlap", Int),
        ("Search", Int),
        ("SearchParam", Int),
        ("PelSearch", Int),
        ("ChromaMotion", Bool),
        ("TrueMotion", Bool),
        ("Lambda", Int),
        ("LSAD", Int),
        ("PNew", Int),
        ("PLevel", Int),
        ("GlobalMotion", Bool),
        ("DCT", Int),
        ("ThSAD1", Int),
        ("ThSAD2", Int),
        ("ThSCD1", Int),
        ("ThSCD2", Int),
        ("SourceMatch", Int),
        ("MatchPreset", Text),
        ("MatchEdi", Text),
        ("MatchPreset2", Text),
        ("MatchEdi2", Text),
        ("MatchTR2", Int),
        ("MatchEnhance", Float),
        ("Lossless", Int),
        ("NoiseProcess", Int),
        ("EZDenoise", Float),
        ("EZKeepGrain", Float),
        ("NoisePreset", Text),
        ("Denoiser", Text),
        ("FftThreads", Int),
        ("DenoiseMC", Bool),
        ("NoiseTR", Int),
        ("Sigma", Float),
        ("ChromaNoise", Bool),
        ("ShowNoise", Float),
        ("GrainRestore", Float),
        ("NoiseRestore", Float),
        ("NoiseDeint", Text),
        ("StabilizeNoise", Bool),
        ("InputType", Int),
        ("ProgSADMask", Float),
        ("FPSDivisor", Int),
        ("ShutterBlur", Int),
        ("ShutterAngleSrc", Float),
        ("ShutterAngleOut", Float),
        ("SBlurLimit", Int),
        ("Border", Bool),
        ("Precise", Bool),
        ("Tuning", Text),
        ("ShowSettings", Bool),
        ("ForceTR", Int),
        ("TFF", Bool),
        ("pscrn", Int),
        ("int16_prescreener", Bool),
        ("int16_predictor", Bool),
        ("exp", Int),
        ("alpha", Float),
        ("beta", Float),
        ("gamma", Float),
        ("nrad", Int),
        ("vcheck", Int),
        ("opencl", Bool),
        ("device", Int),
        ("ChromaLoc", Text),
        ("SceneCuts", Bool),
        ("EdiThreads", Int),
        ("DftThreads", Int),
    ]
};

impl Default for Params {
    fn default() -> Self {
        Params {
            preset: "Slower".into(),

            tr0: None,
            tr1: None,
            tr2: None,
            rep0: None,
            rep1: 0,
            rep2: None,
            rep_chroma: true,

            edi_mode: None,
            nn_size: None,
            neurons: None,
            edi_qual: 1,
            edi_max_d: None,
            chroma_edi: String::new(),
            edi_ext: None,

            sharpness: None,
            s_mode: None,
            sl_mode: None,
            sl_rad: None,
            s_ovs: 0.0,
            sv_thin: 0.0,
            sbb: None,

            srch_clip_pp: None,
            sub_pel: None,
            sub_pel_interp: 2,
            block_size: None,
            overlap: None,
            search: None,
            search_param: None,
            pel_search: None,
            chroma_motion: None,
            true_motion: false,
            lambda: None,
            lsad: None,
            pnew: None,
            plevel: None,
            global_motion: true,
            dct: 0,
            th_sad1: 640,
            th_sad2: 256,
            th_scd1: 180,
            th_scd2: 98,
            force_tr: 0,

            source_match: 0,
            match_preset: None,
            match_edi: None,
            match_preset2: None,
            match_edi2: None,
            match_tr2: 1,
            match_enhance: 0.5,
            lossless: 0,

            noise_process: None,
            ez_denoise: None,
            ez_keep_grain: None,
            noise_preset: "Fast".into(),
            denoiser: None,
            fft_threads: 1,
            denoise_mc: None,
            noise_tr: None,
            sigma: None,
            chroma_noise: false,
            show_noise: 0.0,
            grain_restore: None,
            noise_restore: None,
            noise_deint: None,
            stabilize_noise: None,

            tff: None,
            input_type: 0,
            prog_sad_mask: None,
            fps_divisor: 1,
            shutter_blur: 0,
            shutter_angle_src: 180.0,
            shutter_angle_out: 180.0,
            sblur_limit: 4,
            border: false,
            precise: None,
            tuning: "None".into(),
            show_settings: false,

            pscrn: None,
            int16_prescreener: None,
            int16_predictor: None,
            exp: None,
            alpha: None,
            beta: None,
            gamma: None,
            nrad: None,
            vcheck: None,
            opencl: false,
            device: None,

            chroma_loc: None,
            interlaced: false,
            scene_cuts: false,

            given: BTreeMap::new(),
        }
    }
}

impl Params {
    /// Donne à un argument sa valeur, écrite en toutes lettres : `set("TR2", "3")`. Les
    /// majuscules du nom ne comptent pas.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let int = || value.parse::<i64>().map_err(|_| format!("expected an integer: {value}"));
        let float = || value.parse::<f64>().map_err(|_| format!("expected a number: {value}"));
        let boolean = || parse_bool(value);
        let text = || value.to_string();

        let key = name.to_ascii_lowercase();
        match key.as_str() {
            "preset" => self.preset = text(),

            "tr0" => self.tr0 = Some(int()?),
            "tr1" => self.tr1 = Some(int()?),
            "tr2" => self.tr2 = Some(int()?),
            "rep0" => self.rep0 = Some(int()?),
            "rep1" => self.rep1 = int()?,
            "rep2" => self.rep2 = Some(int()?),
            "repchroma" => self.rep_chroma = boolean()?,

            "edimode" => self.edi_mode = Some(text()),
            "nnsize" => self.nn_size = Some(int()?),
            "nneurons" => self.neurons = Some(int()?),
            "ediqual" => self.edi_qual = int()?,
            "edimaxd" => self.edi_max_d = Some(int()?),
            "chromaedi" => self.chroma_edi = text(),
            "ediext" => self.edi_ext = Some(text()),

            "sharpness" => self.sharpness = Some(float()?),
            "smode" => self.s_mode = Some(int()?),
            "slmode" => self.sl_mode = Some(int()?),
            "slrad" => self.sl_rad = Some(int()?),
            "sovs" => self.s_ovs = float()?,
            "svthin" => self.sv_thin = float()?,
            "sbb" => self.sbb = Some(int()?),

            "srchclippp" => self.srch_clip_pp = Some(int()?),
            "subpel" => self.sub_pel = Some(int()?),
            "subpelinterp" => self.sub_pel_interp = int()?,
            "blocksize" => self.block_size = Some(int()?),
            "overlap" => self.overlap = Some(int()?),
            "search" => self.search = Some(int()?),
            "searchparam" => self.search_param = Some(int()?),
            "pelsearch" => self.pel_search = Some(int()?),
            "chromamotion" => self.chroma_motion = Some(boolean()?),
            "truemotion" => self.true_motion = boolean()?,
            "lambda" => self.lambda = Some(int()?),
            "lsad" => self.lsad = Some(int()?),
            "pnew" => self.pnew = Some(int()?),
            "plevel" => self.plevel = Some(int()?),
            "globalmotion" => self.global_motion = boolean()?,
            "dct" => self.dct = int()?,
            "thsad1" => self.th_sad1 = int()?,
            "thsad2" => self.th_sad2 = int()?,
            "thscd1" => self.th_scd1 = int()?,
            "thscd2" => self.th_scd2 = int()?,
            "forcetr" => self.force_tr = int()?,

            "sourcematch" => self.source_match = int()?,
            "matchpreset" => self.match_preset = Some(text()),
            "matchedi" => self.match_edi = Some(text()),
            "matchpreset2" => self.match_preset2 = Some(text()),
            "matchedi2" => self.match_edi2 = Some(text()),
            "matchtr2" => self.match_tr2 = int()?,
            "matchenhance" => self.match_enhance = float()?,
            "lossless" => self.lossless = int()?,

            "noiseprocess" => self.noise_process = Some(int()?),
            "ezdenoise" => self.ez_denoise = Some(float()?),
            "ezkeepgrain" => self.ez_keep_grain = Some(float()?),
            "noisepreset" => self.noise_preset = text(),
            "denoiser" => self.denoiser = Some(text()),
            "fftthreads" => self.fft_threads = int()?,
            "denoisemc" => self.denoise_mc = Some(boolean()?),
            "noisetr" => self.noise_tr = Some(int()?),
            "sigma" => self.sigma = Some(float()?),
            "chromanoise" => self.chroma_noise = boolean()?,
            // Un contraste, ou `True` pour celui de havsfunc.
            "shownoise" => {
                self.show_noise = match value.to_ascii_lowercase().as_str() {
                    "true" | "yes" => 10.0,
                    "false" | "no" => 0.0,
                    _ => float()?,
                }
            }
            "grainrestore" => self.grain_restore = Some(float()?),
            "noiserestore" => self.noise_restore = Some(float()?),
            "noisedeint" => self.noise_deint = Some(text()),
            "stabilizenoise" => self.stabilize_noise = Some(boolean()?),

            "tff" => self.tff = Some(boolean()?),
            "inputtype" => self.input_type = int()?,
            "progsadmask" => self.prog_sad_mask = Some(float()?),
            "fpsdivisor" => self.fps_divisor = int()?,
            "shutterblur" => self.shutter_blur = int()?,
            "shutteranglesrc" => self.shutter_angle_src = float()?,
            "shutterangleout" => self.shutter_angle_out = float()?,
            "sblurlimit" => self.sblur_limit = int()?,
            "border" => self.border = boolean()?,
            "precise" => self.precise = Some(boolean()?),
            "tuning" => self.tuning = text(),
            "showsettings" => self.show_settings = boolean()?,

            "pscrn" => self.pscrn = Some(int()?),
            "int16_prescreener" => self.int16_prescreener = Some(boolean()?),
            "int16_predictor" => self.int16_predictor = Some(boolean()?),
            "exp" => self.exp = Some(int()?),
            "alpha" => self.alpha = Some(float()?),
            "beta" => self.beta = Some(float()?),
            "gamma" => self.gamma = Some(float()?),
            "nrad" => self.nrad = Some(int()?),
            "vcheck" => self.vcheck = Some(int()?),
            "opencl" => self.opencl = boolean()?,
            "device" => self.device = Some(int()?),

            "chromaloc" => {
                let names = "left, center, top_left, top, bottom_left, bottom";
                let loc = ChromaLoc::parse(value).ok_or_else(|| format!("unknown ChromaLoc: {value} ({names})"))?;
                self.chroma_loc = Some(loc);
            }
            "scenecuts" => self.scene_cuts = boolean()?,

            // Un script d'AviSynth disait combien de fils donner à chaque greffon. Ici cela se fait tout seul, mais ce
            // n'est pas une raison pour refuser le script.
            "edithreads" => _ = int()?,
            "dftthreads" => _ = int()?,
            _ => return Err(format!("unknown QTGMC setting: {name}")),
        }
        self.given.insert(key, value.to_string());
        Ok(())
    }
}

fn parse_bool(value: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        _ => Err(format!("expected True or False: {value}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La table ne promet que des réglages qui existent, et n'en oublie aucun.
    #[test]
    fn the_table_lists_every_setting() {
        let example = |name: &str, kind| match kind {
            Kind::Bool | Kind::Int => "1",
            Kind::Float => "0.5",
            Kind::Text => if name == "ChromaLoc" { "left" } else { "text" },
        };
        let mut p = Params::default();
        for &(name, kind) in SETTINGS {
            p.set(name, example(name, kind)).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(p.set(name, "?!").is_ok(), kind == Kind::Text && name != "ChromaLoc", "{name}");
        }
        let set = include_str!("params.rs").split("pub fn set(").nth(1).unwrap();
        let known = set.split("_ => return Err").next().unwrap().matches("\n            \"").count();
        assert_eq!(known, SETTINGS.len() + 1, "EdiExt seul n'y est pas");
    }
}
