//! Une étape du calcul : elle produit ses résultats à la demande, et garde les derniers.
//!
//! C'est qu'on les lui redemandera. Une moyenne de cinq images relit chacune d'elles cinq fois, et
//! plusieurs étapes partent souvent de la même. Sans mémoire, tout se referait à chaque demande, et le
//! travail des étapes d'avant avec lui.
//!
//! Quand deux fils demandent ensemble le même résultat, un seul le calcule, et l'autre attend.

use super::{profile, usual_requests};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::Location;
use std::sync::{Arc, Mutex, OnceLock};

/// Combien de résultats garde une étape, au moins et au plus.
///
/// Elle en garde d'abord autant qu'on mène d'images de front, car chacune en est à un autre point du calcul,
/// mais huit au moins, car toutes regardent leurs voisines. S'il en faut davantage, elle l'apprend : quand on
/// lui redemande un résultat qu'elle vient d'oublier, elle en garde désormais assez pour que cela n'arrive
/// plus. Les caches de VapourSynth grandissent de même.
///
/// Vingt-quatre suffisent aux fenêtres de QTGMC, quatre images au plus de part et d'autre, même quand 24
/// images se calculent à la fois : en garder 36 n'accélère rien, et prend moitié plus de mémoire
/// (`docs/arm.md`).
const LEAST: usize = 8;
const MOST: usize = 24;

/// Et quand la mémoire a manqué (`sparing`). Une étape qui en voudrait davantage l'apprendra : l'ensemble en garde
/// alors moitié moins, au prix de quelques résultats refaits.
const FEWEST: usize = 4;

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
    let room = if SPARING.get() { FEWEST } else { usual_requests().clamp(LEAST, MOST) };
    Arc::new(Computed { len, compute, kept: Mutex::new(Kept::new(room)), site: Location::caller() })
}

thread_local! {
    static SPARING: Cell<bool> = const { Cell::new(false) };
}

/// Ce que rend `build`, dont les étapes, créées dans ce fil, garderont peu de résultats.
pub fn sparing<T>(build: impl FnOnce() -> T) -> T {
    SPARING.set(true);
    let built = build();
    SPARING.set(false);
    built
}

struct Computed<T, F> {
    len: usize,
    compute: F,
    kept: Mutex<Kept<T>>,
    /// La ligne qui a créé l'étape, pour le relevé des temps.
    site: &'static Location<'static>,
}

/// La place d'un résultat, vide tant qu'un fil le calcule.
type Place<T> = Arc<OnceLock<Arc<T>>>;

/// Ce qu'une étape garde de ses derniers résultats.
struct Kept<T> {
    places: BTreeMap<usize, Place<T>>,
    /// Les rangs de ceux qu'elle vient d'oublier.
    forgotten: BTreeSet<usize>,
    /// Combien elle en garde.
    room: usize,
}

impl<T> Kept<T> {
    fn new(room: usize) -> Self {
        Kept { places: BTreeMap::new(), forgotten: BTreeSet::new(), room }
    }

    /// La place du résultat `n`, prise au besoin sur les plus anciens : le rendu avance dans le temps,
    /// et ne revient guère en arrière. Sauf chez un hôte qui joue le film à l'envers : `n` est alors le
    /// plus ancien, et c'est par l'autre bout qu'on oublie, avec un peu de retard.
    fn place(&mut self, n: usize) -> Place<T> {
        if let Some(place) = self.places.get(&n) {
            return place.clone();
        }
        if self.forgotten.contains(&n) {
            // Il serait encore là, si l'on avait gardé tous ceux qui l'ont suivi.
            let needed = self.places.range(n..).count() + self.forgotten.range(n..).count();
            self.room = needed.clamp(self.room, MOST);
        }
        let place = Place::default();
        self.places.insert(n, place.clone());
        while self.places.len() > self.room && self.places.first_key_value().is_some_and(|(&first, _)| first != n) {
            self.forgotten.extend(self.places.pop_first().map(|(k, _)| k));
        }
        while self.places.len() > 2 * self.room {
            self.forgotten.extend(self.places.pop_last().map(|(k, _)| k));
        }
        self.forgotten.retain(|&k| k != n && k.abs_diff(n) <= MOST);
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
        let place = self.kept.lock().unwrap().place(n);
        let compute = || Arc::new((self.compute)(n));
        if profile::enabled() {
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

    /// Une étape de `len` résultats, chacun le double de son rang, et combien elle en a calculé. Elle commence par
    /// en garder huit, sur toutes les machines.
    fn doubles(len: usize) -> (Computed<usize, impl Fn(usize) -> usize>, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let compute = move |n: usize| (counter.fetch_add(1, Ordering::SeqCst), 2 * n).1;
        (Computed { len, compute, kept: Mutex::new(Kept::new(LEAST)), site: Location::caller() }, calls)
    }

    #[test]
    fn results_are_computed_once_and_the_oldest_forgotten() {
        let (step, calls) = doubles(100);
        for n in 0..LEAST + 2 {
            assert_eq!([*step.get(n), *step.get(n)], [2 * n; 2]);
        }
        assert_eq!(calls.load(Ordering::SeqCst), LEAST + 2);
        step.get(2);
        assert_eq!(calls.load(Ordering::SeqCst), LEAST + 2, "le troisième résultat est encore là");
        step.get(0);
        assert_eq!(calls.load(Ordering::SeqCst), LEAST + 3, "le premier a été oublié");
    }

    /// On relit chaque résultat quand les `window` suivants sont faits.
    #[test]
    fn a_step_learns_how_many_results_to_keep() {
        for window in [LEAST - 1, LEAST, 13, MOST - 1, MOST + 6] {
            let (step, calls) = doubles(500);
            for n in 0..500 {
                step.get(n);
                if n >= window {
                    assert_eq!(*step.get(n - window), 2 * (n - window));
                }
            }
            let (again, kept) = (calls.load(Ordering::SeqCst) - 500, step.kept.lock().unwrap());
            if window < MOST {
                // Une seule leçon suffit. Restent à refaire ceux qu'on avait oubliés avant elle.
                assert_eq!((kept.room, again), (window + 1, (window + 1).saturating_sub(LEAST)));
            } else {
                // Une fenêtre trop large pour elle lui fait tout refaire, sans emplir la mémoire.
                assert!(kept.places.len() <= MOST + 1 && kept.forgotten.len() <= 2 * MOST + 1);
            }
        }
    }

    /// Joué à l'envers, un film n'emplit pas la mémoire, et l'étape n'en calcule pas davantage.
    #[test]
    fn a_step_also_forgets_when_the_film_runs_backwards() {
        let (step, calls) = doubles(500);
        for n in (0..500).rev() {
            assert_eq!([*step.get(n), *step.get(n + 1)], [n, (n + 1).min(499)].map(|n| 2 * n));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 500);
        assert!(step.kept.lock().unwrap().places.len() <= 2 * LEAST);
    }
}
