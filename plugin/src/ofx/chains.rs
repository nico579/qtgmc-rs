//! Les chaînes en service.
//!
//! Elles sont au greffon, et non à chaque effet posé sur le montage, pour trois raisons.
//!
//! Un logiciel fait volontiers plusieurs copies d'un même effet, une par fil. Quand BananaV écrit un fichier, il en a
//! deux : l'une reçoit les images paires, l'autre les impaires. Si chacune avait sa chaîne, presque tout serait calculé
//! deux fois. Elles se la partagent donc, et l'une trouve tout prêt ce qu'a déjà fait l'autre.
//!
//! D'autres copies ne durent pas. Baselight en fait une pour chaque image, et la jette dès qu'elle l'a rendue. Si la
//! chaîne partait avec elle, tout serait à refaire à chaque image. Un effet laisse donc derrière lui ce qu'il savait du
//! clip ([`leave`]), et le suivant reprend où il en était ([`resume`]).
//!
//! Et puis un montage compte parfois cent clips, quand une chaîne tient quelques centaines de mégaoctets, et cinq fois
//! plus en 1080i. On ne garde que celles dont on se sert.

use super::image::Layout;
use super::{Level, Made, Moment, Past, State, Wish, lock, looks_like};
use qtgmc::clip::Format;
use qtgmc::hosted::{Hosted, Loan};
use qtgmc::plane::Frame;
use qtgmc::qtgmc::Params;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Deref;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

/// Ce pour quoi une chaîne est montée. Deux clips de même longueur et réglés de même ont donc le même, et l'on ne sait
/// qu'à leurs images que ce ne sont pas des copies l'un de l'autre.
#[derive(Clone, PartialEq)]
pub struct Purpose {
    pub wish: Wish,
    pub layout: Layout,
    /// Une image par trame, et non par image.
    pub per_field: bool,
    /// La trame du haut est la première.
    pub tff: bool,
    /// Combien d'images compte la source.
    pub len: usize,
}

/// Une chaîne, et ce qu'on lui a montré du film.
pub struct Chain<P: Level> {
    hosted: Hosted<P>,
    /// L'empreinte de chaque image de la source qu'elle a reçue. Elle ne garde en main que les dernières ; mais ce
    /// qu'elle a tiré des autres lui sert encore, et ne vaut plus rien si l'une d'elles a changé.
    prints: Mutex<HashMap<usize, u64>>,
    /// La dernière fois qu'on s'en est servi.
    used: Mutex<Instant>,
}

impl<P: Level> Deref for Chain<P> {
    type Target = Hosted<P>;

    fn deref(&self) -> &Hosted<P> {
        &self.hosted
    }
}

impl<P: Level> Chain<P> {
    /// Lui montre l'image `n` de la source, et la range dans `loan` si elle ne l'a pas. Est-ce, à un arrondi près,
    /// celle qu'elle connaît ? Si elle ne la connaît pas, c'est oui.
    pub fn recognises(&self, loan: &mut Loan<P>, n: usize, frame: &Frame<P>) -> Result<bool, String> {
        if let Some(theirs) = loan.get(n) {
            return Ok(looks_like(theirs, frame));
        }
        let print = fingerprint(frame);
        let mut prints = lock(&self.prints);
        // D'une image qu'elle a rendue, il ne reste que l'empreinte.
        if prints.get(&n).is_some_and(|known| *known != print) && self.held(n).is_none() {
            return Ok(false);
        }
        prints.entry(n).or_insert(print);
        Ok(looks_like(loan.bring(n, frame.clone())?, frame))
    }

    /// On s'en sert, ou l'on vient de s'en servir.
    pub fn touch(&self) {
        *lock(&self.used) = Instant::now();
    }

    /// L'image `n` est-elle en tout point celle d'avant, ou celle d'après ?
    pub fn repeats(&self, n: usize) -> bool {
        let prints = lock(&self.prints);
        let same = |other: usize| prints.contains_key(&n) && prints.get(&other) == prints.get(&n);
        same(n + 1) || (n > 0 && same(n - 1))
    }
}

fn fingerprint<P: Level>(frame: &Frame<P>) -> u64 {
    let mut hasher = DefaultHasher::new();
    frame.planes.iter().for_each(|plane| plane.data.hash(&mut hasher));
    hasher.finish()
}

