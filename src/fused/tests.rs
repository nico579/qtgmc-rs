//! Chaque étage contre la suite de filtres du script, et chaque ligne écrite à la main contre celle
//! de base.

use super::*;
use crate::clip::{Format, planes_of};
use crate::havs;
use crate::test_util::Lcg;
use crate::vs;

/// Des pixels au hasard, un sur quatre noir, blanc ou gris moyen, pour éprouver les bornes et les
/// égalités d'arrondi.
fn pixels(row: &mut [u8], draws: &mut Lcg) {
    row.fill_with(|| match draws.below(12) {
        0 => 0,
        1 => 255,
        2 => 128,
        _ => draws.byte(),
    });
}

fn random_clip(fmt: Format, len: usize, draws: &mut Lcg) -> Clip {
    let mut frame = || {
        let planes = (0..fmt.planes).map(|i| fmt.plane_dims(i));
        Frame { planes: planes.map(|(w, h)| Plane::from_rows(w, h, |_, row| pixels(row, draws))).collect() }
    };
    Clip::from_frames(fmt, (25, 1), (0..len).map(|_| frame()).collect())
}

const FORMATS: [Format; 4] = [
    Format { w: 38, h: 11, ssx: 1, ssy: 0, planes: 3 },
    Format { w: 40, h: 22, ssx: 1, ssy: 1, planes: 3 },
    Format { w: 23, h: 9, ssx: 0, ssy: 0, planes: 1 },
    Format { w: 3, h: 2, ssx: 0, ssy: 0, planes: 3 },
];

fn assert_same(a: &Clip, b: &Clip) {
    assert_eq!(a.len(), b.len());
    for n in 0..a.len() {
        assert!(*a.get(n) == *b.get(n), "image {n} différente");
    }
}

// Les filtres que le port ne fait plus que dans ses étages. Ils n'ont d'autre emploi que d'y être
// comparés.

/// Un plan que `op` tire de ceux de plusieurs clips, à la même place.
fn combine(clips: &[&Clip], op: impl Fn(&[&Plane]) -> Plane + Send + Sync + 'static) -> Clip {
    let clips: Vec<Clip> = clips.iter().map(|&c| c.clone()).collect();
    Clip::new(clips[0].fmt, clips[0].fps, clips[0].len(), move |n| {
        let frames: Vec<Arc<Frame>> = clips.iter().map(|c| c.get(n)).collect();
        frames[0].map_planes(|p, _| op(&frames.iter().map(|f| &f.planes[p]).collect::<Vec<_>>()))
    })
}

/// std.Maximum et std.Minimum(coordinates=[0, 1, 0, 0, 0, 0, 1, 0]) : le plus clair, ou le plus
/// sombre, de trois pixels l'un sur l'autre.
fn vertical(c: &Clip, of: fn(u8, u8) -> u8) -> Clip {
    combine(&[c], move |p| {
        let row = |y: isize| p[0].row(nearest(y, p[0].h));
        Plane::from_rows(p[0].w, p[0].h, |y, out| {
            let y = y as isize;
            for (x, o) in out.iter_mut().enumerate() {
                *o = of(of(row(y - 1)[x], row(y)[x]), row(y + 1)[x]);
            }
        })
    })
}

/// havsfunc.Clamp(c, bright, dark, ovs, ovs).
fn clamp(c: &Clip, bright: &Clip, dark: &Clip, ovs: f32) -> Clip {
    combine(&[c, bright, dark], move |p| {
        p[0].zip3(p[1], p[2], |x, y, z| {
            let (x, high, low) = (f32::from(x), f32::from(y) + ovs, f32::from(z) - ovs);
            expr_store(if x > high { high } else if x < low { low } else { x })
        })
    })
}

