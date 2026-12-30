//! La ligne de commande : ce qu'on peut y écrire, et les réglages qu'on en tire.

use crate::ffmpeg::ENCODING;
use clap::Parser;
use qtgmc::clip::{Format, affordable_requests, usual_requests};
use qtgmc::qtgmc::Params;
use qtgmc::y4m::Header;
use qtgmc::zimg::ChromaLoc;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const EXAMPLES: &str = "\
Examples:
  qtgmc video.mpg video-50p.mp4
  qtgmc video.mpg test.mp4 Preset=Draft --ss 60 --t 10
  qtgmc tape.avi tape-50p.mkv TFF=True Sharpness=0.8 -- -c:v ffv1 -c:a copy
  ffmpeg -i tape.avi -f yuv4mpegpipe - | qtgmc - - TFF=True | ffmpeg -i - -c:v ffv1 tape-50p.mkv";

// Les commentaires des champs sont aussi le texte de l'aide : leur premier paragraphe pour `-h`, le tout
// pour `--help`. Ils sont donc en anglais, quand le reste du code est commenté en français.
#[derive(Parser)]
#[command(version, about, after_help = EXAMPLES)]
pub struct Cli {
    /// Video to deinterlace, or "-" for y4m frames on standard input.
    ///
    /// ffmpeg reads it, whatever its format. Only y4m files, which hold raw frames, are read directly.
    pub input: PathBuf,
    /// Video to write, or "-" for y4m frames on standard output.
    ///
    /// ffmpeg writes it, with the sound of the input, in the format its extension tells. Only a name in
    /// .y4m gets the raw frames.
    pub output: PathBuf,
    /// QTGMC settings as Key=Value, under the names havsfunc gives them.
    ///
    /// Among them, opencl=True lets the graphics card do part of the work: the same frames, sooner.
    #[arg(value_name = "KEY=VALUE")]
    pub params: Vec<String>,
    #[arg(last = true, value_name = "FFMPEG OPTIONS")]
    #[arg(help = format!("Options to encode the output with, instead of: {ENCODING}"))]
    pub encoding: Vec<OsString>,
    /// Filter the video first, for instance with "crop=688:560:16:8" (ffmpeg's -vf).
    #[arg(long, value_name = "FILTERS")]
    pub vf: Option<String>,
    /// Start at this time, in seconds or as hh:mm:ss (ffmpeg's -ss).
    #[arg(long, value_name = "TIME", value_parser = seconds)]
    pub ss: Option<f64>,
    /// Process only this much of the video (ffmpeg's -t).
    #[arg(long, value_name = "TIME", value_parser = seconds, conflicts_with = "frames")]
    pub t: Option<f64>,
    /// Overwrite the output if it exists.
    #[arg(short = 'y')]
    pub overwrite: bool,
    /// Write one stage of the chain instead of the result.
    ///
    /// The stages are bobbed, srch, edi, binomial1... (an unknown name lists them all); "vectors" writes
    /// the motion vectors.
    #[arg(long, value_name = "NAME")]
    pub stage: Option<String>,
    /// Process only the first N frames of the input.
    #[arg(long, value_name = "N")]
    pub frames: Option<usize>,
    /// Compute N frames at once, like the requests of vspipe.
    ///
    /// By default two per thread, 24 at most: beyond that, stages forget frames they will be asked for
    /// again.
    #[arg(long, value_name = "N")]
    pub requests: Option<usize>,
    /// Keep the search clip from averaging across scene cuts, like the AviSynth QTGMC.
    ///
    /// havsfunc r33 lets that average (TR0) run across them, which costs the two frames around a cut
    /// their smoothing; without this option, the port does the same. Not for shaky footage, where a
    /// strong jolt passes for a cut.
    #[arg(long)]
    pub scene_cuts: bool,
}

