//! La recherche par rangées en AVX2 : tout tient en registres, et les vecteurs d'un lot se jugent
//! huit à la fois.
//!
//! Un vecteur tient ici sur 32 bits : x dans les 16 du bas, y dans ceux du haut.
//!
//! Des blocs, ces fonctions ne connaissent que des morceaux de 32 octets, et ne font que lire et
//! comparer. Ce qu'un morceau contient, des octets ou des mots de 16 bits, seul `Lanes` le sait.

use super::{HEXAGON, Kernel, LOTS, Lot, Planes, RING, Refine, RowFn, SQUARE, Side, farthest, shallow, walk};
use crate::mvtools::Mv;
use crate::mvtools::search::LevelSearch;
use crate::mvtools::search::cost::Window;
use crate::pixel::{Depth, Pixel};
use std::arch::x86_64::*;

/// Vrai si ce processeur a les instructions de cette recherche.
pub(super) fn available() -> bool {
    std::is_x86_feature_detected!("avx2")
}

/// La recherche écrite pour des blocs de `bs` pixels de côté et leur chroma entrelacée, de `cw` octets
/// sur `ch` lignes, ou sans chroma (0 et 0).
pub(super) fn for_bytes<const PEL: usize>(bs: usize, cw: usize, ch: usize) -> Option<RowFn> {
    Some(match (bs, cw, ch) {
        (16, 0, 0) => search_row::<Bytes, 16, 8, 0, 0, 0, PEL>,
        (16, 16, 8) => search_row::<Bytes, 16, 8, 16, 8, 4, PEL>,
        (16, 16, 16) => search_row::<Bytes, 16, 8, 16, 16, 8, PEL>,
        (16, 32, 16) => search_row::<Bytes, 16, 8, 32, 16, 16, PEL>,
        (32, 0, 0) => search_row::<Bytes, 32, 32, 0, 0, 0, PEL>,
        (32, 32, 16) => search_row::<Bytes, 32, 32, 32, 16, 16, PEL>,
        (32, 32, 32) => search_row::<Bytes, 32, 32, 32, 32, 32, PEL>,
        (32, 64, 32) => search_row::<Bytes, 32, 32, 64, 32, 64, PEL>,
        _ => return None,
    })
}

/// De même pour des pixels de deux octets, qui ont `depth` bits ; `cw` compte des mots.
pub(super) fn for_words<const PEL: usize>(bs: usize, cw: usize, ch: usize, depth: Depth) -> Option<RowFn<u16>> {
    if shallow(bs, cw, ch, depth) {
        rows_of_words::<Shorts, PEL>(bs, cw, ch)
    } else {
        rows_of_words::<Words, PEL>(bs, cw, ch)
    }
}

fn rows_of_words<L: Lanes<Pixel = u16>, const PEL: usize>(bs: usize, cw: usize, ch: usize) -> Option<RowFn<u16>> {
    Some(match (bs, cw, ch) {
        (16, 0, 0) => search_row::<L, 16, 16, 0, 0, 0, PEL>,
        (16, 16, 8) => search_row::<L, 16, 16, 16, 8, 8, PEL>,
        (16, 16, 16) => search_row::<L, 16, 16, 16, 16, 16, PEL>,
        (16, 32, 16) => search_row::<L, 16, 16, 32, 16, 32, PEL>,
        (32, 0, 0) => search_row::<L, 32, 64, 0, 0, 0, PEL>,
        (32, 32, 16) => search_row::<L, 32, 64, 32, 16, 32, PEL>,
        (32, 32, 32) => search_row::<L, 32, 64, 32, 32, 64, PEL>,
        (32, 64, 32) => search_row::<L, 32, 64, 64, 32, 128, PEL>,
        _ => return None,
    })
}

/// Ce que sont les 32 octets d'un morceau, et comment s'ajoutent leurs écarts. Une fois passés les
/// morceaux d'un bloc, sa SAD est la somme de huit entiers de 32 bits.
trait Lanes {
    type Pixel: Pixel;

    /// Le plus grand produit d'un éloignement par lambda que sache prendre `share`.
    const FARTHEST: f64 = i32::MAX as f64;

    /// D'où partir, avant d'ajouter les écarts de U morceaux.
    unsafe fn start<const U: usize>() -> __m256i;

    /// `acc` et l'écart de deux morceaux.
    unsafe fn add(acc: __m256i, a: __m256i, b: __m256i) -> __m256i;

    /// Les huit entiers, une fois passé le dernier morceau.
    unsafe fn finish(acc: __m256i) -> __m256i;

    /// (a · b) >> 8, voie par voie : ce que b 256es prennent à une SAD, ou l'amende d'un éloignement, que
    /// `farthest` a borné.
    #[inline(always)]
    unsafe fn share(a: __m256i, b: __m256i) -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe { _mm256_srli_epi32::<8>(_mm256_mullo_epi32(a, b)) }
    }

    /// Quatre fois huit entiers, réduits à quatre sommes dans chaque moitié, qu'il reste à ajouter.
    #[inline(always)]
    unsafe fn four_sums(a: __m256i, b: __m256i, c: __m256i, d: __m256i) -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe { _mm256_hadd_epi32(_mm256_hadd_epi32(a, b), _mm256_hadd_epi32(c, d)) }
    }
}

/// Des octets. psadbw ajoute leurs écarts huit par huit, en quatre entiers de 64 bits, dont la moitié
/// haute reste nulle.
enum Bytes {}

impl Lanes for Bytes {
    type Pixel = u8;

