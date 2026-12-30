//! Ce qu'une étape a à garder : ses résultats, jusqu'à leur dernier usage.
//!
//! Une moyenne de cinq images relit chacune cinq fois ; un flou, posé sur un autre, ne lit la sienne
//! qu'une fois. L'étape qu'on interroge n'en sait rien, et garderait tout, au cas où. Avec seize fils,
//! une cassette y prenait un gigaoctet, et le 4K en prendrait vingt.
//!
//! On monte donc la chaîne deux fois. D'abord sur des images minuscules, dont on calcule quelques-unes
//! en notant les demandes ([`Uses::noted`]) ; puis pour de bon, en disant à chaque étape ce qu'on a vu
//! ([`Uses::told_to`]).
//!
//! VapourSynth demande à chaque filtre de déclarer ce qu'il lira, et ne garde rien d'un clip qu'on ne
//! lit qu'une fois. Ici, rien à déclarer, ni à oublier de corriger : on regarde faire. Et si l'on
//! s'était trompé, on referait un résultat, ou on le garderait trop longtemps. Les images, elles, n'en
//! dépendent pas.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::mem::take;
use std::panic::Location;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// À combien de rangs garder les résultats, quand on n'en sait rien.
const UNTOLD: usize = 24;

/// Et pendant la répétition : assez pour qu'aucun ne se refasse, car ce serait redemander ceux dont il vient.
const REHEARSED: usize = 32;

/// Une étape parmi celles d'une chaîne : la ligne qui l'a créée, et son tour, car une ligne en crée
/// souvent plusieurs.
type Step = (&'static Location<'static>, usize);

/// Ce qu'on a vu faire à chaque étape d'une chaîne.
#[derive(Clone, Default)]
pub struct Uses(BTreeMap<Step, Habit>);

/// Ce qu'on demande à une étape, d'ordinaire.
#[derive(Clone, Debug, PartialEq)]
struct Habit {
    /// Combien de fois chaque résultat. Ce n'est pas le même nombre pour tous : quand on ne rend qu'une image sur
    /// deux, ceux de rang impair servent moins. Mais le dessin se répète, et en voici un tour.
    asked: Arc<[usize]>,
    /// De combien de rangs, au plus, on revient en arrière.
    back: usize,
    /// De combien on avance, à chaque image rendue.
    pace: usize,
}

/// Les demandes que reçoit une étape pendant la répétition.
#[derive(Default)]
pub(super) struct Tally {
    /// Combien elle a de résultats, et combien de fois on a demandé chacun.
    len: usize,
    asked: BTreeMap<usize, usize>,
    /// Le rang le plus haut, et de combien on en est revenu.
    highest: usize,
    back: usize,
}

impl Tally {
    pub(super) fn note(&mut self, n: usize) {
        *self.asked.entry(n).or_default() += 1;
        self.highest = self.highest.max(n);
        self.back = self.back.max(self.highest - n);
    }
}

/// Ce que doit savoir une étape qui se crée.
pub(super) struct Known {
    habit: Habit,
    /// Sur combien d'images s'étalent celles qu'on calcule en même temps. Chez un hôte, cela change à chaque demande.
    span: Arc<AtomicUsize>,
    /// Pendant la répétition, où noter les demandes.
    pub tally: Option<Arc<Mutex<Tally>>>,
}

impl Known {
    /// Rien, sinon la place qu'on lui donne : elle garde ce qu'elle a fait de plus proche.
    pub(super) fn only(room: usize) -> Known {
        Known::with([usize::MAX].into(), room, 0, Arc::default())
    }

    /// Les images en cours et `more` autres, si souvent qu'on les demande.
    pub(super) fn last(more: usize, span: Arc<AtomicUsize>) -> Known {
        Known::with([usize::MAX].into(), more, 1, span)
    }

    pub(super) fn with(asked: Arc<[usize]>, back: usize, pace: usize, span: Arc<AtomicUsize>) -> Known {
        Known { habit: Habit { asked, back, pace }, span, tally: None }
    }

    /// Combien de demandes recevra d'ordinaire le résultat `n`.
    pub(super) fn usual(&self, n: usize) -> usize {
        self.habit.asked[n % self.habit.asked.len()]
    }

