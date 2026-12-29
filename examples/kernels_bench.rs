//! Mesure les noyaux lourds de QTGMC, un par un, sur un seul fil et sur de vraies images.
//!
//! La chaîne entière, sur plusieurs fils, donne des temps trop agités pour départager deux versions
//! d'un même noyau : c'est à quoi sert ce banc. Il lui faut la source, et deux étapes du port que
//! `--stage` écrit avec les réglages à mesurer, le clip de recherche (dlr) et l'interpolation (edi) :
//!
//!     qtgmc SOURCE.y4m dlr.y4m TFF=True [Clé=Valeur ...] --stage dlr
//!     qtgmc SOURCE.y4m edi.y4m TFF=True [Clé=Valeur ...] --stage edi
//!     cargo run --release --example kernels_bench -- SOURCE.y4m dlr.y4m edi.y4m
//!
//! Une source de plus de 8 bits donne les temps des noyaux faits pour elle.
//!
//! Chaque passe refait les mêmes appels, dans le même ordre. On garde, pour chaque appel, son meilleur
//! temps sur toutes les passes, puis on en fait la somme : un appel que le reste de la machine a
//! troublé ne compte pas, pourvu qu'une passe l'ait épargné.

use clap::Parser;
use qtgmc::clip::{Clip, Format};
use qtgmc::fmtc::GaussBlur;
use qtgmc::mvtools::{self, AnalyseParams, SubPixel, Super, VectorField};
use qtgmc::nnedi3::{Nnedi3, Params};
use qtgmc::pixel::{Depth, Pixel};
use qtgmc::plane::Frame;
use qtgmc::y4m::Film;
use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Mesure les noyaux lourds de QTGMC, un par un, avec les réglages de Slower ou ceux qu'on donne.
#[derive(Parser)]
struct Cli {
    source: PathBuf,
    /// L'étape dlr, que `qtgmc --stage` écrit.
    dlr: PathBuf,
    /// L'étape edi.
    edi: PathBuf,
    /// Combien d'images prendre des deux étapes ; la source en donne moitié moins.
    #[arg(default_value_t = 12)]
    images: usize,
    #[arg(default_value_t = 5)]
    passes: usize,
    /// Ne mesure que les noyaux dont le nom contient ce texte, et ceux dont ils attendent le résultat.
    #[arg(long, value_name = "TEXTE")]
    only: Option<String>,
    /// Les réglages de NNEDI3 : 1,1,1 pour Slower, 5,0,1 pour Fast ; pscrn vaut 2 s'il manque.
    #[arg(long, value_name = "NSIZE,NNS,QUAL[,PSCRN]", value_delimiter = ',', num_args = 1, default_value = "1,1,1")]
    nnedi3: Vec<usize>,
    /// pel et pelsearch : 2 pour Slower, 1 pour Fast.
    #[arg(long, default_value_t = 2)]
    pel: usize,
    /// Cherche le mouvement sur la chroma aussi, comme ChromaMotion=True.
    #[arg(long)]
    chroma: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kernel {
    Nnedi3,
    SearchSuper,
    Analyse,
    EdiSuper,
    Degrain,
    Compensate,
    AnalyseFar,
    BlurOfSearch,
    BlurOfBackBlend,
}

use Kernel::*;

/// Les noyaux, leur nom, et ceux dont ils attendent le résultat.
const KERNELS: [(Kernel, &str, &[Kernel]); 9] = [
    (Nnedi3, "NNEDI3", &[]),
    (SearchSuper, "MSuper recherche", &[]),
    (Analyse, "MAnalyse", &[SearchSuper]),
    (EdiSuper, "MSuper edi", &[]),
    (Degrain, "MDegrain1", &[Analyse, SearchSuper, EdiSuper]),
    (Compensate, "MCompensate", &[Analyse, SearchSuper, EdiSuper]),
    (AnalyseFar, "MAnalyse d2", &[SearchSuper]),
    (BlurOfSearch, "Flou p=2", &[]),
    (BlurOfBackBlend, "Flou p=5", &[]),
];

fn main() {
    let cli = Cli::parse();
    if open(&cli.source).header.format.depth == Depth::EIGHT { measure::<u8>(&cli) } else { measure::<u16>(&cli) }
}

fn open(path: &Path) -> Film {
    Film::open(path).unwrap_or_else(|e| panic!("{} : {e}", path.display()))
}

fn measure<P: Pixel>(cli: &Cli) {
    let mut bench = Bench::<P>::new(cli);
    let mut best = Times::new();
    for _ in 0..cli.passes {
        bench.pass();
        for (kernel, times) in std::mem::take(&mut bench.times) {
            let best = best.entry(kernel).or_insert_with(|| times.clone());
            best.iter_mut().zip(times).for_each(|(best, ms)| *best = best.min(ms));
        }
    }
    let Format { w, h, depth, .. } = bench.format;
    println!(
        "{w}x{h}, {} bits, {} images, {} passes, somme des meilleurs appels :",
        depth.bits(),
        bench.edi.len(),
        cli.passes
    );
    for (kernel, name, _) in KERNELS {
        if let Some(times) = best.get(&kernel) {
            println!("  {name:<17} {:8.1} ms", times.iter().sum::<f64>());
        }
    }
}

/// Le temps de chaque appel d'un noyau, en millisecondes, dans l'ordre d'une passe.
type Times = BTreeMap<Kernel, Vec<f64>>;

struct Bench<P: Pixel> {
    wanted: BTreeSet<Kernel>,
    source: Vec<Arc<Frame<P>>>,
    dlr: Vec<Arc<Frame<P>>>,
    edi: Vec<Arc<Frame<P>>>,
    format: Format,
    pel: usize,
    analyse: AnalyseParams,
    nnedi3: Nnedi3,
    /// Les super clips du clip de recherche et de l'interpolation, qu'attendent MAnalyse et MDegrain.
    /// Chacun remplace celui de la passe précédente, dont la mémoire resservira aussitôt, comme dans
    /// le cache de la chaîne. Si on les libérait tous d'un coup, le système la reprendrait, et chaque
    /// passe paierait pour en obtenir de la neuve.
    search_supers: Vec<Option<Super<P>>>,
    edi_supers: Vec<Option<Arc<Super<P>>>>,
    times: Times,
}

/// Les blocs de Slower : 16 pixels de côté, à moitié recouverts, dans une image élargie d'un bloc.
const BLOCK: usize = 16;
const OVERLAP: usize = 8;
const PAD: usize = 16;

impl<P: Pixel> Bench<P> {
    fn new(cli: &Cli) -> Self {
        let read = |path: &Path, n: usize| -> (Clip<P>, Vec<Arc<Frame<P>>>) {
            let clip = open(path).clip();
            let frames = (0..n.min(clip.len())).map(|i| clip.get(i)).collect();
            (clip, frames)
        };
        let (_, source) = read(&cli.source, cli.images.div_ceil(2));
        let (_, mut dlr) = read(&cli.dlr, cli.images);
        let (clip, mut edi) = read(&cli.edi, cli.images);
        let n = dlr.len().min(edi.len());
        assert!(n >= 3, "il faut au moins trois images");
        dlr.truncate(n);
        edi.truncate(n);
        let nnedi3 = match cli.nnedi3[..] {
            [nsize, nns, qual] => Params { nsize, nns, qual, ..Params::default() },
            [nsize, nns, qual, pscrn] => Params { nsize, nns, qual, pscrn },
            _ => panic!("--nnedi3 attend trois ou quatre nombres"),
        };
        let only = cli.only.as_deref().unwrap_or("");
        let asked = KERNELS.iter().filter(|(_, name, _)| name.contains(only));
        Bench {
            wanted: asked.flat_map(|(kernel, _, needs)| needs.iter().chain([kernel])).copied().collect(),
            source,
            dlr,
            edi,
            format: clip.fmt,
            pel: cli.pel,
            analyse: AnalyseParams::qtgmc(BLOCK, OVERLAP, 2, cli.pel as i32, cli.chroma),
            nnedi3: Nnedi3::new(&nnedi3, clip.fmt.depth).expect("NNEDI3"),
            search_supers: (0..n).map(|_| None).collect(),
            edi_supers: vec![None; n],
            times: Times::new(),
        }
    }

