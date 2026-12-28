//! Le temps du montage et celui de la vidéo.
//!
//! Un logiciel de montage ne laisse pas un effet changer la cadence : il demande une image par instant du montage,
//! et n'en veut pas d'autres. Mais posez une vidéo entrelacée à 25 images par seconde dans un montage à 50, et il
//! montre chacune d'elles deux fois de suite, en appelant l'effet à chaque fois. C'est tout ce qu'il nous faut : au
//! premier appel on rend l'image de la première trame, au second celle de la seconde.
//!
//! ```text
//! le montage à 50   |  0  |  1  |  2  |  3  |  4  |  5  |
//! la source         |  image 0  |  image 1  |  image 2  |
//! ce qu'on rend     |  0a |  0b |  1a |  1b |  2a |  2b |
//! ```
//!
//! Dans un montage à 25, il n'y a qu'un appel par image, et l'on ne rend que celle de la première trame.
//!
//! Reste à savoir où commence chaque image, car on peut avoir coupé le clip au milieu de l'une d'elles. D'ordinaire
//! on le devine, en comparant l'image du moment à ses deux voisines ([`Timing::guess`]). DaVinci Resolve nous
//! l'épargne : il dit à chaque instant le rang de l'image qu'il montre ([`Told`]). En revanche, quand on lui demande
//! une voisine, il compte en images de la source. À l'instant 4, qui montre l'image 2, l'instant 5 lui désigne
//! l'image 3, alors que le montage y montre encore la 2.
//!
//! Natron fait exception : il laisse un effet changer la cadence. Si on nous le demande, c'est alors nous qui la
//! doublons. Les instants qu'il compte sont ceux de ce qu'on rend, et la source garde les siens.

/// Où se trouve chaque image de la source dans le temps du montage.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Timing {
    /// Le premier instant du clip.
    first: f64,
    /// Le montage répète chaque image de la source.
    pub twice: bool,
    /// On a coupé le clip au milieu d'une image : de celle-là, il ne montre que la seconde moitié.
    cut: bool,
    /// C'est nous qui doublons la cadence : dans la source, chaque image n'occupe qu'un instant.
    ours: bool,
    /// Le rang que donne à la première image du clip un hôte qui dit lequel il montre.
    base: Option<i64>,
}

/// Au-delà de cette cadence, le montage répète les images d'une vidéo entrelacée : celles-ci sont 25 par seconde, ou
/// près de 30.
pub const FAST: f64 = 40.0;

impl Timing {
    pub fn new(first: f64, twice: bool) -> Timing {
        Timing { first, twice, cut: false, ours: false, base: None }
    }

    /// Nous doublons nous-mêmes la cadence.
    pub fn doubled(first: f64) -> Timing {
        Timing { ours: true, ..Timing::new(first, true) }
    }

    /// Ce qu'on en devine à l'instant `time`, quand le montage passe pour aller deux fois plus vite que la source
    /// (`twice`). `changes` dit si l'image change entre l'instant d'avant et celui-ci, puis entre celui-ci et le
    /// suivant ; rien, si l'un d'eux sort du clip. Le second résultat dit si c'est sûr : dans une scène immobile, rien
    /// ne se devine.
    pub fn guess(first: f64, twice: bool, time: f64, changes: [Option<bool>; 2]) -> (Timing, bool) {
        let mut timing = Timing::new(first, twice);
        if !timing.twice {
            return (timing, true);
        }
        match changes {
            // Deux changements de suite : ce sont bien 50 images par seconde, et rien ne se répète.
            [Some(true), Some(true)] => timing.twice = false,
            // L'image commence à cet instant, ou s'y achève.
            [Some(true), _] => timing.cut = !timing.instant(time).is_multiple_of(2),
            [_, Some(true)] => timing.cut = timing.instant(time).is_multiple_of(2),
            _ => return (timing, false),
        }
        (timing, true)
    }

    /// Le rang de cet instant dans le clip. Un hôte qui compte en secondes ne retombe pas toujours sur un nombre rond :
    /// chez BananaV, l'instant 123 arrive en 122,99999999, et l'on rendrait l'image d'avant. D'où ce dixième.
    fn instant(&self, time: f64) -> usize {
        (time - self.first + 0.1).max(0.0) as usize
    }

    /// L'image de la source que montre l'hôte à cet instant, et la trame qu'on en rendra : la première ou la seconde.
    pub fn position(&self, time: f64) -> (usize, usize) {
        let n = self.instant(time);
        if self.twice { ((n + usize::from(self.cut)) / 2, (n + usize::from(self.cut)) % 2) } else { (n, 0) }
    }

