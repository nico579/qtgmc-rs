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
#[cfg(target_feature = "sse2")]
mod avx2;
mod gpu;
#[cfg(target_arch = "aarch64")]
mod neon;
mod predict;
mod rows;
mod screen;
mod weights;

#[cfg(target_feature = "sse2")]
use avx2 as kernels;
#[cfg(target_arch = "aarch64")]
use neon as kernels;

use crate::clip::Clip;
use crate::fma::{Fma, HwFma, SoftFma};
use crate::pixel::{Depth, Pixel, recast, recast_ref};
use crate::plane::{Frame, Plane};
use crate::simd::multiversion;
use crate::vs;
use predict::{Line, Predictor};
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
/// passent tels quels. `gpu` : par la puce graphique de ce rang, quand elle le peut (`gpu::Gpu`). Elle ne
/// connaît que les octets.
#[track_caller]
pub fn bob<P: Pixel>(
    c: &Clip<P>,
    tff: bool,
    planes: &[usize],
    params: &Params,
    gpu: Graphics,
) -> Result<Clip<P>, String> {
    let nnedi3 = Nnedi3::new(params, c.fmt.depth)?;
    let gpu = match gpu {
        Graphics::No => None,
        Graphics::Device(rank) if size_of::<P>() == 1 => Some(gpu::Gpu::shared(params, rank)),
        Graphics::Device(_) => {
            gpu::decline();
            None
        }
    };
    let planes = planes.to_vec();
    Ok(c.per_field(tff, move |_, image, parity| {
        let bobbed = gpu.as_ref().and_then(|gpu| bob_on_chip(gpu, image, parity, &planes));
        bobbed.unwrap_or_else(|| {
            image.map_planes(|i, p| if planes.contains(&i) { nnedi3.bob_plane(p, parity) } else { p.clone() })
        })
    }))
}

/// Par la puce, si les pixels sont des octets : c'est la même image, sous le nom que la puce lui connaît.
fn bob_on_chip<P: Pixel>(gpu: &gpu::Gpu, image: &Frame<P>, parity: usize, planes: &[usize]) -> Option<Frame<P>> {
    recast(gpu.bob(recast_ref(image)?, parity, planes)?)
}

/// Les deux réseaux, lus une fois pour toute la vidéo.
pub struct Nnedi3 {
    screener: Screener,
    predictor: Predictor,
    depth: Depth,
}

impl Nnedi3 {
    pub fn new(p: &Params, depth: Depth) -> Result<Nnedi3, String> {
        let check = |ok: bool, what: &str| if ok { Ok(()) } else { Err(format!("nnedi3 : bad {what} value")) };
        check(p.nns <= 4, "nns")?;
        check(p.nsize <= 6, "nsize")?;
        check(p.qual == 1 || p.qual == 2, "qual")?;
        check(p.pscrn <= 4, "prescreen")?;
        Ok(Nnedi3 { screener: Screener::new(p.pscrn, depth), predictor: Predictor::new(p, depth), depth })
    }

    /// L'image d'une trame : les lignes de parité `parity`, telles qu'elle les a relevées (0 pour celle
    /// du haut), et les autres, devinées.
    pub fn bob_plane<P: Pixel>(&self, src: &Plane<P>, parity: usize) -> Plane<P> {
        self.bob_plane_with(src, parity, |rows, line| self.guess(rows, line))
    }

    /// De même, `guess` devinant chaque ligne.
    fn bob_plane_with<P: Pixel>(
        &self,
        src: &Plane<P>,
        parity: usize,
        guess: impl Fn(&[&[f32]; 6], &mut Line),
    ) -> Plane<P> {
        let mut rows = Rows::new(src, parity);
        let mut line = self.predictor.line(src.w);
        let mut image = src.clone();
        let missing = image.data_mut().chunks_exact_mut(src.w).skip(1 - parity).step_by(2);
        for (k, out) in missing.enumerate() {
            guess(&rows.around(k), &mut line);
            store_row(&line.values, out, self.depth);
        }
        image
    }

    /// Une ligne absente, d'après les six qui l'entourent.
    ///
    /// Que les pixels aient un octet ou deux, tout s'y calcule sur des nombres à virgule. Ces trois fonctions
    /// ne se compilent donc qu'une fois, et ici : générique, `guess_fast` ne le serait que dans le programme
    /// qui l'emploie, loin des petites fonctions qu'elle incorpore, et y perdait 20 à 40 % de sa vitesse.
    fn guess(&self, rows: &[&[f32]; 6], line: &mut Line) {
        #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
        if kernels::available() {
            // SAFETY : les instructions voulues sont présentes, on vient de le vérifier.
            return unsafe { self.guess_fast(rows, line) };
        }
        self.guess_with::<SoftFma>(rows, line);
    }

    /// Avec les noyaux du processeur.
    #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
    #[cfg_attr(target_feature = "sse2", target_feature(enable = "avx2,fma"))]
    #[cfg_attr(target_arch = "aarch64", target_feature(enable = "neon"))]
    fn guess_fast(&self, rows: &[&[f32]; 6], line: &mut Line) {
        self.guess_with::<HwFma>(rows, line);
    }

