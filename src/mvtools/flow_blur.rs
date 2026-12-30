//! MFlowBlur : le flou de bougé d'un obturateur plus ouvert (MVFlowBlur.c, MaskFun.cpp).
//!
//! Une caméra qui filme 25 images par seconde laisse un objet s'étaler le long de sa course. QTGMC en
//! fait 50, deux fois moins longues, et peut rendre l'étalement perdu : chaque pixel devient la
//! moyenne de ceux que l'on rencontre le long de son vecteur, d'un côté du temps puis de l'autre.

use super::enlarge::enlarge;
use super::planes::{PelPlane, SuperClip};
use super::{Mv, VectorClip, VectorField};
use crate::clip::Clip;
use crate::pixel::Pixel;
use crate::plane::{Frame, Plane};
use crate::pool::filled;

/// MFlowBlur, avec `prec=1` : l'image n, étalée sur `blur` pour cent de l'intervalle entre deux
/// images. Elle lit les vecteurs qui mènent à elle : ceux de l'image d'avant vers la suivante
/// (`after`), ceux de l'image d'après vers la précédente (`before`). Sans eux, au bord du clip ou à un
/// changement de scène, elle passe telle quelle.
#[track_caller]
pub fn mflowblur<P: Pixel>(
    sup: &SuperClip<P>,
    after: &VectorClip,
    before: &VectorClip,
    blur: f64,
    thscd1: i64,
    thscd2: i64,
) -> Clip<P> {
    let (sup, after, before) = (sup.clone(), after.clone(), before.clone());
    let (fmt, fps, len, delta) = (sup.clip.fmt, sup.clip.fps, sup.clip.len(), after.delta);
    // La part des vecteurs à parcourir de chaque côté, en 256es ; le calcul est en simple précision.
    let part = (blur as f32 * 256.0 / 200.0) as i32;
    Clip::new(fmt, fps, len, move |n| {
        let here = sup.clip.get(n);
        if n < delta || n + delta >= len {
            return (*here).clone();
        }
        let (next, previous) = (before.node.get(n + delta), after.node.get(n - delta));
        if !next.usable(thscd1, thscd2) || !previous.usable(thscd1, thscd2) {
            return (*here).clone();
        }
        let (fields, there) = ([&*next, &*previous], sup.node.get(n));
        let mut planes = Vec::from(blurred(&there.finest().luma, fields, (1, 1), (fmt.w, fmt.h), part));
        if !fmt.is_gray() {
            let uv = there.finest().chroma();
            let ratio = (1 << fmt.ssx, 1 << fmt.ssy);
            planes.extend(blurred(uv, fields, ratio, (fmt.w / ratio.0, fmt.h / ratio.1), part));
        }
        Frame { planes }
    })
}

/// La luma (C = 1) ou les deux plans de la chroma (C = 2), étalés le long des vecteurs de chacun des
/// `fields` (RealFlowBlur).
///
/// Les points sont pris à pas réguliers, un par unité de vecteur au plus, dans l'image agrandie au
/// `pel` : les sous-plans de `fine`.
fn blurred<P: Pixel, const C: usize>(
    fine: &PelPlane<P, C>,
    fields: [&VectorField; 2],
    ratio: (usize, usize),
    (w, h): (usize, usize),
    part: i32,
) -> [Plane<P>; C] {
    let pel = fine.pel as i32;
    let courses = fields.map(|field| Course::new(field, ratio, (w, h), pel));
    std::array::from_fn(|c| {
        Plane::from_rows(w, h, |y, out| {
            for (x, o) in out.iter_mut().enumerate() {
                let sample = |dx: i32, dy: i32| {
                    let there = fine.at(x as i32 * pel + dx, y as i32 * pel + dy);
                    there.plane[there.start + c].int()
                };
                let (mut sum, mut count) = (sample(0, 0), 1);
                for course in &courses {
                    // Le chemin, en 256es d'unité de vecteur, puis un seul de ses pas.
                    let (dx, dy) = (course.x[y * w + x] * part, course.y[y * w + x] * part);
                    let steps = dx.abs().max(dy.abs()) >> 8;
                    if steps > 0 {
                        let (dx, dy) = (dx / steps, dy / steps);
                        sum += (1..=steps).map(|i| sample((i * dx) >> 8, (i * dy) >> 8)).sum::<i32>();
                        count += steps;
                    }
                }
                *o = P::new(sum / count);
            }
        })
    })
}

/// Le mouvement de chaque pixel d'un plan : les vecteurs des blocs, agrandis (simpleResize_int16_t).
struct Course {
    x: Vec<i32>,
    y: Vec<i32>,
}

impl Course {
    /// Chaque vecteur est ramené dans l'image : de la place de son pixel, il ne mène pas dehors.
    fn new(field: &VectorField, (xr, yr): (usize, usize), (w, h): (usize, usize), pel: i32) -> Course {
        let axis = |coordinate: fn(&Mv) -> i32, ratio: usize, along: fn(usize, usize) -> usize, length: usize| {
            // MVTools range les vecteurs sur 16 bits ; il les réduit de moitié pour la chroma.
            let halve = usize::from(ratio == 2);
            let small: Vec<i16> = field.mv.iter().map(|v| coordinate(v) as i16 >> halve).collect();
            let mut out = filled(w * h, 0);
            enlarge(&small, (field.blocks.nbx, field.blocks.nby), (w, h), |x, y, v| {
                let place = along(x, y) as i32 * pel;
                out[y * w + x] = v.min(length as i32 * pel - place - 1).max(-place);
            });
            out
        };
        Course { x: axis(|v| v.x, xr, |x, _| x, w), y: axis(|v| v.y, yr, |_, y| y, h) }
    }
}
