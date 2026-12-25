//! Combien deux blocs diffèrent.
//!
//! La recherche du mouvement pose la question des dizaines de millions de fois par seconde de vidéo.
//! La réponse est leur SAD (*sum of absolute differences*) : l'écart de chaque pixel avec celui d'en
//! face, sans son signe, et la somme de ces écarts. À zéro, les deux blocs sont les mêmes.
//!
//! Un processeur sait faire la SAD de seize pixels en une instruction ou deux. Tout le reste est donc
//! fait pour ne rien ajouter à celles-là. Le bloc source est recopié d'un seul tenant, une fois pour
//! tous ses essais ; la fonction est choisie d'après la taille des blocs, une fois pour toute la
//! recherche ([`SadKernel`]) ; et l'on vérifie d'un coup que l'autre bloc est bien dans son plan.
//!
//! Deux autres mesures servent au réglage `dct` (voir `search::measure::dct`) : la SATD, qui compare
//! les ondes dont les blocs sont faits, et la somme des pixels d'un bloc, sa lumière.

#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "x86_64")]
mod x86;
#[cfg(target_arch = "aarch64")]
use neon as kernels;
#[cfg(target_arch = "x86_64")]
use x86 as kernels;

/// La SAD de seize octets, que la recherche par rangées ajoute à ses propres sommes.
#[cfg(target_arch = "aarch64")]
pub(super) use neon::add_sad;

use super::planes::Patch;

/// La SAD des blocs d'une taille donnée.
#[derive(Clone, Copy)]
pub(super) struct SadKernel {
    /// La fonction de cette taille, si elle en a une à elle.
    fixed: Option<SadFn>,
    pub(super) w: usize,
    pub(super) h: usize,
}

/// Le bloc source, d'un seul tenant, puis l'autre et l'écart de deux de ses lignes : trois arguments,
/// qui passent tous dans des registres.
type SadFn = unsafe fn(*const u8, *const u8, usize) -> i64;

impl SadKernel {
    /// Pour des blocs de `h` lignes de `w` octets.
    pub(super) fn new(w: usize, h: usize) -> SadKernel {
        #[cfg(target_arch = "x86_64")]
        if let fixed @ Some(_) = x86::avx2(w, h) {
            return SadKernel { fixed, w, h };
        }
        SadKernel::base(w, h)
    }

    /// Sans rien demander de plus que le socle du processeur.
    fn base(w: usize, h: usize) -> SadKernel {
        // Les blocs carrés, qui sont aussi leur chroma entrelacée en 4:2:2 ; et cette chroma en 4:2:0
        // et en 4:4:4, deux fois plus large que haute.
        let fixed: Option<SadFn> = match (w, h) {
            (4, 4) => Some(sad_fixed::<4, 4>),
            (8, 4) => Some(sad_fixed::<8, 4>),
            (8, 8) => Some(sad_fixed::<8, 8>),
            (16, 8) => Some(sad_fixed::<16, 8>),
            (16, 16) => Some(sad_fixed::<16, 16>),
            (32, 16) => Some(sad_fixed::<32, 16>),
            (32, 32) => Some(sad_fixed::<32, 32>),
            (64, 32) => Some(sad_fixed::<64, 32>),
            (64, 64) => Some(sad_fixed::<64, 64>),
            (128, 64) => Some(sad_fixed::<128, 64>),
            (128, 128) => Some(sad_fixed::<128, 128>),
            _ => None,
        };
        SadKernel { fixed, w, h }
    }

    /// La SAD de `block`, recopié d'un seul tenant, et du bloc `there`.
    #[inline(always)]
    pub(super) fn sad(&self, block: &[u8], there: Patch) -> i64 {
        assert!(block.len() >= self.w * self.h);
        let (here, pitch) = (block.as_ptr(), there.pitch);
        let there = there.address((self.w, self.h));
        // SAFETY : on vient de vérifier les deux blocs.
        unsafe {
            match self.fixed {
                Some(sad) => sad(here, there, pitch),
                None => sad_any(here, there, pitch, self.w, self.h),
            }
        }
    }
}

