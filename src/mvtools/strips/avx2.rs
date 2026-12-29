//! Une bande en AVX2.
//!
//! Le noyau avance de quatre lignes à la fois sur toute la largeur. À chaque tuile, il pose un bloc de
//! la rangée du dessus, puis un de celle du dessous, sur les sommes de quatre lignes larges d'un bloc ;
//! il écrit la moitié gauche, qui est finie, et garde la droite. Un registre tient huit sommes de deux
//! lignes, une par moitié.
//!
//! Tous les calculs tiennent sur 16 bits, et se font donc seize par seize. Pour des octets, un produit y
//! entre tout entier. Pour des pixels de deux octets, non : on le coupe en deux, sa moitié haute et sa
//! moitié basse, qui se somment chacune de son côté, et ne se rejoignent qu'à la fin.

use super::Strip;
use crate::pixel::Pixel;
use std::arch::x86_64::*;

/// Vrai si ce processeur a AVX2, pour des blocs de `bsy` lignes.
pub(super) fn handles(bsy: usize) -> bool {
    bsy.is_multiple_of(8) && std::is_x86_feature_detected!("avx2")
}

/// Un bloc à prendre dans R images : l'adresse de la source sous lui, la sienne dans chaque image, et ce
/// qu'elles pèsent, sous la forme que veut l'arithmétique de leurs pixels (`Lanes::mix`).
#[derive(Clone, Copy)]
pub(super) struct Block<P, const R: usize> {
    own: *const P,
    at: [*const P; R],
    own_weight: i32,
    weights: [i32; R],
}

impl<P, const R: usize> Block<P, R> {
    /// Un bloc à prendre tel quel.
    pub(super) fn copy(at: *const P) -> Self {
        Block { own: at, at: [at; R], own_weight: 0, weights: [0; R] }
    }
}

/// L'arithmétique des pixels d'un octet, et celle des pixels de deux octets.
///
/// Les fonctions `unsafe` supposent toutes qu'AVX2 est présent, et que les lignes qu'elles touchent
/// sont lisibles ou inscriptibles.
pub(super) trait Lanes: Pixel {
    /// Les sommes de huit pixels de deux lignes.
    type Sums: Copy;

    /// Ce qui multiplie les fenêtres.
    const WINDOW: i16;

    /// La moyenne du bloc de la source, en `own`, et de ceux des références, en `at(k)`. Les poids `w`,
    /// celui de la source puis les leurs, font 256 au total.
    fn mix<const R: usize>(own: *const Self, w: &[u16], at: impl Fn(usize) -> *const Self) -> Block<Self, R>;

    /// Des sommes nulles.
    unsafe fn zero() -> Self::Sums;

    /// Deux lignes de seize pixels d'un bloc, sous la forme que veut `add` : les huit premiers de
    /// chacune, puis les huit autres. Ce sont ceux de son image, ou avec MIX leur moyenne avec ceux de la
    /// source, (128 + somme) >> 8. `at` et `own` disent où commencent les images et la source, `from` à
    /// combien de là, et `pitch` ce qui sépare les deux lignes.
    unsafe fn pixels<const R: usize, const MIX: bool>(
        block: &Block<Self, R>,
        at: &[*const Self; R],
        own: *const Self,
        from: usize,
        pitch: usize,
    ) -> [__m256i; 2];

    /// Les sommes, et (pixel · fenêtre) >> 6 (OVERS).
    unsafe fn add(sums: Self::Sums, pixels: __m256i, window: __m256i) -> Self::Sums;

    /// Écrit la moitié gauche des sommes, quatre lignes d'une tuile de W / 2 pixels, au pas `width` :
    /// (somme + 16) >> 5, bornée au blanc (ToPixels).
    unsafe fn put_tile<const W: usize>(out: *mut Self, width: usize, sums: &[[Self::Sums; 4]; 2], peak: i32);
}

/// Les pixels y sont multipliés par 256, et les fenêtres par 4 : la moitié haute de leur produit est le
/// terme voulu.
impl Lanes for u8 {
    type Sums = __m256i;

