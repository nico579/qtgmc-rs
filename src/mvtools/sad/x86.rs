//! La SAD et la SATD en SSE2, le socle de x86-64, et la SAD en AVX2.

use super::{Patch, SadFn, scalar};
use std::arch::x86_64::*;

/// La SAD de h lignes de w octets. psadbw fait celle de seize octets d'un coup : quand les lignes sont
/// plus courtes, on en réunit deux ou quatre dans un registre.
///
/// # Safety
/// Celle de `sad_any`.
#[inline(always)]
pub(super) unsafe fn sad(here: *const u8, there: *const u8, pitch: usize, w: usize, h: usize) -> i64 {
    // SAFETY : garanti par l'appelant ; SSE2 fait partie du socle x86-64.
    unsafe {
        let two = |p: *const u8| i64::from(p.cast::<u16>().read_unaligned());
        let four = |p: *const u8| _mm_cvtsi32_si128(p.cast::<i32>().read_unaligned());
        let eight = |p: *const u8| _mm_loadl_epi64(p.cast());
        match w {
            2 if h.is_multiple_of(2) => sad_by(here, there, pitch, w, h, 2, |p, pitch| {
                _mm_cvtsi64_si128(two(p) | two(p.add(pitch)) << 16)
            }),
            4 if h.is_multiple_of(4) => sad_by(here, there, pitch, w, h, 4, |p, pitch| {
                let pair = |p: *const u8| _mm_unpacklo_epi32(four(p), four(p.add(pitch)));
                _mm_unpacklo_epi64(pair(p), pair(p.add(2 * pitch)))
            }),
            8 if h.is_multiple_of(2) => {
                sad_by(here, there, pitch, w, h, 2, |p, pitch| _mm_unpacklo_epi64(eight(p), eight(p.add(pitch))))
            }
            _ if w.is_multiple_of(16) => {
                let column = |x| sad_by(here.add(x), there.add(x), pitch, w, h, 1, |p, _| _mm_loadu_si128(p.cast()));
                (0..w).step_by(16).map(column).sum()
            }
            _ => scalar::sad(here, there, pitch, w, h),
        }
    }
}

/// La SAD de h lignes, prises `rows` à la fois : `load(p, écart)` réunit dans un registre celles qui
/// commencent en p.
///
/// # Safety
/// `load` doit pouvoir lire toutes les lignes, qui se suivent tous les `w` en `here`, et tous les
/// `pitch` en `there`.
#[inline(always)]
unsafe fn sad_by(
    here: *const u8,
    there: *const u8,
    pitch: usize,
    w: usize,
    h: usize,
    rows: usize,
    load: impl Fn(*const u8, usize) -> __m128i,
) -> i64 {
    // SAFETY : garanti par l'appelant ; SSE2 fait partie du socle x86-64.
    unsafe {
        let mut sums = _mm_setzero_si128();
        for y in (0..h).step_by(rows) {
            let sad = _mm_sad_epu8(load(here.add(y * w), w), load(there.add(y * pitch), pitch));
            sums = _mm_add_epi64(sums, sad);
        }
        both(sums)
    }
}

/// La somme des deux moitiés d'un registre.
#[inline(always)]
fn both(sums: __m128i) -> i64 {
    // SAFETY : SSE2 fait partie du socle x86-64.
    unsafe { _mm_cvtsi128_si64(sums) + _mm_cvtsi128_si64(_mm_unpackhi_epi64(sums, sums)) }
}

/// La fonction d'AVX2 pour des blocs de cette taille, s'il y en a une et si le processeur la connaît.
pub(super) fn avx2(w: usize, h: usize) -> Option<SadFn> {
    if !std::is_x86_feature_detected!("avx2") {
        return None;
    }
    let sad: SadFn = match (w, h) {
        (16, 8) => sad_avx2::<16, 8>,
        (16, 16) => sad_avx2::<16, 16>,
        (32, 16) => sad_avx2::<32, 16>,
        (32, 32) => sad_avx2::<32, 32>,
        (64, 32) => sad_avx2::<64, 32>,
        (64, 64) => sad_avx2::<64, 64>,
        (128, 64) => sad_avx2::<128, 64>,
        (128, 128) => sad_avx2::<128, 128>,
        _ => return None,
    };
    Some(sad)
}