/// Ce que le greffon garde d'un appel à l'autre ([`Level::registry`]).
pub struct Registry<P: Level> {
    chains: Vec<Entry<P>>,
    /// Ce que savaient de leur clip les effets qui ne sont plus là. Le dernier parti est au bout.
    left: Vec<Arc<Made<P>>>,
}

/// Une chaîne en service.
struct Entry<P: Level> {
    purpose: Purpose,
    chain: Arc<Chain<P>>,
}

/// On rend une chaîne dont personne ne s'est servi depuis ce temps-là. Y revenir ne coûte que de la remonter.
const IDLE: Duration = Duration::from_secs(10);

/// Combien de chaînes on garde pour un même usage, quand leurs effets ne sont plus là. Il en faut deux : un fondu
/// montre deux clips à la fois, et l'hôte passe de l'un à l'autre à chaque image. Il n'en faut pas plus. Un hôte dont
/// les images ne se suivraient pas en laisserait une à chacune, et la mémoire n'y suffirait pas.
const LEFT: usize = 2;

impl<P: Level> Registry<P> {
    pub const fn new() -> Self {
        Registry { chains: Vec::new(), left: Vec::new() }
    }

    /// Rend les chaînes que plus personne ne connaît, et celles où l'on n'est pas revenu.
    fn sweep(&mut self) {
        self.chains.retain(|known| {
            let rendering = Arc::strong_count(&known.chain) > 1;
            rendering || (Arc::weak_count(&known.chain) > 0 && lock(&known.chain.used).elapsed() < IDLE)
        });
        self.left.retain(|made| made.chain.strong_count() > 0);
    }

    /// Des chaînes laissées pour cet usage, ne retient que les `most` dernières. Plusieurs effets partis peuvent avoir
    /// partagé la même.
    fn trim(&mut self, purpose: &Purpose, most: usize) {
        let mut kept = Vec::new();
        for made in self.left.iter().rev().filter(|made| made.purpose == *purpose) {
            if kept.len() < most && !kept.contains(&made.chain.as_ptr()) {
                kept.push(made.chain.as_ptr());
            }
        }
        self.left.retain(|made| made.purpose != *purpose || kept.contains(&made.chain.as_ptr()));
    }
}

/// La chaîne dont on se servait, si on l'a toujours, pour rendre l'image `n`.
///
/// Ceux qui se la partagent doivent en être au même endroit du film. Celui qui s'en va au loin en prend une autre : il
/// ferait oublier aux premiers ce qu'ils viennent de calculer.
pub fn again<P: Level>(chain: &Weak<Chain<P>>, n: usize) -> Option<Arc<Chain<P>>> {
    let mut registry = lock(P::registry());
    let ours = &registry.chains.iter().find(|known| Arc::as_ptr(&known.chain) == chain.as_ptr())?.chain;
    if Arc::weak_count(ours) > 1 && !ours.is_near(n) {
        return None;
    }
    ours.touch();
    let chain = ours.clone();
    registry.sweep();
    Some(chain)
}

/// De quoi rendre l'image `n`, quand la source montre `now`, sa `image`-ième image : la chaîne d'une autre copie de
/// l'effet, si elle en est là et n'a rien vu de différent ; à défaut, une chaîne neuve. Jamais l'une de celles qu'on a
/// déjà prises en défaut (`refused`).
pub fn open<P: Level>(
    purpose: &Purpose,
    params: &Params,
    n: usize,
    (image, now): (usize, &Frame<P>),
    refused: &[Arc<Chain<P>>],
) -> Result<Arc<Chain<P>>, String> {
    // Le registre reste fermé jusqu'au bout : deux copies qui commencent en même temps monteraient chacune la sienne.
    let mut registry = lock(P::registry());
    registry.sweep();
    let shows = |known: &Entry<P>| known.chain.held(image).map(|theirs| looks_like(&theirs, now));
    let fits = |known: &Entry<P>| {
        let refused = refused.iter().any(|chain| Arc::ptr_eq(chain, &known.chain));
        !refused && known.purpose == *purpose && known.chain.is_near(n) && shows(known) != Some(false)
    };
    let shared = registry.chains.iter().filter(|known| fits(known)).max_by_key(|known| shows(known));
    if let Some(known) = shared {
        known.chain.touch();
        return Ok(known.chain.clone());
    }
    // La neuve prendra la place des plus anciennes.
    registry.trim(purpose, LEFT - 1);
    registry.sweep();
    let format = Format { depth: P::DEPTH, ..purpose.layout.format() };
    let hosted = Hosted::new(format, (25, 1), purpose.len, params)?;
    let chain = Arc::new(Chain { hosted, prints: Mutex::default(), used: Mutex::new(Instant::now()) });
    // Elle a dès à présent une image : c'est à cela que l'autre copie reconnaîtra son film.
    chain.recognises(&mut chain.lend(image..image + 1), image, now)?;
    registry.chains.push(Entry { purpose: purpose.clone(), chain: chain.clone() });
    Ok(chain)
}