    const WINDOW: i16 = 4;

    /// `pmaddubsw` ajoute deux produits d'un octet par un poids de 127 au plus, et sa somme s'arrête à
    /// 32 767. Le poids de la source se répartit donc entre les références, pour que chaque couple en
    /// pèse 128 au plus : 128 · 255 = 32 640. Une référence de poids nul, qu'on ne lit pas, cède sa
    /// place à la source, dont 128 fois le pixel en vaut 127 fois plus une.
    #[inline(always)]
    fn mix<const R: usize>(own: *const u8, w: &[u16], at: impl Fn(usize) -> *const u8) -> Block<u8, R> {
        // Un couple de poids, celui de la source et celui de l'image, deux octets répétés sur 32 bits.
        let pair = |source: i32, image: i32| (source | (image << 8)) * 0x0001_0001;
        let mut left = i32::from(w[0]);
        let mut block = Block::copy(own);
        for k in 0..R {
            let weight = i32::from(w[1 + k]);
            let share = left.min(128 - weight);
            left -= share;
            (block.at[k], block.weights[k]) = if weight > 0 {
                (at(k), pair(share, weight))
            } else {
                (own, pair(share.min(127), share / 128))
            };
        }
        debug_assert_eq!(left, 0);
        block
    }

    #[inline(always)]
    unsafe fn zero() -> __m256i {
        // SAFETY : garanti par l'appelant, comme dans toutes ces fonctions.
        unsafe { _mm256_setzero_si256() }
    }

    #[inline(always)]
    unsafe fn pixels<const R: usize, const MIX: bool>(
        block: &Block<u8, R>,
        at: &[*const u8; R],
        own: *const u8,
        from: usize,
        pitch: usize,
    ) -> [__m256i; 2] {
        // SAFETY : idem.
        unsafe { bytes::<R, MIX>(at, &block.weights, own, from, pitch) }
    }

    #[inline(always)]
    unsafe fn add(sums: __m256i, pixels: __m256i, window: __m256i) -> __m256i {
        // SAFETY : idem.
        unsafe { _mm256_add_epi16(sums, _mm256_mulhi_epu16(pixels, window)) }
    }

    #[inline(always)]
    unsafe fn put_tile<const W: usize>(out: *mut u8, width: usize, sums: &[[__m256i; 4]; 2], _peak: i32) {
        // SAFETY : idem.
        unsafe { put_bytes::<W>(out, width, sums) }
    }
}

/// Un produit de 27 bits au plus, pixel · fenêtre, vaut 65 536 · h + b. Le terme voulu est donc
/// 1 024 · h + (b >> 6), et l'on somme à part les h et les b >> 6, qui tiennent tous sur 16 bits.
impl Lanes for u16 {
    type Sums = [__m256i; 2];

    const WINDOW: i16 = 1;

    /// Un poids s'écrit multiplié par 256, deux fois sur 32 bits. Celui d'une source restée seule, qui est
    /// de 256, n'y tiendrait pas : elle en cède la moitié à la première référence, dont elle prend la place.
    #[inline(always)]
    fn mix<const R: usize>(own: *const u16, w: &[u16], at: impl Fn(usize) -> *const u16) -> Block<u16, R> {
        let twice = |w: u16| (u32::from(w) * 0x0100_0100) as i32;
        let mut block = Block::copy(own);
        if w[0] == 256 {
            (block.own_weight, block.weights[0]) = (twice(128), twice(128));
            return block;
        }
        block.own_weight = twice(w[0]);
        for k in 0..R {
            if w[1 + k] > 0 {
                (block.at[k], block.weights[k]) = (at(k), twice(w[1 + k]));
            }
        }
        block
    }

    #[inline(always)]
    unsafe fn zero() -> [__m256i; 2] {
        // SAFETY : garanti par l'appelant, comme dans toutes ces fonctions.
        unsafe { [_mm256_setzero_si256(); 2] }
    }