/// misc.AverageFrames(c, [1] * length, planes=planes), précédé de SCDetect(cut) s'il est donné.
///
/// La somme des écarts au neutre, zéro pour la luma et 128 pour la chroma, est multipliée par
/// l'inverse du nombre d'images, en flottant, puis arrondie au pair. À un changement de plan, le
/// poids des images d'au-delà revient à celle du milieu.
fn average_frames(c: &Clip, length: usize, cut: Option<f64>, planes: &[usize]) -> Clip {
    let (src, planes) = (c.clone(), planes.to_vec());
    let r = length / 2;
    Clip::new(c.fmt, c.fps, c.len(), move |n| {
        let ranks: Vec<usize> = (0..length).map(|i| nearest((n + i) as isize - r as isize, src.len())).collect();
        let mut weights = vec![1i32; length];
        if let Some(threshold) = cut {
            // SCDetect compare chaque image à la suivante, et la dernière à elle-même.
            let ends_a_scene = |k: usize| luma_difference(&src.get(k), &src.get(k + 1)) > threshold;
            let first = (1..=r).rev().find(|&i| ends_a_scene(ranks[i].saturating_sub(1))).unwrap_or(0);
            let last = (r..length - 1).find(|&i| ends_a_scene(ranks[i])).unwrap_or(length - 1);
            weights = (0..length).map(|i| i32::from((first..=last).contains(&i))).collect();
            weights[r] += length as i32 - weights.iter().sum::<i32>();
        }
        let frames: Vec<Arc<Frame>> = ranks.iter().map(|&k| src.get(k)).collect();
        frames[r].map_planes(|p, middle| {
            if !planes.contains(&p) {
                return middle.clone();
            }
            let neutral = if p > 0 { 128 } else { 0 };
            Plane::from_rows(middle.w, middle.h, |y, out| {
                for (x, o) in out.iter_mut().enumerate() {
                    let of = |(f, w): (&Arc<Frame>, &i32)| (i32::from(f.planes[p].get(x, y)) - neutral) * w;
                    let sum: i32 = frames.iter().zip(&weights).map(of).sum();
                    let mean = (sum as f32 * (1.0 / length as f32)).round_ties_even() as i32;
                    *o = (mean + neutral).clamp(0, 255) as u8;
                }
            })
        })
    })
}

/// Le témoin lui-même contre des valeurs relevées sur VapourSynth R76 : six images unies, avec un
/// changement de plan entre la troisième et la quatrième.
#[test]
fn average_frames_matches_vapoursynth_r76() {
    let fmt = Format { w: 4, h: 2, ssx: 1, ssy: 0, planes: 3 };
    let c = Clip::from_frames(fmt, (25, 1), [0, 10, 20, 100, 110, 120].map(|v| fmt.blank(v)).to_vec());
    let luma = |c: Clip| -> Vec<u8> { (0..c.len()).map(|n| c.get(n).planes[0].get(0, 0)).collect() };
    assert_eq!(luma(average_frames(&c, 3, None, &[0])), [3, 10, 43, 77, 110, 117]);
    assert_eq!(luma(average_frames(&c, 5, None, &[0])), [6, 26, 48, 72, 94, 114]);
    assert_eq!(luma(average_frames(&c, 5, Some(28.0 / 255.0), &[0])), [6, 8, 14, 106, 112, 114]);
}

/// Les plans à traiter : la luma seule, puis tous.
fn choices(fmt: &Format) -> [Vec<usize>; 2] {
    [false, true].map(|all| planes_of(fmt, all))
}

/// Les poids de Merge qui ne touchent qu'à ces plans.
fn only(planes: &[usize], weight: f64) -> [f64; 3] {
    [0, 1, 2].map(|i| if planes.contains(&i) { weight } else { 0.0 })
}

#[test]
fn binomial0_matches_the_script() {
    let mut draws = Lcg(11);
    for fmt in FORMATS {
        let c = random_clip(fmt, 7, &mut draws);
        for planes in choices(&fmt) {
            let (ts1, ts2) = (average_frames(&c, 3, None, &planes), average_frames(&c, 5, None, &planes));
            assert_same(&binomial0(&c, 1, &planes, None), &havs::merge(&ts1, &c, &only(&planes, 0.25)));
            let both = havs::merge(&ts1, &ts2, &only(&planes, 0.357));
            assert_same(&binomial0(&c, 2, &planes, None), &havs::merge(&both, &c, &only(&planes, 0.125)));
        }
    }
}

