//! La recherche par rangées en NEON, pour les processeurs ARM : le pendant d'`avx2`. Le chemin est le
//! même, étape par étape, et deux choses changent :
//!
//! - Un registre ne tient que seize octets, mais il y en a trente-deux, et quatre calculs par cycle.
//!   Les SAD d'un lot avancent donc ensemble, deux lignes par tour, deux accumulateurs chacune :
//!   aucune n'attend la précédente.
//! - Le meilleur vecteur vit dans des registres ordinaires, d'où se tirent les adresses du lot
//!   suivant. Le faire passer d'un vecteur à l'autre, comme en AVX2, coûterait ici un aller et retour
//!   entre les deux moitiés du processeur.
//!
//! Ce que contient un registre, des octets ou des mots de 16 bits, seul `Lanes` le sait.

use super::{HEXAGON, Kernel, LOTS, Lot, Planes, RING, Refine, RowFn, SQUARE, Side, farthest, shallow, walk};
use crate::mvtools::Mv;
use crate::mvtools::sad::add_sad;
use crate::mvtools::search::LevelSearch;
use crate::mvtools::search::cost::Window;
use crate::pixel::{Depth, Pixel};
use std::arch::aarch64::*;

/// NEON fait partie du socle aarch64 : cette recherche y vaut toujours.
pub(super) fn available() -> bool {
    true
}

/// La recherche écrite pour des blocs de `bs` pixels de côté et leur chroma entrelacée, de `cw` octets
/// sur `ch` lignes, ou sans chroma (0 et 0).
pub(super) fn for_bytes<const PEL: usize>(bs: usize, cw: usize, ch: usize) -> Option<RowFn> {
    for_lanes::<Bytes, PEL>(bs, cw, ch)
}

/// De même pour des pixels de deux octets, qui ont `depth` bits ; `cw` compte des mots.
pub(super) fn for_words<const PEL: usize>(bs: usize, cw: usize, ch: usize, depth: Depth) -> Option<RowFn<u16>> {
    if shallow(bs, cw, ch, depth) {
        for_lanes::<Shorts, PEL>(bs, cw, ch)
    } else {
        for_lanes::<Words, PEL>(bs, cw, ch)
    }
}

fn for_lanes<L: Lanes, const PEL: usize>(bs: usize, cw: usize, ch: usize) -> Option<RowFn<L::Pixel>> {
    Some(match (bs, cw, ch) {
        (16, 0, 0) => walk::<Row<L, 16, 0, 0, PEL>>,
        (16, 16, 8) => walk::<Row<L, 16, 16, 8, PEL>>,
        (16, 16, 16) => walk::<Row<L, 16, 16, 16, PEL>>,
        (16, 32, 16) => walk::<Row<L, 16, 32, 16, PEL>>,
        (32, 0, 0) => walk::<Row<L, 32, 0, 0, PEL>>,
        (32, 32, 16) => walk::<Row<L, 32, 32, 16, PEL>>,
        (32, 32, 32) => walk::<Row<L, 32, 32, 32, PEL>>,
        (32, 64, 32) => walk::<Row<L, 32, 64, 32, PEL>>,
        _ => return None,
    })
}

/// Ce que tient un registre, et comment s'ajoutent les écarts de deux d'entre eux.
trait Lanes {
    type Pixel: Pixel;

    /// Les seize octets d'un registre, et des sommes partielles d'écarts.
    type Pixels: Copy;
    type Sums: Copy;

    /// Le plus grand produit d'un éloignement par lambda que sache prendre `charge`.
    const FARTHEST: f64 = i32::MAX as f64;

    unsafe fn load(p: *const Self::Pixel) -> Self::Pixels;
    unsafe fn zero() -> Self::Sums;

    /// `acc` et l'écart de deux registres.
    unsafe fn add(acc: Self::Sums, a: Self::Pixels, b: Self::Pixels) -> Self::Sums;

    /// Deux accumulateurs, réduits à quatre sommes partielles.
    unsafe fn finish(a: Self::Sums, b: Self::Sums) -> uint32x4_t;

    /// to + ((a · b) >> 8), voie par voie : ce que b 256es prennent à une SAD, ou l'amende d'un
    /// éloignement, que `farthest` a borné.
    #[inline(always)]
    unsafe fn charge(to: uint32x4_t, a: uint32x4_t, b: uint32x4_t) -> uint32x4_t {
        // SAFETY : NEON fait partie du socle aarch64.
        unsafe { vsraq_n_u32::<8>(to, vmulq_u32(a, b)) }
    }
}

