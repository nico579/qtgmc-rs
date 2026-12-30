//! EEDI3 : deviner les lignes qui manquent en suivant les contours.
//!
//! Un trait oblique passe plus à gauche sur une ligne que sur la suivante. Entre les deux, le bon
//! pixel n'est donc pas la moyenne des deux qui sont à sa verticale, mais celle de deux pixels
//! décalés, l'un d'un côté, l'autre de l'autre. EEDI3 (« enhanced edge directed interpolation »), de
//! Kevin Stone, dit tritical, cherche ce décalage. Pour chaque ligne absente :
//!
//! 1. il choisit la direction de tous ses pixels, d'un bout à l'autre (`path`) ;
//! 2. chaque pixel se devine le long de la sienne (`follow`) ;
//! 3. quand toutes les lignes sont faites, il se méfie des directions que leurs voisines démentent
//!    (`check`).
//!
//! On suit EEDI3m r8, le portage pour VapourSynth de HolyWu, dans sa version AVX2, qui ne rend pas
//! tout à fait les images de sa version C (docs/eedi3-port.md).

mod check;
#[cfg(target_arch = "aarch64")]
mod neon;
mod path;

use crate::clip::Clip;
use crate::fma::{BaseFma, Fma};
use crate::pixel::{Depth, Pixel};
use crate::plane::{Plane, folded, mirrored};
use crate::pool::filled;
use path::Scratch;

/// Les réglages d'eedi3m.EEDI3 que QTGMC emploie, avec les valeurs par défaut du greffon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// La plus longue direction, en pixels.
    pub mdis: i64,
    /// Ce que coûte à une direction de relier deux voisinages qui diffèrent, puis de pencher ; et ce
    /// que coûte un changement de direction d'un pixel au suivant.
    pub alpha: f32,
    pub beta: f32,
    pub gamma: f32,
    /// Un voisinage a 2·nrad + 1 pixels de large.
    pub nrad: i64,
    /// La vérification : aucune (0), ou de plus en plus sévère (de 1 à 3).
    pub vcheck: i64,
}

impl Default for Params {
    fn default() -> Self {
        Params { mdis: 20, alpha: 0.2, beta: 0.25, gamma: 20.0, nrad: 2, vcheck: 2 }
    }
}

/// eedi3m.EEDI3(c, field = 3 si tff, 2 sinon) : une image par trame. Les plans qu'on ne demande pas
/// passent tels quels.
///
/// `guide` est l'image d'une autre interpolation, déjà au double de la cadence : la vérification
/// revient alors à ses pixels, et non à ceux d'une courbe (EdiMode='EEDI3+NNEDI3').
#[track_caller]
pub fn bob<P: Pixel>(
    c: &Clip<P>,
    tff: bool,
    planes: &[usize],
    params: &Params,
    guide: Option<&Clip<P>>,
) -> Result<Clip<P>, String> {
    let eedi3 = Eedi3::new(params, c.fmt.depth)?;
    let (planes, guide) = (planes.to_vec(), guide.cloned());
    Ok(c.per_field(tff, move |n, image, parity| {
        let guide = guide.as_ref().map(|guide| guide.get(n));
        image.map_planes(|i, p| {
            if !planes.contains(&i) {
                return p.clone();
            }
            eedi3.bob_plane(p, parity, guide.as_ref().map(|guide| &guide.planes[i]))
        })
    }))
}

/// Les réglages, prêts pour le calcul.
pub struct Eedi3 {
    mdis: usize,
    /// Les trois parts du coût d'une direction : la ressemblance, la longueur, et le reste. La
    /// première se partage entre trois voisinages.
    alpha: f32,
    beta: f32,
    rest: f32,
    gamma: f32,
    nrad: usize,
    vcheck: i64,
    depth: Depth,
}

