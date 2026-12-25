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
//! La différence se range dans une image où 128 tient lieu de zéro (`make_diff`) : au-dessus, la
//! moyenne a assombri, au-dessous elle a éclairci.

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
mod cascade;

use super::around::{deflate, inflate, max3x3, median3x3, min3x3};
use super::blend::make_diff;
use crate::plane::Plane;
use crate::simd::multiversion;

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
pub fn kobsf(smooth: &Plane, before: &Plane, rep: u32) -> Plane {
    let how = Strength::new(rep);
    // Tous les préréglages (3 et 4) passent par là.
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if how.thin == how.grow && !how.median && how.overgrow == 0 && cascade::handles(smooth.w) {
        return cascade::kobsf(smooth, before, how.thin, how.soften);
    }
    image_by_image(smooth, before, &how)
}

/// `kobsf` avec tous les réglages, sur tout processeur : un filtre après l'autre, chacun rendant
/// une image entière.
fn image_by_image(smooth: &Plane, before: &Plane, how: &Strength) -> Plane {
    let (diff, crests, hollows) = wide_changes(smooth, before, how);
    Plane::from_rows(smooth.w, smooth.h, |y, out| {
        give_back_row(smooth.row(y), diff.row(y), crests.row(y), hollows.row(y), out)
    })
}

/// La correction seule, avant qu'on l'ajoute à `smooth`.
pub fn kobsf_restore(smooth: &Plane, before: &Plane, rep: u32) -> Plane {
    let (diff, crests, hollows) = wide_changes(smooth, before, &Strength::new(rep));
    diff.zip3(&crests, &hollows, give_back)
}

/// La différence entre `before` et `smooth`, ce que l'ouverture en laisse et ce qu'en laisse la
/// fermeture.
fn wide_changes(smooth: &Plane, before: &Plane, how: &Strength) -> (Plane, Plane, Plane) {
    let diff = make_diff(before, smooth);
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
    (diff, crests, hollows)
}

/// Ce qu'on rend à un pixel, où la moyenne a fait la différence `d`. Ce sont les deux expressions
/// du script : 'x 129 < x y 128 < 128 y ? ?' avec ce que l'ouverture a laissé, puis
/// 'x 127 > x y 128 > 128 y ? ?' avec ce qu'a laissé la fermeture.
#[inline(always)]
fn give_back(d: u8, crest: u8, hollow: u8) -> u8 {
    let d = if d < 129 {
        d
    } else if crest < 128 {
        128
    } else {
        crest
    };
    if d > 127 {
        d
    } else if hollow > 128 {
        128
    } else {
        hollow
    }
}

multiversion! {
    /// Une ligne réparée : `give_back`, ajouté à l'image (std.MergeDiff).
    fn give_back_row(smooth: &[u8], diff: &[u8], crests: &[u8], hollows: &[u8], out: &mut [u8]) {
        let n = out.len();
        let (s, d, c, h) = (&smooth[..n], &diff[..n], &crests[..n], &hollows[..n]);
        for x in 0..n {
            out[x] = (s[x] as i16 + give_back(d[x], c[x], h[x]) as i16 - 128).clamp(0, 255) as u8;
        }
    }
}

/// Le plus petit pixel, sur `k` lignes au-dessus et `k` au-dessous, sans sortir de l'image.
///
/// Le script passe `k` fois un filtre de trois lignes, qui répète la dernière au bord : c'est la
/// même chose.
fn vertical_min(p: &Plane, k: usize) -> Plane {
    vertical(p, k, u8::min)
}

/// Le plus grand, de même.
fn vertical_max(p: &Plane, k: usize) -> Plane {
    vertical(p, k, u8::max)
}

fn vertical(p: &Plane, k: usize, f: impl Fn(u8, u8) -> u8) -> Plane {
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
    fn fold_row(out: &mut [u8], v: &[u8], f: &impl Fn(u8, u8) -> u8) {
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
    fn script(smooth: &Plane, before: &Plane, rep: u32) -> Plane {
        let (ed, od) = if rep < 10 { (rep, 0) } else { (rep / 10, rep % 10) };
        let diff = make_diff(before, smooth);
        type Filter = fn(&Plane) -> Plane;
        let chain = |first: Filter, soften: Filter, second: Filter, [last, all]: [Filter; 2]| {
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
        let r1 = diff.zip(&c1, |x, y| if x < 129 { x } else if y < 128 { 128 } else { y });
        r1.zip(&c2, |x, y| if x > 127 { x } else if y > 128 { 128 } else { y })
    }

    /// Les trois façons de réparer, `kobsf`, `image_by_image` et la correction ajoutée après coup,
    /// rendent ce que rend le script, sur des images de toutes tailles.
    #[test]
    fn matches_the_script() {
        let mut draws = Lcg(777);
        let mut noise = |w: usize, h: usize| {
            // Des différences proches du neutre, où se jouent les expressions.
            Plane::from_rows(w, h, |_, row| {
                row.fill_with(|| if draws.below(4) == 0 { draws.byte() } else { 120 + draws.below(16) as u8 });
            })
        };
        let reps = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 21, 22, 23, 31, 42, 53, 61, 72, 83, 91, 100, 110];
        // Assez larges pour la cascade ; ses anneaux de lignes et ses lots de pixels ont leurs
        // propres bords.
        let wide = [(34, 1), (34, 2), (35, 3), (37, 23), (64, 4), (66, 5), (67, 7), (97, 8), (98, 9), (130, 17)];
        for (w, h) in [(1, 1), (2, 1), (1, 5), (3, 2), (5, 7), (16, 3), (33, 6)].into_iter().chain(wide) {
            let (smooth, before) = (noise(w, h), noise(w, h));
            for rep in reps {
                let restore = script(&smooth, &before, rep);
                assert!(kobsf_restore(&smooth, &before, rep) == restore, "correction, rep {rep}, {w}x{h}");
                let want = merge_diff(&smooth, &restore);
                let whole = image_by_image(&smooth, &before, &Strength::new(rep));
                assert!(whole == want, "image par image, rep {rep}, {w}x{h}");
                assert!(kobsf(&smooth, &before, rep) == want, "rep {rep}, {w}x{h}");
            }
        }
    }
}