    /// À combien de rangs de celui qu'on demande elle garde les autres. Pendant que se calcule la première des images
    /// en cours, la dernière est loin devant. Et chacune demande ses résultats dans l'ordre qu'elle veut : il faut
    /// compter une image de plus.
    pub(super) fn room(&self) -> usize {
        self.habit.back + self.habit.pace * (self.span.load(Ordering::Relaxed) + 1)
    }
}

/// La chaîne qui se monte dans ce fil.
#[derive(Default)]
struct Rising {
    uses: Uses,
    /// Sur combien d'images s'étaleront celles qu'on calculera en même temps.
    span: Arc<AtomicUsize>,
    /// Pendant la répétition : chaque étape, et les demandes qu'elle reçoit.
    tallies: Option<Vec<(Step, Arc<Mutex<Tally>>)>>,
    /// Combien d'étapes chaque ligne a déjà créées.
    turns: BTreeMap<&'static Location<'static>, usize>,
}

thread_local! {
    static RISING: RefCell<Rising> = RefCell::default();
}

impl Uses {
    /// Note ce qu'on demande à chaque étape d'une chaîne. `play` la monte, en fait jouer un extrait, et dit combien
    /// elle a d'images ; ou rien, s'il n'a pas pu. Le dessin des demandes se répète tous les `period` rangs.
    pub fn noted(period: usize, play: impl FnOnce() -> Option<usize>) -> Uses {
        let (played, risen) = raise(Rising { tallies: Some(Vec::new()), ..Rising::default() }, play);
        let habit = |tally: &Tally, out: usize| {
            let mut asked = vec![0; period];
            for (&n, &times) in &tally.asked {
                // Aux bords de l'extrait, il en manque : le bon compte est le plus grand.
                asked[n % period] = times.max(asked[n % period]);
            }
            // Un résultat qu'on n'a pas vu demander : s'il l'est un jour, on le gardera tant qu'il y a de la place.
            let asked = asked.into_iter().map(|times| if times == 0 { usize::MAX } else { times }).collect();
            Habit { asked, back: tally.back, pace: tally.len.div_ceil(out) }
        };
        let steps = played.zip(risen.tallies).into_iter().flat_map(|(out, steps)| {
            steps.into_iter().map(move |(step, tally)| (step, habit(&tally.lock().unwrap(), out)))
        });
        Uses(steps.collect())
    }

    /// Ce que monte `build`, où les images qu'on calcule en même temps s'étaleront sur `span` : chaque étape sait ce
    /// qu'elle a à garder.
    pub fn told_to<T>(&self, span: &Arc<AtomicUsize>, build: impl FnOnce() -> T) -> T {
        raise(Rising { uses: self.clone(), span: span.clone(), ..Rising::default() }, build).0
    }
}

/// Ce que rend `build`, et ce qu'est devenue la chaîne `rising` pendant qu'il la montait.
fn raise<T>(rising: Rising, build: impl FnOnce() -> T) -> (T, Rising) {
    /// Une panique aussi remet tout en place.
    struct Before(Rising);
    impl Drop for Before {
        fn drop(&mut self) {
            RISING.set(take(&mut self.0));
        }
    }
    let _before = Before(RISING.replace(rising));
    let built = build();
    (built, RISING.take())
}

/// Ce que doit savoir l'étape de `len` résultats que crée la ligne `site`.
pub(super) fn known(site: &'static Location<'static>, len: usize) -> Known {
    RISING.with_borrow_mut(|rising| {
        let turn = rising.turns.entry(site).or_default();
        let step = (site, *turn);
        *turn += 1;
        if let Some(tallies) = &mut rising.tallies {
            let tally = Arc::new(Mutex::new(Tally { len, ..Tally::default() }));
            tallies.push((step, tally.clone()));
            return Known { tally: Some(tally), ..Known::only(REHEARSED) };
        }
        let habit = rising.uses.0.get(&step).cloned();
        habit.map_or(Known::only(UNTOLD), |habit| Known { habit, span: rising.span.clone(), tally: None })
    })
}

#[cfg(test)]
mod tests {
    use super::super::{Node, node};
    use super::*;
    use crate::qtgmc::{Inject, rehearsal, resolve};
    use crate::test_film::{FILM, settings};
    use std::panic::catch_unwind;
    use std::thread;

