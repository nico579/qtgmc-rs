//! Une bande en NEON, pour les processeurs ARM : le pendant d'`avx2`, avec une arithmétique un peu plus
//! simple.
//!
//! - `umlal` ajoute à un mot de 16 bits le produit de deux octets sans signe. La source de MDegrain
//!   devient une image comme les autres, avec son poids, et il n'y a pas de couples à équilibrer.
//! - `sqdmulh` rend la moitié haute de 2ab : appliquée à 128 · pixel et à 4 · fenêtre, elle donne d'un
//!   coup le (pixel · fenêtre) >> 6 de MVTools.
//! - Pour des pixels de deux octets, les sommes se font sur 32 bits : `umlal` y ajoute un produit de deux
//!   mots, et `usra` un nombre une fois décalé.
//! - Le noyau suit un couple de blocs superposés sur toute la hauteur de la bande. Ce qu'ils laissent au
//!   couple suivant passe donc par la mémoire : ces lectures et ces écritures ne prennent rien aux
//!   unités de calcul, qui fixent seules la vitesse du noyau.

use super::super::overlap::{OverlapWindows, over};
use super::Strip;
use crate::pixel::{Pixel, Sum};
use std::arch::aarch64::*;

/// Vrai pour des blocs de `bsy` lignes : NEON fait partie du socle aarch64.
pub(super) fn handles(bsy: usize) -> bool {
    bsy <= 2 * MAX_ROWS
}

/// La hauteur maximale d'une bande.
const MAX_ROWS: usize = 16;

/// Un bloc à prendre dans R images : l'adresse de la source sous lui, la sienne dans chaque image, et
/// leurs poids.
#[derive(Clone, Copy)]
pub(super) struct Block<P, const R: usize> {
    own: *const P,
    at: [*const P; R],
    own_weight: u8,
    weights: [u8; R],
}

impl<P: Pixel, const R: usize> Block<P, R> {
    /// Un bloc à prendre tel quel.
    pub(super) fn copy(at: *const P) -> Self {
        Block { own: at, at: [at; R], own_weight: 0, weights: [0; R] }
    }

    /// Le même, `n` nombres plus loin dans chaque image.
    ///
    /// # Safety
    /// Le bloc doit aller jusque-là.
    #[inline(always)]
    unsafe fn skip(self, n: usize) -> Self {
        // SAFETY : garanti par l'appelant.
        Block { at: self.at.map(|p| unsafe { p.add(n) }), ..self }
    }
}

/// L'arithmétique des pixels d'un octet, et celle des pixels de deux octets.
///
/// Les fonctions `unsafe` supposent toutes que ce qu'elles touchent est lisible ou inscriptible.
pub(super) trait Lanes: Pixel {
    /// Un poids, dans toutes les voies, et la somme de huit pixels.
    type Weight: Copy;
    type Sums: Copy;

    /// Ce qui multiplie les fenêtres.
    const WINDOW: i16;

    /// La moyenne du bloc de la source, en `own`, et de ceux des références, en `at(k)`. Les poids `w`,
    /// celui de la source puis les leurs, font 256 au total. Une référence de poids nul ne se lit pas :
    /// la source prend sa place.
    #[inline(always)]
    fn mix<const R: usize>(own: *const Self, w: &[u16], at: impl Fn(usize) -> *const Self) -> Block<Self, R> {
        let mut block = Block::copy(own);
        for k in 0..R {
            if w[1 + k] > 0 {
                (block.at[k], block.weights[k]) = (at(k), w[1 + k] as u8);
            }
        }
        // Un poids tient sur un octet, sauf les 256 d'une source restée seule : la remplaçante de la
        // première référence en porte alors un.
        if w[0] == 256 {
            (block.own_weight, block.weights[0]) = (255, 1);
        } else {
            block.own_weight = w[0] as u8;
        }
        block
    }

    unsafe fn weight(w: u8) -> Self::Weight;
    unsafe fn zero() -> Self::Sums;

    /// Seize pixels d'un bloc, à `off` nombres de son coin, sous la forme que veut `add`, huit par huit :
    /// ceux de sa seule image, ou avec MIX leur moyenne avec ceux de la source, (128 + somme) >> 8. Les
    /// poids font 256 au total.
    unsafe fn pixels<const R: usize, const MIX: bool>(
        own: *const Self,
        at: &[*const Self; R],
        weights: &(Self::Weight, [Self::Weight; R]),
        off: usize,
    ) -> [uint16x8_t; 2];

    /// Les sommes, et (pixel · fenêtre) >> 6 (OVERS).
    unsafe fn add(sums: Self::Sums, pixels: uint16x8_t, window: int16x8_t) -> Self::Sums;

