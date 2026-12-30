//! Les chaînes en service.
//!
//! Elles sont au greffon, et non à chaque effet posé sur le montage, pour deux raisons.
//!
//! Un logiciel fait volontiers plusieurs copies d'un même effet, une par fil. Quand BananaV écrit un fichier, il en a
//! deux : l'une reçoit les images paires, l'autre les impaires. Si chacune avait sa chaîne, presque tout serait calculé
//! deux fois. Elles se la partagent donc, et l'une trouve tout prêt ce qu'a déjà fait l'autre.
//!
//! Et puis un montage compte parfois cent clips, quand une chaîne tient quelques centaines de mégaoctets, et cinq fois
//! plus en 1080i. On ne garde que celles dont on se sert.

use super::image::Layout;
use super::{Level, Wish, lock, looks_like};
use qtgmc::clip::Format;
use qtgmc::hosted::{Hosted, Loan};
use qtgmc::plane::Frame;
use qtgmc::qtgmc::Params;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Deref;
use std::sync::{Arc, Mutex, Weak};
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

/// Une chaîne du registre ([`Level::chains`]).
pub struct Entry<P: Level> {
    purpose: Purpose,
    chain: Arc<Chain<P>>,
}

/// On rend une chaîne dont personne ne s'est servi depuis ce temps-là. Y revenir ne coûte que de la remonter.
const IDLE: Duration = Duration::from_secs(10);

/// La chaîne dont on se servait, si on l'a toujours, pour rendre l'image `n`.
///
/// Ceux qui se la partagent doivent en être au même endroit du film. Celui qui s'en va au loin en prend une autre : il
/// ferait oublier aux premiers ce qu'ils viennent de calculer.
pub fn again<P: Level>(chain: &Weak<Chain<P>>, n: usize) -> Option<Arc<Chain<P>>> {
    let mut chains = lock(P::chains());
    let ours = &chains.iter().find(|known| Arc::as_ptr(&known.chain) == chain.as_ptr())?.chain;
    if Arc::weak_count(ours) > 1 && !ours.is_near(n) {
        return None;
    }
    ours.touch();
    let chain = ours.clone();
    sweep(&mut chains);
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
    let mut chains = lock(P::chains());
    sweep(&mut chains);
    let shows = |known: &Entry<P>| known.chain.held(image).map(|theirs| looks_like(&theirs, now));
    let fits = |known: &Entry<P>| {
        let refused = refused.iter().any(|chain| Arc::ptr_eq(chain, &known.chain));
        !refused && known.purpose == *purpose && known.chain.is_near(n) && shows(known) != Some(false)
    };
    let shared = chains.iter().filter(|known| fits(known)).max_by_key(|known| shows(known));
    if let Some(known) = shared {
        known.chain.touch();
        return Ok(known.chain.clone());
    }
    let format = Format { depth: P::DEPTH, ..purpose.layout.format() };
    let hosted = Hosted::new(format, (25, 1), purpose.len, params)?;
    let chain = Arc::new(Chain { hosted, prints: Mutex::default(), used: Mutex::new(Instant::now()) });
    // Elle a dès à présent une image : c'est à cela que l'autre copie reconnaîtra son film.
    chain.recognises(&mut chain.lend(image..image + 1), image, now)?;
    chains.push(Entry { purpose: purpose.clone(), chain: chain.clone() });
    Ok(chain)
}

/// Rend les chaînes qui ne servent plus.
pub fn tidy() {
    sweep(&mut lock(u8::chains()));
    sweep(&mut lock(u16::chains()));
}

/// Celles dont l'effet n'est plus là, et celles où il n'est pas revenu.
fn sweep<P: Level>(chains: &mut Vec<Entry<P>>) {
    chains.retain(|known| {
        let rendering = Arc::strong_count(&known.chain) > 1;
        rendering || (Arc::weak_count(&known.chain) > 0 && lock(&known.chain.used).elapsed() < IDLE)
    });
}

/// Combien il y en a pour des clips de `len` images.
#[cfg(test)]
pub fn count<P: Level>(len: usize) -> usize {
    lock(P::chains()).iter().filter(|known| known.purpose.len == len).count()
}

/// Comme si l'on n'était pas revenu depuis longtemps sur les clips de `len` images.
#[cfg(test)]
pub fn forget(len: usize) {
    let mut chains = lock(u8::chains());
    let old = Instant::now() - IDLE;
    chains.iter().filter(|known| known.purpose.len == len).for_each(|known| *lock(&known.chain.used) = old);
    sweep(&mut chains);
}