    /// Une chaîne de trois étapes : la deuxième lit chaque résultat de la première avec ses deux voisins, et la
    /// troisième, un sur trois de la deuxième.
    fn chain() -> Node<usize> {
        let numbers = node(300, |n| n);
        let sums = node(300, move |n| (n.max(1) - 1..n + 2).map(|k| *numbers.get(k)).sum::<usize>());
        node(100, move |n| *sums.get(3 * n))
    }

    fn play(chain: Node<usize>) -> Option<usize> {
        (40..50).for_each(|n| assert_eq!(*chain.get(n), 9 * n));
        Some(chain.len())
    }

    #[test]
    fn a_rehearsal_notes_what_is_asked_of_each_step() {
        let habit = |asked: &[usize], back, pace| Habit { asked: asked.into(), back, pace };
        let noted = Uses::noted(3, || play(chain())).0;
        let never = usize::MAX;
        let expected = [habit(&[1; 3], 0, 3), habit(&[1, never, never], 0, 3), habit(&[1; 3], 0, 1)];
        assert_eq!(noted.values().cloned().collect::<Vec<_>>(), expected);
        // Une moyenne de cinq images relit chacune cinq fois, et revient chaque fois de quatre rangs, ou de trois
        // quand elle les prend dans l'ordre.
        let average = || {
            let numbers = node(100, |n| n);
            node(100, move |n| (n - 2..n + 3).map(|k| *numbers.get(k)).sum::<usize>() / 5)
        };
        let noted = Uses::noted(2, || {
            let average = average();
            (40..60).for_each(|n| assert_eq!(*average.get(n), n));
            Some(100)
        });
        assert_eq!(noted.0.into_values().next(), Some(habit(&[5; 2], 3, 1)));
        // Ce que fait un autre fil ne regarde pas cette chaîne, et une répétition manquée n'apprend rien.
        assert!(Uses::noted(2, || thread::spawn(|| play(chain())).join().unwrap()).0.is_empty());
        assert!(Uses::noted(2, || play(chain()).and(None)).0.is_empty());
    }

    /// Même avec les réglages qui regardent le plus loin, la répétition garde tout ce qu'on lui redemande.
    #[test]
    fn nothing_is_made_twice_in_a_rehearsal() {
        let far = "TR0=2 TR1=2 TR2=3 SLMode=2 SLRad=3 NoiseProcess=1 NoiseTR=2";
        let blur = "ShutterBlur=3 ShutterAngleOut=360";
        for (more, most) in [
            ("SourceMatch=3 MatchTR2=2 Lossless=2", 27),
            ("FPSDivisor=2 SourceMatch=3 MatchTR2=2 Lossless=2", 27),
            ("InputType=1", 16),
            ("InputType=2", 17),
        ] {
            let words = [far, blur, more].into_iter().flat_map(|words| words.split(' '));
            let given: Vec<_> = words.filter_map(|word| word.split_once('=')).collect();
            let uses = rehearsal::uses::<u8>(FILM, &Inject::default(), &resolve(&settings(&given)).unwrap());
            let back = uses.0.values().map(|habit| habit.back).max();
            assert_eq!(back, Some(most), "{more}");
            assert!(most < REHEARSED);
        }
    }

    /// Chaque étape apprend ce qu'on a noté d'elle, et la place qu'il lui faut selon le nombre d'images de front.
    #[test]
    fn each_step_is_told_its_own_habit() {
        let site = Location::caller();
        let habit = |times, back, pace| Habit { asked: Arc::new([times]), back, pace };
        let uses = Uses(BTreeMap::from([((site, 0), habit(3, 4, 1)), ((site, 1), habit(5, 6, 2))]));
        let span = Arc::new(AtomicUsize::new(0));
        let told = |at_once| {
            span.store(at_once, Ordering::Relaxed);
            uses.told_to(&span, || [0; 3].map(|_| known(site, 100)).map(|known| (known.usual(0), known.room())))
        };
        assert_eq!(told(1), [(3, 6), (5, 10), (usize::MAX, UNTOLD)]);
        assert_eq!(told(24), [(3, 29), (5, 56), (usize::MAX, UNTOLD)]);
        // Hors de toute chaîne, une étape ne sait rien, même après une panique.
        assert!(catch_unwind(|| uses.told_to(&span, || panic!("exprès"))).is_err());
        assert_eq!(known(site, 100).room(), UNTOLD);
    }
}
