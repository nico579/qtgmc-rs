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
#[cfg(target_feature = "sse2")]
mod x86;
#[cfg(target_arch = "aarch64")]
use neon as kernels;
#[cfg(target_feature = "sse2")]
use x86 as kernels;

/// La SAD de seize octets, que la recherche par rangées ajoute à ses propres sommes.
#[cfg(target_arch = "aarch64")]
pub(super) use neon::add_sad;

use super::planes::Patch;
use crate::pixel::Pixel;
#[cfg(target_feature = "sse2")]
use crate::pixel::recast;

/// La SAD des blocs d'une taille donnée.
#[derive(Clone, Copy)]
pub(super) struct SadKernel<P = u8> {
    /// La fonction de cette taille, si elle en a une à elle.
    fixed: Option<SadFn<P>>,
    pub(super) w: usize,
    pub(super) h: usize,
}

/// Le bloc source, d'un seul tenant, puis l'autre et l'écart de deux de ses lignes : trois arguments,
/// qui passent tous dans des registres.
type SadFn<P = u8> = unsafe fn(*const P, *const P, usize) -> i64;

impl<P: Pixel> SadKernel<P> {
    /// Pour des blocs de `h` lignes de `w` pixels.
    pub(super) fn new(w: usize, h: usize) -> Self {
        #[cfg(target_feature = "sse2")]
        {
            let fixed = if size_of::<P>() == 1 {
                x86::avx2(w, h).and_then(recast)
            } else {
                x86::avx2_words(w, h).and_then(recast)
            };
            if fixed.is_some() {
                return SadKernel { fixed, w, h };
            }
        }
        SadKernel::base(w, h)
    }

    /// Sans rien demander de plus que le socle du processeur.
    fn base(w: usize, h: usize) -> Self {
        // Les blocs carrés, qui sont aussi leur chroma entrelacée en 4:2:2 ; et cette chroma en 4:2:0
        // et en 4:4:4, deux fois plus large que haute.
        let fixed: Option<SadFn<P>> = match (w, h) {
            (4, 4) => Some(sad_fixed::<P, 4, 4>),
            (8, 4) => Some(sad_fixed::<P, 8, 4>),
            (8, 8) => Some(sad_fixed::<P, 8, 8>),
            (16, 8) => Some(sad_fixed::<P, 16, 8>),
            (16, 16) => Some(sad_fixed::<P, 16, 16>),
            (32, 16) => Some(sad_fixed::<P, 32, 16>),
            (32, 32) => Some(sad_fixed::<P, 32, 32>),
            (64, 32) => Some(sad_fixed::<P, 64, 32>),
            (64, 64) => Some(sad_fixed::<P, 64, 64>),
            (128, 64) => Some(sad_fixed::<P, 128, 64>),
            (128, 128) => Some(sad_fixed::<P, 128, 128>),
            _ => None,
        };
        SadKernel { fixed, w, h }
    }