    /// Est-ce bien l'image qu'on attendait que l'hôte vient de montrer ?
    pub fn agrees(&self, told: &Told) -> bool {
        self.base.is_some_and(|base| base + self.position(told.time).0 as i64 == told.image)
    }

    /// L'instant auquel demander l'image `n` de la source, quand l'hôte en est à l'instant `now`.
    pub fn time_of(&self, n: usize, now: f64) -> f64 {
        if self.base.is_some() {
            return now + n as f64 - self.position(now).0 as f64;
        }
        let n = if self.twice && !self.ours { (2 * n).saturating_sub(usize::from(self.cut)) } else { n };
        self.first + n as f64
    }

    /// Combien d'images de la source montre un clip dont `last` est le dernier instant.
    pub fn count(&self, last: f64) -> usize {
        if self.ours { self.instant(last) + 1 } else { self.position(last).0 + 1 }
    }
}

/// Ce que dit, d'instant en instant, un hôte qui donne le rang de l'image qu'il montre.
///
/// Si le montage va au pas de la source, le rang moins l'instant est toujours le même nombre. S'il montre chaque image
/// deux fois, c'est le double du rang moins l'instant qui ne change guère : il vaut un certain nombre au premier des
/// deux instants, et un de moins au second. Il suffit donc de retenir entre quelles bornes on les a vus.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Told {
    /// Ce qu'il vient de dire.
    time: f64,
    image: i64,
    /// Les bornes du premier nombre, puis du second.
    once: (i64, i64),
    twice: (i64, i64),
}

impl Told {
    /// Ce qu'on sait, quand l'hôte ajoute à ce qu'il avait dit (`before`) qu'à l'instant `time` il montre `image`.
    pub fn hear(before: Option<Told>, time: f64, image: i64) -> Told {
        let (once, twice) = (image - whole(time), 2 * image - whole(time));
        let alone = Told { time, image, once: (once, once), twice: (twice, twice) };
        let widen = |(least, most): (i64, i64), n: i64| (least.min(n), most.max(n));
        let all = before.map(|told| Told { once: widen(told.once, once), twice: widen(told.twice, twice), ..alone });
        // Ni l'un ni l'autre ? On a déplacé la coupe : ce qu'il avait dit ne vaut plus.
        all.filter(|told| told.may_be_once() || told.may_be_twice()).unwrap_or(alone)
    }

    fn may_be_once(&self) -> bool {
        self.once.0 == self.once.1
    }

    fn may_be_twice(&self) -> bool {
        self.twice.1 - self.twice.0 <= 1
    }

    /// Où se trouve chaque image d'un clip qui commence à l'instant `first`, dans un montage rapide ou non.
    pub fn timing(&self, first: f64, fast: bool) -> Timing {
        let (start, (least, most)) = (whole(first), self.twice);
        // Un seul instant ne tranche pas. On suppose alors qu'un montage rapide répète les images, sauf si le rang de
        // celle-ci est celui de l'instant même : la source va aussi vite que lui.
        let in_step = self.once.0 == 0 && most > 1;
        if !self.may_be_twice() || (self.may_be_once() && (in_step || !fast)) {
            return Timing { base: Some(start + self.once.0), ..Timing::new(first, false) };
        }
        // Le plus grand des deux nombres désigne le premier instant d'une image. Quand on n'en a vu qu'un, on suppose
        // que le clip commence par une image entière.
        let lead = start + if least == most { most + (start + most).rem_euclid(2) } else { most };
        let (base, cut) = (Some(lead.div_euclid(2)), lead.rem_euclid(2) == 1);
        Timing { cut, base, ..Timing::new(first, true) }
    }
}

