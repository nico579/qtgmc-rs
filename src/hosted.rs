//! QTGMC chez un hôte : un logiciel de montage, AviSynth ou VapourSynth.
//!
//! Le programme `qtgmc` mène son film lui-même, du début à la fin. Chez un hôte, les rôles s'inversent :
//! c'est lui qui demande une image, puis une autre, dans l'ordre qui lui plaît, et parfois de plusieurs
//! fils à la fois. C'est à lui aussi qu'il faut demander celles de la source, au moment et dans le fil où
//! il veut bien les donner. [`Hosted`] se tient entre les deux :
//!
//! - il dit d'avance quelles images de la source il lui faudra ([`Hosted::plan`]), car VapourSynth et les
//!   logiciels de montage ne les donnent qu'à cette condition ;
//! - quand les demandes se suivent, il prend de l'avance ([`Hosted::render`]) : une image se calcule tout
//!   entière sur un seul cœur, et un hôte qui les demande une par une laisserait dormir les autres ;
//! - quand la mémoire manque, il en prend moins, et recommence.
//!
//! Les images sont celles du programme, à l'octet près, quel que soit l'ordre des demandes.

mod flight;

use crate::clip::{Clip, Format, Source, affordable_requests, keeping, scale_fps, usual_requests};
use crate::pixel::Pixel;
use crate::plane::Frame;
use crate::pool::NO_ROOM;
use crate::qtgmc::{Graph, Inject, Params, assemble, rehearsal, resolve};
use crate::stream;
use flight::{Flight, Limits, Turns, batch};
use std::any::Any;
use std::collections::BTreeMap;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::Duration;

/// La chaîne de QTGMC, posée sur les images d'un hôte.
pub struct Hosted<P: Pixel = u8> {
    /// Les passages du film où l'hôte attend une image, et le dernier où il en a demandé une.
    passages: Mutex<Vec<Arc<Passage<P>>>>,
    /// De quoi monter la chaîne.
    build: Box<Builder<P>>,
    shelf: Arc<Shelf<P>>,
    reach: Reach,
    turns: Arc<Turns>,
}

/// La chaîne, dont les étapes liront ici sur combien d'images s'étalent celles en cours.
type Builder<P> = dyn Fn(&Arc<AtomicUsize>) -> Result<Clip<P>, String> + Send + Sync;

/// Combien il en vit. Un montage passe d'un clip à l'autre, et un fondu en montre deux à la fois : ils se partagent
/// la même part de la mémoire.
static LIVING: AtomicUsize = AtomicUsize::new(0);

/// Un passage du film, et la chaîne qui le calcule.
struct Passage<P> {
    chain: Mutex<Arc<Chain<P>>>,
    flight: Flight,
}

impl<P: Pixel> Passage<P> {
    fn open(build: &Builder<P>) -> Result<Self, String> {
        let flight = Flight::new();
        Ok(Passage { chain: Mutex::new(Arc::new(Chain::new(build, &flight)?)), flight })
    }

    fn chain(&self) -> Arc<Chain<P>> {
        lock(&self.chain).clone()
    }
}

/// La chaîne montée.
struct Chain<P> {
    out: Clip<P>,
    /// La mémoire a-t-elle manqué à une image lancée d'avance ?
    short: AtomicBool,
}

impl<P: Pixel> Chain<P> {
    /// Celle que monte `build`. Les images calculées d'avance attendent ici que l'hôte les demande, et les dernières
    /// rendues, qu'il les redemande.
    fn new(build: &Builder<P>, flight: &Flight) -> Result<Self, String> {
        let out = build(flight.span())?;
        let rendered = out.clone();
        let node = keeping(NEAR, flight.span(), out.len(), move |n| Frame::clone(&rendered.get(n)));
        Ok(Chain { out: Clip { node, ..out }, short: AtomicBool::new(false) })
    }
}

/// Ce qu'il faut pour rendre une image : les images de la source à réunir, et celles qu'on lancera d'avance. Jusqu'à ce
/// qu'on l'oublie, la chaîne garde de quoi le tenir.
pub struct Plan<P: Pixel = u8> {
    n: usize,
    passage: Arc<Passage<P>>,
    launch: Vec<usize>,
    pub sources: Range<usize>,
}

impl<P: Pixel> Plan<P> {
    /// Où en est cette image, pour qui règle les tours.
    fn place(&self) -> (usize, usize) {
        (Arc::as_ptr(&self.passage).addr(), self.n)
    }
}

impl<P: Pixel> Drop for Plan<P> {
    fn drop(&mut self) {
        self.passage.flight.done(self.n);
    }
}