    /// Écrit huit pixels : la somme de `carry` et de `left`, (somme + 16) >> 5, bornée au blanc (ToPixels).
    /// `right` prend dans `carry` la place de ce qui vient d'y servir.
    unsafe fn put(out: *mut Self, carry: *mut Self::Sum, left: Self::Sums, right: Self::Sums, peak: i32);
}

impl Lanes for u8 {
    type Weight = uint8x16_t;
    type Sums = uint16x8_t;

    const WINDOW: i16 = 4;

    #[inline(always)]
    unsafe fn weight(w: u8) -> uint8x16_t {
        // SAFETY : NEON fait partie du socle aarch64, comme dans toutes ces fonctions.
        unsafe { vdupq_n_u8(w) }
    }

    #[inline(always)]
    unsafe fn zero() -> uint16x8_t {
        // SAFETY : idem.
        unsafe { vdupq_n_u16(0) }
    }

    /// 128 fois le pixel, ce que demande `over`.
    #[inline(always)]
    unsafe fn pixels<const R: usize, const MIX: bool>(
        own: *const u8,
        at: &[*const u8; R],
        weights: &(uint8x16_t, [uint8x16_t; R]),
        off: usize,
    ) -> [uint16x8_t; 2] {
        // SAFETY : garanti par l'appelant.
        unsafe {
            let px = bytes::<R, MIX>(own, at, weights, off);
            [vshll_n_u8::<7>(vget_low_u8(px)), vshll_high_n_u8::<7>(px)]
        }
    }

    #[inline(always)]
    unsafe fn add(sums: uint16x8_t, pixels: uint16x8_t, window: int16x8_t) -> uint16x8_t {
        // SAFETY : idem.
        unsafe { vaddq_u16(sums, over(pixels, window)) }
    }

    #[inline(always)]
    unsafe fn put(out: *mut u8, carry: *mut u16, left: uint16x8_t, right: uint16x8_t, _peak: i32) {
        // SAFETY : idem.
        unsafe {
            vst1_u8(out, vqrshrn_n_u16::<5>(vaddq_u16(vld1q_u16(carry), left)));
            vst1q_u16(carry, right);
        }
    }
}

impl Lanes for u16 {
    type Weight = uint16x4_t;
    type Sums = uint32x4x2_t;

    const WINDOW: i16 = 1;

    #[inline(always)]
    unsafe fn weight(w: u8) -> uint16x4_t {
        // SAFETY : idem.
        unsafe { vdup_n_u16(u16::from(w)) }
    }

    #[inline(always)]
    unsafe fn zero() -> uint32x4x2_t {
        // SAFETY : idem.
        unsafe { uint32x4x2_t(vdupq_n_u32(0), vdupq_n_u32(0)) }
    }

    #[inline(always)]
    unsafe fn pixels<const R: usize, const MIX: bool>(
        own: *const u16,
        at: &[*const u16; R],
        weights: &(uint16x4_t, [uint16x4_t; R]),
        off: usize,
    ) -> [uint16x8_t; 2] {
        // SAFETY : garanti par l'appelant.
        unsafe { [words::<R, MIX>(own, at, weights, off), words::<R, MIX>(own, at, weights, off + 8)] }
    }

    #[inline(always)]
    unsafe fn add(sums: uint32x4x2_t, pixels: uint16x8_t, window: int16x8_t) -> uint32x4x2_t {
        // SAFETY : idem.
        unsafe {
            let window = vreinterpretq_u16_s16(window);
            let low = vmull_u16(vget_low_u16(pixels), vget_low_u16(window));
            uint32x4x2_t(
                vsraq_n_u32::<6>(sums.0, low),
                vsraq_n_u32::<6>(sums.1, vmull_high_u16(pixels, window)),
            )
        }
    }

    #[inline(always)]
    unsafe fn put(out: *mut u16, carry: *mut u32, left: uint32x4x2_t, right: uint32x4x2_t, peak: i32) {
        // SAFETY : idem.
        unsafe {
            let before = vld1q_u32_x2(carry);
            let low = vqrshrn_n_u32::<5>(vaddq_u32(before.0, left.0));
            let pixels = vqrshrn_high_n_u32::<5>(low, vaddq_u32(before.1, left.1));
            vst1q_u16(out, vminq_u16(pixels, vdupq_n_u16(peak as u16)));
            vst1q_u32_x2(carry, right);
        }
    }
}

/// Les fenêtres, multipliées par `Lanes::WINDOW`, bout à bout.
pub(super) struct Windows {
    weights: Vec<i16>,
    /// Combien en prend une demi-fenêtre.
    per_half: usize,
}