/// Un instant, en nombre rond : voir [`Timing::instant`].
fn whole(time: f64) -> i64 {
    (time + 0.1).floor() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un montage à 50 : ce que montre l'hôte d'un clip coupé où l'on veut. `at` est le rang de sa première moitié
    /// d'image.
    fn guessed(at: usize, time: usize) -> (Timing, bool) {
        let shown = |time: usize| (at + time) / 2;
        let before = time.checked_sub(1).map(|t| shown(t) != shown(time));
        Timing::guess(0.0, true, time as f64, [before, Some(shown(time) != shown(time + 1))])
    }

    /// Où que tombe la coupe, et par quelque instant qu'on commence, on retrouve l'image et sa moitié.
    #[test]
    fn a_cut_clip_keeps_its_fields_in_order() {
        for at in 0..2 {
            for start in 0..5 {
                let (timing, sure) = guessed(at, start);
                // Au premier instant, une image qui dure ne prouve rien : la scène est peut-être immobile.
                assert!(sure || (at, start) == (0, 0), "coupe {at}, instant {start}");
                for time in 0..9 {
                    assert_eq!(timing.position(time as f64), ((at + time) / 2, (at + time) % 2), "coupe {at}");
                }
                for n in 0..5 {
                    assert_eq!(timing.position(timing.time_of(n, 0.0)).0, n, "coupe {at}, image {n}");
                }
            }
        }
    }

    /// Un hôte qui compte en secondes : 60 instants y tiennent, aux arrondis près.
    #[test]
    fn a_rounded_time_is_the_same_instant() {
        let timing = Timing::new(0.0, true);
        let rounded = |n: usize| n as f64 / 60.0 * 60.0;
        assert!((0..400).any(|n| rounded(n) < n as f64));
        for n in 0..400 {
            assert_eq!(timing.position(rounded(n)), (n / 2, n % 2));
        }
    }

    #[test]
    fn a_slow_timeline_shows_every_frame_once() {
        let (timing, sure) = Timing::guess(10.0, false, 12.0, [Some(true), Some(true)]);
        assert!(sure && !timing.twice);
        assert_eq!([10.0, 11.0, 12.5].map(|time| timing.position(time)), [(0, 0), (1, 0), (2, 0)]);
        assert_eq!((timing.time_of(2, 0.0), timing.count(19.0)), (12.0, 10));
    }

    /// Un hôte qui dit le rang de ses images, dans un montage à 50. Le clip vient du milieu d'un film, et on l'a coupé
    /// n'importe où : dès qu'on a vu deux instants de suite, on sait tout.
    #[test]
    fn a_host_that_names_its_images_is_believed() {
        for (first, at) in [(0.0, 80), (0.0, 81), (7.0, 80), (7.0, 81), (-3.0, 0)] {
            let shown = |n: i64| (at + n) / 2;
            for start in 0..5 {
                let hear = |told, n: i64| Some(Told::hear(told, first + n as f64, shown(n)));
                let told = hear(hear(None, start), start + 1).unwrap();
                let timing = told.timing(first, true);
                assert!(timing.agrees(&told));
                for n in 0..9 {
                    let (image, field) = timing.position(first + n as f64);
                    assert_eq!((image as i64, field as i64), (shown(n) - shown(0), (at + n) % 2), "{at}, {n}");
                    // Trois images plus loin : trois instants plus loin, quand c'est lui qui compte.
                    assert_eq!(timing.time_of(image + 3, first + n as f64), first + n as f64 + 3.0);
                }
            }
        }
    }

    /// Un seul instant laisse un doute : on suppose que le clip commence par une image entière. Le suivant le lève.
    #[test]
    fn one_instant_is_not_enough() {
        let first = Told::hear(None, 0.0, 40);
        let timing = first.timing(0.0, true);
        assert_eq!((timing.twice, timing.position(1.0)), (true, (0, 1)));
        let second = Told::hear(Some(first), 1.0, 41);
        assert!(timing.agrees(&first) && !timing.agrees(&second));
        assert_eq!(second.timing(0.0, true).position(1.0), (1, 0));
        // On déplace la coupe : seul compte ce qu'il vient de dire.
        assert_eq!(Told::hear(Some(second), 1.0, 90), Told::hear(None, 1.0, 90));
    }

    /// Le montage va au pas de la source : à 25, ou à 50 quand elle a déjà 50 images par seconde.
    #[test]
    fn a_source_in_step_is_not_doubled() {
        for (fast, late) in [(false, 0), (false, 12), (true, 0), (true, 12)] {
            let told = (0..3).fold(None, |told, n| Some(Told::hear(told, n as f64, n + late))).unwrap();
            let timing = told.timing(0.0, fast);
            assert_eq!((timing.twice, timing.position(5.0)), (false, (5, 0)), "{fast}, {late}");
            assert!(timing.agrees(&told));
        }
        assert!(!Told::hear(None, 9.0, 9).timing(0.0, true).twice);
    }

    /// Cinquante images différentes par seconde : la source n'est pas entrelacée, et rien n'est à doubler.
    #[test]
    fn a_fast_source_is_not_doubled() {
        assert!(!Timing::guess(0.0, true, 4.0, [Some(true), Some(true)]).0.twice);
        let (still, sure) = Timing::guess(0.0, true, 4.0, [Some(false), Some(false)]);
        assert!(still.twice && !sure);
        assert_eq!((still.position(5.0), still.count(9.0)), ((2, 1), 5));
    }
}
