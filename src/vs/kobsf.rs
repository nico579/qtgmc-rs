//! La réparation : havsfunc.QTGMC_KeepOnlyBobShimmerFixes, ne garder que ce qui guérit le
//! scintillement.
//!
//! La moyenne de plusieurs images éteint le clignotement, mais elle laisse une traînée à ce qui
//! bouge. Comment distinguer la guérison du dégât ? Par la hauteur. Un clignotement ne touche
//! qu'une ligne ou deux à la fois, une traînée en touche tout un paquet. On prend donc ce que la
//! moyenne a changé, on y efface ce qui est mince, et l'on rend à l'image le reste.
//!
//! Pour effacer ce qui est mince, on remplace chaque pixel par le plus petit de quelques lignes :
//! une crête plus étroite que cela disparaît, les autres maigrissent. Puis on prend le plus grand,
//! et celles qui restent retrouvent leur hauteur. C'est l'ouverture de la morphologie de Georges
//! Matheron et de Jean Serra ; la fermeture fait la même chose aux creux, dans l'ordre inverse.
//!
//! La différence se range dans une image où le milieu tient lieu de zéro (`make_diff`) : au-dessus, la
//! moyenne a assombri, au-dessous elle a éclairci.

mod cascade;

use super::around::{deflate, inflate, max3x3, median3x3, min3x3};
use super::blend::{add_back, make_diff};
use crate::pixel::{Depth, Pixel};
use crate::plane::Plane;
use crate::simd::multiversion;
use std::hint::select_unpredictable;

/// Ce que veut dire un réglage Rep0, Rep1 ou Rep2. Il a un ou deux chiffres : le premier dit ce
/// qu'on efface, le second de combien ce qui reste doit déborder.
///
/// | premier chiffre | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 |
/// |-----------------|---|---|---|---|---|---|---|---|---|
/// | `thin`          | 1 | 1 | 2 | 2 | 2 | 3 | 3 | 3 | 3 |
/// | `soften`        | x | x |   | x | x |   | x | x |   |
/// | `median`        |   | x |   |   | x |   |   |   |   |
/// | `grow`          | 1 | 2 | 2 | 2 | 3 | 3 | 3 | 3 | 3 |
struct Strength {
    /// De combien de lignes on rogne ce qui a changé, en haut et en bas.
    thin: usize,
    /// Si l'on use un peu ce qui reste (Deflate).
    soften: bool,
    median: bool,
    /// De combien de lignes on le fait regrossir.
    grow: usize,
    /// Le second chiffre : 0, rien de plus ; 1 et 2, une ou deux fois Inflate ; 3 et plus,
    /// Maximum.
    overgrow: u32,
}

impl Strength {
    fn new(rep: u32) -> Strength {
        let (first, overgrow) = if rep < 10 { (rep, 0) } else { (rep / 10, rep % 10) };
        Strength {
            thin: 1 + usize::from(first > 2) + usize::from(first > 5),
            soften: !first.is_multiple_of(3),
            median: first == 2 || first == 5,
            grow: 1 + usize::from(first > 1) + usize::from(first > 4),
            overgrow,
        }
    }
}

/// `smooth`, l'image que la moyenne a rendue, réparée d'après `before`, celle qu'elle avait reçue.
pub fn kobsf<P: Pixel>(smooth: &Plane<P>, before: &Plane<P>, rep: u32, depth: Depth) -> Plane<P> {
    let how = Strength::new(rep);
    // Tous les préréglages (3 et 4) passent par là.
    if how.thin == how.grow && !how.median && how.overgrow == 0 {
        return cascade::kobsf(smooth, before, how.thin, how.soften, depth);
    }
    one_by_one(smooth, before, rep, depth)
}

/// `kobsf` avec tous les réglages : un filtre après l'autre, chacun rendant une image entière.
fn one_by_one<P: Pixel>(smooth: &Plane<P>, before: &Plane<P>, rep: u32, depth: Depth) -> Plane<P> {
    let [diff, crests, hollows] = wide_changes(smooth, before, rep, depth);
    Plane::from_rows(smooth.w, smooth.h, |y, out| {
        give_back_row(smooth.row(y), diff.row(y), [crests.row(y)], [hollows.row(y)], out, depth)
    })
}

/// La correction seule, avant qu'on l'ajoute à `smooth`.
pub fn kobsf_restore<P: Pixel>(smooth: &Plane<P>, before: &Plane<P>, rep: u32, depth: Depth) -> Plane<P> {
    let [diff, crests, hollows] = wide_changes(smooth, before, rep, depth);
    diff.zip3(&crests, &hollows, |d, crest, hollow| give_back(d, crest, hollow, depth))
}

