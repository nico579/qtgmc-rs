//! Les images en cours, chez un hôte qui en demande plusieurs à la fois.
//!
//! VapourSynth en demande autant que la machine a de fils, et elles arrivent dans le désordre. Celle du fond attend
//! encore sa source que d'autres, dix rangs plus loin, sont déjà finies. Si la chaîne ne regardait que ces dernières,
//! elle oublierait ce qu'il faut à la première. Il faudrait le refaire, donc refaire d'abord ce dont il vient, et de
//! proche en proche tout ce qui précède.
//!
//! On note donc chaque image, depuis sa demande jusqu'à sa fin ([`Flight`]) : les étapes gardent ce qui sert de la
//! première à la dernière, et l'avance se compte à partir de la première.
//!
//! L'hôte peut aussi en demander plus que la machine n'en calcule, ou que la mémoire n'en porte. Chacune passe alors à
//! son tour ([`Turns`]).

use super::lock;
use std::mem::take;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

/// Un passage du film, dont l'hôte demande des images proches les unes des autres.
pub struct Flight {
    state: Mutex<State>,
    /// Sur combien d'images s'étalent celles en cours. Les étapes y lisent ce qu'elles ont à garder.
    span: Arc<AtomicUsize>,
}

struct State {
    /// Les images qu'attend l'hôte, depuis qu'il les a demandées.
    asked: Vec<usize>,
    /// Celles à calculer d'avance, que personne n'a commencées. S'il en demande une, il la fera lui-même.
    due: Vec<usize>,
    /// Celles qu'on calcule d'avance. Après un saut, il en reste parfois de l'ancien endroit.
    early: Vec<usize>,
    /// Combien il en a attendu à la fois, au plus. Entre le moment où un de ses fils choisit une image et celui où il
    /// la demande, les autres peuvent en avoir fini autant.
    crowd: usize,
    /// La dernière qu'il a demandée.
    last: usize,
    /// La première que personne n'a encore demandée ni lancée.
    next: usize,
    /// De combien il avance d'une demande à l'autre. La première n'en dit rien : jusqu'à la deuxième, c'est zéro.
    step: usize,
}

impl State {
    fn at(n: usize) -> State {
        State { asked: Vec::new(), due: Vec::new(), early: Vec::new(), crowd: 1, last: n, next: n + 1, step: 0 }
    }

    /// La première image que l'hôte attend, ou qu'il demandera ensuite, et la dernière qu'on ait lancée.
    fn ends(&self) -> (usize, usize) {
        let first = self.asked.iter().copied().fold(self.last + 1, usize::min);
        let last = self.asked.iter().copied().fold(self.next - 1, usize::max);
        (first, last.max(first))
    }
}

impl Flight {
    pub fn new() -> Flight {
        Flight { state: Mutex::new(State::at(0)), span: Arc::new(AtomicUsize::new(1)) }
    }

    pub fn span(&self) -> &Arc<AtomicUsize> {
        &self.span
    }

    /// L'hôte y attend-il une image ?
    pub fn is_awaited(&self) -> bool {
        !lock(&self.state).asked.is_empty()
    }

    /// Reste-t-il à faire une des images lancées `launch` ?
    pub fn is_due(&self, launch: &[usize]) -> bool {
        lock(&self.state).due.iter().any(|n| launch.contains(n))
    }

    /// De combien l'hôte avance d'une demande à l'autre.
    pub fn step(&self) -> usize {
        lock(&self.state).step.max(1)
    }

    /// La première image en cours, et la dernière.
    pub fn ends(&self) -> (usize, usize) {
        lock(&self.state).ends()
    }

    /// L'image `n` est-elle à moins de `far` images de celles-ci ?
    pub fn touches(&self, n: usize, far: usize) -> bool {
        let (first, last) = self.ends();
        first < n + far && n < last + far
    }