    #[inline(always)]
    unsafe fn start<const U: usize>() -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe { _mm256_setzero_si256() }
    }

    #[inline(always)]
    unsafe fn add(acc: __m256i, a: __m256i, b: __m256i) -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe { _mm256_add_epi64(acc, _mm256_sad_epu8(a, b)) }
    }

    #[inline(always)]
    unsafe fn finish(acc: __m256i) -> __m256i {
        acc
    }

    #[inline(always)]
    unsafe fn four_sums(a: __m256i, b: __m256i, c: __m256i, d: __m256i) -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe {
            let ab = _mm256_or_si256(a, _mm256_slli_epi64::<32>(b));
            let cd = _mm256_or_si256(c, _mm256_slli_epi64::<32>(d));
            _mm256_add_epi32(_mm256_unpacklo_epi64(ab, cd), _mm256_unpackhi_epi64(ab, cd))
        }
    }
}

/// Des mots de 16 bits, tous utiles. Il n'y a pas pour eux de psadbw : un écart se prend dans les deux
/// sens, et le mauvais s'arrête à zéro. pmaddwd les ajoute ensuite deux par deux, mais les croit signés :
/// on les baisse de 32 768, et `start` l'a rendu d'avance.
enum Words {}

impl Lanes for Words {
    type Pixel = u16;

    /// Une amende sous 2^27 : ajoutée au double de la plus grande SAD, elle laisse libres trois bits.
    const FARTHEST: f64 = (1u64 << 35) as f64;

    #[inline(always)]
    unsafe fn start<const U: usize>() -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe { _mm256_set1_epi32((U << 16) as i32) }
    }

    #[inline(always)]
    unsafe fn add(acc: __m256i, a: __m256i, b: __m256i) -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe {
            let gap = _mm256_or_si256(_mm256_subs_epu16(a, b), _mm256_subs_epu16(b, a));
            let gap = _mm256_xor_si256(gap, _mm256_set1_epi16(i16::MIN));
            _mm256_add_epi32(acc, _mm256_madd_epi16(gap, _mm256_set1_epi16(1)))
        }
    }

    #[inline(always)]
    unsafe fn finish(acc: __m256i) -> __m256i {
        acc
    }

    /// Le produit d'une telle SAD peut passer 2^32 : on le prend sur 64 bits, une voie sur deux d'abord.
    #[inline(always)]
    unsafe fn share(a: __m256i, b: __m256i) -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe {
            let odd = _mm256_mul_epu32(_mm256_srli_epi64::<32>(a), _mm256_srli_epi64::<32>(b));
            let even = _mm256_srli_epi64::<8>(_mm256_mul_epu32(a, b));
            _mm256_blend_epi32::<0b1010_1010>(even, _mm256_slli_epi64::<24>(odd))
        }
    }
}

/// Des mots assez peu profonds pour que les écarts de tout un bloc s'ajoutent sur 16 bits, ce qui coûte
/// moitié moins. On part de -32 768, d'où pmaddwd, à la fin, les lit sans se tromper.
enum Shorts {}

impl Lanes for Shorts {
    type Pixel = u16;

    #[inline(always)]
    unsafe fn start<const U: usize>() -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe { _mm256_set1_epi16(i16::MIN) }
    }

    #[inline(always)]
    unsafe fn add(acc: __m256i, a: __m256i, b: __m256i) -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe { _mm256_add_epi16(acc, _mm256_abs_epi16(_mm256_sub_epi16(a, b))) }
    }

    #[inline(always)]
    unsafe fn finish(acc: __m256i) -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe { _mm256_add_epi32(_mm256_madd_epi16(acc, _mm256_set1_epi16(1)), _mm256_set1_epi32(1 << 16)) }
    }
}

/// La recherche d'une rangée, compilée pour AVX2. Les blocs font BS x BS pixels, soit LU morceaux de
/// 32 octets ; ceux de chroma, CW nombres sur CH lignes, soit CU morceaux.
///
/// # Safety
/// AVX2 présent ; `row_search` a accepté cette recherche, dont `by` est une rangée.
#[target_feature(enable = "avx2")]
unsafe fn search_row<
    L: Lanes,
    const BS: usize,
    const LU: usize,
    const CW: usize,
    const CH: usize,
    const CU: usize,
    const PEL: usize,
>(
    search: &mut LevelSearch<L::Pixel>,
    by: usize,
    forward: bool,
) {
    // SAFETY : garanti par l'appelant.
    unsafe { walk::<Row<L, BS, LU, CW, CH, CU, PEL>>(search, by, forward) }
}

/// Ce que la recherche garde le long d'une rangée.
struct Row<
    L: Lanes,
    const BS: usize,
    const LU: usize,
    const CW: usize,
    const CH: usize,
    const CU: usize,
    const PEL: usize,
> {
    planes: Planes<L::Pixel, BS, CW, CH, PEL>,
    bounds: Bounds,
    /// Le mouvement d'ensemble, dans la voie 0.
    global: __m128i,
    refine: Refine,
    first_row: bool,
    /// Ce que rend `farthest`, dans chaque voie.
    far: __m256i,
    /// Ce que paient, en 256es de leur SAD, zéro et le mouvement d'ensemble ; puis un vecteur nouveau.
    tolls: __m256i,
    new: __m256i,
}

/// Le bloc source, dans chaque plan ; celui de la chroma est vide si elle ne compte pas.
struct Source<const LU: usize, const CU: usize> {
    luma: Block<LU>,
    chroma: Block<CU>,
}

