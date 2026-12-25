//! Une bande en AVX2.
//!
//! Le noyau avance de quatre lignes à la fois sur toute la largeur. À chaque tuile, il pose un bloc de
//! la rangée du dessus, puis un de celle du dessous, sur les sommes de quatre lignes larges d'un bloc ;
//! il écrit la moitié gauche, qui est finie, et garde la droite. Un registre tient huit sommes de deux
//! lignes, une par moitié.

use super::Strip;
use std::arch::x86_64::*;

/// Vrai si ce processeur a AVX2, pour des blocs de `bsy` lignes.
pub(super) fn handles(bsy: usize) -> bool {
    bsy.is_multiple_of(8) && std::is_x86_feature_detected!("avx2")
}

/// Un bloc à prendre dans R images : l'adresse de la source sous lui, la sienne dans chaque image, et le
/// couple de poids, celui de la source et celui de l'image, que `pmaddubsw` applique à leurs pixels.
#[derive(Clone, Copy)]
pub(super) struct Block<const R: usize> {
    own: *const u8,
    at: [*const u8; R],
    pairs: [i32; R],
}

/// Un couple de poids, deux octets répétés sur 32 bits.
fn pair(source: i32, image: i32) -> i32 {
    (source | (image << 8)) * 0x0001_0001
}

impl<const R: usize> Block<R> {
    /// Un bloc à prendre tel quel.
    pub(super) fn copy(at: *const u8) -> Self {
        Block { own: at, at: [at; R], pairs: [0; R] }
    }

    /// La moyenne du bloc de la source, en `own`, et de ceux des références, en `at(k)`. Les poids `w`,
    /// celui de la source puis les leurs, font 256 au total.
    ///
    /// `pmaddubsw` ajoute deux produits d'un octet par un poids de 127 au plus, et sa somme s'arrête à
    /// 32 767. Le poids de la source se répartit donc entre les références, pour que chaque couple en
    /// pèse 128 au plus : 128 · 255 = 32 640. Une référence de poids nul, qu'on ne lit pas, cède sa
    /// place à la source, dont 128 fois le pixel en vaut 127 fois plus une.
    #[inline(always)]
    pub(super) fn mix(own: *const u8, w: &[u16], at: impl Fn(usize) -> *const u8) -> Self {
        let mut left = i32::from(w[0]);
        let mut block = Self::copy(own);
        for k in 0..R {
            let weight = i32::from(w[1 + k]);
            let share = left.min(128 - weight);
            left -= share;
            (block.at[k], block.pairs[k]) = if weight > 0 {
                (at(k), pair(share, weight))
            } else {
                (own, pair(share.min(127), share / 128))
            };
        }
        debug_assert_eq!(left, 0);
        block
    }
}

/// Les fenêtres multipliées par 4, dans l'ordre où le noyau les lit : par paires de lignes, puis de
/// gauche à droite, huit octets de chacune des deux lignes par registre.
pub(super) struct Windows {
    lanes: Vec<__m256i>,
    /// Combien en prend une paire de lignes, et une fenêtre entière.
    per_pair: usize,
    per_window: usize,
}

impl Windows {
    pub(super) fn new(windows: &[Vec<i16>], w: usize) -> Windows {
        let mut lanes = Vec::with_capacity(windows.len() * windows[0].len() / 16);
        for lines in windows.iter().flat_map(|window| window.chunks_exact(2 * w)) {
            let (first, second) = lines.split_at(w);
            for (a, b) in first.as_chunks().0.iter().zip(second.as_chunks().0) {
                let lane: [[i16; 8]; 2] = [a.map(|v| 4 * v), b.map(|v| 4 * v)];
                // SAFETY : seize mots de 16 bits, quels qu'ils soient, font un registre.
                lanes.push(unsafe { std::mem::transmute::<[[i16; 8]; 2], __m256i>(lane) });
            }
        }
        Windows { per_pair: w / 8, per_window: lanes.len() / windows.len(), lanes }
    }

    /// Quatre lignes de la fenêtre `window`, à partir de sa ligne y.
    fn four_lines(&self, window: usize, y: usize) -> &[__m256i] {
        &self.lanes[window * self.per_window + y / 2 * self.per_pair..][..2 * self.per_pair]
    }
}