impl Eedi3 {
    /// Les contrôles d'EEDI3m, dans son ordre et avec ses messages. Les coûts qui ne se comptent pas en
    /// écarts de pixels, beta et gamma, suivent la profondeur.
    pub fn new(p: &Params, depth: Depth) -> Result<Eedi3, String> {
        let check = |ok: bool, what: &str| if ok { Ok(()) } else { Err(format!("EEDI3: {what}")) };
        let part = 0.0..=1.0;
        check(part.contains(&p.alpha), "alpha must be between 0.0 and 1.0 (inclusive)")?;
        check(part.contains(&p.beta), "beta must be between 0.0 and 1.0 (inclusive)")?;
        check(part.contains(&(p.alpha + p.beta)), "alpha+beta must be between 0.0 and 1.0 (inclusive)")?;
        check((0.0..f32::INFINITY).contains(&p.gamma), "gamma must be greater than or equal to 0.0")?;
        check((0..=3).contains(&p.nrad), "nrad must be between 0 and 3 (inclusive)")?;
        check((1..=40).contains(&p.mdis), "mdis must be between 1 and 40 (inclusive)")?;
        check((0..=3).contains(&p.vcheck), "vcheck must be 0, 1, 2, or 3")?;
        let level = depth.scale(1) as f32;
        Ok(Eedi3 {
            mdis: p.mdis as usize,
            alpha: p.alpha / 3.0,
            beta: p.beta * level,
            rest: 1.0 - p.alpha - p.beta,
            gamma: p.gamma * level,
            nrad: p.nrad as usize,
            vcheck: p.vcheck,
            depth,
        })
    }

    /// L'image d'une trame : les lignes de parité `parity`, telles qu'elle les a relevées (0 pour celle
    /// du haut), et les autres, devinées.
    pub fn bob_plane<P: Pixel>(&self, src: &Plane<P>, parity: usize, guide: Option<&Plane<P>>) -> Plane<P> {
        #[cfg(target_feature = "sse2")]
        if std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma") {
            // SAFETY : AVX2 et FMA sont présents, on vient de le vérifier.
            return unsafe { self.bob_plane_fast(src, parity, guide) };
        }
        self.bob_plane_with::<BaseFma, _>(src, parity, guide)
    }

    /// Le même code, compilé pour les processeurs qui ont AVX2 et FMA : seule la vitesse change.
    #[cfg(target_feature = "sse2")]
    #[target_feature(enable = "avx2,fma")]
    fn bob_plane_fast<P: Pixel>(&self, src: &Plane<P>, parity: usize, guide: Option<&Plane<P>>) -> Plane<P> {
        self.bob_plane_with::<crate::fma::HwFma, _>(src, parity, guide)
    }

    #[inline(always)]
    fn bob_plane_with<F: Fma, P: Pixel>(
        &self,
        src: &Plane<P>,
        parity: usize,
        guide: Option<&Plane<P>>,
    ) -> Plane<P> {
        let (w, h) = (src.w, src.h);
        let mut image = src.clone();
        let mut directions = filled(h / 2 * w, 0i8);
        let mut scratch = Scratch::new(self, w);
        for (k, directions) in directions.chunks_exact_mut(w).enumerate() {
            // La ligne absente suit la ligne k - parity de la trame.
            let y = 2 * k + 1 - parity;
            for i in 0..4 {
                let line = mirrored((k + i) as isize - 1 - parity as isize, h / 2);
                scratch.lines.load(i, src.row(2 * line + parity));
            }
            self.path::<F, P>(&mut scratch, directions);
            // Repliée sur son bord, l'image garde à chaque ligne sa parité.
            let rows = [-3, -1, 1, 3].map(|shift| src.row(folded(y as isize + shift, h)));
            follow(directions, rows, &mut image.data_mut()[y * w..][..w], self.depth);
        }
        if self.vcheck > 0 {
            self.check::<F, P>(&mut image, &directions, parity, guide);
        }
        image
    }
}

/// Devine une ligne, chaque pixel dans sa direction : par une courbe si elle tient dans l'image, sinon
/// par la moyenne des deux pixels les plus proches. `rows` sont les lignes relevées trois et une lignes
/// au-dessus, puis une et trois au-dessous.
fn follow<P: Pixel>(directions: &[i8], rows: [&[P]; 4], out: &mut [P], depth: Depth) {
    let last = out.len() as i32 - 1;
    for (x, (out, &u)) in (0..).zip(out.iter_mut().zip(directions)) {
        let (u, at) = (i32::from(u), |row: usize, x: i32| rows[row][x as usize].int());
        let near = at(1, x + u) + at(2, x - u);
        *out = if 3 * u.abs() <= x.min(last - x) {
            curve(near, at(0, x + 3 * u) + at(3, x - 3 * u), depth)
        } else {
            P::new((near + 1) / 2)
        };
    }
}