/// La différence entre `before` et `smooth`, ce que l'ouverture en laisse et ce qu'en laisse la
/// fermeture.
fn wide_changes<P: Pixel>(smooth: &Plane<P>, before: &Plane<P>, rep: u32, depth: Depth) -> [Plane<P>; 3] {
    let how = Strength::new(rep);
    let diff = make_diff(before, smooth, depth);
    let (mut crests, mut hollows) = (vertical_min(&diff, how.thin), vertical_max(&diff, how.thin));
    if how.soften {
        (crests, hollows) = (deflate(&crests), inflate(&hollows));
    }
    if how.median {
        (crests, hollows) = (median3x3(&crests), median3x3(&hollows));
    }
    (crests, hollows) = (vertical_max(&crests, how.grow), vertical_min(&hollows, how.grow));
    match how.overgrow {
        0 => {}
        n @ (1 | 2) => {
            for _ in 0..n {
                (crests, hollows) = (inflate(&crests), deflate(&hollows));
            }
        }
        _ => (crests, hollows) = (max3x3(&crests), min3x3(&hollows)),
    }
    [diff, crests, hollows]
}

/// Ce qu'on rend à un pixel, où la moyenne a fait la différence `d`. Ce sont les deux expressions
/// du script : 'x 129 < x y 128 < 128 y ? ?' avec ce que l'ouverture a laissé, puis
/// 'x 127 > x y 128 > 128 y ? ?' avec ce qu'a laissé la fermeture. Le milieu est à 128 : 129 et 127
/// demandent seulement de quel côté l'on se trouve.
///
/// Au-delà de 8 bits, havsfunc multiplie ces deux bornes comme si c'étaient des grandeurs : sur 16,
/// tout écart au milieu de moins de 385 au-dessus, ou de 129 au-dessous, passe sans être examiné. On
/// s'en tient ici à la question.
///
/// `select_unpredictable` demande de calculer les deux réponses, puis d'en garder une. Avec un `if`, le
/// compilateur voit que ces deux questions s'excluent, il en fait des aiguillages, et ne mène plus qu'un
/// pixel à la fois : vingt fois moins vite.
#[inline(always)]
fn give_back<P: Pixel>(d: P, crest: P, hollow: P, depth: Depth) -> P {
    let middle = P::new(P::depth(depth).neutral());
    let d = select_unpredictable(d > middle, crest.max(middle), d);
    select_unpredictable(d < middle, hollow.min(middle), d)
}

multiversion! {
    /// Une ligne réparée : `give_back`, ajouté à l'image (std.MergeDiff). Le plus clair des N lignes de
    /// `crests`, et le plus sombre de celles de `hollows`, achèvent l'ouverture et la fermeture ; s'il
    /// n'y en a qu'une, c'est déjà fait.
    fn give_back_row<P: Pixel, const N: usize>(
        smooth: &[P],
        diff: &[P],
        crests: [&[P]; N],
        hollows: [&[P]; N],
        out: &mut [P],
        depth: Depth,
    ) {
        let n = out.len();
        let (smooth, diff) = (&smooth[..n], &diff[..n]);
        let (crests, hollows) = (crests.map(|r| &r[..n]), hollows.map(|r| &r[..n]));
        for x in 0..n {
            let (mut crest, mut hollow) = (crests[0][x], hollows[0][x]);
            for i in 1..N {
                (crest, hollow) = (crest.max(crests[i][x]), hollow.min(hollows[i][x]));
            }
            out[x] = add_back(smooth[x], give_back(diff[x], crest, hollow, depth), depth);
        }
    }
}

/// Le plus petit pixel, sur `k` lignes au-dessus et `k` au-dessous, sans sortir de l'image.
///
/// Le script passe `k` fois un filtre de trois lignes, qui répète la dernière au bord : c'est la
/// même chose.
fn vertical_min<P: Pixel>(p: &Plane<P>, k: usize) -> Plane<P> {
    vertical(p, k, P::min)
}

/// Le plus grand, de même.
fn vertical_max<P: Pixel>(p: &Plane<P>, k: usize) -> Plane<P> {
    vertical(p, k, P::max)
}

fn vertical<P: Pixel>(p: &Plane<P>, k: usize, f: impl Fn(P, P) -> P) -> Plane<P> {
    let h = p.h;
    Plane::from_rows(p.w, h, |y, out| {
        let (lo, hi) = (y.saturating_sub(k), (y + k).min(h - 1));
        out.copy_from_slice(p.row(lo));
        for j in lo + 1..=hi {
            fold_row(out, p.row(j), &f);
        }
    })
}