impl<P: Pixel> Hosted<P> {
    /// La chaîne que règle `p`, sur une source de `len` images.
    pub fn new(format: Format, fps: (u64, u64), len: usize, p: &Params) -> Result<Self, String> {
        if len == 0 {
            return Err("the clip has no frames".into());
        }
        if p.edi_ext.is_some() {
            return Err("EdiExt names a file, and works only with the qtgmc program".into());
        }
        let shelf = Arc::new(Shelf { format, len, frames: Mutex::default() });
        let source = Clip { fmt: format, fps, node: shelf.clone() };
        let (inject, settings) = (Inject::default(), resolve(p)?);
        // Une seule répétition : la chaîne qu'on remonte quand la mémoire manque a les mêmes habitudes.
        let uses = rehearsal::uses(format, &inject, &settings);
        let build = move |span: &Arc<AtomicUsize>| {
            uses.told_to(span, || assemble(&source, &inject, &mut Graph::new(settings.clone())))
        };
        Self::built_by(Box::new(build), shelf, Reach::measure(format, len, p)?)
    }

    fn built_by(build: Box<Builder<P>>, shelf: Arc<Shelf<P>>, reach: Reach) -> Result<Self, String> {
        let limits = reach.limits(&shelf.format, LIVING.load(Ordering::Relaxed) + 1);
        let passages = Mutex::new(vec![Arc::new(Passage::open(&*build)?)]);
        LIVING.fetch_add(1, Ordering::Relaxed);
        Ok(Hosted { passages, build, shelf, turns: Arc::new(Turns::new(limits, reach.apart())), reach })
    }

    /// La forme, la cadence et la longueur de ce que rend la chaîne. À ne pas garder : tant que ce clip vit, la
    /// chaîne vit aussi, et sa mémoire avec elle.
    pub fn clip(&self) -> Clip<P> {
        lock(&self.passages)[0].chain().out.clone()
    }

    /// La même chaîne, chez un hôte qui ne donne pas plus de `most` images à la fois : elle prend moins d'avance, s'il
    /// le faut.
    pub fn fed_by(self, most: usize) -> Result<Self, String> {
        let Reach { mul, div, before, after, .. } = self.reach;
        let least = before + 1 + after;
        let spare = most.checked_sub(least);
        let spare = spare.ok_or_else(|| format!("these settings need {least} source frames at a time, not {most}"))?;
        self.turns.restrict(self.turns.limits().ahead.min(spare * div / mul));
        Ok(self)
    }

    /// Les images de la source que peut réclamer l'image `n`, avance comprise. C'est ce que demande un hôte qui veut
    /// tout savoir avant qu'on commence.
    pub fn window(&self, n: usize) -> Range<usize> {
        let len = self.clip().len();
        let n = n.min(len - 1);
        self.reach.sources(n..(n + 1 + self.turns.limits().ahead).min(len))
    }

    /// L'image de la source dont vient l'image `n`, celle dont elle hérite les propriétés.
    pub fn origin(&self, n: usize) -> usize {
        self.reach.middle(n)
    }

    /// L'image `n` de la source, telle qu'on l'a reçue, si on l'a encore en main.
    pub fn held(&self, n: usize) -> Option<Arc<Frame<P>>> {
        lock(&self.shelf.frames).get(&n).cloned()
    }

    /// En est-on à peu près à l'image `n` ? On a en main des images dont elle dépend, elle ou une de celles qu'on
    /// calculerait en même temps : un hôte qui lance dix images à la fois commence volontiers par la dernière.
    pub fn is_near(&self, n: usize) -> bool {
        let about = self.turns.limits().ahead.max(NEAR);
        lock(&self.shelf.frames).range(self.reach.sources(n.saturating_sub(about)..n + 1 + about)).next().is_some()
    }

    /// Combien de temps dure une image rendue, quand celle dont elle vient durait `origin` : une fraction de seconde.
    pub fn duration(&self, origin: (u64, u64)) -> (u64, u64) {
        scale_fps(origin, self.reach.mul as u64, self.reach.div as u64)
    }

    /// Ce que demande l'image `n`. L'hôte réunit `sources`, puis appelle [`render`](Self::render).
    pub fn plan(&self, n: usize) -> Plan<P> {
        let len = self.clip().len();
        let n = n.min(len - 1);
        let passage = self.passage_of(n);
        let launch = passage.flight.ask(n, self.turns.limits().ahead, len);
        let sources = self.reach.sources(n..launch.last().unwrap_or(&n) + 1);
        Plan { n, passage, launch, sources }
    }

    /// Le passage où se trouve l'image `n` : celui dont elle touche les images.
    ///
    /// S'il n'y en a pas, l'hôte a sauté. Il quitte celui où plus rien n'est attendu, et l'on n'y calculera plus rien
    /// d'avance. Mais si d'autres de ses fils attendent encore, il lui faut une chaîne neuve : dans la même, ces images
    /// se feraient oublier l'une à l'autre ce qu'elles ont encore à lire.
    fn passage_of(&self, n: usize) -> Arc<Passage<P>> {
        let mut passages = lock(&self.passages);
        let (apart, limits) = (self.reach.apart(), self.turns.limits());
        // Un hôte qui lance dix images à la fois commence par n'importe laquelle : on compte large.
        let near = passages.iter().position(|passage| passage.flight.touches(n, apart + 2 * limits.ahead));
        // En attendant son tour, une chaîne qui a déjà servi tient encore beaucoup de mémoire.
        let roomy = limits.purse >= apart * (passages.len() - 1);
        let left = passages.iter().position(|passage| roomy && !passage.flight.is_awaited());
        let passage = match near.or(left) {
            Some(i) => passages.remove(i),
            None => Passage::open(&*self.build).map_or_else(|_| passages[0].clone(), Arc::new),
        };
        if near.is_none() {
            passage.flight.restart(n);
        }
        passages.retain(|other| {
            let awaited = other.flight.is_awaited();
            if !awaited {
                other.flight.give_up();
            }
            awaited
        });
        passages.push(passage.clone());
        passage
    }

