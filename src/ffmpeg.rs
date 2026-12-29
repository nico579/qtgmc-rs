//! ffmpeg, que le programme lance de lui-même : une fois pour lire la vidéo, une fois pour enregistrer le
//! résultat, avec le son de l'original.
//!
//!     qtgmc video.mpg video-50p.mp4
//!
//! fait ce qu'on devrait sans cela écrire au terminal, à deux ou trois mots près :
//!
//!     ffmpeg -i video.mpg -f yuv4mpegpipe - | qtgmc - - | ffmpeg -i - -i video.mpg ... video-50p.mp4
//!
//! Ce sont toujours trois programmes, reliés par des tubes. ffmpeg n'est pas dans le nôtre : on le cherche
//! à côté, puis dans le PATH, et ses messages s'affichent tels quels.

use crate::cli::{Cli, is_std};
use qtgmc::y4m::Header;
use std::env;
use std::ffi::OsString;
use std::io::{ErrorKind, Read};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// Les pixels que nous savons lire, sous les noms que leur donne ffmpeg, qui ne touche pas à ceux de la
/// vidéo s'ils sont de la liste, et prend sinon les plus proches : le 4:2:2 des cartes de capture, dont il
/// ne change que le rangement, celui du DV américain, le RVB. Les « yuvj » vont de 0 à 255 : sans eux, il
/// resserrerait l'échelle.
const PIXELS: &str = "yuv420p|yuv422p|yuv444p|yuvj420p|yuvj422p|yuvj444p|gray|\
                      yuv420p10|yuv422p10|yuv444p10|gray10|yuv420p12|yuv422p12|yuv444p12|gray12|\
                      yuv420p16|yuv422p16|yuv444p16|gray16";

/// Ce qu'on demande pour le résultat, quand rien n'est écrit après « -- » : du H.264 et de l'AAC, que lisent
/// tous les appareils.
pub const ENCODING: &str = "-c:v libx264 -crf 18 -pix_fmt yuv420p -c:a aac";

/// De combien de secondes ffmpeg devance le début d'un extrait, pour y trouver une image complète. Les autres
/// ne disent que ce qui a changé depuis elle, et chez les caméscopes HD elle peut se faire attendre une
/// seconde ou deux. ffmpeg comblerait ce trou en répétant la première image, qui tremblerait, une fois
/// désentrelacée, comme si l'ordre des trames était faux.
const LEAD: f64 = 5.0;

/// Comment l'installer.
const INSTALL: &str = if cfg!(windows) {
    "winget install ffmpeg"
} else if cfg!(target_os = "macos") {
    "brew install ffmpeg"
} else {
    "the ffmpeg package of your distribution"
};

/// Un ffmpeg en marche. Si on l'abandonne avant la fin, il est arrêté.
pub struct Ffmpeg {
    child: Child,
    /// Ce qu'on attend de lui : « read video.mpg ».
    task: String,
}

impl Ffmpeg {
    /// Celui qui lit la vidéo.
    pub fn read(cli: &Cli) -> Result<Ffmpeg, String> {
        let task = format!("read {}", cli.input.display());
        Ffmpeg::start(&reading(cli), task, Stdio::null(), Stdio::piped())
    }

    /// Celui qui enregistre le résultat, et le tube par où lui donner les images. `input` et `output` sont les
    /// en-têtes de la vidéo et du résultat.
    pub fn write(cli: &Cli, input: &Header, output: &Header) -> Result<(Ffmpeg, ChildStdin), String> {
        let task = format!("write {}", cli.output.display());
        let mut ffmpeg = Ffmpeg::start(&writing(cli, input, output), task, Stdio::piped(), Stdio::null())?;
        let images = ffmpeg.child.stdin.take().expect("le tube vient d'être demandé");
        Ok((ffmpeg, images))
    }

    fn start(args: &[OsString], task: String, stdin: Stdio, stdout: Stdio) -> Result<Ffmpeg, String> {
        let name = format!("ffmpeg{}", env::consts::EXE_SUFFIX);
        let beside = env::current_exe().ok().map(|exe| exe.with_file_name(name)).filter(|path| path.is_file());
        let program = beside.unwrap_or_else(|| "ffmpeg".into());
        let child = Command::new(program).args(args).stdin(stdin).stdout(stdout).spawn();
        let child = child.map_err(|e| match e.kind() {
            ErrorKind::NotFound => format!("ffmpeg is needed to {task}, and is not here. To install it: {INSTALL}"),
            _ => format!("ffmpeg: {e}"),
        })?;
        Ok(Ffmpeg { child, task })
    }

    /// Le tube par où il rend les images de la vidéo.
    pub fn images(&mut self) -> &mut ChildStdout {
        self.child.stdout.as_mut().expect("celui qui lit a un tube de sortie")
    }