/// Des scènes d'une à quatre images, qui ne varient que de trois niveaux au plus de l'une à la
/// suivante : la moyenne s'arrête où AverageFrames s'arrête.
#[test]
fn binomial0_stops_at_scene_cuts() {
    let cut = Some(28.0 / 255.0);
    let mut draws = Lcg(77);
    for fmt in FORMATS {
        let scenes = random_clip(fmt, 6, &mut draws);
        let mut flicker = |k: usize| {
            let mut f = (*scenes.get(k)).clone();
            f.planes.iter_mut().flat_map(|p| p.data_mut()).for_each(|v| *v ^= draws.below(4) as u8);
            f
        };
        let frames = [0, 1, 1, 2, 2, 2, 3, 4, 4, 4, 4, 5].map(&mut flicker).to_vec();
        let c = Clip::from_frames(fmt, (25, 1), frames);
        let planes = planes_of(&fmt, true);
        let (ts1, ts2) = (average_frames(&c, 3, cut, &planes), average_frames(&c, 5, cut, &planes));
        assert_same(&binomial0(&c, 1, &planes, cut), &havs::merge(&ts1, &c, &[0.25]));
        let both = havs::merge(&ts1, &ts2, &[0.357]);
        assert_same(&binomial0(&c, 2, &planes, cut), &havs::merge(&both, &c, &[0.125]));
        // Une image seule de sa scène ressort telle quelle.
        assert!(binomial0(&c, 2, &planes, cut).get(6).planes[0] == c.get(6).planes[0]);
        assert!(binomial0(&c, 2, &planes, None).get(6).planes[0] != c.get(6).planes[0]);
    }
}

#[test]
fn search_clip_matches_the_script() {
    let mut draws = Lcg(21);
    let expression = |x: f32, y: f32| {
        if x + 3.0 < y {
            x + 3.0
        } else if x - 3.0 > y {
            x - 3.0
        } else {
            y
        }
    };
    for fmt in FORMATS {
        let [blurred, repair0, bobbed] = std::array::from_fn(|_| random_clip(fmt, 3, &mut draws));
        for planes in choices(&fmt) {
            let spatial = havs::merge(&blurred, &repair0, &only(&planes, 0.1));
            let tweaked = havs::expr2(&repair0, &bobbed, &planes, expression);
            let want = havs::expr2(&spatial, &tweaked, &planes, search_expr);
            assert_same(&search_clip(&blurred, &repair0, &bobbed, &planes, &only(&planes, 0.1)), &want);
        }
    }
}

#[test]
fn binomial1_matches_the_script() {
    let mut draws = Lcg(61);
    for fmt in FORMATS {
        let [a, b, edi] = std::array::from_fn(|_| random_clip(fmt, 2, &mut draws));
        let want = havs::merge(&havs::merge(&a, &b, &[0.2]), &edi, &[0.0625]);
        assert_same(&binomial1(&a, &b, &edi), &want);
    }
}

#[test]
fn resharp_matches_the_script() {
    let mut draws = Lcg(51);
    let narrow = [Format { w: 1, h: 4, ssx: 0, ssy: 0, planes: 1 }, Format { w: 5, h: 1, ssx: 0, ssy: 0, planes: 1 }];
    for fmt in FORMATS.into_iter().chain(narrow) {
        let all: Vec<usize> = (0..fmt.planes).collect();
        let c = random_clip(fmt, 2, &mut draws);
        let middle = havs::merge(&vertical(&c, u8::max), &vertical(&c, u8::min), &[0.5]);
        let precise = havs::expr2(&middle, &c, &all, |x, y| {
            if x < y {
                x + 1.0
            } else if x > y {
                x - 1.0
            } else {
                x
            }
        });
        for adj in [0.9f32, 1.3, 0.25, 2.0] {
            let sharper_than = |blurred: &Clip| {
                havs::expr2(&c, &havs::conv121(blurred, &all), &all, move |x, y| fma_pixel(x - y, adj, x))
            };
            assert_same(&resharp(&c, 1, adj, false), &sharper_than(&c));
            assert_same(&resharp(&c, 2, adj, false), &sharper_than(&middle));
            assert_same(&resharp(&c, 2, adj, true), &sharper_than(&precise));
        }
    }
}