    /// L'image promise par `plan`. `fetch` donne celles de la source, d'après leur rang ; on ne lui demande que
    /// celles de `plan.sources`, une fois chacune, et seulement celles qu'on n'a pas déjà.
    pub fn render(
        &self,
        plan: &Plan<P>,
        mut fetch: impl FnMut(usize) -> Result<Frame<P>, String>,
    ) -> Result<Arc<Frame<P>>, String> {
        let mut loan = self.lend(plan.sources.clone());
        let own = self.reach.sources(plan.n..plan.n + 1);
        for n in plan.sources.clone() {
            let fetched = self.insist(plan, || {
                // Si l'on vient de renoncer à l'avance, il ne faut plus que celles de cette image.
                let useful = own.contains(&n) || plan.passage.flight.is_due(&plan.launch);
                (useful && loan.get(n).is_none()).then(|| fetch(n))
            })?;
            if let Some(frame) = fetched {
                loan.bring(n, frame?)?;
            }
        }
        self.compute(plan, loan)
    }

    /// Celles des images `sources` qu'on a déjà, retenues le temps d'un calcul. Aux autres, il faudra pourvoir.
    pub fn lend(&self, sources: Range<usize>) -> Loan<P> {
        let needed = |(first, last): (usize, usize)| self.reach.sources(first..last + 1);
        let near = lock(&self.passages).iter().map(|passage| needed(passage.flight.ends())).collect();
        self.shelf.lend(sources, near)
    }

    /// L'image promise par `plan`, une fois réunies toutes celles dont elle a besoin.
    pub fn compute(&self, plan: &Plan<P>, loan: Loan<P>) -> Result<Arc<Frame<P>>, String> {
        // Jusqu'au bout, l'étagère garde les images de ce prêt.
        let loan = Arc::new(loan);
        self.launch(plan, &loan);
        // Si l'avance l'a déjà calculée, elle est là ; si elle s'en occupe, on l'attend ; sinon, c'est à nous.
        self.insist(plan, || {
            let reach = self.turns.limits().ahead * plan.passage.flight.step();
            let _turn = self.turns.wait(plan.place(), reach);
            plan.passage.chain().out.get(plan.n)
        })
    }

    /// Ce que rend `work`, qu'on fait pour l'image de `plan`.
    ///
    /// Si la mémoire manque, à lui ou à une image lancée d'avance, on recommence avec une chaîne neuve et moitié moins
    /// d'avance, jusqu'à se trouver seul. Une image refaite est la même, à l'octet près : l'hôte ne s'en aperçoit qu'au
    /// temps qu'elle prend.
    fn insist<T>(&self, plan: &Plan<P>, mut work: impl FnMut() -> T) -> Result<T, String> {
        loop {
            let (alone, chain) = (self.turns.limits().ahead == 0, Arc::downgrade(&plan.passage.chain()));
            let done = catch_unwind(AssertUnwindSafe(&mut work));
            let short = match &done {
                Ok(_) => chain.upgrade().is_some_and(|chain| chain.short.load(Ordering::Relaxed)),
                Err(panic) => ran_short(&**panic),
            };
            if !short || alone || !self.lighten(plan, &chain) || done.is_ok() {
                return done.map_err(|panic| format!("frame {}: {}", plan.n, reason(&*panic)));
            }
        }
    }

    /// Lance les images d'avance qu'annonce `plan`.
    fn launch(&self, plan: &Plan<P>, loan: &Arc<Loan<P>>) {
        for batch in plan.launch.chunks(batch(self.turns.limits().ahead)) {
            let (batch, loan, turns) = (batch.to_vec(), loan.clone(), self.turns.clone());
            let (passage, here) = (plan.passage.clone(), plan.place().0);
            rayon::spawn(move || {
                for n in batch {
                    let done = passage.flight.early(n, || {
                        let (_turn, chain) = (turns.join((here, n)), passage.chain());
                        // Une panique attendra : si l'hôte demande cette image, elle se reproduira dans son fil.
                        let computed = catch_unwind(AssertUnwindSafe(|| chain.out.get(n)));
                        let short = computed.as_ref().is_err_and(|panic| ran_short(&**panic));
                        chain.short.fetch_or(short, Ordering::Relaxed);
                        computed.is_ok()
                    });
                    if done == Some(false) {
                        break;
                    }
                }
                drop(loan);
            });
        }
    }