/// Des octets.
enum Bytes {}

impl Lanes for Bytes {
    type Pixel = u8;
    type Pixels = uint8x16_t;
    type Sums = uint32x4_t;

    #[inline(always)]
    unsafe fn load(p: *const u8) -> uint8x16_t {
        // SAFETY : garanti par l'appelant.
        unsafe { vld1q_u8(p) }
    }

    #[inline(always)]
    unsafe fn zero() -> uint32x4_t {
        // SAFETY : NEON fait partie du socle aarch64.
        unsafe { vdupq_n_u32(0) }
    }

    #[inline(always)]
    unsafe fn add(acc: uint32x4_t, a: uint8x16_t, b: uint8x16_t) -> uint32x4_t {
        // SAFETY : idem.
        unsafe { add_sad(acc, a, b) }
    }

    #[inline(always)]
    unsafe fn finish(a: uint32x4_t, b: uint32x4_t) -> uint32x4_t {
        // SAFETY : idem.
        unsafe { vaddq_u32(a, b) }
    }
}

/// Des mots de 16 bits, tous utiles : `uadalp` en ajoute les écarts deux par deux, sur 32 bits.
enum Words {}

impl Lanes for Words {
    type Pixel = u16;
    type Pixels = uint16x8_t;
    type Sums = uint32x4_t;

    /// Une amende sous 2^27 : ajoutée au double de la plus grande SAD, elle laisse libres trois bits.
    const FARTHEST: f64 = (1u64 << 35) as f64;

    #[inline(always)]
    unsafe fn load(p: *const u16) -> uint16x8_t {
        // SAFETY : garanti par l'appelant.
        unsafe { vld1q_u16(p) }
    }

    #[inline(always)]
    unsafe fn zero() -> uint32x4_t {
        // SAFETY : NEON fait partie du socle aarch64.
        unsafe { vdupq_n_u32(0) }
    }

    #[inline(always)]
    unsafe fn add(acc: uint32x4_t, a: uint16x8_t, b: uint16x8_t) -> uint32x4_t {
        // SAFETY : idem.
        unsafe { vpadalq_u16(acc, vabdq_u16(a, b)) }
    }

    #[inline(always)]
    unsafe fn finish(a: uint32x4_t, b: uint32x4_t) -> uint32x4_t {
        // SAFETY : idem.
        unsafe { vaddq_u32(a, b) }
    }

    /// Le produit d'une telle SAD peut passer 2^32 : on le prend sur 64 bits.
    #[inline(always)]
    unsafe fn charge(to: uint32x4_t, a: uint32x4_t, b: uint32x4_t) -> uint32x4_t {
        // SAFETY : idem.
        unsafe {
            let low = vshrn_n_u64::<8>(vmull_u32(vget_low_u32(a), vget_low_u32(b)));
            vaddq_u32(to, vshrn_high_n_u64::<8>(low, vmull_high_u32(a, b)))
        }
    }
}

/// Des mots assez peu profonds pour que les écarts de tout un bloc s'ajoutent sur 16 bits (`shallow`).
enum Shorts {}

impl Lanes for Shorts {
    type Pixel = u16;
    type Pixels = uint16x8_t;
    type Sums = uint16x8_t;

    #[inline(always)]
    unsafe fn load(p: *const u16) -> uint16x8_t {
        // SAFETY : garanti par l'appelant.
        unsafe { vld1q_u16(p) }
    }

    #[inline(always)]
    unsafe fn zero() -> uint16x8_t {
        // SAFETY : NEON fait partie du socle aarch64.
        unsafe { vdupq_n_u16(0) }
    }

    #[inline(always)]
    unsafe fn add(acc: uint16x8_t, a: uint16x8_t, b: uint16x8_t) -> uint16x8_t {
        // SAFETY : idem.
        unsafe { vabaq_u16(acc, a, b) }
    }

    #[inline(always)]
    unsafe fn finish(a: uint16x8_t, b: uint16x8_t) -> uint32x4_t {
        // SAFETY : idem.
        unsafe { vpadalq_u16(vpaddlq_u16(a), b) }
    }
}

