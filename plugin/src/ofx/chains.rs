//! Les chaînes en service.
//!
//! Elles sont au greffon, et non à chaque effet posé sur le montage, pour deux raisons.
//!
//! Un logiciel fait volontiers plusieurs copies d'un même effet, une par fil. Quand BananaV écrit un fichier, il en a
//! deux : l'une reçoit les images paires, l'autre les impaires. Si chacune avait sa chaîne, presque tout serait calculé
//! deux fois. Elles se la partagent donc, et l'une trouve tout prêt ce qu'a déjà fait l'autre.
//!
//! Et puis un montage compte parfois cent clips, quand une chaîne tient un demi-gigaoctet, ou plusieurs en haute
//! définition. On ne garde que celles dont on se sert.

use super::image::Layout;
use super::{Wish, lock, looks_like};
use qtgmc::hosted::Hosted;
use qtgmc::plane::Frame;
use qtgmc::qtgmc::Params;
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

struct Chain {
    purpose: Purpose,
    hosted: Arc<Hosted>,
    used: Instant,
}

static CHAINS: Mutex<Vec<Chain>> = Mutex::new(Vec::new());

/// On rend une chaîne dont personne ne s'est servi depuis ce temps-là. Y revenir ne coûte que de la remonter.
const IDLE: Duration = Duration::from_secs(10);

/// La chaîne dont on se servait, si on l'a toujours, pour rendre l'image `n`.
///
/// Ceux qui se la partagent doivent en être au même endroit du film. Celui qui s'en va au loin en prend une autre : il
/// ferait oublier aux premiers ce qu'ils viennent de calculer.
pub fn again(chain: &Weak<Hosted>, n: usize) -> Option<Arc<Hosted>> {
    let mut chains = lock(&CHAINS);
    let ours = chains.iter_mut().find(|known| Arc::as_ptr(&known.hosted) == chain.as_ptr())?;
    if Arc::weak_count(&ours.hosted) > 1 && !ours.hosted.is_near(n) {
        return None;
    }
    ours.used = Instant::now();
    let hosted = ours.hosted.clone();
    sweep(&mut chains);
    Some(hosted)
}

/// De quoi rendre l'image `n`, quand la source montre `now`, sa `image`-ième image : la chaîne d'une autre copie de
/// l'effet, si elle en est là et n'a rien vu de différent ; à défaut, ou si l'on tient à ce qu'elle soit neuve
/// (`fresh`), une chaîne neuve.
pub fn open(
    purpose: &Purpose,
    params: &Params,
    n: usize,
    (image, now): (usize, &Frame),
    fresh: bool,
) -> Result<Arc<Hosted>, String> {
    // Le registre reste fermé jusqu'au bout : deux copies qui commencent en même temps monteraient chacune la sienne.
    let mut chains = lock(&CHAINS);
    sweep(&mut chains);
    let shows = |known: &Chain| known.hosted.held(image).map(|theirs| looks_like(&theirs, now));
    let fits = |known: &Chain| known.purpose == *purpose && known.hosted.is_near(n) && shows(known) != Some(false);
    let shared = chains.iter_mut().filter(|known| !fresh && fits(known)).max_by_key(|known| shows(known));
    if let Some(known) = shared {
        known.used = Instant::now();
        return Ok(known.hosted.clone());
    }
    let hosted = Arc::new(Hosted::new(purpose.layout.format(), (25, 1), purpose.len, params)?);
    // Elle a dès à présent une image : c'est à cela que l'autre copie reconnaîtra son film.
    hosted.lend(image..image + 1).bring(image, now.clone())?;
    chains.push(Chain { purpose: purpose.clone(), hosted: hosted.clone(), used: Instant::now() });
    Ok(hosted)
}

/// Rend les chaînes qui ne servent plus.
pub fn tidy() {
    sweep(&mut lock(&CHAINS));
}

/// Celles dont l'effet n'est plus là, et celles où il n'est pas revenu.
fn sweep(chains: &mut Vec<Chain>) {
    chains.retain(|known| {
        let rendering = Arc::strong_count(&known.hosted) > 1;
        rendering || (Arc::weak_count(&known.hosted) > 0 && known.used.elapsed() < IDLE)
    });
}

/// Combien il y en a pour des clips de `len` images.
#[cfg(test)]
pub fn count(len: usize) -> usize {
    lock(&CHAINS).iter().filter(|known| known.purpose.len == len).count()
}

/// Comme si l'on n'était pas revenu depuis longtemps sur les clips de `len` images.
#[cfg(test)]
pub fn forget(len: usize) {
    let mut chains = lock(&CHAINS);
    chains.iter_mut().filter(|known| known.purpose.len == len).for_each(|known| known.used -= IDLE);
    sweep(&mut chains);
}