    /// La SAD de `block`, recopié d'un seul tenant, et du bloc `there`.
    #[inline(always)]
    pub(super) fn sad(&self, block: &[P], there: Patch<P>) -> i64 {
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
unsafe fn sad_fixed<P: Pixel, const W: usize, const H: usize>(
    here: *const P,
    there: *const P,
    pitch: usize,
) -> i64 {
    // SAFETY : garanti par l'appelant.
    unsafe { sad(here, there, pitch, W, H) }
}

/// La SAD d'une taille quelconque. Elle reste hors de la boucle de recherche, dont elle occuperait la
/// pile et les registres sans presque jamais servir.
///
/// # Safety
/// `here` donne h lignes de w pixels, d'un seul tenant, et `there` h lignes de w pixels qui se suivent
/// tous les `pitch`.
#[inline(never)]
unsafe fn sad_any<P: Pixel>(here: *const P, there: *const P, pitch: usize, w: usize, h: usize) -> i64 {
    // SAFETY : garanti par l'appelant.
    unsafe { sad(here, there, pitch, w, h) }
}

/// L'une ou l'autre, par le noyau du processeur pour des octets.
///
/// # Safety
/// Celle de `sad_any`.
#[inline(always)]
unsafe fn sad<P: Pixel>(here: *const P, there: *const P, pitch: usize, w: usize, h: usize) -> i64 {
    // SAFETY : garanti par l'appelant ; un pixel d'un octet est un `u8`.
    unsafe {
        if size_of::<P>() == 1 {
            kernels::sad(here.cast(), there.cast(), pitch, w, h)
        } else {
            scalar::sad(here, there, pitch, w, h)
        }
    }
}

/// Le calcul lui-même, pour les autres processeurs et pour les tailles que les noyaux ne traitent pas.
mod scalar {
    use crate::pixel::Pixel;

    /// # Safety
    /// Celle de `sad_any`.
    #[inline(always)]
    pub(super) unsafe fn sad<P: Pixel>(
        here: *const P,
        there: *const P,
        pitch: usize,
        w: usize,
        h: usize,
    ) -> i64 {
        let line = |y: usize| {
            // SAFETY : la ligne y est dans les deux blocs, garantis par l'appelant.
            let (a, b) = unsafe {
                (std::slice::from_raw_parts(here.add(y * w), w), std::slice::from_raw_parts(there.add(y * pitch), w))
            };
            i64::from(a.iter().zip(b).map(|(&a, &b)| (a.int() - b.int()).abs()).sum::<i32>())
        };
        (0..h).map(line).sum()
    }
}
#[cfg(not(any(target_feature = "sse2", target_arch = "aarch64")))]
use scalar as kernels;

/// La lumière d'un bloc carré de `blk` pixels : leur somme (LUMA).
pub(super) fn luma<P: Pixel>(block: Patch<P>, blk: usize) -> i32 {
    block.lines((blk, blk)).flatten().map(|v| v.int()).sum()
}

/// La SATD de deux blocs carrés de `blk` pixels, le premier d'un seul tenant : dans chaque carré de
/// quatre pixels de côté, la somme des valeurs absolues de la transformée de Hadamard des écarts,
/// divisée par deux.
///
/// MVTools l'a reprise de x264. La division tombe toujours juste, car |u + v| + |u - v| vaut deux fois
/// le plus grand des deux : peu importe donc à quel moment on la fait.
#[inline]
pub(super) fn satd<P: Pixel>(block: &[P], there: Patch<P>, blk: usize) -> i64 {
    #[cfg(target_feature = "sse2")]
    if let (Some([block]), Some(there)) = (P::bytes([block]), there.bytes())
        && (blk == 4 || blk.is_multiple_of(8))
    {
        return x86::satd(block, there, blk);
    }
    satd_base(block, there, blk)
}

fn satd_base<P: Pixel>(block: &[P], there: Patch<P>, blk: usize) -> i64 {
    let here = Patch::packed(block, blk);
    let mut total = 0;
    for by in (0..blk).step_by(4) {
        for bx in (0..blk).step_by(4) {
            let pixel = |from: Patch<P>, y: usize, x: usize| {
                from.plane[from.start + (by + y) * from.pitch + bx + x].int()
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
    use crate::pixel::Depth;
    use crate::test_util::Lcg;

    /// Un bloc d'un seul tenant, et un autre posé dans un plan à peine assez grand pour lui : une
    /// lecture de trop se verrait à la vérification des bornes.
    fn draw<P: Pixel>(rng: &mut Lcg, w: usize, h: usize, depth: Depth) -> (Vec<P>, Vec<P>, usize, usize) {
        let (start, pitch) = (rng.below(50) as usize, w + rng.below(40) as usize);
        let mut pixels = |n: usize| (0..n).map(|_| P::new(rng.bits(depth.bits()))).collect::<Vec<P>>();
        (pixels(w * h), pixels(start + (h - 1) * pitch + w), start, pitch)
    }

    /// Toutes les tailles, celles qui ont leur fonction et quelques autres, avec le socle du
    /// processeur et avec ce qu'il a de mieux.
    #[test]
    fn sad_kernels_match_the_base() {
        sad_kernels_match_the_base_on::<u8>(8);
        sad_kernels_match_the_base_on::<u16>(16);
    }

    fn sad_kernels_match_the_base_on<P: Pixel>(bits: u32) {
        let (mut rng, depth) = (Lcg(7), Depth::new(bits).unwrap());
        let square = [2, 4, 8, 16, 32, 64, 128, 48, 12].map(|n| (n, n));
        let others = [(2, 4), (4, 8), (8, 4), (8, 16), (16, 8), (16, 32), (32, 16), (32, 64), (64, 32), (64, 128)];
        for (w, h) in square.into_iter().chain(others).chain([(128, 64), (6, 3), (8, 3), (2, 6), (4, 2)]) {
            for _ in 0..20 {
                let (block, plane, start, pitch) = draw::<P>(&mut rng, w, h, depth);
                let there = Patch { plane: &plane, start, pitch };
                let gap = |i: usize| block[i].int().abs_diff(plane[start + i / w * pitch + i % w].int());
                let want: i64 = (0..w * h).map(|i| i64::from(gap(i))).sum();
                assert_eq!(SadKernel::base(w, h).sad(&block, there), want, "{w}x{h}, {bits} bits, socle");
                assert_eq!(SadKernel::new(w, h).sad(&block, there), want, "{w}x{h}, {bits} bits, au mieux");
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
    /// d'ordre 4), sur des blocs quelconques, et sur les écarts extrêmes (noir contre blanc), qui
    /// éprouvent les entiers où on la calcule.
    #[test]
    fn satd_matches_its_definition() {
        satd_matches_its_definition_on::<u8>(8);
        satd_matches_its_definition_on::<u16>(16);
    }

    fn satd_matches_its_definition_on<P: Pixel>(bits: u32) {
        const H: [[i32; 4]; 4] = [[1, 1, 1, 1], [1, -1, 1, -1], [1, 1, -1, -1], [1, -1, -1, 1]];
        let (mut rng, depth) = (Lcg(19), Depth::new(bits).unwrap());
        for (blk, extreme) in [4, 8, 16, 32].iter().flat_map(|&blk| [(blk, false), (blk, true)]) {
            let (mut block, mut plane, start, pitch) = draw::<P>(&mut rng, blk, blk, depth);
            if extreme {
                let to_the_end = |v: P| P::new(if v.int() < depth.neutral() { 0 } else { depth.peak() });
                block.iter_mut().chain(&mut plane).for_each(|v| *v = to_the_end(*v));
            }
            let wave = |by: usize, bx: usize, u: usize, v: usize| -> i32 {
                let at = |y: usize, x: usize| ((by + y) * blk + bx + x, start + (by + y) * pitch + bx + x);
                let gap = |y: usize, x: usize| block[at(y, x).0].int() - plane[at(y, x).1].int();
                (0..16).map(|i| H[u][i / 4] * gap(i / 4, i % 4) * H[v][i % 4]).sum()
            };
            let square = |by: usize, bx: usize| (0..16).map(|i| wave(by, bx, i / 4, i % 4).abs()).sum::<i32>() / 2;
            let squares = (0..blk).step_by(4).flat_map(|by| (0..blk).step_by(4).map(move |bx| (by, bx)));
            let want: i64 = squares.map(|(by, bx)| i64::from(square(by, bx))).sum();
            let there = Patch { plane: &plane, start, pitch };
            assert_eq!(satd_base(&block, there, blk), want, "{blk}x{blk}, {bits} bits, extrême {extreme}");
            assert_eq!(satd(&block, there, blk), want, "{blk}x{blk}, {bits} bits, extrême {extreme}");
        }
    }
}
