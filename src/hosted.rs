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

use crate::clip::{Clip, Format, Source, affordable_requests, keeping, scale_fps};
use crate::pixel::Pixel;
use crate::plane::Frame;
use crate::pool::NO_ROOM;
use crate::qtgmc::{Graph, Inject, Params, assemble, rehearsal, resolve};
use crate::stream;
use std::any::Any;
use std::collections::BTreeMap;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

/// La chaîne de QTGMC, posée sur les images d'un hôte.
pub struct Hosted<P: Pixel = u8> {
    chain: Mutex<Arc<Chain<P>>>,
    /// De quoi en monter une autre, si la mémoire manque à celle-là.
    build: Box<Builder<P>>,
    shelf: Arc<Shelf<P>>,
    reach: Reach,
    /// Combien d'images de sortie calculer d'avance.
    ahead: AtomicUsize,
    /// La première image de sortie que personne n'a encore lancée, tant que les demandes se suivent. Au début, aucune
    /// ne suit rien.
    next: Mutex<usize>,
    /// Combien de fois l'hôte a sauté ailleurs. Ce qu'on avait lancé avant un saut ne servira plus.
    jumps: Arc<AtomicUsize>,
}

/// La chaîne qu'il faut pour calculer tant d'images de front.
type Builder<P> = dyn Fn(usize) -> Result<Clip<P>, String> + Send + Sync;

/// Combien il en vit. Un montage passe d'un clip à l'autre, et un fondu en montre deux à la fois : toutes se partagent
/// la même part de la mémoire.
static LIVING: AtomicUsize = AtomicUsize::new(0);

/// La chaîne montée.
struct Chain<P> {
    out: Clip<P>,
    /// La mémoire a-t-elle manqué à une image lancée d'avance ?
    short: AtomicBool,
}

impl<P: Pixel> Chain<P> {
    /// Celle que monte `build`, avec `ahead` images d'avance. Elles attendent ici que l'hôte les demande, et les
    /// dernières rendues, qu'il les redemande.
    fn new(build: &Builder<P>, ahead: usize) -> Result<Self, String> {
        let at_once = ahead + NEAR;
        let out = build(at_once)?;
        let rendered = out.clone();
        let node = keeping(at_once, out.len(), move |n| Frame::clone(&rendered.get(n)));
        Ok(Chain { out: Clip { node, ..out }, short: AtomicBool::new(false) })
    }
}