/// La SAD d'une taille connue à la compilation : le choix d'après la taille disparaît, il ne reste que
/// le calcul.
///
/// # Safety
/// Celle de `sad_any`.
#[inline(never)]
unsafe fn sad_fixed<const W: usize, const H: usize>(here: *const u8, there: *const u8, pitch: usize) -> i64 {
    // SAFETY : garanti par l'appelant.
    unsafe { kernels::sad(here, there, pitch, W, H) }
}

/// La SAD d'une taille quelconque. Elle reste hors de la boucle de recherche, dont elle occuperait la
/// pile et les registres sans presque jamais servir.
///
/// # Safety
/// `here` donne h lignes de w octets, d'un seul tenant, et `there` h lignes de w octets qui se suivent
/// tous les `pitch`.
#[inline(never)]
unsafe fn sad_any(here: *const u8, there: *const u8, pitch: usize, w: usize, h: usize) -> i64 {
    // SAFETY : garanti par l'appelant.
    unsafe { kernels::sad(here, there, pitch, w, h) }
}

/// Le calcul lui-même, pour les autres processeurs et pour les tailles que les noyaux ne traitent pas.
mod scalar {
    /// # Safety
    /// Celle de `sad_any`.
    pub(super) unsafe fn sad(here: *const u8, there: *const u8, pitch: usize, w: usize, h: usize) -> i64 {
        let line = |y: usize| {
            // SAFETY : la ligne y est dans les deux blocs, garantis par l'appelant.
            let (a, b) = unsafe {
                (std::slice::from_raw_parts(here.add(y * w), w), std::slice::from_raw_parts(there.add(y * pitch), w))
            };
            a.iter().zip(b).map(|(&a, &b)| i64::from(a.abs_diff(b))).sum::<i64>()
        };
        (0..h).map(line).sum()
    }
}
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
use scalar as kernels;

/// La lumière d'un bloc carré de `blk` pixels : leur somme (LUMA).
pub(super) fn luma(block: Patch, blk: usize) -> i32 {
    block.lines((blk, blk)).flatten().map(|&v| i32::from(v)).sum()
}

/// La SATD de deux blocs carrés de `blk` pixels, le premier d'un seul tenant : dans chaque carré de
/// quatre pixels de côté, la somme des valeurs absolues de la transformée de Hadamard des écarts,
/// divisée par deux.
///
/// MVTools l'a reprise de x264. La division tombe toujours juste, car |u + v| + |u - v| vaut deux fois
/// le plus grand des deux : peu importe donc à quel moment on la fait.
#[inline]
pub(super) fn satd(block: &[u8], there: Patch, blk: usize) -> i64 {
    #[cfg(target_arch = "x86_64")]
    if blk == 4 || blk.is_multiple_of(8) {
        return x86::satd(block, there, blk);
    }
    satd_base(block, there, blk)
}

fn satd_base(block: &[u8], there: Patch, blk: usize) -> i64 {
    let here = Patch::packed(block, blk);
    let mut total = 0;
    for by in (0..blk).step_by(4) {
        for bx in (0..blk).step_by(4) {
            let pixel = |from: Patch, y: usize, x: usize| {
                i32::from(from.plane[from.start + (by + y) * from.pitch + bx + x])
            };
            let rows: [[i32; 4]; 4] = std::array::from_fn(|y| {
                hadamard(std::array::from_fn(|x| pixel(here, y, x) - pixel(there, y, x)))
            });
            let columns = (0..4).map(|x| hadamard(rows.map(|row| row[x])));
            total += i64::from(columns.flatten().map(i32::abs).sum::<i32>() / 2);
        }
    }
    total
}

