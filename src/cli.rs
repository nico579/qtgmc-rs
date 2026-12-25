//! La ligne de commande : ce qu'on peut y écrire, et les réglages qu'on en tire.

use clap::Parser;
use qtgmc::qtgmc::Params;
use qtgmc::y4m::Header;
use qtgmc::zimg::ChromaLoc;
use std::path::PathBuf;

const EXAMPLES: &str = "\
Examples:
  qtgmc in.y4m out.y4m TFF=True
  qtgmc in.y4m out.y4m TFF=True Preset=Medium Sharpness=0.8
  ffmpeg -i in.avi -f yuv4mpegpipe - | qtgmc - - TFF=True | ffmpeg -i - -c:v ffv1 out.mkv";

// Les commentaires des champs sont aussi le texte de l'aide : leur premier paragraphe pour `-h`, le tout
// pour `--help`. Ils sont donc en anglais, quand le reste du code est commenté en français.
#[derive(Parser)]
#[command(version, about, after_help = EXAMPLES)]
pub struct Cli {
    /// Input y4m file (8-bit), or "-" for standard input.
    pub input: PathBuf,
    /// Output y4m file, or "-" for standard output.
    pub output: PathBuf,
    /// QTGMC settings as Key=Value, under the names havsfunc gives them.
    #[arg(value_name = "KEY=VALUE")]
    pub params: Vec<String>,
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
    /// Refuse les deux étourderies qui coûteraient un fichier : oublier la sortie, dont le premier
    /// réglage prendrait la place, et écrire sur la vidéo qu'on est en train de lire.
    pub fn check_output(&self) -> Result<(), String> {
        let name = self.output.to_string_lossy();
        let is_setting = |(key, value): (&str, &str)| Params::default().set(key, value).is_ok();
        if !name.ends_with(".y4m") && name.split_once('=').is_some_and(is_setting) {
            return Err(format!("the output file is missing: {name} is a setting"));
        }
        // Un fichier qui n'existe pas encore n'a pas de chemin complet, et ne risque rien.
        if let (Ok(input), Ok(output)) = (self.input.canonicalize(), self.output.canonicalize())
            && input == output
        {
            return Err(format!("{name} is the input: writing there would destroy it"));
        }
        Ok(())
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

    /// Combien d'images calculer à la fois : deux par fil, mais 24 au plus. Avec davantage, les étapes
    /// oublieraient des résultats qu'on va leur redemander (`KEPT`, dans `clip::node`).
    pub fn requests(&self) -> usize {
        self.requests.unwrap_or_else(|| (2 * rayon::current_num_threads()).min(24)).max(1)
    }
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

    /// Les deux README montrent les mêmes commandes, et le programme accepte tous leurs réglages.
    #[test]
    fn the_readmes_hold_their_word() {
        let (commands, settings) = examples(include_str!("../README.md"));
        let french = examples(include_str!("../README.fr.md"));
        assert_eq!((&commands, &settings), (&french.0, &french.1));
        assert!(commands.len() > 8 && settings.len() > 12, "le README a changé de forme");

        let header = Header::parse("YUV4MPEG2 W688 H560 F25:1 It C422").unwrap();
        let given = commands.iter().filter_map(|line| line.split("| qtgmc - -").nth(1)?.split('|').next());
        for words in given.chain(settings) {
            let cli = Cli::try_parse_from(["qtgmc", "-", "-"].into_iter().chain(words.split_whitespace())).unwrap();
            cli.settings(&header).and_then(|p| resolve(&p)).unwrap_or_else(|e| panic!("{words}: {e}"));
        }
    }

    #[test]
    fn a_mistaken_output_is_refused() {
        let check = |words: &str| Cli::parse_from(words.split(' ')).check_output();
        assert!(check("qtgmc in.y4m TFF=True").is_err());
        assert!(check("qtgmc in.y4m Sharpness=0.5 TFF=True").is_err());
        assert!(check("qtgmc in.y4m Preset=Slower.y4m TFF=True").is_ok());
        assert!(check("qtgmc in.y4m out.y4m TFF=True").is_ok());
        assert!(check("qtgmc - - TFF=True").is_ok());
        // Le même fichier, sous deux noms.
        assert!(check("qtgmc Cargo.toml src/../Cargo.toml").is_err());
    }
}