    /// La mémoire a manqué avec la chaîne `short`. On en monte une autre, et l'on prend moitié moins d'avance. Rend
    /// `false` si c'est impossible.
    fn lighten(&self, plan: &Plan<P>, short: &Weak<Chain<P>>) -> bool {
        let mut chain = lock(&plan.passage.chain);
        // Un autre fil de l'hôte a pu s'en charger.
        if Arc::as_ptr(&chain) == short.as_ptr() {
            let Ok(lighter) = Chain::new(&*self.build, &plan.passage.flight) else { return false };
            *chain = Arc::new(lighter);
            self.turns.restrict(self.turns.limits().ahead / 2);
            plan.passage.flight.give_up();
        }
        drop(chain);
        // L'ancienne ne rend sa mémoire que lorsque tous ceux qui s'en servent ont fini. Il faut les attendre, sinon
        // elle manquerait encore.
        while short.strong_count() > 0 {
            thread::sleep(Duration::from_millis(1));
        }
        true
    }
}

impl<P: Pixel> Drop for Hosted<P> {
    /// Ce qu'on avait lancé d'avance ne servira plus.
    fn drop(&mut self) {
        LIVING.fetch_sub(1, Ordering::Relaxed);
        lock(&self.passages).iter().for_each(|passage| passage.flight.give_up());
    }
}

/// Combien d'images de la source un hôte aura au plus à donner pour en rendre une, avant et après celle dont elle
/// vient, avance comprise. Cela dépend des réglages et de la taille des images ; si on ne la connaît pas encore, zéro
/// convient, et c'est la réponse la plus large.
pub fn reach(format: Format, p: &Params) -> Result<(usize, usize), String> {
    let reach = Reach::measure(format, 1, p)?;
    Ok((reach.before, reach.after + (reach.limits(&format, 1).ahead * reach.mul).div_ceil(reach.div)))
}

/// Pourquoi un calcul s'est arrêté. Que la mémoire manque n'est pas une faute du programme ; toute autre panique en
/// est une.
pub fn reason(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    let text = text.or_else(|| panic.downcast_ref::<&str>().copied()).unwrap_or("unknown");
    if text == NO_ROOM { text.into() } else { format!("internal error: {text}") }
}

/// Un calcul s'est-il arrêté parce que la mémoire manquait ?
fn ran_short(panic: &(dyn Any + Send)) -> bool {
    panic.downcast_ref::<&str>() == Some(&NO_ROOM)
}

/// Un fil qui a paniqué ne laisse rien ici à moitié fait.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Quelles images de la source décident d'une image de sortie.
struct Reach {
    /// L'image `n` de la sortie vient de l'image `n * mul / div` de la source, et de ses voisines.
    mul: usize,
    div: usize,
    before: usize,
    after: usize,
    len: usize,
}

impl Reach {
    /// Une répétition le dit (`rehearsal`).
    fn measure(format: Format, len: usize, p: &Params) -> Result<Reach, String> {
        let s = resolve(p)?;
        let (mul, div) = (s.fps_divisor.max(1) as usize, if s.input_type == 0 { 2 } else { 1 });
        let reach = |before, after| Reach { mul, div, before, after, len };
        // Quatre images de suite : une trame de chaque parité, dans une image paire et dans une impaire.
        let (mut before, mut after) = (0, 0);
        let first = rehearsal::LEN / 2 * div / mul;
        for n in first..first + 4 {
            let Ok(asked) = rehearsal::reads(format, &s, n) else {
                // Des blocs trop grands pour ces images-là : on prend la marge des flux, le double de ce qu'il faut.
                let margin = stream::margin(s.input_type);
                return Ok(reach(margin, margin));
            };
            if let Some((least, most)) = asked {
                before = before.max((n * mul / div).saturating_sub(least));
                after = after.max(most.saturating_sub(n * mul / div));
            }
        }
        Ok(reach(before, after))
    }

    /// Combien d'images calculer ensemble, quand elles ont cette forme et que vivent `chains` chaînes. Elles ont à
    /// elles toutes le quart de la mémoire de la machine : la part que s'accorde aussi AviSynth+.
    fn limits(&self, format: &Format, chains: usize) -> Limits {
        let purse = affordable_requests(format, self.mul, 4 * chains as u64);
        Limits { ahead: purse.min(usual_requests()), purse }
    }

    /// À partir de quelle distance deux images n'ont plus rien de commun : aucune de la source ne sert aux deux.
    fn apart(&self) -> usize {
        ((self.before + self.after + 1) * self.div).div_ceil(self.mul)
    }

    /// L'image de la source dont vient l'image `n`. havsfunc en rend parfois une de plus qu'il n'en reçoit
    /// (InputType 2 et 3) : celle-là vient de la dernière.
    fn middle(&self, n: usize) -> usize {
        (n * self.mul / self.div).min(self.len - 1)
    }