impl<
    L: Lanes,
    const BS: usize,
    const LU: usize,
    const CW: usize,
    const CH: usize,
    const CU: usize,
    const PEL: usize,
> Kernel for Row<L, BS, LU, CW, CH, CU, PEL>
{
    type Pixel = L::Pixel;

    #[inline(always)]
    unsafe fn new(search: &LevelSearch<L::Pixel>, (bx, by): (usize, usize), forward: bool) -> Self {
        let rules = &search.rules;
        // Une fois dans la première fenêtre, le mouvement d'ensemble tient sur 16 bits par axe.
        let window = search.window(bx, by);
        let global = window.clip(search.global);
        // SAFETY : garanti par l'appelant.
        unsafe {
            let planes = Planes::new(search, (bx, by), forward);
            Row {
                bounds: Bounds::new(window, planes.luma.step),
                planes,
                global: _mm_cvtsi32_si128(pair(global.x, global.y)),
                refine: Refine::of(rules).expect("vérifié par row_search"),
                first_row: by == 0,
                far: _mm256_set1_epi32(farthest(rules.lambda, L::FARTHEST)),
                tolls: _mm256_setr_epi32(rules.pzero as i32, rules.pglobal as i32, 0, 0, 0, 0, 0, 0),
                new: _mm256_set1_epi32(rules.pnew as i32),
            }
        }
    }

    #[inline(always)]
    unsafe fn search(&mut self, expected: &Mv, lambda: i64, around: [&Mv; 3]) -> Option<Mv> {
        // SAFETY : garanti par l'appelant : tout vecteur de la fenêtre désigne des blocs des plans, et
        // seuls ceux-là sont lus.
        unsafe {
            self.global = self.bounds.clip(self.global);
            let (vectors, expected) = self.starts(expected, around);
            let toll = Toll { expected, lambda: _mm256_set1_epi32(lambda as i32), new: self.new };
            let distance = toll.distance(vectors);
            if _mm256_movemask_epi8(_mm256_cmpgt_epi32(distance, self.far)) != 0 {
                return None;
            }

            let source = self.source();
            let sad = self.start_sads(&source, vectors);
            // Zéro et le mouvement d'ensemble paient leur droit d'entrée, le vecteur attendu rien, les
            // autres leur éloignement : un produit par vecteur.
            let paid = _mm256_blend_epi32::<0b0000_0011>(distance, sad);
            let price = _mm256_blend_epi32::<0b0000_0111>(toll.lambda, self.tolls);
            let best = Best::of(vectors, sad, _mm256_add_epi32(sad, L::share(paid, price)));

            // Tous les points que l'on essaiera autour de lui doivent tenir dans la fenêtre.
            if !self.bounds.leave(self.refine.reach(), best.v) {
                return None;
            }
            Some(self.refine(&toll, &source, best).vector())
        }
    }

    #[inline(always)]
    unsafe fn global(&self) -> (i32, i32) {
        // SAFETY : garanti par l'appelant.
        unsafe { unpair(self.global) }
    }

    #[inline(always)]
    unsafe fn next(&mut self) {
        self.planes.next();
        // SAFETY : garanti par l'appelant.
        unsafe { self.bounds.next() };
    }
}

impl<
    L: Lanes,
    const BS: usize,
    const LU: usize,
    const CW: usize,
    const CH: usize,
    const CU: usize,
    const PEL: usize,