/// Les sommes sous un bloc : quatre lignes de W pixels, deux par registre, huit pixels à la fois. Des
/// blocs de 16 n'en occupent que la moitié.
type Sums = [[__m256i; 4]; 2];

/// Compose une bande, dont les lignes s'écrivent bout à bout en `band`. Les blocs font W octets de
/// large ; MIX demande leur moyenne avec la source.
///
/// `band` est un pointeur nu, et la fonction n'est jamais incorporée, pour que LLVM ne puisse pas savoir
/// que la sortie ne recouvre pas les fenêtres. Quand il le sait, il les sort de la boucle en les
/// élargissant à 32 bits, et chaque `pmulhuw` en devient quatre instructions : un quart de travail en
/// plus.
///
/// # Safety
/// AVX2 doit être présent, `band` inscriptible sur toute la bande, et chaque bloc lisible sur toute sa
/// hauteur, deux fois celle de la bande, à raison de W octets par ligne ; de même la source sous lui.
#[inline(never)]
#[target_feature(enable = "avx2")]
pub(super) unsafe fn strip<const W: usize, const R: usize, const MIX: bool>(
    band: *mut u8,
    strip: &Strip<R>,
    windows: &Windows,
) {
    let &Strip { rows, above, below, pitch } = strip;
    let (upper, lower) = (&above.blocks[..], &below.blocks[..]);
    let nbx = upper.len();
    let width = (nbx + 1) * W / 2;
    assert!(nbx >= 2 && lower.len() == nbx && rows.is_multiple_of(4) && windows.per_pair == W / 8);
    let zero = _mm256_setzero_si256();
    for y in (0..rows).step_by(4) {
        // SAFETY : la bande compte `rows` lignes de `width` octets.
        let mut out = unsafe { band.add(y * width) };
        let mut sums = [[zero; 4]; 2];
        // Le premier bloc, ceux du milieu, le dernier : chacun a sa fenêtre.
        for (side, columns) in [0..1, 1..nbx - 1, nbx - 1..nbx].into_iter().enumerate() {
            let wa = windows.four_lines(above.windows + side, rows + y);
            let wb = windows.four_lines(below.windows + side, y);
            for (a, b) in upper[columns.clone()].iter().zip(&lower[columns]) {
                // SAFETY : les blocs sont lisibles, garanti par l'appelant, la moitié basse de ceux du
                // dessus commençant `rows` lignes plus bas. Chacun écrit une tuile de W / 2 octets, et la
                // bande en a une de plus.
                unsafe {
                    let own = b.own.add(y * pitch);
                    lay::<W, R, MIX>(&mut sums, a, (rows + y) * pitch, wa, own, pitch);
                    lay::<W, R, MIX>(&mut sums, b, y * pitch, wb, own, pitch);
                    put_tile::<W>(out, width, &sums);
                    out = out.add(W / 2);
                }
                // La moitié gauche est écrite ; la droite attend les deux blocs suivants.
                sums = sums.map(|[_, b, c, d]| if W == 16 { [b, zero, zero, zero] } else { [c, d, zero, zero] });
            }
        }
        // SAFETY : la moitié droite des derniers blocs finit les quatre lignes.
        unsafe { put_tile::<W>(out, width, &sums) };
    }
}

/// Ajoute aux sommes quatre lignes d'un bloc, prises `skip` octets après son début et pesées par leur
/// fenêtre. `own` est la source sous elles.
///
/// # Safety
/// AVX2 présent ; quatre lignes de W octets lisibles dans la source et, à cet endroit, dans chaque image
/// du bloc ; autant de poids dans la fenêtre.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn lay<const W: usize, const R: usize, const MIX: bool>(
    sums: &mut Sums,
    block: &Block<R>,
    skip: usize,
    window: &[__m256i],
    own: *const u8,
    pitch: usize,
) {
    // SAFETY : garanti par l'appelant.
    let at = block.at.map(|p| unsafe { p.add(skip) });
    for pair in 0..2 {
        for x in (0..W).step_by(16) {
            // SAFETY : de même.
            unsafe {
                let pixels = pixels::<R, MIX>(&at, &block.pairs, own, 2 * pair * pitch + x, pitch);
                for k in 0..2 {
                    // (pixel · fenêtre) >> 6 (OVERS), soit la moitié haute de (256 · pixel) · (4 · fenêtre).
                    let i = x / 8 + k;
                    let over = _mm256_mulhi_epu16(pixels[k], *window.get_unchecked(pair * W / 8 + i));
                    sums[pair][i] = _mm256_add_epi16(sums[pair][i], over);
                }
            }
        }
    }
}