    /// L'hôte demande l'image `n`, sur `len`. Rend celles qu'il convient de lancer, à `ahead` rangs au plus de la
    /// première qu'il attend.
    ///
    /// Elles suivent son pas : quand un filtre placé après nous ne garde qu'une image sur deux, on ne calcule pas les
    /// autres. À la première demande, il n'y en a aucune, car un curseur qu'on promène saute partout, et l'on n'a pas
    /// payé pour un film que personne ne regarde. De même quand il revient sur ses pas : on repart de là.
    pub fn ask(&self, n: usize, ahead: usize, len: usize) -> Vec<usize> {
        let mut state = lock(&self.state);
        let back = state.asked.is_empty() && n < state.last;
        state.step = gcd(state.step, n.abs_diff(state.last));
        state.last = n;
        if back {
            state.due.clear();
        }
        state.next = if back { n + 1 } else { state.next.max(n + 1) };
        state.asked.push(n);
        remove(&mut state.due, n);
        state.crowd = state.crowd.max(state.asked.len());
        let end = (state.ends().0 + 1 + ahead).min(len);
        let mut launch = Vec::new();
        if state.step > 0 && !back {
            let from = n + (state.next - n).next_multiple_of(state.step);
            launch.extend((from..end).step_by(state.step));
        }
        // Par petits lots : un fil réemploie ce qu'il vient de calculer pour l'image d'avant.
        if launch.len() < batch(ahead) && end < len {
            launch.clear();
        }
        state.next = launch.last().map_or(state.next, |last| last + 1);
        state.due.extend(&launch);
        self.measure(&state);
        launch
    }

    /// L'hôte a l'image `n`, ou n'en veut plus.
    pub fn done(&self, n: usize) {
        let mut state = lock(&self.state);
        remove(&mut state.asked, n);
        self.measure(&state);
    }

    /// Calcule d'avance l'image `n`, si elle est encore due. Une tâche attend parfois longtemps qu'un fil se libère, et
    /// referait une image que l'hôte a déjà eue, ou dont il ne veut plus.
    pub fn early<T>(&self, n: usize, compute: impl FnOnce() -> T) -> Option<T> {
        let mut state = lock(&self.state);
        if !remove(&mut state.due, n) {
            return None;
        }
        state.early.push(n);
        self.measure(&state);
        drop(state);
        let computed = compute();
        let mut state = lock(&self.state);
        remove(&mut state.early, n);
        self.measure(&state);
        Some(computed)
    }

    /// Renonce aux images lancées d'avance : elles ne serviront pas.
    pub fn give_up(&self) {
        let mut state = lock(&self.state);
        state.next = state.asked.iter().copied().fold(state.last, usize::max) + 1;
        state.due.clear();
        self.measure(&state);
    }

    /// Le film reprend à l'image `n`.
    pub fn restart(&self, n: usize) {
        let mut state = lock(&self.state);
        *state = State { early: take(&mut state.early), ..State::at(n) };
        self.measure(&state);
    }

    fn measure(&self, state: &State) {
        let (first, last) = state.ends();
        let first = state.early.iter().copied().fold(first, usize::min);
        let last = state.early.iter().copied().fold(last, usize::max);
        self.span.store(last - first + state.crowd, Ordering::Relaxed);
    }
}

/// Combien d'images de suite confier à un fil.
pub fn batch(ahead: usize) -> usize {
    (ahead / rayon::current_num_threads()).max(1)
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Combien d'images calculer ensemble, outre la première.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// De quoi occuper la machine. C'est aussi l'avance qu'on prend.
    pub ahead: usize,
    /// Ce qu'en porte la mémoire, si elles se suivent.
    pub purse: usize,
}

/// L'accès au calcul.
pub struct Turns {
    queue: Mutex<Queue>,
    /// Une image vient de finir.
    over: Condvar,
    /// À partir de quelle distance deux images n'ont plus rien de commun.
    apart: usize,
}

/// Une image, et le passage où elle se trouve.
type Place = (usize, usize);

struct Queue {
    limits: Limits,
    computed: Vec<Place>,
    waiting: Vec<Place>,
}

