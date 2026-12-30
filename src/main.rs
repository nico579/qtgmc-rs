//! qtgmc : le désentrelaceur QTGMC, en ligne de commande.
//!
//!     qtgmc VIDÉO RÉSULTAT [Clé=Valeur ...] [options]
//!
//! Les clés sont les arguments de havsfunc.QTGMC (Preset, TR2, EdiMode, TFF...) ; les options sont dans
//! `cli`. Le programme ne connaît que les images brutes, en y4m ; tout le reste, il le fait lire et écrire
//! par ffmpeg (voir `ffmpeg`). « - » désigne l'entrée ou la sortie standard : on peut ainsi l'enchaîner
//! soi-même à d'autres programmes, sans fichier intermédiaire.
//!
//!     ffmpeg -i video.mpg -f yuv4mpegpipe - | qtgmc - - | ffmpeg -i - -c:v ffv1 video-50p.mkv
//!
//! Les README en donnent d'autres exemples.

mod cli;
mod ffmpeg;

use clap::Parser;
use cli::{Cli, is_std};
use ffmpeg::Ffmpeg;
use qtgmc::clip::{Clip, profile};
use qtgmc::hosted::reason;
use qtgmc::pixel::{Depth, Pixel};
use qtgmc::plane::Frame;
use qtgmc::qtgmc::{Graph, Inject, Params, chain, resolve};
use qtgmc::y4m::{Film, Header, Reader, Writer};
use qtgmc::{mvtools, stream, y4m};
use rayon::prelude::*;
use std::cell::Cell;
use std::error::Error;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, IsTerminal, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

type Outcome<T> = Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
    let cli = Cli::parse();
    // Une panique s'est déjà annoncée, sauf celle de la mémoire qui manque.
    let done = catch_unwind(AssertUnwindSafe(|| run(&cli)));
    match done.unwrap_or_else(|panic| Err(reason(&*panic).into())) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("qtgmc: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: &Cli) -> Outcome<()> {
    if std::env::var_os("QTGMC_PROFILE").is_some() {
        profile::enable();
    }
    cli.check()?;
    let started = Instant::now();
    let count = process(cli)?;
    let secs = started.elapsed().as_secs_f64();
    eprintln!("{count} frames in {secs:.2} s ({:.2} fps)", count as f64 / secs);
    if let Some(times) = profile::report() {
        eprint!("{times}");
    }
    Ok(())
}

/// Traite la vidéo, d'où qu'elle vienne, et rend le nombre d'images écrites.
fn process(cli: &Cli) -> Outcome<usize> {
    if is_std(&cli.input) {
        if io::stdin().is_terminal() {
            let how = "pipe a y4m stream into it (ffmpeg ... -f yuv4mpegpipe - | qtgmc - ...)";
            return Err(format!("standard input is a terminal: {how}").into());
        }
        return from_stream(cli, io::stdin(), "standard input");
    }
    if y4m::is_y4m(&cli.input) && !cli.filters_input() {
        // Un pixel tient dans un octet, ou il lui en faut deux : le calcul est le même, sur un autre type.
        let film = open(&cli.input)?;
        let bytes = film.header.format.depth == Depth::EIGHT;
        return if bytes { from_file::<u8>(cli, film) } else { from_file::<u16>(cli, film) };
    }
    let mut ffmpeg = Ffmpeg::read(cli)?;
    let count = from_stream(cli, ffmpeg.images(), &cli.input.to_string_lossy());
    // S'il est au bout de ses images, lui seul sait pourquoi. Sinon, c'est nous qui nous sommes arrêtés, et
    // il n'a plus rien à faire.
    if ffmpeg.is_over() {
        ffmpeg.finish()?;
    }
    count
}