/// Ce que la recherche garde le long d'une rangée. Les blocs font BS x BS pixels ; ceux de chroma, CW
/// nombres sur CH lignes.
struct Row<L: Lanes, const BS: usize, const CW: usize, const CH: usize, const PEL: usize> {
    planes: Planes<L::Pixel, BS, CW, CH, PEL>,
    /// La fenêtre du bloc en cours, et le mouvement d'ensemble.
    window: Window,
    global: Mv,
    refine: Refine,
    first_row: bool,
    /// Ce que rend `farthest`.
    far: u32,
    /// Ce que paient, en 256es de leur SAD, zéro, le mouvement d'ensemble et le vecteur attendu ; puis
    /// un vecteur nouveau, sa SAD comprise.
    tolls: uint32x4_t,
    new: uint32x4_t,
}

/// Les SAD de huit vecteurs, ou leurs coûts, ou les vecteurs eux-mêmes, x dans les 16 bits du bas et y
/// dans ceux du haut.
type Eight = [uint32x4_t; 2];

impl<L: Lanes, const BS: usize, const CW: usize, const CH: usize, const PEL: usize> Kernel
    for Row<L, BS, CW, CH, PEL>
{
    type Pixel = L::Pixel;

    #[inline(always)]
    unsafe fn new(search: &LevelSearch<L::Pixel>, (bx, by): (usize, usize), forward: bool) -> Self {
        let rules = &search.rules;
        // SAFETY : garanti par l'appelant.
        unsafe {
            Row {
                planes: Planes::new(search, (bx, by), forward),
                window: search.window(bx, by),
                global: search.global,
                refine: Refine::of(rules).expect("vérifié par row_search"),
                first_row: by == 0,
                far: farthest(rules.lambda, L::FARTHEST) as u32,
                tolls: vld1q_u32([rules.pzero as u32, rules.pglobal as u32, 0, 0].as_ptr()),
                new: vdupq_n_u32(256 + rules.pnew as u32),
            }
        }
    }

    #[inline(always)]
    unsafe fn search(&mut self, expected: &Mv, lambda: i64, around: [&Mv; 3]) -> Option<Mv> {
        // SAFETY : garanti par l'appelant : tout vecteur de la fenêtre désigne des blocs des plans, et
        // seuls ceux-là sont lus.
        unsafe {
            self.global = self.window.clip(self.global);
            let (vectors, expected) = self.starts(expected, around);
            let distance = vectors.map(|v| squares(vsubq_s16(vreinterpretq_s16_u32(v), expected)));
            if vmaxvq_u32(vmaxq_u32(distance[0], distance[1])) > self.far {
                return None;
            }
            let (x, y) = unpair(vgetq_lane_u32::<0>(vreinterpretq_u32_s16(expected)));
            let toll = Toll { x, y, lambda: vdupq_n_u32(lambda as u32), new: self.new };

            let sad = self.start_sads(vectors);
            // Zéro et le mouvement d'ensemble paient leur droit d'entrée, le vecteur attendu rien, les
            // autres leur éloignement : un produit par vecteur.
            let own = vcombine_u32(vdup_n_u32(!0), vdup_n_u32(0));
            let paid = vbslq_u32(own, sad[0], distance[0]);
            let price = vsetq_lane_u32::<3>(lambda as u32, self.tolls);
            let cost = [L::charge(sad[0], paid, price), L::charge(sad[1], distance[1], toll.lambda)];
            let (least, rank) = cheapest(cost);
            let (x, y) = unpair(lane(vectors, rank));

            // Tous les points que l'on essaiera autour de lui doivent tenir dans la fenêtre.
            let (reach, Window { x: [x0, x1], y: [y0, y1] }) = (self.refine.reach(), self.window);
            if x - reach < x0 || x + reach > x1 || y - reach < y0 || y + reach > y1 {
                return None;
            }
            let Best { x, y, sad, .. } = self.refine(&toll, Best { x, y, sad: lane(sad, rank), cost: least });
            Some(Mv { x, y, sad: i64::from(sad) })
        }
    }

    #[inline(always)]
    unsafe fn global(&self) -> (i32, i32) {
        (self.global.x, self.global.y)
    }

    /// Avec chaque bloc, la place augmente d'un pas, et les vecteurs permis diminuent d'autant.
    #[inline(always)]
    unsafe fn next(&mut self) {
        self.planes.next();
        self.window.x = self.window.x.map(|x| x - self.planes.luma.step);
    }
}

