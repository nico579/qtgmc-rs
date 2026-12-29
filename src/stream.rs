//! Traiter un flux, celui de l'entrée standard : on ne peut ni revenir en arrière, ni savoir d'avance
//! combien d'images il donnera.
//!
//! Or QTGMC regarde autour de chaque image, avant et après. On garde donc une fenêtre d'images, qui
//! avance avec le calcul : une image n'est lancée qu'une fois lues les `margin` suivantes, et l'on
//! oublie celles que plus personne ne demandera.
//!
//! Reste la fin. Pour savoir que faire au bord, une chaîne de filtres doit connaître la longueur de
//! son entrée. On en construit donc deux, l'une après l'autre :
//!
//! ```text
//! le flux    |--------------------------------------------|
//! le corps   |=============================| . . marge . .|
//! la fin                    |. . marge . . |==============|
//! ```
//!
//! La chaîne du corps croit son entrée sans fin. Comme elle ne calcule que des images dont tout le
//! voisinage est lu, elle ne peut s'apercevoir de rien. Quand le flux s'arrête, une seconde chaîne
//! prend les images qui restent, avec devant elles celles de leur voisinage, et leur vraie fin
//! derrière. Si la marge est assez grande, on obtient exactement les images du fichier entier.

use crate::clip::{Clip, Format, Source, render_jobs};
use crate::pixel::Pixel;
use crate::plane::Frame;
use crate::y4m::Reader;
use std::collections::VecDeque;
use std::io::BufRead;
use std::iter;
use std::ops::Range;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;

/// Jusqu'où QTGMC regarde autour d'une image : à trois images de distance avec les réglages de Slower,
/// à huit avec les plus lourds et le débruitage. La marge en est le double, par prudence : quelques
/// images de plus en mémoire ne coûtent rien.
const MARGIN: usize = 16;

/// La même, pour une source progressive. Le calcul va alors à la cadence de l'entrée, et le même
/// voisinage, compté en images de sortie, couvre deux fois plus d'images d'entrée.
const MARGIN_PROGRESSIVE: usize = 32;

/// La marge qui convient à `input_type`.
pub fn margin(input_type: i64) -> usize {
    if input_type >= 1 { MARGIN_PROGRESSIVE } else { MARGIN }
}

pub struct Options {
    /// Combien d'images lire au-delà de celle qu'on lance.
    pub margin: usize,
    /// Ne lire que les premières images.
    pub limit: Option<usize>,
    /// Combien d'images calculer à la fois.
    pub requests: usize,
}

/// Lit `reader` jusqu'au bout, et rend le nombre d'images écrites. `build` construit la chaîne sur un
/// clip d'entrée ; `sink` reçoit les images dans l'ordre, avec le clip qui les a calculées.
///
/// Un fil lit l'entrée pendant que les autres calculent, si bien que le programme d'amont ne nous
/// attend pas.
pub fn process<P: Pixel, R: BufRead + Send>(
    reader: Reader<R>,
    options: &Options,
    build: impl Fn(&Clip<P>) -> Result<Clip<P>, String>,
    mut sink: impl FnMut(&Clip<P>, &Frame<P>) -> Result<(), String>,
) -> Result<usize, String> {
    let (format, fps) = (reader.header.format, reader.header.fps);
    let (margin, requests) = (options.margin, options.requests.max(1));
    let limit = options.limit.unwrap_or(usize::MAX);
    thread::scope(|scope| {
        let (to, input) = sync_channel(margin.max(8));
        scope.spawn(move || read_ahead(reader, limit, &to));
        // Derrière l'image qu'on lance, il y a celles qu'on calcule encore, deux fois `requests` au plus,
        // et leur voisinage.
        let keep = 2 * requests + margin + 2;
        let window = Arc::new(Window::default());
        let mut feed = Feed { input, window, format, fps, margin, keep, build, read: 0, launched: 0, body: None };
        // `jobs` emporte `feed`, et le bout du canal avec lui. Si le calcul s'arrête en route, le fil
        // qui lit trouve alors le canal fermé, et s'arrête aussi.
        let jobs = iter::from_fn(move || feed.next().transpose()).flat_map(|next| match next {
            Ok((clip, frames)) => frames.map(|n| Ok((clip.clone(), n))).collect(),
            Err(e) => vec![Err(e)],
        });
        let mut written = 0;
        render_jobs(jobs, requests, |clip, frame| {
            written += 1;
            sink(clip, frame)
        })?;
        Ok(written)
    })
}