> Row<L, BS, LU, CW, CH, CU, PEL>
{
    /// Les sept vecteurs de départ, dans l'ordre de MVTools : zéro, le mouvement d'ensemble, le
    /// vecteur attendu, la médiane des voisins, et les trois voisins, dont le dernier est répété. Et
    /// le vecteur attendu, dans toutes les voies.
    #[inline(always)]
    unsafe fn starts(&self, expected: &Mv, [last, above, next]: [&Mv; 3]) -> (__m256i, __m256i) {
        // SAFETY : AVX2 est présent ; x et y sont les huit premiers octets d'un `Mv`.
        unsafe {
            let xy = |v: &Mv| _mm_loadl_epi64(&raw const *v as *const __m128i);
            let (first, others) =
                (_mm_unpacklo_epi64(xy(expected), xy(last)), _mm_unpacklo_epi64(xy(above), xy(next)));
            let four = self.bounds.clip(_mm_packs_epi32(first, others));
            let around = _mm_shuffle_epi32::<0b11_11_10_01>(four);
            let median = if self.first_row {
                around
            } else {
                let (a, b, c) = (around, _mm_shuffle_epi32::<0b10>(four), _mm_shuffle_epi32::<0b11>(four));
                _mm_max_epi16(_mm_min_epi16(a, b), _mm_min_epi16(_mm_max_epi16(a, b), c))
            };
            let zero = _mm_unpacklo_epi32(_mm_setzero_si128(), self.global);
            let half = _mm_unpacklo_epi64(zero, _mm_unpacklo_epi32(four, median));
            let vectors = _mm256_inserti128_si256::<1>(_mm256_castsi128_si256(half), around);
            (vectors, _mm256_broadcastd_epi32(four))
        }
    }

    #[inline(always)]
    unsafe fn source(&self) -> Source<LU, CU> {
        // SAFETY : le bloc en cours est dans les plans.
        unsafe {
            let chroma = match &self.planes.chroma {
                Some(side) => Block::load(side),
                None => Block::empty(),
            };
            Source { luma: Block::load(&self.planes.luma), chroma }
        }
    }

    /// Les SAD des vecteurs de départ, luma et chroma.
    ///
    /// Beaucoup de ces vecteurs se répètent : sur la cassette, il n'y en a en moyenne que deux à
    /// quatre distincts sur les sept, et moins encore dans les images réduites. Chacun n'est calculé
    /// qu'une fois.
    #[inline(always)]
    unsafe fn start_sads(&self, source: &Source<LU, CU>, start: __m256i) -> __m256i {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let luma = &self.planes.luma;
            let places = luma.places(start);
            let mut chroma = None;
            if let Some(side) = &self.planes.chroma {
                chroma = Some((side, side.places(start)));
            }
            let mut vectors = [0i32; 8];
            _mm256_storeu_si256(vectors.as_mut_ptr() as *mut __m256i, start);
            let mut sads = _mm256_setzero_si256();
            // Un bit par vecteur à calculer encore.
            let mut todo = 0b0111_1111u32;
            while todo != 0 {
                let j = todo.trailing_zeros() as usize & 7;
                let mut sad = luma.sad::<L, LU>(&source.luma, &places, j);
                if let Some((side, places)) = &chroma {
                    sad = _mm256_add_epi32(sad, side.sad::<L, CU>(&source.chroma, places, j));
                }
                let same = _mm256_cmpeq_epi32(start, _mm256_set1_epi32(vectors[j]));
                sads = _mm256_blendv_epi8(sads, sum(sad), same);
                todo &= !(_mm256_movemask_ps(_mm256_castsi256_ps(same)) as u32);
            }
            sads
        }
    }

    /// Le motif, autour du meilleur vecteur de départ.
    #[inline(always)]
    unsafe fn refine(&self, toll: &Toll, source: &Source<LU, CU>, best: Best) -> Best {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let (luma, center) = (&self.planes.luma, best.v);
            if self.refine == Refine::Rings {
                let (x, y) = unpair(center);
                let [square, near, far] = luma.rings::<L, LU>(&source.luma, x, y);
                let best = self.judge::<SQUARE>(toll, source, best, center, square);
                let best = self.judge::<RING>(toll, source, best, center, near);
                return self.judge::<{ RING + 1 }>(toll, source, best, center, far);
            }
            let mut best = best;
            if self.refine == Refine::Hexagon {
                let sads = luma.lot::<L, HEXAGON, LU>(&source.luma, center);
                best = self.judge::<HEXAGON>(toll, source, best, center, sads);
            }
            let center = best.v;
            self.judge::<SQUARE>(toll, source, best, center, luma.lot::<L, SQUARE, LU>(&source.luma, center))
        }
    }

    /// Le meilleur, une fois jugés les points d'un lot autour de `center`, dont `luma` donne les SAD
    /// de luma. Comme dans MVTools, on ne regarde la chroma que si la luma n'a pas déjà condamné tous
    /// les points ; elle paie `pnew` à part, arrondi compris.
    #[inline(always)]
    unsafe fn judge<const LOT: usize>(
        &self,
        toll: &Toll,
        source: &Source<LU, CU>,
        best: Best,
        center: __m128i,
        luma: __m256i,
    ) -> Best {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let v = around(center, LOT);
            let mut sad = luma;
            let mut cost = _mm256_add_epi32(L::share(toll.distance(v), toll.lambda), toll.taxed::<L>(luma));
            if let Some(side) = &self.planes.chroma
                && best.beaten(cost)
            {
                let chroma = side.lot::<L, LOT, CU>(&source.chroma, center);
                sad = _mm256_add_epi32(sad, chroma);
                cost = _mm256_add_epi32(cost, toll.taxed::<L>(chroma));
            }
            if best.beaten(cost) { Best::of(v, sad, cost) } else { best }
        }
    }
}

/// La fenêtre du bloc en cours, qui glisse avec lui : ses deux bornes, comprises, et ce dont elle se
/// déplace à chaque pas. Des vecteurs, répétés dans toutes les voies.
struct Bounds {
    lo: __m128i,
    hi: __m128i,
    step: __m128i,
}

impl Bounds {
    /// Avec chaque bloc, la place augmente de `step`, et les vecteurs permis diminuent d'autant.
    #[inline(always)]
    unsafe fn new(Window { x: [x0, x1], y: [y0, y1] }: Window, step: i32) -> Self {
        // SAFETY : AVX2 est présent.
        unsafe {
            let every = |x: i32, y: i32| _mm_set1_epi32(pair(x, y));
            Bounds { lo: every(x0, y0), hi: every(x1, y1), step: every(step, 0) }
        }
    }

    #[inline(always)]
    unsafe fn next(&mut self) {
        // SAFETY : AVX2 est présent.
        unsafe {
            self.lo = _mm_sub_epi16(self.lo, self.step);
            self.hi = _mm_sub_epi16(self.hi, self.step);
        }
    }

    /// Des vecteurs, ramenés dans la fenêtre (`Window::clip`).
    #[inline(always)]
    unsafe fn clip(&self, v: __m128i) -> __m128i {
        // SAFETY : AVX2 est présent.
        unsafe { _mm_min_epi16(_mm_max_epi16(v, self.lo), self.hi) }
    }

    /// Laisse-t-elle, tout autour du vecteur de la voie 0, la place de s'éloigner de `reach` ?
    #[inline(always)]
    unsafe fn leave(&self, reach: i32, v: __m128i) -> bool {
        // SAFETY : AVX2 est présent.
        unsafe {
            let room = _mm_min_epi16(_mm_sub_epi16(v, self.lo), _mm_sub_epi16(self.hi, v));
            _mm_movemask_epi8(_mm_cmpgt_epi16(_mm_set1_epi16(reach as i16), room)) & 0xf == 0
        }
    }
}