/// Deux lignes de seize pixels d'un bloc, multipliés par 256 : les huit premiers de chacune, puis les
/// huit autres. Ce sont ceux de son image, ou avec MIX leur moyenne avec ceux de la source, `own` :
/// (128 + somme) >> 8. La somme, 65 408 au plus, tient sur 16 bits.
///
/// # Safety
/// AVX2 présent ; seize octets lisibles à `at` et à `at + pitch` de la source et de chaque adresse du
/// bloc.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn pixels<const R: usize, const MIX: bool>(
    block: &[*const u8; R],
    pairs: &[i32; R],
    own: *const u8,
    at: usize,
    pitch: usize,
) -> [__m256i; 2] {
    // SAFETY : garanti par l'appelant.
    let rows = |p: *const u8| unsafe { two_rows(p.add(at), pitch) };
    if !MIX {
        let (image, zero) = (rows(block[0]), _mm256_setzero_si256());
        return [_mm256_unpacklo_epi8(zero, image), _mm256_unpackhi_epi8(zero, image)];
    }
    let own = rows(own);
    let [mut low, mut high] = [_mm256_set1_epi16(128); 2];
    for k in 0..R {
        let (image, weights) = (rows(block[k]), _mm256_set1_epi32(pairs[k]));
        low = _mm256_add_epi16(low, _mm256_maddubs_epi16(_mm256_unpacklo_epi8(own, image), weights));
        high = _mm256_add_epi16(high, _mm256_maddubs_epi16(_mm256_unpackhi_epi8(own, image), weights));
    }
    let mask = _mm256_set1_epi16(!0xff);
    [_mm256_and_si256(low, mask), _mm256_and_si256(high, mask)]
}

/// Deux lignes de seize octets, une par moitié de registre.
///
/// # Safety
/// AVX2 présent ; seize octets lisibles en `p` et en `p + pitch`.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn two_rows(p: *const u8, pitch: usize) -> __m256i {
    // SAFETY : garanti par l'appelant.
    unsafe { _mm256_loadu2_m128i(p.add(pitch).cast(), p.cast()) }
}

/// Écrit la moitié gauche des sommes, quatre lignes d'une tuile : (somme + 16) >> 5, bornée à 255
/// (ToPixels).
///
/// # Safety
/// AVX2 présent ; quatre lignes de W / 2 octets, au pas `width`, inscriptibles en `out`.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn put_tile<const W: usize>(out: *mut u8, width: usize, sums: &Sums) {
    let shift = |v: __m256i| _mm256_srli_epi16::<5>(_mm256_add_epi16(v, _mm256_set1_epi16(16)));
    // SAFETY : garanti par l'appelant.
    unsafe {
        if W == 16 {
            let pixels = _mm256_packus_epi16(shift(sums[0][0]), shift(sums[1][0]));
            let (even, odd) = (_mm256_castsi256_si128(pixels), _mm256_extracti128_si256::<1>(pixels));
            _mm_storel_epi64(out.cast(), even);
            _mm_storel_epi64(out.add(width).cast(), odd);
            _mm_storeh_pd(out.add(2 * width).cast(), _mm_castsi128_pd(even));
            _mm_storeh_pd(out.add(3 * width).cast(), _mm_castsi128_pd(odd));
        } else {
            for (pair, sums) in sums.iter().enumerate() {
                let pixels = _mm256_packus_epi16(shift(sums[0]), shift(sums[1]));
                let line = out.add(2 * pair * width);
                _mm256_storeu2_m128i(line.add(width).cast(), line.cast(), pixels);
            }
        }
    }
}
