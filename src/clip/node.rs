//! Une étape du calcul : elle produit ses résultats à la demande, et garde les derniers.
//!
//! C'est qu'on les lui redemandera. Une moyenne de cinq images relit chacune d'elles cinq fois, et
//! plusieurs étapes partent souvent de la même. Sans mémoire, tout se referait à chaque demande, et le
//! travail des étapes d'avant avec lui.
//!
//! Quand deux fils demandent ensemble le même résultat, un seul le calcule, et l'autre attend.

use super::profile;
use std::collections::BTreeMap;
use std::panic::Location;
use std::sync::{Arc, Mutex, OnceLock};

/// Combien de résultats garde une étape. C'est assez pour les fenêtres de QTGMC, quatre images au plus
/// de part et d'autre, même quand 24 images se calculent à la fois : en garder 36 n'accélère rien, et
/// prend moitié plus de mémoire (`docs/arm.md`).
const KEPT: usize = 24;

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
    Arc::new(Computed { len, compute, kept: Mutex::default(), site: Location::caller() })
}

struct Computed<T, F> {
    len: usize,
    compute: F,
    kept: Mutex<BTreeMap<usize, Place<T>>>,
    /// La ligne qui a créé l'étape, pour le relevé des temps.
    site: &'static Location<'static>,
}

/// La place d'un résultat, vide tant qu'un fil le calcule.
type Place<T> = Arc<OnceLock<Arc<T>>>;

impl<T, F> Computed<T, F> {
    /// La place du résultat `n`, prise au besoin sur les plus anciens : le rendu avance dans le temps,
    /// et ne revient guère en arrière. Sauf chez un hôte qui joue le film à l'envers : `n` est alors le
    /// plus ancien, et c'est par l'autre bout qu'on oublie, avec un peu de retard.
    fn place(&self, n: usize) -> Place<T> {
        let mut kept = self.kept.lock().unwrap();
        if let Some(place) = kept.get(&n) {
            return place.clone();
        }
        let place = Place::default();
        kept.insert(n, place.clone());
        while kept.len() > KEPT && kept.first_key_value().is_some_and(|(&first, _)| first != n) {
            kept.pop_first();
        }
        while kept.len() > 2 * KEPT {
            kept.pop_last();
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
        let place = self.place(n);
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

    #[test]
    fn results_are_computed_once_and_the_oldest_forgotten() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let double = node(100, move |n| {
            counter.fetch_add(1, Ordering::SeqCst);
            n * 2
        });
        for n in 0..KEPT + 2 {
            assert_eq!([*double.get(n), *double.get(n)], [n * 2; 2]);
        }
        assert_eq!(calls.load(Ordering::SeqCst), KEPT + 2);
        double.get(2);
        assert_eq!(calls.load(Ordering::SeqCst), KEPT + 2, "le troisième résultat est encore là");
        double.get(0);
        assert_eq!(calls.load(Ordering::SeqCst), KEPT + 3, "le premier a été oublié");
    }

    /// Joué à l'envers, un film n'emplit pas la mémoire, et l'étape n'en calcule pas davantage.
    #[test]
    fn a_step_also_forgets_when_the_film_runs_backwards() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let compute = move |n: usize| (counter.fetch_add(1, Ordering::SeqCst), n).1;
        let step = Computed { len: 500, compute, kept: Mutex::default(), site: Location::caller() };
        for n in (0..500).rev() {
            assert_eq!([*step.get(n), *step.get(n + 1)], [n, (n + 1).min(499)]);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 500);
        assert!(step.kept.lock().unwrap().len() <= 2 * KEPT);
    }
}