    /// Fait et chronomètre un appel.
    fn time<T>(times: &mut Times, kernel: Kernel, call: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let result = black_box(call());
        times.entry(kernel).or_default().push(started.elapsed().as_secs_f64() * 1000.0);
        result
    }

    /// Tous les noyaux demandés, sur toutes les images.
    fn pass(&mut self) {
        let wanted = self.wanted.clone();
        if wanted.contains(&Nnedi3) {
            self.interpolate();
        }
        if wanted.contains(&SearchSuper) {
            self.super_clips_of_search();
        }
        if wanted.contains(&EdiSuper) {
            self.super_clips_of_edi();
        }
        if wanted.contains(&AnalyseFar) {
            self.analyse(AnalyseFar, 2);
        }
        if wanted.contains(&Analyse) {
            let vectors = self.analyse(Analyse, 1);
            for (n, (after, before)) in (1..).zip(&vectors) {
                if wanted.contains(&Degrain) {
                    self.degrain(n, after, before);
                }
                if wanted.contains(&Compensate) {
                    self.compensate(n, after);
                }
            }
        }
        for (kernel, p) in [(BlurOfSearch, 2.0), (BlurOfBackBlend, 5.0)] {
            if wanted.contains(&kernel) {
                self.blur(kernel, p);
            }
        }
    }

