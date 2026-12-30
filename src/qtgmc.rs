//! QTGMC, de l'entrée à la sortie.
//!
//! Une vidéo entrelacée ne montre à chaque instant qu'une ligne sur deux : une trame. QTGMC
//! fait de chaque trame une image entière. Il devine les lignes qui manquent, corrige cette
//! devinette d'après les trames voisines, remises en place selon le mouvement, et rend enfin
//! à l'image la netteté que la moyenne lui a prise. L'idée est de Didée, le script de -Vit-
//! (2010), et sa version pour VapourSynth, havsfunc r33, de HolyWu : c'est elle qu'on suit
//! ici, et dont on refait les images à l'octet près.
//!
//! La fonction `assemble` est toute la méthode, dans l'ordre où la raconte le guide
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
pub mod rehearsal;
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
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

/// Monte la chaîne : du clip d'entrée à celui de sortie, dont on calculera `requests` images à la fois. Une
/// répétition dit d'abord à chaque étape ce qu'on lui demandera, donc ce qu'elle a à garder.
pub fn chain<P: Pixel>(
    input: &Clip<P>,
    inject: &Inject<P>,
    requests: usize,
    graph: &mut Graph<P>,
) -> Result<Clip<P>, String> {
    let uses = rehearsal::uses(input.fmt, inject, &graph.settings);
    uses.told_to(&Arc::new(AtomicUsize::new(requests)), || assemble(input, inject, graph))
}

/// La chaîne, une étape après l'autre.
///
/// Rien ne se calcule ici. Une étape est un `Clip`, qui fera ses images quand la suivante les
/// lui demandera (`crate::clip`). Si une étape refuse un réglage, `graph` tient celles qui la
/// précèdent.
pub fn assemble<P: Pixel>(input: &Clip<P>, inject: &Inject<P>, graph: &mut Graph<P>) -> Result<Clip<P>, String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::{Format, Source};
    use crate::pixel::Depth;
    use crate::plane::{Frame, Plane};
    use crate::test_film::{FILM, film, settings};
    use crate::test_util::Lcg;
    use std::convert::Infallible;
    use std::sync::atomic::Ordering;

    /// Ce que rend QTGMC du petit film, un peu de grain en plus, porté à la profondeur demandée : tous les
    /// pixels de la sortie, comptés en niveaux de 8 bits.
    fn levels<P: Pixel>(depth: Depth, given: &[(&str, &str)]) -> Vec<f64> {
        let mut grain = Lcg(1);
        let mut deeper = |plane: &Plane| {
            let seen = |&v: &u8| P::new(depth.scale(i32::from(v) + grain.below(13) as i32 - 6));
            Plane::from_vec(plane.w, plane.h, plane.data.iter().map(seen).collect())
        };
        let frames = film(12).iter().map(|f| Frame { planes: f.planes.iter().map(&mut deeper).collect() }).collect();
        let clip = Clip::from_frames(Format { depth, ..FILM }, (25, 1), frames);
        let out = chain(&clip, &Inject::default(), 1, &mut Graph::new(resolve(&settings(given)).unwrap())).unwrap();
        let level = |v: &P| f64::from(v.real()) / f64::from(depth.scale(1));
        let seen = |n| out.get(n).planes.iter().flat_map(|p| p.data.iter().map(level)).collect::<Vec<_>>();
        (0..out.len()).flat_map(seen).collect()
    }

    /// Un film dont on compte les lectures.
    struct Counted(Vec<Arc<Frame>>, AtomicUsize);

    impl Source<Frame> for Counted {
        fn len(&self) -> usize {
            self.0.len()
        }

        fn get(&self, n: usize) -> Arc<Frame> {
            self.1.fetch_add(1, Ordering::Relaxed);
            self.0[n.min(self.0.len() - 1)].clone()
        }
    }

    /// Un résultat oublié trop tôt se refait, et l'image n'en dit rien : elle est la même. Le film, lui, prend plus de
    /// temps, jusqu'à quatre fois plus dans la 0.5.0. Avec vingt-quatre images de front, sur plus de fils que n'en a
    /// souvent la machine qui essaie, on ne lit donc pas la source une fois de plus qu'en les calculant une par une.
    #[test]
    fn many_frames_at_once_cost_no_more() {
        let frames: Vec<_> = film(60).into_iter().map(Arc::new).collect();
        let threads = rayon::ThreadPoolBuilder::new().num_threads(12).build().unwrap();
        let reads = |given: &[(&str, &str)], requests: usize| {
            let source = Arc::new(Counted(frames.clone(), AtomicUsize::new(0)));
            let clip = Clip { fmt: FILM, fps: (25, 1), node: source.clone() };
            let mut graph = Graph::new(resolve(&settings(given)).unwrap());
            let out = chain(&clip, &Inject::default(), requests, &mut graph).unwrap();
            let Ok(()) = threads.install(|| out.render(requests, |_| Ok::<_, Infallible>(())));
            source.1.load(Ordering::Relaxed)
        };
        for preset in ["Faster", "Slower"] {
            for divisor in ["1", "2", "3"] {
                let given = [("Preset", preset), ("FPSDivisor", divisor)];
                assert_eq!(reads(&given, 24), reads(&given, 1), "{given:?}");
            }
        }
    }

    /// Un film porté de 8 à 16 bits revient comme il serait revenu, aux arrondis près. Il n'y faut aucun
    /// juge, et c'est heureux : au-delà de 8 bits, havsfunc se tait dès qu'un masque de MVTools est en jeu.
    /// À chaque réglage, l'écart qu'il ne doit pas dépasser, un niveau de 8 bits valant 1.
    #[test]
    fn sixteen_bits_say_the_same_as_eight() {
        for (given, most) in [
            ("", 0.60),
            ("Precise=True SOvs=2 SVThin=0.5", 0.68),
            ("SLMode=4 SOvs=3 Sbb=3", 0.72),
            ("SrchClipPP=1 TR0=1 Rep0=0 Rep1=41", 0.57),
            ("SrchClipPP=2 Rep0=3 Rep1=14", 0.57),
            ("SourceMatch=3 Lossless=2 MatchEnhance=0.5", 0.57),
            ("NoiseProcess=2 Denoiser=dfttest GrainRestore=0.5 NoiseRestore=0.5", 0.71),
            ("NoiseProcess=1 Denoiser=fft3df Sigma=3", 0.70),
            ("EdiMode=EEDI3+NNEDI3", 0.61),
            ("EdiMode=Bob DCT=5 TrueMotion=True", 0.14),
            ("InputType=2 ProgSADMask=80", 0.50),
            ("ShutterBlur=2 ShutterAngleSrc=0 ShutterAngleOut=360 SBlurLimit=1", 0.62),
        ] {
            let words: Vec<_> = given.split_whitespace().filter_map(|word| word.split_once('=')).collect();
            let (eight, sixteen) = (levels::<u8>(Depth::EIGHT, &words), levels::<u16>(Depth::SIXTEEN, &words));
            assert_eq!(eight.len(), sixteen.len());
            let gap = eight.iter().zip(&sixteen).map(|(a, b)| (a - b).abs()).sum::<f64>() / eight.len() as f64;
            assert!(gap < most, "{given} : {gap:.3} niveau d'écart, au lieu de {most}");
        }
    }
}