/// Ce que coûte un vecteur, les SAD connues.
struct Toll {
    /// Le vecteur attendu, l'amende de l'éloignement, et `pnew`, dans toutes les voies.
    expected: __m256i,
    lambda: __m256i,
    new: __m256i,
}

impl Toll {
    /// Le carré de la distance au vecteur attendu.
    #[inline(always)]
    unsafe fn distance(&self, v: __m256i) -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe {
            let away = _mm256_sub_epi16(v, self.expected);
            _mm256_madd_epi16(away, away)
        }
    }

    /// Des SAD, avec ce qu'un vecteur nouveau paie en plus.
    #[inline(always)]
    unsafe fn taxed<L: Lanes>(&self, sad: __m256i) -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe { _mm256_add_epi32(sad, L::share(sad, self.new)) }
    }
}

/// Le meilleur vecteur d'un bloc : lui et sa SAD dans la voie 0, son coût dans toutes.
#[derive(Clone, Copy)]
struct Best {
    v: __m128i,
    sad: __m128i,
    cost: __m256i,
}

impl Best {
    /// Le moins cher de huit vecteurs, le premier à coût égal.
    #[inline(always)]
    unsafe fn of(v: __m256i, sad: __m256i, cost: __m256i) -> Best {
        // SAFETY : AVX2 est présent.
        unsafe {
            // Le plus petit des coût · 8 + rang. vpermd ne lit que les trois bits du rang.
            let ranks = _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7);
            let least = least(_mm256_or_si256(_mm256_slli_epi32::<3>(cost), ranks));
            let rank = _mm256_castsi128_si256(least);
            let lane = |of: __m256i| _mm256_castsi256_si128(_mm256_permutevar8x32_epi32(of, rank));
            Best { v: lane(v), sad: lane(sad), cost: _mm256_broadcastd_epi32(_mm_srli_epi32::<3>(least)) }
        }
    }

    /// Un de ces coûts est-il plus bas que le sien ?
    #[inline(always)]
    unsafe fn beaten(&self, cost: __m256i) -> bool {
        // SAFETY : AVX2 est présent.
        unsafe { _mm256_movemask_epi8(_mm256_cmpgt_epi32(self.cost, cost)) != 0 }
    }

    #[inline(always)]
    unsafe fn vector(self) -> Mv {
        // SAFETY : un `Mv` tient dans un registre, x et y sur 32 bits, puis la SAD sur 64.
        unsafe {
            let (xy, sad) = (_mm_cvtepi16_epi32(self.v), _mm_cvtepu32_epi64(self.sad));
            std::mem::transmute::<__m128i, Mv>(_mm_unpacklo_epi64(xy, sad))
        }
    }
}

/// Le plus petit de huit entiers sans signe, dans la voie 0.
#[inline(always)]
unsafe fn least(v: __m256i) -> __m128i {
    // SAFETY : AVX2 est présent.
    unsafe {
        let least = _mm_min_epu32(_mm256_castsi256_si128(v), _mm256_extracti128_si256::<1>(v));
        let least = _mm_min_epu32(least, _mm_shuffle_epi32::<0b01_00_11_10>(least));
        _mm_min_epu32(least, _mm_shuffle_epi32::<0b10_11_00_01>(least))
    }
}

const fn pair(x: i32, y: i32) -> i32 {
    (x & 0xffff) | (y << 16)
}

/// Les coordonnées du vecteur de la voie 0.
#[inline(always)]
unsafe fn unpair(v: __m128i) -> (i32, i32) {
    // SAFETY : SSE2 fait partie du socle x86-64.
    let v = unsafe { _mm_cvtsi128_si32(v) };
    (i32::from(v as i16), v >> 16)
}

const fn pairs(lot: Lot) -> [i32; 8] {
    let mut out = [0; 8];
    let mut i = 0;
    while i < 8 {
        out[i] = pair(lot[i][0] as i32, lot[i][1] as i32);
        i += 1;
    }
    out
}

/// Les points du lot numéro `lot` autour du vecteur de la voie 0 de `center`.
#[inline(always)]
unsafe fn around(center: __m128i, lot: usize) -> __m256i {
    const POINTS: [[i32; 8]; 4] = [pairs(LOTS[0]), pairs(LOTS[1]), pairs(LOTS[2]), pairs(LOTS[3])];
    // SAFETY : AVX2 est présent ; huit points à lire.
    unsafe {
        let points = _mm256_loadu_si256(POINTS[lot].as_ptr() as *const __m256i);
        _mm256_add_epi16(_mm256_broadcastd_epi32(center), points)
    }
}

/// Un bloc source en U morceaux de 32 octets. Quand ses lignes n'en ont que 16, un morceau en réunit deux,
/// celle du dessus dans la moitié haute : `even` les apparie à partir de la ligne 0, `odd` à partir de la
/// ligne 1, pour les blocs décalés d'un nombre impair de lignes (`odd[0]` réunit la dernière et la
/// première).
struct Block<const U: usize> {
    even: [__m256i; U],
    odd: [__m256i; U],
}

impl<const U: usize> Block<U> {
    #[inline(always)]
    unsafe fn empty() -> Self {
        // SAFETY : AVX2 est présent.
        let zero = unsafe { _mm256_setzero_si256() };
        Block { even: [zero; U], odd: [zero; U] }
    }