    /// N'a-t-il plus rien à rendre ? C'est qu'il a fini, bien ou mal.
    pub fn is_over(&mut self) -> bool {
        matches!(self.images().read(&mut [0]), Ok(0))
    }

    /// Attend qu'il ait fini.
    pub fn finish(mut self) -> Result<(), String> {
        let status = self.child.wait().map_err(|e| format!("ffmpeg: {e}"))?;
        if status.success() { Ok(()) } else { Err(format!("ffmpeg could not {}; its own message is above", self.task)) }
    }
}

impl Drop for Ffmpeg {
    fn drop(&mut self) {
        // S'il a déjà fini, ces deux ordres ne font rien.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// La commande qui lit : les images de la vidéo, en y4m, sur la sortie standard.
fn reading(cli: &Cli) -> Vec<OsString> {
    let mut args = Args::new("-v error -nostdin");
    let start = cli.ss.map(|start| (start - LEAD).max(0.0));
    args.time("-ss", start);
    args.option("-i", &cli.input);
    let filters = cli.vf.iter().map(|filters| format!("{filters},")).collect::<String>();
    args.option("-vf", format!("{filters}format={PIXELS}"));
    // Ce qu'on a lu en trop est jeté ici.
    args.time("-ss", cli.ss.zip(start).map(|(wanted, start)| wanted - start));
    args.time("-t", cli.t);
    if let Some(n) = cli.frames {
        args.option("-frames:v", n.to_string());
    }
    // -strict -1 : sans quoi ffmpeg refuse d'écrire en y4m plus de 8 bits, que le format d'origine ignorait.
    args.words("-strict -1 -f yuv4mpegpipe -");
    args.whole_clock("0");
    args.0
}

/// La commande qui enregistre : nos images et, si la vidéo est un fichier, tous ses sons et ses
/// renseignements (la date, le titre), qu'elle y reprend.
fn writing(cli: &Cli, input: &Header, output: &Header) -> Vec<OsString> {
    let mut args = Args::new("-v error -stats");
    if cli.overwrite {
        args.words("-y");
    }
    args.words("-f yuv4mpegpipe -i -");
    let from_file = !is_std(&cli.input);
    if from_file {
        let (num, den) = input.fps;
        let lasts = |frames: usize| frames as f64 * den as f64 / num as f64;
        args.time("-ss", cli.ss);
        args.time("-t", cli.t.or(cli.frames.map(lasts)));
        args.option("-i", &cli.input);
        args.words("-map 0:v -map 1:a? -map_metadata 1");
    }
    // Dans beaucoup de captures, la clarté va de 0 à 255, au lieu de 16 à 235.
    let full_range = output.extra.iter().any(|word| word == "XCOLORRANGE=FULL");
    if cli.encoding.is_empty() {
        // Une vidéo à regarder : beaucoup de téléviseurs n'attendent que 16 à 235, et boucheraient les noirs.
        if full_range {
            args.words("-vf scale=out_range=tv");
        }
        args.words(ENCODING);
    } else {
        // Qui choisit son encodage garde son échelle. Certains formats ne la notent pas, et ffmpeg la
        // resserrerait si l'on ne disait rien.
        if full_range {
            args.words("-color_range pc");
        }
        args.0.extend(mended(&cli.encoding));
    }
    args.0.push(cli.output.clone().into());
    if from_file {
        args.whole_clock("1");
    }
    args.0
}

/// Les options telles qu'on les a tapées. Après « -- », PowerShell 5 coupe « -c:v » en « -c: » et « v » ; comme
/// aucune option de ffmpeg ne finit par deux points, on peut recoller les morceaux sans se tromper.
fn mended(options: &[OsString]) -> Vec<OsString> {
    let mut words: Vec<OsString> = vec![];
    for option in options {
        match words.last_mut().filter(|word| word.to_str().is_some_and(|w| w.starts_with('-') && w.ends_with(':'))) {
            Some(cut) => cut.push(option),
            None => words.push(option.clone()),
        }
    }
    words
}

/// Les mots d'une commande.
struct Args(Vec<OsString>);

impl Args {
    fn new(words: &str) -> Args {
        let mut args = Args(vec![]);
        args.words(words);
        args
    }

    fn words(&mut self, words: &str) {
        self.0.extend(words.split(' ').map(OsString::from));
    }

    fn option(&mut self, name: &str, value: impl Into<OsString>) {
        self.0.extend([name.into(), value.into()]);
    }

    /// Fait partir le temps du début du fichier, celui de l'entrée `n`. Dans les formats des DVD et des
    /// caméscopes HD, l'image et le son ne commencent pas au même instant, et ffmpeg compte le temps depuis
    /// le premier des flux qu'on lui demande. Or l'un des deux n'aurait à lire que l'image, l'autre que le
    /// son : chacun aurait son propre zéro, et le décalage serait perdu. On leur demande donc à tous deux
    /// tous les flux, dans une seconde sortie qui dure de zéro à zéro et ne va nulle part.
    fn whole_clock(&mut self, n: &str) {
        self.words(&format!("-map {n}:v -map {n}:a? -c copy -ss 0 -t 0 -f null -"));
    }

    /// Un instant ou une durée, s'il y en a.
    fn time(&mut self, name: &str, seconds: Option<f64>) {
        if let Some(seconds) = seconds {
            self.option(name, seconds.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    /// Les deux commandes que ffmpeg reçoit, l'une pour lire, l'autre pour écrire, pour une vidéo dont voici
    /// l'en-tête.
    fn commands(words: &str, header: &str) -> [String; 2] {
        let cli = Cli::parse_from(words.split(' '));
        let header = Header::parse(header).unwrap();
        let line = |args: Vec<OsString>| args.join(" ".as_ref()).into_string().unwrap();
        [line(reading(&cli)), line(writing(&cli, &header, &header))]
    }

    #[test]
    fn one_ffmpeg_reads_and_the_other_writes() {
        let given = commands("qtgmc video.mpg video-50p.mp4 TFF=True", "YUV4MPEG2 W720 H576 F25:1 It C420mpeg2");
        assert_eq!(
            given,
            [
                format!(
                    "-v error -nostdin -i video.mpg -vf format={PIXELS} -strict -1 -f yuv4mpegpipe - \
                     -map 0:v -map 0:a? -c copy -ss 0 -t 0 -f null -"
                ),
                "-v error -stats -f yuv4mpegpipe -i - -i video.mpg -map 0:v -map 1:a? -map_metadata 1 \
                 -c:v libx264 -crf 18 -pix_fmt yuv420p -c:a aac video-50p.mp4 \
                 -map 1:v -map 1:a? -c copy -ss 0 -t 0 -f null -"
                    .into()
            ]
        );
    }

    /// Un extrait d'une capture dont la clarté va de 0 à 255, recadré, et enregistré autrement.
    #[test]
    fn options_go_where_ffmpeg_expects_them() {
        let words = "qtgmc a.avi b.mkv --vf crop=688:560:16:8 --ss 1:30 --t 10 -y -- -c:v ffv1 -c:a copy";
        let [reading, writing] = commands(words, "YUV4MPEG2 W688 H560 F25:1 It C422 XCOLORRANGE=FULL");
        assert!(reading.contains(" -ss 85 -i a.avi -vf crop=688:560:16:8,format="), "{reading}");
        assert!(reading.contains(" -ss 5 -t 10 -strict -1 -f yuv4mpegpipe - "), "{reading}");
        assert!(writing.contains(" -y -f yuv4mpegpipe -i - -ss 90 -t 10 -i a.avi "), "{writing}");
        assert!(writing.contains(" -color_range pc -c:v ffv1 -c:a copy b.mkv "), "{writing}");
        assert!(!writing.contains("libx264"), "{writing}");
        let [_, writing] = commands("qtgmc a.avi b.mp4", "YUV4MPEG2 W688 H560 F25:1 It C422 XCOLORRANGE=FULL");
        assert!(writing.contains(" -vf scale=out_range=tv -c:v libx264 "), "{writing}");
        // Trop près du début pour partir cinq secondes plus tôt.
        let [reading, _] = commands("qtgmc a.avi b.mkv --ss 2", "YUV4MPEG2 W688 H560 F25:1 It C422");
        assert!(reading.contains(" -ss 0 -i a.avi ") && reading.contains(" -ss 2 -strict"), "{reading}");
    }

    #[test]
    fn what_powershell_cut_is_mended() {
        let words = |line: &str| line.split(' ').map(OsString::from).collect::<Vec<_>>();
        assert_eq!(mended(&words("-c: v ffv1 -g 1 -c: a copy")), words("-c:v ffv1 -g 1 -c:a copy"));
        assert_eq!(mended(&words("-c:v ffv1 -metadata title=a: -an")), words("-c:v ffv1 -metadata title=a: -an"));
    }

    /// Le son s'arrête avec les images. S'il n'y a que des images, on ne cherche pas de son.
    #[test]
    fn sound_follows_the_pictures() {
        let header = "YUV4MPEG2 W720 H480 F30000:1001 Ib C422";
        let [reading, writing] = commands("qtgmc a.avi b.mp4 --frames 30", header);
        assert!(reading.contains(" -frames:v 30 "), "{reading}");
        assert!(writing.contains(" -t 1.001 -i a.avi "), "{writing}");
        let [_, writing] = commands("qtgmc - b.mp4", header);
        assert_eq!(writing, format!("-v error -stats -f yuv4mpegpipe -i - {ENCODING} b.mp4"));
    }
}