impl Cli {
    /// Refuse les étourderies qui coûteraient un fichier (oublier la sortie, dont le premier réglage
    /// prendrait la place, écrire sur la vidéo qu'on est en train de lire, en effacer une autre), et les
    /// options qui ne serviraient à rien.
    pub fn check(&self) -> Result<(), String> {
        let name = self.output.to_string_lossy();
        // « Sharpness=0.5 » est un réglage, « Preset=Slower.mkv » le nom d'un fichier.
        let has_extension = extension(&self.output).contains(char::is_alphabetic);
        let is_setting = |(key, value): (&str, &str)| Params::default().set(key, value).is_ok();
        if !has_extension && name.split_once('=').is_some_and(is_setting) {
            return Err(format!("the output file is missing: {name} is a setting"));
        }
        // Un fichier qui n'existe pas encore n'a pas de chemin complet, et ne risque rien.
        if let (Ok(input), Ok(output)) = (self.input.canonicalize(), self.output.canonicalize())
            && input == output
        {
            return Err(format!("{name} is the input: writing there would destroy it"));
        }
        if self.output.is_file() && !self.overwrite {
            return Err(format!("{name} already exists: add -y to overwrite it"));
        }
        if is_std(&self.input) && self.filters_input() {
            return Err("--vf, --ss and --t need a file: a pipe is filtered by the program that fills it".into());
        }
        if self.output_is_raw() && !self.encoding.is_empty() {
            return Err(format!("{name} gets raw frames: the options after -- have nothing to encode"));
        }
        Ok(())
    }

    /// Demande-t-on à ffmpeg de préparer la vidéo ? Il doit alors la lire, même en y4m.
    pub fn filters_input(&self) -> bool {
        self.vf.is_some() || self.ss.is_some() || self.t.is_some()
    }

    /// La sortie standard et les fichiers y4m reçoivent des images brutes, que nous écrivons nous-mêmes. Le
    /// reste est l'affaire de ffmpeg.
    pub fn output_is_raw(&self) -> bool {
        is_std(&self.output) || extension(&self.output).eq_ignore_ascii_case("y4m")
    }

    /// Les réglages de QTGMC : ceux qu'on a donnés et, pour l'ordre des trames et la place de la
    /// chroma, ce qu'annonce l'en-tête du y4m si l'on n'en a rien dit.
    pub fn settings(&self, header: &Header) -> Result<Params, String> {
        let mut p = Params {
            interlaced: matches!(header.interlace, 't' | 'b'),
            scene_cuts: self.scene_cuts,
            ..Params::default()
        };
        for given in &self.params {
            let expected = || format!("expected Key=Value: {given}");
            let (key, value) = given.split_once('=').ok_or_else(expected)?;
            p.set(key.trim(), value.trim())?;
        }
        p.tff = p.tff.or(match header.interlace {
            't' => Some(true),
            'b' => Some(false),
            _ => None,
        });
        p.chroma_loc = p.chroma_loc.or_else(|| ChromaLoc::from_y4m(&header.colorspace));
        Ok(p)
    }

    /// Combien d'images calculer à la fois, quand la source en a de cette forme. Le programme est chez lui : il
    /// s'accorde la moitié de la mémoire.
    pub fn requests(&self, format: &Format, p: &Params) -> usize {
        let affordable = || affordable_requests(format, p.fps_divisor.max(1) as usize, 2);
        self.requests.unwrap_or_else(|| usual_requests().min(affordable())).max(1)
    }
}

/// Une durée, écrite « 90 », « 1:30 » ou « 0:01:30.5 ».
fn seconds(time: &str) -> Result<f64, String> {
    let parts = time.split(':').map(|part| part.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0));
    let total = parts.reduce(|total, part| Some(60.0 * total? + part?));
    total.flatten().ok_or_else(|| "expected seconds, or hh:mm:ss".into())
}

/// « - » : l'entrée ou la sortie standard.
pub fn is_std(path: &Path) -> bool {
    path.as_os_str() == "-"
}