/// Le fil qui lit : il passe les images une à une, jusqu'à `limit`, à la fin du flux ou à une erreur.
/// Le canal n'en garde que quelques-unes, ce qui règle son avance.
fn read_ahead<P: Pixel, R: BufRead>(
    mut reader: Reader<R>,
    limit: usize,
    to: &SyncSender<Result<Frame<P>, String>>,
) {
    for _ in 0..limit {
        let frame = reader.read_frame().map_err(|e| format!("reading: {e}")).transpose();
        let Some(frame) = frame else { return };
        let failed = frame.is_err();
        if to.send(frame).is_err() || failed {
            return;
        }
    }
}

/// Les images lues et encore utiles.
#[derive(Default)]
struct Window<P>(Mutex<Kept<P>>);

#[derive(Default)]
struct Kept<P> {
    /// Le rang de la première.
    first: usize,
    frames: VecDeque<Arc<Frame<P>>>,
}

impl<P: Pixel> Window<P> {
    fn push(&self, frame: Frame<P>) {
        self.0.lock().unwrap().frames.push_back(Arc::new(frame));
    }

    /// Oublie les images d'avant `n`.
    fn forget_before(&self, n: usize) {
        let mut kept = self.0.lock().unwrap();
        while kept.first < n && kept.frames.pop_front().is_some() {
            kept.first += 1;
        }
    }

    fn range(&self, range: Range<usize>) -> Vec<Arc<Frame<P>>> {
        let kept = self.0.lock().unwrap();
        range.map(|n| kept.frames[n - kept.first].clone()).collect()
    }
}

/// La longueur qu'annonce l'entrée du corps : aucune image n'en approchera la fin. En 32 bits, où un rang ne peut aller
/// si loin, elle laisse encore passer quatre mois de film.
const ENDLESS: usize = 1 << if usize::BITS == 64 { 40 } else { 28 };

impl<P: Pixel> Source<Frame<P>> for Window<P> {
    fn len(&self) -> usize {
        ENDLESS
    }

    fn get(&self, n: usize) -> Arc<Frame<P>> {
        let (first, count, frame) = {
            let kept = self.0.lock().unwrap();
            let frame = n.checked_sub(kept.first).and_then(|i| kept.frames.get(i)).cloned();
            (kept.first, kept.frames.len(), frame)
        };
        // La chaîne regarde plus loin que la marge : c'est un bogue, que l'essai des marges doit
        // prévenir.
        frame.unwrap_or_else(|| panic!("image {n} hors de la fenêtre {first}..{} : marge trop courte", first + count))
    }
}

/// Des images à calculer : leur clip, et leurs rangs.
type Batch<P> = (Clip<P>, Range<usize>);

/// Ce qu'on a lu du flux, et ce qu'on en a lancé.
struct Feed<P: Pixel, B> {
    input: Receiver<Result<Frame<P>, String>>,
    window: Arc<Window<P>>,
    format: Format,
    fps: (u64, u64),
    margin: usize,
    /// Combien d'images garder derrière celle qu'on lance.
    keep: usize,
    build: B,
    /// Combien d'images d'entrée sont lues, et pour combien les images de sortie sont lancées.
    read: usize,
    launched: usize,
    /// La chaîne du corps, construite à la première image, et combien d'images elle rend pour une.
    body: Option<(Clip<P>, usize)>,
}

impl<P: Pixel, B: Fn(&Clip<P>) -> Result<Clip<P>, String>> Feed<P, B> {
    /// Les prochaines images à calculer, et leur clip ; rien quand elles sont toutes lancées.
    fn next(&mut self) -> Result<Option<Batch<P>>, String> {
        let n = self.launched;
        while self.read <= n + self.margin {
            // Le canal se ferme à la fin du flux.
            let Ok(frame) = self.input.recv() else { return self.tail() };
            self.window.push(frame?);
            self.read += 1;
        }
        let (clip, rate) = match self.body.take() {
            Some(body) => body,
            None => self.start_body()?,
        };
        self.body = Some((clip.clone(), rate));
        self.launched += 1;
        self.window.forget_before(self.launched.saturating_sub(self.keep));
        Ok(Some((clip, n * rate..(n + 1) * rate)))
    }