impl Queue {
    /// Est-ce à l'image `n` du passage `here` ? Trois raisons d'attendre.
    ///
    /// Il y en a devant elle de quoi occuper tous les fils. Ou bien la première de son passage est à plus de `reach`
    /// rangs : on garde tout ce qui les sépare, et la mémoire grossirait sans que rien n'aille plus vite. Ou bien c'est
    /// la mémoire qui manque : une image en coûte d'autant plus qu'elle est loin des autres, jusqu'à ce qu'elle n'ait
    /// plus rien de commun avec elles.
    fn admits(&self, (here, n): Place, reach: usize, apart: usize) -> bool {
        let before = || self.computed.iter().chain(&self.waiting).filter(|&&(_, other)| other < n);
        let behind = before().any(|&(place, other)| place == here && n - other > reach);
        let mut together: Vec<usize> = self.computed.iter().chain(before()).map(|&(_, other)| other).collect();
        together.push(n);
        together.sort_unstable();
        let weight: usize = together.windows(2).map(|two| (two[1] - two[0]).min(apart)).sum();
        before().count() < rayon::current_num_threads() && !behind && weight <= self.limits.purse
    }
}

/// Une image qu'on calcule, jusqu'à ce qu'on oublie ceci.
pub struct Turn<'a>(&'a Turns, Place);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        remove(&mut lock(&self.0.queue).computed, self.1);
        self.0.over.notify_all();
    }
}

impl Turns {
    pub fn new(limits: Limits, apart: usize) -> Turns {
        let queue = Queue { limits, computed: Vec::new(), waiting: Vec::new() };
        Turns { queue: Mutex::new(queue), over: Condvar::new(), apart }
    }

    pub fn limits(&self) -> Limits {
        lock(&self.queue).limits
    }

    /// Désormais, au plus `ahead` images avec la première.
    pub fn restrict(&self, ahead: usize) {
        lock(&self.queue).limits = Limits { ahead, purse: ahead };
    }

    /// Une image qu'on calcule d'avance n'attend pas.
    pub fn join(&self, place: Place) -> Turn<'_> {
        lock(&self.queue).computed.push(place);
        Turn(self, place)
    }

    /// Attend le tour d'une image dont on a réuni la source. Celles d'avant ont la leur aussi : elles finiront.
    pub fn wait(&self, place: Place, reach: usize) -> Turn<'_> {
        let mut queue = lock(&self.queue);
        queue.waiting.push(place);
        while !queue.admits(place, reach, self.apart) {
            queue = self.over.wait(queue).unwrap_or_else(PoisonError::into_inner);
        }
        remove(&mut queue.waiting, place);
        queue.computed.push(place);
        Turn(self, place)
    }
}