#[test]
fn temporal_clamp_matches_the_script() {
    let mut draws = Lcg(91);
    for fmt in FORMATS {
        let all: Vec<usize> = (0..fmt.planes).collect();
        let c = random_clip(fmt, 2, &mut draws);
        let refs: Vec<Clip> = (0..5).map(|_| random_clip(fmt, 2, &mut draws)).collect();
        for refs in [&refs[..3], &refs[..]] {
            let extreme = |of: fn(f32, f32) -> f32| {
                refs[1..].iter().fold(refs[0].clone(), |c, r| havs::expr2(&c, r, &all, of))
            };
            let (bright, dark) = (extreme(f32::max), extreme(f32::min));
            for ovs in [0.0, 1.0, 3.0] {
                assert_same(&temporal_clamp(&c, refs, ovs), &clamp(&c, &bright, &dark, ovs));
            }
        }
    }
}

/// Les lignes écrites à la main contre celles de base : toutes les largeurs de 16 à 70 pixels que le
/// processeur prend, et des valeurs prises au hasard ou extrêmes.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
#[test]
fn rows_match_the_base() {
    let mut draws = Lcg(5);
    for n in (16..=70).filter(|&n| kernels::handles(n)) {
        let lines: [Vec<u8>; 6] = std::array::from_fn(|_| {
            let mut line = vec![0; n];
            pixels(&mut line, &mut draws);
            line
        });
        let [a, b, c, d, e, _] = lines.each_ref().map(|l| &l[..]);
        let both = |what: &str, base: &dyn Fn(&mut [u8]), hand: &dyn Fn(&mut [u8])| {
            let (mut x, mut y) = (vec![7u8; n], vec![9u8; n]);
            base(&mut x);
            hand(&mut y);
            assert_eq!(x, y, "{what}, {n} pixels");
        };
        let (w1, w2) = (merge_weight(0.357) as i16, merge_weight(0.125) as i16);
        // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
        unsafe {
            both(
                "average3",
                &|o| average3_row_base([a, b, c], o, w1),
                &|o| kernels::average3_row([a, b, c], o, w1),
            );
            both(
                "average5",
                &|o| average5_row_base([a, b, c, d, e], o, w1, w2),
                &|o| kernels::average5_row([a, b, c, d, e], o, w1, w2),
            );
            for w in [0, 3277, 32768] {
                both("search", &|o| search_row_base(a, b, c, o, w), &|o| kernels::search_row(a, b, c, o, w));
            }
            for precise in [false, true] {
                both(
                    "vresharp",
                    &|o| vresharp_row_base(a, b, c, o, precise),
                    &|o| kernels::vresharp_row(a, b, c, o, precise),
                );
            }
            both(
                "merge_twice",
                &|o| merge_twice_row_base(a, b, c, o, w1, w2),
                &|o| kernels::merge_twice_row(a, b, c, o, w1, w2),
            );
            for adj in [0.0f32, 0.25, 0.9, 1.3, 1.5, 2.7] {
                if !kernels::handles_sharpen(n) {
                    continue;
                }
                // Les sommes et la ligne ; ses deux colonnes de bord ne reviennent pas à ces
                // fonctions.
                let (mut x, mut y) = ((vec![0; n], vec![7; n]), (vec![1; n], vec![7; n]));
                sharpen_inner_base(d, [a, b, c], &mut x.0, &mut x.1, adj);
                kernels::sharpen_inner(d, [a, b, c], &mut y.0, &mut y.1, adj);
                assert_eq!((y.1[0], y.1[n - 1]), (7, 7));
                assert_eq!(x, y, "sharpen, {n} pixels, {adj}");
            }
        }
        let planes: [Plane; 6] = std::array::from_fn(|i| Plane::from_vec(n, 1, lines[i].clone()));
        let [c, r1, r2, r3, r4, r5] = planes.each_ref();
        // Les trois derniers dépassements ne sont pas des octets : la base s'en charge.
        for ovs in [0.0, 1.0, 3.0, 255.0, 1.5, -1.0, 300.0] {
            let three = [r1, r2, r3];
            assert!(temporal_clamp_plane(c, three, ovs) == temporal_clamp_base(c, three, ovs));
            let five = [r1, r2, r3, r4, r5];
            assert!(temporal_clamp_plane(c, five, ovs) == temporal_clamp_base(c, five, ovs));
        }
    }
}