/// La SAD de blocs de 16 octets de large, ou d'un multiple de 32 : trente-deux octets à la fois, soit
/// deux lignes de 16 ou un morceau d'une plus longue. Il faut deux fois moins de psadbw qu'en SSE2, et
/// c'est ce compte qui limitait la recherche : depuis Haswell, un seul port d'Intel les exécute.
///
/// # Safety
/// Celle de `sad_any`, et AVX2 doit être présent.
#[target_feature(enable = "avx2")]
unsafe fn sad_avx2<const W: usize, const H: usize>(here: *const u8, there: *const u8, pitch: usize) -> i64 {
    let rows = if W == 16 { 2 } else { 1 };
    let mut sums = _mm256_setzero_si256();
    for y in (0..H).step_by(rows) {
        for x in (0..W).step_by(32) {
            // SAFETY : garanti par l'appelant ; les lignes de `here` se touchent.
            let (a, b) = unsafe {
                let there = there.add(y * pitch + x);
                let b = if W == 16 {
                    _mm256_loadu2_m128i(there.add(pitch).cast(), there.cast())
                } else {
                    _mm256_loadu_si256(there.cast())
                };
                (_mm256_loadu_si256(here.add(y * W + x).cast()), b)
            };
            sums = _mm256_add_epi64(sums, _mm256_sad_epu8(a, b));
        }
    }
    both(_mm_add_epi64(_mm256_castsi256_si128(sums), _mm256_extracti128_si256::<1>(sums)))
}

/// La fonction d'AVX2 pour des blocs de `w` pixels de deux octets, s'il y en a une et si le processeur la
/// connaît.
pub(super) fn avx2_words(w: usize, h: usize) -> Option<SadFn<u16>> {
    if !std::is_x86_feature_detected!("avx2") {
        return None;
    }
    let sad: SadFn<u16> = match (w, h) {
        (8, 4) => words_avx2::<8, 4>,
        (8, 8) => words_avx2::<8, 8>,
        (16, 8) => words_avx2::<16, 8>,
        (16, 16) => words_avx2::<16, 16>,
        (32, 16) => words_avx2::<32, 16>,
        (32, 32) => words_avx2::<32, 32>,
        (64, 32) => words_avx2::<64, 32>,
        (64, 64) => words_avx2::<64, 64>,
        _ => return None,
    };
    Some(sad)
}

/// La SAD de blocs de huit pixels de deux octets de large, ou d'un multiple de seize. Il n'y a pas pour
/// eux de psadbw : un écart se prend dans les deux sens, et le mauvais s'arrête à zéro ; pmaddwd les ajoute
/// ensuite deux par deux, mais les croit signés, et l'on part donc de ce que cela retranche.
///
/// # Safety
/// Celle de `sad_any`, et AVX2 doit être présent.
#[target_feature(enable = "avx2")]
unsafe fn words_avx2<const W: usize, const H: usize>(here: *const u16, there: *const u16, pitch: usize) -> i64 {
    let rows = if W == 8 { 2 } else { 1 };
    let mut sums = _mm256_set1_epi32(((W * H / 16) << 16) as i32);
    for y in (0..H).step_by(rows) {
        for x in (0..W).step_by(16) {
            // SAFETY : garanti par l'appelant ; les lignes de `here` se touchent.
            let (a, b) = unsafe {
                let there = there.add(y * pitch + x);
                let b = if W == 8 {
                    _mm256_loadu2_m128i(there.add(pitch).cast(), there.cast())
                } else {
                    _mm256_loadu_si256(there.cast())
                };
                (_mm256_loadu_si256(here.add(y * W + x).cast()), b)
            };
            let gap = _mm256_or_si256(_mm256_subs_epu16(a, b), _mm256_subs_epu16(b, a));
            let gap = _mm256_xor_si256(gap, _mm256_set1_epi16(i16::MIN));
            sums = _mm256_add_epi32(sums, _mm256_madd_epi16(gap, _mm256_set1_epi16(1)));
        }
    }
    // Huit sommes de 32 bits, deux par deux sur 64.
    let low = _mm256_and_si256(sums, _mm256_set1_epi64x(0xffff_ffff));
    let sums = _mm256_add_epi64(low, _mm256_srli_epi64::<32>(sums));
    both(_mm_add_epi64(_mm256_castsi256_si128(sums), _mm256_extracti128_si256::<1>(sums)))
}