impl<L: Lanes, const BS: usize, const CW: usize, const CH: usize, const PEL: usize> Row<L, BS, CW, CH, PEL> {
    /// Les sept vecteurs de départ, dans l'ordre de MVTools : zéro, le mouvement d'ensemble, le vecteur
    /// attendu, la médiane des voisins, et les trois voisins. Le huitième, encore le vecteur attendu,
    /// ne peut l'emporter sur le troisième, son égal. Et le vecteur attendu, dans toutes les voies.
    #[inline(always)]
    unsafe fn starts(&self, expected: &Mv, [last, above, next]: [&Mv; 3]) -> (Eight, int16x8_t) {
        // SAFETY : NEON fait partie du socle aarch64 ; x et y sont les huit premiers octets d'un `Mv`.
        unsafe {
            let xy = |v: &Mv| vld1_s32(&raw const *v as *const i32);
            let first = vcombine_s32(xy(expected), xy(last));
            let four = vqmovn_high_s32(vqmovn_s32(first), vcombine_s32(xy(above), xy(next)));
            let Window { x: [x0, x1], y: [y0, y1] } = self.window;
            let four = vreinterpretq_s32_s16(vminq_s16(vmaxq_s16(four, every(x0, y0)), every(x1, y1)));

            let of = |v: int32x2_t| vreinterpret_s16_s32(v);
            let a = of(vdup_laneq_s32::<1>(four));
            let median = if self.first_row {
                a
            } else {
                let (b, c) = (of(vdup_laneq_s32::<2>(four)), of(vdup_laneq_s32::<3>(four)));
                vmax_s16(vmin_s16(a, b), vmin_s16(vmax_s16(a, b), c))
            };
            let zero = vset_lane_s32::<1>(pair(self.global.x, self.global.y), vdup_n_s32(0));
            let half = vcombine_s32(zero, vzip1_s32(vget_low_s32(four), vreinterpret_s32_s16(median)));
            let vectors = [half, vextq_s32::<1>(four, four)].map(|v| vreinterpretq_u32_s32(v));
            (vectors, vreinterpretq_s16_s32(vdupq_laneq_s32::<0>(four)))
        }
    }

    /// Les SAD des vecteurs de départ, luma et chroma. Beaucoup de ces vecteurs se répètent : chacun
    /// n'est calculé qu'une fois, et sa SAD donnée à tous ses rangs.
    #[inline(always)]
    unsafe fn start_sads(&self, start: Eight) -> Eight {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let mut vectors = [0u32; 8];
            vst1q_u32(vectors.as_mut_ptr(), start[0]);
            vst1q_u32(vectors.as_mut_ptr().add(4), start[1]);
            let mut sads = [vdupq_n_u32(0); 2];
            // Un bit par vecteur à calculer encore.
            let mut todo = 0b1111_1111u32;
            while todo != 0 {
                let v = vectors[todo.trailing_zeros() as usize & 7];
                let (x, y) = unpair(v);
                let mut sad = self.planes.luma.sad::<L>(x, y);
                if let Some(chroma) = &self.planes.chroma {
                    sad += chroma.sad::<L>(x, y);
                }
                let same = start.map(|s| vceqq_u32(s, vdupq_n_u32(v)));
                for k in 0..2 {
                    sads[k] = vbslq_u32(same[k], vdupq_n_u32(sad), sads[k]);
                }
                todo &= !ranks(same);
            }
            sads
        }
    }

    /// Le motif, autour du meilleur vecteur de départ.
    #[inline(always)]
    unsafe fn refine(&self, toll: &Toll, best: Best) -> Best {
        let center = (best.x, best.y);
        // SAFETY : garanti par l'appelant.
        unsafe {
            if self.refine == Refine::Rings {
                let best = self.judge::<SQUARE>(toll, best, center);
                let best = self.judge::<RING>(toll, best, center);
                return self.judge::<{ RING + 1 }>(toll, best, center);
            }
            let mut best = best;
            if self.refine == Refine::Hexagon {
                best = self.judge::<HEXAGON>(toll, best, center);
            }
            self.judge::<SQUARE>(toll, best, (best.x, best.y))
        }
    }

    /// Le meilleur, une fois jugés les points d'un lot autour de (x, y). Comme dans MVTools, on ne
    /// regarde la chroma que si la luma n'a pas déjà condamné tous les points ; elle paie `pnew` à
    /// part, arrondi compris.
    #[inline(always)]
    unsafe fn judge<const LOT: usize>(&self, toll: &Toll, best: Best, (x, y): (i32, i32)) -> Best {
        let points = &POINTS[LOT];
        // SAFETY : garanti par l'appelant.
        unsafe {
            let mut sad = self.planes.luma.lot::<L, LOT>(x, y);
            let distance = toll.distance(x, y, points);
            let mut cost = [vdupq_n_u32(0); 2];
            for i in 0..2 {
                cost[i] = L::charge(L::charge(cost[i], distance[i], toll.lambda), sad[i], toll.new);
            }
            let (mut least, mut rank) = cheapest(cost);
            if let Some(chroma) = &self.planes.chroma
                && least < best.cost
            {
                let chroma = chroma.lot::<L, LOT>(x, y);
                for i in 0..2 {
                    sad[i] = vaddq_u32(sad[i], chroma[i]);
                    cost[i] = L::charge(cost[i], chroma[i], toll.new);
                }
                (least, rank) = cheapest(cost);
            }
            let (dx, dy) = (i32::from(points.x[rank]), i32::from(points.y[rank]));
            let found = Best { x: x + dx, y: y + dy, sad: lane(sad, rank), cost: least };
            if least < best.cost { found } else { best }
        }
    }
}

