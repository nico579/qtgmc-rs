//! y4mdiff : compare deux fichiers y4m, image par image et plan par plan.
//!
//!     y4mdiff a.y4m b.y4m [--frames] [--pixels N]
//!
//! C'est l'outil des vérifications : le port d'un côté, VapourSynth de l'autre. Il donne, pour chaque
//! plan, le plus grand écart, la part des pixels qui diffèrent et le PSNR. Sa dernière ligne, que
//! lisent les scripts de `tools/`, dit si les images sont toutes identiques. Il rend les codes de
//! `cmp` : 0 si elles le sont, 1 si elles ne le sont pas, 2 s'il n'a pas pu comparer.

use clap::Parser;
use qtgmc::plane::{Frame, Plane};
use qtgmc::y4m::Reader;
use std::error::Error;
use std::fmt;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// Les commentaires de la structure et de ses champs sont aussi le texte de `--help`.
/// Compare two y4m files, frame by frame and plane by plane.
#[derive(Parser)]
#[command(version)]
struct Cli {
    a: PathBuf,
    b: PathBuf,
    /// Also print the differences of every frame.
    #[arg(long)]
    frames: bool,
    /// Show the first N differing pixels: frame, plane, column, row, and both values.
    #[arg(long, value_name = "N", default_value_t = 0)]
    pixels: usize,
}

fn main() -> ExitCode {
    match compare(&Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("y4mdiff: {e}");
            ExitCode::from(2)
        }
    }
}

const NAMES: [&str; 3] = ["Y", "U", "V"];

/// Dit les écarts, et rend vrai s'il n'y en a aucun.
fn compare(cli: &Cli) -> Result<bool, Box<dyn Error>> {
    let (mut a, mut b) = (Input::open(&cli.a)?, Input::open(&cli.b)?);
    if a.reader.header.format != b.reader.header.format {
        return Err("the frames of the two files have different formats".into());
    }
    let mut total = vec![Gap::default(); a.reader.header.format.planes];
    let (mut count, mut differing, mut to_show) = (0, vec![], cli.pixels);
    let same_length = loop {
        let (a, b) = match (a.next()?, b.next()?) {
            (Some(a), Some(b)) => (a, b),
            (a, b) => break a.is_none() && b.is_none(),
        };
        let gaps: Vec<Gap> = a.planes.iter().zip(&b.planes).map(|(a, b)| Gap::between(a, b)).collect();
        if gaps.iter().any(|gap| gap.differing > 0) {
            differing.push(count);
            to_show -= show_pixels(count, &a, &b, to_show);
        }
        if cli.frames {
            let gaps: String = NAMES.iter().zip(&gaps).map(|(name, gap)| format!("  {name} {gap}")).collect();
            println!("{count:5}{gaps}");
        }
        total.iter_mut().zip(gaps).for_each(|(total, gap)| total.add(gap));
        count += 1;
    };
    for (name, gap) in NAMES.iter().zip(&total) {
        println!("{name} {gap}");
    }
    let same = differing.is_empty();
    if !same_length {
        println!("different frame counts: stopped after {count}, {} of which differ", differing.len());
    } else if same {
        println!("{count} frames, all identical");
    } else {
        let first: Vec<String> = differing.iter().take(20).map(usize::to_string).collect();
        let more = if differing.len() > first.len() { " ..." } else { "" };
        println!("{} of {count} frames differ: {}{more}", differing.len(), first.join(" "));
    }
    Ok(same_length && same)
}

/// Montre les pixels différents de l'image `n`, `limit` au plus, et rend leur nombre.
fn show_pixels(n: usize, a: &Frame, b: &Frame, limit: usize) -> usize {
    let planes = NAMES.iter().zip(a.planes.iter().zip(&b.planes));
    let pixels = planes.flat_map(|(name, (a, b))| {
        let pairs = a.data.iter().zip(b.data.iter()).enumerate();
        pairs.filter(|(_, (a, b))| a != b).map(move |(i, pair)| (name, i % a.w, i / a.w, pair))
    });
    pixels.take(limit).map(|(name, x, y, (a, b))| println!("frame {n} plane {name} x {x} y {y}: {a} / {b}")).count()
}

/// Un des deux fichiers, dont le nom accompagne toute erreur.
struct Input<'a> {
    path: &'a Path,
    reader: Reader<BufReader<File>>,
}

impl<'a> Input<'a> {
    fn open(path: &'a Path) -> Result<Self, String> {
        let reader = File::open(path).and_then(|file| Reader::new(BufReader::new(file)));
        Ok(Input { path, reader: reader.map_err(|e| format!("{}: {e}", path.display()))? })
    }

    fn next(&mut self) -> Result<Option<Frame>, String> {
        self.reader.read_frame().map_err(|e| format!("{}: {e}", self.path.display()))
    }
}

/// Les écarts de deux plans, ou de plusieurs paires de plans.
#[derive(Clone, Copy, Default)]
struct Gap {
    pixels: usize,
    differing: usize,
    max: u8,
    /// La somme des carrés des écarts.
    squares: u64,
}

impl Gap {
    fn between(a: &Plane, b: &Plane) -> Gap {
        let mut gap = Gap { pixels: a.data.len(), ..Gap::default() };
        for (&a, &b) in a.data.iter().zip(b.data.iter()) {
            let d = a.abs_diff(b);
            gap.differing += usize::from(d > 0);
            gap.max = gap.max.max(d);
            gap.squares += u64::from(d).pow(2);
        }
        gap
    }

    fn add(&mut self, other: Gap) {
        self.pixels += other.pixels;
        self.differing += other.differing;
        self.max = self.max.max(other.max);
        self.squares += other.squares;
    }
}

impl fmt::Display for Gap {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let pixels = self.pixels.max(1) as f64;
        let percent = 100.0 * self.differing as f64 / pixels;
        // Infini si les plans sont identiques.
        let psnr = 10.0 * (255.0 * 255.0 * pixels / self.squares as f64).log10();
        write!(f, "max {:3}  diff {percent:7.3} %  PSNR {psnr:6.2} dB", self.max)
    }
}