    /// Ce qu'il faut réunir pour calculer les images `outputs`.
    fn sources(&self, outputs: Range<usize>) -> Range<usize> {
        let (from, to) = (self.middle(outputs.start), self.middle(outputs.end - 1));
        from.saturating_sub(self.before)..(to + self.after + 1).min(self.len)
    }
}

/// Les images de la source que l'on a en main : celles dont un calcul se sert, et celles de la dernière demande ou
/// presque, car la suivante en reprendra la plupart.
struct Shelf<P> {
    format: Format,
    len: usize,
    frames: Mutex<BTreeMap<usize, Arc<Frame<P>>>>,
}

/// De combien d'images on se souvient au-delà de ce qui est en cours : l'utilisateur revient volontiers un peu en
/// arrière, et une image finie pèse cent fois moins que ce dont elle vient.
const NEAR: usize = 8;

impl<P: Pixel> Shelf<P> {
    /// Les images de `range` que l'on a. On oublie celles qui sont loin de tout ce dont on se sert : de celles-ci, et
    /// de celles qu'il faut aux images en cours (`near`).
    fn lend(self: &Arc<Self>, range: Range<usize>, mut near: Vec<Range<usize>>) -> Loan<P> {
        let mut frames = lock(&self.frames);
        near.push(range.clone());
        let near = |n: usize| near.iter().any(|range| range.start <= n + NEAR && n < range.end + NEAR);
        // Une image dont on se sert quelque part a d'autres maîtres que l'étagère.
        frames.retain(|&n, frame| near(n) || Arc::strong_count(frame) > 1);
        let held = frames.range(range).map(|(n, frame)| (*n, frame.clone())).collect();
        Loan { shelf: self.clone(), frames: held }
    }
}

impl<P: Pixel> Source<Frame<P>> for Shelf<P> {
    fn len(&self) -> usize {
        self.len
    }

    fn get(&self, n: usize) -> Arc<Frame<P>> {
        let n = n.min(self.len - 1);
        let frame = lock(&self.frames).get(&n).cloned();
        // La chaîne regarde plus loin qu'on ne l'avait mesuré : c'est un bogue.
        frame.unwrap_or_else(|| panic!("source frame {n} was not planned"))
    }
}

/// Des images de la source, que l'étagère n'oubliera pas tant que vit ce prêt.
pub struct Loan<P = u8> {
    shelf: Arc<Shelf<P>>,
    frames: BTreeMap<usize, Arc<Frame<P>>>,
}

impl<P: Pixel> Loan<P> {
    pub fn get(&self, n: usize) -> Option<&Arc<Frame<P>>> {
        self.frames.get(&n)
    }