/// Les quatre ondes de Hadamard : la somme de quatre écarts, et trois façons d'en retrancher deux des
/// deux autres.
fn hadamard([a, b, c, d]: [i32; 4]) -> [i32; 4] {
    [a + b + c + d, a - b + c - d, a + b - c - d, a - b - c + d]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// Un bloc d'un seul tenant, et un autre posé dans un plan à peine assez grand pour lui : une
    /// lecture de trop se verrait à la vérification des bornes.
    fn draw(rng: &mut Lcg, w: usize, h: usize) -> (Vec<u8>, Vec<u8>, usize, usize) {
        let (start, pitch) = (rng.below(50) as usize, w + rng.below(40) as usize);
        let mut bytes = |n: usize| (0..n).map(|_| rng.byte()).collect::<Vec<u8>>();
        (bytes(w * h), bytes(start + (h - 1) * pitch + w), start, pitch)
    }

    /// Toutes les tailles, celles qui ont leur fonction et quelques autres, avec le socle du
    /// processeur et avec ce qu'il a de mieux.
    #[test]
    fn sad_kernels_match_the_base() {
        let mut rng = Lcg(7);
        let square = [2, 4, 8, 16, 32, 64, 128, 48, 12].map(|n| (n, n));
        let others = [(2, 4), (4, 8), (8, 4), (8, 16), (16, 8), (16, 32), (32, 16), (32, 64), (64, 32), (64, 128)];
        for (w, h) in square.into_iter().chain(others).chain([(128, 64), (6, 3), (8, 3), (2, 6), (4, 2)]) {
            for _ in 0..20 {
                let (block, plane, start, pitch) = draw(&mut rng, w, h);
                let there = Patch { plane: &plane, start, pitch };
                // SAFETY : les deux blocs ont été faits à la taille w x h.
                let want = unsafe { scalar::sad(block.as_ptr(), there.address((w, h)), pitch, w, h) };
                assert_eq!(SadKernel::base(w, h).sad(&block, there), want, "{w}x{h}, socle");
                assert_eq!(SadKernel::new(w, h).sad(&block, there), want, "{w}x{h}, au mieux");
            }
        }
    }

    /// Un bloc hors du plan se refuse, même quand son début, négatif, devient immense.
    #[test]
    fn a_block_outside_the_plane_is_refused() {
        let (block, plane) = (vec![0u8; 16], vec![0u8; 64]);
        let sad = |start: usize| {
            std::panic::catch_unwind(|| SadKernel::new(4, 4).sad(&block, Patch { plane: &plane, start, pitch: 8 }))
        };
        assert!(sad(36).is_ok());
        assert!(sad(37).is_err());
        assert!(sad(0usize.wrapping_sub(20)).is_err());
    }

    /// La SATD suit sa définition, la moitié de la somme des |H·D·Hᵀ| (H, la matrice de Hadamard
    /// d'ordre 4), sur des blocs quelconques, et sur les écarts extrêmes (0 contre 255), qui éprouvent
    /// les entiers de 16 bits.
    #[test]
    fn satd_matches_its_definition() {
        const H: [[i32; 4]; 4] = [[1, 1, 1, 1], [1, -1, 1, -1], [1, 1, -1, -1], [1, -1, -1, 1]];
        let mut rng = Lcg(19);
        for (blk, extreme) in [4, 8, 16, 32].iter().flat_map(|&blk| [(blk, false), (blk, true)]) {
            let (mut block, mut plane, start, pitch) = draw(&mut rng, blk, blk);
            if extreme {
                block.iter_mut().chain(&mut plane).for_each(|v| *v = if *v < 128 { 0 } else { 255 });
            }
            let wave = |by: usize, bx: usize, u: usize, v: usize| -> i32 {
                let at = |y: usize, x: usize| ((by + y) * blk + bx + x, start + (by + y) * pitch + bx + x);
                let gap = |y: usize, x: usize| i32::from(block[at(y, x).0]) - i32::from(plane[at(y, x).1]);
                (0..16).map(|i| H[u][i / 4] * gap(i / 4, i % 4) * H[v][i % 4]).sum()
            };
            let square = |by: usize, bx: usize| (0..16).map(|i| wave(by, bx, i / 4, i % 4).abs()).sum::<i32>() / 2;
            let squares = (0..blk).step_by(4).flat_map(|by| (0..blk).step_by(4).map(move |bx| (by, bx)));
            let want: i64 = squares.map(|(by, bx)| i64::from(square(by, bx))).sum();
            let there = Patch { plane: &plane, start, pitch };
            assert_eq!(satd_base(&block, there, blk), want, "{blk}x{blk}, extrême {extreme}");
            assert_eq!(satd(&block, there, blk), want, "{blk}x{blk}, extrême {extreme}");
        }
    }
}
