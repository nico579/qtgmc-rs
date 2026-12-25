//! Une bande en NEON, pour les processeurs ARM : le pendant d'`avx2`, avec une arithmétique un peu plus
//! simple.
//!
//! - `umlal` ajoute à un mot de 16 bits le produit de deux octets sans signe. La source de MDegrain
//!   devient une image comme les autres, avec son poids, et il n'y a pas de couples à équilibrer.
//! - `sqdmulh` rend la moitié haute de 2ab : appliquée à 128 · pixel et à 4 · fenêtre, elle donne d'un
//!   coup le (pixel · fenêtre) >> 6 de MVTools.
//! - Le noyau suit un couple de blocs superposés sur toute la hauteur de la bande. Ce qu'ils laissent au
//!   couple suivant passe donc par la mémoire : ces lectures et ces écritures ne prennent rien aux
//!   unités de calcul, qui fixent seules la vitesse du noyau.

use super::super::overlap::{OverlapWindows, over};
use super::Strip;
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
pub(super) struct Block<const R: usize> {
    own: *const u8,
    at: [*const u8; R],
    own_weight: u8,
    weights: [u8; R],
}

impl<const R: usize> Block<R> {
    /// Un bloc à prendre tel quel.
    pub(super) fn copy(at: *const u8) -> Self {
        Block { own: at, at: [at; R], own_weight: 0, weights: [0; R] }
    }

    /// La moyenne du bloc de la source, en `own`, et de ceux des références, en `at(k)`. Les poids `w`,
    /// celui de la source puis les leurs, font 256 au total. Une référence de poids nul ne se lit pas :
    /// la source prend sa place.
    #[inline(always)]
    pub(super) fn mix(own: *const u8, w: &[u16], at: impl Fn(usize) -> *const u8) -> Self {
        let mut block = Self::copy(own);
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

    /// Le même, `bytes` octets plus loin dans chaque image.
    ///
    /// # Safety
    /// Le bloc doit aller jusque-là.
    #[inline(always)]
    unsafe fn skip(self, bytes: usize) -> Self {
        // SAFETY : garanti par l'appelant.
        Block { at: self.at.map(|p| unsafe { p.add(bytes) }), ..self }
    }
}

/// Les fenêtres multipliées par 4, bout à bout.
pub(super) struct Windows {
    weights: Vec<i16>,
    /// Combien en prend une demi-fenêtre.
    per_half: usize,
}

impl Windows {
    pub(super) fn new(windows: &[Vec<i16>], _: usize) -> Windows {
        Windows { weights: windows.iter().flatten().map(|&v| 4 * v).collect(), per_half: windows[0].len() / 2 }
    }