/// La SATD de blocs de quatre pixels de côté, ou d'un multiple de huit.
#[inline]
pub(super) fn satd(block: &[u8], there: Patch, blk: usize) -> i64 {
    assert!((blk == 4 || blk.is_multiple_of(8)) && block.len() >= blk * blk);
    let (here, pitch, there) = (block.as_ptr(), there.pitch, there.address((blk, blk)));
    // SAFETY : on vient de vérifier les deux blocs ; SSE2 fait partie du socle x86-64.
    unsafe {
        let mut sums = _mm_setzero_si128();
        if blk == 4 {
            sums = satd_two_squares::<true>(here, blk, there, pitch);
        } else {
            for y in (0..blk).step_by(4) {
                for x in (0..blk).step_by(8) {
                    let (here, there) = (here.add(y * blk + x), there.add(y * pitch + x));
                    sums = _mm_add_epi32(sums, satd_two_squares::<false>(here, blk, there, pitch));
                }
            }
        }
        let mut lanes = [0i32; 4];
        _mm_storeu_si128(lanes.as_mut_ptr().cast(), sums);
        lanes.iter().map(|&v| i64::from(v)).sum()
    }
}

/// La SATD de deux carrés de 4 côte à côte, huit colonnes sur quatre lignes, en quatre sommes
/// partielles. ONE : le premier seul, lu sur quatre octets ; l'autre, nul des deux côtés, n'ajoute rien.
///
/// La transformée se fait sur les colonnes, puis sur les lignes, après avoir tourné chaque carré. On
/// s'arrête un étage avant la fin : ce dernier étage, puis la valeur absolue, reviennent à deux fois le
/// plus grand des deux nombres (x264), ce qui donne d'emblée la moitié de la somme.
///
/// # Safety
/// Quatre lignes de huit octets, ou de quatre avec ONE, doivent être lisibles en `here` et en `there`.
#[inline(always)]
unsafe fn satd_two_squares<const ONE: bool>(
    here: *const u8,
    here_pitch: usize,
    there: *const u8,
    there_pitch: usize,
) -> __m128i {
    // SAFETY : garanti par l'appelant ; SSE2 fait partie du socle x86-64.
    unsafe {
        let zero = _mm_setzero_si128();
        let words = |p: *const u8| {
            let bytes = if ONE {
                _mm_cvtsi32_si128(p.cast::<i32>().read_unaligned())
            } else {
                _mm_loadl_epi64(p.cast())
            };
            _mm_unpacklo_epi8(bytes, zero)
        };
        let gap = |y: usize| _mm_sub_epi16(words(here.add(y * here_pitch)), words(there.add(y * there_pitch)));
        let butterfly = |a, b| (_mm_add_epi16(a, b), _mm_sub_epi16(a, b));

        let ((s0, d0), (s1, d1)) = (butterfly(gap(0), gap(1)), butterfly(gap(2), gap(3)));
        let ((v0, v2), (v1, v3)) = (butterfly(s0, s1), butterfly(d0, d1));
        // Les lignes deviennent des colonnes, dans chaque carré à part.
        let (p0, p1) = (_mm_unpacklo_epi16(v0, v1), _mm_unpackhi_epi16(v0, v1));
        let (p2, p3) = (_mm_unpacklo_epi16(v2, v3), _mm_unpackhi_epi16(v2, v3));
        let (q0, q1) = (_mm_unpacklo_epi32(p0, p2), _mm_unpackhi_epi32(p0, p2));
        let (q2, q3) = (_mm_unpacklo_epi32(p1, p3), _mm_unpackhi_epi32(p1, p3));
        let (s0, d0) = butterfly(_mm_unpacklo_epi64(q0, q2), _mm_unpackhi_epi64(q0, q2));
        let (s1, d1) = butterfly(_mm_unpacklo_epi64(q1, q3), _mm_unpackhi_epi64(q1, q3));

        let abs = |v: __m128i| _mm_max_epi16(v, _mm_sub_epi16(zero, v));
        let largest = |a, b| _mm_max_epi16(abs(a), abs(b));
        _mm_madd_epi16(_mm_add_epi16(largest(s0, s1), largest(d0, d1)), _mm_set1_epi16(1))
    }
}
