//! Une étape du calcul : elle produit ses résultats à la demande, et garde ceux qu'on lui redemandera.
//!
//! Une moyenne de cinq images relit chacune d'elles cinq fois, et plusieurs étapes partent souvent de la
//! même. Sans mémoire, tout se referait à chaque demande, et le travail des étapes d'avant avec lui.
//!
//! Avec trop de mémoire, c'est elle qui manque. Une étape rend donc un résultat à son dernier usage : une
//! répétition lui a dit combien de fois on le demanderait (`uses`).
//!
//! Quand deux fils demandent ensemble le même résultat, un seul le calcule, et l'autre attend.

use super::profile;
use super::uses::{Known, Tally, known};
use std::collections::BTreeMap;
use std::panic::Location;
use std::sync::{Arc, Mutex, OnceLock};

/// Une suite de résultats qu'on demande par leur rang : des images, des vecteurs, des pyramides.
pub trait Source<T>: Send + Sync {
    fn len(&self) -> usize;

    /// Le résultat de rang `n` ou, comme dans VapourSynth, le dernier au-delà de la fin. havsfunc
    /// combine en effet des clips de longueurs différentes (InputType 2 et 3, quand le nombre d'images
    /// est impair).
    fn get(&self, n: usize) -> Arc<T>;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub type Node<T> = Arc<dyn Source<T>>;

/// Une étape de `len` résultats, que `compute` calcule d'après leur rang.
#[track_caller]
pub fn node<T: Send + Sync + 'static>(
    len: usize,
    compute: impl Fn(usize) -> T + Send + Sync + 'static,
) -> Node<T> {
    let site = Location::caller();
    Arc::new(Computed::new(known(site, len), len, compute, site))
}

/// Une étape qui garde ses `room` derniers résultats, si souvent qu'on les ait demandés.
#[track_caller]
pub fn keeping<T: Send + Sync + 'static>(
    room: usize,
    len: usize,
    compute: impl Fn(usize) -> T + Send + Sync + 'static,
) -> Node<T> {
    Arc::new(Computed::new(Known::only(room), len, compute, Location::caller()))
}

struct Computed<T, F> {
    len: usize,
    compute: F,
    kept: Mutex<Kept<T>>,
    /// Pendant une répétition, où noter les demandes.
    tally: Option<Arc<Mutex<Tally>>>,
    /// La ligne qui a créé l'étape, pour le relevé des temps.
    site: &'static Location<'static>,
}

impl<T, F> Computed<T, F> {
    fn new(known: Known, len: usize, compute: F, site: &'static Location<'static>) -> Self {
        let Known { asked, room, tally } = known;
        Computed { len, compute, kept: Mutex::new(Kept { usual: asked, room, places: BTreeMap::new() }), tally, site }
    }
}

/// La place d'un résultat, vide tant qu'un fil le calcule.
type Place<T> = Arc<OnceLock<Arc<T>>>;

/// Les résultats que garde une étape.
struct Kept<T> {
    /// Combien de fois on demande d'ordinaire chacun, d'après son rang : un tour du dessin, qui se répète.
    usual: Arc<[usize]>,
    /// Combien elle en garde au plus, et de combien de rangs ils s'éloignent de celui qu'on demande. Ceux qui servent
    /// encore y tiennent. Les autres, on ne les a pas demandés autant que d'habitude : à un changement de plan, on
    /// regarde moins loin. Le film est passé, ils ne serviront plus.
    room: usize,
    /// Leurs places, et combien de fois on les a déjà demandées.
    places: BTreeMap<usize, (Place<T>, usize)>,
}

impl<T> Kept<T> {
    /// La place du résultat `n`. À son dernier usage, on ne la garde pas : ceux qui l'ont demandée la tiennent, et le
    /// résultat s'en va avec eux.
    ///
    /// `at_an_end` : un des deux bouts du film. Les étapes qui regardent au-delà y retombent, et le demandent une
    /// fois de plus qu'un autre.
    fn place(&mut self, n: usize, at_an_end: bool) -> Place<T> {
        let (place, asked) = self.places.entry(n).or_default();
        *asked += 1;
        let (place, last) = (place.clone(), *asked >= self.usual[n % self.usual.len()] && !at_an_end);
        if last {
            self.places.remove(&n);
        }
        // S'il faut en oublier, que ce soit le plus éloigné : l'hôte peut aussi jouer le film à l'envers.
        while let (Some((&first, _)), Some((&end, _))) = (self.places.first_key_value(), self.places.last_key_value()) {
            let (before, after) = (n.saturating_sub(first), end.saturating_sub(n));
            if self.places.len() <= self.room && before.max(after) <= self.room {
                break;
            }
            self.places.remove(if before >= after { &first } else { &end });
        }
        place
    }
}