/// Traite un fichier y4m, dont on lit les images dans l'ordre qu'on veut.
fn from_file<P: Pixel>(cli: &Cli, film: Film) -> Outcome<usize> {
    let header = film.header.clone();
    let mut clip = film.clip::<P>();
    if let Some(n) = cli.frames {
        clip = clip.first(n.min(clip.len()));
    }
    if clip.is_empty() {
        return Err(format!("{}: no frames", cli.input.display()).into());
    }
    let p = cli.settings(&header)?;
    let mut inject = Inject { faithful_stages: cli.stage.is_some(), ..Inject::default() };
    if let Some(path) = &p.edi_ext {
        // Dans havsfunc, EdiExt est un clip ; ici, un fichier.
        let edi = open(Path::new(path)).map_err(|e| format!("EdiExt: {e}"))?;
        if edi.header.format != header.format {
            return Err("EdiExt must have the size, the chroma and the bit depth of the input".into());
        }
        inject.edi = Some(edi.clip());
    }
    if cli.stage.as_deref() == Some("vectors") {
        return write_vectors(cli, &clip, &p, &inject);
    }
    let out = target(cli, &clip, &p, &inject, true)?;
    let mut output = Output::open(cli, &header, &out)?;
    let done = out.render(cli.requests(&header.format, &p), |frame| output.write(frame));
    output.close(done)
}

/// Traite un flux y4m, sur lequel on ne peut ni revenir en arrière ni savoir combien d'images il donnera.
/// `name` dit d'où il vient.
fn from_stream(cli: &Cli, input: impl Read + Send, name: &str) -> Outcome<usize> {
    let reader = Reader::new(BufReader::new(input)).map_err(|e| format!("{name}: {e}"))?;
    let bytes = reader.header.format.depth == Depth::EIGHT;
    if bytes { through::<u8>(cli, reader, name) } else { through::<u16>(cli, reader, name) }
}

/// `stream` s'en charge, et rend les images du fichier entier.
fn through<P: Pixel>(cli: &Cli, reader: Reader<impl BufRead + Send>, name: &str) -> Outcome<usize> {
    let header = reader.header.clone();
    let p = cli.settings(&header)?;
    if p.edi_ext.is_some() || cli.stage.as_deref() == Some("vectors") {
        return Err("EdiExt and --stage vectors need a y4m file as input".into());
    }
    let inject = Inject { faithful_stages: cli.stage.is_some(), ..Inject::default() };
    // `stream` construit la chaîne deux fois, pour le corps du flux puis pour sa fin : un seul
    // avertissement suffit.
    let first = Cell::new(true);
    let build = |clip: &Clip<P>| target(cli, clip, &p, &inject, first.replace(false));
    let (margin, requests) = (stream::margin(p.input_type), cli.requests(&header.format, &p));
    let options = stream::Options { margin, limit: cli.frames, requests };
    // La sortie n'est ouverte qu'à la première image : un réglage refusé ne laisse pas de fichier derrière lui.
    let mut output = None;
    let done = stream::process(reader, &options, build, |clip, frame| {
        let output = match &mut output {
            Some(output) => output,
            None => output.insert(Output::open(cli, &header, clip)?),
        };
        output.write(frame)
    });
    let done = done.map(drop);
    match output {
        Some(output) => output.close(done),
        None => Err(done.err().unwrap_or_else(|| format!("{name}: no frames")).into()),
    }
}

/// Où vont les images : un fichier y4m, la sortie standard, ou ffmpeg, qui les enregistre.
struct Output {
    writer: Writer<BufWriter<Box<dyn Write>>>,
    ffmpeg: Option<Ffmpeg>,
    /// Combien d'images sont écrites.
    count: usize,
    /// La dernière a-t-elle été refusée ?
    refused: bool,
}

impl Output {
    /// `input` est l'en-tête de la vidéo, et `clip` ce qu'on va écrire.
    fn open(cli: &Cli, input: &Header, clip: &Clip<impl Pixel>) -> Result<Output, String> {
        let header = out_header(input, clip);
        let (output, ffmpeg) = if cli.output_is_raw() {
            (create(&cli.output)?, None)
        } else {
            let (ffmpeg, images) = Ffmpeg::write(cli, input, &header)?;
            (BufWriter::new(Box::new(images) as Box<dyn Write>), Some(ffmpeg))
        };
        let writer = Writer::new(output, &header).map_err(|e| e.to_string())?;
        Ok(Output { writer, ffmpeg, count: 0, refused: false })
    }

    fn write(&mut self, frame: &Frame<impl Pixel>) -> Result<(), String> {
        let written = self.writer.write_frame(frame);
        self.refused = written.is_err();
        written.map_err(|e| format!("writing frame {}: {e}", self.count + 1))?;
        self.count += 1;
        Ok(())
    }