/// Ce que coûte un vecteur, les SAD connues.
struct Toll {
    /// Le vecteur attendu, l'amende de l'éloignement, et 256 + `pnew`.
    x: i32,
    y: i32,
    lambda: uint32x4_t,
    new: uint32x4_t,
}

impl Toll {
    /// Les carrés des distances au vecteur attendu, pour les `points` autour de (x, y). Un vecteur tient
    /// sur 15 bits, comme son écart à un autre de la même fenêtre.
    #[inline(always)]
    unsafe fn distance(&self, x: i32, y: i32, points: &Points) -> Eight {
        // SAFETY : NEON fait partie du socle aarch64 ; huit points à lire.
        unsafe {
            let dx = vaddq_s16(vdupq_n_s16((x - self.x) as i16), vld1q_s16(points.x.as_ptr()));
            let dy = vaddq_s16(vdupq_n_s16((y - self.y) as i16), vld1q_s16(points.y.as_ptr()));
            let (lx, ly) = (vget_low_s16(dx), vget_low_s16(dy));
            let low = vmlal_s16(vmull_s16(lx, lx), ly, ly);
            [low, vmlal_high_s16(vmull_high_s16(dx, dx), dy, dy)].map(|v| vreinterpretq_u32_s32(v))
        }
    }
}

/// Le meilleur vecteur d'un bloc.
#[derive(Clone, Copy)]
struct Best {
    x: i32,
    y: i32,
    sad: u32,
    cost: u32,
}