impl Windows {
    pub(super) fn new<P: Lanes>(windows: &[Vec<i16>], _: usize) -> Windows {
        let weights = windows.iter().flatten().map(|&v| P::WINDOW * v).collect();
        Windows { weights, per_half: windows[0].len() / 2 }
    }

    /// La moitié haute de la fenêtre `window`, ou sa moitié basse.
    fn half(&self, window: usize, low: bool) -> &[i16] {
        &self.weights[(2 * window + usize::from(low)) * self.per_half..][..self.per_half]
    }
}

/// Compose une bande, dont les lignes s'écrivent bout à bout en `band`. Une ligne d'un bloc compte W
/// nombres ; MIX demande leur moyenne avec la source.
///
/// # Safety
/// `band` doit être inscriptible sur toute la bande, et chaque bloc lisible sur toute sa hauteur, deux
/// fois celle de la bande, à raison de W nombres par ligne ; de même la source sous lui.
#[target_feature(enable = "neon")]
pub(super) unsafe fn strip<P: Lanes, const W: usize, const R: usize, const MIX: bool>(
    band: *mut P,
    strip: &Strip<P, R>,
    windows: &Windows,
) {
    let &Strip { rows, above, below, pitch, peak } = strip;
    let (upper, lower) = (&above.blocks[..], &below.blocks[..]);
    let nbx = upper.len();
    let width = (nbx + 1) * W / 2;
    assert!(rows <= MAX_ROWS && lower.len() == nbx);
    let mut out = band;
    // Ce que deux blocs superposés laissent aux deux suivants, ligne par ligne : leur moitié droite.
    let mut carry = [[P::Sum::default(); 16]; MAX_ROWS];
    for (bx, (a, b)) in upper.iter().zip(lower).enumerate() {
        let side = OverlapWindows::side(bx, nbx);
        let (wa, wb) = (windows.half(above.windows + side, true), windows.half(below.windows + side, false));
        // SAFETY : les blocs sont lisibles, garanti par l'appelant, la moitié basse de ceux du dessus
        // commençant `rows` lignes plus bas. Chacun écrit une tuile de W / 2 nombres, et la bande en a une
        // de plus.
        unsafe {
            let blocks = [(a.skip(rows * pitch), wa), (*b, wb)];
            tile::<P, W, R, MIX>(out, width, blocks, pitch, &mut carry[..rows], peak);
            out = out.add(W / 2);
        }
    }
    // La moitié droite des derniers blocs finit les lignes.
    for (y, sums) in carry[..rows].iter().enumerate() {
        for (x, &sum) in sums[..W / 2].iter().enumerate() {
            // SAFETY : la bande compte `rows` lignes de `width` nombres.
            unsafe { *out.add(y * width + x) = P::new((sum.plus(16) >> 5).get().min(peak as u32) as i32) };
        }
    }
}

/// Une tuile de W / 2 nombres de large, écrite en `out` au pas `width` : la moitié gauche de deux blocs
/// superposés, ajoutée à ce que les deux précédents ont laissé dans `carry`, une ligne par ligne de la
/// bande. Leur moitié droite l'y remplace. Chaque bloc vient avec sa fenêtre ; le second porte la source
/// sous l'un et l'autre.
///
/// # Safety
/// Autant de lignes que dans `carry` doivent être lisibles dans la source et dans chaque bloc, W nombres
/// au pas `pitch`, et inscriptibles en `out`.
#[target_feature(enable = "neon")]
unsafe fn tile<P: Lanes, const W: usize, const R: usize, const MIX: bool>(
    out: *mut P,
    width: usize,
    blocks: [(Block<P, R>, &[i16]); 2],
    pitch: usize,
    carry: &mut [[P::Sum; 16]],
    peak: i32,
) {
    assert!(blocks.iter().all(|(_, window)| window.len() == carry.len() * W));
    let own = blocks[1].0.own;
    // Adresses et poids copiés une fois par tuile : LLVM, faute de savoir que `out` ne peut pas les
    // recouvrir, les relirait sinon à chaque ligne.
    let blocks = blocks.map(|(b, window)| {
        // SAFETY : NEON est présent.
        let weights = unsafe { (P::weight(b.own_weight), b.weights.map(|w| P::weight(w))) };
        (b.at, weights, window)
    });
    for (y, carry) in carry.iter_mut().enumerate() {
        // Une ligne des deux blocs, multipliée par leurs fenêtres et ajoutée, huit pixels par registre.
        // SAFETY : NEON est présent.
        let mut sums = [unsafe { P::zero() }; 4];
        for (at, weights, window) in &blocks {
            for x in 0..W / 16 {
                // SAFETY : lignes lisibles, garanti par l'appelant ; la fenêtre compte W mots par ligne.
                unsafe {
                    let px = P::pixels::<R, MIX>(own, at, weights, y * pitch + 16 * x);
                    let w = vld1q_s16_x2(window.as_ptr().add(W * y + 16 * x));
                    sums[2 * x] = P::add(sums[2 * x], px[0], w.0);
                    sums[2 * x + 1] = P::add(sums[2 * x + 1], px[1], w.1);
                }
            }
        }
        for x in 0..W / 16 {
            // SAFETY : une ligne de `carry` compte seize sommes ; sortie garantie par l'appelant.
            unsafe {
                let carry = carry.as_mut_ptr().add(8 * x);
                P::put(out.add(y * width + 8 * x), carry, sums[x], sums[W / 16 + x], peak);
            }
        }
    }
}