/// Ce qui suit le dernier point du nom, ou rien.
fn extension(path: &Path) -> &str {
    path.extension().and_then(|extension| extension.to_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use qtgmc::qtgmc::resolve;

    /// Les commandes d'un README, entre deux lignes de trois accents graves, puis les ajouts que proposent
    /// ses tableaux dans leur seconde colonne.
    fn examples(readme: &str) -> (Vec<&str>, Vec<&str>) {
        let commands = readme.split("```").skip(1).step_by(2).map(str::trim).collect();
        let cells = readme.lines().filter_map(|line| line.strip_prefix("| ")?.split('|').nth(1));
        let settings = cells.map(|cell| cell.trim().trim_matches('`')).filter(|c| c.contains('=') || c.starts_with("--"));
        (commands, settings.collect())
    }

    /// Ce qu'une ligne de terminal demande à qtgmc : de son nom à la barre du tube, au point-virgule ou à
    /// l'accolade. Entre guillemets, aucun de ces signes ne compte, ni l'espace.
    fn call(line: &str) -> Option<Vec<String>> {
        let hide = |(i, part): (usize, &str)| if i % 2 == 1 { part.replace([' ', '|', ';', '}'], "_") } else { part.into() };
        let line = line.split('"').enumerate().map(hide).collect::<String>();
        let words = line.split_once("qtgmc ")?.1.split(['|', ';', '}']).next()?.split_whitespace();
        Some(["qtgmc"].into_iter().chain(words).map(String::from).collect())
    }

    /// Les deux README montrent les mêmes commandes, et le programme les accepte, avec tous leurs réglages.
    #[test]
    fn the_readmes_hold_their_word() {
        let (commands, settings) = examples(include_str!("../README.md"));
        let french = examples(include_str!("../README.fr.md"));
        assert_eq!((&commands, &settings), (&french.0, &french.1));

        let with = |settings: &&str| call(&format!("qtgmc video.mpg video-50p.mp4 {settings}"));
        let calls: Vec<_> = commands.iter().filter_map(|line| call(line)).chain(settings.iter().filter_map(with)).collect();
        assert!(calls.len() > 20, "le README a changé de forme");
        let header = Header::parse("YUV4MPEG2 W688 H560 F25:1 It C422").unwrap();
        for words in calls {
            let cli = Cli::try_parse_from(&words).unwrap_or_else(|e| panic!("{words:?}: {e}"));
            let settings = cli.check().and_then(|()| cli.settings(&header));
            settings.and_then(|p| resolve(&p)).unwrap_or_else(|e| panic!("{words:?}: {e}"));
        }
    }

    #[test]
    fn a_mistaken_output_is_refused() {
        let check = |words: &str| Cli::parse_from(words.split(' ')).check();
        assert!(check("qtgmc in.y4m TFF=True").is_err());
        assert!(check("qtgmc in.y4m Sharpness=0.5 TFF=True").is_err());
        assert!(check("qtgmc in.y4m Preset=Slower.y4m TFF=True").is_ok());
        assert!(check("qtgmc in.y4m Preset=Slower.mp4 TFF=True").is_ok());
        assert!(check("qtgmc in.y4m out.y4m TFF=True").is_ok());
        assert!(check("qtgmc - - TFF=True").is_ok());
        // Le même fichier, sous deux noms ; puis un autre, qu'on n'efface qu'à qui le demande.
        assert!(check("qtgmc Cargo.toml src/../Cargo.toml -y").is_err());
        assert!(check("qtgmc in.y4m Cargo.toml").is_err());
        assert!(check("qtgmc in.y4m Cargo.toml -y").is_ok());
    }

    /// Une option qui resterait sans effet est refusée.
    #[test]
    fn an_idle_option_is_refused() {
        let check = |words: &str| Cli::parse_from(words.split(' ')).check();
        assert!(check("qtgmc - out.mp4 --ss 60").is_err());
        assert!(check("qtgmc in.mpg out.y4m -- -c:v ffv1").is_err());
        assert!(check("qtgmc in.mpg - -- -c:v ffv1").is_err());
        assert!(check("qtgmc - out.mkv -- -c:v ffv1").is_ok());
    }

    #[test]
    fn times_are_those_of_ffmpeg() {
        let read = [("90", 90.0), ("1:30", 90.0), ("0:01:30.5", 90.5), ("01:00:00", 3600.0), (".5", 0.5)];
        for (time, expected) in read {
            assert_eq!(seconds(time), Ok(expected), "{time}");
        }
        for wrong in ["", "-1", "1:", "une minute", "inf", "10s"] {
            assert!(seconds(wrong).is_err(), "{wrong}");
        }
    }
}
