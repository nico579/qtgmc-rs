//! NNEDI3 : deviner les lignes qui manquent avec des réseaux de neurones.
//!
//! Une trame n'a qu'une ligne sur deux. Kevin Stone, dit tritical, a montré à des réseaux de
//! neurones des images entières dont il leur cachait une ligne sur deux, jusqu'à ce qu'ils sachent
//! la retrouver. Il en a tiré NNEDI3, et distribué les poids appris. Pour chaque pixel absent :
//!
//! 1. un petit réseau, le trieur, dit s'il est facile, au milieu d'un aplat ou d'un dégradé
//!    (`screen`). Une courbe passée par quatre pixels, deux au-dessus et deux au-dessous, suffit
//!    alors : c'est, sur la cassette, le cas de onze pixels sur douze ;
//! 2. un grand réseau, le prédicteur, devine les autres (`predict`).
//!
//! On suit znedi3 r3.3, de sekrit-twc, celui que havsfunc appelle, jusque dans ses raccourcis et dans
//! l'ordre de ses additions (`arith`) : en virgule flottante, un autre ordre donne un autre dernier
//! chiffre, et parfois un autre pixel. Le détail est dans docs/znedi3-port.md.

mod aligned;
mod arith;
#[cfg(target_arch = "x86_64")]
mod avx2;
mod gpu;
#[cfg(target_arch = "aarch64")]
mod neon;
mod predict;
mod rows;
mod screen;
mod weights;

#[cfg(target_arch = "x86_64")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

use crate::clip::Clip;
use crate::fma::{Fma, HwFma, SoftFma};
use crate::plane::Plane;
use crate::vs;
use predict::Predictor;
use rows::{MARGIN, Rows};
use screen::Screener;

/// Les réglages de znedi3.nnedi3, avec ses valeurs par défaut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// La fenêtre du prédicteur : 8, 16, 32 ou 48 colonnes de six lignes (de 0 à 3), ou 8, 16 ou 32
    /// colonnes de quatre lignes (de 4 à 6).
    pub nsize: usize,
    /// Ses neurones : 16, 32, 64, 128 ou 256 paires (de 0 à 4).
    pub nns: usize,
    /// Un réseau, ou deux dont on prend la moyenne.
    pub qual: usize,
    /// Le trieur : aucun (0), l'ancien (1), ou l'un des trois nouveaux (de 2 à 4), qui retiennent de
    /// moins en moins de pixels faciles.
    pub pscrn: usize,
}

impl Default for Params {
    fn default() -> Self {
        Params { nsize: 6, nns: 1, qual: 1, pscrn: 2 }
    }
}

/// Faut-il confier NNEDI3 à une puce graphique ? Et à laquelle, s'il y en a plusieurs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Graphics {
    #[default]
    No,
    Device(Option<usize>),
}

/// znedi3.nnedi3(c, field = 3 si tff, 2 sinon) : une image par trame. Les plans qu'on ne demande pas
/// passent tels quels. `gpu` : avec la puce graphique de ce rang, tant qu'elle y aide (`gpu::Gpu`).
#[track_caller]
pub fn bob(c: &Clip, tff: bool, planes: &[usize], params: &Params, gpu: Graphics) -> Result<Clip, String> {
    let nnedi3 = Nnedi3::new(params)?;
    let gpu = match gpu {
        Graphics::No => None,
        Graphics::Device(rank) => Some(gpu::Gpu::shared(params, rank)),
    };
    let planes = planes.to_vec();
    Ok(c.per_field(tff, move |_, image, parity| {
        let by_hand =
            || image.map_planes(|i, p| if planes.contains(&i) { nnedi3.bob_plane(p, parity) } else { p.clone() });
        match &gpu {
            Some(gpu) => gpu.bob(image, parity, &planes, by_hand),
            None => by_hand(),
        }
    }))
}

/// Les deux réseaux, lus une fois pour toute la vidéo.
pub struct Nnedi3 {
    screener: Screener,
    predictor: Predictor,
}

impl Nnedi3 {
    pub fn new(p: &Params) -> Result<Nnedi3, String> {
        let check = |ok: bool, what: &str| if ok { Ok(()) } else { Err(format!("nnedi3 : bad {what} value")) };
        check(p.nns <= 4, "nns")?;
        check(p.nsize <= 6, "nsize")?;
        check(p.qual == 1 || p.qual == 2, "qual")?;
        check(p.pscrn <= 4, "prescreen")?;
        Ok(Nnedi3 { screener: Screener::new(p.pscrn), predictor: Predictor::new(p) })
    }