    #[inline(always)]
    unsafe fn pixels<const R: usize, const MIX: bool>(
        block: &Block<u16, R>,
        at: &[*const u16; R],
        own: *const u16,
        from: usize,
        pitch: usize,
    ) -> [__m256i; 2] {
        // SAFETY : idem.
        unsafe {
            [words::<R, MIX>(block, at, own, from, pitch), words::<R, MIX>(block, at, own, from + 8, pitch)]
        }
    }

    #[inline(always)]
    unsafe fn add([high, low]: [__m256i; 2], pixels: __m256i, window: __m256i) -> [__m256i; 2] {
        // SAFETY : idem.
        unsafe {
            let below = _mm256_srli_epi16::<6>(_mm256_mullo_epi16(pixels, window));
            [_mm256_add_epi16(high, _mm256_mulhi_epu16(pixels, window)), _mm256_add_epi16(low, below)]
        }
    }

    #[inline(always)]
    unsafe fn put_tile<const W: usize>(out: *mut u16, width: usize, sums: &[[Self::Sums; 4]; 2], peak: i32) {
        // SAFETY : idem.
        unsafe { put_words::<W>(out, width, sums, peak) }
    }
}

/// Les fenêtres, multipliées par `Lanes::WINDOW`, dans l'ordre où le noyau les lit : par paires de lignes,
/// puis de gauche à droite, huit pixels de chacune des deux lignes par registre.
pub(super) struct Windows {
    lanes: Vec<__m256i>,
    /// Combien en prend une paire de lignes, et une fenêtre entière.
    per_pair: usize,
    per_window: usize,
}