    /// NNEDI3 sur les deux trames de chaque image source, tous les plans.
    fn interpolate(&mut self) {
        for frame in &self.source {
            for (parity, plane) in [0, 1].iter().flat_map(|&parity| frame.planes.iter().map(move |p| (parity, p))) {
                Self::time(&mut self.times, Nnedi3, || self.nnedi3.bob_plane(plane, parity));
            }
        }
    }

    /// Le super clip de recherche, avec tous ses niveaux.
    fn super_clips_of_search(&mut self) {
        let Format { w, h, ssx, ssy, planes, depth } = self.format;
        let levels = mvtools::analyse_levels(w, h, BLOCK, OVERLAP);
        let planes = if self.analyse.chroma { planes } else { 1 };
        let (sub_pixel, chroma) = (SubPixel::wiener(self.pel), (1 << ssx, 1 << ssy));
        for (frame, kept) in self.dlr.iter().zip(&mut self.search_supers) {
            *kept = Some(Self::time(&mut self.times, SearchSuper, || {
                Super::new(&frame.planes[..planes], sub_pixel, levels, PAD, chroma, depth)
            }));
        }
    }

    /// Celui de l'interpolation, dont on ne prend que le niveau le plus fin.
    fn super_clips_of_edi(&mut self) {
        let Format { ssx, ssy, depth, .. } = self.format;
        for (frame, kept) in self.edi.iter().zip(&mut self.edi_supers) {
            *kept = Some(Arc::new(Self::time(&mut self.times, EdiSuper, || {
                Super::new(&frame.planes, SubPixel::wiener(self.pel), 1, PAD, (1 << ssx, 1 << ssy), depth)
            })));
        }
    }

    /// Les vecteurs vers l'image d'après et vers celle d'avant, à `distance`, de toutes les images qui
    /// ont l'une et l'autre.
    fn analyse(&mut self, kernel: Kernel, distance: usize) -> Vec<(VectorField, VectorField)> {
        let supers: Vec<&Super<P>> = self.search_supers.iter().flatten().collect();
        let mut search = |n: usize, other: usize| {
            Self::time(&mut self.times, kernel, || mvtools::analyse(supers[n], supers[other], &self.analyse))
        };
        let last = supers.len().saturating_sub(distance);
        (distance..last).map(|n| (search(n, n + distance), search(n, n - distance))).collect()
    }

    /// MDegrain1 de l'interpolation, au premier seuil de QTGMC.
    fn degrain(&mut self, n: usize, after: &VectorField, before: &VectorField) {
        let clip = |n| &**kept(&self.edi_supers, n);
        let refs = [(clip(n + 1), after), (clip(n - 1), before)];
        Self::time(&mut self.times, Degrain, || mvtools::degrain(&self.edi[n], clip(n), &refs, 640, 300, 98));
    }

    fn compensate(&mut self, n: usize, after: &VectorField) {
        let (next, here) = (kept(&self.edi_supers, n + 1), kept(&self.edi_supers, n));
        Self::time(&mut self.times, Compensate, || {
            mvtools::compensate(&self.edi[n], next, || here.clone(), after, 10_000, 300, 98)
        });
    }

    /// Les deux flous gaussiens de fmtconv de Slower, sur la luma : celui du clip de recherche et
    /// celui du back blend.
    fn blur(&mut self, kernel: Kernel, p: f64) {
        let luma = Format { ssx: 0, ssy: 0, planes: 1, ..self.format };
        let blur = GaussBlur::new(&luma, 0, p);
        for frame in &self.edi {
            Self::time(&mut self.times, kernel, || blur.apply(&frame.planes[0]));
        }
    }
}

/// Le super clip de l'image `n`, que cette passe a déjà calculé.
fn kept<P: Pixel>(supers: &[Option<Arc<Super<P>>>], n: usize) -> &Arc<Super<P>> {
    supers[n].as_ref().expect("calculé avant")
}
