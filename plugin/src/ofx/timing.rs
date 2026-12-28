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

/// Où se trouve chaque image de la source dans le temps du montage.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Timing {
    /// Le premier instant du clip.
    first: f64,
    /// Le montage répète chaque image de la source.
    pub twice: bool,
    /// On a coupé le clip au milieu d'une image : de celle-là, il ne montre que la seconde moitié.
    cut: bool,
}

/// Au-delà de cette cadence, le montage répète les images d'une vidéo entrelacée : celles-ci sont 25 par seconde, ou
/// près de 30.
pub const FAST: f64 = 40.0;

impl Timing {
    pub fn new(first: f64, twice: bool) -> Timing {
        Timing { first, twice, cut: false }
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

    fn instant(&self, time: f64) -> usize {
        (time - self.first).max(0.0) as usize
    }

    /// L'image de la source que montre l'hôte à cet instant, et la trame qu'on en rendra : la première ou la seconde.
    pub fn position(&self, time: f64) -> (usize, usize) {
        let n = self.instant(time);
        if self.twice { ((n + usize::from(self.cut)) / 2, (n + usize::from(self.cut)) % 2) } else { (n, 0) }
    }

    /// Un instant où l'hôte montre l'image `n` de la source.
    pub fn time_of(&self, n: usize) -> f64 {
        let n = if self.twice { (2 * n).saturating_sub(usize::from(self.cut)) } else { n };
        self.first + n as f64
    }

    /// Combien d'images de la source montre un clip dont `last` est le dernier instant.
    pub fn count(&self, last: f64) -> usize {
        self.position(last).0 + 1
    }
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
                    assert_eq!(timing.position(timing.time_of(n)).0, n, "coupe {at}, image {n}");
                }
            }
        }
    }

    #[test]
    fn a_slow_timeline_shows_every_frame_once() {
        let (timing, sure) = Timing::guess(10.0, false, 12.0, [Some(true), Some(true)]);
        assert!(sure && !timing.twice);
        assert_eq!([10.0, 11.0, 12.5].map(|time| timing.position(time)), [(0, 0), (1, 0), (2, 0)]);
        assert_eq!((timing.time_of(2), timing.count(19.0)), (12.0, 10));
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