/// Seize octets d'un bloc, ou leur moyenne. La somme, 65 408 au plus, tient sur 16 bits, et sa moitié haute
/// est l'octet voulu.
///
/// # Safety
/// Seize octets lisibles à `off` octets de chaque adresse.
#[inline]
#[target_feature(enable = "neon")]
unsafe fn bytes<const R: usize, const MIX: bool>(
    own: *const u8,
    at: &[*const u8; R],
    weights: &(uint8x16_t, [uint8x16_t; R]),
    off: usize,
) -> uint8x16_t {
    // SAFETY : garanti par l'appelant.
    let px = |p: *const u8| unsafe { vld1q_u8(p.add(off)) };
    if !MIX {
        return px(at[0]);
    }
    let add = |[low, high]: [uint16x8_t; 2], v: uint8x16_t, w: uint8x16_t| {
        [vmlal_u8(low, vget_low_u8(v), vget_low_u8(w)), umlal2(high, v, w)]
    };
    let round = vreinterpretq_u16_u8(opaque(vreinterpretq_u8_u16(vdupq_n_u16(128))));
    let mut sum = add([round; 2], px(own), weights.0);
    for k in 0..R {
        sum = add(sum, px(at[k]), weights.1[k]);
    }
    opaque(vuzp2q_u8(vreinterpretq_u8_u16(sum[0]), vreinterpretq_u8_u16(sum[1])))
}

/// Huit pixels de deux octets d'un bloc, ou leur moyenne.
///
/// # Safety
/// Huit mots lisibles à `off` mots de chaque adresse.
#[inline]
#[target_feature(enable = "neon")]
unsafe fn words<const R: usize, const MIX: bool>(
    own: *const u16,
    at: &[*const u16; R],
    weights: &(uint16x4_t, [uint16x4_t; R]),
    off: usize,
) -> uint16x8_t {
    // SAFETY : garanti par l'appelant.
    let px = |p: *const u16| unsafe { vld1q_u16(p.add(off)) };
    if !MIX {
        return px(at[0]);
    }
    let (own, weight) = (px(own), weights.0);
    let mut low = vmull_lane_u16::<0>(vget_low_u16(own), weight);
    let mut high = vmull_high_lane_u16::<0>(own, weight);
    for k in 0..R {
        let (image, weight) = (px(at[k]), weights.1[k]);
        low = vmlal_lane_u16::<0>(low, vget_low_u16(image), weight);
        high = vmlal_high_lane_u16::<0>(high, image, weight);
    }
    vrshrn_high_n_u32::<8>(vrshrn_n_u32::<8>(low), high)
}

/// `vmlal_high_u8` : sum + a · b, sur les moitiés hautes de a et de b. L'instruction est écrite en
/// toutes lettres, car LLVM sort de la boucle la moitié haute des poids, et ne sait plus ensuite que
/// l'employer à deux instructions au lieu d'une.
#[inline(always)]
fn umlal2(mut sum: uint16x8_t, a: uint8x16_t, b: uint8x16_t) -> uint16x8_t {
    // SAFETY : une instruction du socle aarch64, sur des registres.
    unsafe {
        std::arch::asm!(
            "umlal2 {0:v}.8h, {1:v}.16b, {2:v}.16b",
            inout(vreg) sum, in(vreg) a, in(vreg) b,
            options(pure, nomem, nostack, preserves_flags)
        )
    };
    sum
}

/// Le même registre, dont LLVM ne sait plus d'où il vient. Sans cela, il ajoute l'arrondi à part, et
/// remplace les octets hauts (`uzp2`), puis leur passage à 128 fois le pixel (`ushll`), par deux
/// décalages de chaque mot : un tiers de calculs en plus.
#[inline(always)]
fn opaque(mut v: uint8x16_t) -> uint8x16_t {
    // SAFETY : aucune instruction, `v` ressort comme il est entré.
    unsafe { std::arch::asm!("/* {0:v} */", inout(vreg) v, options(pure, nomem, nostack, preserves_flags)) };
    v
}