    /// Range l'image `n`, qui manquait. Si un autre fil l'a apportée entre-temps, on garde la sienne, et c'est elle
    /// qu'on rend.
    pub fn bring(&mut self, n: usize, frame: Frame<P>) -> Result<&Arc<Frame<P>>, String> {
        let sizes = frame.planes.iter().map(|plane| (plane.w, plane.h));
        if !sizes.eq((0..self.shelf.format.planes).map(|i| self.shelf.format.plane_dims(i))) {
            return Err(format!("source frame {n} is not the size of the clip"));
        }
        let kept = lock(&self.shelf.frames).entry(n).or_insert_with(|| Arc::new(frame)).clone();
        Ok(self.frames.entry(n).or_insert(kept))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_film::{FILM, film, qtgmc, settings, whole};
    use crate::test_util::Lcg;
    use std::panic::resume_unwind;

    /// Un hôte, qui ne donne que les images promises.
    fn ask(hosted: &Hosted, film: &[Frame], n: usize) -> Arc<Frame> {
        let plan = hosted.plan(n);
        let promised = plan.sources.clone();
        let fetch = |i: usize| {
            assert!(promised.contains(&i), "image {i}, hors de {promised:?}");
            Ok(film[i].clone())
        };
        hosted.render(&plan, fetch).unwrap()
    }

    fn hosted(film: &[Frame], given: &[(&str, &str)]) -> Hosted {
        Hosted::new(FILM, (25, 1), film.len(), &settings(given)).unwrap()
    }

    /// Le film dans l'ordre, à l'envers, au hasard, puis de quatre fils à la fois : ce sont toujours les images du
    /// programme. Les réglages n'ont ni la même cadence ni la même portée.
    #[test]
    fn a_host_gets_the_frames_of_the_file() {
        let film = film(28);
        let kinds: [&[(&str, &str)]; 4] = [
            &[],
            &[("Preset", "Faster"), ("FPSDivisor", "2")],
            &[("Preset", "Draft"), ("FPSDivisor", "3")],
            &[("InputType", "2"), ("ProgSADMask", "0")],
        ];
        for given in kinds {
            let expected = whole(&film, &settings(given));
            let same = |hosted: &Hosted, n: usize| {
                assert!(*ask(hosted, &film, n) == expected[n], "{given:?}, image {n}");
            };
            let count = expected.len();
            let in_order = hosted(&film, given);
            assert_eq!(in_order.clip().len(), count, "{given:?}");
            (0..count).for_each(|n| same(&in_order, n));
            (0..count).rev().for_each(|n| same(&in_order, n));
            let mut dice = Lcg(1);
            (0..count).for_each(|_| same(&in_order, dice.below(count as u64) as usize));
            let shared = hosted(&film, given);
            thread::scope(|threads| {
                for first in 0..4 {
                    let (shared, same) = (&shared, &same);
                    threads.spawn(move || (first..count).step_by(4).for_each(|n| same(shared, n)));
                }
            });
        }
    }

    /// Plus les images sont grandes, et plus il y a de chaînes, moins on prend d'avance ; mais toujours un peu.
    #[test]
    fn the_lead_is_cut_to_the_memory() {
        let reach_of_all = Reach::measure(FILM, 1, &settings(&[])).unwrap();
        let lead = |format: &Format, chains| reach_of_all.limits(format, chains).ahead;
        assert_eq!(lead(&FILM, 1), usual_requests());
        let vast = FILM.with_size(1 << 20, 1 << 20);
        assert_eq!(lead(&vast, 1), 1);
        let wide = FILM.with_size(3840, 2160);
        let leads: Vec<_> = (1..=64).map(|chains| lead(&wide, chains)).collect();
        assert!(leads.is_sorted_by(|a, b| a >= b) && leads[63] == 1, "{leads:?}");
        // L'hôte apprend donc qu'il aura moins d'images à préparer. Sans connaître leur taille, on lui en dit le plus.
        let after = |format| reach(format, &settings(&[])).unwrap().1;
        assert_eq!(after(FILM.with_size(0, 0)), after(FILM));
        assert!(after(vast) <= after(FILM));
        assert_eq!(after(vast), 4);
    }

    /// Slower lit trois images de part et d'autre, comme `stream` le sait déjà ; les réglages lourds, davantage.
    #[test]
    fn the_reach_is_what_the_chain_reads() {
        let reach = |given: &[(&str, &str)]| {
            let reach = Reach::measure(FILM, 1000, &settings(given)).unwrap();
            (reach.before, reach.after)
        };
        assert_eq!(reach(&[]), (3, 3));
        assert_eq!(reach(&[("InputType", "1")]), (5, 5));
        assert_eq!(reach(&[("Preset", "Draft")]), (1, 1));
        let heavy = [("TR2", "3"), ("SourceMatch", "3"), ("MatchTR2", "2"), ("NoiseProcess", "1"), ("NoiseTR", "2")];
        assert!(reach(&heavy).0 > 5);
    }

    /// Quand les demandes se suivent, les images d'après partent d'avance, et leurs sources avec. Un saut n'en
    /// lance aucune : on n'a pas payé pour un film que personne ne regarde.
    #[test]
    fn the_film_is_read_ahead_of_the_host() {
        let film = film(60);
        let hosted = hosted(&film, &[("Preset", "Draft")]);
        assert_eq!(hosted.plan(0).launch.len(), 0);
        let plan = hosted.plan(1);
        assert_eq!((plan.launch[0], plan.launch.len()), (2, hosted.turns.limits().ahead));
        assert!(plan.sources.end > (2 + hosted.turns.limits().ahead) / 2);
        assert_eq!(hosted.plan(80).launch.len(), 0);
        assert_eq!(hosted.plan(81).launch[0], 82);
        // Au bout du film, l'avance s'arrête avec lui.
        hosted.plan(118);
        assert_eq!(hosted.plan(119).launch.len(), 0);
    }

    /// VirtualDub n'apporte que trente-deux images à la fois, et l'avance se règle là-dessus. Au plus juste, il n'en
    /// reste rien, et les images sont les mêmes. En deçà, on dit combien il en faut.
    #[test]
    fn the_lead_shrinks_for_a_host_that_gives_few_frames() {
        let film = film(28);
        let expected = whole(&film, &settings(&[]));
        for most in [7, 8, 11, 32] {
            let fed = hosted(&film, &[]).fed_by(most).unwrap();
            for n in 0..expected.len() {
                let (window, plan) = (fed.window(n), fed.plan(n));
                assert!(window.len() <= most, "{window:?} pour l'image {n}, au lieu de {most} au plus");
                assert!(window.start <= plan.sources.start && plan.sources.end <= window.end);
                assert!(*fed.render(&plan, |i| Ok(film[i].clone())).unwrap() == expected[n], "image {n}");
            }
        }
        let refused = hosted(&film, &[]).fed_by(6).err().unwrap();
        assert!(refused.contains("7 source frames"), "{refused}");
    }

    /// Ce qu'on voit faire à une chaîne : ce qu'elle lit de la source, les images qu'elle rend, et combien au plus à la
    /// fois.
    #[derive(Default)]
    struct Seen {
        reads: AtomicUsize,
        outputs: Mutex<Vec<usize>>,
        now: AtomicUsize,
        most: AtomicUsize,
    }

    /// La source d'une chaîne qu'on regarde faire.
    struct Watched(Arc<Shelf<u8>>, Arc<Seen>);

    impl Source<Frame> for Watched {
        fn len(&self) -> usize {
            self.0.len()
        }

        fn get(&self, n: usize) -> Arc<Frame> {
            self.1.reads.fetch_add(1, Ordering::Relaxed);
            self.0.get(n)
        }
    }

    fn watched(film: &[Frame], given: &[(&str, &str)]) -> (Hosted, Arc<Seen>) {
        let (p, seen) = (settings(given), Arc::new(Seen::default()));
        let shelf = Arc::new(Shelf { format: FILM, len: film.len(), frames: Mutex::default() });
        let source = Clip { fmt: FILM, fps: (25, 1), node: Arc::new(Watched(shelf.clone(), seen.clone())) };
        let (inject, resolved) = (Inject::default(), resolve(&p).unwrap());
        let (uses, by_chain) = (rehearsal::uses(FILM, &inject, &resolved), seen.clone());
        let build = move |span: &Arc<AtomicUsize>| {
            let out = uses.told_to(span, || assemble(&source, &inject, &mut Graph::new(resolved.clone())))?;
            let seen = by_chain.clone();
            Ok(Clip::new(out.fmt, out.fps, out.len(), move |n| {
                seen.most.fetch_max(seen.now.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
                lock(&seen.outputs).push(n);
                let frame = Frame::clone(&out.get(n));
                seen.now.fetch_sub(1, Ordering::Relaxed);
                frame
            }))
        };
        (Hosted::built_by(Box::new(build), shelf, Reach::measure(FILM, film.len(), &p).unwrap()).unwrap(), seen)
    }

    /// Un hôte dont les fils se partagent les images `asked` : dès que l'un a fini la sienne, il prend la suivante.
    fn play(hosted: &Hosted, film: &[Frame], asked: impl IntoIterator<Item = usize, IntoIter: Send>, threads: usize) {
        let asked = Mutex::new(asked.into_iter());
        let next = || lock(&asked).next().map(|n| hosted.plan(n));
        let work = || {
            while let Some(plan) = next() {
                hosted.render(&plan, |i| Ok(film[i].clone())).unwrap();
            }
        };
        thread::scope(|scope| (0..threads).for_each(|_| drop(scope.spawn(work))));
    }

    /// VapourSynth demande une image par fil de la machine, et les reçoit dans le désordre. Rien ne se refait pour
    /// autant : la source n'est pas lue une fois de plus que si elles venaient l'une après l'autre.
    #[test]
    fn a_crowd_of_threads_costs_no_more_than_one() {
        let film = film(60);
        for given in [[("Preset", "Faster"), ("FPSDivisor", "1")], [("Preset", "Slower"), ("FPSDivisor", "2")]] {
            let reads = |threads| {
                let (hosted, seen) = watched(&film, &given);
                play(&hosted, &film, 0..hosted.clip().len(), threads);
                assert_eq!(lock(&seen.outputs).len(), hosted.clip().len(), "{given:?}, {threads} fils");
                seen.reads.load(Ordering::Relaxed)
            };
            let alone = reads(1);
            assert_eq!([reads(5), reads(24)], [alone; 2], "{given:?}");
        }
    }

    /// Un filtre placé après nous ne garde qu'une image sur deux : on ne calcule pas les autres. Il peut aussi montrer
    /// ensemble deux endroits du film.
    #[test]
    fn only_the_frames_the_host_keeps_are_made() {
        let film = film(60);
        for threads in [1, 4, 12] {
            let (hosted, seen) = watched(&film, &[("Preset", "Draft")]);
            play(&hosted, &film, (0..120).step_by(2), threads);
            let mut made = lock(&seen.outputs).clone();
            made.sort_unstable();
            assert_eq!(made, (0..120).step_by(2).collect::<Vec<_>>(), "{threads} fils");
            let two_places = (0..60).flat_map(|n| [n, n + 60]);
            play(&hosted, &film, two_places, threads);
        }
    }

    /// Quand la mémoire n'en porte qu'une, les images passent l'une après l'autre, si nombreux que soient ceux qui les
    /// demandent.
    #[test]
    fn frames_go_one_by_one_when_memory_holds_only_one() {
        let film = film(28);
        let (hosted, seen) = watched(&film, &[("Preset", "Draft")]);
        hosted.turns.restrict(0);
        play(&hosted, &film, 0..56, 8);
        play(&hosted, &film, (0..28).flat_map(|n| [n, 55 - n]), 8);
        assert_eq!(seen.most.load(Ordering::Relaxed), 1);
    }

    /// Un hôte où la mémoire manque pour l'image `n` de la chaîne montée la `k`-ième, à partir de zéro, quand
    /// `scarce(n, k)`.
    fn short_of_memory(film: &[Frame], scarce: impl Fn(usize, usize) -> bool + Send + Sync + 'static) -> Hosted {
        let p = settings(&[("Preset", "Draft")]);
        let reach = Reach::measure(FILM, film.len(), &p).unwrap();
        let shelf = Arc::new(Shelf { format: FILM, len: film.len(), frames: Mutex::default() });
        let source = Clip { fmt: FILM, fps: (25, 1), node: shelf.clone() };
        let (scarce, built) = (Arc::new(scarce), AtomicUsize::new(0));
        let build = move |_: &Arc<AtomicUsize>| {
            let (out, scarce, k) = (qtgmc(&p)(&source)?, scarce.clone(), built.fetch_add(1, Ordering::Relaxed));
            Ok(Clip::new(out.fmt, out.fps, out.len(), move |n| {
                if scarce(n, k) {
                    resume_unwind(Box::new(NO_ROOM));
                }
                Frame::clone(&out.get(n))
            }))
        };
        Hosted::built_by(Box::new(build), shelf, reach).unwrap()
    }

    /// Quand la mémoire manque, la chaîne s'allège jusqu'à ce qu'elle tienne, et les images sont les mêmes.
    #[test]
    fn a_chain_short_of_memory_takes_a_smaller_lead() {
        let film = film(28);
        let expected = whole(&film, &settings(&[("Preset", "Draft")]));
        let same = |hosted: &Hosted| {
            (0..expected.len()).for_each(|n| assert!(*ask(hosted, &film, n) == expected[n], "image {n}"));
        };
        // Deux chaînes échouent à l'image 10, la troisième passe.
        let hosted = short_of_memory(&film, |n, k| k < 2 && n >= 10);
        same(&hosted);
        assert_eq!(hosted.turns.limits().ahead, usual_requests() / 4);
        // Elle ne manque qu'aux images d'avance : on finit par n'en plus prendre.
        let hosted = short_of_memory(&film, |_, _| rayon::current_thread_index().is_some());
        for _ in 0..100 {
            same(&hosted);
            if hosted.turns.limits().ahead == 0 {
                break;
            }
        }
        assert_eq!(hosted.turns.limits().ahead, 0);
    }

    /// Elle manque aussi à qui recopie les images de la source. On redemande celle-là, sauf si elle ne servait qu'à
    /// l'avance ; les autres de l'avance non plus ne sont pas demandées.
    #[test]
    fn a_source_frame_is_asked_again_when_memory_ran_short() {
        let film = film(28);
        let expected = whole(&film, &settings(&[("Preset", "Draft")]));
        let hosted = short_of_memory(&film, |_, _| false);
        for (n, lead) in [(20, usual_requests() / 2), (21, usual_requests() / 4)] {
            let (plan, own) = (hosted.plan(n), hosted.reach.sources(n..n + 1));
            let mut asked = Vec::new();
            let fetch = |i: usize| {
                asked.push(i);
                if asked.len() == 1 { resume_unwind(Box::new(NO_ROOM)) } else { Ok(film[i].clone()) }
            };
            assert!(*hosted.render(&plan, fetch).unwrap() == expected[n]);
            assert_eq!(hosted.turns.limits().ahead, lead);
            if n == 20 {
                assert_eq!((asked[0], asked[1..].to_vec()), (own.start, own.collect()));
            } else {
                // Trois images d'avance ou plus en auraient réclamé une deuxième.
                assert_eq!((asked, plan.sources.end > own.end + 1), (vec![own.end], usual_requests() / 2 > 2));
            }
        }
    }

    /// Si elle manque même à l'image qu'on attend, l'hôte l'apprend. Et quand elle revient, le film reprend.
    #[test]
    fn a_host_is_told_when_memory_runs_out() {
        let film = film(12);
        let gone = Arc::new(AtomicBool::new(true));
        let scarce = gone.clone();
        let hosted = short_of_memory(&film, move |_, _| scarce.load(Ordering::Relaxed));
        let refused = hosted.render(&hosted.plan(6), |i| Ok(film[i].clone())).unwrap_err();
        assert_eq!((refused, hosted.turns.limits().ahead), (format!("frame 6: {NO_ROOM}"), 0));
        gone.store(false, Ordering::Relaxed);
        assert!(*ask(&hosted, &film, 6) == whole(&film, &settings(&[("Preset", "Draft")]))[6]);
    }

    /// L'hôte n'a pas pu donner une image : il le sait, et la redonne quand on la lui redemande.
    #[test]
    fn a_missing_frame_is_an_error_and_nothing_more() {
        let film = film(12);
        let hosted = hosted(&film, &[("Preset", "Draft")]);
        let refused = hosted.render(&hosted.plan(6), |i| if i == 4 { Err("gone".into()) } else { Ok(film[i].clone()) });
        assert_eq!(refused.unwrap_err(), "gone");
        assert!(*ask(&hosted, &film, 6) == whole(&film, &settings(&[("Preset", "Draft")]))[6]);
        let small = hosted.render(&hosted.plan(2), |_| Ok(FILM.with_size(48, 64).blank(0)));
        assert!(small.unwrap_err().contains("not the size"));
        assert!(Hosted::<u8>::new(FILM, (25, 1), 0, &settings(&[])).is_err());
    }
}