    /// L'image d'une trame : les lignes de parité `parity`, telles qu'elle les a relevées (0 pour celle
    /// du haut), et les autres, devinées.
    pub fn bob_plane(&self, src: &Plane, parity: usize) -> Plane {
        #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
        if kernels::available() {
            // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
            return unsafe { self.bob_plane_fast(src, parity) };
        }
        self.bob_plane_with::<SoftFma>(src, parity)
    }

    /// Avec les noyaux du processeur.
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    #[cfg_attr(target_arch = "x86_64", target_feature(enable = "avx2,fma"))]
    #[cfg_attr(target_arch = "aarch64", target_feature(enable = "neon"))]
    fn bob_plane_fast(&self, src: &Plane, parity: usize) -> Plane {
        self.bob_plane_with::<HwFma>(src, parity)
    }

    /// `HwFma` : avec les noyaux du processeur, et compilé pour lui ; `SoftFma` : sans eux, sur toute
    /// machine. Les octets sont les mêmes.
    #[inline(always)]
    fn bob_plane_with<F: Fma>(&self, src: &Plane, parity: usize) -> Plane {
        let mut rows = Rows::new(src, parity);
        let mut easy = vec![0u8; src.w];
        let mut scratch = self.predictor.scratch();
        let mut image = src.clone();
        let missing = image.data_mut().chunks_exact_mut(src.w).skip(1 - parity).step_by(2);
        for (k, out) in missing.enumerate() {
            let six = rows.around(k);
            let four = [six[1], six[2], six[3], six[4]];
            self.screener.row::<F>(&four, &mut easy);
            // La courbe partout, puis le grand réseau là où elle ne suffit pas.
            cubic_row(&four, out);
            self.predictor.row::<F>(&six, &easy, out, &mut scratch);
        }
        image
    }
}

/// Une courbe cubique par les quatre pixels voisins, qui comptent pour -3, 19, 19 et -3
/// trente-deuxièmes.
#[inline(always)]
fn cubic_row(rows: &[&[f32]; 4], out: &mut [u8]) {
    let [a, b, c, d] = rows.map(|r| &r[MARGIN..][..out.len()]);
    for ((((o, &a), &b), &c), &d) in out.iter_mut().zip(a).zip(b).zip(c).zip(d) {
        // Aucun arrondi ici : ce sont des trente-deuxièmes d'entiers.
        *o = vs::expr_store((19.0 * (b + c) - 3.0 * (a + d)) / 32.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// Une image unie se retrouve telle quelle.
    #[test]
    fn flat_images_stay_flat() {
        for pscrn in 0..=4 {
            let nnedi3 = Nnedi3::new(&Params { nsize: 1, pscrn, ..Params::default() }).unwrap();
            let src = Plane::filled(64, 24, 77);
            for parity in 0..2 {
                assert!(nnedi3.bob_plane(&src, parity) == src, "pscrn {pscrn}, parité {parity}");
            }
        }
    }

    /// Les noyaux du processeur et le code de base donnent les mêmes octets, et laissent les lignes
    /// relevées. Des largeurs qui ne sont pas multiples de quatre éprouvent la fin de ligne du
    /// trieur, qui juge quatre pixels à la fois.
    #[test]
    fn kernels_and_base_agree() {
        let mut draws = Lcg(12345);
        for (w, h) in [(64, 32), (61, 18), (6, 8), (3, 4)] {
            let src = Plane::from_rows(w, h, |y, row| {
                for (x, v) in row.iter_mut().enumerate() {
                    let edge = if (x + 2 * y) % 23 < 11 { 180 } else { 40 };
                    *v = edge + draws.below(32) as u8;
                }
            });
            let mut guessed = 0;
            for (nsize, nns, qual, pscrn) in
                [(1, 1, 1, 2), (0, 0, 2, 1), (3, 2, 1, 0), (6, 4, 2, 4), (4, 0, 1, 3), (5, 3, 2, 2)]
            {
                let params = Params { nsize, nns, qual, pscrn };
                let nnedi3 = Nnedi3::new(&params).unwrap();
                for parity in 0..2 {
                    let image = nnedi3.bob_plane(&src, parity);
                    assert!(image == nnedi3.bob_plane_with::<SoftFma>(&src, parity), "{w}x{h}, {params:?}");
                    assert!((parity..h).step_by(2).all(|y| image.row(y) == src.row(y)));
                    guessed += usize::from(image != src);
                }
            }
            assert!(guessed > 0, "l'image d'essai {w}x{h} doit faire travailler le réseau");
        }
    }
}