    /// Le bloc en cours dans un plan.
    #[inline(always)]
    unsafe fn load<P, const C: usize, const BS: usize, const W: usize, const H: usize, const PEL: usize>(
        side: &Side<P, C, BS, W, H, PEL>,
    ) -> Self {
        let width = W * size_of::<P>();
        const { assert!(W * H * size_of::<P>() == 32 * U) };
        // SAFETY : garanti par l'appelant.
        unsafe {
            let mut block = Block::empty();
            let (mut p, pitch) = (side.src, side.pitch);
            let mut i = 0;
            while i < U {
                if width == 16 {
                    block.even[i] = two_rows(p, pitch);
                    p = advance(p, 2 * pitch);
                    i += 1;
                } else {
                    let mut x = 0;
                    while x < width / 32 {
                        block.even[i + x] = _mm256_loadu_si256((p as *const __m256i).add(x));
                        x += 1;
                    }
                    p = advance(p, pitch);
                    i += width / 32;
                }
            }
            let mut i = 0;
            while width == 16 && i < U {
                block.odd[i] = _mm256_permute2x128_si256::<0x21>(block.even[i], block.even[(i + U - 1) % U]);
                i += 1;
            }
            block
        }
    }
}

/// Deux lignes de 16 octets, celle de `p` dans la moitié haute. Dans cet ordre, l'adresse la plus
/// simple va à vinserti128, qui sans cela se couperait en deux.
#[inline(always)]
unsafe fn two_rows<P>(p: *const P, pitch: usize) -> __m256i {
    // SAFETY : garanti par l'appelant.
    unsafe { _mm256_loadu2_m128i(p as *const __m128i, p.add(pitch) as *const __m128i) }
}

/// L'adresse `n` nombres plus loin, sans que le compilateur sache la relier à la première : il
/// tiendrait sinon une adresse par ligne, et manquerait de registres. (Clippy craint une lecture à
/// travers `p` : le bloc est vide.)
#[allow(clippy::pointers_in_nomem_asm_block)]
#[inline(always)]
fn advance<P>(p: *const P, n: usize) -> *const P {
    let mut p = p.wrapping_add(n);
    // SAFETY : aucune instruction, `p` ressort inchangé.
    unsafe { std::arch::asm!("/* {0} */", inout(reg) p, options(pure, nomem, nostack, preserves_flags)) };
    p
}

/// Les SAD d'un bloc de W nombres de large contre ceux d'une même colonne : le premier commence en `p`,
/// les autres y lignes plus bas, pour chaque bit y de DY. Huit sommes partielles pour chacun, rangées
/// par y.
///
/// Deux de ces blocs ont presque toutes leurs lignes en commun, et chaque ligne n'est lue qu'une fois.
#[inline(always)]
unsafe fn column<L: Lanes, const W: usize, const U: usize, const DY: u32>(
    block: &Block<U>,
    p: *const L::Pixel,
    pitch: usize,
) -> [__m256i; 5] {
    // SAFETY : garanti par l'appelant.
    unsafe {
        let acc = if W * size_of::<L::Pixel>() == 16 {
            narrow_column::<L, U, DY>(block, p, pitch)
        } else {
            wide_column::<L, W, U, DY>(block, p, pitch)
        };
        [L::finish(acc[0]), L::finish(acc[1]), L::finish(acc[2]), L::finish(acc[3]), L::finish(acc[4])]
    }
}

/// `column` pour des lignes de 16 octets, qui vont par paires. Un bloc qui commence sur une ligne paire a les
/// paires de la colonne ; sur une ligne impaire, les siennes les chevauchent, et sa première ligne va
/// avec la dernière.
#[inline(always)]
unsafe fn narrow_column<L: Lanes, const U: usize, const DY: u32>(
    block: &Block<U>,
    p: *const L::Pixel,
    pitch: usize,
) -> [__m256i; 5] {
    // SAFETY : garanti par l'appelant : les lignes lues vont de la première à la dernière de ces blocs.
    unsafe {
        let pairs = row_pairs(p, pitch, 2 * U + DY.ilog2() as usize);
        let mut acc = [L::start::<U>(); 5];
        let mut y = 0;
        while y < 5 {
            if DY >> y & 1 == 1 {
                let first = y / 2;
                let mut m = 0;
                while m < U {
                    let (here, there) = match (y % 2, m) {
                        (0, _) => (block.even[m], pairs[first + m]),
                        (_, 0) => (block.odd[0], _mm256_blend_epi32::<0b1111_0000>(pairs[first], pairs[first + U])),
                        _ => (block.odd[m], pairs[first + m]),
                    };
                    acc[y] = L::add(acc[y], here, there);
                    m += 1;
                }
            }
            y += 1;
        }
        acc
    }
}

/// `rows` lignes de 16 octets, la première en `p`, deux par registre ; la dernière peut être seule.
#[inline(always)]
unsafe fn row_pairs<P>(mut p: *const P, pitch: usize, rows: usize) -> [__m256i; 10] {
    // SAFETY : garanti par l'appelant.
    unsafe {
        let zero = _mm256_setzero_si256();
        let mut pairs = [zero; 10];
        let mut i = 0;
        while 2 * i < rows {
            let q = p.wrapping_add(i % 2 * 2 * pitch);
            pairs[i] = if 2 * i + 1 < rows {
                two_rows(q, pitch)
            } else {
                _mm256_inserti128_si256::<1>(zero, _mm_loadu_si128(q as *const __m128i))
            };
            if i % 2 == 1 {
                p = advance(p, 4 * pitch);
            }
            i += 1;
        }
        pairs
    }
}