multiversion! {
    /// `out` = f(out, v), pixel par pixel.
    fn fold_row<P: Copy>(out: &mut [P], v: &[P], f: &impl Fn(P, P) -> P) {
        for (o, &v) in out.iter_mut().zip(v) {
            *o = f(*o, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::around::tests::{vmax, vmin};
    use super::super::blend::merge_diff;
    use super::*;
    use crate::test_util::Lcg;

    /// La correction telle que havsfunc l'écrit : un filtre par ligne du script, chacun sur
    /// l'image entière.
    fn script<P: Pixel>(smooth: &Plane<P>, before: &Plane<P>, rep: u32, depth: Depth) -> Plane<P> {
        let (ed, od) = if rep < 10 { (rep, 0) } else { (rep / 10, rep % 10) };
        let diff = make_diff(before, smooth, depth);
        type Filter<P> = fn(&Plane<P>) -> Plane<P>;
        let chain = |first: Filter<P>, soften: Filter<P>, second: Filter<P>, [last, all]: [Filter<P>; 2]| {
            let mut c = first(&diff);
            if ed > 2 {
                c = first(&c);
            }
            if ed > 5 {
                c = first(&c);
            }
            if ed % 3 != 0 {
                c = soften(&c);
            }
            if ed == 2 || ed == 5 {
                c = median3x3(&c);
            }
            c = second(&c);
            if ed > 1 {
                c = second(&c);
            }
            if ed > 4 {
                c = second(&c);
            }
            match od {
                0 => c,
                1 => last(&c),
                2 => last(&last(&c)),
                _ => all(&c),
            }
        };
        let c1 = chain(vmin, deflate, vmax, [inflate, max3x3]);
        let c2 = chain(vmax, inflate, vmin, [deflate, min3x3]);
        // 127, 128 et 129 : le milieu et ses deux voisins, quelle que soit la profondeur.
        let [below, middle, above] = [-1, 0, 1].map(|v| P::new(depth.neutral() + v));
        let r1 = diff.zip(&c1, |x, y| if x < above { x } else if y < middle { middle } else { y });
        r1.zip(&c2, |x, y| if x > below { x } else if y > middle { middle } else { y })
    }

    /// Les trois façons de réparer, `kobsf`, `one_by_one` et la correction ajoutée après coup, rendent
    /// ce que rend le script, sur des images de toutes tailles, d'un octet par pixel ou de deux.
    #[test]
    fn matches_the_script() {
        matches_the_script_on::<u8>(8);
        matches_the_script_on::<u16>(10);
        matches_the_script_on::<u16>(16);
    }

    fn matches_the_script_on<P: Pixel>(bits: u32) {
        let depth = Depth::new(bits).unwrap();
        let mut draws = Lcg(777);
        let mut noise = |w: usize, h: usize| {
            // Des différences proches du milieu, où se jouent les expressions.
            let (all, few) = (1 << bits, 16 << (bits - 8));
            Plane::from_rows(w, h, |_, row| {
                row.fill_with(|| {
                    let v = if draws.below(4) == 0 { draws.below(all) } else { all * 120 / 256 + draws.below(few) };
                    P::new(v as i32)
                });
            })
        };
        let reps = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 21, 22, 23, 31, 42, 53, 61, 72, 83, 91, 100, 110];
        // Assez larges pour la cascade ; ses anneaux de lignes et ses lots de pixels ont leurs
        // propres bords.
        let wide = [(34, 1), (34, 2), (35, 3), (37, 23), (64, 4), (66, 5), (67, 7), (97, 8), (98, 9), (130, 17)];
        for (w, h) in [(1, 1), (2, 1), (1, 5), (3, 2), (5, 7), (16, 3), (33, 6)].into_iter().chain(wide) {
            let (smooth, before) = (noise(w, h), noise(w, h));
            for rep in reps {
                let restore = script(&smooth, &before, rep, depth);
                let alone = kobsf_restore(&smooth, &before, rep, depth);
                assert!(alone == restore, "correction, rep {rep}, {w}x{h}, {bits} bits");
                let want = merge_diff(&smooth, &restore, depth);
                let slow = one_by_one(&smooth, &before, rep, depth);
                assert!(slow == want, "filtre par filtre, rep {rep}, {w}x{h}, {bits} bits");
                assert!(kobsf(&smooth, &before, rep, depth) == want, "rep {rep}, {w}x{h}, {bits} bits");
            }
        }
    }
}
