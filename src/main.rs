//! qtgmc : le désentrelaceur QTGMC, en ligne de commande.
//!
//!     qtgmc ENTRÉE.y4m SORTIE.y4m [Clé=Valeur ...] [options]
//!
//! Les clés sont les arguments de havsfunc.QTGMC (Preset, TR2, EdiMode, TFF...) ; les options sont dans
//! `cli`. « - » désigne l'entrée ou la sortie standard, ce qui permet d'enchaîner les programmes sans
//! fichier intermédiaire :
//!
//!     ffmpeg -i video.mpg -f yuv4mpegpipe - | qtgmc - - | ffmpeg -i - -c:v ffv1 video-50p.mkv
//!
//! Les README en donnent d'autres exemples, avec le son.

mod cli;

use clap::Parser;
use cli::Cli;
use qtgmc::clip::{Clip, profile};
use qtgmc::plane::Frame;
use qtgmc::qtgmc::{Graph, Inject, Params, chain, resolve};
use qtgmc::y4m::{Header, Reader, Writer};
use qtgmc::{mvtools, stream, y4m};
use rayon::prelude::*;
use std::cell::Cell;
use std::error::Error;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

type Outcome<T> = Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
    match run(&Cli::parse()) {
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
    cli.check_output()?;
    let started = Instant::now();
    let count = if is_std(&cli.input) { from_stream(cli)? } else { from_file(cli)? };
    let secs = started.elapsed().as_secs_f64();
    eprintln!("{count} frames in {secs:.2} s ({:.2} fps)", count as f64 / secs);
    if let Some(times) = profile::report() {
        eprint!("{times}");
    }
    Ok(())
}

/// Traite un fichier, et rend le nombre d'images écrites.
fn from_file(cli: &Cli) -> Outcome<usize> {
    let (header, mut clip) = open(&cli.input)?;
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
        inject.edi = Some(open(Path::new(path)).map_err(|e| format!("EdiExt: {e}"))?.1);
    }
    if cli.stage.as_deref() == Some("vectors") {
        return write_vectors(cli, &clip, &p, &inject);
    }
    let out = target(cli, &clip, &p, &inject, true)?;
    let mut writer = Writer::new(create(&cli.output)?, &out_header(&header, &out))?;
    out.render(cli.requests(), |frame| writer.write_frame(frame))?;
    writer.flush()?;
    Ok(out.len())
}

/// Traite l'entrée standard, sur laquelle on ne peut ni revenir en arrière ni savoir combien d'images
/// elle donnera. `stream` s'en charge, et rend les images du fichier entier.
fn from_stream(cli: &Cli) -> Outcome<usize> {
    if io::stdin().is_terminal() {
        let how = "pipe a y4m stream into it (ffmpeg ... -f yuv4mpegpipe - | qtgmc - ...)";
        return Err(format!("standard input is a terminal: {how}").into());
    }
    let reader = Reader::new(BufReader::new(io::stdin())).map_err(|e| format!("standard input: {e}"))?;
    let header = reader.header.clone();
    let p = cli.settings(&header)?;
    if p.edi_ext.is_some() || cli.stage.as_deref() == Some("vectors") {
        return Err("EdiExt and --stage vectors need an input file, not a pipe".into());
    }
    let inject = Inject { faithful_stages: cli.stage.is_some(), ..Inject::default() };
    // `stream` construit la chaîne deux fois, pour le corps du flux puis pour sa fin : un seul
    // avertissement suffit.
    let first = Cell::new(true);
    let build = |clip: &Clip| target(cli, clip, &p, &inject, first.replace(false));
    let options =
        stream::Options { margin: stream::margin(p.input_type), limit: cli.frames, requests: cli.requests() };
    let mut writer = None;
    let mut write = |clip: &Clip, frame: &Frame| -> io::Result<()> {
        let writer = match &mut writer {
            Some(writer) => writer,
            None => writer.insert(Writer::new(create(&cli.output)?, &out_header(&header, clip))?),
        };
        writer.write_frame(frame)
    };
    let count = stream::process(reader, &options, build, |clip, frame| {
        write(clip, frame).map_err(|e| e.to_string())
    })?;
    writer.ok_or("no frames on standard input")?.flush()?;
    Ok(count)
}

/// Le clip à écrire : la sortie de QTGMC, ou l'étape demandée. Dans ce dernier cas, un réglage refusé
/// plus loin dans la chaîne ne vaut qu'un avertissement, si `warn`.
fn target(cli: &Cli, clip: &Clip, p: &Params, inject: &Inject, warn: bool) -> Result<Clip, String> {
    let mut graph = Graph::new(resolve(p)?);
    let out = chain(clip, inject, &mut graph);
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
fn write_vectors(cli: &Cli, clip: &Clip, p: &Params, inject: &Inject) -> Outcome<usize> {
    let mut graph = Graph::new(resolve(p)?);
    let out = chain(clip, inject, &mut graph);
    let Some(vectors) = graph.vectors.get(..4) else {
        let why = "--stage vectors: these settings do not search the motion two frames away (try ForceTR=2)";
        return Err(out.err().unwrap_or(why.into()).into());
    };
    if let Err(refusal) = out {
        eprintln!("warning: {refusal}");
    }
    let of_frame = |n| vectors.iter().map(move |v| mvtools::serialize_vectors(&v.node.get(n)));
    let (len, batch) = (vectors[0].node.len(), cli.requests());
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
fn out_header(input: &Header, clip: &Clip) -> Header {
    // XLENGTH, le nombre d'images que VapourSynth note dans ses y4m, ne vaut plus.
    let extra = input.extra.iter().filter(|word| !word.starts_with("XLENGTH=")).cloned().collect();
    Header { format: clip.fmt, fps: clip.fps, interlace: 'p', colorspace: input.colorspace.clone(), extra }
}

/// « - » : l'entrée ou la sortie standard.
fn is_std(path: &Path) -> bool {
    path.as_os_str() == "-"
}

fn open(path: &Path) -> Result<(Header, Clip), String> {
    y4m::open(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn create(path: &Path) -> io::Result<BufWriter<Box<dyn Write>>> {
    let output: Box<dyn Write> = if !is_std(path) {
        let named = |e: io::Error| io::Error::new(e.kind(), format!("{}: {e}", path.display()));
        Box::new(File::create(path).map_err(named)?)
    } else if io::stdout().is_terminal() {
        let what = "standard output is a terminal: redirect it to a file or a program";
        return Err(io::Error::other(what));
    } else {
        Box::new(io::stdout().lock())
    };
    Ok(BufWriter::new(output))
}