/// Ôte `gone` de la liste. Y était-il ?
fn remove<T: PartialEq>(list: &mut Vec<T>, gone: T) -> bool {
    let place = list.iter().position(|kept| *kept == gone);
    place.map(|i| list.swap_remove(i)).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::Duration;

    /// Les étapes gardent de quoi servir de la première image en cours à la dernière. Finies d'avance ou non, celles
    /// que l'hôte n'a pas encore demandées en sont.
    #[test]
    fn the_steps_remember_as_far_as_the_first_frame() {
        let flight = Flight::new();
        let seen = || (flight.span().load(Ordering::Relaxed), flight.ends());
        flight.restart(10);
        assert_eq!((flight.ask(10, 4, 1000), seen()), (vec![], (1, (10, 10))));
        flight.done(10);
        assert_eq!((flight.ask(11, 4, 1000), seen()), (vec![12, 13, 14, 15], (5, (11, 15))));
        flight.done(11);
        assert_eq!(seen(), (4, (12, 15)));
        // La suite, pendant que la douzième attend encore sa source.
        assert_eq!(flight.ask(12, 3, 1000), []);
        for n in 13..20 {
            flight.ask(n, 3, 1000);
            flight.done(n);
        }
        assert_eq!(seen(), (7 + 2, (12, 19)));
        flight.done(12);
        assert_eq!(seen(), (2, (20, 20)));
        // L'hôte demande la vingt et unième avant qu'on l'ait commencée : il la fera lui-même.
        assert_eq!(flight.ask(20, 3, 1000), [21, 22, 23]);
        flight.ask(21, 3, 1000);
        assert_eq!((flight.early(21, || ()), flight.is_due(&[21, 23])), (None, true));
        // Un saut, pendant qu'on calcule encore une image de l'ancien endroit. On n'en commence plus d'autre là-bas.
        let far = || (flight.restart(90), seen()).1;
        assert_eq!(flight.early(22, far), Some((91 - 22 + 1, (91, 91))));
        assert_eq!((flight.early(23, || ()), seen()), (None, (1, (91, 91))));
        flight.restart(19);
        assert!(flight.touches(29, 10) && flight.touches(11, 10));
        assert!(!flight.touches(30, 10) && !flight.touches(10, 10));
    }

    /// L'avance suit le pas de l'hôte, que ses fils demandent ou non dans l'ordre. S'il revient en arrière, elle
    /// attend de voir la suite, et repart de là.
    #[test]
    fn the_lead_keeps_step_with_the_host() {
        let launched = |asked: &[usize], threads: usize| {
            let flight = Flight::new();
            flight.restart(asked[0]);
            let mut launched = Vec::new();
            for (i, &n) in asked.iter().enumerate() {
                launched.extend(flight.ask(n, 6, 1000));
                if i + 1 >= threads {
                    flight.done(asked[i + 1 - threads]);
                }
            }
            launched
        };
        rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap().install(|| {
            assert_eq!(launched(&[100, 101], 1), [102, 103, 104, 105, 106, 107]);
            assert_eq!(launched(&[100, 102, 104], 1), [104, 106, 108, 110]);
            assert_eq!(launched(&[106, 102, 104, 100, 110], 4), [108]);
            assert_eq!(launched(&[100, 99, 98, 97], 1), []);
            assert_eq!(launched(&[100, 101, 98], 1), [102, 103, 104, 105, 106, 107]);
            assert_eq!(launched(&[100, 101, 98, 99], 1)[6..], [100, 101, 102, 103, 104, 105]);
        });
    }

    /// Une image attend son tour quand tous les fils sont pris, quand elle est loin de la première, ou quand la mémoire
    /// n'en porterait pas une de plus.
    #[test]
    fn frames_wait_for_their_turn() {
        let admits = |purse, computed: &[Place], waiting: &[Place], place| {
            let (computed, waiting) = (computed.to_vec(), waiting.to_vec());
            Queue { limits: Limits { ahead: 2, purse }, computed, waiting }.admits(place, 6, 14)
        };
        rayon::ThreadPoolBuilder::new().num_threads(3).build().unwrap().install(|| {
            assert!(admits(100, &[(0, 10), (0, 11)], &[], (0, 12)));
            assert!(!admits(100, &[(0, 10), (0, 11)], &[(0, 12)], (0, 13)));
            assert!(admits(100, &[(0, 10), (0, 11), (0, 12)], &[(0, 13)], (0, 9)));
            assert!(admits(100, &[(0, 10)], &[], (0, 16)) && !admits(100, &[(0, 10)], &[], (0, 17)));
            // Loin des autres, elle coûte autant que quatorze qui se suivent.
            assert!(admits(14, &[(0, 10)], &[], (1, 5000)));
            assert!(!admits(27, &[(0, 10), (1, 300)], &[], (2, 200)));
            assert!(admits(28, &[(0, 10), (1, 300)], &[], (2, 200)));
            // La première passe toujours, même si l'on est déjà en train de la calculer d'avance.
            assert!(admits(0, &[(0, 7)], &[(0, 8), (0, 9)], (0, 7)));
            assert!(!admits(0, &[(0, 7)], &[], (0, 8)));
        });
    }

    #[test]
    fn a_turn_comes_when_another_ends() {
        let turns = Arc::new(Turns::new(Limits { ahead: 0, purse: 0 }, 14));
        let first = turns.join((0, 10));
        let late = thread::spawn({
            let turns = turns.clone();
            move || drop(turns.wait((0, 13), 100))
        });
        while lock(&turns.queue).waiting.is_empty() {
            thread::yield_now();
        }
        thread::sleep(Duration::from_millis(20));
        assert!(!late.is_finished());
        drop(first);
        late.join().unwrap();
        let queue = lock(&turns.queue);
        assert!(queue.computed.is_empty() && queue.waiting.is_empty());
    }
}