/// La courbe par quatre pixels, d'après la somme des deux plus proches, qui comptent chacun pour neuf
/// seizièmes, et celle des deux plus lointains, qui comptent pour moins un.
fn curve<P: Pixel>(near: i32, far: i32, depth: Depth) -> P {
    P::bounded((9 * near - far + 8) / 16, depth)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fma::SoftFma;
    use crate::test_util::Lcg;

    /// Une image unie se retrouve telle quelle.
    #[test]
    fn flat_images_stay_flat() {
        let eedi3 = Eedi3::new(&Params { mdis: 8, ..Params::default() }, Depth::EIGHT).unwrap();
        for (w, h) in [(37, 20), (1, 2), (5, 4)] {
            let src = Plane::filled(w, h, 117u8);
            for parity in 0..2 {
                assert!(eedi3.bob_plane(&src, parity, None) == src, "{w}x{h}, parité {parity}");
            }
        }
    }

    /// Une pente en oblique, x + y : loin des bords, la direction qui la suit rend exactement la ligne
    /// absente.
    #[test]
    fn diagonal_slopes_are_followed() {
        let (w, h) = (64, 32);
        let src = Plane::from_rows(w, h, |y, row| {
            row.iter_mut().enumerate().for_each(|(x, v)| *v = (2 * (x + y)) as u8);
        });
        let eedi3 = Eedi3::new(&Params { mdis: 6, ..Params::default() }, Depth::EIGHT).unwrap();
        let image = eedi3.bob_plane(&src, 0, None);
        for y in 5..h - 5 {
            assert_eq!(image.row(y)[12..w - 12], src.row(y)[12..w - 12], "ligne {y}");
        }
    }

    /// Le code compilé pour ce processeur et le code de base donnent les mêmes pixels, sur des bandes
    /// obliques un peu bruitées, où bien des directions s'imposent.
    #[test]
    fn fast_and_base_agree() {
        fast_and_base_agree_on::<u8>(8);
        fast_and_base_agree_on::<u16>(10);
        fast_and_base_agree_on::<u16>(16);
    }

    fn fast_and_base_agree_on<P: Pixel>(bits: u32) {
        let (mut draws, depth) = (Lcg(21), Depth::new(bits).unwrap());
        for (w, h) in [(97, 24), (40, 6), (5, 4)] {
            let mut stripes = |slope: usize| {
                Plane::from_rows(w, h, |y, row| {
                    for (x, v) in row.iter_mut().enumerate() {
                        let edge = if (x + slope * y) % 17 < 8 { 60 } else { 170 };
                        *v = P::new(depth.scale(edge) + draws.below(depth.scale(24) as u64) as i32);
                    }
                })
            };
            let (src, guide) = (stripes(2), stripes(3));
            for (mdis, vcheck) in [(8, 2), (20, 0), (1, 1), (40, 3)] {
                let eedi3 = Eedi3::new(&Params { mdis, vcheck, ..Params::default() }, depth).unwrap();
                for (parity, guide) in [(0, None), (1, None), (0, Some(&guide)), (1, Some(&guide))] {
                    let want = eedi3.bob_plane_with::<SoftFma, _>(&src, parity, guide);
                    let got = eedi3.bob_plane(&src, parity, guide);
                    assert!(got == want, "{w}x{h}, {bits} bits, mdis {mdis}, vcheck {vcheck}, parité {parity}");
                }
            }
        }
    }

    #[test]
    fn out_of_range_settings_are_refused() {
        let good = Params::default();
        assert!(Eedi3::new(&good, Depth::EIGHT).is_ok());
        for bad in [
            Params { alpha: 1.5, ..good },
            Params { alpha: 0.8, beta: 0.3, ..good },
            Params { gamma: f32::NAN, ..good },
            Params { nrad: 4, ..good },
            Params { mdis: 0, ..good },
            Params { vcheck: 4, ..good },
        ] {
            assert!(Eedi3::new(&bad, Depth::EIGHT).is_err(), "{bad:?}");
        }
    }
}