    fn start_body(&self) -> Result<(Clip<P>, usize), String> {
        let input = Clip { fmt: self.format, fps: self.fps, node: self.window.clone() };
        let out = (self.build)(&input)?;
        let rate = out.len() / ENDLESS;
        if rate == 0 || out.len() != rate * ENDLESS {
            return Err(uneven(&out, &input));
        }
        Ok((out, rate))
    }

    /// Toutes les images qui restent, quand le flux est fini.
    fn tail(&mut self) -> Result<Option<Batch<P>>, String> {
        // Le corps rend sa mémoire dès que ses dernières images sont remises.
        self.body = None;
        let n = self.launched;
        if n == self.read {
            return Ok(None);
        }
        self.launched = self.read;
        // On part d'une image paire, car des filtres vont par deux images.
        let from = n.saturating_sub(self.margin) & !1;
        let input = Clip::from_shared(self.format, self.fps, self.window.range(from..self.read));
        let out = (self.build)(&input)?;
        // Deux images pour une, ou une seule, et parfois une de plus à la fin : havsfunc la rend quand
        // InputType vaut 2 ou 3, que le nombre d'images est impair et que ProgSADMask est nul.
        let rate = out.len() / input.len();
        if rate == 0 || out.len() - rate * input.len() > 1 {
            return Err(uneven(&out, &input));
        }
        let frames = (n - from) * rate..out.len();
        Ok(Some((out, frames)))
    }
}