impl Windows {
    pub(super) fn new<P: Lanes>(windows: &[Vec<i16>], w: usize) -> Windows {
        let mut lanes = Vec::with_capacity(windows.len() * windows[0].len() / 16);
        for lines in windows.iter().flat_map(|window| window.chunks_exact(2 * w)) {
            let (first, second) = lines.split_at(w);
            for (a, b) in first.as_chunks().0.iter().zip(second.as_chunks().0) {
                let lane: [[i16; 8]; 2] = [a.map(|v| P::WINDOW * v), b.map(|v| P::WINDOW * v)];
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

/// Compose une bande, dont les lignes s'écrivent bout à bout en `band`. Une ligne d'un bloc compte W
/// nombres ; MIX demande leur moyenne avec la source.
///
/// `band` est un pointeur nu, et la fonction n'est jamais incorporée, pour que LLVM ne puisse pas savoir
/// que la sortie ne recouvre pas les fenêtres. Quand il le sait, il les sort de la boucle en les
/// élargissant à 32 bits, et chaque `pmulhuw` en devient quatre instructions : un quart de travail en
/// plus.
///
/// # Safety
/// AVX2 doit être présent, `band` inscriptible sur toute la bande, et chaque bloc lisible sur toute sa
/// hauteur, deux fois celle de la bande, à raison de W nombres par ligne ; de même la source sous lui.
#[inline(never)]
#[target_feature(enable = "avx2")]
pub(super) unsafe fn strip<P: Lanes, const W: usize, const R: usize, const MIX: bool>(
    band: *mut P,
    strip: &Strip<P, R>,
    windows: &Windows,
) {
    let &Strip { rows, above, below, pitch, peak } = strip;
    let (upper, lower) = (&above.blocks[..], &below.blocks[..]);
    let nbx = upper.len();
    let width = (nbx + 1) * W / 2;
    assert!(nbx >= 2 && lower.len() == nbx && rows.is_multiple_of(4) && windows.per_pair == W / 8);
    // SAFETY : AVX2 est présent.
    let zero = unsafe { P::zero() };
    for y in (0..rows).step_by(4) {
        // SAFETY : la bande compte `rows` lignes de `width` nombres.
        let mut out = unsafe { band.add(y * width) };
        // Les sommes sous un bloc : quatre lignes, deux par deux, et huit pixels à la fois. Des blocs de 16
        // n'en occupent que la moitié.
        let mut sums = [[zero; 4]; 2];
        // Le premier bloc, ceux du milieu, le dernier : chacun a sa fenêtre.
        for (side, columns) in [0..1, 1..nbx - 1, nbx - 1..nbx].into_iter().enumerate() {
            let wa = windows.four_lines(above.windows + side, rows + y);
            let wb = windows.four_lines(below.windows + side, y);
            for (a, b) in upper[columns.clone()].iter().zip(&lower[columns]) {
                // SAFETY : les blocs sont lisibles, garanti par l'appelant, la moitié basse de ceux du
                // dessus commençant `rows` lignes plus bas. Chacun écrit une tuile de W / 2 nombres, et la
                // bande en a une de plus.
                unsafe {
                    let own = b.own.add(y * pitch);
                    lay::<P, W, R, MIX>(&mut sums, a, (rows + y) * pitch, wa, own, pitch);
                    lay::<P, W, R, MIX>(&mut sums, b, y * pitch, wb, own, pitch);
                    P::put_tile::<W>(out, width, &sums, peak);
                    out = out.add(W / 2);
                }
                // La moitié gauche est écrite ; la droite attend les deux blocs suivants.
                sums = sums.map(|[_, b, c, d]| if W == 16 { [b, zero, zero, zero] } else { [c, d, zero, zero] });
            }
        }
        // SAFETY : la moitié droite des derniers blocs finit les quatre lignes.
        unsafe { P::put_tile::<W>(out, width, &sums, peak) };
    }
}

/// Ajoute aux sommes quatre lignes d'un bloc, prises `skip` nombres après son début et pesées par leur
/// fenêtre. `own` est la source sous elles.
///
/// # Safety
/// AVX2 présent ; quatre lignes de W nombres lisibles dans la source et, à cet endroit, dans chaque image
/// du bloc ; autant de poids dans la fenêtre.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn lay<P: Lanes, const W: usize, const R: usize, const MIX: bool>(
    sums: &mut [[P::Sums; 4]; 2],
    block: &Block<P, R>,
    skip: usize,
    window: &[__m256i],
    own: *const P,
    pitch: usize,
) {
    // SAFETY : garanti par l'appelant.
    let at = block.at.map(|p| unsafe { p.add(skip) });
    for pair in 0..2 {
        for x in (0..W).step_by(16) {
            // SAFETY : de même.
            unsafe {
                let pixels = P::pixels::<R, MIX>(block, &at, own, 2 * pair * pitch + x, pitch);
                for k in 0..2 {
                    let i = x / 8 + k;
                    sums[pair][i] = P::add(sums[pair][i], pixels[k], *window.get_unchecked(pair * W / 8 + i));
                }
            }
        }
    }
}

/// `Lanes::pixels`, d'octets, multipliés par 256. La somme des produits, 65 408 au plus, tient sur 16 bits.
///
/// # Safety
/// AVX2 présent ; seize octets lisibles à `from` et à `from + pitch` de la source et de chaque adresse.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn bytes<const R: usize, const MIX: bool>(
    at: &[*const u8; R],
    pairs: &[i32; R],
    own: *const u8,
    from: usize,
    pitch: usize,
) -> [__m256i; 2] {
    // SAFETY : garanti par l'appelant.
    let rows = |p: *const u8| unsafe { two_rows(p.add(from), pitch) };
    if !MIX {
        let (image, zero) = (rows(at[0]), _mm256_setzero_si256());
        return [_mm256_unpacklo_epi8(zero, image), _mm256_unpackhi_epi8(zero, image)];
    }
    let own = rows(own);
    let [mut low, mut high] = [_mm256_set1_epi16(128); 2];
    for k in 0..R {
        let (image, weights) = (rows(at[k]), _mm256_set1_epi32(pairs[k]));
        low = _mm256_add_epi16(low, _mm256_maddubs_epi16(_mm256_unpacklo_epi8(own, image), weights));
        high = _mm256_add_epi16(high, _mm256_maddubs_epi16(_mm256_unpackhi_epi8(own, image), weights));
    }
    let mask = _mm256_set1_epi16(!0xff);
    [_mm256_and_si256(low, mask), _mm256_and_si256(high, mask)]
}

/// Huit pixels de deux octets, de deux lignes d'un bloc.
///
/// Un produit pixel · poids vaut 256 · h + b. Les poids faisant 256 au total, la somme des h ne passe pas
/// 65 535, ni celle des b, arrondi compris : la moyenne est la première, plus la seconde divisée par 256.
///
/// # Safety
/// AVX2 présent ; huit mots lisibles à `from` et à `from + pitch` de la source et de chaque adresse.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn words<const R: usize, const MIX: bool>(
    block: &Block<u16, R>,
    at: &[*const u16; R],
    own: *const u16,
    from: usize,
    pitch: usize,
) -> __m256i {
    // SAFETY : garanti par l'appelant.
    let rows = |p: *const u16| unsafe { two_rows(p.add(from), pitch) };
    if !MIX {
        return rows(at[0]);
    }
    let (mut high, mut low) = (_mm256_setzero_si256(), _mm256_set1_epi16(128));
    for k in 0..=R {
        let (p, weight) = if k == 0 { (own, block.own_weight) } else { (at[k - 1], block.weights[k - 1]) };
        // Un poids multiplié par 256 : h est la moitié haute du produit, et b l'octet qui la suit.
        let (image, weight) = (rows(p), _mm256_set1_epi32(weight));
        high = _mm256_add_epi16(high, _mm256_mulhi_epu16(image, weight));
        low = _mm256_add_epi16(low, _mm256_srli_epi16::<8>(_mm256_mullo_epi16(image, weight)));
    }
    _mm256_add_epi16(high, _mm256_srli_epi16::<8>(low))
}

/// Deux lignes de seize octets, une par moitié de registre.
///
/// # Safety
/// AVX2 présent ; seize octets lisibles en `p` et `pitch` nombres plus loin.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn two_rows<P>(p: *const P, pitch: usize) -> __m256i {
    // SAFETY : garanti par l'appelant.
    unsafe { _mm256_loadu2_m128i(p.add(pitch).cast(), p.cast()) }
}