/// `column` pour des lignes de 32 octets et plus, un registre à la fois.
#[inline(always)]
unsafe fn wide_column<L: Lanes, const W: usize, const U: usize, const DY: u32>(
    block: &Block<U>,
    mut p: *const L::Pixel,
    pitch: usize,
) -> [__m256i; 5] {
    let across = W * size_of::<L::Pixel>() / 32;
    // SAFETY : garanti par l'appelant : les lignes lues vont de la première à la dernière de ces blocs.
    unsafe {
        let mut acc = [L::start::<U>(); 5];
        let mut m = 0;
        while m < U {
            let mut x = 0;
            while x < across {
                let mut y = 0;
                while y < 5 {
                    if DY >> y & 1 == 1 {
                        let there = _mm256_loadu_si256((p.add(y * pitch) as *const __m256i).add(x));
                        acc[y] = L::add(acc[y], block.even[m + x], there);
                    }
                    y += 1;
                }
                x += 1;
            }
            p = advance(p, pitch);
            m += across;
        }
        acc
    }
}

/// Huit blocs de la référence : leur sous-plan et leur place dans celui-ci.
struct Places {
    plane: [u32; 8],
    offset: [u32; 8],
}

impl<P: Pixel, const C: usize, const BS: usize, const W: usize, const H: usize, const PEL: usize>
    Side<P, C, BS, W, H, PEL>
{
    /// Les vecteurs réduits à la taille du plan, arrondis vers zéro.
    #[inline(always)]
    unsafe fn reduce(v: __m256i) -> __m256i {
        // SAFETY : AVX2 est présent.
        unsafe {
            let half = _mm256_srai_epi16::<1>(_mm256_add_epi16(v, _mm256_srli_epi16::<15>(v)));
            match (Self::XR, Self::YR) {
                (2, 2) => half,
                (2, _) => _mm256_blend_epi16::<0b1010_1010>(half, v),
                _ => v,
            }
        }
    }

    /// `at` pour huit vecteurs à la fois.
    #[inline(always)]
    unsafe fn places(&self, v: __m256i) -> Places {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let at = _mm256_add_epi16(_mm256_set1_epi32(pair(self.x, self.y)), Self::reduce(v));
            let within = _mm256_and_si256(at, _mm256_set1_epi16(PEL as i16 - 1));
            let plane = _mm256_madd_epi16(within, _mm256_set1_epi32(pair(1, PEL as i32)));
            let pixel = if PEL == 2 { _mm256_srli_epi16::<1>(at) } else { at };
            let offset = _mm256_madd_epi16(pixel, _mm256_set1_epi32(pair(C as i32, self.pitch as i32)));
            let mut places = Places { plane: [0; 8], offset: [0; 8] };
            _mm256_storeu_si256(places.plane.as_mut_ptr() as *mut __m256i, plane);
            _mm256_storeu_si256(places.offset.as_mut_ptr() as *mut __m256i, offset);
            places
        }
    }

    /// La SAD contre le bloc en `p`.
    #[inline(always)]
    unsafe fn one<L: Lanes<Pixel = P>, const U: usize>(&self, block: &Block<U>, p: *const P) -> __m256i {
        // SAFETY : garanti par l'appelant.
        unsafe { column::<L, W, U, 1>(block, p, self.pitch)[0] }
    }

    /// La SAD contre le bloc de rang `j`.
    #[inline(always)]
    unsafe fn sad<L: Lanes<Pixel = P>, const U: usize>(&self, block: &Block<U>, places: &Places, j: usize) -> __m256i {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let plane = if PEL == 1 { self.planes[0] } else { self.planes[places.plane[j] as usize & 3] };
            self.one::<L, U>(block, plane.add(places.offset[j] as usize))
        }
    }

    /// Les SAD contre les blocs que désignent les N premiers vecteurs, les voies suivantes répétant la
    /// dernière.
    #[inline(always)]
    unsafe fn sads<L: Lanes<Pixel = P>, const N: usize, const U: usize>(
        &self,
        block: &Block<U>,
        v: __m256i,
    ) -> __m256i {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let places = self.places(v);
            let mut acc = [_mm256_setzero_si256(); 8];
            let mut j = 0;
            while j < N {
                acc[j] = self.sad::<L, U>(block, &places, j);
                j += 1;
            }
            while j < 8 {
                acc[j] = acc[N - 1];
                j += 1;
            }
            sums::<L>(&acc)
        }
    }

    /// Les SAD des points du lot autour de `center`.
    #[inline(always)]
    unsafe fn lot<L: Lanes<Pixel = P>, const LOT: usize, const U: usize>(
        &self,
        block: &Block<U>,
        center: __m128i,
    ) -> __m256i {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let (x, y) = unpair(center);
            match (LOT, Self::YR) {
                (HEXAGON, 1) => self.hexagon::<L, U>(block, x, y),
                (HEXAGON, _) => self.sads::<L, 6, U>(block, around(center, LOT)),
                (SQUARE, 1) => self.square::<L, U>(block, x, y),
                (SQUARE, _) => self.small_square::<L, U>(block, center),
                _ => self.sads::<L, 8, U>(block, around(center, LOT)),
            }
        }
    }

    /// L'hexagone autour de (x, y). Au demi-pixel, ses points ne tombent que dans deux sous-plans, à
    /// deux pixels ou deux lignes d'écart.
    #[inline(always)]
    unsafe fn hexagon<L: Lanes<Pixel = P>, const U: usize>(&self, block: &Block<U>, x: i32, y: i32) -> __m256i {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let (side, corner) = (self.at(x - 2, y), self.at(x - 1, y - 2));
            let left = self.one::<L, U>(block, side);
            let right = self.one::<L, U>(block, self.beside(side, x - 2, y, 2));
            let (other, pitch) = (self.beside(corner, x - 1, y - 2, 1), self.pitch);
            let (l, r) = if PEL == 2 {
                (column::<L, W, U, 0b101>(block, corner, pitch), column::<L, W, U, 0b101>(block, other, pitch))
            } else {
                (column::<L, W, U, 0b10001>(block, corner, pitch), column::<L, W, U, 0b10001>(block, other, pitch))
            };
            let below = 4 / PEL;
            sums::<L>(&[left, l[below], r[below], right, r[0], l[0], l[0], l[0]])
        }
    }

    /// Le premier tour de carré autour de (x, y). Au demi-pixel, ses points tombent dans trois
    /// sous-plans, à un pixel ou une ligne d'écart.
    #[inline(always)]
    unsafe fn square<L: Lanes<Pixel = P>, const U: usize>(&self, block: &Block<U>, x: i32, y: i32) -> __m256i {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let (corner, above) = (self.at(x - 1, y - 1), self.at(x, y - 1));
            let other = self.beside(corner, x - 1, y - 1, 1);
            if PEL == 1 {
                let l = column::<L, W, U, 0b111>(block, corner, self.pitch);
                let m = column::<L, W, U, 0b101>(block, above, self.pitch);
                let r = column::<L, W, U, 0b111>(block, other, self.pitch);
                return sums::<L>(&[m[0], m[2], l[1], r[1], l[0], l[2], r[0], r[2]]);
            }
            let m = column::<L, W, U, 0b11>(block, above, self.pitch);
            let side = self.at(x - 1, y);
            let left = self.one::<L, U>(block, side);
            let right = self.one::<L, U>(block, self.beside(side, x - 1, y, 1));
            let l = column::<L, W, U, 0b11>(block, corner, self.pitch);
            let r = column::<L, W, U, 0b11>(block, other, self.pitch);
            sums::<L>(&[m[0], m[1], left, right, l[0], l[1], r[0], r[1]])
        }
    }

    /// Le même tour dans un plan réduit de moitié sur les deux axes : ses huit points n'y désignent
    /// plus que quatre blocs au plus, ceux des coins, qui sont les quatre derniers.
    #[inline(always)]
    unsafe fn small_square<L: Lanes<Pixel = P>, const U: usize>(&self, block: &Block<U>, center: __m128i) -> __m256i {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let v = around(center, SQUARE);
            let sads = self.sads::<L, 4, U>(block, _mm256_permute4x64_epi64::<0b11_10_11_10>(v));
            // Le rang du coin : 2 à droite, plus 1 en bas.
            let v = Self::reduce(v);
            let after = _mm256_cmpgt_epi16(v, _mm256_permutevar8x32_epi32(v, _mm256_set1_epi32(4)));
            _mm256_permutevar8x32_epi32(sads, _mm256_madd_epi16(after, _mm256_set1_epi32(pair(-2, -1))))
        }
    }

    /// Au pixel entier, les deux premiers tours autour de (x, y), en trois lots.
    #[inline(always)]
    unsafe fn rings<L: Lanes<Pixel = P>, const U: usize>(&self, block: &Block<U>, x: i32, y: i32) -> [__m256i; 3] {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let corner = self.at(x - 2, y - 2);
            // Cinq colonnes, dont celle du milieu saute le centre : il a déjà sa SAD.
            let g = [
                column::<L, W, U, 0b11111>(block, corner, self.pitch),
                column::<L, W, U, 0b11111>(block, corner.add(C), self.pitch),
                column::<L, W, U, 0b11011>(block, corner.add(2 * C), self.pitch),
                column::<L, W, U, 0b11111>(block, corner.add(3 * C), self.pitch),
                column::<L, W, U, 0b11111>(block, corner.add(4 * C), self.pitch),
            ];
            [
                sums::<L>(&[g[2][1], g[2][3], g[1][2], g[3][2], g[1][1], g[1][3], g[3][1], g[3][3]]),
                sums::<L>(&[g[1][0], g[1][4], g[2][0], g[2][4], g[3][0], g[3][4], g[0][1], g[4][1]]),
                sums::<L>(&[g[0][2], g[4][2], g[0][3], g[4][3], g[0][0], g[0][4], g[4][0], g[4][4]]),
            ]
        }
    }
}

/// Huit SAD, chacune en huit sommes partielles, réduites à huit entiers dans un seul vecteur.
#[inline(always)]
unsafe fn sums<L: Lanes>(acc: &[__m256i; 8]) -> __m256i {
    // SAFETY : AVX2 est présent.
    unsafe {
        let lo = L::four_sums(acc[0], acc[1], acc[2], acc[3]);
        let hi = L::four_sums(acc[4], acc[5], acc[6], acc[7]);
        _mm256_add_epi32(_mm256_permute2x128_si256::<0x20>(lo, hi), _mm256_permute2x128_si256::<0x31>(lo, hi))
    }
}

/// La somme des huit entiers d'un registre, dans ses huit voies.
#[inline(always)]
unsafe fn sum(acc: __m256i) -> __m256i {
    // SAFETY : AVX2 est présent.
    unsafe {
        let half = _mm_add_epi32(_mm256_castsi256_si128(acc), _mm256_extracti128_si256::<1>(acc));
        let quarter = _mm_add_epi32(half, _mm_unpackhi_epi64(half, half));
        _mm256_broadcastd_epi32(_mm_add_epi32(quarter, _mm_shuffle_epi32::<1>(quarter)))
    }
}