fn uneven<P: Pixel>(out: &Clip<P>, input: &Clip<P>) -> String {
    format!("{} frames out for {} frames in: not a whole ratio", out.len(), input.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qtgmc::Params;
    use crate::test_film::{FILM, film, qtgmc, settings, whole};
    use crate::y4m::{Header, Writer};
    use std::collections::BTreeSet;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    fn y4m(frames: &[Frame]) -> Vec<u8> {
        let header = Header::parse("YUV4MPEG2 W96 H64 F25:1 It C422").unwrap();
        let mut bytes = Vec::new();
        let mut writer = Writer::new(&mut bytes, &header).unwrap();
        frames.iter().for_each(|frame| writer.write_frame(frame).unwrap());
        bytes
    }

    /// Ce que rend `process`, la chaîne étant réduite à rien : son verdict, et combien d'images il a
    /// remises.
    fn copy(bytes: &[u8], options: &Options) -> (Result<usize, String>, usize) {
        let mut received = 0;
        let result = process(Reader::new(bytes).unwrap(), options, |clip: &Clip| Ok(clip.clone()), |_, _| {
            received += 1;
            Ok(())
        });
        (result, received)
    }

    fn streamed(frames: &[Frame], p: &Params, margin: usize) -> Vec<Frame> {
        let bytes = y4m(frames);
        let options = Options { margin, limit: None, requests: 4 };
        let mut out = Vec::new();
        process(Reader::new(&bytes[..]).unwrap(), &options, qtgmc(p), |_, frame| {
            out.push(frame.clone());
            Ok(())
        })
        .unwrap();
        out
    }

    fn assert_same(one: &[Frame], other: &[Frame]) {
        assert_eq!(one.len(), other.len());
        let differing: Vec<usize> = (0..one.len()).filter(|&n| one[n] != other[n]).collect();
        assert!(differing.is_empty(), "images différentes : {differing:?}");
    }

    /// Avec une marge de quatre images, quand Slower n'en regarde que trois, on retrouve celles du
    /// fichier entier, changement de plan compris : vingt-quatre viennent du corps, quatre de la fin.
    /// Sans marge, le corps demande des images qu'on n'a pas : l'essai sait échouer.
    #[test]
    fn a_stream_gives_the_frames_of_the_file() {
        let (film, p) = (film(28), settings(&[]));
        assert_same(&whole(&film, &p), &streamed(&film, &p, 4));
        let without = catch_unwind(AssertUnwindSafe(|| streamed(&film, &p, 0)));
        assert!(without.is_err(), "sans marge, le corps devrait sortir de la fenêtre");
    }

    /// Avec InputType 2, sans ProgSADMask et sur un nombre impair d'images, havsfunc rend une image de
    /// plus qu'il n'en reçoit : le flux aussi.
    #[test]
    fn so_does_an_odd_progressive_film() {
        let (film, p) = (film(61), settings(&[("InputType", "2"), ("ProgSADMask", "0")]));
        let expected = whole(&film, &p);
        assert_eq!(expected.len(), 62);
        assert_same(&expected, &streamed(&film, &p, margin(2)));
    }

    /// Un flux plus court que la marge n'a pas de corps.
    #[test]
    fn so_does_a_film_shorter_than_the_margin() {
        let (film, p) = (film(5), settings(&[]));
        assert_same(&whole(&film, &p), &streamed(&film, &p, 6));
    }

    #[test]
    fn the_limit_stops_the_reading() {
        let options = Options { margin: 2, limit: Some(5), requests: 1 };
        assert_eq!(copy(&y4m(&film(12)), &options), (Ok(5), 5));
    }

    /// Un flux coupé au milieu de sa dernière image : l'erreur vient après les images qui la précèdent
    /// de plus que la marge.
    #[test]
    fn a_truncated_stream_is_an_error() {
        let mut bytes = y4m(&film(12));
        bytes.truncate(bytes.len() - 100);
        let (result, received) = copy(&bytes, &Options { margin: 2, limit: None, requests: 2 });
        assert!(result.unwrap_err().starts_with("reading"));
        assert_eq!(received, 9);
    }

    /// Quand la sortie échoue, le fil qui lit, arrêté devant un canal plein, ne bloque pas le
    /// programme.
    #[test]
    fn a_failing_output_stops_the_reading() {
        let bytes = y4m(&film(40));
        let options = Options { margin: 2, limit: None, requests: 2 };
        let closed = |_: &Clip, _: &Frame| Err("sortie fermée".to_string());
        let result = process(Reader::new(&bytes[..]).unwrap(), &options, |clip| Ok(clip.clone()), closed);
        assert_eq!(result, Err("sortie fermée".into()));
    }

    /// Une entrée qui note les images qu'on lui demande. Elles sont unies : aucune ne passe pour un
    /// changement de plan, où la chaîne regarderait moins loin.
    #[derive(Default)]
    struct Watched(Mutex<BTreeSet<usize>>);

    impl Source<Frame> for Watched {
        fn len(&self) -> usize {
            128
        }

        fn get(&self, n: usize) -> Arc<Frame> {
            self.0.lock().unwrap().insert(n);
            Arc::new(FILM.blank(128))
        }
    }

    /// Combien d'images séparent, au plus, une image d'entrée de celles dont dépend sa sortie.
    fn radius(p: &Params) -> usize {
        let watched = Arc::new(Watched::default());
        let out = qtgmc(p)(&Clip { fmt: FILM, fps: (25, 1), node: watched.clone() }).unwrap();
        let (middle, rate) = (watched.len() / 2, out.len() / watched.len());
        (middle * rate..(middle + 1) * rate).for_each(|n| drop(out.get(n)));
        let seen = watched.0.lock().unwrap();
        seen.iter().map(|n| n.abs_diff(middle)).max().unwrap()
    }

    /// La marge est le double de ce que demandent les réglages les plus lourds, débruitage compris.
    #[test]
    fn the_margin_is_twice_what_is_needed() {
        let heavy = [
            ("TR0", "2"),
            ("TR1", "2"),
            ("TR2", "3"),
            ("SLMode", "2"),
            ("SLRad", "3"),
            ("Lossless", "2"),
            ("SourceMatch", "3"),
            ("MatchTR2", "2"),
            ("ShutterBlur", "3"),
            ("ShutterAngleOut", "360"),
            ("NoiseProcess", "1"),
            ("NoiseTR", "2"),
            ("DenoiseMC", "True"),
            ("StabilizeNoise", "True"),
        ];
        // QTGMC refuse Lossless quand InputType vaut 1.
        let kinds: [(i64, &[_], usize, usize); 3] = [
            (0, &[], 3, 8),
            (1, &[("InputType", "1"), ("Lossless", "0")], 5, 15),
            (2, &[("InputType", "2")], 6, 16),
        ];
        for (input_type, kind, slower, most) in kinds {
            assert_eq!(radius(&settings(kind)), slower, "InputType {input_type}, Slower");
            assert_eq!(radius(&settings(&[&heavy, kind].concat())), most, "InputType {input_type}");
            assert!(margin(input_type) >= 2 * most, "InputType {input_type} : marge trop courte");
        }
    }
}