/// `Lanes::put_tile`, d'octets.
///
/// # Safety
/// AVX2 présent ; quatre lignes de W / 2 octets, au pas `width`, inscriptibles en `out`.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn put_bytes<const W: usize>(out: *mut u8, width: usize, sums: &[[__m256i; 4]; 2]) {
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

/// `Lanes::put_tile`, de mots de 16 bits. Des deux sommes, (1 024 · h + b + 16) >> 5 fait 32 · h, plus
/// (b + 16) >> 5. Au blanc de 16 bits, cela passe parfois 65 535 : les deux dernières additions s'y arrêtent.
///
/// # Safety
/// AVX2 présent ; quatre lignes de W / 2 mots, au pas `width`, inscriptibles en `out`.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn put_words<const W: usize>(out: *mut u16, width: usize, sums: &[[[__m256i; 2]; 4]; 2], peak: i32) {
    let peak = _mm256_set1_epi16(peak as i16);
    for (pair, sums) in sums.iter().enumerate() {
        for (i, &[high, low]) in sums[..W / 16].iter().enumerate() {
            let half = _mm256_slli_epi16::<4>(high);
            let rest = _mm256_srli_epi16::<5>(_mm256_add_epi16(low, _mm256_set1_epi16(16)));
            let pixels = _mm256_min_epu16(_mm256_adds_epu16(_mm256_adds_epu16(half, half), rest), peak);
            // SAFETY : garanti par l'appelant.
            unsafe {
                let line = out.add(2 * pair * width + 8 * i);
                _mm256_storeu2_m128i(line.add(width).cast(), line.cast(), pixels);
            }
        }
    }
}