/// Les mêmes, sur tout leur domaine : chaque somme de trois et de cinq pixels, chaque paire de
/// pixels.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
#[test]
fn rows_match_the_base_everywhere() {
    if !kernels::handles_sharpen(256) {
        return;
    }
    // Cinq pixels de somme 0 à 1275, et les trois premiers de somme 0 à 765.
    let all = 5 * 255 + 1;
    let spread = |i: usize, sum: usize| sum.saturating_sub(255 * i).min(255) as u8;
    let five: [Vec<u8>; 5] = std::array::from_fn(|i| (0..all).map(|sum| spread(i, sum)).collect());
    let five = five.each_ref().map(|r| &r[..]);
    let three = [five[0], five[1], five[2]];
    let ramp: Vec<u8> = (0..=255).collect();
    // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
    unsafe {
        for w in [1, 8192, 16384, 32767] {
            let (mut a, mut b) = (vec![0; all], vec![1; all]);
            average5_row_base(five, &mut a, w, w);
            kernels::average5_row(five, &mut b, w, w);
            assert_eq!(a, b);
            average3_row_base(three, &mut a, w);
            kernels::average3_row(three, &mut b, w);
            assert_eq!(a, b);
        }
        for y in 0..=255u8 {
            let flat = vec![y; 256];
            let (mut a, mut b) = (vec![0; 256], vec![1; 256]);
            // `tweak`, puis `search_expr`, de chaque paire (x, y).
            for [blurred, sharp, bobbed] in [[&flat, &ramp, &flat], [&flat, &flat, &ramp], [&ramp, &flat, &flat]] {
                search_row_base(blurred, sharp, bobbed, &mut a, 0);
                kernels::search_row(blurred, sharp, bobbed, &mut b, 0);
                assert_eq!(a, b, "{y}");
            }
            for precise in [false, true] {
                vresharp_row_base(&flat, &ramp, &flat, &mut a, precise);
                kernels::vresharp_row(&flat, &ramp, &flat, &mut b, precise);
                assert_eq!(a, b, "{y}");
            }
            // Un flou qui vaut `y` partout.
            let mut sums = vec![0; 256];
            for adj in [0.4f32, 0.75, 1.5, 1.9, 65536.0, 1e9] {
                sharpen_inner_base(&ramp, [&flat; 3], &mut sums, &mut a, adj);
                kernels::sharpen_inner(&ramp, [&flat; 3], &mut sums, &mut b, adj);
                assert_eq!(a[1..255], b[1..255], "{y}, {adj}");
            }
        }
    }
}

/// Les divisions entières de `average3_row_base` et de `average5_row_base` contre le calcul
/// flottant d'AverageFrames, pour toutes les sommes, en luma comme en chroma.
#[test]
fn averages_match_floating_point() {
    let float = |sum: i32, n: i32, neutral: i32| {
        vs::round_even((sum - n * neutral) as f32 * (1.0 / n as f32)) + neutral
    };
    for neutral in [0, 128] {
        for sum in 0..=5 * 255 {
            assert_eq!((sum + 2) / 5, float(sum, 5, neutral));
            if sum <= 3 * 255 {
                assert_eq!((sum + 1) / 3, float(sum, 3, neutral));
            }
        }
    }
}