    /// Achève le fichier, même si le calcul s'est arrêté en route (`done`) : une vidéo interrompue doit
    /// rester lisible. Rend le nombre d'images écrites.
    fn close(mut self, done: Result<(), String>) -> Outcome<usize> {
        let flushed = self.writer.flush();
        drop(self.writer); // Pour ffmpeg, c'est la fin du film.
        if let Some(ffmpeg) = self.ffmpeg {
            ffmpeg.finish()?;
            // Il a refusé une image et s'en dit content : on ne lui en demandait qu'un extrait.
            if self.refused || flushed.is_err() {
                return Ok(self.count);
            }
        }
        done?;
        flushed?;
        Ok(self.count)
    }
}

/// Le clip à écrire : la sortie de QTGMC, ou l'étape demandée. Dans ce dernier cas, un réglage refusé
/// plus loin dans la chaîne ne vaut qu'un avertissement, si `warn`.
fn target<P: Pixel>(
    cli: &Cli,
    clip: &Clip<P>,
    p: &Params,
    inject: &Inject<P>,
    warn: bool,
) -> Result<Clip<P>, String> {
    let mut graph = Graph::new(resolve(p)?);
    let out = chain(clip, inject, cli.requests(&clip.fmt, p), &mut graph);
    let Some(name) = &cli.stage else { return out };
    if let Err(refusal) = out
        && warn
    {
        eprintln!("warning: {refusal}");
    }
    graph.stages.get(name).cloned().ok_or_else(|| {
        format!("unknown stage, or not built with these settings: {name} (available: {})", graph.stages.names().join(", "))
    })
}

/// `--stage vectors` : les vecteurs, tels que MVTools les range dans ses images, chacun précédé de sa
/// longueur. Pour chaque image, dans l'ordre : bVec1, fVec1, bVec2, fVec2.
fn write_vectors<P: Pixel>(cli: &Cli, clip: &Clip<P>, p: &Params, inject: &Inject<P>) -> Outcome<usize> {
    let (batch, mut graph) = (cli.requests(&clip.fmt, p), Graph::new(resolve(p)?));
    let out = chain(clip, inject, batch, &mut graph);
    let Some(vectors) = graph.vectors.get(..4) else {
        let why = "--stage vectors: these settings do not search the motion two frames away (try ForceTR=2)";
        return Err(out.err().unwrap_or(why.into()).into());
    };
    if let Err(refusal) = out {
        eprintln!("warning: {refusal}");
    }
    let of_frame = |n| vectors.iter().map(move |v| mvtools::serialize_vectors(&v.node.get(n)));
    let len = vectors[0].node.len();
    let mut output = create(&cli.output)?;
    // Par lots, calculés en parallèle comme les images, puis écrits dans l'ordre.
    for start in (0..len).step_by(batch) {
        let frames = (start..len.min(start + batch)).into_par_iter();
        for field in frames.flat_map_iter(of_frame).collect::<Vec<Vec<u8>>>() {
            output.write_all(&(field.len() as i32).to_le_bytes())?;
            output.write_all(&field)?;
        }
    }
    output.flush()?;
    Ok(len)
}

/// L'en-tête de la sortie : celui de l'entrée, à la taille et à la cadence du clip, et progressif.
fn out_header(input: &Header, clip: &Clip<impl Pixel>) -> Header {
    // XLENGTH, le nombre d'images que VapourSynth note dans ses y4m, ne vaut plus.
    let extra = input.extra.iter().filter(|word| !word.starts_with("XLENGTH=")).cloned().collect();
    Header { format: clip.fmt, fps: clip.fps, interlace: 'p', colorspace: input.colorspace.clone(), extra }
}

fn open(path: &Path) -> Result<Film, String> {
    Film::open(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn create(path: &Path) -> Result<BufWriter<Box<dyn Write>>, String> {
    let output: Box<dyn Write> = if !is_std(path) {
        Box::new(File::create(path).map_err(|e| format!("{}: {e}", path.display()))?)
    } else if io::stdout().is_terminal() {
        return Err("standard output is a terminal: redirect it to a file or a program".into());
    } else {
        Box::new(io::stdout().lock())
    };
    Ok(BufWriter::new(output))
}