    /// La moitié haute de la fenêtre `window`, ou sa moitié basse.
    fn half(&self, window: usize, low: bool) -> &[i16] {
        &self.weights[(2 * window + usize::from(low)) * self.per_half..][..self.per_half]
    }
}

/// Compose une bande, dont les lignes s'écrivent bout à bout en `band`. Les blocs font W octets de
/// large ; MIX demande leur moyenne avec la source.
///
/// # Safety
/// `band` doit être inscriptible sur toute la bande, et chaque bloc lisible sur toute sa hauteur, deux
/// fois celle de la bande, à raison de W octets par ligne ; de même la source sous lui.
#[target_feature(enable = "neon")]
pub(super) unsafe fn strip<const W: usize, const R: usize, const MIX: bool>(
    band: *mut u8,
    strip: &Strip<R>,
    windows: &Windows,
) {
    let &Strip { rows, above, below, pitch } = strip;
    let (upper, lower) = (&above.blocks[..], &below.blocks[..]);
    let nbx = upper.len();
    let width = (nbx + 1) * W / 2;
    assert!(rows <= MAX_ROWS && lower.len() == nbx);
    let mut out = band;
    // Ce que deux blocs superposés laissent aux deux suivants, ligne par ligne : leur moitié droite.
    let mut carry = [[0u16; 16]; MAX_ROWS];
    for (bx, (a, b)) in upper.iter().zip(lower).enumerate() {
        let side = OverlapWindows::side(bx, nbx);
        let (wa, wb) = (windows.half(above.windows + side, true), windows.half(below.windows + side, false));
        // SAFETY : les blocs sont lisibles, garanti par l'appelant, la moitié basse de ceux du dessus
        // commençant `rows` lignes plus bas. Chacun écrit une tuile de W / 2 octets, et la bande en a une
        // de plus.
        unsafe {
            tile::<W, R, MIX>(out, width, [(a.skip(rows * pitch), wa), (*b, wb)], pitch, &mut carry[..rows]);
            out = out.add(W / 2);
        }
    }
    // La moitié droite des derniers blocs finit les lignes.
    for (y, sums) in carry[..rows].iter().enumerate() {
        for (x, &sum) in sums[..W / 2].iter().enumerate() {
            // SAFETY : la bande compte `rows` lignes de `width` octets.
            unsafe { *out.add(y * width + x) = ((sum + 16) >> 5).min(255) as u8 };
        }
    }
}

/// Une tuile de W / 2 octets de large, écrite en `out` au pas `width` : la moitié gauche de deux blocs
/// superposés, ajoutée à ce que les deux précédents ont laissé dans `carry`, une ligne par ligne de la
/// bande. Leur moitié droite l'y remplace. Chaque bloc vient avec sa fenêtre ; le second porte la source
/// sous l'un et l'autre.
///
/// # Safety
/// Autant de lignes que dans `carry` doivent être lisibles dans la source et dans chaque bloc, W octets
/// au pas `pitch`, et inscriptibles en `out`.
#[target_feature(enable = "neon")]
unsafe fn tile<const W: usize, const R: usize, const MIX: bool>(
    out: *mut u8,
    width: usize,
    blocks: [(Block<R>, &[i16]); 2],
    pitch: usize,
    carry: &mut [[u16; 16]],
) {
    assert!(blocks.iter().all(|(_, window)| window.len() == carry.len() * W));
    let own = blocks[1].0.own;
    // Adresses et poids copiés une fois par tuile : LLVM, faute de savoir que `out` ne peut pas les
    // recouvrir, les relirait sinon à chaque ligne.
    let blocks = blocks.map(|(b, window)| {
        let weights = (vdupq_n_u8(b.own_weight), b.weights.map(|w| vdupq_n_u8(w)));
        (b.at, weights, window)
    });
    let round = vreinterpretq_u16_u8(opaque(vreinterpretq_u8_u16(vdupq_n_u16(128))));
    for (y, carry) in carry.iter_mut().enumerate() {
        // Une ligne des deux blocs, multipliée par leurs fenêtres et ajoutée, huit pixels par registre.
        let mut sums = [vdupq_n_u16(0); 4];
        for (at, weights, window) in &blocks {
            for x in 0..W / 16 {
                // SAFETY : lignes lisibles, garanti par l'appelant ; la fenêtre compte W mots par ligne.
                let (px, w) = unsafe {
                    let px = pixels::<R, MIX>(own, at, weights, round, y * pitch + 16 * x);
                    (px, vld1q_s16_x2(window.as_ptr().add(W * y + 16 * x)))
                };
                sums[2 * x] = vaddq_u16(sums[2 * x], over(vshll_n_u8::<7>(vget_low_u8(px)), w.0));
                sums[2 * x + 1] = vaddq_u16(sums[2 * x + 1], over(vshll_high_n_u8::<7>(px), w.1));
            }
        }
        for x in 0..W / 16 {
            // SAFETY : une ligne de `carry` compte seize mots ; sortie garantie par l'appelant.
            unsafe {
                let left = carry.as_mut_ptr().add(8 * x);
                // ToPixels : (somme + 16) >> 5, bornée à 255.
                let px = vqrshrn_n_u16::<5>(vaddq_u16(vld1q_u16(left), sums[x]));
                vst1_u8(out.add(y * width + 8 * x), px);
                vst1q_u16(left, sums[W / 16 + x]);
            }
        }
    }
}

/// Seize pixels d'un bloc, à `off` octets de son coin : ceux de sa seule image, ou avec MIX leur moyenne
/// avec ceux de la source, (128 + somme) >> 8, `round` valant ce 128. Les poids font 256 au total : la
/// somme, 65 408 au plus, tient sur 16 bits, et sa moitié haute est l'octet voulu.
///
/// # Safety
/// Seize octets lisibles à `off` octets de chaque adresse.
#[inline]
#[target_feature(enable = "neon")]
unsafe fn pixels<const R: usize, const MIX: bool>(
    own: *const u8,
    at: &[*const u8; R],
    weights: &(uint8x16_t, [uint8x16_t; R]),
    round: uint16x8_t,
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
    let mut sum = add([round; 2], px(own), weights.0);
    for k in 0..R {
        sum = add(sum, px(at[k]), weights.1[k]);
    }
    opaque(vuzp2q_u8(vreinterpretq_u8_u16(sum[0]), vreinterpretq_u8_u16(sum[1])))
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