/// Ce qu'il faut pour rendre une image : les images de la source à réunir, et ce qu'on lancera d'avance.
pub struct Plan {
    n: usize,
    launch: Range<usize>,
    jumps: usize,
    pub sources: Range<usize>,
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
        let build = move |at_once| {
            uses.told_to(at_once, || assemble(&source, &inject, &mut Graph::new(settings.clone())))
        };
        Self::built_by(Box::new(build), shelf, Reach::measure(format, len, p)?)
    }

    fn built_by(build: Box<Builder<P>>, shelf: Arc<Shelf<P>>, reach: Reach) -> Result<Self, String> {
        let ahead = reach.lead(&shelf.format, LIVING.load(Ordering::Relaxed) + 1);
        let chain = Mutex::new(Arc::new(Chain::new(&*build, ahead)?));
        LIVING.fetch_add(1, Ordering::Relaxed);
        let (ahead, next) = (AtomicUsize::new(ahead), Mutex::new(usize::MAX));
        Ok(Hosted { chain, build, shelf, reach, ahead, next, jumps: Arc::default() })
    }

    /// La forme, la cadence et la longueur de ce que rend la chaîne. À ne pas garder : tant que ce clip vit, la
    /// chaîne vit aussi, et sa mémoire avec elle.
    pub fn clip(&self) -> Clip<P> {
        self.chain().out.clone()
    }

    fn chain(&self) -> Arc<Chain<P>> {
        lock(&self.chain).clone()
    }

    fn ahead(&self) -> usize {
        self.ahead.load(Ordering::Relaxed)
    }

    /// La même chaîne, chez un hôte qui ne donne pas plus de `most` images à la fois : elle prend moins d'avance, s'il
    /// le faut.
    pub fn fed_by(mut self, most: usize) -> Result<Self, String> {
        let Reach { mul, div, before, after, .. } = self.reach;
        let least = before + 1 + after;
        let spare = most.checked_sub(least);
        let spare = spare.ok_or_else(|| format!("these settings need {least} source frames at a time, not {most}"))?;
        *self.ahead.get_mut() = self.ahead().min(spare * div / mul);
        Ok(self)
    }

    /// Les images de la source que peut réclamer l'image `n`, avance comprise. C'est ce que demande un hôte qui veut
    /// tout savoir avant qu'on commence.
    pub fn window(&self, n: usize) -> Range<usize> {
        let len = self.chain().out.len();
        let n = n.min(len - 1);
        self.reach.sources(n..(n + 1 + self.ahead()).min(len))
    }

    /// L'image de la source dont vient l'image `n`, celle dont elle hérite les propriétés.
    pub fn origin(&self, n: usize) -> usize {
        self.reach.middle(n)
    }

    /// L'image `n` de la source, telle qu'on l'a reçue, si on l'a encore en main.
    pub fn held(&self, n: usize) -> Option<Arc<Frame<P>>> {
        lock(&self.shelf.frames).get(&n).cloned()
    }

    /// A-t-on en main une au moins des images dont dépend l'image `n` ?
    pub fn is_near(&self, n: usize) -> bool {
        lock(&self.shelf.frames).range(self.reach.sources(n..n + 1)).next().is_some()
    }

    /// Combien de temps dure une image rendue, quand celle dont elle vient durait `origin` : une fraction de seconde.
    pub fn duration(&self, origin: (u64, u64)) -> (u64, u64) {
        scale_fps(origin, self.reach.mul as u64, self.reach.div as u64)
    }

    /// Ce que demande l'image `n`. L'hôte réunit `sources`, puis appelle [`render`](Self::render).
    ///
    /// Une image déjà lancée, ou celle qui les suit : l'hôte déroule le film, et l'on entretient l'avance. S'il
    /// travaille à plusieurs fils, ses demandes arrivent un peu en désordre, et l'on ne s'en émeut pas. Toute autre
    /// est un saut, comme en font les curseurs des logiciels de montage : on ne calcule qu'elle, jusqu'à ce que la
    /// demande suivante dise si le film reprend.
    pub fn plan(&self, n: usize) -> Plan {
        let (len, ahead) = (self.chain().out.len(), self.ahead());
        let n = n.min(len - 1);
        let mut next = lock(&self.next);
        let mut launch = n + 1..n + 1;
        if (n..=n + 1 + 2 * ahead).contains(&*next) {
            // Par petits lots : un fil réemploie ce qu'il vient de calculer pour l'image d'avant.
            let (from, to) = ((*next).max(n + 1), (n + 1 + ahead).min(len));
            if to >= from + self.batch() || to == len {
                launch = from.min(to)..to;
            }
            *next = (*next).max(n + 1).max(launch.end);
        } else {
            *next = n + 1;
            self.jumps.fetch_add(1, Ordering::Relaxed);
        }
        let jumps = self.jumps.load(Ordering::Relaxed);
        Plan { n, sources: self.reach.sources(n..launch.end.max(n + 1)), launch, jumps }
    }

    /// L'image promise par `plan`. `fetch` donne celles de la source, d'après leur rang ; on ne lui demande que
    /// celles de `plan.sources`, une fois chacune, et seulement celles qu'on n'a pas déjà.
    pub fn render(
        &self,
        plan: &Plan,
        mut fetch: impl FnMut(usize) -> Result<Frame<P>, String>,
    ) -> Result<Arc<Frame<P>>, String> {
        let mut loan = self.lend(plan.sources.clone());
        let own = self.reach.sources(plan.n..plan.n + 1);
        for n in plan.sources.clone() {
            let fetched = self.insist(plan.n, |_| {
                // Si l'on vient de renoncer à l'avance, il ne faut plus que celles de cette image.
                let useful = own.contains(&n) || self.jumps.load(Ordering::Relaxed) == plan.jumps;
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
        self.shelf.lend(sources)
    }

    /// L'image promise par `plan`, une fois réunies toutes celles dont elle a besoin.
    pub fn compute(&self, plan: &Plan, loan: Loan<P>) -> Result<Arc<Frame<P>>, String> {
        let loan = Arc::new(loan);
        self.launch(&self.chain(), plan, &loan);
        // Si l'avance l'a déjà calculée, elle est là ; si elle s'en occupe, on l'attend ; sinon, c'est à nous.
        self.insist(plan.n, |chain| chain.out.get(plan.n))
    }

    /// Ce que rend `work`, qu'on fait pour l'image `n`.
    ///
    /// Si la mémoire manque, à lui ou à une image lancée d'avance, on recommence avec une chaîne plus légère. Une image
    /// refaite est la même, à l'octet près : l'hôte ne s'en aperçoit qu'au temps qu'elle prend.
    fn insist<T>(&self, n: usize, mut work: impl FnMut(&Chain<P>) -> T) -> Result<T, String> {
        loop {
            let chain = self.chain();
            let done = catch_unwind(AssertUnwindSafe(|| work(&chain)));
            let short = match &done {
                Ok(_) => chain.short.load(Ordering::Relaxed),
                Err(panic) => ran_short(&**panic),
            };
            if !short || !self.lighten(chain, n) || done.is_ok() {
                return done.map_err(|panic| format!("frame {n}: {}", reason(&*panic)));
            }
        }
    }

    /// Lance les images d'avance qu'annonce `plan`.
    fn launch(&self, chain: &Arc<Chain<P>>, plan: &Plan, loan: &Arc<Loan<P>>) {
        for from in plan.launch.clone().step_by(self.batch()) {
            let batch = from..(from + self.batch()).min(plan.launch.end);
            let (chain, loan) = (chain.clone(), loan.clone());
            let (jumps, before) = (self.jumps.clone(), plan.jumps);
            rayon::spawn(move || {
                for n in batch {
                    if jumps.load(Ordering::Relaxed) != before {
                        break;
                    }
                    // Une panique attendra : si l'hôte demande cette image, elle se reproduira dans son fil.
                    if let Err(panic) = catch_unwind(AssertUnwindSafe(|| chain.out.get(n))) {
                        chain.short.fetch_or(ran_short(&*panic), Ordering::Relaxed);
                        break;
                    }
                }
                drop(loan);
            });
        }
    }

    /// La mémoire a manqué avec la chaîne `short`, pendant qu'on travaillait à l'image `n`. On en monte une autre, qui
    /// prend moitié moins d'avance. Rend `false` s'il n'y a plus rien à ôter.
    fn lighten(&self, short: Arc<Chain<P>>, n: usize) -> bool {
        let mut chain = lock(&self.chain);
        // Un autre fil de l'hôte a pu s'en charger.
        if Arc::ptr_eq(&chain, &short) {
            let ahead = self.ahead();
            let Some(Ok(lighter)) = (ahead > 0).then(|| Chain::new(&*self.build, ahead / 2)) else { return false };
            *chain = Arc::new(lighter);
            self.ahead.store(ahead / 2, Ordering::Relaxed);
            // Les images lancées avec l'ancienne ne serviront plus.
            *lock(&self.next) = n + 1;
            self.jumps.fetch_add(1, Ordering::Relaxed);
        }
        drop(chain);
        // L'ancienne ne rend sa mémoire que lorsque tous ceux qui s'en servent ont fini. Il faut les attendre, sinon
        // elle manquerait encore.
        let old = Arc::downgrade(&short);
        drop(short);
        while old.strong_count() > 0 {
            thread::sleep(Duration::from_millis(1));
        }
        true
    }

    fn batch(&self) -> usize {
        (self.ahead() / rayon::current_num_threads()).max(1)
    }
}

impl<P: Pixel> Drop for Hosted<P> {
    /// Ce qu'on avait lancé d'avance ne servira plus.
    fn drop(&mut self) {
        LIVING.fetch_sub(1, Ordering::Relaxed);
        self.jumps.fetch_add(1, Ordering::Relaxed);
    }
}

/// Combien d'images de la source un hôte aura au plus à donner pour en rendre une, avant et après celle dont elle
/// vient, avance comprise. Cela dépend des réglages et de la taille des images ; si on ne la connaît pas encore, zéro
/// convient, et c'est la réponse la plus large.
pub fn reach(format: Format, p: &Params) -> Result<(usize, usize), String> {
    let reach = Reach::measure(format, 1, p)?;
    Ok((reach.before, reach.after + (reach.lead(&format, 1) * reach.mul).div_ceil(reach.div)))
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

    /// L'avance que prend chacune de `chains` chaînes, sur des images de cette forme. Elles ont à elles toutes le quart
    /// de la mémoire de la machine : la part que s'accorde aussi AviSynth+.
    fn lead(&self, format: &Format, chains: usize) -> usize {
        affordable_requests(format, self.mul, 4 * chains as u64)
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

/// De combien d'images deux demandes qui se suivent peuvent arriver en désordre sans qu'on ait rien à refaire.
const NEAR: usize = 8;

impl<P: Pixel> Shelf<P> {
    fn lend(self: &Arc<Self>, range: Range<usize>) -> Loan<P> {
        let mut frames = lock(&self.frames);
        let near = range.start.saturating_sub(NEAR)..range.end + NEAR;
        // Une image dont on se sert quelque part a d'autres maîtres que l'étagère.
        frames.retain(|n, frame| near.contains(n) || Arc::strong_count(frame) > 1);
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
    use crate::clip::usual_requests;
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
        let lead = |format: &Format, chains| Reach::measure(FILM, 1, &settings(&[])).unwrap().lead(format, chains);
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
        assert_eq!((plan.launch.start, plan.launch.len()), (2, hosted.ahead()));
        assert!(plan.sources.end > (2 + hosted.ahead()) / 2);
        assert_eq!(hosted.plan(80).launch.len(), 0);
        assert_eq!(hosted.plan(81).launch.start, 82);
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

    /// Un hôte où la mémoire manque pour l'image `n` de la chaîne montée la `k`-ième, à partir de zéro, quand
    /// `scarce(n, k)`.
    fn short_of_memory(film: &[Frame], scarce: impl Fn(usize, usize) -> bool + Send + Sync + 'static) -> Hosted {
        let p = settings(&[("Preset", "Draft")]);
        let reach = Reach::measure(FILM, film.len(), &p).unwrap();
        let shelf = Arc::new(Shelf { format: FILM, len: film.len(), frames: Mutex::default() });
        let source = Clip { fmt: FILM, fps: (25, 1), node: shelf.clone() };
        let (scarce, built) = (Arc::new(scarce), AtomicUsize::new(0));
        let build = move |_| {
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
        let play = |hosted: &Hosted| {
            (0..expected.len()).for_each(|n| assert!(*ask(hosted, &film, n) == expected[n], "image {n}"));
        };
        // Deux chaînes échouent à l'image 10, la troisième passe.
        let hosted = short_of_memory(&film, |n, k| k < 2 && n >= 10);
        play(&hosted);
        assert_eq!(hosted.ahead(), usual_requests() / 4);
        // Elle ne manque qu'aux images d'avance : on finit par n'en plus prendre.
        let hosted = short_of_memory(&film, |_, _| rayon::current_thread_index().is_some());
        for _ in 0..100 {
            play(&hosted);
            if hosted.ahead() == 0 {
                break;
            }
        }
        assert_eq!(hosted.ahead(), 0);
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
            assert_eq!(hosted.ahead(), lead);
            if n == 20 {
                assert_eq!((asked[0], asked[1..].to_vec()), (own.start, own.collect()));
            } else {
                assert_eq!((asked, plan.sources.end > own.end + 1), (vec![own.end], lead > 1));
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
        assert_eq!((refused, hosted.ahead()), (format!("frame 6: {NO_ROOM}"), 0));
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