/// Un effet s'en va. Ce qu'il savait du clip attend celui qui le remplacera, et sa chaîne avec.
pub fn leave(state: State) {
    fn aside<P: Level>(made: Option<Arc<Made<P>>>) {
        if let Some(made) = made {
            let (mut registry, purpose) = (lock(P::registry()), made.purpose.clone());
            registry.left.push(made);
            registry.trim(&purpose, LEFT);
        }
    }
    aside(state.eight);
    aside(state.sixteen);
    if tidy() {
        watch();
    }
}

/// Ce que savait du clip un effet parti, si celui d'aujourd'hui en est bien la suite : ce sont les mêmes réglages, on
/// en est au même endroit, et l'on y voit la même image.
pub fn resume<P: Level>(moment: &Moment<P>) -> Option<Arc<Made<P>>> {
    let mut registry = lock(P::registry());
    let follows = |made: &Arc<Made<P>>| {
        let theirs = || made.chain.upgrade()?.held(made.position(moment.time).0);
        made.fits(moment) && theirs().is_some_and(|theirs| looks_like(&theirs, &moment.now))
    };
    // Si plusieurs conviennent, le dernier parti.
    let found = registry.left.iter().rposition(follows)?;
    let made = registry.left.remove(found);
    // Mais deux clips commencent parfois par le même noir : une image qui se répète ne dit pas de quel film elle vient.
    // On oublie alors ce qu'on croyait sûr, et tout sera revu.
    let image = made.position(moment.time).0;
    if made.chain.upgrade().is_some_and(|chain| chain.repeats(image)) {
        *lock(&made.past) = Past::default();
        made.sure.store(false, Ordering::Relaxed);
    }
    Some(made)
}

/// Rend les chaînes qui ne servent plus. Reste-t-il quelque chose d'un effet parti ?
pub fn tidy() -> bool {
    fn round<P: Level>() -> bool {
        let mut registry = lock(P::registry());
        registry.sweep();
        !registry.left.is_empty()
    }
    round::<u8>() | round::<u16>()
}

/// Rend tout ce dont on ne se sert pas à l'instant même : l'hôte manque de mémoire.
pub fn purge() {
    lock(u8::registry()).left.clear();
    lock(u16::registry()).left.clear();
    tidy();
}

/// Veille sur ce qu'ont laissé les effets partis, jusqu'à ce qu'il n'en reste rien. Après la dernière image, l'hôte ne
/// nous appelle plus : sans ce veilleur, la chaîne garderait sa mémoire tant que le logiciel est ouvert.
fn watch() {
    static WATCHED: Mutex<bool> = Mutex::new(false);
    let mut watched = lock(&WATCHED);
    if *watched {
        return;
    }
    let rounds = || {
        loop {
            thread::sleep(IDLE / 10);
            // Celui qui part pendant cette ronde attend ici, et saura s'il faut un nouveau veilleur.
            let mut watched = lock(&WATCHED);
            *watched = tidy();
            if !*watched {
                break;
            }
        }
    };
    *watched = thread::Builder::new().name("qtgmc".into()).spawn(rounds).is_ok();
}

/// Combien il y en a pour des clips de `len` images.
#[cfg(test)]
pub fn count<P: Level>(len: usize) -> usize {
    lock(P::registry()).chains.iter().filter(|known| known.purpose.len == len).count()
}

/// Comme si l'on n'était pas revenu depuis longtemps sur les clips de `len` images.
#[cfg(test)]
pub fn age(len: usize) {
    let (registry, old) = (lock(u8::registry()), Instant::now() - IDLE);
    registry.chains.iter().filter(|known| known.purpose.len == len).for_each(|known| *lock(&known.chain.used) = old);
}

/// De même, et l'on s'en aperçoit aussitôt.
#[cfg(test)]
pub fn forget(len: usize) {
    age(len);
    tidy();
}
