//! QTGMC, de l'entrée à la sortie.
//!
//! Une vidéo entrelacée ne montre à chaque instant qu'une ligne sur deux : une trame. QTGMC
//! fait de chaque trame une image entière. Il devine les lignes qui manquent, corrige cette
//! devinette d'après les trames voisines, remises en place selon le mouvement, et rend enfin
//! à l'image la netteté que la moyenne lui a prise. L'idée est de Didée, le script de -Vit-
//! (2010), et sa version pour VapourSynth, havsfunc r33, de HolyWu : c'est elle qu'on suit
//! ici, et dont on refait les images à l'octet près.
//!
//! La fonction `chain` est toute la méthode, dans l'ordre où la raconte le guide
//! (docs/comprendre.md, deuxième partie). Chaque étape a son fichier :
//!
//! - `motion` prépare une image pour chercher, et y cherche le mouvement ;
//! - `noise` mesure le bruit, l'ôte, en rend ;
//! - `interpolate` devine les lignes qui manquent ;
//! - `smooth` moyenne le long du mouvement, et répare ;
//! - `source_match` se rapproche des lignes relevées ;
//! - `sharpen` ravive, et borne ;
//! - `finish` ajoute un flou de bougé, et ne garde qu'une image sur tant.
//!
//! `params` explique les arguments ; `settings` décide de ceux qu'on n'a pas donnés.

mod finish;
mod interpolate;
mod motion;
mod noise;
mod params;
mod settings;
mod settings_text;
mod sharpen;
mod smooth;
mod source_match;

pub use params::{Kind, Params, SETTINGS};
pub use settings::{EdiSettings, Settings, resolve};

use crate::clip::Clip;
use crate::havs;
use crate::mvtools::VectorClip;
use crate::pixel::Pixel;
use interpolate::Fields;
use motion::Motion;
use sharpen::Limit;

/// Monte la chaîne : du clip d'entrée à celui de sortie, une étape après l'autre.
///
/// Rien ne se calcule ici. Une étape est un `Clip`, qui fera ses images quand la suivante les
/// lui demandera (`crate::clip`). Si une étape refuse un réglage, `graph` tient celles qui la
/// précèdent.
pub fn chain<P: Pixel>(input: &Clip<P>, inject: &Inject<P>, graph: &mut Graph<P>) -> Result<Clip<P>, String> {
    let Graph { settings: s, stages, vectors } = graph;
    check_height(input, s)?;
    let source = if s.border { havs::pad_border(input, s.border_by_field) } else { input.clone() };

    // Trouver le mouvement, dans des images qui ne sortiront pas d'ici : doubler les lignes,
    // préparer une image pour chercher, chercher.
    let bobbed = interpolate::rough(&source, s);
    stages.keep("bobbed", &bobbed);
    let motion = Motion::find(&bobbed, s, inject.faithful_stages, stages)?;
    vectors.clone_from(&motion.vectors);

    // Fabriquer l'image. Repartir de la source, débruitée si on le demande, et refaire ses
    // lignes avec soin : `edi` est nette, mais elle clignote.
    let (source, noise) = noise::split(&source, &motion, s, stages)?;
    let fields = Fields::of(&source, s);
    let edi = match &inject.edi {
        Some(edi) => interpolate::external(edi, input, bobbed.len(), s.border)?,
        None => interpolate::interpolate(&fields, &s.edi, Some(&bobbed), s)?,
    };
    let edi = interpolate::keep_progressive(edi, &source, &motion, s, stages)?;
    stages.keep("edi", &edi);

    // Moyenner le long du mouvement : le clignotement s'éteint.
    let edi_super = motion.super_clip(&edi, true);
    let limit = Limit::new(&edi_super, &motion, s, stages)?;
    let image = smooth::first(&edi_super, &motion, s, stages);
    let image = if s.source_match > 0 { source_match::apply(&image, &fields, &motion, s, stages)? } else { image };
    stages.keep("match", &image);

    // Lossless remet les lignes de la source telles quelles, ici (2) ou à la fin (1).
    if s.lossless > 0 && s.input_type == 1 {
        return Err("QTGMC: Lossless modes are incompatible with InputType=1".into());
    }
    let with_source_lines = |c: &Clip<P>| havs::make_lossless(c, &source, s.tff, s.input_type > 1);
    let image = if s.lossless >= 2 { with_source_lines(&image) } else { image };
    stages.keep("lossed1", &image);

    // Raviver ce que la moyenne a pâli, sans dépasser ce que la caméra a vu.
    let image = sharpen::revive(&image, &limit, s, stages);
    let image = noise::restore(&image, noise.as_ref(), s.grain_restore, s);

    // Apaiser une dernière fois.
    let image = smooth::last(&image, &edi, &motion, s, stages);
    let image = if s.sl_mode >= 3 { limit.hold(&image, s) } else { image };
    let image = if s.lossless == 1 { with_source_lines(&image) } else { image };
    let image = noise::restore(&image, noise.as_ref(), s.noise_restore, s);
    finish::finish(&image, &motion, noise.as_ref(), s, stages)
}

/// Une trame prend une ligne sur deux, de la chroma comme de la luma.
fn check_height<P: Pixel>(input: &Clip<P>, s: &Settings) -> Result<(), String> {
    let (h, multiple) = (input.fmt.h, 2 << input.fmt.ssy);
    if s.input_type == 1 || h.is_multiple_of(multiple) {
        return Ok(());
    }
    Err(format!(
        "SeparateFields: clip height must be mod 2 in the smallest subsampled plane \
         ({h} lines: crop to a multiple of {multiple})"
    ))
}

/// Ce que la chaîne reçoit, outre l'entrée et les réglages.
#[derive(Clone, Default)]
pub struct Inject<P = u8> {
    /// Le clip d'EdiExt : l'image refaite ailleurs, une par trame, qui remplace `edi`.
    pub edi: Option<Clip<P>>,
    /// Calculer aussi ce que personne ne lira, pour que chaque étape gardée soit, jusque dans
    /// sa chroma, celle de havsfunc. La sortie n'en dépend pas.
    pub faithful_stages: bool,
}

/// Une chaîne montée : ses réglages, et ce qu'on peut y regarder.
pub struct Graph<P = u8> {
    pub settings: Settings,
    pub stages: Stages<P>,
    /// Vers l'image suivante, vers la précédente, puis à deux images, puis à trois.
    pub vectors: Vec<VectorClip>,
}

impl<P: Pixel> Graph<P> {
    pub fn new(settings: Settings) -> Self {
        Graph { settings, stages: Stages::default(), vectors: Vec::new() }
    }
}

/// Le clip de chaque étape, sous le nom de la variable de havsfunc : `--stage` en écrit un, et
/// l'on peut ainsi comparer les deux programmes étape par étape.
#[derive(Default)]
pub struct Stages<P = u8>(Vec<(&'static str, Clip<P>)>);

impl<P: Pixel> Stages<P> {
    fn keep(&mut self, name: &'static str, clip: &Clip<P>) {
        self.0.push((name, clip.clone()));
    }

    pub fn get(&self, name: &str) -> Option<&Clip<P>> {
        self.0.iter().find(|(n, _)| *n == name).map(|(_, clip)| clip)
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.0.iter().map(|(name, _)| *name).collect()
    }
}

fn unsupported(what: &str) -> String {
    format!("{what} is not ported")
}
