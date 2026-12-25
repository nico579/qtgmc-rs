//! La SAD en NEON, pour les processeurs ARM.
//!
//! Un registre y tient seize octets, moitié moins qu'en AVX2, mais les cœurs d'Apple exécutent quatre
//! de ces instructions par cycle. La SAD de seize octets en demande deux, et c'est ce compte qui la
//! limite, non la lecture de la mémoire.

use super::scalar;
use std::arch::aarch64::*;

/// `acc` et la SAD de seize octets, en quatre sommes partielles : les écarts sans leur signe, que
/// `udot` multiplie par un et ajoute quatre à quatre. Tout Mac à puce Apple a cette instruction, et
/// Rust le sait dès la compilation. Les processeurs ARM qui ne l'ont pas ajoutent les octets deux à
/// deux, puis les mots.
#[inline(always)]
pub(in crate::mvtools) unsafe fn add_sad(acc: uint32x4_t, a: uint8x16_t, b: uint8x16_t) -> uint32x4_t {
    // SAFETY : NEON fait partie du socle aarch64, et dotprod de celui pour lequel on compile, sans quoi
    // la seconde version est prise.
    unsafe {
        let gaps = vabdq_u8(a, b);
        #[cfg(target_feature = "dotprod")]
        return vdotq_u32(acc, gaps, vdupq_n_u8(1));
        #[cfg(not(target_feature = "dotprod"))]
        return vpadalq_u16(acc, vpaddlq_u8(gaps));
    }
}

/// La SAD de h lignes de w octets. Quand les lignes sont courtes, on en réunit plusieurs dans un
/// registre.
///
/// # Safety
/// Celle de `sad_any`.
#[inline(always)]
pub(super) unsafe fn sad(here: *const u8, there: *const u8, pitch: usize, w: usize, h: usize) -> i64 {
    // SAFETY : garanti par l'appelant ; NEON fait partie du socle aarch64.
    unsafe {
        match w {
            2 if matches!(h, 2 | 4) => {
                let all = |p: *const u8, pitch: usize| {
                    let line = |y: usize| u64::from(p.add(y * pitch).cast::<u16>().read_unaligned()) << (16 * y);
                    vcreate_u8((0..h).map(line).fold(0, |all, line| all | line))
                };
                i64::from(vaddlv_u8(vabd_u8(all(here, w), all(there, pitch))))
            }
            4 if h.is_multiple_of(4) => {
                let four = |p: *const u8, pitch: usize| {
                    let line = |y: usize| p.add(y * pitch).cast::<u32>().read_unaligned();
                    vreinterpretq_u8_u32(vld1q_u32([line(0), line(1), line(2), line(3)].as_ptr()))
                };
                let mut sums = vdupq_n_u32(0);
                for y in (0..h).step_by(4) {
                    sums = add_sad(sums, four(here.add(y * w), w), four(there.add(y * pitch), pitch));
                }
                i64::from(vaddvq_u32(sums))
            }
            8 => {
                // `uabal` ajoute d'un coup les huit écarts à huit mots de 16 bits, qui tiennent 257
                // lignes.
                debug_assert!(h <= 257);
                let mut sums = vdupq_n_u16(0);
                for y in 0..h {
                    sums = vabal_u8(sums, vld1_u8(here.add(y * w)), vld1_u8(there.add(y * pitch)));
                }
                i64::from(vaddlvq_u16(sums))
            }
            _ if w.is_multiple_of(16) => {
                // Les lignes paires s'ajoutent d'un côté, les impaires de l'autre : aucune n'attend
                // celle qui la précède.
                let mut sums = [vdupq_n_u32(0); 2];
                for y in 0..h {
                    let (here, there) = (here.add(y * w), there.add(y * pitch));
                    for x in (0..w).step_by(16) {
                        sums[y % 2] = add_sad(sums[y % 2], vld1q_u8(here.add(x)), vld1q_u8(there.add(x)));
                    }
                }
                i64::from(vaddvq_u32(vaddq_u32(sums[0], sums[1])))
            }
            _ => scalar::sad(here, there, pitch, w, h),
        }
    }
}