/// Le coût du moins cher de huit vecteurs et son rang, le premier à coût égal : le plus petit des
/// coût · 8 + rang.
#[inline(always)]
unsafe fn cheapest(cost: Eight) -> (u32, usize) {
    const RANKS: [u32; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
    // SAFETY : huit rangs à lire ; NEON fait partie du socle aarch64.
    let least = unsafe {
        let key = |i: usize| vsliq_n_u32::<3>(vld1q_u32(RANKS[4 * i..].as_ptr()), cost[i]);
        vminvq_u32(vminq_u32(key(0), key(1)))
    };
    (least >> 3, least as usize & 7)
}

/// La valeur de rang `i` parmi huit.
#[inline(always)]
unsafe fn lane(v: Eight, i: usize) -> u32 {
    let mut out = [0u32; 8];
    // SAFETY : huit entiers à écrire.
    unsafe {
        vst1q_u32(out.as_mut_ptr(), v[0]);
        vst1q_u32(out.as_mut_ptr().add(4), v[1]);
    }
    out[i & 7]
}

/// Un bit par voie pleine de `same`, dans l'ordre des rangs.
#[inline(always)]
unsafe fn ranks(same: Eight) -> u32 {
    const BITS: [u16; 8] = [1, 2, 4, 8, 16, 32, 64, 128];
    // SAFETY : huit mots à lire ; NEON fait partie du socle aarch64.
    unsafe {
        let words = vuzp1q_u16(vreinterpretq_u16_u32(same[0]), vreinterpretq_u16_u32(same[1]));
        u32::from(vaddvq_u16(vandq_u16(words, vld1q_u16(BITS.as_ptr()))))
    }
}

/// x² + y² pour quatre vecteurs.
#[inline(always)]
unsafe fn squares(v: int16x8_t) -> uint32x4_t {
    // SAFETY : NEON fait partie du socle aarch64.
    unsafe {
        let low = vmull_s16(vget_low_s16(v), vget_low_s16(v));
        vreinterpretq_u32_s32(vpaddq_s32(low, vmull_high_s16(v, v)))
    }
}

const fn pair(x: i32, y: i32) -> i32 {
    (x & 0xffff) | (y << 16)
}

const fn unpair(v: u32) -> (i32, i32) {
    (v as i16 as i32, v as i32 >> 16)
}

/// Le vecteur (x, y) répété, un mot de 16 bits par coordonnée.
#[inline(always)]
unsafe fn every(x: i32, y: i32) -> int16x8_t {
    // SAFETY : NEON fait partie du socle aarch64.
    unsafe { vreinterpretq_s16_s32(vdupq_n_s32(pair(x, y))) }
}

/// Les points d'un lot, x d'un côté et y de l'autre.
struct Points {
    x: [i16; 8],
    y: [i16; 8],
}

impl Points {
    const fn new(lot: Lot) -> Points {
        let mut out = Points { x: [0; 8], y: [0; 8] };
        let mut i = 0;
        while i < 8 {
            out.x[i] = lot[i][0];
            out.y[i] = lot[i][1];
            i += 1;
        }
        out
    }
}

static POINTS: [Points; 4] = [Points::new(LOTS[0]), Points::new(LOTS[1]), Points::new(LOTS[2]), Points::new(LOTS[3])];

impl<P: Pixel, const C: usize, const BS: usize, const W: usize, const H: usize, const PEL: usize>
    Side<P, C, BS, W, H, PEL>
{
    /// Les SAD du bloc source contre N blocs de la référence, en quatre sommes partielles chacune. Les
    /// N avancent ensemble ; quand un registre tient toute une ligne, les paires et les impaires ont
    /// chacune leur accumulateur, et sinon, les colonnes.
    #[inline(always)]
    unsafe fn sads<L: Lanes<Pixel = P>, const N: usize>(&self, at: [*const P; N]) -> [uint32x4_t; N] {
        // SAFETY : garanti par l'appelant ; les blocs comptent un nombre pair de lignes.
        unsafe {
            let lanes = 16 / size_of::<P>();
            let across = if W > lanes { W / lanes } else { 1 };
            let mut acc = [[L::zero(); 2]; N];
            let mut y = 0;
            while y < H {
                let mut i = 0;
                while i < 2 * across {
                    let off = (y + i / across) * self.pitch + i % across * lanes;
                    let s = L::load(self.src.add(off));
                    let mut n = 0;
                    while n < N {
                        acc[n][i % 2] = L::add(acc[n][i % 2], s, L::load(at[n].add(off)));
                        n += 1;
                    }
                    i += 1;
                }
                y += 2;
            }
            acc.map(|[a, b]| L::finish(a, b))
        }
    }

    /// La SAD contre le bloc que désigne un seul vecteur.
    #[inline(always)]
    unsafe fn sad<L: Lanes<Pixel = P>>(&self, x: i32, y: i32) -> u32 {
        // SAFETY : garanti par l'appelant.
        unsafe { vaddvq_u32(self.sads::<L, 1>([self.at(x, y)])[0]) }
    }

    /// Les SAD des points du lot autour de (x, y).
    #[inline(always)]
    unsafe fn lot<L: Lanes<Pixel = P>, const LOT: usize>(&self, x: i32, y: i32) -> Eight {
        let points = &POINTS[LOT];
        // SAFETY : garanti par l'appelant.
        unsafe {
            let at = |i: usize| self.at(x + i32::from(points.x[i]), y + i32::from(points.y[i]));
            match (LOT, Self::YR) {
                (HEXAGON, 1) => self.hexagon::<L>(x, y),
                (HEXAGON, _) => {
                    let [a, b, c, d, e, f] = self.sads::<L, 6>(std::array::from_fn(at));
                    sums([a, b, c, d, e, f, f, f])
                }
                (SQUARE, 1) => self.square::<L>(x, y),
                (SQUARE, _) => self.small_square::<L>(x, y),
                _ => sums(self.sads::<L, 8>(std::array::from_fn(at))),
            }
        }
    }

    /// L'hexagone autour de (x, y). Ses points ne tombent que dans deux sous-plans, à deux pixels ou
    /// quatre lignes d'écart.
    #[inline(always)]
    unsafe fn hexagon<L: Lanes<Pixel = P>>(&self, x: i32, y: i32) -> Eight {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let (left, corner) = (self.at(x - 2, y), self.at(x - 1, y - 2));
            let (right, other) = (self.beside(left, x - 2, y, 2), self.beside(corner, x - 1, y - 2, 1));
            let below = 4 / PEL * self.pitch;
            let blocks = [left, corner.add(below), other.add(below), right, other, corner];
            let [a, b, c, d, e, f] = self.sads::<L, 6>(blocks);
            sums([a, b, c, d, e, f, f, f])
        }
    }

    /// Le premier tour de carré autour de (x, y).
    #[inline(always)]
    unsafe fn square<L: Lanes<Pixel = P>>(&self, x: i32, y: i32) -> Eight {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let (up_left, left) = (self.at(x - 1, y - 1), self.at(x - 1, y));
            let (up_right, right) = (self.beside(up_left, x - 1, y - 1, 1), self.beside(left, x - 1, y, 1));
            let below = 2 / PEL * self.pitch;
            let (low_left, low_right) = (up_left.add(below), up_right.add(below));
            if Self::XR == 2 {
                // Le plan est réduit en largeur : la colonne du milieu tombe sur celle de gauche ou sur
                // celle de droite.
                let blocks = [up_left, left, low_left, up_right, right, low_right];
                let [l0, l1, l2, r0, r1, r2] = self.sads::<L, 6>(blocks);
                let joins_left = vdupq_n_u32(if x / 2 == (x - 1) / 2 { !0 } else { 0 });
                let (above, under) = (vbslq_u32(joins_left, l0, r0), vbslq_u32(joins_left, l2, r2));
                return sums([above, under, l1, r1, l0, l2, r0, r2]);
            }
            let above = self.at(x, y - 1);
            let blocks = [above, above.add(below), left, right, up_left, low_left, up_right, low_right];
            sums(self.sads::<L, 8>(blocks))
        }
    }

    /// Le même tour dans un plan réduit de moitié sur les deux axes : ses huit points n'y désignent plus
    /// que quatre blocs au plus, ceux des coins.
    #[inline(always)]
    unsafe fn small_square<L: Lanes<Pixel = P>>(&self, x: i32, y: i32) -> Eight {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let [left, right] = [x - 1, x + 1].map(|x| [self.at(x, y - 1), self.at(x, y + 1)]);
            let [a, b, c, d] = self.sads::<L, 4>([left[0], left[1], right[0], right[1]]);
            let corners = vpaddq_u32(vpaddq_u32(a, b), vpaddq_u32(c, d));
            // Le milieu, sur chaque axe, rejoint le coin d'avant ou celui d'après.
            let (right, low) = (usize::from(x / 2 != (x - 1) / 2), usize::from(y / 2 != (y - 1) / 2));
            let sides = vld1q_u8(SIDES[2 * right + low].as_ptr());
            [vreinterpretq_u32_u8(vqtbl1q_u8(vreinterpretq_u8_u32(corners), sides)), corners]
        }
    }
}

/// Pour les quatre points des côtés du carré, dans l'ordre du lot (dessus, dessous, gauche, droite), les
/// octets du coin qu'ils rejoignent : haut gauche, bas gauche, haut droit, bas droit. Rangé par
/// 2 · (le milieu va à droite) + (il va en bas).
static SIDES: [[u8; 16]; 4] = [sides(0, 0), sides(0, 1), sides(1, 0), sides(1, 1)];

const fn sides(right: u8, low: u8) -> [u8; 16] {
    let corner = [2 * right, 2 * right + 1, low, 2 + low];
    let mut out = [0; 16];
    let mut i = 0;
    while i < 16 {
        out[i] = 4 * corner[i / 4] + i as u8 % 4;
        i += 1;
    }
    out
}

/// Huit accumulateurs, chacun de quatre sommes partielles, réduits à huit sommes.
#[inline(always)]
unsafe fn sums(a: [uint32x4_t; 8]) -> Eight {
    // SAFETY : NEON fait partie du socle aarch64.
    unsafe {
        let four = |i: usize| vpaddq_u32(vpaddq_u32(a[i], a[i + 1]), vpaddq_u32(a[i + 2], a[i + 3]));
        [four(0), four(4)]
    }
}