impl<T: Send + Sync, F: Fn(usize) -> T + Send + Sync> Source<T> for Computed<T, F> {
    fn len(&self) -> usize {
        self.len
    }

    fn get(&self, n: usize) -> Arc<T> {
        assert!(self.len > 0, "clip vide");
        let n = n.min(self.len - 1);
        if let Some(tally) = &self.tally {
            tally.lock().unwrap().note(n);
        }
        let place = self.kept.lock().unwrap().place(n, n == 0 || n == self.len - 1);
        let compute = || Arc::new((self.compute)(n));
        // Le temps d'une répétition n'est pas celui du film.
        if self.tally.is_none() && profile::enabled() {
            profile::timed(self.site, &place, compute).clone()
        } else {
            place.get_or_init(compute).clone()
        }
    }
}

/// Des résultats déjà en mémoire.
pub struct Stored<T>(pub Vec<Arc<T>>);

impl<T: Send + Sync> Source<T> for Stored<T> {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn get(&self, n: usize) -> Arc<T> {
        self.0[n.min(self.0.len() - 1)].clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Une étape dont chaque résultat est le double de son rang, et combien elle en a calculé.
    fn doubles(asked: &[usize], room: usize) -> (Computed<usize, impl Fn(usize) -> usize>, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let compute = move |n: usize| (counter.fetch_add(1, Ordering::SeqCst), 2 * n).1;
        let known = Known { asked: asked.into(), ..Known::only(room) };
        (Computed::new(known, 100, compute, Location::caller()), calls)
    }

    fn held<T, F>(step: &Computed<T, F>) -> Vec<usize> {
        step.kept.lock().unwrap().places.keys().copied().collect()
    }

    /// Une fenêtre de cinq : chaque résultat est demandé cinq fois, calculé une seule, et rendu à la cinquième.
    #[test]
    fn a_result_goes_at_its_last_use() {
        let (step, calls) = doubles(&[5], 5);
        for n in 0..100_usize {
            for near in n.saturating_sub(2)..n + 3 {
                assert_eq!(*step.get(near), 2 * near.min(99));
            }
            let still: Vec<_> = held(&step).into_iter().filter(|&k| k > 1 && k < 98).collect();
            assert_eq!(still, (n.saturating_sub(1).max(2)..(n + 3).min(98)).collect::<Vec<_>>(), "après l'image {n}");
        }
        assert_eq!(calls.load(Ordering::SeqCst), 100);
    }

    /// Quand on ne sait pas combien de fois on les demandera, on garde les derniers, puis les plus proches.
    #[test]
    fn without_a_count_the_nearest_results_stay() {
        let (step, calls) = doubles(&[usize::MAX], 24);
        (0..100).for_each(|n| assert_eq!([*step.get(n), *step.get(n)], [2 * n; 2]));
        assert_eq!((calls.load(Ordering::SeqCst), held(&step)), (100, (76..100).collect()));
        // Joué à l'envers, le film n'emplit pas la mémoire, et l'étape n'en calcule pas davantage.
        (0..99).rev().for_each(|n| assert_eq!([*step.get(n), *step.get(n + 1)], [2 * n, 2 * n + 2]));
        assert_eq!((calls.load(Ordering::SeqCst), held(&step)), (100 + 76, (0..24).collect()));
        // Et quand on saute ailleurs, ceux d'avant s'en vont.
        step.get(60);
        assert_eq!(held(&step), [60]);
    }

    /// Un résultat demandé une fois de trop se refait, et c'est toujours le même.
    #[test]
    fn a_result_asked_once_more_is_computed_again() {
        let (step, calls) = doubles(&[1, 2], 24);
        assert_eq!([8, 8, 9, 9, 9].map(|n| *step.get(n)), [16, 16, 18, 18, 18]);
        assert_eq!((calls.load(Ordering::SeqCst), held(&step)), (4, vec![9]));
    }
}