    /// `HwFma` : avec les noyaux du processeur, et compilé pour lui ; `SoftFma` : sans eux, sur toute
    /// machine. Les nombres sont les mêmes.
    #[inline(always)]
    fn guess_with<F: Fma>(&self, rows: &[&[f32]; 6], line: &mut Line) {
        let four = [rows[1], rows[2], rows[3], rows[4]];
        self.screener.row::<F>(&four, &mut line.easy);
        // La courbe partout, puis le grand réseau là où elle ne suffit pas.
        cubic_row(&four, &mut line.values);
        self.predictor.row::<F>(rows, line);
    }
}

/// Une courbe cubique par les quatre pixels voisins, qui comptent pour -3, 19, 19 et -3
/// trente-deuxièmes.
#[inline(always)]
fn cubic_row(rows: &[&[f32]; 4], out: &mut [f32]) {
    let [a, b, c, d] = rows.map(|r| &r[MARGIN..][..out.len()]);
    for ((((o, &a), &b), &c), &d) in out.iter_mut().zip(a).zip(b).zip(c).zip(d) {
        // Aucun arrondi ici : ce sont des trente-deuxièmes d'entiers.
        *o = (19.0 * (b + c) - 3.0 * (a + d)) / 32.0;
    }
}

multiversion! {
    /// Les pixels les plus proches de ces nombres.
    ///
    /// La courbe et le réseau peuvent dépasser le blanc, et on les y ramène. znedi3 ne le fait que pour 8
    /// et 16 bits : entre les deux, il laisse sortir des valeurs qui n'existent pas, 1 141 par exemple pour
    /// un blanc de 1 023.
    fn store_row<P: Pixel>(line: &[f32], out: &mut [P], depth: Depth) {
        for (o, &v) in out.iter_mut().zip(line) {
            *o = vs::expr_store(v, depth);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// Une image unie se retrouve telle quelle.
    #[test]
    fn flat_images_stay_flat() {
        flat_images_stay_flat_on(8, 77u8);
        flat_images_stay_flat_on(10, 1023u16);
        flat_images_stay_flat_on(16, 34_567u16);
    }

    fn flat_images_stay_flat_on<P: Pixel>(bits: u32, value: P) {
        for pscrn in 0..=4 {
            let params = Params { nsize: 1, pscrn, ..Params::default() };
            let nnedi3 = Nnedi3::new(&params, Depth::new(bits).unwrap()).unwrap();
            let src = Plane::filled(64, 24, value);
            for parity in 0..2 {
                assert!(nnedi3.bob_plane(&src, parity) == src, "pscrn {pscrn}, parité {parity}, {bits} bits");
            }
        }
    }

    /// Des bandes noires et blanches : la courbe et le réseau dépassent le blanc, et s'y arrêtent.
    #[test]
    fn nothing_is_whiter_than_white() {
        for bits in 9..=16 {
            let depth = Depth::new(bits).unwrap();
            let white = depth.peak() as u16;
            let src = Plane::from_rows(40, 40, |y, row| row.fill(if y / 4 % 2 == 0 { white } else { 0 }));
            for pscrn in [0, 2] {
                let nnedi3 = Nnedi3::new(&Params { nsize: 1, pscrn, ..Params::default() }, depth).unwrap();
                assert_eq!(nnedi3.bob_plane(&src, 0).data.iter().max(), Some(&white), "pscrn {pscrn}, {bits} bits");
            }
        }
    }

    /// Les noyaux du processeur et le code de base donnent les mêmes octets, et laissent les lignes
    /// relevées. Des largeurs qui ne sont pas multiples de quatre éprouvent la fin de ligne du
    /// trieur, qui juge quatre pixels à la fois.
    #[test]
    fn kernels_and_base_agree() {
        kernels_and_base_agree_on::<u8>(8);
        kernels_and_base_agree_on::<u16>(10);
        kernels_and_base_agree_on::<u16>(16);
    }

    fn kernels_and_base_agree_on<P: Pixel>(bits: u32) {
        let depth = Depth::new(bits).unwrap();
        let mut draws = Lcg(12345);
        for (w, h) in [(64, 32), (61, 18), (6, 8), (3, 4)] {
            let src = Plane::from_rows(w, h, |y, row| {
                for (x, v) in row.iter_mut().enumerate() {
                    let edge = if (x + 2 * y) % 23 < 11 { depth.scale(180) } else { depth.scale(40) };
                    *v = P::new(edge + draws.below(depth.scale(32) as u64) as i32);
                }
            });
            let mut guessed = 0;
            for (nsize, nns, qual, pscrn) in
                [(1, 1, 1, 2), (0, 0, 2, 1), (3, 2, 1, 0), (6, 4, 2, 4), (4, 0, 1, 3), (5, 3, 2, 2)]
            {
                let params = Params { nsize, nns, qual, pscrn };
                let nnedi3 = Nnedi3::new(&params, depth).unwrap();
                for parity in 0..2 {
                    let image = nnedi3.bob_plane(&src, parity);
                    let by_base = |rows: &[&[f32]; 6], line: &mut Line| nnedi3.guess_with::<SoftFma>(rows, line);
                    let base = nnedi3.bob_plane_with(&src, parity, by_base);
                    assert!(image == base, "{w}x{h}, {params:?}, {bits} bits");
                    assert!((parity..h).step_by(2).all(|y| image.row(y) == src.row(y)));
                    guessed += usize::from(image != src);
                }
            }
            assert!(guessed > 0, "l'image d'essai {w}x{h} doit faire travailler le réseau");
        }
    }
}
